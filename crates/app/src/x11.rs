// SPDX-License-Identifier: LGPL-3.0-or-later
//! X11 helpers for the game overlay: the global show/hide hotkey (XGrabKey on the root
//! window) and remembering/restoring the focused window. Wayland has no global hotkey or
//! focus API for ordinary clients, so these report "unsupported" there.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Mutex;
use std::time::Duration;

use rustcord_core::overlay::Hotkey;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

/// Hotkey state for the settings window.
static HOTKEY_STATUS: Mutex<String> = Mutex::new(String::new());

pub fn hotkey_status() -> String {
    HOTKEY_STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set_hotkey_status(s: impl Into<String>) {
    *HOTKEY_STATUS.lock().unwrap_or_else(|e| e.into_inner()) = s.into();
}

fn modmask(hk: &Hotkey) -> u16 {
    let mut m = 0u16;
    if hk.shift {
        m |= u16::from(ModMask::SHIFT);
    }
    if hk.ctrl {
        m |= u16::from(ModMask::CONTROL);
    }
    if hk.alt {
        m |= u16::from(ModMask::M1);
    }
    if hk.super_ {
        m |= u16::from(ModMask::M4);
    }
    m
}

/// Caps Lock and Num Lock must not stop the hotkey, so grab with every combination of them.
/// Key presses closer together than this are auto-repeat of a held shortcut.
const REPEAT_GAP: Duration = Duration::from_millis(400);

const IGNORED: [u16; 4] = [0, 2 /* Lock */, 16 /* Mod2 = NumLock */, 18];

fn keycode_for(conn: &RustConnection, keysym: u32) -> Option<Keycode> {
    let setup = conn.setup();
    let (min, max) = (setup.min_keycode, setup.max_keycode);
    let map = conn
        .get_keyboard_mapping(min, max - min + 1)
        .ok()?
        .reply()
        .ok()?;
    let per = map.keysyms_per_keycode as usize;
    map.keysyms
        .chunks(per.max(1))
        .position(|syms| syms.contains(&keysym))
        .map(|i| min + i as u8)
}

/// Grab `hk` on the root window. Returns the grabbed key, or an error to show the user.
fn grab(conn: &RustConnection, root: Window, hk: &Hotkey) -> Result<(Keycode, u16), String> {
    let key = keycode_for(conn, hk.keysym).ok_or("the key is not on this keyboard layout")?;
    let mods = modmask(hk);
    for extra in IGNORED {
        let ok = conn
            .grab_key(true, root, (mods | extra).into(), key, GrabMode::ASYNC, GrabMode::ASYNC)
            .ok()
            .and_then(|c| c.check().ok())
            .is_some();
        if !ok {
            // All or nothing: release the combinations already grabbed.
            ungrab(conn, root, key, mods);
            return Err("another application already uses this shortcut".into());
        }
    }
    Ok((key, mods))
}

fn ungrab(conn: &RustConnection, root: Window, key: Keycode, mods: u16) {
    for extra in IGNORED {
        let _ = conn.ungrab_key(key, root, (mods | extra).into());
    }
    let _ = conn.flush();
}

/// Serve the overlay hotkey on its own thread. `rx` delivers the hotkey to grab (`None`
/// releases it). `on_press` runs on this thread for every press.
pub fn spawn_hotkey(rx: Receiver<Option<Hotkey>>, on_press: fn()) {
    let spawned = std::thread::Builder::new()
        .name("rustcord-hotkey".into())
        .spawn(move || {
            let mut wanted: Option<Hotkey> = None;
            loop {
                // Idle (no hotkey): block until one is configured.
                while wanted.is_none() {
                    match rx.recv() {
                        Ok(h) => wanted = h,
                        Err(_) => return,
                    }
                }
                let Ok((conn, screen)) = x11rb::connect(None) else {
                    set_hotkey_status("unavailable: global hotkeys need an X11 session");
                    wanted = None;
                    continue;
                };
                let root = conn.setup().roots[screen].root;
                let hk = wanted.expect("checked above");
                let mut last_press: Option<std::time::Instant> = None;
                let grabbed = match grab(&conn, root, &hk) {
                    Ok(g) => {
                        set_hotkey_status("active");
                        Some(g)
                    }
                    Err(e) => {
                        set_hotkey_status(format!("not active: {e}"));
                        None
                    }
                };
                // Serve until the hotkey changes. X has no way to wake a blocking read from
                // another thread, so poll the channel every 100 ms while a hotkey is set.
                loop {
                    while let Ok(Some(ev)) = conn.poll_for_event() {
                        // Holding the keys auto-repeats KeyPress: act on the first only.
                        if let Event::KeyPress(_) = ev {
                            if last_press.is_none_or(|t| t.elapsed() > REPEAT_GAP) {
                                on_press();
                            }
                            last_press = Some(std::time::Instant::now());
                        }
                    }
                    match rx.try_recv() {
                        Ok(h) => {
                            if let Some((key, mods)) = grabbed {
                                ungrab(&conn, root, key, mods);
                            }
                            if h.is_none() {
                                set_hotkey_status("off");
                            }
                            wanted = h;
                            break;
                        }
                        Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(100)),
                        Err(TryRecvError::Disconnected) => return,
                    }
                }
            }
        });
    if let Err(e) = spawned {
        set_hotkey_status(format!("unavailable: {e}"));
    }
}

fn net_active_window(conn: &RustConnection) -> Option<Atom> {
    Some(
        conn.intern_atom(false, b"_NET_ACTIVE_WINDOW")
            .ok()?
            .reply()
            .ok()?
            .atom,
    )
}

/// The window that has focus now (EWMH `_NET_ACTIVE_WINDOW`), if the WM publishes it.
pub fn active_window() -> Option<u32> {
    let (conn, screen) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots[screen].root;
    let atom = net_active_window(&conn)?;
    let reply = conn
        .get_property(false, root, atom, AtomEnum::WINDOW, 0, 1)
        .ok()?
        .reply()
        .ok()?;
    let win = reply.value32()?.next().filter(|w| *w != 0);
    win
}

/// `win`'s rectangle in root (screen) coordinates.
pub fn window_rect(win: u32) -> Option<(i32, i32, i32, i32)> {
    let (conn, screen) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots[screen].root;
    let g = conn.get_geometry(win).ok()?.reply().ok()?;
    let t = conn.translate_coordinates(win, root, 0, 0).ok()?.reply().ok()?;
    Some((t.dst_x as i32, t.dst_y as i32, g.width as i32, g.height as i32))
}

/// Ask the window manager to give focus back to `win` (a game the overlay just covered).
pub fn activate(win: u32) {
    let Ok((conn, screen)) = x11rb::connect(None) else { return };
    let root = conn.setup().roots[screen].root;
    let Some(atom) = net_active_window(&conn) else { return };
    // Source indication 2 = pager/tool, which focus-stealing prevention lets through.
    let msg = ClientMessageEvent::new(32, win, atom, [2u32, x11rb::CURRENT_TIME, 0, 0, 0]);
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    let _ = conn.send_event(false, root, mask, msg);
    let _ = conn.flush();
}
