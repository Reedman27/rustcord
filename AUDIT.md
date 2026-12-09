# Engineering audit

Date: 2026-12-09. Scope: the whole workspace (`crates/core`, `crates/qt`, `crates/app`,
scripts), done while adding the full settings menu, the theme manager and plugins.
Each finding lists how it was verified. "Fixed" means a test now fails without the fix.

## Findings

| # | Severity | Area | Finding | Status |
|---|---|---|---|---|
| 1 | High | Themes | **`@import` silently dropped.** `build_css` wrote the accent and colour-scheme rules first, then each theme. CSS ignores `@import` after any other rule, so every theme built on `@import url(https://…)` (most published BetterDiscord / Vencord themes) stopped working as soon as an accent colour was set, a colour scheme was forced, or it was not the first enabled theme. | Fixed: top-level imports from every source are hoisted (`theme::split_imports`). Unit tests; `verify_assets.py` shows Chromium dropping the old order (0px) and loading the new one (5px); the Qt e2e test checks it in the app. |
| 2 | Medium | Themes | **Discord's own styles could beat the theme.** The theme `<style>` went into `<head>`; Discord appends stylesheets to `<head>` later, which win on equal specificity. | Fixed: the element lives at the end of `<html>` and is moved back to the end when something is added after it. Chromium test and e2e test (a later stylesheet sets red, the theme's green wins). |
| 3 | Medium | Performance | The theme observer watched the **whole document subtree**, so it ran on every DOM change Discord makes (every message, typing indicator, hover). | Fixed: it observes only the direct children of `<html>`. Unit test asserts no `subtree`. |
| 4 | Low | Themes | Re-running the injection script could not *remove* the theme (empty CSS kept the old element). Needed for live apply. | Fixed; Chromium test. |
| 5 | Low | Settings | `mods path` / `mod_script` accepted any string (relative paths, missing files), failing only at the next start. | Fixed: must be an absolute path to a file under the bundle size cap. Unit test. |
| 6 | Low | CLI | `config set <key> <value>` took only one word, so values with spaces could not be set. | Fixed: the rest of the line is the value. |
| 7 | Low | Settings | The settings window could not edit the mod client, notification rules, Chromium switches or browser-RPC origins (README listed this). | Fixed: every key `config set` accepts has a field; a unit test fails if a key is added without one. |
| 8 | Low | Downloads | The shared download helper accepted any URL scheme and sent no `User-Agent`. | Fixed: https only, `User-Agent: Rustcord`, size cap enforced by every caller. |
| 9 | Low | UI | (Found while building the editor) closing an editor with Escape or the window's close button discarded unsaved edits without asking. | Fixed and checked in a virtual display. |

## Licensing (LGPL-3.0-or-later)

| # | Severity | Finding | Status |
|---|---|---|---|
| L1 | High | `COPYING` (the GPL-3.0 text) had been deleted. The LGPL-3.0 only consists of additional permissions on the GPL-3.0 and says both texts must be conveyed together. | Restored. |
| L2 | High | Both license files had been reflowed and edited (`(C)` became `©`, line breaks removed). The licenses allow verbatim copies only. | Replaced with the FSF texts, byte-identical to gnu.org (sha256 `3972dc97…` GPL-3.0, `e3a994d8…` LGPL-3.0). |
| L3 | Medium | Built binaries contain about 150 MIT / Apache-2.0 / BSD / ISC crates whose licenses require their notices to travel with the binary. Nothing shipped them. | `scripts/third_party_licenses.py` collects them from the real dependency graph for the target platform (runtime dependencies only) and fails if a notice is missing; install-qt.sh, build.sh, the Flatpak recipe and the Chimera template install it. `cef` / `cef-dll-sys` ship no license file and are used under Apache-2.0, one of their two offered licenses. |
| L4 | Medium | The CEF build bundles Chromium without its license and credits. | build.sh copies CEF's `LICENSE.txt` and Chromium credits next to the binary and warns if they are missing. |
| L5 | Low | Nine config and packaging files had no SPDX header; no file carried a copyright line. | Every file has `SPDX-FileCopyrightText` and `SPDX-License-Identifier`; `REUSE.toml` covers files that cannot hold a comment. `reuse lint`: compliant with REUSE 3.3. |

Dependency licenses checked with `cargo metadata`: all are LGPL-3.0-compatible (MIT, Apache-2.0,
BSD-2/3-Clause, ISC, Zlib, Unicode-3.0, Unlicense, 0BSD, bzip2-1.0.6, CDLA-Permissive-2.0). No
GPL-only or proprietary crate is linked. Qt WebEngine (LGPL-3.0) is linked dynamically.
Vencord / Equicord (GPL-3.0) are never distributed with Rustcord; the user downloads them.

## Security decisions made in this round

- **Plugins are never enabled on import**, enabling one asks for confirmation, and there is no
  "install plugin from link". Running pasted code is how Discord accounts get stolen.
- **Developer tools are off by default** (Settings → Advanced). "Paste this into the console"
  is the same scam.
- **No native cross-origin request function for mods.** The userscript builds run in the
  page's main world; a native, CORS-free `GM_xmlhttpRequest` there could be called by any
  script on discord.com and reach your local network. Plugins that need it stay unavailable.
- Theme links must be `https`, without credentials, and are re-serialised by a URL parser
  before they go into CSS, so they cannot leave the CSS string. Theme / plugin names are file
  stems validated against path traversal; every write is atomic.
- The settings window holds no policy: the C++ side sends JSON to `rustcord_core::control`,
  which validates everything (75 unit tests in `rustcord-core`), and the FFI entry point
  catches panics so none can unwind into C++.

## Checked and left as is

- `cdp.rs` polls the DevTools target list every 400 ms while the CSP bypass is active
  (needed to catch pop-out windows). Cheap, loopback only; could back off later.
- The DevTools port used for the Qt CSP bypass is reachable by other local users while it is
  open. Already documented; limited to when it is needed and can be turned off.
- `validate_css_text` refuses files starting with `<` (to catch HTML error pages). A CSS file
  starting with the archaic `<!--` token would be refused too; none were found in practice.

## How it was verified

| Check | Result |
|---|---|
| `cargo test --workspace` | 75 tests pass (`rustcord-core`) |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo clippy -p rustcord --features dox --all-targets -- -D warnings` (CEF, type-check only) | clean |
| `scripts/qt_e2e/run.sh Equicord.user.js` (Qt 6.4, Xvfb, real Equicord build) | PASS |
| `scripts/verify_assets.py` (independent Chromium) | pass |
| Settings window driven with real clicks in a virtual display | theme tick, reorder, edit + save, rejected `http://` link, zoom shortcut, devtools gate, restart all behaved |
| Real discord.com login page in the Qt build | loads; the OLED starter theme applied live from the settings window |

Not verified: the CEF build has still never been linked or run, and nothing was tested while
logged in to a real account (no account here).
