// SPDX-FileCopyrightText: 2026 Reedman27
// SPDX-License-Identifier: LGPL-3.0-or-later
//! The settings window's backend: a JSON request in, a JSON reply out. Keeping it here, in
//! pure Rust, means the window (C++/Qt) holds no policy and everything it can do is covered
//! by unit tests. Downloads go through a function the caller provides, so tests need no
//! network.
//!
//! Request: `{"op": "...", ...arguments}`. Reply: `{"ok": true, ...}` or
//! `{"ok": false, "error": "message for the user"}`.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::mods::{self, ModClient};
use crate::settings::{self, Settings};
use crate::{edit, plugins, theme};

/// Downloads `url`, reading at most `limit` bytes (more means "too large").
pub type Fetch<'a> = &'a dyn Fn(&str, usize) -> Result<Vec<u8>, String>;

pub struct Ctx<'a> {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    /// This executable, for the autostart entry.
    pub exe: String,
    pub fetch: Fetch<'a>,
}

impl Ctx<'_> {
    fn settings_path(&self) -> PathBuf {
        self.config_dir.join("settings.json")
    }
    pub fn load(&self) -> Settings {
        settings::load_or_default(&self.settings_path())
    }
    fn save(&self, s: &Settings) -> Result<(), String> {
        settings::save_atomic(&self.settings_path(), s)
            .map_err(|e| format!("cannot save settings: {e}"))
    }
    /// Load, change, save. Nothing is written if `f` fails.
    fn update(&self, f: impl FnOnce(&mut Settings) -> Result<(), String>) -> Result<(), String> {
        let mut s = self.load();
        f(&mut s)?;
        self.save(&s)
    }
    fn quick_css(&self) -> PathBuf {
        self.config_dir.join("quick.css")
    }
}

/// Handle one request (a JSON string) and return the reply as a JSON string.
pub fn handle(ctx: &Ctx<'_>, request: &str) -> String {
    let reply = match serde_json::from_str::<Value>(request) {
        Ok(req) => dispatch(ctx, &req),
        Err(e) => Err(format!("bad request: {e}")),
    };
    match reply {
        Ok(Value::Object(mut m)) => {
            m.insert("ok".into(), Value::Bool(true));
            Value::Object(m).to_string()
        }
        Ok(other) => json!({"ok": true, "value": other}).to_string(),
        Err(e) => json!({"ok": false, "error": e}).to_string(),
    }
}

fn arg<'v>(req: &'v Value, key: &str) -> Result<&'v str, String> {
    req.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing `{key}`"))
}

fn arg_bool(req: &Value, key: &str) -> Result<bool, String> {
    req.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| format!("missing `{key}`"))
}

/// Read a text file the user picked (theme or plugin), with a size cap.
fn read_user_file(path: &str, limit: usize) -> Result<(String, String), String> {
    let p = Path::new(path);
    let f = fs::File::open(p).map_err(|e| format!("{path}: {e}"))?;
    if !f.metadata().map(|m| m.is_file()).unwrap_or(false) {
        return Err(format!("{path} is not a file"));
    }
    let mut buf = Vec::new();
    f.take(limit as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() > limit {
        return Err(format!("{path} is too large"));
    }
    let text = String::from_utf8(buf).map_err(|_| format!("{path} is not UTF-8 text"))?;
    let file_name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok((text, file_name))
}

/// `github.com/<user>/<repo>/blob/<ref>/<path>` pages are HTML; the raw file lives on
/// raw.githubusercontent.com. Everything else is returned unchanged.
pub fn raw_github_url(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("https://github.com/") {
        let parts: Vec<&str> = rest.splitn(4, '/').collect();
        if parts.len() == 4 && parts[2] == "blob" {
            return format!(
                "https://raw.githubusercontent.com/{}/{}/{}",
                parts[0], parts[1], parts[3]
            );
        }
    }
    url.to_string()
}

fn download_css(ctx: &Ctx<'_>, url: &str) -> Result<(String, String), String> {
    let url = theme::valid_online_url(&raw_github_url(url))
        .ok_or("theme links must be https:// addresses")?;
    let bytes = (ctx.fetch)(&url, theme::MAX_CSS_BYTES + 1)?;
    if bytes.len() > theme::MAX_CSS_BYTES {
        return Err("theme is larger than 2 MB".into());
    }
    let text = String::from_utf8(bytes).map_err(|_| "download is not UTF-8 text".to_string())?;
    theme::validate_css_text(&text)?;
    Ok((text, url))
}

fn file_name_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| {
            u.path_segments()
                .and_then(|mut s| s.next_back().map(str::to_string))
        })
        .map(|s| percent_decode(&s))
        .unwrap_or_default()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        // Works on bytes: slicing the str here could split a multi-byte character.
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Version of this build, for the About page.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

fn dispatch(ctx: &Ctx<'_>, req: &Value) -> Result<Value, String> {
    let op = arg(req, "op")?;
    let cfg = &ctx.config_dir;
    match op {
        // --- generic settings ---
        "fields" => {
            let autostart_on = cfg
                .parent()
                .is_some_and(|x| edit::autostart_path(x).exists());
            Ok(json!({
                "pages": edit::PAGES,
                "fields": edit::fields(&ctx.load(), autostart_on),
            }))
        }
        "apply" => {
            let (key, value) = (arg(req, "key")?, arg(req, "value")?);
            if key == "autostart" {
                let mut s = ctx.load();
                edit::apply_field(&mut s, cfg, &ctx.exe, key, value)?;
            } else {
                ctx.update(|s| edit::apply_field(s, cfg, &ctx.exe, key, value))?;
            }
            Ok(json!({}))
        }
        "info" => Ok(json!({
            "version": VERSION,
            "config_dir": cfg,
            "data_dir": ctx.data_dir,
            "themes_dir": cfg.join("themes"),
            "plugins_dir": plugins::dir(cfg),
            "quick_css": ctx.quick_css(),
        })),

        // --- live theme CSS for the running page ---
        "css" => {
            let s = ctx.load();
            let css = theme::build(
                cfg,
                theme::CssInput {
                    enabled: &s.themes,
                    online: &s.online_themes,
                    accent: s.accent_color.as_deref(),
                    mode: s.color_scheme.as_deref(),
                },
            );
            Ok(json!({
                "script": theme::injection_script(&css),
                "bytes": css.len(),
                "needs_bypass": theme::needs_csp_bypass(cfg, &s.themes, &s.online_themes),
                "zoom": s.zoom_factor(),
            }))
        }

        // --- themes ---
        "themes" => {
            let s = ctx.load();
            Ok(json!({
                "themes": theme::list(cfg, &s.themes),
                "online": s.online_themes,
                "dir": cfg.join("themes"),
            }))
        }
        "theme_enable" => {
            let (name, on) = (arg(req, "name")?, arg_bool(req, "on")?);
            ctx.update(|s| edit::set_theme(s, cfg, name, on))?;
            Ok(json!({}))
        }
        "theme_move" => {
            let name = arg(req, "name")?;
            let delta = req
                .get("delta")
                .and_then(Value::as_i64)
                .ok_or("missing `delta`")?;
            ctx.update(|s| edit::move_theme(s, name, delta))?;
            Ok(json!({}))
        }
        "theme_delete" => {
            let name = arg(req, "name")?;
            ctx.update(|s| edit::set_theme(s, cfg, name, false))?;
            theme::delete(cfg, name)?;
            Ok(json!({}))
        }
        "theme_import_file" => {
            let (text, file) = read_user_file(arg(req, "path")?, theme::MAX_CSS_BYTES)?;
            let name = theme::import_text(cfg, &text, &file)?;
            Ok(json!({"name": name}))
        }
        "theme_install_url" => {
            let (text, url) = download_css(ctx, arg(req, "url")?)?;
            let name = theme::import_text(cfg, &text, &file_name_of(&url))?;
            theme::set_source(cfg, &name, Some(&url))?;
            Ok(json!({"name": name, "url": url}))
        }
        "theme_update" => {
            let name = arg(req, "name")?;
            let url = theme::sources(cfg)
                .get(name)
                .cloned()
                .ok_or("this theme was not installed from a link")?;
            let (text, _) = download_css(ctx, &url)?;
            let changed = theme::read_css(&theme::theme_path(cfg, name)).as_deref() != Some(&text);
            theme::write_theme(cfg, name, &text)?;
            Ok(json!({"changed": changed}))
        }
        "theme_new" => {
            let name = theme::unique_name(&cfg.join("themes"), "my-theme", "css");
            theme::write_theme(cfg, &name, theme::TEMPLATE)?;
            Ok(json!({"name": name}))
        }
        "theme_starters" => Ok(json!({"written": theme::install_starters(cfg)?})),
        "theme_read" => {
            let name = arg(req, "name")?;
            if !theme::valid_theme_name(name) {
                return Err("invalid theme name".into());
            }
            let text = theme::read_css(&theme::theme_path(cfg, name)).ok_or("cannot read theme")?;
            Ok(json!({"text": text}))
        }
        "theme_write" => {
            theme::write_theme(cfg, arg(req, "name")?, arg(req, "text")?)?;
            Ok(json!({}))
        }
        "quick_read" => Ok(json!({
            "text": theme::read_css(&ctx.quick_css()).unwrap_or_default()
        })),
        "quick_write" => {
            let text = arg(req, "text")?;
            theme::validate_css_text(text)?;
            theme::write_text_atomic(&ctx.quick_css(), text)?;
            Ok(json!({}))
        }

        // --- user plugins ---
        "plugins" => {
            let s = ctx.load();
            Ok(json!({"plugins": plugins::list(cfg, &s.plugins), "dir": plugins::dir(cfg)}))
        }
        "plugin_scripts" => {
            let s = ctx.load();
            Ok(json!({
                "start": plugins::bundle(cfg, &s.plugins, plugins::RunAt::DocumentStart),
                "ready": plugins::bundle(cfg, &s.plugins, plugins::RunAt::DocumentReady),
            }))
        }
        "plugin_enable" => {
            let (name, on) = (arg(req, "name")?, arg_bool(req, "on")?);
            ctx.update(|s| edit::set_plugin(s, cfg, name, on))?;
            Ok(json!({}))
        }
        "plugin_delete" => {
            let name = arg(req, "name")?;
            ctx.update(|s| edit::set_plugin(s, cfg, name, false))?;
            plugins::delete(cfg, name)?;
            Ok(json!({}))
        }
        "plugin_import_file" => {
            let (text, file) = read_user_file(arg(req, "path")?, plugins::MAX_PLUGIN_BYTES)?;
            // Imported plugins are never enabled automatically.
            Ok(json!({"name": plugins::import_text(cfg, &text, &file)?}))
        }
        "plugin_new" => {
            let name = theme::unique_name(&plugins::dir(cfg), "my-plugin", "js");
            plugins::write(cfg, &name, plugins::TEMPLATE)?;
            Ok(json!({"name": name}))
        }
        "plugin_read" => {
            let name = arg(req, "name")?;
            Ok(json!({"text": plugins::read(cfg, name).ok_or("cannot read plugin")?}))
        }
        "plugin_write" => {
            plugins::write(cfg, arg(req, "name")?, arg(req, "text")?)?;
            Ok(json!({}))
        }

        // --- Vencord / Equicord ---
        "mods_status" => {
            let s = ctx.load();
            let clients: Vec<Value> = [ModClient::Vencord, ModClient::Equicord]
                .into_iter()
                .map(|c| match mods::manifest(&ctx.data_dir, c) {
                    Some(m) => json!({"name": c.name(), "installed": true, "size": m.size,
                        "sha256": m.sha256, "installed_unix": m.installed_unix, "url": m.url}),
                    None => json!({"name": c.name(), "installed": false}),
                })
                .collect();
            Ok(json!({
                "enabled": s.mod_client.map(|c| c.name()),
                "custom": s.mod_script,
                "clients": clients,
            }))
        }
        "mods_install" => {
            let c = ModClient::parse(arg(req, "client")?).ok_or("unknown client")?;
            let m = install_mod(ctx, c)?;
            Ok(json!({"size": m.size, "sha256": m.sha256}))
        }

        // --- Rich Presence ---
        "games_update" => Ok(json!({"count": update_games(ctx)?})),

        _ => Err(format!("unknown operation `{op}`")),
    }
}

/// Download and record a Vencord / Equicord userscript build.
pub fn install_mod(ctx: &Ctx<'_>, c: ModClient) -> Result<mods::Manifest, String> {
    let bytes = (ctx.fetch)(c.download_url(), mods::MAX_BUNDLE_BYTES + 1)?;
    mods::install(&ctx.data_dir, c, &bytes, c.download_url())
}

pub const GAMES_URL: &str = "https://discord.com/api/v10/applications/detectable";
const MAX_GAMES_BYTES: usize = 64 * 1024 * 1024;

/// Download Discord's list of detectable games. Returns how many executables it knows.
pub fn update_games(ctx: &Ctx<'_>) -> Result<usize, String> {
    let bytes = (ctx.fetch)(GAMES_URL, MAX_GAMES_BYTES + 1)?;
    if bytes.len() > MAX_GAMES_BYTES {
        return Err("game list is unexpectedly large".into());
    }
    let db = crate::games::Db::parse(&bytes)?;
    let path = crate::rpc::detectable_path(&ctx.data_dir);
    let text = String::from_utf8(bytes).map_err(|_| "game list is not UTF-8".to_string())?;
    theme::write_text_atomic(&path, &text)?;
    Ok(db.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rustcord-ctl-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("cfg/rustcord")).unwrap();
        d
    }

    fn call(ctx: &Ctx<'_>, req: Value) -> Value {
        serde_json::from_str(&handle(ctx, &req.to_string())).unwrap()
    }

    fn ok(ctx: &Ctx<'_>, req: Value) -> Value {
        let r = call(ctx, req.clone());
        assert_eq!(r["ok"], true, "{req} -> {r}");
        r
    }

    fn err(ctx: &Ctx<'_>, req: Value) -> String {
        let r = call(ctx, req.clone());
        assert_eq!(r["ok"], false, "{req} should fail: {r}");
        r["error"].as_str().unwrap().to_string()
    }

    fn offline(url: &str, _: usize) -> Result<Vec<u8>, String> {
        match url {
            "https://raw.githubusercontent.com/u/r/main/themes/Cool%20One.theme.css" => {
                Ok(b"/** @name Cool One\n @version 1 */ .cool{}".to_vec())
            }
            "https://x.test/page" => Ok(b"<!doctype html><title>404</title>".to_vec()),
            "https://x.test/huge.css" => Ok(vec![b'a'; theme::MAX_CSS_BYTES + 1]),
            "https://x.test/plain.css" => Ok(b".p{}".to_vec()),
            u if u == ModClient::Equicord.download_url() => {
                Ok(b"// ==UserScript==\nunsafeWindow.Equicord={};".to_vec())
            }
            _ => Err(format!("offline: {url}")),
        }
    }

    fn ctx(d: &Path) -> Ctx<'static> {
        Ctx {
            config_dir: d.join("cfg/rustcord"),
            data_dir: d.join("data"),
            exe: "/usr/bin/rustcord-qt".into(),
            fetch: &offline,
        }
    }

    #[test]
    fn fields_and_apply() {
        let d = tmp("fields");
        let c = ctx(&d);
        let r = ok(&c, json!({"op": "fields"}));
        assert!(r["fields"].as_array().unwrap().len() > 20);
        assert_eq!(r["pages"][0], "General");
        ok(
            &c,
            json!({"op": "apply", "key": "accent_color", "value": "#ff0000"}),
        );
        assert_eq!(c.load().accent_color.as_deref(), Some("#ff0000"));
        assert!(err(&c, json!({"op": "apply", "key": "zoom", "value": "99"})).contains("zoom"));
        ok(
            &c,
            json!({"op": "apply", "key": "autostart", "value": "on"}),
        );
        assert!(d.join("cfg/autostart/rustcord.desktop").exists());
        assert!(err(&c, json!({"op": "nope"})).contains("unknown"));
        assert!(err(&c, json!({"x": 1})).contains("op"));
        assert_eq!(
            serde_json::from_str::<Value>(&handle(&c, "{bad")).unwrap()["ok"],
            false
        );
    }

    #[test]
    fn theme_lifecycle() {
        let d = tmp("themes");
        let c = ctx(&d);
        // Install from a GitHub "blob" page link: rewritten to the raw file.
        let r = ok(
            &c,
            json!({"op": "theme_install_url",
            "url": "https://github.com/u/r/blob/main/themes/Cool%20One.theme.css"}),
        );
        assert_eq!(r["name"], "Cool-One");
        assert!(err(
            &c,
            json!({"op": "theme_install_url", "url": "https://x.test/page"})
        )
        .contains("HTML"));
        assert!(err(
            &c,
            json!({"op": "theme_install_url", "url": "https://x.test/huge.css"})
        )
        .contains("2 MB"));
        assert!(err(
            &c,
            json!({"op": "theme_install_url", "url": "http://x.test/plain.css"})
        )
        .contains("https"));
        let p = ok(
            &c,
            json!({"op": "theme_install_url", "url": "https://x.test/plain.css"}),
        );
        assert_eq!(p["name"], "plain");
        ok(
            &c,
            json!({"op": "theme_enable", "name": "Cool-One", "on": true}),
        );
        ok(
            &c,
            json!({"op": "theme_enable", "name": "plain", "on": true}),
        );
        ok(
            &c,
            json!({"op": "theme_move", "name": "plain", "delta": -1}),
        );
        assert_eq!(c.load().themes, vec!["plain", "Cool-One"]);
        let l = ok(&c, json!({"op": "themes"}));
        assert_eq!(l["themes"][0]["name"], "plain");
        assert_eq!(l["themes"][1]["meta"]["name"], "Cool One");
        assert!(l["themes"][1]["source_url"]
            .as_str()
            .unwrap()
            .starts_with("https://raw."));
        let u = ok(&c, json!({"op": "theme_update", "name": "Cool-One"}));
        assert_eq!(u["changed"], false);
        ok(
            &c,
            json!({"op": "theme_write", "name": "plain", "text": ".changed{}"}),
        );
        assert_eq!(
            ok(&c, json!({"op": "theme_read", "name": "plain"}))["text"],
            ".changed{}"
        );
        assert_eq!(
            ok(&c, json!({"op": "theme_update", "name": "plain"}))["changed"],
            true
        );
        assert!(err(&c, json!({"op": "theme_read", "name": "../../settings"})).contains("invalid"));
        // live CSS reflects enabled themes and quick.css
        ok(&c, json!({"op": "quick_write", "text": ".quick{}"}));
        let css = ok(&c, json!({"op": "css"}));
        let script = css["script"].as_str().unwrap();
        assert!(script.contains(".quick{}") && script.contains(".cool{}"));
        ok(&c, json!({"op": "theme_delete", "name": "Cool-One"}));
        assert_eq!(c.load().themes, vec!["plain"]);
        let n = ok(&c, json!({"op": "theme_new"}));
        assert_eq!(n["name"], "my-theme");
        assert_eq!(ok(&c, json!({"op": "theme_new"}))["name"], "my-theme-2");
        assert_eq!(
            ok(&c, json!({"op": "theme_starters"}))["written"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        // import from a file
        let f = d.join("Mine.theme.css");
        fs::write(&f, ".mine{}").unwrap();
        assert_eq!(
            ok(&c, json!({"op": "theme_import_file", "path": f}))["name"],
            "Mine"
        );
        assert!(err(
            &c,
            json!({"op": "theme_import_file", "path": d.join("missing.css")})
        )
        .contains("missing"));
    }

    #[test]
    fn plugin_lifecycle_and_mods() {
        let d = tmp("plugins");
        let c = ctx(&d);
        let n = ok(&c, json!({"op": "plugin_new"}))["name"]
            .as_str()
            .unwrap()
            .to_string();
        let f = d.join("hello.js");
        fs::write(&f, "/** @name Hello */ console.log(1)").unwrap();
        let h = ok(&c, json!({"op": "plugin_import_file", "path": f}));
        assert_eq!(h["name"], "Hello");
        assert!(
            c.load().plugins.is_empty(),
            "imported plugins start disabled"
        );
        ok(
            &c,
            json!({"op": "plugin_enable", "name": "Hello", "on": true}),
        );
        let sc = ok(&c, json!({"op": "plugin_scripts"}));
        assert!(sc["ready"].as_str().unwrap().contains("console.log(1)"));
        assert_eq!(sc["start"], "");
        let l = ok(&c, json!({"op": "plugins"}));
        assert_eq!(l["plugins"].as_array().unwrap().len(), 2);
        ok(&c, json!({"op": "plugin_write", "name": n, "text": "x()"}));
        assert_eq!(
            ok(&c, json!({"op": "plugin_read", "name": n}))["text"],
            "x()"
        );
        ok(&c, json!({"op": "plugin_delete", "name": "Hello"}));
        assert!(c.load().plugins.is_empty());

        let st = ok(&c, json!({"op": "mods_status"}));
        assert_eq!(st["clients"][1]["installed"], false);
        ok(&c, json!({"op": "mods_install", "client": "equicord"}));
        let st = ok(&c, json!({"op": "mods_status"}));
        assert_eq!(st["clients"][1]["installed"], true);
        assert!(err(&c, json!({"op": "mods_install", "client": "vencord"})).contains("offline"));
        assert!(err(&c, json!({"op": "games_update"})).contains("offline"));
        let info = ok(&c, json!({"op": "info"}));
        assert_eq!(info["version"], VERSION);
    }

    #[test]
    fn url_helpers() {
        assert_eq!(
            raw_github_url("https://github.com/a/b/blob/main/x/y.css"),
            "https://raw.githubusercontent.com/a/b/main/x/y.css"
        );
        assert_eq!(
            raw_github_url("https://github.com/a/b"),
            "https://github.com/a/b"
        );
        assert_eq!(
            file_name_of("https://x.test/a/Cool%20One.theme.css?raw=1"),
            "Cool One.theme.css"
        );
        assert_eq!(percent_decode("%zz%41"), "%zzA");
        assert_eq!(percent_decode("abc%4"), "abc%4");
        assert_eq!(percent_decode("%é%"), "%é%");
    }
}
