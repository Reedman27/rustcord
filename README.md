# Rustcord

A Linux-first desktop client written in Rust that hosts the **official Discord web app** inside
Chromium (CEF, through [`cef-rs`](https://github.com/tauri-apps/cef-rs)). No Electron, no Node.
Rust owns the process, windows, settings, themes and desktop integration.

It does not touch user tokens, automate accounts or call private endpoints. You sign in to
discord.com in the embedded browser like in any browser.

License: GNU LGPL, version 3 or later (`LGPL-3.0-or-later`); every source file carries an
SPDX header. `COPYING.LESSER` is the license; `COPYING` is the GPLv3 text, which the LGPLv3
incorporates by reference and which must ship with it. It is not a second, dual license.
No code was copied from the reference projects (Vesktop, Vencord and others); behaviour was
reimplemented in Rust. The `wmdiscord/` directory is a separate program under GPL-2.0-only
(its own `LICENSE`); it is not linked into Rustcord.

## Status

This is an early build. Read "Not done" before relying on it.

### Verified here
- `rustcord-core` (URL policy, settings, XDG paths, single instance, theme engine, icon
  generation, voice bridge, page script): 75 unit tests pass (including Rich Presence and the
  voice commands over a real socket, and both websocket transports).
- The generated window icon PNG decodes correctly in Pillow, and the theme injection script
  applies, is idempotent and cannot inject markup in a real Chromium page
  (`python3 scripts/verify_assets.py`).
- The real Vencord and Equicord userscript builds, wrapped by the same Rust function the app
  uses, start in headless Chromium against a stub discord.com page: 179 / 373 plugins
  register and settings persist (`python3 scripts/verify_mods.py <bundle.user.js>...`).
  That is the page-side half only; the CEF injection path itself has never run.
- The **Themes tab** in those same real bundles (`python3 scripts/verify_themes_tab.py
  <bundle.user.js>...`): themes-folder files listed, a `.css` upload, ticking and unticking
  (applied to and removed from the page), online links, the QuickCSS editor, deleting; on both
  Equicord and Vencord.
- The **game overlay on Rustcord** (`scripts/overlay_e2e.sh`, virtual display with Window Maker):
  Rustcord's page script reads stand-in Discord voice stores in headless Chromium, the voice
  bridge serves them on `discord-ipc-0`, and WMDiscord shows the channel as an overlay, with
  speaking, mute and deafen live, and hides it when you leave
  (`python3 scripts/verify_voice_bridge.py` runs the page-to-socket half alone: 12 checks).
- `rustcord` (the CEF application) **type-checks and passes clippy `-D warnings`** against the
  real cef-rs 156.6.0 bindings (`--features dox`).

- `rustcord-qt` (Qt WebEngine frontend) **runs** in a virtual display against a local stand-in
  for discord.com (`scripts/qt_e2e/run.sh <Equicord.user.js>`): real Equicord bundle with 373
  plugins at document start, `quick.css`, a CSP-blocked external stylesheet made to load by the
  DevTools bypass, WebRTC APIs, a desktop notification arriving on D-Bus, a simulated game's
  Rich Presence reaching the page and being cleared again, the Themes tab code in place, and the
  page's voice channel arriving on the socket through the voice bridge.

- The Qt **settings window** (`rustcord-qt --settings`, tray menu, Ctrl+,) opens in a virtual
  display; toggling checkboxes with the keyboard changed `settings.json` and created the autostart
  entry, and a second `--settings` launch reused the running window. Looks and layout checked in a
  screenshot only on Qt 6.4 / xcb.
- `scripts/install-qt.sh` installs the binary, desktop entry and icon into a temp prefix.

### Not verified (never run)
- The **CEF** application (`rustcord`) has not been linked or launched; its sandbox could not run
  Chromium. Login, text chat, voice, camera, navigation guard in a live page, window-state
  restore, deep links: nothing seen working. The first run on your machine is the real test.
- Neither frontend has been run against the real discord.com (no account or access here), so
  login, voice, video and screenshare are unconfirmed on both.
- Qt: tray, pop-out windows, the screen-share picker (compiled only on Qt 6.7+; I had 6.4) and
  your distro's Qt build are unconfirmed.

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
| System tray (StatusNotifierItem via `ksni`): retries up to 30 s for a tray host, Show and Quit menu, left click shows the window, optional close-to-tray that only applies while the tray is registered | `app/tray.rs`, `core/tray_icon.rs` |
| Window class (`WM_CLASS` rustcord/Rustcord, role main/popup), window and app icon, minimum size | `app/window.rs`, `app/icon.rs` |
| `rustcord config show/set`, `themes list/enable/disable`, `autostart enable/disable` (CLI, since there is no settings window) | `core/edit.rs`, `app/mods_cli.rs` |
| Qt frontend: window, tray (SNI or XEmbed), downloads, D-Bus notifications, CSP bypass for online themes, pop-outs | `crates/qt/` |
| Selective notifications and unread badges (Qt build): per-server allow/block list, DMs switch, freedesktop notification daemon or XDG portal, tray-icon count, launcher badge | `core/notify.rs`, `crates/qt/src/notify.rs` |
| Settings window (Qt build): switches, choices, accent colour, themes, autostart; each change is validated and saved by the same code as `config set`. Open with the tray menu, Ctrl+, or `rustcord-qt --settings` | `core/edit.rs`, `qt/src/shim.cpp` |
| Browser RPC websocket on `127.0.0.1:6463..6472` (Discord's own origins plus `rpc_browser_origins`; native tools without an Origin) | `core/rpc.rs` |
| Game overlay: voice bridge from the Discord page to the `discord-ipc` socket (Discord's read-only voice RPC), and WMDiscord started with Rustcord | `core/voice.rs`, `core/rpc.rs`, `core/page/voice.js`, `core/overlay.rs` |
| Working **Themes** tab for Vencord/Equicord's web builds: upload, themes folder, online links, QuickCSS editor, and actually applying them | `core/page.rs`, `core/page/themes.js` |
| XDG config and data directories, no hard-coded paths, no systemd | `core/paths.rs` |

## Build

Needs Rust (stable), a C++ toolchain, CMake, Ninja, and the usual Chromium runtime libraries
(GTK3, NSS, ALSA or PipeWire, X11 libraries). The cef crate downloads CEF on first build.

```sh
cargo test -p rustcord-core          # no CEF needed
cargo clippy --workspace --features rustcord/dox -- -D warnings   # type-check without CEF
./scripts/build.sh                   # full build into dist/rustcord (downloads CEF once)
dist/rustcord/rustcord
```

`build.sh` keeps the CEF download in `~/.cache/rustcord/cef` (override with `CEF_PATH`) and
copies the runtime next to the executable. The binary looks for `libcef.so` in its own
directory, so run it from `dist/rustcord`, not from `target/`.

If Chromium's sandbox cannot start (no setuid `chrome-sandbox`), either install it setuid root
or set `"sandbox": false` in `~/.config/rustcord/settings.json`.

## Configuration

`~/.config/rustcord/settings.json` (all keys optional):

```json
{
  "branch": "stable",
  "start_minimized": false,
  "disable_background_throttling": true,
  "sandbox": true,
  "tray": true,
  "close_to_tray": false,
  "extra_switches": ["force-device-scale-factor=1.25"],
  "themes": ["midnight"],
  "accent_color": "#5865f2",
  "color_scheme": "dark"
}
```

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

## Vencord / Equicord (opt-in, off by default)

Rustcord runs the projects' own standalone `*.user.js` builds unmodified at document start,
so your plugins and themes work as they do in the browser extension (settings and themes are
stored in the profile). Discord's terms forbid client modifications; this is your choice and
your risk.

```
rustcord mods install equicord     # or vencord; records the SHA-256, nothing runs on its own
rustcord mods enable equicord
rustcord mods status
rustcord mods path ~/my-Equicord.user.js   # your own build (userplugins) instead
```

The bundle is verified against its recorded hash on every start. Updating is manual
(`mods update`), because the bundle runs with full page privileges. Plain CSS themes still
go in `~/.config/rustcord/themes/` and `quick.css`, with or without a mod client.

### The Themes tab

The web builds Rustcord loads ship a dead Themes page ("Themes are not supported on the
Userscript"), and their code that applies themes and QuickCSS is compiled out. Rustcord patches
that page (a small, checked string patch; the bundle runs unpatched if the stub is not found) and
does the applying itself, so in **Settings → Equicord (or Vencord) → Themes** you can:

- **Upload** `.css` themes. They are kept in Rustcord's browser profile.
- See every `.css` in `~/.config/rustcord/themes/`, marked *themes folder*. These are read when
  Rustcord starts.
- **Tick or untick** any of them. The change applies to the page immediately.
- Paste **online theme links**, one per line. Equicord gets a tick box per link. Start a line
  with `@light` or `@dark` to use that link in only that mode.
- Turn **QuickCSS** on or off and edit it in an editor that applies as you type (Esc closes it).
  The *Edit QuickCSS* buttons elsewhere in the mod open the same editor.

The mod's own toolbar theme menu reads the same list (not tested). Online themes load through
the same CSP bypass as above. A themes-folder file ticked here *and* listed in `themes` in
`settings.json` is applied twice (harmless).

## Selective notifications (Qt build)

Choose which servers may raise desktop notifications and unread badges:

```
rustcord-qt notify mode allow          # off (default) | allow | block
rustcord-qt notify add Rust Lang       # server name as Discord shows it, case-insensitive
rustcord-qt notify dms off             # DMs follow this switch when mode is allow/block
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

## Game overlay

Discord's in-game overlay does not exist on Linux, and Rustcord's web page offers no voice RPC to
overlays. Rustcord now bridges that gap. Turn it on:

```
rustcord config set overlay on      # needs rpc on (the default)
```

Rustcord then:

1. Reads the voice channel you are in **from the Discord page itself**: who is in it, who is
   talking, and mute and deafen. A small page script uses Discord's own data stores and sends
   only that, read-only, to Rustcord over loopback. A per-run random token stops anything else
   from posting.
2. Answers Discord's read-only voice RPC on its `discord-ipc` socket (`GET_SELECTED_VOICE_CHANNEL`,
   `GET_VOICE_SETTINGS`, and `SUBSCRIBE` to `VOICE_STATE_*`, `SPEAKING_*`, `VOICE_CHANNEL_SELECT`
   and `VOICE_SETTINGS_UPDATE`). There is no OAuth, because only programs running as you can
   reach that socket.
3. Starts **[WMDiscord](wmdiscord/)** (`overlay_command`, default `wmdiscord --hide-panel`; `none`
   to start nothing) and stops it when Rustcord quits. WMDiscord shows the channel over
   fullscreen games, click-through, on Window Maker and other X11 window managers. Install it
   with `wmdiscord/scripts/install.sh`.

![WMDiscord showing a Rustcord voice channel](wmdiscord/docs/screenshots/overlay-on-rustcord.png)

<sub>From `scripts/overlay_e2e.sh`: a stand-in Discord page, Rustcord's real voice bridge, and WMDiscord
in a virtual X server. The names and channel are made up.</sub>

Any other overlay that speaks Discord's local RPC voice commands works too. WMDiscord is a
separate GPL-2.0-only program; Rustcord only starts it. On CEF the page is granted Chromium's
**loopback** network permission (Discord origins only, never LAN access). Without it, Chromium
blocks a public page from reaching `127.0.0.1`, which the arRPC bridge also needs.

Off by default: while it is on, any program running as you can read who is in your voice channel.
**Not verified** against the real discord.com. The store names Rustcord reads
(`VoiceStateStore`, `SpeakingStore` and the others) are Discord's internal ones and can change.
If they do, the overlay simply shows nothing.

## Not done (honest list)

- **CEF build never run**, see above. The Qt build ran only against a stand-in page.
- **Tray on Window Maker with the CEF build**: needs a StatusNotifier host (`snixembed`). The Qt
  build falls back to XEmbed, which a dock tray provides.
- **Notifications**: filtering and badges exist for the Qt build only; CEF uses Chromium's default.
- **Screenshare**: no per-app audio routing (needs PipeWire work). CEF shows Chromium's own
  picker or nothing; Qt 6.7+ gets a simple list dialog (uncompiled here); Qt below 6.7 cannot
  select a source.
- **Vencord/Equicord**: plugins that need Vesktop's native layer (`VencordNative`) are
  unavailable (themes and QuickCSS are now provided by Rustcord, see above); cross-origin
  requests use a `fetch` shim, so hosts without CORS headers fail. Equicloud sync is not
  implemented. Equicord's ThemeLibrary plugin adds links to the list, but its own browser was
  not tested.
- **Rich Presence**: the browser RPC handles `SET_ACTIVITY` only. Game detection exists but was only
  tested against a fake process table and a hand-written list.
- **Global shortcuts and badge count**: not implemented (no portable way on plain X11 without
  grabbing keys; I did not want to guess).
- **Frameless window mode**, multiple main windows, **audio device enumeration**: not implemented.
- **Settings window**: Qt build only (the CEF build still uses the CLI). It covers the common
  switches; `mod_client`, notification rules and `extra_switches` are still CLI or JSON. No Slint
  interface.
- **Plugin system (WASM)**: not started, no placeholder on purpose.
- **Overlay**: X11 only (WMDiscord); Wayland compositors get none. Qt WebEngine builds based on
  Chromium 142 or newer may block the page's loopback connection (Local Network Access), which
  only the CEF build grants; Qt 6.4 (Chromium 102) is fine. No overlay controls (mute from the
  overlay): the bridge is read-only on purpose.
- **Packaging**: `.desktop` file, `scripts/install-qt.sh`, an untested Flatpak recipe and a
  draft Chimera `cports` template (`packaging/chimera/template.py`, never built; needs a release
  tag, the repo URL and a checksum). No ebuild, apk or AppImage.
- **Proprietary codecs**: official CEF builds lack H.264/AAC/Widevine (calls use VP8/VP9/Opus and
  are unaffected). Qt WebEngine depends on how your distro built it.

## Layout

```
crates/core   pure logic, fully unit-tested, no CEF
crates/app    the CEF application (binary: rustcord)
crates/qt     the Qt WebEngine application (binary: rustcord-qt), C++ shim in src/shim.cpp
packaging/    desktop entry, icon, Flatpak recipe, draft Chimera template
scripts/      build, Flatpak and verification scripts (qt_e2e/ = virtual-display test,
              overlay_e2e.sh = overlay on Rustcord, verify_*.py = headless Chromium checks)
wmdiscord/    WMDiscord, a separate GPL-2.0-only GNUstep voice overlay for Window Maker (own README)
```
