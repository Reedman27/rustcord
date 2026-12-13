// SPDX-License-Identifier: LGPL-3.0-or-later
//! Game overlay settings and the pure parts of the overlay: hotkey parsing and placement.
//!
//! The CEF frontend's overlay is a *desktop overlay window*: an always-on-top, frameless
//! Discord window placed in a corner of the screen. It is not injected into games (no graphics
//! hooking, no `LD_PRELOAD`, no Vulkan layer), so it only shows over games the window manager
//! stacks below it, which normally means windowed or borderless games.

use serde::{Deserialize, Serialize};

pub const MIN_SIZE: i32 = 240;
pub const MAX_SIZE: i32 = 4096;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlaySettings {
    /// Master switch. On by default: nothing is shown until the hotkey or a game asks.
    pub enabled: bool,
    /// Global hotkey that shows or hides the overlay (X11 only), e.g. `Ctrl+Shift+O`.
    /// Empty disables the hotkey.
    pub hotkey: String,
    /// Show the overlay while a known game is running and hide it when the game exits.
    /// Uses the game list from `rustcord rpc update-games`.
    pub show_with_game: bool,
    /// `top-left`, `top-right`, `bottom-left` or `bottom-right` of the screen the main window
    /// is on.
    pub position: Corner,
    pub width: i32,
    pub height: i32,
}

impl Default for OverlaySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            hotkey: "Ctrl+Shift+O".into(),
            show_with_game: true,
            position: Corner::TopRight,
            width: 420,
            height: 600,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub const ALL: [&'static str; 4] = ["top-left", "top-right", "bottom-left", "bottom-right"];

    pub fn name(self) -> &'static str {
        match self {
            Corner::TopLeft => "top-left",
            Corner::TopRight => "top-right",
            Corner::BottomLeft => "bottom-left",
            Corner::BottomRight => "bottom-right",
        }
    }

    pub fn parse(s: &str) -> Option<Corner> {
        match s {
            "top-left" => Some(Corner::TopLeft),
            "top-right" => Some(Corner::TopRight),
            "bottom-left" => Some(Corner::BottomLeft),
            "bottom-right" => Some(Corner::BottomRight),
            _ => None,
        }
    }
}

/// Gap between the overlay and the edge of the work area, in DIP.
pub const MARGIN: i32 = 24;

/// Overlay bounds `(x, y, w, h)` inside a work area, clamped so it always fits.
pub fn place(corner: Corner, w: i32, h: i32, area: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let (ax, ay, aw, ah) = area;
    let w = w.min(aw - 2 * MARGIN).max(MIN_SIZE.min(aw));
    let h = h.min(ah - 2 * MARGIN).max(MIN_SIZE.min(ah));
    let left = ax + MARGIN.min((aw - w).max(0));
    let top = ay + MARGIN.min((ah - h).max(0));
    let right = (ax + aw - w - MARGIN).max(ax);
    let bottom = (ay + ah - h - MARGIN).max(ay);
    match corner {
        Corner::TopLeft => (left, top, w, h),
        Corner::TopRight => (right, top, w, h),
        Corner::BottomLeft => (left, bottom, w, h),
        Corner::BottomRight => (right, bottom, w, h),
    }
}

/// A parsed global hotkey: modifier flags and an X11 keysym.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub super_: bool,
    pub keysym: u32,
}

/// Parse `Ctrl+Shift+O`, `Super+F9`, `Alt+grave`. At least one modifier is required unless the
/// key is a function key, so a plain letter can never be grabbed away from every application.
pub fn parse_hotkey(s: &str) -> Result<Hotkey, String> {
    let mut hk = Hotkey { ctrl: false, shift: false, alt: false, super_: false, keysym: 0 };
    let parts: Vec<&str> = s.split('+').map(str::trim).collect();
    let (key, mods) = parts.split_last().ok_or("empty hotkey")?;
    for m in mods {
        match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => hk.ctrl = true,
            "shift" => hk.shift = true,
            "alt" => hk.alt = true,
            "super" | "win" | "meta" => hk.super_ = true,
            other => return Err(format!("unknown modifier `{other}` (use Ctrl, Shift, Alt, Super)")),
        }
    }
    let k = key.to_ascii_lowercase();
    let mut function_key = false;
    hk.keysym = if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() {
        k.as_bytes()[0] as u32 // XK_a..XK_z, XK_0..XK_9 equal ASCII
    } else if let Some(n) = k.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        if !(1..=12).contains(&n) {
            return Err("function keys are F1 to F12".into());
        }
        function_key = true;
        0xffbe + n - 1 // XK_F1
    } else {
        match k.as_str() {
            "grave" | "`" => 0x60,
            "space" => 0x20,
            "tab" => 0xff09,
            "home" => 0xff50,
            "end" => 0xff57,
            "insert" => 0xff63,
            "pause" => 0xff13,
            _ => return Err(format!("unsupported key `{key}` (use a letter, digit, F1-F12, grave, space, tab, home, end, insert or pause)")),
        }
    };
    if !function_key && !(hk.ctrl || hk.alt || hk.super_ || hk.shift) {
        return Err("add a modifier (Ctrl, Shift, Alt or Super), or use F1-F12".into());
    }
    Ok(hk)
}

/// Validate and set one `overlay.*` key (`key` without the prefix).
pub fn set(o: &mut OverlaySettings, key: &str, value: &str) -> Result<(), String> {
    match key {
        "enabled" => o.enabled = crate::edit::parse_bool(value)?,
        "show_with_game" => o.show_with_game = crate::edit::parse_bool(value)?,
        "hotkey" => {
            let v = value.trim();
            if !v.is_empty() && v != "none" {
                parse_hotkey(v)?;
                o.hotkey = v.to_string();
            } else {
                o.hotkey = String::new();
            }
        }
        "position" => {
            o.position = Corner::parse(value)
                .ok_or_else(|| format!("position must be one of {}", Corner::ALL.join(", ")))?
        }
        "width" | "height" => {
            let n: i32 = value
                .trim()
                .parse()
                .map_err(|_| format!("{key} must be a number of pixels"))?;
            if !(MIN_SIZE..=MAX_SIZE).contains(&n) {
                return Err(format!("{key} must be between {MIN_SIZE} and {MAX_SIZE}"));
            }
            if key == "width" {
                o.width = n
            } else {
                o.height = n
            }
        }
        _ => return Err(format!("unknown key `overlay.{key}`")),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys() {
        let h = parse_hotkey("Ctrl+Shift+O").unwrap();
        assert!(h.ctrl && h.shift && !h.alt && !h.super_);
        assert_eq!(h.keysym, b'o' as u32);
        assert_eq!(parse_hotkey("F9").unwrap().keysym, 0xffbe + 8);
        assert_eq!(parse_hotkey("super+grave").unwrap().keysym, 0x60);
        assert!(parse_hotkey("O").is_err());
        assert!(parse_hotkey("Hyper+O").is_err());
        assert!(parse_hotkey("Ctrl+F13").is_err());
        assert!(parse_hotkey("Ctrl+Escape").is_err());
    }

    #[test]
    fn placement_fits_work_area() {
        let area = (0, 0, 1920, 1080);
        assert_eq!(place(Corner::TopLeft, 420, 600, area), (24, 24, 420, 600));
        assert_eq!(place(Corner::BottomRight, 420, 600, area), (1476, 456, 420, 600));
        // Second monitor with an offset origin.
        assert_eq!(place(Corner::TopRight, 420, 600, (1920, 0, 1920, 1080)), (3396, 24, 420, 600));
        // Too big for a small screen: shrunk, still inside.
        let (x, y, w, h) = place(Corner::BottomLeft, 4000, 4000, (0, 0, 800, 600));
        assert!(x >= 0 && y >= 0 && x + w <= 800 && y + h <= 600);
    }

    #[test]
    fn set_validates() {
        let mut o = OverlaySettings::default();
        set(&mut o, "enabled", "on").unwrap();
        set(&mut o, "position", "bottom-left").unwrap();
        set(&mut o, "width", "500").unwrap();
        set(&mut o, "hotkey", "none").unwrap();
        assert!(o.enabled && o.position == Corner::BottomLeft && o.width == 500 && o.hotkey.is_empty());
        assert!(set(&mut o, "width", "10").is_err());
        assert!(set(&mut o, "position", "middle").is_err());
        assert!(set(&mut o, "hotkey", "Q").is_err());
        assert_eq!(o.width, 500);
    }

    #[test]
    fn old_settings_files_still_load() {
        let s: crate::settings::Settings = serde_json::from_str(r#"{"tray":false}"#).unwrap();
        assert_eq!(s.overlay, OverlaySettings::default());
    }
}

/// Runs first in the overlay's page (before Discord's scripts). The overlay is a second Discord
/// session on the same account, and a voice join from it (Discord's own "rejoin the last
/// channel" on load, or a click) moves the call away from the main window ("connected at
/// another location"). So the overlay never sends gateway opcode 4 (Voice State Update):
/// voice stays in the main window. Text chat, reading and everything else work as normal.
pub const VOICE_GUARD: &str = r#"(()=>{
  const send = WebSocket.prototype.send;
  WebSocket.prototype.send = function (data) {
    if (typeof data === 'string' && /gateway/.test(this.url || '') && data.indexOf('"op":4') !== -1) {
      try {
        if (JSON.parse(data).op === 4) {
          console.info('[rustcord] overlay: voice join blocked (voice stays in the main window)');
          return;
        }
      } catch (e) {}
    }
    return send.call(this, data);
  };
})();
"#;

#[cfg(test)]
mod voice_guard_tests {
    #[test]
    fn guard_targets_op4_only() {
        let g = super::VOICE_GUARD;
        assert!(g.contains("WebSocket.prototype.send"));
        assert!(g.contains("JSON.parse(data).op === 4"));
        assert!(g.contains("return send.call(this, data)"));
    }
}
