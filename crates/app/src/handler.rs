// SPDX-License-Identifier: LGPL-3.0-or-later
//! Browser-level handlers: lifecycle, titles, navigation policy, media permissions, plus the
//! requests other threads make (tray, IPC, hotkey): show, hide, settings, quit.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use cef::*;
use rustcord_core::single_instance::Message;
use rustcord_core::{nav, stylus, theme};

use crate::{config, external, settings_window, tray, ui};

static INSTANCE: OnceLock<Arc<Mutex<Handler>>> = OnceLock::new();

/// Set once the user chose Exit (tray or quit request), so close-to-tray does not intercept.
pub static QUITTING: AtomicBool = AtomicBool::new(false);

/// What a browser is for. Popups inherit the client, so they inherit the kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The main window and Discord pop-outs.
    Discord,
    /// The game overlay window (also Discord).
    Overlay,
    /// The settings window (a local page, never Discord).
    Settings,
    /// The Stylus window: the extension's own pages, userstyles.world and `.user.css` files.
    Stylus,
    /// A browser Chromium opened by itself (session restore after a crash, Ctrl+N, ...).
    /// Closed as soon as it exists: Rustcord creates all of its windows itself.
    Stray,
}

pub struct Handler {
    /// Discord browsers; the first one is the main window.
    browser_list: Vec<Browser>,
    overlay: Option<Browser>,
    settings: Option<Browser>,
    stylus: Option<Browser>,
}

impl Handler {
    pub fn instance() -> Option<Arc<Mutex<Self>>> {
        INSTANCE.get().cloned()
    }

    /// The one handler, created on first use. It lives for the whole process: Chromium may ask
    /// for a client (`default_client`) before `on_context_initialized` runs.
    pub fn shared() -> Arc<Mutex<Self>> {
        INSTANCE
            .get_or_init(|| {
                Arc::new(Mutex::new(Self {
                    browser_list: Vec::new(),
                    overlay: None,
                    settings: None,
                    stylus: None,
                }))
            })
            .clone()
    }

    fn on_title_change(&mut self, browser: Option<&mut Browser>, title: Option<&CefString>) {
        let mut browser = browser.cloned();
        if let Some(browser_view) = browser_view_get_for_browser(browser.as_mut()) {
            if let Some(window) = browser_view.window() {
                window.set_title(title);
            }
        }
    }

    fn on_after_created(&mut self, kind: Kind, browser: Option<&mut Browser>) {
        let Some(browser) = browser.cloned() else { return };
        match kind {
            Kind::Stray => {
                // Unmanaged windows would also block shutdown until closed by hand.
                if let Some(host) = browser.host() {
                    eprintln!("rustcord: closing a window Chromium opened by itself (session restore or Ctrl+N)");
                    ui::run(move || host.close_browser(1));
                }
                return;
            }
            Kind::Settings => {
                self.settings = Some(browser);
                return;
            }
            Kind::Stylus => {
                self.stylus = Some(browser);
                return;
            }
            Kind::Overlay if self.overlay.is_none() => {
                self.overlay = Some(browser);
                return;
            }
            _ => {}
        }
        self.browser_list.push(browser);
    }

    fn on_before_close(&mut self, browser: Option<&mut Browser>) {
        let Some(browser) = browser.cloned() else {
            return;
        };
        let id = browser.identifier();
        DEVTOOLS_KEEPALIVE.with(|m| m.borrow_mut().remove(&id));
        PENDING_NAV.with(|m| m.borrow_mut().remove(&id));
        let same = |b: &Browser| b.is_same(Some(&mut browser.clone())) != 0;
        let mut main_closed = false;
        if self.settings.as_ref().is_some_and(same) {
            self.settings = None;
        } else if self.stylus.as_ref().is_some_and(same) {
            self.stylus = None;
        } else if self.overlay.as_ref().is_some_and(same) {
            self.overlay = None;
        } else if let Some(i) = self.browser_list.iter().position(same) {
            main_closed = i == 0;
            self.browser_list.remove(i);
        } else {
            // Not ours (a stray Chromium window): closing it must never end the app, which
            // could otherwise happen before the main window even exists.
            return;
        }
        // The main window is gone (not hidden to the tray): Rustcord exits, so close the
        // pop-outs, the overlay and the settings window too. CEF needs every browser closed
        // before the message loop ends.
        if main_closed {
            QUITTING.store(true, Ordering::SeqCst);
            for b in self.all() {
                if let Some(host) = b.host() {
                    host.close_browser(1);
                }
            }
        }
        if self.browser_list.is_empty()
            && self.overlay.is_none()
            && self.settings.is_none()
            && self.stylus.is_none()
        {
            quit_message_loop();
        }
    }

    /// Every open browser: Discord windows, overlay, settings.
    fn all(&self) -> Vec<Browser> {
        self.browser_list
            .iter()
            .chain(self.overlay.iter())
            .chain(self.settings.iter())
            .chain(self.stylus.iter())
            .cloned()
            .collect()
    }

    pub fn main_window(&self) -> Option<Window> {
        let mut main = self.browser_list.first().cloned()?;
        browser_view_get_for_browser(Some(&mut main))?.window()
    }

    pub fn overlay_browser(&self) -> Option<Browser> {
        self.overlay.clone()
    }

    pub fn settings_browser(&self) -> Option<Browser> {
        self.settings.clone()
    }

    pub fn stylus_browser(&self) -> Option<Browser> {
        self.stylus.clone()
    }
}

/// Client mods and online themes load styles and assets from other hosts, which Discord's
/// Content Security Policy blocks; the browser extensions strip the header, here DevTools'
/// `Page.setBypassCSP` turns it off for Discord views.
fn needs_csp_bypass() -> bool {
    let cfg = config::get();
    cfg.settings.mod_client.is_some() || theme::needs_csp_bypass(&cfg.config_dir, &cfg.settings.themes)
}

/// Whether the bypass is already enabled for this browser.
fn bypass_sent(id: i32) -> bool {
    DEVTOOLS_KEEPALIVE.with(|m| m.borrow().contains_key(&id))
}

/// Returns whether the bypass request was sent with an observer that will report its result.
fn bypass_csp_if_needed(browser: &Browser) -> bool {
    if !needs_csp_bypass() {
        return false;
    }
    let (Some(host), Some(params)) = (browser.host(), dictionary_value_create()) else {
        return false;
    };
    {
        // CEF drops its DevTools session (and the bypass with it) unless an observer is
        // registered, so keep one per browser until it closes.
        let id = browser.identifier();
        let observed = DEVTOOLS_KEEPALIVE.with(|m| {
            m.borrow_mut()
                .entry(id)
                .or_insert_with(|| {
                    let mut observer = KeepAliveObserver::new();
                    host.add_dev_tools_message_observer(Some(&mut observer))
                })
                .is_some()
        });
        params.set_bool(Some(&CefString::from("enabled")), 1);
        let mut params = params;
        let sent = host.execute_dev_tools_method(
            0,
            Some(&CefString::from("Page.setBypassCSP")),
            Some(&mut params),
        );
        observed && sent != 0
    }
}

wrap_dev_tools_message_observer! {
    struct KeepAliveObserver;

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(
            &self,
            browser: Option<&mut Browser>,
            _message_id: i32,
            success: i32,
            result: Option<&[u8]>,
        ) {
            if success != 1 {
                let msg = result.map(String::from_utf8_lossy).unwrap_or_default();
                eprintln!("rustcord: CSP bypass for themes and mods failed: {msg}");
            }
            // Start the navigation held back in `on_before_browse` (also on failure).
            let Some(browser) = browser else { return };
            if let Some(url) = PENDING_NAV.with(|m| m.borrow_mut().remove(&browser.identifier())) {
                if let Some(frame) = browser.main_frame() {
                    frame.load_url(Some(&CefString::from(url.as_str())));
                }
            }
        }
    }
}

thread_local! {
    // UI thread only: the first navigation of a browser, waiting for the CSP bypass.
    static PENDING_NAV: std::cell::RefCell<std::collections::HashMap<i32, String>> =
        Default::default();
    // UI thread only: DevTools observer registrations, by browser identifier.
    static DEVTOOLS_KEEPALIVE: std::cell::RefCell<std::collections::HashMap<i32, Option<Registration>>> =
        Default::default();
}

/// Lock the handler briefly. Never call CEF functions that may call back into the handler
/// while holding it: take what you need, drop the guard, then act.
fn with<T>(f: impl FnOnce(&Handler) -> T) -> Option<T> {
    let inner = Handler::instance()?;
    let guard = inner.lock().unwrap_or_else(|e| e.into_inner());
    Some(f(&guard))
}

pub fn main_window() -> Option<Window> {
    with(Handler::main_window).flatten()
}

pub fn overlay_browser() -> Option<Browser> {
    with(Handler::overlay_browser).flatten()
}

pub fn settings_browser() -> Option<Browser> {
    with(Handler::settings_browser).flatten()
}

pub fn stylus_browser() -> Option<Browser> {
    with(Handler::stylus_browser).flatten()
}

/// The theme `<style>` script from the settings file as it is now (the settings window may
/// have changed themes since startup). `None` when there is nothing to apply, unless `always`
/// (then an empty style replaces one applied earlier).
fn theme_script(always: bool) -> Option<CefString> {
    let dir = &config::get().config_dir;
    let s: rustcord_core::settings::Settings =
        rustcord_core::settings::load_or_default(&dir.join("settings.json"));
    let css = theme::build_css(
        dir,
        &s.themes,
        s.accent_color.as_deref(),
        s.color_scheme.as_deref(),
    );
    (always || !css.is_empty()).then(|| CefString::from(theme::injection_script(&css).as_str()))
}

/// UI thread. Re-apply themes, accent colour and colour scheme to every Discord view now.
pub fn reapply_theme() {
    let Some(script) = theme_script(true) else { return };
    let browsers = with(|h| {
        let mut v = h.browser_list.clone();
        v.extend(h.overlay.clone());
        v
    })
    .unwrap_or_default();
    for b in browsers {
        if let Some(frame) = b.main_frame() {
            let url = CefString::from(&frame.url()).to_string();
            if nav::is_discord_url(&url) {
                frame.execute_java_script(Some(&script), Some(&CefString::from("rustcord://theme")), 0);
            }
        }
    }
}

/// The top-level window that hosts `browser`.
pub fn window_of(browser: &Browser) -> Option<Window> {
    let mut b = browser.clone();
    browser_view_get_for_browser(Some(&mut b))?.window()
}

/// UI thread. Show, un-minimize and raise the main window.
pub fn show_main_window() {
    debug_assert_ne!(currently_on(ThreadId::UI), 0);
    if let Some(window) = main_window() {
        if window.is_minimized() == 1 {
            window.restore();
        }
        window.show();
        window.activate();
        window.bring_to_top();
    }
}

/// Ask the UI thread to show the main window. Safe to call from any thread.
pub fn request_show() {
    ui::run(show_main_window);
}

/// Show the main window only if it is hidden (used when the tray host goes away, so a window
/// hidden to the tray never becomes unreachable).
pub fn request_show_if_hidden() {
    ui::run(|| {
        if main_window().is_some_and(|w| w.is_visible() != 1) {
            show_main_window();
        }
    });
}

/// Tray "Show/Hide Main Window". Hiding needs a working tray (otherwise the window could not
/// be brought back except by launching Rustcord again), so without one it minimizes.
pub fn request_toggle_main() {
    ui::run(|| {
        let Some(window) = main_window() else { return };
        let shown = window.is_visible() == 1 && window.is_minimized() != 1;
        if !shown {
            show_main_window();
        } else if tray::ACTIVE.load(Ordering::SeqCst) {
            window.hide();
        } else {
            window.minimize();
        }
    });
}

/// Open (or focus) the settings window. Safe to call from any thread.
pub fn request_settings() {
    ui::run(settings_window::open);
}

/// Open the Stylus window (theme manager). Safe to call from any thread.
pub fn request_stylus() {
    ui::run(|| crate::stylus_window::open(None));
}

/// Ask the UI thread to close everything and exit. Safe to call from any thread.
pub fn request_quit() {
    QUITTING.store(true, Ordering::SeqCst);
    ui::run(|| {
        // The last `on_before_close` ends the message loop.
        for browser in with(Handler::all).unwrap_or_default() {
            if let Some(host) = browser.host() {
                host.close_browser(1);
            }
        }
    });
}

/// Called on the single-instance listener thread when a second launch forwards a request.
pub fn handle_ipc(msg: Message) {
    match msg {
        Message::Focus => request_show(),
        Message::Settings => request_settings(),
        Message::Open(uri) => {
            let url = nav::deep_link_url(config::get().settings.branch, Some(&uri));
            ui::run(move || {
                // `url` is always a Discord URL built by `nav`.
                let main = with(|h| h.browser_list.first().cloned()).flatten();
                if let Some(frame) = main.and_then(|b| b.main_frame()) {
                    frame.load_url(Some(&CefString::from(url.as_str())));
                }
                show_main_window();
            });
        }
    }
}

wrap_client! {
    pub struct RustcordClient {
        inner: Arc<Mutex<Handler>>,
        kind: Kind,
    }

    impl Client {
        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(RustcordDisplayHandler::new(self.inner.clone()))
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(RustcordLoadHandler::new(self.kind))
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(RustcordLifeSpanHandler::new(self.inner.clone(), self.kind))
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(RustcordRequestHandler::new(self.kind))
        }

        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(RustcordPermissionHandler::new())
        }

        fn keyboard_handler(&self) -> Option<KeyboardHandler> {
            Some(RustcordKeyboardHandler::new(self.kind))
        }
    }
}

/// A client for a new browser of the given kind, sharing the one handler.
pub fn client(kind: Kind) -> Client {
    RustcordClient::new(Handler::shared(), kind)
}

wrap_display_handler! {
    struct RustcordDisplayHandler {
        inner: Arc<Mutex<Handler>>,
    }

    impl DisplayHandler {
        fn on_title_change(&self, browser: Option<&mut Browser>, title: Option<&CefString>) {
            self.inner.lock().unwrap_or_else(|e| e.into_inner()).on_title_change(browser, title);
        }
    }
}

wrap_life_span_handler! {
    struct RustcordLifeSpanHandler {
        inner: Arc<Mutex<Handler>>,
        kind: Kind,
    }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: i32,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: i32,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut i32>,
        ) -> i32 {
            if matches!(self.kind, Kind::Settings | Kind::Stray) {
                return 1;
            }
            let url = target_url.map(|u| u.to_string()).unwrap_or_default();
            // Stylus pages and userstyle files open in the Stylus window (from Stylus itself,
            // or a `.user.css` link in Discord).
            if stylus::window_allows(&url) && (self.kind == Kind::Stylus || stylus::is_user_css(&url)) {
                let url = url.clone();
                ui::run(move || crate::stylus_window::open(Some(&url)));
                return 1;
            }
            if self.kind == Kind::Stylus {
                external::open(&url);
                return 1;
            }
            // Discord pop-outs open about:blank or a Discord URL and stay in the app.
            if url.is_empty() || nav::in_app_navigation_allowed(&url) {
                return 0;
            }
            // Everything else goes to the system browser and the popup is cancelled.
            external::open(&url);
            1
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            self.inner.lock().unwrap_or_else(|e| e.into_inner()).on_after_created(self.kind, browser);
        }

        // Let the close proceed; the window delegate's can_close drives the browser close.
        fn do_close(&self, _browser: Option<&mut Browser>) -> i32 {
            0
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            self.inner.lock().unwrap_or_else(|e| e.into_inner()).on_before_close(browser);
        }
    }
}

wrap_request_handler! {
    struct RustcordRequestHandler {
        kind: Kind,
    }

    impl RequestHandler {
        /// Navigation guard: Discord windows may only go to Discord hosts; the settings
        /// window only shows its own page and reports changes through cancelled navigations.
        fn on_before_browse(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _user_gesture: i32,
            _is_redirect: i32,
        ) -> i32 {
            let (Some(frame), Some(request)) = (frame, request) else { return 0 };
            if frame.is_main() != 1 {
                return 0;
            }
            let url = CefString::from(&request.url()).to_string();
            match self.kind {
                Kind::Settings => return settings_window::on_navigation(browser.map(|b| b.clone()), &url),
                Kind::Stray => {
                    // Stylus opens its editor and other pages with `tabs.create`, which makes a
                    // browser Rustcord did not create: show the page in the Stylus window.
                    if url.starts_with(&stylus::page_url("")) {
                        let url = url.clone();
                        ui::run(move || crate::stylus_window::open(Some(&url)));
                    }
                    return 1;
                }
                Kind::Stylus => {
                    if stylus::window_allows(&url) {
                        return 0;
                    }
                    external::open(&url);
                    return 1;
                }
                _ => {}
            }
            if nav::in_app_navigation_allowed(&url) {
                // Chromium reads the CSP bypass when a navigation starts, and the first one
                // starts before the browser exists. Hold it back once, enable the bypass,
                // then start it again.
                if let Some(browser) = browser {
                    let id = browser.identifier();
                    if needs_csp_bypass() && !bypass_sent(id) && bypass_csp_if_needed(browser) {
                        // Restarted by the observer once DevTools confirms the bypass, or
                        // after a few seconds without it (never leave the window blank).
                        PENDING_NAV.with(|m| m.borrow_mut().insert(id, url));
                        let browser = browser.clone();
                        ui::run_after(3000, move || {
                            if let Some(url) = PENDING_NAV.with(|m| m.borrow_mut().remove(&id)) {
                                eprintln!("rustcord: CSP bypass not confirmed; loading without it");
                                if let Some(frame) = browser.main_frame() {
                                    frame.load_url(Some(&CefString::from(url.as_str())));
                                }
                            }
                        });
                        return 1;
                    }
                }
                return 0;
            }
            if stylus::is_user_css(&url) {
                let url = url.clone();
                ui::run(move || crate::stylus_window::open(Some(&url)));
                return 1;
            }
            external::open(&url);
            1
        }
    }
}

wrap_permission_handler! {
    struct RustcordPermissionHandler;

    impl PermissionHandler {
        /// Microphone and camera for Discord origins only (voice and video calls).
        fn on_request_media_access_permission(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut MediaAccessCallback>,
        ) -> i32 {
            let Some(callback) = callback else { return 0 };
            let origin = requesting_origin.map(|o| o.to_string()).unwrap_or_default();
            if nav::is_discord_url(&origin) {
                callback.cont(requested_permissions);
            } else {
                callback.cancel();
            }
            1
        }
    }
}

/// Chromium's VKEY_OEM_COMMA and EVENTFLAG_* bits.
const VKEY_OEM_COMMA: i32 = 0xBC;
const FLAG_SHIFT: u32 = 1 << 1;
const FLAG_CONTROL: u32 = 1 << 2;
const FLAG_ALT: u32 = 1 << 3;

wrap_keyboard_handler! {
    struct RustcordKeyboardHandler {
        kind: Kind,
    }

    impl KeyboardHandler {
        /// Ctrl+, opens Rustcord's settings (same shortcut as the Qt build).
        fn on_pre_key_event(
            &self,
            _browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: Option<&mut sys::XEvent>,
            _is_keyboard_shortcut: Option<&mut i32>,
        ) -> i32 {
            let Some(e) = event else { return 0 };
            let ctrl_only = e.modifiers & (FLAG_CONTROL | FLAG_SHIFT | FLAG_ALT) == FLAG_CONTROL;
            if self.kind != Kind::Settings
                && e.type_ == KeyEventType::RAWKEYDOWN
                && ctrl_only
                && e.windows_key_code == VKEY_OEM_COMMA
            {
                request_settings();
                return 1;
            }
            0
        }
    }
}

wrap_load_handler! {
    struct RustcordLoadHandler {
        kind: Kind,
    }

    impl LoadHandler {
        /// Install the user's theme CSS once each Discord main-frame page has loaded.
        fn on_load_end(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _http_status_code: i32,
        ) {
            let Some(frame) = frame else { return };
            if self.kind == Kind::Settings || frame.is_main() != 1 {
                return;
            }
            if self.kind == Kind::Overlay {
                crate::overlay::on_loaded();
            }
            let url = CefString::from(&frame.url()).to_string();
            if !nav::is_discord_url(&url) {
                return;
            }
            if let Some(script) = theme_script(false) {
                frame.execute_java_script(Some(&script), Some(&CefString::from("rustcord://theme")), 0);
            }
        }
    }
}
