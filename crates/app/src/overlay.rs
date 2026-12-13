// SPDX-License-Identifier: LGPL-3.0-or-later
//! Game overlay: a *desktop overlay window*. Discord in a small frameless window that stays
//! above other windows, placed in a corner of the screen the main window is on.
//!
//! What it is not: it is not drawn inside the game. There is no graphics-API hooking, no
//! `LD_PRELOAD`, no Vulkan layer and nothing that touches the game process, so anti-cheat is not
//! involved. It shows over games the window manager stacks below an always-on-top window
//! (windowed and usually borderless games). An exclusive-fullscreen game, or one the WM puts
//! in a fullscreen layer above "always on top", will cover it.
//!
//! Controls: the settings window (Game Overlay section), a global hotkey on X11, and an optional
//! "show while a game runs" mode that uses the same game list as Rich Presence detection.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use cef::*;
use rustcord_core::overlay::{self as core_overlay, OverlaySettings};
use rustcord_core::{games, nav, paths, rpc};

use crate::handler::{self, Kind};
use crate::window::{RustcordWindowDelegate, Role};
use crate::{config, ui, x11};

static LIVE: Mutex<Option<OverlaySettings>> = Mutex::new(None);
static HOTKEY_TX: Mutex<Option<Sender<Option<core_overlay::Hotkey>>>> = Mutex::new(None);
/// The overlay was shown by game detection (so game exit may hide it again).
static AUTO_SHOWN: AtomicBool = AtomicBool::new(false);
static GAME_STATUS: Mutex<String> = Mutex::new(String::new());
/// Focus guard: while set, focus taken by the overlay is handed back to this window (the game)
/// until the deadline. Chromium and the Discord page activate a new window several times while
/// it loads, so one hand-back is not enough.
static FOCUS_GUARD: Mutex<Option<(u32, Instant)>> = Mutex::new(None);
/// Longest the guard runs after the overlay is shown; and how long it continues after the
/// overlay's page has finished loading.
const GUARD_MAX: Duration = Duration::from_secs(30);
const GUARD_AFTER_LOAD: Duration = Duration::from_secs(8);

const GAME_POLL: Duration = Duration::from_secs(5);

pub fn settings() -> OverlaySettings {
    LIVE.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

pub fn game_status() -> String {
    GAME_STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set_game_status(s: impl Into<String>) {
    *GAME_STATUS.lock().unwrap_or_else(|e| e.into_inner()) = s.into();
}

/// Start the hotkey and game-watch threads. Called once at startup; they idle while the
/// overlay is off.
pub fn start(initial: OverlaySettings) {
    let (tx, rx) = std::sync::mpsc::channel();
    x11::spawn_hotkey(rx, toggle_from_hotkey);
    *HOTKEY_TX.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    spawn_game_watch();
    apply(initial);
}

/// New overlay settings (startup or the settings window). Thread-safe.
pub fn apply(new: OverlaySettings) {
    let hotkey = if new.enabled && !new.hotkey.is_empty() {
        core_overlay::parse_hotkey(&new.hotkey).ok()
    } else {
        None
    };
    *LIVE.lock().unwrap_or_else(|e| e.into_inner()) = Some(new.clone());
    if let Some(tx) = HOTKEY_TX.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = tx.send(hotkey);
    }
    ui::run(move || {
        if !new.enabled {
            close();
        } else if let Some(w) = overlay_window() {
            // Move/resize a visible overlay right away.
            if w.is_visible() == 1 {
                if let Some(b) = bounds(&new) {
                    w.set_bounds(Some(&b));
                }
            }
        }
    });
}

fn overlay_window() -> Option<Window> {
    handler::window_of(&handler::overlay_browser()?)
}

/// Overlay bounds on the screen of the focused window (the game, normally; its work area, so
/// panels and docks that reserve space are respected). Falls back to the main window's screen.
fn bounds(o: &OverlaySettings) -> Option<Rect> {
    let focused = x11::active_window()
        .and_then(x11::window_rect)
        .and_then(|(x, y, width, height)| {
            display_get_matching_bounds(Some(&Rect { x, y, width, height }), 0)
        });
    let display = focused
        .or_else(|| handler::main_window().and_then(|w| w.display()))
        .or_else(display_get_primary)?;
    let a = display.work_area();
    let (x, y, width, height) =
        core_overlay::place(o.position, o.width, o.height, (a.x, a.y, a.width, a.height));
    Some(Rect { x, y, width, height })
}

/// UI thread. Show the overlay (creating it on first use). `keep_focus`: keep focus on the
/// window that has it (used when a game starts, so the game keeps keyboard and mouse).
fn show(keep_focus: bool) {
    let o = settings();
    if !o.enabled {
        return;
    }
    let guard = if keep_focus {
        x11::active_window().map(|w| (w, Instant::now() + GUARD_MAX))
    } else {
        None
    };
    let start_guard = guard.is_some();
    *FOCUS_GUARD.lock().unwrap_or_else(|e| e.into_inner()) = guard;
    if let Some(w) = overlay_window() {
        if let Some(b) = bounds(&o) {
            w.set_bounds(Some(&b));
        }
        w.show();
        // After show: Chromium's X11 backend drops always-on-top set on an unmapped window.
        w.set_always_on_top(1);
        w.bring_to_top();
    } else {
        create(&o);
    }
    if start_guard {
        spawn_focus_guard();
    }
}

/// Hand focus back to the guarded window whenever something else has it, until the guard
/// expires. Off the UI thread: each check opens a short X connection.
fn spawn_focus_guard() {
    let _ = std::thread::Builder::new()
        .name("rustcord-overlay-focus".into())
        .spawn(|| loop {
            std::thread::sleep(Duration::from_millis(250));
            let guard = *FOCUS_GUARD.lock().unwrap_or_else(|e| e.into_inner());
            let Some((win, until)) = guard else { return };
            if Instant::now() >= until {
                *FOCUS_GUARD.lock().unwrap_or_else(|e| e.into_inner()) = None;
                return;
            }
            if x11::active_window() != Some(win) {
                x11::activate(win);
            }
        });
}

/// UI thread. The overlay's Discord page finished loading: end the focus guard shortly.
pub fn on_loaded() {
    if let Some((_, until)) = FOCUS_GUARD.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        *until = (*until).min(Instant::now() + GUARD_AFTER_LOAD);
    }
}

fn create(o: &OverlaySettings) {
    let mut client = handler::client(Kind::Overlay);
    let url = nav::deep_link_url(config::get().settings.branch, None);
    // Same client mod as the main window (themes, plugins), after the voice guard.
    let mut extra_info = crate::browser_process::script_extra_info(
        config::get(),
        rustcord_core::overlay::VOICE_GUARD,
    );
    let browser_view = browser_view_create(
        Some(&mut client),
        Some(&CefString::from(url.as_str())),
        Some(&BrowserSettings::default()),
        extra_info.as_mut(),
        None,
        None,
    );
    let mut delegate = RustcordWindowDelegate::new(
        RefCell::new(browser_view),
        ShowState::NORMAL,
        Role::Overlay,
        bounds(o),
    );
    window_create_top_level(Some(&mut delegate));
}

fn hide() {
    *FOCUS_GUARD.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if let Some(w) = overlay_window() {
        w.hide();
    }
}

/// UI thread. Close the overlay browser (overlay disabled). Discord is unloaded.
fn close() {
    AUTO_SHOWN.store(false, Ordering::SeqCst);
    *FOCUS_GUARD.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if let Some(host) = handler::overlay_browser().and_then(|b| b.host()) {
        host.close_browser(1);
    }
}

fn toggle_from_hotkey() {
    ui::run(|| {
        AUTO_SHOWN.store(false, Ordering::SeqCst);
        match overlay_window() {
            Some(w) if w.is_visible() == 1 => hide(),
            _ => show(false),
        }
    });
}

fn game_db_path() -> PathBuf {
    rpc::detectable_path(&paths::data_dir())
}

/// Poll `/proc` for known games while "show while a game runs" is on. Shows the overlay when the
/// first game starts and hides it when the last one exits (unless the user toggled it since).
fn spawn_game_watch() {
    let _ = std::thread::Builder::new()
        .name("rustcord-overlay-games".into())
        .spawn(|| {
            let mut db: Option<games::Db> = None;
            let mut fetched = false;
            let mut was_running = false;
            loop {
                std::thread::sleep(GAME_POLL);
                let o = settings();
                if !(o.enabled && o.show_with_game) {
                    set_game_status("off");
                    was_running = false;
                    continue;
                }
                if db.is_none() {
                    db = games::Db::load(&game_db_path()).filter(|d| !d.is_empty());
                    // No list yet: fetch Discord's public list once per run (what
                    // `rustcord rpc update-games` does), so the default setting works.
                    if db.is_none() && !fetched {
                        fetched = true;
                        set_game_status("downloading Discord's list of known games");
                        match crate::mods_cli::update_games() {
                            Ok(_) => db = games::Db::load(&game_db_path()).filter(|d| !d.is_empty()),
                            Err(e) => eprintln!("rustcord: could not download the game list: {e}"),
                        }
                    }
                    if db.is_none() {
                        set_game_status(
                            "waiting for the game list: run `rustcord rpc update-games` once",
                        );
                        continue;
                    }
                }
                let running = games::scan(std::path::Path::new("/proc"), db.as_ref().unwrap());
                let names: Vec<String> = running.iter().map(|r| r.game.name.clone()).collect();
                set_game_status(if names.is_empty() {
                    "watching: no known game running".to_string()
                } else {
                    format!("watching: {} running", names.join(", "))
                });
                let now = !running.is_empty();
                if now && !was_running {
                    ui::run(|| {
                        let hidden = overlay_window().is_none_or(|w| w.is_visible() != 1);
                        if hidden {
                            AUTO_SHOWN.store(true, Ordering::SeqCst);
                            show(true);
                        }
                    });
                } else if !now && was_running {
                    ui::run(|| {
                        if AUTO_SHOWN.swap(false, Ordering::SeqCst) {
                            hide();
                        }
                    });
                }
                was_running = now;
            }
        });
}
