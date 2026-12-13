// SPDX-License-Identifier: LGPL-3.0-or-later
//! CEF application object and browser-process startup.

use std::cell::RefCell;

use cef::*;

use crate::config;
use crate::handler::{Handler, Kind, RustcordClient};
use crate::window::{Role, RustcordBrowserViewDelegate, RustcordWindowDelegate};

wrap_app! {
    pub struct RustcordApp {
        switches: Vec<(String, Option<String>)>,
    }

    impl App {
        fn on_before_command_line_processing(
            &self,
            process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            // Only the browser process (empty process type) gets our switches; CEF
            // forwards the relevant ones to child processes itself.
            let is_browser = process_type.map(|t| t.to_string().is_empty()).unwrap_or(true);
            let Some(command_line) = command_line else { return };
            if !is_browser {
                return;
            }
            // No "Restore pages?" bubble in the Discord window after a crash. Windows Chromium
            // restores on its own are closed by `default_client` below.
            command_line.append_switch(Some(&CefString::from("hide-crash-restore-bubble")));
            for (name, value) in &self.switches {
                let name = CefString::from(name.as_str());
                match value {
                    Some(v) => command_line.append_switch_with_value(Some(&name), Some(&CefString::from(v.as_str()))),
                    None => command_line.append_switch(Some(&name)),
                }
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(RustcordBrowserProcessHandler::new(RefCell::new(None)))
        }
    }
}

wrap_browser_process_handler! {
    struct RustcordBrowserProcessHandler {
        client: RefCell<Option<Client>>,
    }

    impl BrowserProcessHandler {
        /// Browsers Chromium creates by itself (session restore after a crash or kill, Ctrl+N,
        /// "open in new window") get this client, which closes them at once. Without it they
        /// were plain Chromium windows with an address bar and no navigation guard, and CEF
        /// refused to exit until they were closed by hand.
        fn default_client(&self) -> Option<Client> {
            Some(crate::handler::client(Kind::Stray))
        }

        fn on_context_initialized(&self) {
            debug_assert_ne!(currently_on(ThreadId::UI), 0);
            let cfg = config::get();

            *self.client.borrow_mut() = Some(RustcordClient::new(Handler::shared(), Kind::Discord));
            if cfg.settings.tray {
                crate::tray::start(cfg.settings.close_to_tray);
            } else {
                crate::tray::set_status("off (disabled in settings)");
            }
            crate::overlay::start(cfg.settings.overlay.clone());

            let url = CefString::from(cfg.start_url.as_str());
            let browser_settings = BrowserSettings::default();
            let mut client = self.client.borrow().clone();
            let mut view_delegate = RustcordBrowserViewDelegate::new(true);
            let mut extra_info = mod_extra_info(cfg);
            let browser_view = browser_view_create(
                client.as_mut(),
                Some(&url),
                Some(&browser_settings),
                extra_info.as_mut(),
                None,
                Some(&mut view_delegate),
            );

            let show_state = if cfg.settings.start_minimized {
                ShowState::MINIMIZED
            } else {
                ShowState::NORMAL
            };
            let mut window_delegate =
                RustcordWindowDelegate::new(RefCell::new(browser_view), show_state, Role::Main, None);
            window_create_top_level(Some(&mut window_delegate));
            if cfg.open_settings {
                crate::handler::request_settings();
            }
        }
    }
}

/// `prefix` (run first), then the mod bundle if one is enabled, for the renderer.
pub fn script_extra_info(cfg: &config::Config, prefix: &str) -> Option<DictionaryValue> {
    let key = CefString::from(crate::renderer::EXTRA_KEY);
    let dict = mod_extra_info(cfg).or_else(dictionary_value_create)?;
    let mods = if dict.has_key(Some(&key)) == 1 {
        CefString::from(&dict.string(Some(&key))).to_string()
    } else {
        String::new()
    };
    let script = format!("{prefix}\n;{mods}");
    dict.set_string(Some(&key), Some(&CefString::from(script.as_str())));
    Some(dict)
}

/// If a mod client is enabled, read and verify its bundle and pass it to the renderer.
pub fn mod_extra_info(cfg: &config::Config) -> Option<DictionaryValue> {
    use rustcord_core::{mods, paths};
    let client = cfg.settings.mod_client?;
    let custom = cfg.settings.mod_script.as_deref().map(std::path::Path::new);
    let data = paths::data_dir();
    let bundled = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(std::path::Path::to_path_buf));
    let from = mods::source_dir(&data, bundled.as_deref(), client);
    match mods::load_script(from, client, custom) {
        Ok(src) => {
            let dict = dictionary_value_create()?;
            let wrapped = mods::wrap_script(&src);
            dict.set_string(
                Some(&CefString::from(crate::renderer::EXTRA_KEY)),
                Some(&CefString::from(wrapped.as_str())),
            );
            Some(dict)
        }
        Err(e) => {
            eprintln!("rustcord: {} not loaded: {e}", client.name());
            None
        }
    }
}
