// SPDX-License-Identifier: LGPL-3.0-or-later
//! Settings window for the CEF build.
//!
//! A local page (a `data:` URL, never Discord) generated from the same field list as the Qt
//! settings window and `rustcord config set` (`core::edit`), so validation and storage are
//! shared: every change is validated and written to `settings.json` atomically.
//!
//! The page reports a change by navigating to `https://rustcord.invalid/apply?k=..&v=..`. The
//! request handler cancels that navigation (`.invalid` can never resolve, so nothing leaves the
//! machine), applies the change here and calls `rcDone(key, error)` back in the page.

use std::cell::RefCell;
use std::sync::atomic::Ordering;

use cef::*;
use rustcord_core::{edit, paths, settings as rs};

use crate::handler::{self, Kind};
use crate::window::{RustcordWindowDelegate, Role};
use crate::{overlay, tray, x11};

const APPLY_PREFIX: &str = "https://rustcord.invalid/apply?";

/// UI thread. Focus the settings window, or open it. There is never more than one.
pub fn open() {
    if let Some(w) = handler::settings_browser().and_then(|b| handler::window_of(&b)) {
        if w.is_minimized() == 1 {
            w.restore();
        }
        w.show();
        w.activate();
        w.bring_to_top();
        return;
    }
    let mut client = handler::client(Kind::Settings);
    let url = data_url(&page());
    let browser_view = browser_view_create(
        Some(&mut client),
        Some(&CefString::from(url.as_str())),
        Some(&BrowserSettings::default()),
        None,
        None,
        None,
    );
    let mut delegate =
        RustcordWindowDelegate::new(RefCell::new(browser_view), ShowState::NORMAL, Role::Settings, None);
    window_create_top_level(Some(&mut delegate));
}

/// Request handler for the settings browser. Returns 1 to cancel the navigation.
pub fn on_navigation(browser: Option<Browser>, url: &str) -> i32 {
    if url.starts_with("data:text/html") {
        return 0; // the page itself (only ever loaded by `open`)
    }
    if let Some(query) = url.strip_prefix(APPLY_PREFIX) {
        let mut key = String::new();
        let mut value = String::new();
        for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
            match &*k {
                "k" => key = v.into_owned(),
                "v" => value = v.into_owned(),
                _ => {}
            }
        }
        let result = match key.as_str() {
            "__status" => Ok(()),
            "__open_themes" => open_themes_folder(),
            "__stylus" => stylus_action(&value),
            "__reload" => {
                // Re-read the themes folder: build the page again.
                if let Some(b) = browser.clone() {
                    crate::ui::run(move || {
                        if let Some(f) = b.main_frame() {
                            f.load_url(Some(&CefString::from(data_url(&page()).as_str())));
                        }
                    });
                }
                return 1;
            }
            _ => apply(&key, &value),
        };
        if let Some(frame) = browser.and_then(|b| b.main_frame()) {
            let err = match &result {
                Ok(()) => serde_json::Value::Null,
                Err(e) => serde_json::Value::String(e.clone()),
            };
            let js = format!(
                "rcDone({}, {}, {});",
                serde_json::Value::String(key),
                err,
                status_json()
            );
            frame.execute_java_script(Some(&CefString::from(js.as_str())), None, 0);
        }
    }
    // Everything else (links, reloads to elsewhere) is refused.
    1
}

/// Validate and save one change, then apply what can change while running.
fn apply(key: &str, value: &str) -> Result<(), String> {
    let dir = paths::config_dir();
    let path = dir.join("settings.json");
    let mut s: rs::Settings = rs::load_or_default(&path);
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    edit::apply_field(&mut s, &dir, &exe, key, value)?;
    rs::save_atomic(&path, &s).map_err(|e| format!("cannot save settings: {e}"))?;
    // Live: close-to-tray and the whole overlay section. The rest applies on restart.
    tray::CLOSE_TO_TRAY.store(s.close_to_tray, Ordering::SeqCst);
    if key.starts_with("overlay.") {
        overlay::apply(s.overlay);
    }
    if key.starts_with("theme:") || key == "accent_color" || key == "color_scheme" {
        handler::reapply_theme();
    }
    Ok(())
}

/// Buttons of the Stylus part of the Themes section: open the manager, find themes, or install
/// from a URL (validated: a `.user.css` file or a userstyles.world page).
fn stylus_action(value: &str) -> Result<(), String> {
    use rustcord_core::stylus;
    if !crate::stylus_window::LOADED.load(Ordering::SeqCst) {
        return Err("Stylus is not loaded: switch it on below and restart Rustcord".into());
    }
    let url = match value {
        "" => None,
        "find" => Some(stylus::FIND_URL.to_string()),
        other => Some(stylus::install_url(other)?),
    };
    crate::ui::run(move || crate::stylus_window::open(url.as_deref()));
    Ok(())
}

fn themes_dir() -> std::path::PathBuf {
    paths::config_dir().join("themes")
}

/// Create the themes folder if needed and open it in the file manager.
fn open_themes_folder() -> Result<(), String> {
    let d = themes_dir();
    std::fs::create_dir_all(&d).map_err(|e| format!("cannot create {}: {e}", d.display()))?;
    std::process::Command::new("xdg-open")
        .arg(&d)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|e| format!("cannot run xdg-open ({e}); the folder is {}", d.display()))
}

fn status_json() -> String {
    let o = overlay::settings();
    serde_json::json!({
        "tray": tray::status(),
        "hotkey": if !o.enabled { "off (overlay disabled)".to_string() }
                  else if o.hotkey.is_empty() { "off (no hotkey set)".to_string() }
                  else { x11::hotkey_status() },
        "games": overlay::game_status(),
        "file": paths::config_dir().join("settings.json").display().to_string(),
    })
    .to_string()
}

fn data_url(html: &str) -> String {
    let mut out = String::with_capacity(html.len() * 2 + 32);
    out.push_str("data:text/html;charset=utf-8,");
    for b in html.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn page() -> String {
    let dir = paths::config_dir();
    let s: rs::Settings = rs::load_or_default(&dir.join("settings.json"));
    let autostart_on = dir
        .parent()
        .is_some_and(|x| edit::autostart_path(x).exists());
    let mut fields = edit::fields(&s, &dir, autostart_on);
    fields.push(edit::stylus_field(&s));
    fields.extend(edit::overlay_fields(&s));
    // `</` would end the script element; JSON allows `<\/`.
    let fields = serde_json::to_string(&fields)
        .unwrap_or_else(|_| "[]".into())
        .replace("</", "<\\/");
    let status = status_json().replace("</", "<\\/");
    PAGE.replace("__FIELDS__", &fields)
        .replace("__STATUS__", &status)
        .replace("__THEMES_DIR__", &serde_json::Value::String(themes_dir().display().to_string()).to_string().replace('<', "\\u003c"))
}

/// The page. Everything dynamic is inserted with `textContent`/`value`, never as HTML.
const PAGE: &str = r##"<!DOCTYPE html>
<html><head><meta charset="utf-8"><title>Rustcord Settings</title>
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'">
<style>
:root { color-scheme: dark; }
body { font: 14px/1.4 system-ui, sans-serif; background:#313338; color:#dbdee1; margin:0; padding:20px 24px 60px; }
h1 { font-size:20px; margin:0 0 4px; color:#fff; }
h2 { font-size:12px; text-transform:uppercase; letter-spacing:.04em; color:#b5bac1; margin:24px 0 8px; }
.row { display:flex; align-items:center; justify-content:space-between; gap:16px; padding:10px 12px; background:#2b2d31; border-radius:6px; margin-bottom:6px; }
.row .t { flex:1; } .row .h { font-size:12px; color:#949ba4; }
input[type=text], select { background:#1e1f22; color:#dbdee1; border:1px solid #3f4147; border-radius:4px; padding:5px 8px; min-width:160px; }
input[type=checkbox] { width:18px; height:18px; accent-color:#5865f2; }
.note { background:#2b2d31; border-left:3px solid #5865f2; padding:10px 12px; border-radius:4px; font-size:13px; color:#c4c9ce; }
.note b { color:#fff; } code { background:#1e1f22; padding:1px 4px; border-radius:3px; }
#bar { position:fixed; left:0; right:0; bottom:0; padding:8px 24px; background:#1e1f22; font-size:13px; }
.err { color:#fa777c; } .ok { color:#5dd39e; }
dl { margin:0; display:grid; grid-template-columns:max-content 1fr; gap:2px 12px; font-size:13px; } dt { color:#949ba4; }
</style></head><body>
<h1>Rustcord Settings</h1>
<div class="h">Saved to <code id="file"></code> as soon as you change something.</div>
<h2>Status</h2>
<div class="note"><dl>
<dt>Tray icon</dt><dd id="st-tray"></dd>
<dt>Overlay hotkey</dt><dd id="st-hotkey"></dd>
<dt>Game detection</dt><dd id="st-games"></dd>
</dl><button onclick="send('__status','')" style="margin-top:6px">Refresh status</button></div>
<div id="groups"></div>
<template id="overlay-note"><div class="note">
<b>What this overlay is:</b> a small Discord window that stays above other windows (a desktop overlay window).
It is <b>not</b> drawn inside the game: Rustcord does not hook graphics APIs, inject into games or touch anti-cheat.
<br><b>Works:</b> over windowed and (usually) borderless-windowed games on X11 window managers that honour
"always on top" (tested target: Window Maker). <b>Not supported:</b> exclusive-fullscreen games, which cover it;
the hotkey and focus handling on Wayland. No particular game is claimed to work.
<br>The overlay is a second Discord view of your account: chat there, but join voice in the main window.
Changes in this section apply immediately.
</div></template>
<template id="themes-note"><div class="note">
Rustcord themes are <code>.css</code> files in <code id="themes-dir"></code>; switch them on here and they apply
at once. Equicord (on by default) has its own <b>Themes</b> tab in Discord's settings for online themes and QuickCSS.
<br><button onclick="send('__open_themes','')">Open themes folder</button>
<button onclick="send('__reload','')">Reload list</button>
<span id="no-themes"> No themes found yet: put a <code>.css</code> file in the folder and press Reload list.</span>
<br><br><b>Stylus</b> (userstyles, like the browser extension) — also in the tray menu:
<br><button onclick="send('__stylus','')">Open Stylus</button>
<button onclick="send('__stylus','find')">Find Discord themes</button>
<br><input id="stylus-url" type="text" placeholder="https://… .user.css or a userstyles.world page" style="width:70%">
<button onclick="send('__stylus', document.getElementById('stylus-url').value)">Install</button>
</div></template>
<div id="bar">Most settings apply after you restart Rustcord; tray close behaviour, themes and the Game Overlay apply now.</div>
<script>
const FIELDS = __FIELDS__;
const THEMES_DIR = __THEMES_DIR__;
let STATUS = __STATUS__;
const prev = {};
function setStatus(s) {
  STATUS = s;
  document.getElementById('file').textContent = s.file;
  document.getElementById('st-tray').textContent = s.tray;
  document.getElementById('st-hotkey').textContent = s.hotkey;
  document.getElementById('st-games').textContent = s.games;
}
function send(key, value) {
  location.href = 'https://rustcord.invalid/apply?k=' + encodeURIComponent(key) + '&v=' + encodeURIComponent(value);
}
function rcDone(key, err, status) {
  const bar = document.getElementById('bar');
  const el = document.querySelector('[data-key="' + CSS.escape(key) + '"]');
  if (err) {
    bar.className = 'err'; bar.textContent = err;
    if (el) { if (el.type === 'checkbox') el.checked = prev[key] === 'on'; else el.value = prev[key]; }
  } else {
    bar.className = 'ok'; bar.textContent = 'Saved.';
    if (el) prev[key] = el.type === 'checkbox' ? (el.checked ? 'on' : 'off') : el.value;
  }
  if (status) setStatus(status);
}
const groups = {};
let hasThemes = false;
function themesGroup() {
  const h = document.createElement('h2'); h.textContent = 'Themes';
  const box = document.createElement('div');
  box.append(document.getElementById('themes-note').content.cloneNode(true));
  document.getElementById('groups').append(h, box);
  groups['Themes'] = box;
}
for (const f of FIELDS) {
  // Themes always gets a section (before Game Overlay), even with no theme files yet.
  if (f.group === 'Game Overlay' && !groups['Themes']) themesGroup();
  if (f.group === 'Themes' && !groups['Themes']) themesGroup();
  if (!groups[f.group]) {
    const h = document.createElement('h2'); h.textContent = f.group;
    const box = document.createElement('div');
    document.getElementById('groups').append(h, box);
    if (f.group === 'Game Overlay') box.append(document.getElementById('overlay-note').content.cloneNode(true));
    groups[f.group] = box;
  }
  if (f.group === 'Themes') hasThemes = true;
  const row = document.createElement('label'); row.className = 'row';
  const t = document.createElement('div'); t.className = 't';
  const l = document.createElement('div'); l.textContent = f.label;
  const h = document.createElement('div'); h.className = 'h'; h.textContent = f.help;
  t.append(l, h);
  let input;
  if (f.kind === 'bool') {
    input = document.createElement('input'); input.type = 'checkbox'; input.checked = f.value === 'on';
    input.onchange = () => send(f.key, input.checked ? 'on' : 'off');
  } else if (f.kind === 'choice') {
    input = document.createElement('select');
    for (const o of f.options) { const op = document.createElement('option'); op.value = op.textContent = o; input.append(op); }
    input.value = f.value; input.onchange = () => send(f.key, input.value);
  } else {
    input = document.createElement('input'); input.type = 'text'; input.value = f.value;
    input.onchange = () => send(f.key, input.value.trim());
  }
  input.dataset.key = f.key; prev[f.key] = f.value;
  row.append(t, input); groups[f.group].append(row);
}
if (!groups['Themes']) themesGroup();
document.getElementById('themes-dir').textContent = THEMES_DIR;
document.getElementById('no-themes').hidden = hasThemes;
setStatus(STATUS);
</script></body></html>
"##;
