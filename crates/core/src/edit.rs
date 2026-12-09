// SPDX-FileCopyrightText: 2026 Reedman27
// SPDX-License-Identifier: LGPL-3.0-or-later
//! Editing settings: one validated path shared by the command line (`config set`) and the
//! settings window, plus the XDG autostart entry. Pure logic, no CEF or Qt.

use std::fs;
use std::path::{Path, PathBuf};

use crate::mods::{self, ModClient};
use crate::notify::Mode;
use crate::settings::{self, Settings};
use crate::{plugins, theme};

/// Every key `set_key` accepts.
pub const KEYS: &[&str] = &[
    "branch",
    "start_minimized",
    "disable_background_throttling",
    "sandbox",
    "tray",
    "close_to_tray",
    "rpc",
    "rpc_detect_games",
    "rpc_browser_origins",
    "mod_csp_bypass",
    "mod_client",
    "mod_script",
    "accent_color",
    "color_scheme",
    "online_themes",
    "extra_switches",
    "spellcheck",
    "spellcheck_languages",
    "zoom",
    "hardware_acceleration",
    "devtools",
    "notify_mode",
    "notify_servers",
    "notify_dms",
    "notify_badge",
    "notify_backend",
];

/// Most list values are short; this keeps a pasted novel out of settings.json.
const MAX_LIST_ITEMS: usize = 200;

pub fn parse_bool(v: &str) -> Result<bool, String> {
    match v.trim().to_ascii_lowercase().as_str() {
        "true" | "on" | "yes" | "1" => Ok(true),
        "false" | "off" | "no" | "0" => Ok(false),
        _ => Err(format!("expected on/off, got `{v}`")),
    }
}

/// A list value: a JSON array of strings (what the settings window sends) or one item per
/// line (convenient on the command line). `none` or an empty value is the empty list.
/// Items are trimmed; empty items and duplicates are dropped.
pub fn parse_list(v: &str) -> Result<Vec<String>, String> {
    let t = v.trim();
    let raw: Vec<String> = if t.is_empty() || t == "none" {
        Vec::new()
    } else if t.starts_with('[') {
        serde_json::from_str(t).map_err(|_| "expected a JSON array of strings".to_string())?
    } else {
        t.lines().map(str::to_string).collect()
    };
    let mut out: Vec<String> = Vec::new();
    for item in raw {
        let item = item.trim().to_string();
        if !item.is_empty() && !out.contains(&item) {
            out.push(item);
        }
    }
    if out.len() > MAX_LIST_ITEMS {
        return Err(format!("at most {MAX_LIST_ITEMS} entries"));
    }
    Ok(out)
}

fn list_json(v: &[String]) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "[]".into())
}

/// `https://game.example` or `http://localhost:3000`: an exact origin, nothing more.
pub fn valid_origin(o: &str) -> bool {
    let Ok(u) = url::Url::parse(o) else {
        return false;
    };
    matches!(u.scheme(), "http" | "https")
        && u.host_str().is_some()
        && u.origin().ascii_serialization() == o
}

fn validate_each(
    items: Vec<String>,
    what: &str,
    ok: impl Fn(&str) -> Option<String>,
) -> Result<Vec<String>, String> {
    items
        .into_iter()
        .map(|i| ok(&i).ok_or_else(|| format!("invalid {what}: `{i}`")))
        .collect()
}

/// Set one known key. Values are validated, so a typo cannot corrupt the settings file;
/// on error nothing is changed.
pub fn set_key(s: &mut Settings, key: &str, value: &str) -> Result<(), String> {
    let value = value.trim();
    match key {
        "branch" => {
            s.branch = serde_json::from_value(serde_json::json!(value.to_ascii_lowercase()))
                .map_err(|_| "branch must be stable, ptb or canary".to_string())?
        }
        "start_minimized" => s.start_minimized = parse_bool(value)?,
        "disable_background_throttling" => s.disable_background_throttling = parse_bool(value)?,
        "sandbox" => s.sandbox = parse_bool(value)?,
        "tray" => s.tray = parse_bool(value)?,
        "close_to_tray" => s.close_to_tray = parse_bool(value)?,
        "rpc" => s.rpc = parse_bool(value)?,
        "rpc_detect_games" => s.rpc_detect_games = parse_bool(value)?,
        "mod_csp_bypass" => s.mod_csp_bypass = parse_bool(value)?,
        "spellcheck" => s.spellcheck = parse_bool(value)?,
        "hardware_acceleration" => s.hardware_acceleration = parse_bool(value)?,
        "devtools" => s.devtools = parse_bool(value)?,
        "accent_color" => {
            s.accent_color = if value == "none" || value.is_empty() {
                None
            } else if theme::valid_hex_color(value) {
                Some(value.to_string())
            } else {
                return Err("accent_color must be #rgb, #rrggbb, #rrggbbaa or `none`".into());
            }
        }
        "color_scheme" => {
            s.color_scheme = match value {
                "none" => None,
                "dark" | "light" => Some(value.to_string()),
                _ => return Err("color_scheme must be dark, light or none".into()),
            }
        }
        "mod_client" => {
            s.mod_client = match value.to_ascii_lowercase().as_str() {
                "none" | "off" | "" => None,
                v => Some(
                    ModClient::parse(v).ok_or("mod_client must be vencord, equicord or none")?,
                ),
            }
        }
        "mod_script" => {
            s.mod_script = if value == "none" || value.is_empty() {
                None
            } else {
                let p = Path::new(value);
                if !p.is_absolute() {
                    return Err("mod_script must be an absolute path".into());
                }
                let m = fs::metadata(p).map_err(|e| format!("{value}: {e}"))?;
                if !m.is_file() || m.len() as usize > mods::MAX_BUNDLE_BYTES {
                    return Err(format!("{value} is not a userscript file"));
                }
                Some(value.to_string())
            }
        }
        "online_themes" => {
            s.online_themes = validate_each(parse_list(value)?, "https theme link", |u| {
                theme::valid_online_url(u)
            })?
        }
        "extra_switches" => {
            s.extra_switches = validate_each(parse_list(value)?, "Chromium switch", |sw| {
                let probe = Settings {
                    extra_switches: vec![sw.to_string()],
                    disable_background_throttling: false,
                    hardware_acceleration: true,
                    ..Default::default()
                };
                (!probe.chromium_switches().is_empty())
                    .then(|| sw.trim_start_matches('-').to_string())
            })?
        }
        "rpc_browser_origins" => {
            s.rpc_browser_origins = validate_each(parse_list(value)?, "origin", |o| {
                let o = o.trim_end_matches('/');
                valid_origin(o).then(|| o.to_string())
            })?
        }
        "spellcheck_languages" => {
            s.spellcheck_languages = validate_each(parse_list(value)?, "language", |l| {
                settings::valid_language(l).then(|| l.to_string())
            })?
        }
        "zoom" => {
            let z: f64 = value
                .parse()
                .map_err(|_| "zoom must be a number such as 1.25".to_string())?;
            if !(settings::MIN_ZOOM..=settings::MAX_ZOOM).contains(&z) {
                return Err(format!(
                    "zoom must be between {} and {}",
                    settings::MIN_ZOOM,
                    settings::MAX_ZOOM
                ));
            }
            s.zoom = (z * 100.0).round() / 100.0;
        }
        "notify_mode" => {
            s.notifications.mode = match value {
                "off" => Mode::Off,
                "allow" => Mode::Allow,
                "block" => Mode::Block,
                _ => return Err("notify_mode must be off, allow or block".into()),
            }
        }
        "notify_servers" => {
            let list = parse_list(value)?;
            let mut n = s.notifications.clone();
            n.servers.clear();
            for server in &list {
                if server.chars().count() > 100 {
                    return Err(format!("server name too long: `{server}`"));
                }
                n.add_server(server);
            }
            s.notifications = n;
        }
        "notify_dms" => s.notifications.dms = parse_bool(value)?,
        "notify_badge" => s.notifications.badge = parse_bool(value)?,
        "notify_backend" => match value {
            "auto" | "daemon" | "portal" => s.notifications.backend = value.to_string(),
            _ => return Err("notify_backend must be auto, daemon or portal".into()),
        },
        _ => return Err(format!("unknown key `{key}`; known: {}", KEYS.join(", "))),
    }
    Ok(())
}

/// Enable or disable a theme by name, keeping the order of already enabled ones.
/// Enabling requires the file `themes/<name>.css` to exist.
pub fn set_theme(
    s: &mut Settings,
    config_dir: &Path,
    name: &str,
    enable: bool,
) -> Result<(), String> {
    if !theme::valid_theme_name(name) {
        return Err(format!("invalid theme name `{name}`"));
    }
    if enable {
        if !theme::theme_path(config_dir, name).is_file() {
            return Err(format!(
                "no such theme: put it at {}/themes/{name}.css",
                config_dir.display()
            ));
        }
        if !s.themes.iter().any(|t| t == name) {
            s.themes.push(name.to_string());
        }
    } else {
        s.themes.retain(|t| t != name);
    }
    Ok(())
}

/// Move an enabled theme earlier (`delta` < 0) or later in the apply order. Later themes
/// win where two set the same thing.
pub fn move_theme(s: &mut Settings, name: &str, delta: i64) -> Result<(), String> {
    let i = s
        .themes
        .iter()
        .position(|t| t == name)
        .ok_or_else(|| format!("theme `{name}` is not enabled"))?;
    let j = (i as i64 + delta).clamp(0, s.themes.len() as i64 - 1) as usize;
    let t = s.themes.remove(i);
    s.themes.insert(j, t);
    Ok(())
}

/// Enable or disable a user plugin. Enabling requires `plugins/<name>.js` to exist.
pub fn set_plugin(
    s: &mut Settings,
    config_dir: &Path,
    name: &str,
    enable: bool,
) -> Result<(), String> {
    if !theme::valid_theme_name(name) {
        return Err(format!("invalid plugin name `{name}`"));
    }
    if enable {
        if !plugins::path(config_dir, name).is_file() {
            return Err(format!(
                "no such plugin: put it at {}/plugins/{name}.js",
                config_dir.display()
            ));
        }
        if !s.plugins.iter().any(|p| p == name) {
            s.plugins.push(name.to_string());
        }
    } else {
        s.plugins.retain(|p| p != name);
    }
    Ok(())
}

pub fn autostart_path(xdg_config_home: &Path) -> PathBuf {
    xdg_config_home.join("autostart").join("rustcord.desktop")
}

/// `exec` is the command to run at login; whitespace-free paths only, so no quoting is needed.
pub fn autostart_entry(exec: &str) -> Result<String, String> {
    if exec.is_empty()
        || exec
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '%')
    {
        return Err("executable path must not contain spaces or special characters".into());
    }
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName=Rustcord\nExec={exec}\nIcon=rustcord\n\
         X-GNOME-Autostart-enabled=true\nTerminal=false\n"
    ))
}

pub fn set_autostart(xdg_config_home: &Path, exec: &str, enable: bool) -> Result<(), String> {
    let path = autostart_path(xdg_config_home);
    if enable {
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        fs::write(&path, autostart_entry(exec)?).map_err(|e| e.to_string())
    } else {
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// One row of the settings window. The window is generated from this list, so the CLI
/// (`config set`) and the window share one validation path.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Field {
    pub key: String,
    /// Sidebar page the field appears on.
    pub page: &'static str,
    /// Box on that page.
    pub group: &'static str,
    pub label: String,
    pub help: &'static str,
    /// `bool` (value `on`/`off`), `choice` (one of `options`), `text`, `color` (`#rrggbb`
    /// or `none`), `number` (options are `[min, max, step]`), `list` (value is a JSON array
    /// of strings) or `path` (an absolute file path or `none`).
    pub kind: &'static str,
    pub options: Vec<String>,
    pub value: String,
    /// Takes effect immediately in the running window (no restart).
    pub live: bool,
}

fn onoff(b: bool) -> String {
    if b { "on" } else { "off" }.to_string()
}

struct F {
    page: &'static str,
    group: &'static str,
}

impl F {
    fn field(
        &self,
        key: &str,
        label: &str,
        help: &'static str,
        kind: &'static str,
        value: String,
    ) -> Field {
        Field {
            key: key.into(),
            page: self.page,
            group: self.group,
            label: label.into(),
            help,
            kind,
            options: vec![],
            value,
            live: false,
        }
    }
    fn boolean(&self, key: &str, label: &str, help: &'static str, v: bool) -> Field {
        self.field(key, label, help, "bool", onoff(v))
    }
    fn choice(
        &self,
        key: &str,
        label: &str,
        help: &'static str,
        opts: &[&str],
        v: String,
    ) -> Field {
        let mut f = self.field(key, label, help, "choice", v);
        f.options = opts.iter().map(|o| o.to_string()).collect();
        f
    }
    fn list(&self, key: &str, label: &str, help: &'static str, v: &[String]) -> Field {
        self.field(key, label, help, "list", list_json(v))
    }
}

fn live(mut f: Field) -> Field {
    f.live = true;
    f
}

/// Sidebar pages in display order. `Themes` and `Plugins` also hold custom panels in the
/// window (the theme list, the plugin list, the mod client installer).
pub const PAGES: &[&str] = &[
    "General",
    "Appearance",
    "Themes",
    "Plugins",
    "Notifications",
    "Rich Presence",
    "Advanced",
];

/// The fields of the settings window for the current settings. `autostart_on` is whether the
/// XDG autostart entry exists.
pub fn fields(s: &Settings, autostart_on: bool) -> Vec<Field> {
    let branch = serde_json::to_value(s.branch)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "stable".into());
    let n = &s.notifications;
    let mode = match n.mode {
        Mode::Off => "off",
        Mode::Allow => "allow",
        Mode::Block => "block",
    };
    let general = F {
        page: "General",
        group: "Startup",
    };
    let tray = F {
        page: "General",
        group: "Tray",
    };
    let look = F {
        page: "Appearance",
        group: "Look",
    };
    let text = F {
        page: "Appearance",
        group: "Text and zoom",
    };
    let themes = F {
        page: "Themes",
        group: "Online themes",
    };
    let mods_f = F {
        page: "Plugins",
        group: "Client mod",
    };
    let notif = F {
        page: "Notifications",
        group: "Which notifications",
    };
    let notif2 = F {
        page: "Notifications",
        group: "Delivery",
    };
    let rpc = F {
        page: "Rich Presence",
        group: "Rich Presence",
    };
    let adv = F {
        page: "Advanced",
        group: "Engine",
    };
    let dev = F {
        page: "Advanced",
        group: "Developer",
    };
    let mut zoom = text.field(
        "zoom",
        "Zoom",
        "Page zoom. Ctrl+= / Ctrl+- / Ctrl+0 change it too.",
        "number",
        format!("{:.2}", s.zoom_factor()),
    );
    zoom.options = vec!["0.5".into(), "3.0".into(), "0.05".into()];
    vec![
        general.choice(
            "branch",
            "Discord branch",
            "Which Discord web app to load.",
            &["stable", "ptb", "canary"],
            branch,
        ),
        general.boolean("start_minimized", "Start minimized", "", s.start_minimized),
        general.boolean("autostart", "Start at login", "Adds an XDG autostart entry.", autostart_on),
        tray.boolean("tray", "Show tray icon", "Needs a tray host (a dock tray works).", s.tray),
        live(tray.boolean(
            "close_to_tray",
            "Close button hides to tray",
            "Only applies while the tray icon is registered.",
            s.close_to_tray,
        )),
        live(look.choice(
            "color_scheme",
            "Color scheme",
            "Force dark or light for scrollbars and form controls; none follows Discord.",
            &["none", "dark", "light"],
            s.color_scheme.clone().unwrap_or_else(|| "none".into()),
        )),
        live(look.field(
            "accent_color",
            "Accent color",
            "Available to themes as var(--rustcord-accent).",
            "color",
            s.accent_color.clone().unwrap_or_else(|| "none".into()),
        )),
        live(zoom),
        text.boolean(
            "spellcheck",
            "Check spelling",
            "Needs Chromium .bdic dictionaries (Qt: qtwebengine_dictionaries).",
            s.spellcheck,
        ),
        text.list(
            "spellcheck_languages",
            "Spelling languages",
            "Such as en-US or de-DE. Empty: your system language.",
            &s.spellcheck_languages,
        ),
        live(themes.list(
            "online_themes",
            "Theme links",
            "https links to .css files, loaded live like Vencord's Online Themes.",
            &s.online_themes,
        )),
        mods_f.choice(
            "mod_client",
            "Client mod",
            "Vencord or Equicord, loaded at startup. Against Discord's terms: your choice and risk.",
            &["none", "vencord", "equicord"],
            s.mod_client.map(|c| c.name().to_string()).unwrap_or_else(|| "none".into()),
        ),
        mods_f.field(
            "mod_script",
            "Custom build",
            "Your own *.user.js build (e.g. with userplugins) instead of the installed one.",
            "path",
            s.mod_script.clone().unwrap_or_else(|| "none".into()),
        ),
        notif.choice(
            "notify_mode",
            "Filter",
            "off: every server; allow: only the listed ones; block: all but the listed ones.",
            &["off", "allow", "block"],
            mode.into(),
        ),
        notif.list(
            "notify_servers",
            "Servers",
            "Server names as Discord shows them (case does not matter).",
            &n.servers,
        ),
        notif.boolean(
            "notify_dms",
            "Direct messages",
            "Whether DMs pass while the filter is allow or block.",
            n.dms,
        ),
        notif2.boolean(
            "notify_badge",
            "Unread badge",
            "Count on the tray icon and the launcher while the window is unfocused.",
            n.badge,
        ),
        notif2.choice(
            "notify_backend",
            "Deliver through",
            "auto: the XDG portal inside Flatpak, otherwise the notification daemon.",
            &["auto", "daemon", "portal"],
            n.backend.clone(),
        ),
        rpc.boolean(
            "rpc",
            "Accept games over Discord IPC",
            "Needs the Vencord/Equicord WebRichPresence (arRPC) plugin.",
            s.rpc,
        ),
        rpc.boolean(
            "rpc_detect_games",
            "Detect running games",
            "Download the game list once with the button below.",
            s.rpc_detect_games,
        ),
        rpc.list(
            "rpc_browser_origins",
            "Allowed web origins",
            "Exact origins such as https://game.example that may set a presence.",
            &s.rpc_browser_origins,
        ),
        adv.boolean(
            "hardware_acceleration",
            "Hardware acceleration",
            "Turn off if the window stays black or flickers.",
            s.hardware_acceleration,
        ),
        adv.boolean(
            "disable_background_throttling",
            "Keep running in the background",
            "Stops Chromium throttling voice and notifications while hidden.",
            s.disable_background_throttling,
        ),
        adv.boolean(
            "sandbox",
            "Chromium sandbox",
            "Turn off only if the sandbox cannot start on your system.",
            s.sandbox,
        ),
        adv.boolean(
            "mod_csp_bypass",
            "Let online themes and mods load assets (Qt)",
            "Opens a loopback DevTools port while it is needed.",
            s.mod_csp_bypass,
        ),
        adv.list(
            "extra_switches",
            "Extra Chromium switches",
            "name or name=value, without dashes.",
            &s.extra_switches,
        ),
        live(dev.boolean(
            "devtools",
            "Allow developer tools (Ctrl+Shift+I)",
            "Never paste code a stranger gives you into the console.",
            s.devtools,
        )),
    ]
}

/// Apply one settings-window change. Handles `autostart`, `theme:<name>`, `plugin:<name>`
/// and every key `set_key` knows; nothing is changed if the value is rejected.
pub fn apply_field(
    s: &mut Settings,
    config_dir: &Path,
    exe: &str,
    key: &str,
    value: &str,
) -> Result<(), String> {
    if key == "autostart" {
        let xdg = config_dir.parent().ok_or("no config directory")?;
        return set_autostart(xdg, exe, parse_bool(value)?);
    }
    if let Some(name) = key.strip_prefix("theme:") {
        return set_theme(s, config_dir, name, parse_bool(value)?);
    }
    if let Some(name) = key.strip_prefix("plugin:") {
        return set_plugin(s, config_dir, name, parse_bool(value)?);
    }
    set_key(s, key, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rustcord-edit-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("themes")).unwrap();
        d
    }

    #[test]
    fn sets_validated_keys() {
        let mut s = Settings::default();
        set_key(&mut s, "branch", "Canary").unwrap();
        set_key(&mut s, "tray", "off").unwrap();
        set_key(&mut s, "accent_color", "#5865f2").unwrap();
        set_key(&mut s, "color_scheme", "dark").unwrap();
        assert_eq!(s.branch, crate::nav::Branch::Canary);
        assert!(!s.tray);
        assert_eq!(s.accent_color.as_deref(), Some("#5865f2"));
        set_key(&mut s, "accent_color", "none").unwrap();
        assert!(s.accent_color.is_none());
        set_key(&mut s, "mod_client", "Equicord").unwrap();
        assert_eq!(s.mod_client, Some(ModClient::Equicord));
        set_key(&mut s, "mod_client", "none").unwrap();
        assert!(s.mod_client.is_none());
        set_key(&mut s, "zoom", "1.234").unwrap();
        assert_eq!(s.zoom, 1.23);
        set_key(&mut s, "notify_mode", "allow").unwrap();
        set_key(
            &mut s,
            "notify_servers",
            "[\"Rust\", \"rust\", \" Linux \"]",
        )
        .unwrap();
        assert_eq!(s.notifications.servers, vec!["Rust", "Linux"]);
        set_key(
            &mut s,
            "extra_switches",
            "--ozone-platform=x11\nenable-features=A,B",
        )
        .unwrap();
        assert_eq!(
            s.extra_switches,
            vec!["ozone-platform=x11", "enable-features=A,B"]
        );
        set_key(&mut s, "online_themes", "[\"https://x.test/a.css\"]").unwrap();
        assert_eq!(s.online_themes, vec!["https://x.test/a.css"]);
        set_key(&mut s, "rpc_browser_origins", "https://game.example/").unwrap();
        assert_eq!(s.rpc_browser_origins, vec!["https://game.example"]);
        set_key(&mut s, "spellcheck_languages", "en-US\nde-DE").unwrap();
        set_key(&mut s, "online_themes", "none").unwrap();
        assert!(s.online_themes.is_empty());
    }

    #[test]
    fn rejects_bad_input_without_changing_anything() {
        let mut s = Settings::default();
        let before = s.clone();
        for (k, v) in [
            ("branch", "beta"),
            ("tray", "maybe"),
            ("accent_color", "red;}"),
            ("color_scheme", "neon"),
            ("nope", "1"),
            ("mod_client", "betterdiscord"),
            ("mod_script", "relative.js"),
            ("mod_script", "/definitely/not/here.user.js"),
            ("zoom", "7"),
            ("zoom", "NaN"),
            ("zoom", "big"),
            ("online_themes", "[\"http://x.test/a.css\"]"),
            (
                "online_themes",
                "[\"https://x.test/ok.css\", \"javascript:1\"]",
            ),
            ("online_themes", "[1,2]"),
            ("extra_switches", "x;rm -rf=1"),
            ("rpc_browser_origins", "https://x.test/path"),
            ("rpc_browser_origins", "*"),
            ("spellcheck_languages", "../../etc"),
            ("notify_mode", "some"),
            ("notify_backend", "carrier-pigeon"),
            ("notify_servers", &format!("[\"{}\"]", "x".repeat(101))),
        ] {
            assert!(set_key(&mut s, k, v).is_err(), "{k}={v}");
        }
        assert_eq!(s, before);
        let many = (0..=MAX_LIST_ITEMS)
            .map(|i| format!("s{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(set_key(&mut s, "notify_servers", &many).is_err());
    }

    #[test]
    fn every_key_is_settable_from_its_current_value() {
        let s = Settings::default();
        for f in fields(&s, false) {
            if f.key == "autostart" {
                continue;
            }
            assert!(
                KEYS.contains(&f.key.as_str()),
                "{} missing from KEYS",
                f.key
            );
            assert!(PAGES.contains(&f.page), "{}", f.page);
            let mut c = s.clone();
            set_key(&mut c, &f.key, &f.value)
                .unwrap_or_else(|e| panic!("{} = {}: {e}", f.key, f.value));
            assert_eq!(c, s, "{} round trip changed settings", f.key);
        }
        for k in KEYS {
            assert!(
                fields(&s, false).iter().any(|f| f.key == *k),
                "{k} has no field"
            );
        }
    }

    #[test]
    fn mod_script_must_exist() {
        let d = tmp("modscript");
        let p = d.join("mine.user.js");
        fs::write(&p, "x").unwrap();
        let mut s = Settings::default();
        set_key(&mut s, "mod_script", p.to_str().unwrap()).unwrap();
        assert_eq!(s.mod_script.as_deref(), p.to_str());
        set_key(&mut s, "mod_script", "none").unwrap();
        assert!(s.mod_script.is_none());
        assert!(set_key(&mut s, "mod_script", d.to_str().unwrap()).is_err());
    }

    #[test]
    fn themes_enable_disable_and_move() {
        let d = tmp("themes");
        for n in ["midnight", "a", "b"] {
            fs::write(d.join(format!("themes/{n}.css")), "a{}").unwrap();
        }
        let mut s = Settings::default();
        assert!(set_theme(&mut s, &d, "missing", true).is_err());
        assert!(set_theme(&mut s, &d, "../x", true).is_err());
        set_theme(&mut s, &d, "midnight", true).unwrap();
        set_theme(&mut s, &d, "midnight", true).unwrap();
        assert_eq!(s.themes, vec!["midnight"]);
        set_theme(&mut s, &d, "a", true).unwrap();
        set_theme(&mut s, &d, "b", true).unwrap();
        move_theme(&mut s, "b", -1).unwrap();
        assert_eq!(s.themes, vec!["midnight", "b", "a"]);
        move_theme(&mut s, "midnight", -5).unwrap();
        move_theme(&mut s, "a", 9).unwrap();
        assert_eq!(s.themes, vec!["midnight", "b", "a"]);
        assert!(move_theme(&mut s, "zzz", 1).is_err());
        set_theme(&mut s, &d, "midnight", false).unwrap();
        assert_eq!(s.themes, vec!["b", "a"]);
    }

    #[test]
    fn plugins_enable_disable() {
        let d = tmp("plugins");
        let mut s = Settings::default();
        assert!(set_plugin(&mut s, &d, "x", true).is_err());
        plugins::write(&d, "x", "1").unwrap();
        apply_field(&mut s, &d, "/bin/x", "plugin:x", "on").unwrap();
        apply_field(&mut s, &d, "/bin/x", "plugin:x", "on").unwrap();
        assert_eq!(s.plugins, vec!["x"]);
        apply_field(&mut s, &d, "/bin/x", "plugin:x", "off").unwrap();
        assert!(s.plugins.is_empty());
        assert!(apply_field(&mut s, &d, "/bin/x", "plugin:../x", "on").is_err());
    }

    #[test]
    fn autostart_roundtrip() {
        let d = tmp("auto");
        set_autostart(&d, "/opt/rustcord/rustcord", true).unwrap();
        let text = fs::read_to_string(autostart_path(&d)).unwrap();
        assert!(text.contains("Exec=/opt/rustcord/rustcord\n"));
        set_autostart(&d, "/x", false).unwrap();
        assert!(!autostart_path(&d).exists());
        set_autostart(&d, "/x", false).unwrap(); // already gone: fine
        assert!(autostart_entry("/a b").is_err());
        assert!(autostart_entry("/a%f").is_err());
    }

    #[test]
    fn window_fields_round_trip_through_apply() {
        let d = tmp("fields");
        let cfg = d.join("rustcord");
        fs::create_dir_all(cfg.join("themes")).unwrap();
        fs::write(cfg.join("themes/midnight.css"), "a{}").unwrap();
        let mut s = Settings::default();
        let f = fields(&s, false);
        for fld in &f {
            let mut c = s.clone();
            assert!(
                apply_field(&mut c, &cfg, "/bin/x", &fld.key, &fld.value).is_ok(),
                "{} = {}",
                fld.key,
                fld.value
            );
            if fld.kind == "choice" {
                assert!(fld.options.contains(&fld.value), "{}", fld.key);
            }
        }
        apply_field(&mut s, &cfg, "/bin/x", "theme:midnight", "on").unwrap();
        apply_field(&mut s, &cfg, "/bin/x", "branch", "ptb").unwrap();
        apply_field(&mut s, &cfg, "/bin/x", "autostart", "on").unwrap();
        assert!(autostart_path(&d).exists());
        assert_eq!(s.themes, vec!["midnight"]);
        let f = fields(&s, true);
        let get = |k: &str| f.iter().find(|x| x.key == k).unwrap().value.clone();
        assert_eq!(get("branch"), "ptb");
        assert_eq!(get("autostart"), "on");
        assert!(apply_field(&mut s, &cfg, "/bin/x", "theme:../x", "on").is_err());
        assert!(apply_field(&mut s, &cfg, "/bin/x", "accent_color", "red;}").is_err());
    }

    #[test]
    fn list_parsing() {
        assert_eq!(parse_list("").unwrap(), Vec::<String>::new());
        assert_eq!(parse_list("none").unwrap(), Vec::<String>::new());
        assert_eq!(parse_list("a\n\n b \na").unwrap(), vec!["a", "b"]);
        assert_eq!(parse_list("[\"a\",\"b\"]").unwrap(), vec!["a", "b"]);
        assert!(parse_list("[\"a\",").is_err());
        assert!(valid_origin("http://localhost:3000"));
        assert!(!valid_origin("https://x.test/"));
        assert!(!valid_origin("null"));
    }
}
