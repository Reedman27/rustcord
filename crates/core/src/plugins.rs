// SPDX-FileCopyrightText: 2026 Reedman27
// SPDX-License-Identifier: LGPL-3.0-or-later
//! User plugins: small JavaScript files in `<config>/plugins/<name>.js`, each enabled by
//! name in settings.json (`"plugins": ["name"]`). They complement Vencord / Equicord for
//! people who want one tweak without a whole client mod, and work with or without one.
//!
//! A plugin uses the same header as a theme (`/** @name ... */`) or a userscript header
//! (`// ==UserScript== ... // @run-at document-start`). It runs in the Discord page's main
//! world, on Discord pages only, by default once the document is ready; with
//! `@run-at document-start` it runs before Discord's own scripts (to patch webpack, say).
//!
//! Every plugin is wrapped in its own `try` so one broken plugin cannot stop the others,
//! and gets a tiny API object, `rustcord` (`rustcord.plugin`, `rustcord.addStyle(css)`).
//!
//! Security: a plugin can read everything the Discord page can, including your session.
//! Plugins are therefore off until you enable each one, there is no "install from link"
//! for plugins (pasting a link from a stranger is the classic token-stealing scam), and
//! nothing here downloads or updates code on its own.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::theme::{self, Meta};

/// Same cap as a theme; real plugins are a few kilobytes.
pub const MAX_PLUGIN_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RunAt {
    DocumentStart,
    DocumentReady,
}

pub fn dir(config_dir: &Path) -> PathBuf {
    config_dir.join("plugins")
}

pub fn path(config_dir: &Path, name: &str) -> PathBuf {
    dir(config_dir).join(format!("{name}.js"))
}

pub fn discover(config_dir: &Path) -> Vec<String> {
    theme::discover_ext(&dir(config_dir), "js")
}

pub fn read(config_dir: &Path, name: &str) -> Option<String> {
    if !theme::valid_theme_name(name) {
        return None;
    }
    let p = path(config_dir, name);
    let meta = std::fs::metadata(&p).ok()?;
    if !meta.is_file() || meta.len() as usize > MAX_PLUGIN_BYTES {
        return None;
    }
    std::fs::read_to_string(p).ok()
}

/// `@run-at document-start` (userscript or JSDoc header) means start; anything else ready.
pub fn run_at(src: &str) -> RunAt {
    let head: String = src.chars().take(16 * 1024).collect();
    let header_end = head
        .find("*/")
        .or_else(|| head.find("==/UserScript=="))
        .unwrap_or(0);
    let start = head[..header_end].lines().any(|l| {
        let l = l
            .trim()
            .trim_start_matches('/')
            .trim_start_matches('*')
            .trim();
        l.strip_prefix("@run-at")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("document-start"))
    });
    if start {
        RunAt::DocumentStart
    } else {
        RunAt::DocumentReady
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PluginInfo {
    pub name: String,
    pub enabled: bool,
    pub meta: Meta,
    pub run_at: RunAt,
    pub size: u64,
}

pub fn list(config_dir: &Path, enabled: &[String]) -> Vec<PluginInfo> {
    discover(config_dir)
        .into_iter()
        .map(|name| {
            let src = read(config_dir, &name).unwrap_or_default();
            PluginInfo {
                enabled: enabled.contains(&name),
                meta: theme::parse_meta(&src),
                run_at: run_at(&src),
                size: std::fs::metadata(path(config_dir, &name))
                    .map(|m| m.len())
                    .unwrap_or(0),
                name,
            }
        })
        .collect()
}

pub fn validate_js_text(text: &str) -> Result<(), String> {
    if text.len() > MAX_PLUGIN_BYTES {
        return Err("plugin is larger than 2 MB".into());
    }
    if text.contains('\0') {
        return Err("plugin contains NUL bytes; not a JavaScript file".into());
    }
    if text.trim_start().starts_with('<') {
        return Err("this is an HTML page, not JavaScript".into());
    }
    Ok(())
}

pub fn write(config_dir: &Path, name: &str, text: &str) -> Result<(), String> {
    if !theme::valid_theme_name(name) {
        return Err(format!("invalid plugin name `{name}`"));
    }
    validate_js_text(text)?;
    theme::write_text_atomic(&path(config_dir, name), text)
}

/// Save plugin text under its `@name` (else `fallback`), never overwriting. Returns the name.
pub fn import_text(config_dir: &Path, text: &str, fallback: &str) -> Result<String, String> {
    validate_js_text(text)?;
    let base = theme::sanitize_name(&theme::parse_meta(text).name)
        .or_else(|| theme::sanitize_name(fallback.trim_end_matches(".js")))
        .unwrap_or_else(|| "plugin".into());
    let name = theme::unique_name(&dir(config_dir), &base, "js");
    write(config_dir, &name, text)?;
    Ok(name)
}

pub fn delete(config_dir: &Path, name: &str) -> Result<(), String> {
    if !theme::valid_theme_name(name) {
        return Err(format!("invalid plugin name `{name}`"));
    }
    match std::fs::remove_file(path(config_dir, name)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

/// JavaScript for every enabled plugin that runs at `when`, in the order enabled. Empty if
/// there is none. Each plugin is isolated in its own function and `try`.
pub fn bundle(config_dir: &Path, enabled: &[String], when: RunAt) -> String {
    let mut out = String::new();
    for name in enabled {
        let Some(src) = read(config_dir, name) else {
            continue;
        };
        if run_at(&src) != when {
            continue;
        }
        let name_lit = serde_json::to_string(name).unwrap_or_else(|_| "\"\"".into());
        // The source is placed inside a function body. A trailing line comment in the
        // plugin cannot swallow the closing brace because of the newline before it.
        out.push_str(&format!(
            "(function(){{var rustcord={{plugin:{name_lit},addStyle:function(c){{\
var s=document.createElement('style');s.dataset.rustcordPlugin={name_lit};s.textContent=String(c);\
(document.head||document.documentElement).appendChild(s);return s;}}}};\
try{{(function(rustcord){{\n{src}\n}})(rustcord);}}\
catch(e){{console.error('[rustcord] plugin '+{name_lit}+' failed:',e);}}}})();\n"
        ));
    }
    if out.is_empty() {
        return out;
    }
    format!("(function(){{if(window.__rustcordPlugins{tag})return;window.__rustcordPlugins{tag}=true;\n{out}}})();",
        tag = match when { RunAt::DocumentStart => "Start", RunAt::DocumentReady => "Ready" })
}

pub const TEMPLATE: &str = r#"/**
 * @name My Plugin
 * @author You
 * @description Describe what this plugin does.
 * @version 1.0.0
 */
// Runs in the Discord page once the document is ready.
// Add "@run-at document-start" to the header above to run before Discord's own code.
// `rustcord.addStyle(css)` adds a style element; `rustcord.plugin` is this plugin's name.
// Plugins can read everything Discord can, including your session: only run code you trust.

console.log("[" + rustcord.plugin + "] loaded");
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rustcord-plugins-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(dir(&d)).unwrap();
        d
    }

    #[test]
    fn run_at_detection() {
        assert_eq!(
            run_at("// ==UserScript==\n// @run-at document-start\n// ==/UserScript==\n"),
            RunAt::DocumentStart
        );
        assert_eq!(
            run_at("/**\n * @name x\n * @run-at document-start\n */"),
            RunAt::DocumentStart
        );
        assert_eq!(
            run_at("/** @name x */\n// @run-at document-start (after the header: ignored)"),
            RunAt::DocumentReady
        );
        assert_eq!(run_at("x()"), RunAt::DocumentReady);
    }

    #[test]
    fn bundle_isolates_and_orders() {
        let d = tmp("bundle");
        write(
            &d,
            "b",
            "/** @name B */\nwindow.order=(window.order||'')+'b'; // trailing comment",
        )
        .unwrap();
        write(&d, "a", "window.order=(window.order||'')+'a';").unwrap();
        write(
            &d,
            "early",
            "/**\n * @run-at document-start\n */\nwindow.early=1;",
        )
        .unwrap();
        fs::write(path(&d, "big"), vec![b'x'; MAX_PLUGIN_BYTES + 1]).unwrap();
        let ready = bundle(
            &d,
            &[
                "b".into(),
                "a".into(),
                "early".into(),
                "big".into(),
                "../x".into(),
            ],
            RunAt::DocumentReady,
        );
        assert!(ready.find("+'b'").unwrap() < ready.find("+'a'").unwrap());
        assert!(!ready.contains("window.early"));
        assert!(ready.contains("// trailing comment\n}"));
        let start = bundle(&d, &["early".into()], RunAt::DocumentStart);
        assert!(start.contains("window.early=1") && start.contains("__rustcordPluginsStart"));
        assert!(bundle(&d, &[], RunAt::DocumentReady).is_empty());
    }

    #[test]
    fn import_list_delete() {
        let d = tmp("import");
        assert!(import_text(&d, "<html>", "x.js").is_err());
        let n = import_text(&d, TEMPLATE, "x.js").unwrap();
        assert_eq!(n, "My-Plugin");
        let n2 = import_text(&d, "alert(1)", "hello world.js").unwrap();
        assert_eq!(n2, "hello-world");
        let l = list(&d, std::slice::from_ref(&n2));
        assert_eq!(l.len(), 2);
        assert!(l.iter().any(|p| p.name == n2 && p.enabled));
        assert_eq!(
            l.iter().find(|p| p.name == n).unwrap().meta.name,
            "My Plugin"
        );
        delete(&d, &n).unwrap();
        delete(&d, &n).unwrap();
        assert!(delete(&d, "../../x").is_err());
        assert!(write(&d, "a/b", "x").is_err());
        assert_eq!(discover(&d), vec![n2]);
    }
}
