// SPDX-License-Identifier: LGPL-3.0-or-later
//! The script Rustcord runs at document start in the Discord page: the voice bridge (when
//! the game overlay is on) and the Vencord/Equicord bundle with a working Themes tab.
//! Pure string building; the JavaScript lives in `page/*.js`.

use std::path::Path;

use serde_json::json;

use crate::{mods, theme};

const VOICE_JS: &str = include_str!("page/voice.js");
const THEMES_JS: &str = include_str!("page/themes.js");
/// Folder themes embedded in the page are capped in total, like single theme files.
pub const MAX_FOLDER_THEMES_BYTES: usize = 8 * 1024 * 1024;

/// Texts of the "themes are not supported" stub in the userscript builds
/// (Equicord, then Vencord).
const STUB_MARKERS: &[&str] = &[
    "Themes are not available on the Userscript version",
    "Themes are not supported on the Userscript",
];

/// Page side of the voice bridge, reporting to `ws://127.0.0.1:<port>` with `token`.
pub fn voice_script(port: u16, token: &str) -> String {
    VOICE_JS.replace(
        "__RUSTCORD_VOICE_CONFIG__",
        &json!({"port": port, "token": token}).to_string(),
    )
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

/// Make the userscript's Themes stub render Rustcord's tab instead. The stub is a minified
/// `function NAME(){return H(...)}` where `H` is React's createElement; the patch hands `H`
/// to `__rustcordThemesTab` and leaves the original body as the fallback.
/// Returns `None` when no stub is found (the bundle is then used unpatched).
pub fn patch_themes_tab(src: &str) -> Option<String> {
    let marker = STUB_MARKERS.iter().find_map(|m| src.find(m))?;
    // The stub is short: its `function` keyword is within a few hundred bytes.
    let window_start = marker.saturating_sub(800);
    let mut window_start_aligned = window_start;
    while !src.is_char_boundary(window_start_aligned) {
        window_start_aligned += 1;
    }
    let func = window_start_aligned + src[window_start_aligned..marker].rfind("function ")?;
    let rest = &src[func + "function ".len()..marker];
    let name_len = rest.chars().take_while(|&c| is_ident(c)).count();
    let after_name = &rest[name_len..];
    let body = after_name.strip_prefix("(){return ")?;
    let h_len = body.chars().take_while(|&c| is_ident(c)).count();
    if name_len == 0 || h_len == 0 || !body[h_len..].starts_with('(') {
        return None;
    }
    let h = &body[..h_len];
    let at = func + "function ".len() + name_len + "(){".len();
    let mut out = String::with_capacity(src.len() + 128);
    out.push_str(&src[..at]);
    out.push_str(&format!(
        "if(typeof __rustcordThemesTab==\"function\")return __rustcordThemesTab({h});"
    ));
    out.push_str(&src[at..]);
    Some(out)
}

/// `.css` files of `<config>/themes`, as `(name, css)`, within the size cap.
pub fn folder_themes(config_dir: &Path) -> Vec<(String, String)> {
    let dir = config_dir.join("themes");
    let mut total = 0usize;
    theme::discover(&dir)
        .into_iter()
        .filter_map(|name| {
            let css = theme::read_theme(&dir, &name)?;
            total += css.len();
            (total <= MAX_FOLDER_THEMES_BYTES).then_some((name, css))
        })
        .collect()
}

/// The Themes tab support appended after the bundle, inside the same wrapper.
pub fn themes_script(config_dir: &Path) -> String {
    let folder: Vec<_> = folder_themes(config_dir)
        .into_iter()
        .map(|(name, css)| json!({"file": format!("rustcord:{name}.css"), "css": css}))
        .collect();
    let cfg = json!({
        "dir": config_dir.join("themes").to_string_lossy(),
        "folder": folder,
    });
    THEMES_JS.replace("__RUSTCORD_THEMES_CONFIG__", &cfg.to_string())
}

/// A mod bundle, patched for the Themes tab and wrapped for document start.
pub fn mod_script(bundle: &str, config_dir: &Path) -> String {
    let patched = patch_themes_tab(bundle);
    if patched.is_none() {
        eprintln!("rustcord: Themes tab stub not found in the mod bundle; using it unpatched");
    }
    let src = patched.as_deref().unwrap_or(bundle);
    mods::wrap_script_with(src, &themes_script(config_dir))
}

/// Everything to run at document start. Empty when there is nothing to inject.
pub fn compose(voice: Option<(u16, &str)>, mod_bundle: Option<&str>, config_dir: &Path) -> String {
    let mut out = String::new();
    if let Some((port, token)) = voice {
        out.push_str(&voice_script(port, token));
        out.push('\n');
    }
    if let Some(bundle) = mod_bundle {
        out.push_str(&mod_script(bundle, config_dir));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const EQUICORD_STUB: &str = r#"x=1;function dze(){return n(mi,null,n(j,{className:H.top16},"Themes Not Supported"),n(G,{className:H.bottom8},"Themes are not available on the Userscript version."))}var j0=Di(dze,"Themes");"#;
    const VENCORD_STUB: &str = r#"l();function fR(){return r(Yo,null,r(ge,{variant:"danger"},r(L,{className:R.bottom8},"Themes are not supported on the Userscript!")))}var Is=lr(fR,"Themes");"#;

    #[test]
    fn patches_both_stubs() {
        let e = patch_themes_tab(EQUICORD_STUB).unwrap();
        assert!(e.contains(
            "function dze(){if(typeof __rustcordThemesTab==\"function\")return __rustcordThemesTab(n);return n(mi,"
        ));
        let v = patch_themes_tab(VENCORD_STUB).unwrap();
        assert!(v.contains("function fR(){if(typeof __rustcordThemesTab==\"function\")return __rustcordThemesTab(r);return r(Yo,"));
    }

    #[test]
    fn unknown_bundles_are_left_alone() {
        assert_eq!(patch_themes_tab("var a=1;"), None);
        // Marker present but not inside a `function X(){return H(` stub.
        assert_eq!(
            patch_themes_tab(
                "function a(b){x=\"Themes are not available on the Userscript version\"}"
            ),
            None
        );
        // Non-ASCII before the marker must not panic.
        let s = format!(
            "{}function q(){{return h(\"Themes are not supported on the Userscript\")}}",
            "é".repeat(900)
        );
        assert!(patch_themes_tab(&s)
            .unwrap()
            .contains("__rustcordThemesTab(h)"));
    }

    #[test]
    fn scripts_embed_their_config() {
        let v = voice_script(1337, "abc");
        assert!(
            v.contains(r#"{"port":1337,"token":"abc"}"#)
                && !v.contains("__RUSTCORD_VOICE_CONFIG__")
        );

        let d = std::env::temp_dir().join(format!("rustcord-page-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("themes")).unwrap();
        fs::write(
            d.join("themes/midnight.css"),
            "/** @name Midnight */ body{}",
        )
        .unwrap();
        fs::write(d.join("themes/notes.txt"), "ignored").unwrap();
        let t = themes_script(&d);
        assert!(t.contains("rustcord:midnight.css") && t.contains("@name Midnight"));
        assert!(!t.contains("notes.txt") && !t.contains("__RUSTCORD_THEMES_CONFIG__"));

        let m = mod_script(EQUICORD_STUB, &d);
        assert!(
            m.contains("__rustcordThemesTab(n)") && m.contains("function __rustcordThemesTab(h)")
        );
        assert!(m.find("var j0=").unwrap() < m.find("function __rustcordThemesTab(h)").unwrap());

        assert_eq!(compose(None, None, &d), "");
        let both = compose(Some((1, "t")), Some(EQUICORD_STUB), &d);
        assert!(both.find("rustcord-voice").unwrap() < both.find("var j0=").unwrap());
    }
}
