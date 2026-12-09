// SPDX-FileCopyrightText: 2026 Reedman27
// SPDX-License-Identifier: LGPL-3.0-or-later
//! Theme engine: user CSS files, online theme links and an accent colour, turned into one
//! script that installs a `<style>` element in the page. Pure logic, no CEF or Qt.
//!
//! Layout in the config directory:
//!   themes/<name>.css      theme files, enabled by name in settings.json ("themes": ["name"])
//!   themes/sources.json    where downloaded themes came from (name -> https URL), for updates
//!   quick.css              always applied last (quick CSS)
//!
//! Theme files use the BetterDiscord / Vencord header (`/** @name ... @author ... */`), so
//! themes written for those clients drop in unchanged.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

pub const STYLE_ELEMENT_ID: &str = "rustcord-theme";
/// Refuse absurdly large CSS so a bad file cannot stall page load.
pub const MAX_CSS_BYTES: usize = 2 * 1024 * 1024;
/// Longest theme name accepted (it is a file name).
pub const MAX_NAME_LEN: usize = 64;

/// `#rgb`, `#rrggbb` or `#rrggbbaa` only. Anything else is rejected so the value can be
/// placed into CSS without escaping concerns.
pub fn valid_hex_color(s: &str) -> bool {
    let Some(hex) = s.strip_prefix('#') else {
        return false;
    };
    matches!(hex.len(), 3 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit())
}

/// Theme names are file stems: letters, digits, `-`, `_`, `.` (not leading), no separators.
pub fn valid_theme_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_LEN
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Turn any title (a theme's `@name`, a file name) into a valid theme name, or `None` if
/// nothing usable is left. `Foo Bar.theme.css` becomes `Foo-Bar`.
pub fn sanitize_name(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    for suffix in [".css", ".theme", ".user"] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped;
        }
    }
    let mut out = String::new();
    for c in s.chars() {
        let c = if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
            c
        } else {
            '-'
        };
        // Collapse runs of separators so "a  b" is "a-b", not "a--b".
        if c == '-' && out.ends_with('-') {
            continue;
        }
        out.push(c);
    }
    let out: String = out
        .trim_matches(|c| c == '-' || c == '.')
        .chars()
        .take(MAX_NAME_LEN)
        .collect();
    let out = out.trim_end_matches(['-', '.']).to_string();
    valid_theme_name(&out).then_some(out)
}

/// Names of `*.css` files in `dir`, sorted. Missing directory means no themes.
pub fn discover(dir: &Path) -> Vec<String> {
    discover_ext(dir, "css")
}

/// Names of `*.<ext>` files in `dir` whose stem is a valid name, sorted.
pub fn discover_ext(dir: &Path, ext: &str) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if path.extension()? != ext || !path.is_file() {
                return None;
            }
            let stem = path.file_stem()?.to_str()?.to_string();
            valid_theme_name(&stem).then_some(stem)
        })
        .collect();
    names.sort();
    names
}

pub fn read_css(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() as usize > MAX_CSS_BYTES {
        return None;
    }
    fs::read_to_string(path).ok()
}

pub fn theme_path(config_dir: &Path, name: &str) -> PathBuf {
    config_dir.join("themes").join(format!("{name}.css"))
}

/// True if CSS text loads something from another host (`@import` or `url()` with an
/// http(s) or protocol-relative address). Discord's CSP blocks those unless bypassed.
/// Works on bytes so non-ASCII CSS can never cause a slicing panic.
pub fn css_uses_remote(css: &str) -> bool {
    let b = css.to_ascii_lowercase().into_bytes();
    let mut i = 0;
    while i < b.len() {
        let skip = if b[i..].starts_with(b"@import") {
            7
        } else if b[i..].starts_with(b"url(") {
            4
        } else {
            i += 1;
            continue;
        };
        let mut j = i + skip;
        while j < b.len() && matches!(b[j], b' ' | b'\t' | b'\r' | b'\n' | b'"' | b'\'') {
            j += 1;
        }
        let tail = &b[j..];
        if tail.starts_with(b"http://") || tail.starts_with(b"https://") || tail.starts_with(b"//")
        {
            return true;
        }
        // Continue right after the keyword so `@import url(...)` is seen as `url(` too.
        i += skip;
    }
    false
}

/// An online theme link must be plain https and serialize without characters that could
/// leave a CSS string. Returns the normalized URL.
pub fn valid_online_url(raw: &str) -> Option<String> {
    let u = url::Url::parse(raw.trim()).ok()?;
    if u.scheme() != "https" || u.host_str().is_none_or(str::is_empty) {
        return None;
    }
    if !u.username().is_empty() || u.password().is_some() {
        return None;
    }
    let s = u.to_string();
    if s.len() > 2048
        || s.chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\'' | '\\'))
    {
        return None;
    }
    Some(s)
}

/// Whether the enabled themes, online theme links or quick.css need the CSP bypass to load
/// remote assets.
pub fn needs_csp_bypass(config_dir: &Path, enabled: &[String], online: &[String]) -> bool {
    online.iter().any(|u| valid_online_url(u).is_some())
        || enabled
            .iter()
            .filter(|n| valid_theme_name(n))
            .filter_map(|n| read_css(&theme_path(config_dir, n)))
            .chain(read_css(&config_dir.join("quick.css")))
            .any(|css| css_uses_remote(&css))
}

/// Split CSS into its top-level `@import` statements and everything else.
///
/// CSS only honours `@import` before any other rule, so when several files are concatenated
/// (accent variables, theme A, theme B, quick.css) the imports of every file must be moved to
/// the front or the browser silently drops them. Comments and strings are respected, and
/// `@charset` (only valid as the first bytes of a real file) is dropped.
pub fn split_imports(css: &str) -> (Vec<String>, String) {
    let b = css.as_bytes();
    let mut imports = Vec::new();
    let mut rest = String::with_capacity(css.len());
    let mut depth = 0usize;
    let mut i = 0;
    let mut copied = 0; // bytes of `css` already handled (copied to `rest` or taken)

    // Index just past a string starting at `i` (b[i] is the quote).
    let skip_string = |mut i: usize| -> usize {
        let q = b[i];
        i += 1;
        while i < b.len() {
            match b[i] {
                b'\\' => i += 2,
                c if c == q || c == b'\n' => return i + 1,
                _ => i += 1,
            }
        }
        b.len()
    };
    let skip_comment = |i: usize| -> usize {
        match css[i + 2..].find("*/") {
            Some(p) => i + 2 + p + 2,
            None => b.len(),
        }
    };
    // End of an at-rule statement starting at `i`: index just past its `;` (or end of input).
    let statement_end = |mut i: usize| -> usize {
        let mut parens = 0usize;
        while i < b.len() {
            match b[i] {
                b'"' | b'\'' => {
                    i = skip_string(i);
                    continue;
                }
                b'/' if b.get(i + 1) == Some(&b'*') => {
                    i = skip_comment(i);
                    continue;
                }
                b'(' => parens += 1,
                b')' => parens = parens.saturating_sub(1),
                b';' if parens == 0 => return i + 1,
                b'{' | b'}' if parens == 0 => return i, // malformed: stop before the block
                _ => {}
            }
            i += 1;
        }
        b.len()
    };
    let at_keyword = |i: usize, kw: &[u8]| -> bool {
        b.len() >= i + kw.len()
            && b[i..i + kw.len()].eq_ignore_ascii_case(kw)
            && !b
                .get(i + kw.len())
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'-' || *c == b'_')
    };

    while i < b.len() {
        match b[i] {
            b'"' | b'\'' => i = skip_string(i),
            b'/' if b.get(i + 1) == Some(&b'*') => i = skip_comment(i),
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b'@' if depth == 0 && (at_keyword(i, b"@import") || at_keyword(i, b"@charset")) => {
                let end = statement_end(i);
                rest.push_str(&css[copied..i]);
                if at_keyword(i, b"@import") {
                    let stmt = css[i..end].trim().to_string();
                    let stmt = if stmt.ends_with(';') {
                        stmt
                    } else {
                        format!("{stmt};")
                    };
                    imports.push(stmt);
                }
                i = end;
                copied = end;
            }
            _ => i += 1,
        }
    }
    rest.push_str(&css[copied.min(css.len())..]);
    (imports, rest)
}

/// Everything that goes into the page's theme style element.
#[derive(Debug, Clone, Copy, Default)]
pub struct CssInput<'a> {
    pub enabled: &'a [String],
    pub online: &'a [String],
    pub accent: Option<&'a str>,
    pub mode: Option<&'a str>,
}

/// Concatenate online theme links, the accent variable, enabled themes (in the order given)
/// and quick CSS. Every `@import` is hoisted to the top so it is honoured. Unknown or invalid
/// theme names and links are skipped.
pub fn build(config_dir: &Path, input: CssInput<'_>) -> String {
    let mut imports: Vec<String> = input
        .online
        .iter()
        .filter_map(|u| valid_online_url(u))
        .map(|u| format!("@import url(\"{u}\");"))
        .collect();
    let mut body = String::new();
    if let Some(a) = input.accent.filter(|a| valid_hex_color(a)) {
        body.push_str(&format!(":root{{--rustcord-accent:{a};}}\n"));
    }
    if let Some(m) = input.mode.filter(|m| matches!(*m, "dark" | "light")) {
        body.push_str(&format!(":root{{color-scheme:{m};}}\n"));
    }
    let mut add = |label: String, css: String| {
        let (imp, rest) = split_imports(&css);
        imports.extend(imp);
        body.push_str(&format!("/* {label} */\n{rest}\n"));
    };
    for name in input.enabled.iter().filter(|n| valid_theme_name(n)) {
        if let Some(css) = read_css(&theme_path(config_dir, name)) {
            add(format!("theme: {name}"), css);
        }
    }
    if let Some(css) = read_css(&config_dir.join("quick.css")) {
        add("quick.css".into(), css);
    }
    if imports.is_empty() {
        return body;
    }
    let mut out = imports.join("\n");
    out.push('\n');
    out.push_str(&body);
    out
}

/// Older signature kept for callers that have no online themes.
pub fn build_css(
    config_dir: &Path,
    enabled: &[String],
    accent: Option<&str>,
    mode: Option<&str>,
) -> String {
    build(
        config_dir,
        CssInput {
            enabled,
            online: &[],
            accent,
            mode,
        },
    )
}

/// JavaScript that creates, replaces or (for empty CSS) removes the theme `<style>` element.
/// The CSS is embedded as a JSON string literal, so quotes, newlines and `</style>` cannot
/// break out.
///
/// The element is appended to `<html>` after `<head>` and `<body>`: Discord adds stylesheets
/// to `<head>` lazily, and a theme in `<head>` would lose to them on equal specificity. A
/// small observer watches only the direct children of `<html>` (not the whole, very busy,
/// subtree) and puts the element back at the end if it is removed or something is added
/// after it. Running the script again (live apply) replaces the CSS in place.
pub fn injection_script(css: &str) -> String {
    // serde_json escapes control characters and quotes; `<` is additionally escaped so the
    // literal can never contain a closing tag if this script is ever inlined in HTML.
    let literal = serde_json::to_string(css)
        .unwrap_or_else(|_| "\"\"".into())
        .replace('<', "\\u003c")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    format!(
        "(function(){{var id={id};var css={literal};var root=document.documentElement;\
if(window.__rustcordThemeObs){{window.__rustcordThemeObs.disconnect();window.__rustcordThemeObs=null;}}\
var el=document.getElementById(id);\
if(!css){{if(el)el.remove();return;}}\
function put(){{el=document.getElementById(id);\
if(!el){{el=document.createElement('style');el.id=id;}}\
if(el.textContent!==css)el.textContent=css;\
if(el.parentNode!==root||root.lastElementChild!==el)root.appendChild(el);}}\
put();\
try{{var t=0;window.__rustcordThemeObs=new MutationObserver(function(){{\
var cur=document.getElementById(id);\
if((!cur||root.lastElementChild!==cur)&&!t){{t=setTimeout(function(){{t=0;put();}},30);}}}});\
window.__rustcordThemeObs.observe(root,{{childList:true}});}}catch(e){{}}\
}})();",
        id = serde_json::to_string(STYLE_ELEMENT_ID).unwrap_or_default(),
    )
}

// ---------------------------------------------------------------------------------------
// Theme metadata and files

/// The BetterDiscord / Vencord header of a theme or plugin.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Meta {
    pub name: String,
    pub author: String,
    pub description: String,
    pub version: String,
    pub source: String,
    pub website: String,
}

fn clean_meta_value(v: &str) -> String {
    v.chars()
        .filter(|c| !c.is_control())
        .take(300)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Read the header of a theme or plugin: the first `/** ... */` block with `@key value`
/// lines, a `// ==UserScript==` block with `// @key value` lines, or the legacy
/// BetterDiscord `//META{json}*//` line. Unknown keys are ignored.
pub fn parse_meta(text: &str) -> Meta {
    let mut m = Meta::default();
    let head: String = text.chars().take(16 * 1024).collect();
    let t = head.trim_start_matches('\u{feff}').trim_start();
    let mut set = |key: &str, value: &str| {
        let v = clean_meta_value(value);
        let slot = match key.to_ascii_lowercase().as_str() {
            "name" => &mut m.name,
            "author" | "authors" => &mut m.author,
            "description" => &mut m.description,
            "version" => &mut m.version,
            "source" | "updateurl" => &mut m.source,
            "website" | "homepage" | "homepageurl" => &mut m.website,
            _ => return,
        };
        if slot.is_empty() {
            *slot = v;
        }
    };
    if let Some(rest) = t.strip_prefix("//META") {
        if let Some(end) = rest.find("*//") {
            if let Ok(serde_json::Value::Object(o)) =
                serde_json::from_str::<serde_json::Value>(&rest[..end])
            {
                for (k, v) in o {
                    if let Some(s) = v.as_str() {
                        set(&k, s);
                    }
                }
            }
        }
    } else if t.starts_with("/*") {
        let end = t.find("*/").unwrap_or(t.len());
        for line in t[2..end].lines() {
            let line = line.trim().trim_start_matches('*').trim();
            if let Some(kv) = line.strip_prefix('@') {
                let (k, v) = kv.split_once(char::is_whitespace).unwrap_or((kv, ""));
                set(k, v);
            }
        }
    } else if t.starts_with("// ==UserScript==") {
        for line in t.lines().skip(1) {
            let line = line.trim();
            if line.starts_with("// ==/UserScript==") {
                break;
            }
            if let Some(kv) = line
                .strip_prefix("//")
                .map(str::trim)
                .and_then(|l| l.strip_prefix('@'))
            {
                let (k, v) = kv.split_once(char::is_whitespace).unwrap_or((kv, ""));
                set(k, v);
            }
        }
    }
    m
}

/// One theme as the settings window lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ThemeInfo {
    pub name: String,
    pub enabled: bool,
    /// Position in the enabled list (applied in this order), or -1.
    pub order: i64,
    pub meta: Meta,
    /// Loads assets from other hosts (needs the CSP bypass).
    pub remote: bool,
    pub size: u64,
    /// Where it was downloaded from, if it was installed from a link.
    pub source_url: String,
}

fn sources_path(config_dir: &Path) -> PathBuf {
    config_dir.join("themes").join("sources.json")
}

pub fn sources(config_dir: &Path) -> BTreeMap<String, String> {
    fs::read(sources_path(config_dir))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_sources(config_dir: &Path, map: &BTreeMap<String, String>) -> Result<(), String> {
    crate::settings::save_atomic(&sources_path(config_dir), map).map_err(|e| e.to_string())
}

/// Enabled themes first (in the order they apply), then the others by name.
pub fn list(config_dir: &Path, enabled: &[String]) -> Vec<ThemeInfo> {
    let srcs = sources(config_dir);
    let mut found = discover(&config_dir.join("themes"));
    found.sort_by_key(|n| {
        (
            enabled.iter().position(|e| e == n).unwrap_or(usize::MAX),
            n.to_ascii_lowercase(),
        )
    });
    found
        .into_iter()
        .map(|name| {
            let path = theme_path(config_dir, &name);
            let css = read_css(&path).unwrap_or_default();
            let order = enabled
                .iter()
                .position(|e| *e == name)
                .map_or(-1, |p| p as i64);
            ThemeInfo {
                enabled: order >= 0,
                order,
                meta: parse_meta(&css),
                remote: css_uses_remote(&css),
                size: fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
                source_url: srcs.get(&name).cloned().unwrap_or_default(),
                name,
            }
        })
        .collect()
}

/// Check text before it is saved as a theme: size, no NUL, and not an HTML page (a download
/// that hit an error page or a GitHub "blob" view instead of the raw file).
pub fn validate_css_text(text: &str) -> Result<(), String> {
    if text.len() > MAX_CSS_BYTES {
        return Err(format!(
            "theme is larger than {} MB",
            MAX_CSS_BYTES / 1024 / 1024
        ));
    }
    if text.contains('\0') {
        return Err("theme contains NUL bytes; not a CSS file".into());
    }
    let head = text.trim_start_matches('\u{feff}').trim_start();
    let lower: String = head
        .chars()
        .take(64)
        .collect::<String>()
        .to_ascii_lowercase();
    if lower.starts_with("<!doctype") || lower.starts_with("<html") || lower.starts_with('<') {
        return Err("this is an HTML page, not CSS (for GitHub use the \"Raw\" link)".into());
    }
    Ok(())
}

/// Write a theme file atomically (validated).
pub fn write_theme(config_dir: &Path, name: &str, text: &str) -> Result<(), String> {
    if !valid_theme_name(name) {
        return Err(format!("invalid theme name `{name}`"));
    }
    validate_css_text(text)?;
    write_text_atomic(&theme_path(config_dir, name), text)
}

pub fn write_text_atomic(path: &Path, text: &str) -> Result<(), String> {
    let dir = path.parent().ok_or("no parent directory")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".tmp{}", std::process::id()));
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// A name based on `wanted` that no file in `dir` with `ext` uses yet (`x`, `x-2`, `x-3` ...).
pub fn unique_name(dir: &Path, wanted: &str, ext: &str) -> String {
    let exists = |n: &str| dir.join(format!("{n}.{ext}")).exists();
    if !exists(wanted) {
        return wanted.to_string();
    }
    (2..)
        .map(|i| {
            let suffix = format!("-{i}");
            let base: String = wanted.chars().take(MAX_NAME_LEN - suffix.len()).collect();
            format!("{base}{suffix}")
        })
        .find(|n| !exists(n))
        .expect("unbounded range")
}

/// Save new theme text under a name taken from its `@name` header, else `fallback`.
/// Never overwrites: a clash gets a `-2` suffix. Returns the name used.
pub fn import_text(config_dir: &Path, text: &str, fallback: &str) -> Result<String, String> {
    validate_css_text(text)?;
    let meta = parse_meta(text);
    let base = sanitize_name(&meta.name)
        .or_else(|| sanitize_name(fallback))
        .unwrap_or_else(|| "theme".into());
    let name = unique_name(&config_dir.join("themes"), &base, "css");
    write_theme(config_dir, &name, text)?;
    Ok(name)
}

/// Record (or clear, with `None`) the link a theme was downloaded from.
pub fn set_source(config_dir: &Path, name: &str, url: Option<&str>) -> Result<(), String> {
    let mut map = sources(config_dir);
    match url {
        Some(u) => map.insert(name.to_string(), u.to_string()),
        None => map.remove(name),
    };
    save_sources(config_dir, &map)
}

/// Delete a theme file and its recorded source. Settings are the caller's job.
pub fn delete(config_dir: &Path, name: &str) -> Result<(), String> {
    if !valid_theme_name(name) {
        return Err(format!("invalid theme name `{name}`"));
    }
    match fs::remove_file(theme_path(config_dir, name)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    if sources(config_dir).contains_key(name) {
        set_source(config_dir, name, None)?;
    }
    Ok(())
}

/// A commented starting point for a new theme.
pub const TEMPLATE: &str = r#"/**
 * @name My Theme
 * @author You
 * @description Describe what this theme changes.
 * @version 1.0.0
 */

/* Online assets work too, e.g.:
   @import url("https://example.com/theme.css");
   Rustcord moves every @import to the top for you and bypasses Discord's CSP for it. */

/* Your accent colour from Settings > Appearance is available as var(--rustcord-accent).
   Discord's colours are CSS variables; set them on the theme classes so they win. */
.theme-dark,
.theme-darker,
.theme-midnight,
.theme-light {
  /* --background-primary: #1e1f22; */
}
"#;

/// A starter theme shipped with Rustcord: pure black backgrounds for OLED screens.
/// Sets both the long-standing variable names and the ones from Discord's 2025 visual
/// refresh; whichever the running client uses takes effect, the rest are ignored.
pub const STARTER_OLED: &str = r#"/**
 * @name OLED Black
 * @author Rustcord
 * @description Pure black backgrounds for OLED screens. Uses your accent colour for mentions and focus.
 * @version 1.0.0
 */
.theme-dark,
.theme-darker,
.theme-midnight {
  --background-primary: #000;
  --background-secondary: #000;
  --background-secondary-alt: #050505;
  --background-tertiary: #000;
  --background-floating: #0a0a0a;
  --background-mobile-primary: #000;
  --background-mobile-secondary: #000;
  --channeltextarea-background: #0b0b0b;
  --modal-background: #050505;
  --input-background: #0b0b0b;
  --background-base-lowest: #000;
  --background-base-lower: #000;
  --background-base-low: #000;
  --background-surface-high: #0a0a0a;
  --background-surface-higher: #0d0d0d;
  --background-surface-highest: #111;
  --chat-background-default: #000;
  --bg-base-primary: #000;
  --bg-base-secondary: #000;
  --bg-base-tertiary: #000;
  --scrollbar-auto-track: transparent;
  --scrollbar-thin-track: transparent;
}
"#;

/// A starter that only pulls Discord's brand colour toward your accent colour.
pub const STARTER_ACCENT: &str = r#"/**
 * @name Accent Everywhere
 * @author Rustcord
 * @description Uses the accent colour from Rustcord's settings for Discord's brand colour, links and mentions.
 * @version 1.0.0
 */
:root {
  --brand-500: var(--rustcord-accent, #5865f2);
  --brand-experiment: var(--rustcord-accent, #5865f2);
  --brand-experiment-500: var(--rustcord-accent, #5865f2);
  --text-link: var(--rustcord-accent, #00a8fc);
  --control-brand-foreground: var(--rustcord-accent, #5865f2);
}
"#;

/// Starter themes by file name.
pub const STARTERS: &[(&str, &str)] = &[
    ("oled-black", STARTER_OLED),
    ("accent-everywhere", STARTER_ACCENT),
];

/// Write the starter themes that are not present yet. Returns the names written.
pub fn install_starters(config_dir: &Path) -> Result<Vec<String>, String> {
    let mut written = Vec::new();
    for (name, css) in STARTERS {
        if !theme_path(config_dir, name).exists() {
            write_theme(config_dir, name, css)?;
            written.push(name.to_string());
        }
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rustcord-theme-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("themes")).unwrap();
        d
    }

    #[test]
    fn hex_colours() {
        for ok in ["#fff", "#FFFFFF", "#12345678", "#5865f2"] {
            assert!(valid_hex_color(ok), "{ok}");
        }
        for bad in [
            "",
            "fff",
            "#ff",
            "#ggg",
            "#12345",
            "red",
            "#fff;}body{display:none",
            "#fff\n",
        ] {
            assert!(!valid_hex_color(bad), "{bad:?}");
        }
    }

    #[test]
    fn theme_names() {
        assert!(valid_theme_name("midnight-2"));
        assert!(valid_theme_name("a.b_c"));
        for bad in ["", ".hidden", "../x", "a/b", "a b", "a\\b"] {
            assert!(!valid_theme_name(bad), "{bad:?}");
        }
        assert!(!valid_theme_name(&"a".repeat(MAX_NAME_LEN + 1)));
    }

    #[test]
    fn sanitizes_names() {
        assert_eq!(
            sanitize_name("Foo Bar.theme.css").as_deref(),
            Some("Foo-Bar")
        );
        assert_eq!(
            sanitize_name("  ../../etc/passwd").as_deref(),
            Some("etc-passwd")
        );
        assert_eq!(
            sanitize_name("Ünïcode ✨ Theme").as_deref(),
            Some("n-code-Theme")
        );
        assert_eq!(sanitize_name("...").as_deref(), None);
        assert_eq!(sanitize_name("").as_deref(), None);
        let long = sanitize_name(&"x".repeat(200)).unwrap();
        assert_eq!(long.len(), MAX_NAME_LEN);
    }

    #[test]
    fn discovers_only_valid_css() {
        let d = tmpdir("discover");
        fs::write(d.join("themes/zeta.css"), "a{}").unwrap();
        fs::write(d.join("themes/alpha.css"), "a{}").unwrap();
        fs::write(d.join("themes/notes.txt"), "x").unwrap();
        fs::write(d.join("themes/.hidden.css"), "x").unwrap();
        fs::create_dir_all(d.join("themes/dir.css")).unwrap();
        assert_eq!(discover(&d.join("themes")), vec!["alpha", "zeta"]);
        assert!(discover(&d.join("missing")).is_empty());
    }

    #[test]
    fn builds_in_order_and_skips_bad_names() {
        let d = tmpdir("build");
        fs::write(d.join("themes/one.css"), ".one{}").unwrap();
        fs::write(d.join("themes/two.css"), ".two{}").unwrap();
        fs::write(d.join("quick.css"), ".quick{}").unwrap();
        let css = build_css(
            &d,
            &[
                "two".into(),
                "one".into(),
                "../etc".into(),
                "missing".into(),
            ],
            Some("#abcdef"),
            Some("dark"),
        );
        let (a, t, o, q) = (
            css.find("--rustcord-accent:#abcdef").unwrap(),
            css.find(".two{}").unwrap(),
            css.find(".one{}").unwrap(),
            css.find(".quick{}").unwrap(),
        );
        assert!(a < t && t < o && o < q, "{css}");
        assert!(css.contains("color-scheme:dark"));
        assert!(!css.contains("etc"));
    }

    #[test]
    fn imports_are_hoisted_above_every_rule() {
        // The bug this guards against: with an accent colour set, `:root{...}` came first and
        // the browser ignored every theme's @import.
        let d = tmpdir("hoist");
        fs::write(
            d.join("themes/a.css"),
            "/** @name A */\n@import url(https://x.test/a.css);\n.a{}",
        )
        .unwrap();
        fs::write(
            d.join("themes/b.css"),
            ".b{content:\"@import url(no)\"}\n/* @import url(no2); */\n@IMPORT 'https://x.test/b.css' screen;",
        )
        .unwrap();
        fs::write(
            d.join("quick.css"),
            "@charset \"utf-8\";\n@import url(\"https://x.test/q.css\");\n.q{}",
        )
        .unwrap();
        let online = vec![
            "https://x.test/online.css".to_string(),
            "javascript:alert(1)".into(),
        ];
        let css = build(
            &d,
            CssInput {
                enabled: &["a".into(), "b".into()],
                online: &online,
                accent: Some("#123456"),
                mode: None,
            },
        );
        let first_rule = css.find(":root").unwrap();
        for imp in [
            "@import url(\"https://x.test/online.css\");",
            "@import url(https://x.test/a.css);",
            "@IMPORT 'https://x.test/b.css' screen;",
            "@import url(\"https://x.test/q.css\");",
        ] {
            let at = css
                .find(imp)
                .unwrap_or_else(|| panic!("{imp} missing in {css}"));
            assert!(at < first_rule, "{imp} after a rule:\n{css}");
        }
        // Imports in strings and comments stay where they are; @charset is dropped.
        assert!(css.contains(".b{content:\"@import url(no)\"}"));
        assert!(css.contains("/* @import url(no2); */"));
        assert!(!css.contains("@charset"));
        assert!(!css.contains("javascript"));
        assert!(css.find("online.css").unwrap() < css.find("a.css").unwrap());
    }

    #[test]
    fn split_imports_edge_cases() {
        let (i, r) = split_imports("@media x{@import url(a);} .y{}");
        assert!(i.is_empty(), "nested import is not top-level: {i:?}");
        assert_eq!(r, "@media x{@import url(a);} .y{}");
        let (i, r) = split_imports("@import url(\"a;b\");.x{}");
        assert_eq!(i, vec!["@import url(\"a;b\");"]);
        assert_eq!(r, ".x{}");
        let (i, _) = split_imports("@import url(unterminated");
        assert_eq!(i, vec!["@import url(unterminated;"]);
        let (i, r) = split_imports("@importfoo x; .a{}");
        assert!(i.is_empty());
        assert_eq!(r, "@importfoo x; .a{}");
        // Non-ASCII never panics.
        let (_, r) = split_imports("/* é */ .é{content:'✨'} @import 'x';");
        assert!(r.contains(".é{"));
    }

    #[test]
    fn online_urls_are_strict() {
        assert_eq!(
            valid_online_url(" https://raw.githubusercontent.com/a/b/main/x.theme.css ").as_deref(),
            Some("https://raw.githubusercontent.com/a/b/main/x.theme.css")
        );
        // Quotes are percent-encoded by the URL parser, so they cannot end the CSS string.
        let q = valid_online_url("https://x.test/a\".css").unwrap();
        assert!(!q.contains('"'));
        for bad in [
            "http://x.test/a.css",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "https://user:pw@x.test/a.css",
            "not a url",
            "",
        ] {
            assert!(valid_online_url(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn rejects_bad_accent_and_mode() {
        let d = tmpdir("accent");
        let css = build_css(&d, &[], Some("red;}x{"), Some("neon"));
        assert!(css.is_empty(), "{css}");
    }

    #[test]
    fn oversized_css_is_ignored() {
        let d = tmpdir("big");
        fs::write(d.join("quick.css"), vec![b'a'; MAX_CSS_BYTES + 1]).unwrap();
        assert!(build_css(&d, &[], None, None).is_empty());
    }

    #[test]
    fn script_cannot_break_out_of_the_literal() {
        let evil = "a{}\"; alert(1); //</style><script>x</script>\u{2028}\n";
        let js = injection_script(evil);
        assert!(!js.contains("</style>"));
        assert!(!js.contains('\u{2028}'));
        // the payload only appears inside the escaped literal
        assert!(js.contains("\\\"; alert(1); //\\u003c/style>"));
        assert!(js.starts_with("(function(){var id=\"rustcord-theme\""));
        // Observer is scoped to <html>'s children, not the whole document.
        assert!(!js.contains("subtree"));
    }

    #[test]
    fn detects_remote_css() {
        for yes in [
            "@import url(https://x.test/a.css);",
            "@import \"https://x.test/a.css\";",
            "a{background:url( 'http://x.test/i.png')}",
            "@import url(//x.test/a.css);",
            "@IMPORT URL(HTTPS://X.TEST/A.CSS);",
        ] {
            assert!(css_uses_remote(yes), "{yes}");
        }
        for no in [
            "a{color:red}",
            "a{background:url(data:image/png;base64,AAA)}",
            "@import url(local.css);",
            "a{content:\"é\"}",
        ] {
            assert!(!css_uses_remote(no), "{no}");
        }
    }

    #[test]
    fn bypass_needed_only_for_remote_themes() {
        let d = tmpdir("remote");
        fs::write(d.join("themes/local.css"), "a{color:red}").unwrap();
        fs::write(
            d.join("themes/online.css"),
            "@import url(https://x.test/t.css);",
        )
        .unwrap();
        assert!(!needs_csp_bypass(&d, &["local".into()], &[]));
        assert!(needs_csp_bypass(
            &d,
            &["local".into(), "online".into()],
            &[]
        ));
        assert!(!needs_csp_bypass(&d, &[], &[]));
        assert!(needs_csp_bypass(&d, &[], &["https://x.test/a.css".into()]));
        assert!(!needs_csp_bypass(&d, &[], &["http://x.test/a.css".into()]));
        fs::write(
            d.join("quick.css"),
            "a{background:url(https://x.test/i.png)}",
        )
        .unwrap();
        assert!(needs_csp_bypass(&d, &[], &[]));
    }

    #[test]
    fn parses_all_header_styles() {
        let bd = "/**\n * @name Clear Vision\n * @author Zerebos, Ahlawat\n * @description Glass.\n * @version 7.0.1\n * @source https://github.com/x\n * @invite abc\n */\n.a{}";
        let m = parse_meta(bd);
        assert_eq!(m.name, "Clear Vision");
        assert_eq!(m.author, "Zerebos, Ahlawat");
        assert_eq!(m.version, "7.0.1");
        assert_eq!(m.source, "https://github.com/x");
        let legacy = "//META{\"name\":\"Old\",\"author\":\"Me\",\"version\":\"1\"}*//\n.a{}";
        assert_eq!(parse_meta(legacy).name, "Old");
        let us = "// ==UserScript==\n// @name        Hello\n// @description Says hi\n// @run-at document-start\n// ==/UserScript==\nx()";
        let m = parse_meta(us);
        assert_eq!(
            (m.name.as_str(), m.description.as_str()),
            ("Hello", "Says hi")
        );
        assert_eq!(parse_meta(".a{}"), Meta::default());
        // control characters are stripped from values
        assert_eq!(parse_meta("/** @name A\u{7}B */").name, "AB");
    }

    #[test]
    fn list_import_delete_and_sources() {
        let d = tmpdir("list");
        assert!(import_text(&d, "<!DOCTYPE html><p>404", "x").is_err());
        let a = import_text(&d, "/** @name Night Owl */ .a{}", "file.css").unwrap();
        assert_eq!(a, "Night-Owl");
        let b = import_text(&d, "/** @name Night Owl */ .b{}", "file.css").unwrap();
        assert_eq!(b, "Night-Owl-2");
        let c = import_text(
            &d,
            ".c{background:url(https://x.test/i.png)}",
            "Plain.theme.css",
        )
        .unwrap();
        assert_eq!(c, "Plain");
        set_source(&d, &c, Some("https://x.test/Plain.theme.css")).unwrap();
        let l = list(&d, std::slice::from_ref(&b));
        assert_eq!(l[0].name, b);
        assert!(l[0].enabled && l[0].order == 0);
        let plain = l.iter().find(|t| t.name == "Plain").unwrap();
        assert!(plain.remote && !plain.enabled && plain.order == -1);
        assert_eq!(plain.source_url, "https://x.test/Plain.theme.css");
        delete(&d, "Plain").unwrap();
        delete(&d, "Plain").unwrap(); // already gone: fine
        assert!(sources(&d).is_empty());
        assert!(delete(&d, "../x").is_err());
    }

    #[test]
    fn starters_install_once_and_are_valid() {
        let d = tmpdir("starters");
        let w = install_starters(&d).unwrap();
        assert_eq!(w.len(), STARTERS.len());
        assert!(install_starters(&d).unwrap().is_empty());
        for (name, css) in STARTERS {
            assert!(valid_theme_name(name));
            assert!(!parse_meta(css).name.is_empty());
            assert!(!css_uses_remote(css));
        }
        assert_eq!(parse_meta(TEMPLATE).name, "My Theme");
    }
}
