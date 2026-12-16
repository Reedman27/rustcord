# Rustcord

> **If you are reading this on Forgejo, you cannot commit or do anything here, as these repositories are mirrors. Go to [https://github.com/Reedman27/rustcord](https://github.com/Reedman27/rustcord) instead.**

[![License: LGPL-3.0-or-later](https://img.shields.io/badge/license-LGPL--3.0--or--later-blue.svg)](COPYING.LESSER)
![Rust](https://img.shields.io/badge/Rust-stable-B7410E?logo=rust&logoColor=white)
![Platform: Linux](https://img.shields.io/badge/platform-Linux-FCC624?logo=linux&logoColor=black)

**Rustcord is a Linux-first Discord desktop client written in Rust.** It hosts
the **official Discord web app** inside Chromium (CEF, through
[`cef-rs`](https://github.com/tauri-apps/cef-rs), or Qt WebEngine). No Electron,
no Node. Rust owns the process, windows, settings, themes and desktop
integration.

It does not touch user tokens, automate accounts or call private endpoints. You
sign in to discord.com in the embedded browser like in any browser.

| | |
|---|---|
| **Build it** | [CEF build](#build) · [Qt WebEngine build for musl / Chimera](#chimera-linux-and-other-musl-systems-native-qt-webengine-build) |
| **Install it** | Packaged (Qt frontend) in [reedman-overlay](https://github.com/Reedman27/reedman-overlay) for Chimera, Arch, Fedora, openSUSE and Gentoo |
| **Use it** | [Launch and open settings](#launching-rustcord-and-opening-settings) · [Game overlay](#game-overlay-cef-build) · [Desktop integration details](docs/desktop-integration.md) |
| **Know the limits** | [Status](#status) · [Not done (honest list)](#not-done-honest-list) · [Layout](#layout) |

---

## Status

This is an early build. Read "Not done" before relying on it.

### Verified here
- `rustcord-core` (URL policy, settings, XDG paths, single instance, theme engine, icon
  generation): 54 unit tests pass (including Rich Presence over a real socket and both websocket transports).
- The generated window icon PNG decodes correctly in Pillow, and the theme injection script
  applies, is idempotent and cannot inject markup in a real Chromium page
  (`python3 scripts/verify_assets.py`).
- The real Vencord and Equicord userscript builds, wrapped by the same Rust function the app
  uses, start in headless Chromium against a stub discord.com page: 179 / 373 plugins
  register and settings persist (`python3 scripts/verify_mods.py <bundle.user.js>...`).
  That is the page-side half only; the CEF injection path itself has never run.
- `rustcord` (the CEF application) **type-checks and passes clippy `-D warnings`** against the
  real cef-rs 156.6.0 bindings (`--features dox`).

- `rustcord-qt` (Qt WebEngine frontend) **runs** in a virtual display against a local stand-in
  for discord.com (`scripts/qt_e2e/run.sh <Equicord.user.js>`): real Equicord bundle with 373
  plugins at document start, `quick.css`, a CSP-blocked external stylesheet made to load by the
  DevTools bypass, WebRTC APIs, a desktop notification arriving on D-Bus, and a simulated game's
  Rich Presence reaching the page and being cleared again.

- The Qt **settings window** (`rustcord-qt --settings`, tray menu, Ctrl+,) opens in a virtual
  display; toggling checkboxes with the keyboard changed `settings.json` and created the autostart
  entry, and a second `--settings` launch reused the running window. Looks and layout checked in a
  screenshot only on Qt 6.4 / xcb.
- `scripts/install-qt.sh` installs the binary, desktop entry and icon into a temp prefix.

- **CEF build, desktop integration (2026-12-13, Fedora 45, X11, Window Maker 0.96)**: built, launched
  and driven with an isolated profile. Maximize fills the monitor and restores; `WM_CLASS`, roles and
  icon set; the tray docks into `wmsystemtray` (XEmbed) and its menu works; the settings window opens
  from the gear button, Ctrl+, , the tray, the desktop action and `--settings`, and saves; the game
  overlay shows over windows and keeps focus on the game; Exit shuts down cleanly. Details and what
  was *not* covered: [docs/desktop-integration.md](docs/desktop-integration.md#testing-done-2026-12-13-fedora-45-x11-window-maker-096).

### Not verified (never run)
- The **CEF** application's Discord features: login, text chat, voice, camera and deep links were
  not exercised here (no account used in testing; the login page loads).
- Neither frontend has been run against the real discord.com (no account or access here), so
  login, voice, video and screenshare are unconfirmed on both.
- Qt: tray, pop-out windows, the screen-share picker (compiled only on Qt 6.7+; I had 6.4) and
  your distro's Qt build are unconfirmed.

---

## What is implemented

| Feature | Where |
|---|---|
| CEF main window loading discord.com (stable, canary or ptb), no browser toolbar | `crates/app/src/{browser_process,window}.rs` |
| Navigation guard: main frame may only load exact Discord hosts over https; everything else opens with `xdg-open` (http, https, mailto only) | `core/nav.rs`, `app/handler.rs` |
| Pop-outs: Discord popups open in their own window, other popups go to the system browser | `app/handler.rs` |
| Mic and camera permission granted only to Discord origins | `app/handler.rs` |
| Window size, position and maximized state persisted (atomic JSON) | `core/settings.rs`, `app/window.rs` |
| Persistent login (browser profile in `~/.local/share/rustcord/profile`) | `app/main.rs` |
| Single instance over `$XDG_RUNTIME_DIR/rustcord.sock`; second launch focuses the window | `core/single_instance.rs` |
| `discord://` deep links (`rustcord discord://-/channels/...`, `.desktop` MimeType) | `core/nav.rs`, `packaging/` |
| Settings file with Chromium switch passthrough and background-throttling off | `core/settings.rs` |
| Theme engine: `themes/*.css`, `quick.css`, accent colour, forced dark or light, injected after page load | `core/theme.rs`, `app/handler.rs` |
| System tray, CEF build: StatusNotifierItem (`ksni`) **or XEmbed** (wmsystemtray, stalonetray…), exactly one icon; menu Open Rustcord / Open Settings / Themes (Stylus) / Show/Hide Main Window / Exit Rustcord; left click opens; close-to-tray only while registered; clear message if no tray | `app/tray.rs`, `app/xembed.rs` |
| Resizable, maximizable window (fixes a fixed-size window from cef-rs defaults), `WM_CLASS` rustcord/Rustcord, roles main/popup/settings/overlay, window and app icon | `app/window.rs`, `app/icon.rs`, `app/ui.rs` |
| Settings window, CEF build: same fields and validation as the Qt window and `config set`, one window, ⚙ button, Ctrl+, , tray, `rustcord --settings` | `app/settings_window.rs`, `core/edit.rs` |
| Game overlay, CEF build: always-on-top compact Discord window, global hotkey (X11), show while a game runs, position and size; not injected into games | `app/overlay.rs`, `app/x11.rs`, `core/overlay.rs` |
| Windows Chromium opens by itself (session restore after a crash, Ctrl+N) are closed at once | `app/browser_process.rs`, `app/handler.rs` |
| Install script with desktop entry (Settings action) and icon | `scripts/install.sh`, `packaging/rustcord.desktop` |
| `rustcord config show/set`, `themes list/enable/disable`, `autostart enable/disable` | `core/edit.rs`, `app/mods_cli.rs` |
| Qt frontend: window, tray (SNI or XEmbed), downloads, D-Bus notifications, CSP bypass for online themes, pop-outs | `crates/qt/` |
| Selective notifications and unread badges (Qt build): per-server allow/block list, DMs switch, freedesktop notification daemon or XDG portal, tray-icon count, launcher badge | `core/notify.rs`, `crates/qt/src/notify.rs` |
| Settings window (Qt build): switches, choices, accent colour, themes, autostart; each change is validated and saved by the same code as `config set`. Open with the tray menu, Ctrl+, or `rustcord-qt --settings` | `core/edit.rs`, `qt/src/shim.cpp` |
| Browser RPC websocket on `127.0.0.1:6463..6472` (Discord's own origins plus `rpc_browser_origins`; native tools without an Origin) | `core/rpc.rs` |
| XDG config and data directories, no hard-coded paths, no systemd | `core/paths.rs` |

---

## Build

Needs Rust (stable), a C++ toolchain, CMake, Ninja, and the usual Chromium runtime libraries
(GTK3, NSS, ALSA or PipeWire, X11 libraries). The cef crate downloads CEF on first build.

```sh
cargo test -p rustcord-core          # no CEF needed
cargo clippy --workspace --features rustcord/dox -- -D warnings   # type-check without CEF
./scripts/build.sh                   # full build into dist/rustcord (downloads CEF once)
dist/rustcord/rustcord
```

Install it (binary, desktop entry with a **Settings** action, icon) so menus, the dock and a terminal
all start the same thing:

```sh
./scripts/install.sh                 # into ~/.local; ./scripts/install.sh --uninstall removes it
```

`build.sh` keeps the CEF download in `~/.cache/rustcord/cef` (override with `CEF_PATH`) and
copies the runtime next to the executable. The binary looks for `libcef.so` in its own
directory, so run it from `dist/rustcord`, not from `target/`.

If Chromium's sandbox cannot start (no setuid `chrome-sandbox`), either install it setuid root
or set `"sandbox": false` in `~/.config/rustcord/settings.json`.

## Configuration

`~/.config/rustcord/settings.json` (all keys optional; these are the defaults):

```json
{
  "branch": "stable",
  "start_minimized": false,
  "disable_background_throttling": true,
  "sandbox": true,
  "extra_switches": [],
  "tray": true,
  "close_to_tray": false,
  "themes": [],
  "accent_color": null,
  "color_scheme": null,
  "mod_client": "equicord",
  "mod_script": null,
  "rpc": true,
  "rpc_detect_games": false,
  "rpc_browser_origins": [],
  "mod_csp_bypass": true,
  "notifications": { "mode": "off", "servers": [], "dms": true, "backend": "auto", "badge": true },
  "overlay": { "enabled": true, "hotkey": "Ctrl+Shift+O", "show_with_game": true,
               "position": "top-right", "width": 420, "height": 600 }
}
```

| Key | What it does |
|---|---|
| `branch` | `stable`, `canary` or `ptb` |
| `start_minimized` | Start with the window minimized |
| `disable_background_throttling` | Keep timers running while hidden, so voice and notifications don't stall |
| `sandbox` | Chromium sandbox; turn off only if it can't start on your system |
| `extra_switches` | Extra Chromium switches, `name` or `name=value`, without leading dashes |
| `tray`, `close_to_tray` | Tray icon; closing hides to the tray (only while a tray is actually registered) |
| `themes`, `accent_color`, `color_scheme` | See below; `color_scheme` forces `dark` or `light` |
| `mod_client`, `mod_script` | Vencord/Equicord (`equicord` by default), see [below](#vencord--equicord-equicord-on-by-default) |
| `rpc`, `rpc_detect_games`, `rpc_browser_origins` | Rich Presence, see [below](#rich-presence-rpc) |
| `mod_csp_bypass` | Qt only: open the loopback DevTools port that lets online themes bypass Discord's CSP |
| `notifications` | Qt only, see [Selective notifications](#selective-notifications-qt-build) |
| `overlay` | CEF only, see [Game overlay](#game-overlay-cef-build) |

`rustcord config set <key> <value>` changes `branch`, `start_minimized`,
`disable_background_throttling`, `sandbox`, `tray`, `close_to_tray`, `rpc`,
`rpc_detect_games`, `mod_csp_bypass`, `accent_color`, `color_scheme` (`none`
clears the last two) and `overlay.enabled|hotkey|show_with_game|position|width|height`;
`rustcord config show` prints the whole file. The settings window edits the same file.

## Launching Rustcord and opening settings

| | CEF build (`rustcord`) | Qt build (`rustcord-qt`) |
|---|---|---|
| Start | `rustcord` (after `scripts/install.sh`), or `dist/rustcord/rustcord`; the Rustcord menu entry; a docked Window Maker tile | `rustcord-qt` or its menu entry |
| Settings | **⚙ button** top-left in the main window, **Ctrl+,**, tray **Open Settings**, menu entry action **Settings**, `rustcord --settings` | tray, Ctrl+, , `rustcord-qt --settings` |
| Already running | Starting again focuses the window (`--settings`: opens settings there) | same |
| Quit | Tray **Exit Rustcord**, or close the main window (unless close-to-tray is on) | tray Quit / close |

Tray: the CEF build uses a StatusNotifierItem host if there is one (KDE, GNOME with AppIndicator,
waybar…) and otherwise an **XEmbed system tray** such as `wmsystemtray` in the Window Maker dock or
`stalonetray`. With neither, it prints why and runs without a tray; settings stay reachable as above.
The settings window shows whether the tray, hotkey and game detection are active.

## Themes with Stylus (CEF build)

Rustcord ships the **Stylus** extension (openstyles/stylus, unmodified, pinned release checked by
SHA-256 in `scripts/build.sh`), so userstyles work as in a browser:

- Open it from the tray (**Themes (Stylus)**) or Settings → **Themes** → **Open Stylus**: the Stylus
  manager and editor in their own window.
- **Find Discord themes** opens userstyles.world in that window; its Install buttons go through
  Stylus's normal install page. Or paste a `https://…user.css` link into **Install**; `.user.css`
  links clicked in Discord open there too.
- Styles apply to the main window and the overlay, and are kept in the Rustcord profile.
- The Stylus toolbar popup is not available (Rustcord windows have no browser toolbar); use the
  manager. Other sites opened from the Stylus window go to your normal browser.
- Off: Settings → Themes → Stylus (restart). Build without it: `RUSTCORD_BUNDLE_STYLUS=0`.

## Game overlay (CEF build)

Settings → **Game Overlay**. **On by default** (hotkey `Ctrl+Shift+O`, shows while a known game
runs); nothing appears until one of those asks. Changes apply immediately.

- **What it is:** a compact Discord window that stays above other windows, in a corner of the screen
  the main window is on. It is a *desktop overlay window*, **not** drawn inside games: no graphics
  hooking, no injection, nothing that touches anti-cheat.
- **Controls:** enable switch; global show/hide hotkey (default `Ctrl+Shift+O`, X11 only, `none`
  turns it off; while set, other programs no longer receive that shortcut); *Show while a game
  runs* (downloads Discord's game list the first time; hides again when the game exits); position
  (four corners); width and height.
- **Works:** over windowed (and usually borderless) games on X11 window managers that honour "always
  on top"; tested on Window Maker with a stand-in game. When it appears for a game, focus goes back
  to the game.
- **Does not work:** exclusive-fullscreen games cover it; Wayland was not tested. No specific game is
  claimed to work. On Window Maker it gets a title bar; see
  [docs](docs/desktop-integration.md#compatibility-honest) to turn that off.
- It is a second Discord view of your account: chat there, keep voice in the main window.

Put theme CSS in `~/.config/rustcord/themes/<name>.css` and list the name in `themes`.
`~/.config/rustcord/quick.css` is always applied last. The accent colour is exposed to CSS as
`var(--rustcord-accent)`. Changes apply on the next page load or restart.

Themes that pull from other hosts (`@import url(https://...)`, remote `url()` images or fonts) are
detected automatically and Discord's CSP is bypassed for them, with or without a mod client
(Qt: through the loopback DevTools port, which `mod_csp_bypass: false` turns off; CEF: in-process).
The theme `<style>` element is re-created if Discord removes it. A malformed settings
file is kept as `settings.json.bad` and defaults are used.

## Chimera Linux and other musl systems (native Qt WebEngine build)

CEF/Chromium binaries are glibc-only, so on musl Rustcord uses **Qt WebEngine** (Chromium, built
by your distro) through the `rustcord-qt` frontend. It shares everything else with the CEF
build: settings, themes, Vencord/Equicord, Rich Presence, single instance, deep links.

```
apk add qt6-qtwebengine-devel rust cargo clang pkgconf     # package names: check `apk search`
./scripts/install-qt.sh                                    # builds and installs to ~/.local
rustcord-qt
target/release/rustcord-qt mods install equicord && target/release/rustcord-qt mods enable equicord
```

Verified in a virtual display (Qt 6.4, Ubuntu, `scripts/qt_e2e/run.sh <Equicord.user.js>`): the real
Equicord bundle runs at document start with 373 plugins registered, `quick.css` applies, WebRTC
APIs exist, and a simulated game's presence reaches the page through the bridge and is cleared when
the game exits. **Not verified:** real Discord login, voice/video/screenshare, the tray, pop-out
windows, and your Qt version (Chimera's is newer; I used only long-stable APIs). Voice with
Qt WebEngine depends on how your distro built it; Qt 6.7+ adds a proper screen-share picker that
this build does not use yet. Qt's tray falls back to XEmbed, so a Window Maker dock tray works.

A Flatpak recipe also exists (`scripts/flatpak.sh`, CEF inside Flatpak) as a fallback; it is untested.

## Vencord / Equicord (Equicord on by default)

Rustcord runs the projects' own standalone `*.user.js` builds unmodified at document start,
so plugins work as in the browser extension (settings are stored in the profile).
**Equicord is enabled by default** and `scripts/build.sh` bundles its official release in
`dist/rustcord/mods/equicord/` (with its hash and a source/licence note; set
`RUSTCORD_BUNDLE_EQUICORD=0` to build without it). Discord's terms forbid client
modifications: this is a risk to your account. Turn it off with `rustcord mods disable`.

**Themes tab (CEF build):** the official userscript builds leave out theme and QuickCSS
loading, so Rustcord applies them itself: online theme links (with light/dark modes), uploaded
local themes and QuickCSS from Equicord's Themes tab take effect, and changes apply within a
second. Discord's Content Security Policy is bypassed (DevTools `Page.setBypassCSP`, in-process,
no port) so theme imports from other sites load. Links must be `https://`.

```
rustcord mods status                # enabled client; user-installed or bundled copy
rustcord mods update equicord      # newer Equicord for this user; overrides the bundled copy
rustcord mods enable vencord       # or switch client
rustcord mods path ~/my-Equicord.user.js   # your own build (userplugins) instead
```

The bundle is verified against its recorded hash on every start. Updating is manual
(`mods update`), because the bundle runs with full page privileges. Plain CSS themes still
go in `~/.config/rustcord/themes/` and `quick.css`, with or without a mod client; in the CEF
build they are listed under **Themes** in Rustcord's settings window (Open themes folder, Reload
list), and switching one on or off applies immediately.

## Selective notifications (Qt build)

Choose which servers may raise desktop notifications and unread badges:

```
rustcord-qt notify mode allow          # off (default) | allow | block
rustcord-qt notify add Rust Lang       # server name as Discord shows it, case-insensitive
rustcord-qt notify remove Rust Lang
rustcord-qt notify dms off             # DMs follow this switch when mode is allow/block
rustcord-qt notify badge on            # count unread notifications on the tray icon and launcher
rustcord-qt notify show
rustcord-qt notify backend auto        # auto: portal inside Flatpak, else the notification daemon
```

Notifications go to `org.freedesktop.Notifications` (dunst, mako, swaync, ...) or the XDG desktop
portal, and clicking one focuses Rustcord. Allowed ones that arrive while the window is unfocused
are counted per server: the number is drawn on the tray icon (tooltip lists servers) and sent as a
Unity LauncherEntry signal for docks that support it. Verified in the virtual-display test: an
allowed server notifies and badges, a blocked server and a blocked DM do nothing. **Heuristic**:
the server is read from Discord's notification title `Author (#channel, Server)`; if Discord
changes that format, those notifications are treated as DMs. Not verified against real Discord,
and click-to-focus was not exercised. The CEF build has no filtering.

## Rich Presence (RPC)

Rustcord has a built-in, pure-Rust Discord IPC server (`$XDG_RUNTIME_DIR/discord-ipc-N`) so
games and tools that set a presence work without arRPC or Node. It feeds the
**WebRichPresence (arRPC)** plugin that Vencord and Equicord include, which connects to
`ws://127.0.0.1:1337` (loopback only, Discord origins only). Enable that plugin in Discord's
Vencord/Equicord settings. Tested with a simulated game and bridge client (6 tests); not tested with a
real game. Game detection is opt-in: `rustcord-qt rpc update-games` downloads Discord's list of known games,
then `config set rpc_detect_games on` shows running ones as playing (process matching, including
Wine paths, unit-tested against a fake /proc; the real list was not downloadable here).

The browser transport (`ws://127.0.0.1:6463/?v=1&client_id=<id>&encoding=json`, ports 6463 to
6472) lets web pages and tools that use Discord's browser RPC set a presence. To keep random
websites from changing your status, a browser page is accepted only from Discord's own origins
or an exact origin you list in `rpc_browser_origins` in `settings.json`; clients that send no
Origin (native tools) are always accepted. Only `SET_ACTIVITY` is implemented: invites, deep
links and the rest of the RPC command set are acknowledged and ignored. Tested with a
simulated page (connect, set, clear on close, rejected origins, bad version and client id);
not with a real web game. Not implemented: Flatpak socket sharing. Set `"rpc": false` to turn
all of it off.

## Not done (honest list)

- **CEF build never run**, see above. The Qt build ran only against a stand-in page.
- **Tray restart**: re-docking after the XEmbed tray restarts is implemented but untested.
- **Notifications**: filtering and badges exist for the Qt build only; CEF uses Chromium's default.
- **Screenshare**: no per-app audio routing (needs PipeWire work). CEF shows Chromium's own
  picker or nothing; Qt 6.7+ gets a simple list dialog (uncompiled here); Qt below 6.7 cannot
  select a source.
- **Vencord/Equicord**: plugins that need Vesktop's native layer (`VencordNative`) are
  unavailable; cross-origin requests use a `fetch` shim, so hosts without CORS headers fail.
  Equicloud sync is not implemented. Equicord's settings pages (and its QuickCSS editor, which
  opens a window) were not reached in testing, because that needs a logged-in account.
- **Rich Presence**: the browser RPC handles `SET_ACTIVITY` only. Game detection exists but was only
  tested against a fake process table and a hand-written list.
- **Global shortcuts**: only the overlay show/hide hotkey (CEF build, X11). Unread badges exist in
  the Qt build only (see Selective notifications).
- **Frameless window mode**, multiple main windows, **audio device enumeration**: not implemented.
- **Settings window**: both builds; it covers the common switches. `mod_client`, notification rules
  and `extra_switches` are still CLI or JSON. Most changes need a restart (the window says which).
- **Plugin system (WASM)**: not started, no placeholder on purpose.
- **Overlay**: desktop overlay window only (CEF build); no in-game (hooked) overlay, by design.
  The Qt build has none.
- **Packaging**: `.desktop` file, `scripts/install.sh` (CEF), `scripts/install-qt.sh`, an untested Flatpak recipe and a
  draft Chimera `cports` template (`packaging/chimera/template.py`, never built; needs a release
  tag, the repo URL and a checksum). This repository ships no ebuild, apk or AppImage itself;
  distro packages of the Qt build (Chimera cports, Arch, Fedora, openSUSE and a live Gentoo
  ebuild, `net-im/rustcord`) are maintained in
  [reedman-overlay](https://github.com/Reedman27/reedman-overlay).
- **Proprietary codecs**: official CEF builds lack H.264/AAC/Widevine (calls use VP8/VP9/Opus and
  are unaffected). Qt WebEngine depends on how your distro built it.

## Layout

```
crates/core   pure logic, fully unit-tested, no CEF
crates/app    the CEF application (binary: rustcord)
crates/qt     the Qt WebEngine application (binary: rustcord-qt), C++ shim in src/shim.cpp
packaging/    desktop entry, icon, Flatpak recipe, draft Chimera template
scripts/      build, install, Flatpak and verification scripts (qt_e2e/ = virtual-display test)
docs/         desktop-integration.md: windows, icon, tray, settings, overlay (design and tests)
```

---

## Development & AI Assistance

Rustcord was developed with substantial assistance from Anthropic's Claude AI
models, Claude Opus and Claude Sonnet 5.5.

These models assisted with software architecture, implementation, debugging,
code reviews, testing, documentation, and ongoing development.

The project is maintained by Reedman27, who directs development, makes project
decisions, reviews changes, and tests the results.

AI-assisted development is an important part of the project's workflow, with
changes subject to testing and review.

*Rustcord is an independent project. It is not affiliated with, sponsored by,
or endorsed by Anthropic or Discord.*

---

## Contributing

Bug reports, ideas and pull requests are welcome. Before sending a PR, run
the checks that need no CEF:

```sh
cargo test -p rustcord-core
cargo clippy --workspace --features rustcord/dox -- -D warnings
```

## Bugs and support

- **Found a bug or have an idea?** [Open an issue](https://github.com/Reedman27/rustcord/issues).
- Rustcord is a personal project maintained in spare time. Help is best-effort
  and there's no support SLA.

## Project status

Rustcord is an **early build** and changes often. The core library is unit
tested and the Qt build has run end to end against a stand-in page, but the CEF
build has never been launched and neither frontend has been tried against the
real discord.com. Read [Not done](#not-done-honest-list) before relying on it.

## License and credits

Rustcord is released under the GNU LGPL, version 3 or later
(`LGPL-3.0-or-later`); every source file carries an SPDX header.
`COPYING.LESSER` is the license; `COPYING` is the GPLv3 text, which the LGPLv3
incorporates by reference and which must ship with it. It is not a second, dual
license. © 2026 Reedman27.

- No code was copied from the reference projects (Vesktop, Vencord and others);
  behaviour was reimplemented in Rust.
- Chromium embedding by [CEF](https://bitbucket.org/chromiumembedded/cef) through
  [cef-rs](https://github.com/tauri-apps/cef-rs), or by Qt WebEngine.
