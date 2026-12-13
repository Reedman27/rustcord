// SPDX-License-Identifier: LGPL-3.0-or-later
//! Stylus (openstyles/stylus), the userstyle manager extension, bundled by `scripts/build.sh`
//! and loaded unmodified with Chromium's `--load-extension`. This module holds the pure parts:
//! its fixed extension ID, where the bundled copy lives, and which URLs the Stylus window may
//! show. Pure logic, no CEF.

use std::path::{Path, PathBuf};

/// The ID Chromium derives from the `key` in the official `*-id.zip` builds' manifest (the
/// same as the Chrome Web Store ID), so Stylus's data stays put across updates.
pub const ID: &str = "clngdbkpkpeebahjckkjfobafhncgmne";

/// Where `scripts/build.sh` unpacks Stylus, relative to the executable's directory.
pub fn bundled_dir(exe_dir: &Path) -> PathBuf {
    exe_dir.join("extensions").join("stylus")
}

/// `chrome-extension://<ID>/<page>`.
pub fn page_url(page: &str) -> String {
    format!("chrome-extension://{ID}/{}", page.trim_start_matches('/'))
}

/// Search page for Discord themes on userstyles.world.
pub const FIND_URL: &str = "https://userstyles.world/search?q=discord";

fn host_of(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    (!host.contains('@')).then_some(host)
}

/// A userstyle file Stylus can install (`https://…/<name>.user.css`, query allowed).
pub fn is_user_css(url: &str) -> bool {
    host_of(url).is_some()
        && url.split(['?', '#']).next().is_some_and(|p| p.to_ascii_lowercase().ends_with(".user.css"))
}

/// What the Stylus window may load: Stylus's own pages, userstyles.world (to find themes) and
/// userstyle files (Stylus intercepts those and shows its install page). Everything else
/// opens in the system browser.
pub fn window_allows(url: &str) -> bool {
    url.starts_with(&format!("chrome-extension://{ID}/"))
        || matches!(host_of(url), Some("userstyles.world"))
        || is_user_css(url)
}

/// Validate a URL typed into "Install from URL": a userstyle file or a userstyles.world page.
pub fn install_url(url: &str) -> Result<String, String> {
    let url = url.trim();
    if is_user_css(url) || matches!(host_of(url), Some("userstyles.world")) {
        Ok(url.to_string())
    } else {
        Err("enter an https:// link to a .user.css file or a userstyles.world page".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(page_url("/manage.html"), format!("chrome-extension://{ID}/manage.html"));
        assert!(is_user_css("https://example.org/a/Theme.user.css?v=2"));
        assert!(!is_user_css("http://example.org/theme.user.css"));
        assert!(!is_user_css("https://example.org/theme.css"));
        assert!(window_allows(&page_url("edit.html?id=1")));
        assert!(window_allows("https://userstyles.world/style/1"));
        assert!(!window_allows("https://userstyles.world.evil.example/x"));
        assert!(!window_allows("chrome-extension://abcdefghijklmnopabcdefghijklmnop/x.html"));
        assert!(!window_allows("https://discord.com/app"));
        assert!(!window_allows("https://user@userstyles.world/x"));
        assert!(install_url(" https://userstyles.world/style/2 ").is_ok());
        assert!(install_url("javascript:alert(1)").is_err());
    }
}
