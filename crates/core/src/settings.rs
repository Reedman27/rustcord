// SPDX-FileCopyrightText: 2026 Reedman27
// SPDX-License-Identifier: LGPL-3.0-or-later
//! User settings and window state, stored as JSON with atomic writes.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::mods::ModClient;
use crate::nav::Branch;
use crate::notify::NotifySettings;

pub const MIN_WIDTH: i32 = 940;
pub const MIN_HEIGHT: i32 = 500;
pub const DEFAULT_WIDTH: i32 = 1280;
pub const DEFAULT_HEIGHT: i32 = 720;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Which Discord web app to load.
    pub branch: Branch,
    /// Start with the window minimized.
    pub start_minimized: bool,
    /// Keep Chromium timers and renderers running while the window is hidden or
    /// covered, so voice and notifications do not stall (same as Vesktop).
    pub disable_background_throttling: bool,
    /// Chromium sandbox. Turn off only if the sandbox cannot start on your system.
    pub sandbox: bool,
    /// Extra Chromium switches, `name` or `name=value`, without leading dashes.
    pub extra_switches: Vec<String>,
    /// Show a system tray icon (StatusNotifierItem) when a tray host is available.
    pub tray: bool,
    /// Closing the window hides it to the tray instead of quitting. Only takes effect
    /// while the tray is actually registered, so the app can never become unreachable.
    pub close_to_tray: bool,
    /// Enabled theme names (files in `<config>/themes/<name>.css`), applied in order.
    pub themes: Vec<String>,
    /// Accent colour as `#rgb`, `#rrggbb` or `#rrggbbaa`, exposed as `--rustcord-accent`.
    pub accent_color: Option<String>,
    /// Force `dark` or `light` color-scheme; `None` follows Discord.
    pub color_scheme: Option<String>,
    /// Opt-in: load Vencord or Equicord (installed with `rustcord mods install`).
    /// Off by default; modifying the Discord client is against Discord's terms.
    pub mod_client: Option<ModClient>,
    /// Path to your own build of the selected client (e.g. with userplugins), used
    /// instead of the installed bundle.
    pub mod_script: Option<String>,
    /// Rich Presence: accept games on `$XDG_RUNTIME_DIR/discord-ipc-N` and feed the
    /// Vencord/Equicord "WebRichPresence (arRPC)" plugin on 127.0.0.1:1337.
    pub rpc: bool,
    /// Opt-in: detect running games and show them as "Playing ...". Needs
    /// `rustcord rpc update-games` once to download Discord's list of known games.
    pub rpc_detect_games: bool,
    /// Extra exact web origins (e.g. `https://game.example`) allowed to set a presence over the
    /// browser RPC websocket (127.0.0.1:6463). Discord's own origins are always allowed;
    /// native tools send no origin and are always allowed.
    pub rpc_browser_origins: Vec<String>,
    /// Qt frontend only: while a mod client is enabled, or an enabled theme / quick.css loads
    /// remote assets (`@import url(https://...)`), bypass Discord's CSP through a
    /// loopback DevTools port so online themes load. Turn off to avoid opening that port.
    pub mod_csp_bypass: bool,
    /// Which servers may notify, and unread badges (Qt frontend).
    pub notifications: NotifySettings,
    /// Online themes: https links to CSS, loaded live like Vencord's "Online Themes".
    pub online_themes: Vec<String>,
    /// Enabled user plugins (files in `<config>/plugins/<name>.js`), run in order.
    pub plugins: Vec<String>,
    /// Spell checking in text fields (Qt frontend; needs Chromium `.bdic` dictionaries).
    pub spellcheck: bool,
    /// Spell-check languages such as `en-US`; empty means the system language.
    pub spellcheck_languages: Vec<String>,
    /// Page zoom factor, 0.5 to 3.0 (Ctrl+= / Ctrl+- / Ctrl+0 change it).
    pub zoom: f64,
    /// GPU acceleration. Turn off if the window stays black or flickers.
    pub hardware_acceleration: bool,
    /// Allow the developer tools (Ctrl+Shift+I). Off by default: "paste this into the
    /// console" is a common way to steal Discord accounts.
    pub devtools: bool,
}

pub const MIN_ZOOM: f64 = 0.5;
pub const MAX_ZOOM: f64 = 3.0;

impl Default for Settings {
    fn default() -> Self {
        Self {
            branch: Branch::Stable,
            start_minimized: false,
            disable_background_throttling: true,
            sandbox: true,
            extra_switches: Vec::new(),
            tray: true,
            close_to_tray: false,
            themes: Vec::new(),
            accent_color: None,
            color_scheme: None,
            mod_client: None,
            mod_script: None,
            rpc: true,
            rpc_detect_games: false,
            rpc_browser_origins: Vec::new(),
            mod_csp_bypass: true,
            notifications: NotifySettings::default(),
            online_themes: Vec::new(),
            plugins: Vec::new(),
            spellcheck: true,
            spellcheck_languages: Vec::new(),
            zoom: 1.0,
            hardware_acceleration: true,
            devtools: false,
        }
    }
}

impl Settings {
    /// Chromium switches implied by these settings, as `(name, optional value)`.
    pub fn chromium_switches(&self) -> Vec<(String, Option<String>)> {
        let mut out: Vec<(String, Option<String>)> = Vec::new();
        if self.disable_background_throttling {
            for s in [
                "disable-background-timer-throttling",
                "disable-renderer-backgrounding",
                "disable-backgrounding-occluded-windows",
            ] {
                out.push((s.to_string(), None));
            }
        }
        if !self.hardware_acceleration {
            for s in ["disable-gpu", "disable-gpu-compositing"] {
                out.push((s.to_string(), None));
            }
        }
        for raw in &self.extra_switches {
            let raw = raw.trim().trim_start_matches('-');
            if raw.is_empty() {
                continue;
            }
            match raw.split_once('=') {
                Some((k, v)) if valid_switch_name(k) => {
                    out.push((k.to_string(), Some(v.to_string())))
                }
                None if valid_switch_name(raw) => out.push((raw.to_string(), None)),
                _ => {}
            }
        }
        out
    }
}

impl Settings {
    /// Zoom factor clamped to the supported range (a hand-edited file may hold anything).
    pub fn zoom_factor(&self) -> f64 {
        if self.zoom.is_finite() {
            self.zoom.clamp(MIN_ZOOM, MAX_ZOOM)
        } else {
            1.0
        }
    }

    /// Spell-check languages to use: the configured ones, else the system language from
    /// `LC_ALL` / `LC_MESSAGES` / `LANG` (`de_DE.UTF-8` becomes `de-DE`), else `en-US`.
    pub fn spellcheck_langs(&self, env: impl Fn(&str) -> Option<String>) -> Vec<String> {
        let configured: Vec<String> = self
            .spellcheck_languages
            .iter()
            .filter(|l| valid_language(l))
            .cloned()
            .collect();
        if !configured.is_empty() {
            return configured;
        }
        let sys = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|k| env(k))
            .find(|v| !v.is_empty())
            .and_then(|v| {
                let base = v.split(['.', '@']).next().unwrap_or("").replace('_', "-");
                (valid_language(&base) && base != "C" && base != "POSIX").then_some(base)
            });
        vec![sys.unwrap_or_else(|| "en-US".into())]
    }
}

/// `en`, `en-US`, `pt-BR`: letters, optional `-` region. Used as a dictionary file name.
pub fn valid_language(l: &str) -> bool {
    let mut parts = l.split('-');
    let lang = parts.next().unwrap_or("");
    let region = parts.next();
    parts.next().is_none()
        && (2..=3).contains(&lang.len())
        && lang.chars().all(|c| c.is_ascii_alphabetic())
        && region.is_none_or(|r| {
            (2..=3).contains(&r.len()) && r.chars().all(|c| c.is_ascii_alphanumeric())
        })
}

fn valid_switch_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            maximized: false,
        }
    }
}

impl WindowState {
    /// True if enough of this window (at least 100x50 px) overlaps the screen rectangle, so a
    /// position saved on a monitor that is gone is not restored off-screen.
    pub fn overlaps_screen(&self, sx: i32, sy: i32, sw: i32, sh: i32) -> bool {
        let (Some(x), Some(y)) = (self.x, self.y) else {
            return false;
        };
        let w = (x.saturating_add(self.width)).min(sx.saturating_add(sw)) - x.max(sx);
        let h = (y.saturating_add(self.height)).min(sy.saturating_add(sh)) - y.max(sy);
        w >= 100 && h >= 50
    }

    /// Clamp sizes to sane values so a corrupt state file cannot create a 1x1 window.
    pub fn sanitized(mut self) -> Self {
        self.width = self.width.clamp(MIN_WIDTH, 16384);
        self.height = self.height.clamp(MIN_HEIGHT, 16384);
        if self.x.is_some() != self.y.is_some() {
            self.x = None;
            self.y = None;
        }
        self
    }
}

/// Load JSON from `path`. A missing file or malformed JSON yields `T::default()`;
/// a malformed file is kept as `<name>.bad` so the user's data is not silently lost.
pub fn load_or_default<T: Default + for<'de> Deserialize<'de>>(path: &Path) -> T {
    let Ok(bytes) = fs::read(path) else {
        return T::default();
    };
    match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(_) => {
            let mut bad = path.as_os_str().to_owned();
            bad.push(".bad");
            let _ = fs::rename(path, bad);
            T::default()
        }
    }
}

/// Write JSON atomically: temp file in the same directory, fsync, rename.
pub fn save_atomic<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir)?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".tmp{}", std::process::id()));
    let tmp = std::path::PathBuf::from(tmp);
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(&serde_json::to_vec_pretty(value).map_err(io::Error::other)?)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rustcord-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn roundtrip_and_defaults() {
        let d = tmpdir("settings");
        let p = d.join("settings.json");
        assert_eq!(load_or_default::<Settings>(&p), Settings::default());
        let s = Settings {
            branch: Branch::Canary,
            start_minimized: true,
            ..Default::default()
        };
        save_atomic(&p, &s).unwrap();
        assert_eq!(load_or_default::<Settings>(&p), s);
        // no temp files left behind
        let leftovers: Vec<_> = fs::read_dir(&d)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(leftovers.len(), 1, "{leftovers:?}");
    }

    #[test]
    fn partial_json_fills_defaults() {
        let d = tmpdir("partial");
        let p = d.join("settings.json");
        fs::write(&p, br#"{"branch":"ptb"}"#).unwrap();
        let s: Settings = load_or_default(&p);
        assert_eq!(s.branch, Branch::Ptb);
        assert!(s.sandbox && s.disable_background_throttling);
    }

    #[test]
    fn corrupt_file_is_preserved() {
        let d = tmpdir("corrupt");
        let p = d.join("settings.json");
        fs::write(&p, b"{ not json").unwrap();
        assert_eq!(load_or_default::<Settings>(&p), Settings::default());
        assert!(d.join("settings.json.bad").exists());
    }

    #[test]
    fn saved_position_must_be_on_a_screen() {
        let at = |x, y| WindowState {
            x: Some(x),
            y: Some(y),
            width: 1280,
            height: 720,
            maximized: false,
        };
        // 1920x1080 screen at the origin
        assert!(at(0, 0).overlaps_screen(0, 0, 1920, 1080));
        assert!(at(600, 300).overlaps_screen(0, 0, 1920, 1080));
        // 120x80 px still on screen: enough to grab and drag
        assert!(at(1800, 1000).overlaps_screen(0, 0, 1920, 1080));
        // only 80 px wide on screen: too little
        assert!(!at(-1200, 10).overlaps_screen(0, 0, 1920, 1080));
        // fully on another monitor that is no longer connected
        assert!(!at(3000, 0).overlaps_screen(0, 0, 1920, 1080));
        // no saved position: nothing to restore
        assert!(!WindowState::default().overlaps_screen(0, 0, 1920, 1080));
    }

    #[test]
    fn window_state_is_clamped() {
        let w = WindowState {
            x: Some(5),
            y: None,
            width: 1,
            height: 99999,
            maximized: false,
        }
        .sanitized();
        assert_eq!((w.width, w.height), (MIN_WIDTH, 16384));
        assert_eq!((w.x, w.y), (None, None));
    }

    #[test]
    fn zoom_gpu_and_languages() {
        let mut s = Settings {
            zoom: 9.0,
            hardware_acceleration: false,
            ..Default::default()
        };
        assert_eq!(s.zoom_factor(), MAX_ZOOM);
        s.zoom = f64::NAN;
        assert_eq!(s.zoom_factor(), 1.0);
        assert!(s
            .chromium_switches()
            .contains(&("disable-gpu".into(), None)));
        let env = |k: &str| (k == "LANG").then(|| "de_DE.UTF-8".to_string());
        assert_eq!(s.spellcheck_langs(env), vec!["de-DE"]);
        assert_eq!(s.spellcheck_langs(|_| Some("C".into())), vec!["en-US"]);
        s.spellcheck_languages = vec!["../x".into(), "pt-BR".into()];
        assert_eq!(s.spellcheck_langs(|_| None), vec!["pt-BR"]);
        for ok in ["en", "en-US", "pt-BR", "es-419"] {
            assert!(valid_language(ok), "{ok}");
        }
        for bad in ["", "e", "english", "en_US", "en-US-x", "../en", "en-"] {
            assert!(!valid_language(bad), "{bad}");
        }
    }

    #[test]
    fn switches_are_filtered() {
        let s = Settings {
            extra_switches: vec![
                "--enable-gpu-rasterization".into(),
                "ozone-platform=x11".into(),
                "bad name".into(),
                "".into(),
                "x;rm -rf=1".into(),
            ],
            ..Default::default()
        };
        let sw = s.chromium_switches();
        assert!(sw.contains(&("enable-gpu-rasterization".into(), None)));
        assert!(sw.contains(&("ozone-platform".into(), Some("x11".into()))));
        assert!(!sw.iter().any(|(k, _)| k.contains(' ') || k.contains(';')));
        assert!(sw
            .iter()
            .any(|(k, _)| k == "disable-renderer-backgrounding"));
    }
}
