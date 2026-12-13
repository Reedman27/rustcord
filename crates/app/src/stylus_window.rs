// SPDX-License-Identifier: LGPL-3.0-or-later
//! The Stylus window: one Rustcord window for the bundled Stylus extension's manager and editor,
//! finding themes on userstyles.world and installing `.user.css` files. Styles Stylus applies
//! show in the Discord windows (main and overlay). See `rustcord_core::stylus` for what the
//! window may load; everything else opens in the system browser.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

use cef::*;
use rustcord_core::stylus;

use crate::handler::{self, Kind};
use crate::window::{Role, RustcordWindowDelegate};

/// Set at startup when the extension was found and passed to Chromium.
pub static LOADED: AtomicBool = AtomicBool::new(false);

/// UI thread. Show `url` (default: the Stylus manager) in the Stylus window, opening it if
/// needed. Does nothing if Stylus is not loaded.
pub fn open(url: Option<&str>) {
    if !LOADED.load(Ordering::SeqCst) {
        eprintln!("rustcord: Stylus is not loaded (turned off in settings, or not bundled)");
        return;
    }
    let url = url.map_or_else(|| stylus::page_url("manage.html"), str::to_string);
    if let Some(b) = handler::stylus_browser() {
        if let Some(frame) = b.main_frame() {
            frame.load_url(Some(&CefString::from(url.as_str())));
        }
        if let Some(w) = handler::window_of(&b) {
            if w.is_minimized() == 1 {
                w.restore();
            }
            w.show();
            w.activate();
            w.bring_to_top();
        }
        return;
    }
    let mut client = handler::client(Kind::Stylus);
    let browser_view = browser_view_create(
        Some(&mut client),
        Some(&CefString::from(url.as_str())),
        Some(&BrowserSettings::default()),
        None,
        None,
        None,
    );
    let mut delegate =
        RustcordWindowDelegate::new(RefCell::new(browser_view), ShowState::NORMAL, Role::Stylus, None);
    window_create_top_level(Some(&mut delegate));
}
