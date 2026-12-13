// SPDX-License-Identifier: LGPL-3.0-or-later
//! System tray. Two protocols, one icon:
//!
//! * StatusNotifierItem over D-Bus (`ksni`): KDE, GNOME with AppIndicator, waybar, xfce4-panel,
//!   and anything else that runs a `org.kde.StatusNotifierWatcher`.
//! * XEmbed system tray (`xembed.rs`): the older X11 protocol used by docks and stand-alone
//!   trays such as wmsystemtray (Window Maker), stalonetray, trayer and fbpanel.
//!
//! The thread tries SNI first and XEmbed second, once a second for up to 30 seconds (the app
//! may autostart before the panel). Exactly one icon is ever registered. If neither host
//! appears, Rustcord says so on stderr and keeps running without a tray; settings stay
//! reachable through the main window (gear button, Ctrl+,) and `rustcord --settings`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ksni::blocking::TrayMethods;
use ksni::menu::StandardItem;
use ksni::{Icon, MenuItem};
use rustcord_core::icon;

use crate::{handler, xembed};

/// True while a tray icon is registered with a host (close-to-tray and hiding depend on it).
pub static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Live copy of the `close_to_tray` setting (the settings window can change it).
pub static CLOSE_TO_TRAY: AtomicBool = AtomicBool::new(false);
/// Human-readable tray state for the settings window.
static STATUS: Mutex<&'static str> = Mutex::new("starting");

const WAIT: Duration = Duration::from_secs(30);
const RETRY: Duration = Duration::from_secs(1);
pub const ACCENT: [u8; 3] = [0x58, 0x65, 0xf2];

pub fn status() -> &'static str {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_status(s: &'static str) {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = s;
}

/// The tray menu, shared by both protocols.
pub const MENU: [&str; 5] = [
    "Open Rustcord",
    "Open Settings",
    "Themes (Stylus)",
    "Show/Hide Main Window",
    "Exit Rustcord",
];

pub fn activate_menu(index: usize) {
    match index {
        0 => handler::request_show(),
        1 => handler::request_settings(),
        2 => handler::request_stylus(),
        3 => handler::request_toggle_main(),
        4 => handler::request_quit(),
        _ => {}
    }
}

struct RustcordTray;

impl ksni::Tray for RustcordTray {
    fn id(&self) -> String {
        "rustcord".into()
    }

    fn title(&self) -> String {
        "Rustcord".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        // Every size; the tray host picks the best fit.
        icon::argb_all()
            .into_iter()
            .map(|(s, data)| Icon { width: s as i32, height: s as i32, data })
            .collect()
    }

    // Left click: open (show and raise) the main window.
    fn activate(&mut self, _x: i32, _y: i32) {
        handler::request_show();
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> = Vec::new();
        for (i, label) in MENU.iter().enumerate() {
            if i == MENU.len() - 1 {
                items.push(MenuItem::Separator);
            }
            items.push(
                StandardItem {
                    label: (*label).into(),
                    icon_name: if i == MENU.len() - 1 { "application-exit".into() } else { String::new() },
                    activate: Box::new(move |_| activate_menu(i)),
                    ..Default::default()
                }
                .into(),
            );
        }
        items
    }
}

/// Start the tray on a background thread. Returns immediately.
pub fn start(close_to_tray: bool) {
    CLOSE_TO_TRAY.store(close_to_tray, Ordering::SeqCst);
    let spawned = std::thread::Builder::new()
        .name("rustcord-tray".into())
        .spawn(|| {
            let deadline = Instant::now() + WAIT;
            loop {
                if let Ok(handle) = RustcordTray.spawn() {
                    ACTIVE.store(true, Ordering::SeqCst);
                    set_status("active (StatusNotifierItem)");
                    // The tray lives as long as the handle; keep it for the process lifetime.
                    let _keep = handle;
                    loop {
                        std::thread::park();
                    }
                }
                if xembed::manager_present() {
                    // Blocks while docked, re-docks if the tray restarts.
                    match xembed::run() {
                        Ok(()) => return,
                        Err(e) => eprintln!("rustcord: XEmbed tray failed: {e}"),
                    }
                }
                if Instant::now() >= deadline {
                    set_status("unavailable: no tray host found");
                    eprintln!(
                        "rustcord: no system tray found (neither a StatusNotifierItem host nor an \
                         XEmbed system tray such as wmsystemtray or stalonetray). Running without a \
                         tray icon; open settings with the gear button, Ctrl+, or `rustcord --settings`."
                    );
                    return;
                }
                std::thread::sleep(RETRY);
            }
        });
    if let Err(e) = spawned {
        set_status("unavailable: could not start the tray thread");
        eprintln!("rustcord: could not start tray thread: {e}");
    }
}
