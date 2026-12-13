// SPDX-License-Identifier: LGPL-3.0-or-later
//! Window and view delegates (CEF Views framework).

use std::cell::RefCell;
use std::sync::atomic::Ordering;

use cef::*;
use rustcord_core::settings::{MIN_HEIGHT, MIN_WIDTH};

use crate::handler::{self, QUITTING};
use crate::{config, icon, tray, ui};

/// What a top-level window is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Main,
    Popup,
    Settings,
    Overlay,
    Stylus,
}

impl Role {
    fn wm_role(self) -> &'static str {
        match self {
            Role::Main => "main",
            Role::Popup => "popup",
            Role::Settings => "settings",
            Role::Overlay => "overlay",
            Role::Stylus => "stylus",
        }
    }
}

wrap_window_delegate! {
    pub struct RustcordWindowDelegate {
        browser_view: RefCell<Option<BrowserView>>,
        initial_show_state: ShowState,
        role: Role,
        // Initial bounds in screen DIP (overlay only; others use their preferred size).
        bounds: Option<Rect>,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            match (self.role, self.bounds.clone()) {
                (_, Some(b)) => Size { width: b.width, height: b.height },
                (Role::Main, _) => {
                    let s = config::window_state();
                    Size { width: s.width, height: s.height }
                }
                (Role::Settings, _) => Size { width: 640, height: 760 },
                (Role::Stylus, _) => Size { width: 1100, height: 800 },
                _ => Size { width: 800, height: 600 },
            }
        }

        fn minimum_size(&self, _view: Option<&mut View>) -> Size {
            match self.role {
                Role::Main => Size { width: MIN_WIDTH, height: MIN_HEIGHT },
                Role::Overlay => Size { width: 240, height: 240 },
                _ => Size { width: 320, height: 240 },
            }
        }
    }

    impl PanelDelegate {}

    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let browser_view = self.browser_view.borrow();
            let (Some(window), Some(browser_view)) = (window, browser_view.as_ref()) else {
                return;
            };
            let mut view = View::from(browser_view);
            window.add_child_view(Some(&mut view));
            let title = match self.role {
                Role::Settings => "Rustcord Settings",
                Role::Stylus => "Rustcord Themes (Stylus)",
                _ => "Rustcord",
            };
            window.set_title(Some(&CefString::from(title)));
            if let Some(mut app_icon) = icon::window_icon() {
                window.set_window_icon(Some(&mut app_icon));
                window.set_window_app_icon(Some(&mut app_icon));
            }

            if self.role == Role::Main {
                add_settings_button(window);
                let s = config::window_state();
                if let (Some(x), Some(y)) = (s.x, s.y) {
                    let rect = Rect { x, y, width: s.width, height: s.height };
                    // Only restore the position if it is still on a connected screen.
                    let on_screen = display_get_matching_bounds(Some(&rect), 0)
                        .map(|d| d.bounds())
                        .is_none_or(|b| s.overlaps_screen(b.x, b.y, b.width, b.height));
                    if on_screen {
                        window.set_bounds(Some(&rect));
                    }
                }
                if s.maximized {
                    window.maximize();
                }
            }

            if self.initial_show_state != ShowState::HIDDEN {
                window.show();
            }
            // After show: set before the window is mapped, Chromium's X11 backend drops it
            // and the window manager never sees _NET_WM_STATE_ABOVE.
            if self.role == Role::Overlay {
                window.set_always_on_top(1);
            }
        }

        fn on_window_bounds_changed(&self, window: Option<&mut Window>, new_bounds: Option<&Rect>) {
            if self.role != Role::Main {
                return;
            }
            let (Some(window), Some(b)) = (window, new_bounds) else {
                return;
            };
            let maximized = window.is_maximized() == 1;
            config::update_window_state(|s| {
                s.maximized = maximized;
                // Keep the last normal bounds while maximized so restore goes back to them.
                if !maximized {
                    s.x = Some(b.x);
                    s.y = Some(b.y);
                    s.width = b.width;
                    s.height = b.height;
                }
            });
        }

        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            if self.role == Role::Main {
                config::save_window_state();
            }
            *self.browser_view.borrow_mut() = None;
        }

        fn can_close(&self, window: Option<&mut Window>) -> i32 {
            // Close-to-tray: hide instead of closing, but only while the tray is really
            // registered and the user did not ask to quit.
            if self.role == Role::Main
                && tray::CLOSE_TO_TRAY.load(Ordering::SeqCst)
                && tray::ACTIVE.load(Ordering::SeqCst)
                && !QUITTING.load(Ordering::SeqCst)
            {
                if let Some(window) = window {
                    window.hide();
                    return 0;
                }
            }
            let browser_view = self.browser_view.borrow();
            let Some(browser_view) = browser_view.as_ref() else {
                return 1;
            };
            match browser_view.browser().and_then(|b| b.host()) {
                Some(host) => host.try_close_browser(),
                None => 1,
            }
        }

        // X11: WM_CLASS and WM_WINDOW_ROLE, so window managers can match the window
        // (Window Maker's per-app attributes, icon lookup, `StartupWMClass=rustcord`).
        // Wayland: the app id, which should match the .desktop file name.
        fn linux_window_properties(
            &self,
            _window: Option<&mut Window>,
            properties: Option<&mut LinuxWindowProperties>,
        ) -> i32 {
            let Some(p) = properties else { return 0 };
            // `ui::out_string`, not `CefString::from`: cef-rs writes owned strings back as
            // empty, which left the window without WM_CLASS.
            p.wayland_app_id = ui::out_string("rustcord");
            // The overlay gets its own instance name so window managers can match it alone
            // (e.g. Window Maker attributes "rustcord-overlay.Rustcord": no title bar).
            p.wm_class_name = ui::out_string(if self.role == Role::Overlay { "rustcord-overlay" } else { "rustcord" });
            p.wm_class_class = ui::out_string("Rustcord");
            p.wm_role_name = ui::out_string(self.role.wm_role());
            1
        }

        fn initial_show_state(&self, _window: Option<&mut Window>) -> ShowState {
            self.initial_show_state
        }

        fn initial_bounds(&self, _window: Option<&mut Window>) -> Rect {
            self.bounds.clone().unwrap_or_default()
        }

        // cef-rs defaults these to 0 (C++ CEF defaults them to true). Left at 0, Chromium sets
        // the X11 min and max size hints to the initial size, so the window manager treats the
        // window as fixed-size: "maximized" never resized it and edges could not be dragged.
        fn can_resize(&self, _window: Option<&mut Window>) -> i32 {
            1
        }

        fn can_maximize(&self, _window: Option<&mut Window>) -> i32 {
            (self.role != Role::Overlay) as i32
        }

        fn can_minimize(&self, _window: Option<&mut Window>) -> i32 {
            (self.role != Role::Overlay) as i32
        }

        fn is_frameless(&self, _window: Option<&mut Window>) -> i32 {
            (self.role == Role::Overlay) as i32
        }
    }
}

wrap_browser_view_delegate! {
    pub struct RustcordBrowserViewDelegate {
        // The macro's unit-struct form is broken in cef 156 (it drops `impl ViewDelegate`),
        // so keep one field, like the cefsimple example does.
        main: bool,
    }

    impl ViewDelegate {}

    impl BrowserViewDelegate {
        fn on_popup_browser_view_created(
            &self,
            _browser_view: Option<&mut BrowserView>,
            popup_browser_view: Option<&mut BrowserView>,
            _is_devtools: i32,
        ) -> i32 {
            let _ = self.main;
            // Allowed popups (Discord pop-outs) get their own top-level window.
            let mut delegate = RustcordWindowDelegate::new(
                RefCell::new(popup_browser_view.cloned()),
                ShowState::NORMAL,
                Role::Popup,
                None,
            );
            window_create_top_level(Some(&mut delegate));
            1
        }

        // App-style window: no browser toolbar or address bar.
        fn chrome_toolbar_type(&self, _browser_view: Option<&mut BrowserView>) -> ChromeToolbarType {
            ChromeToolbarType::NONE
        }
    }
}

wrap_button_delegate! {
    struct SettingsButtonDelegate {
        // The macro's unit-struct form is broken in cef 156 (see RustcordBrowserViewDelegate).
        _unused: bool,
    }

    impl ViewDelegate {}

    impl ButtonDelegate {
        fn on_button_pressed(&self, _button: Option<&mut Button>) {
            handler::request_settings();
        }
    }
}

/// A small native "Rustcord settings" button over the top-left corner of the main window,
/// where Discord's title bar row has no controls. Native (a CEF Views overlay), so it does not
/// depend on Discord's page structure and cannot be broken by Discord updates.
fn add_settings_button(window: &mut Window) {
    let mut delegate = SettingsButtonDelegate::new(false);
    let Some(button) = label_button_create(Some(&mut delegate), Some(&CefString::from("\u{2699}")))
    else {
        return;
    };
    button.set_tooltip_text(Some(&CefString::from("Rustcord settings (Ctrl+,)")));
    button.set_font_list(Some(&CefString::from("Sans, 15px")));
    for state in [ButtonState::NORMAL, ButtonState::HOVERED, ButtonState::PRESSED] {
        button.set_text_color(state, 0xFFB5_BAC1);
    }
    button.set_text_color(ButtonState::HOVERED, 0xFFFF_FFFF);
    let mut view = View::from(&button);
    if let Some(overlay) = window.add_overlay_view(Some(&mut view), DockingMode::TOP_LEFT, 0) {
        overlay.set_insets(Some(&Insets { top: 2, left: 14, bottom: 0, right: 0 }));
        overlay.size_to_preferred_size();
        overlay.set_visible(1);
    }
}
