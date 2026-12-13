# Desktop integration (CEF build): windows, icon, tray, settings, game overlay

This page explains how the CEF build (`rustcord`, `crates/app`) integrates with the desktop, why
it was built this way, and what was actually tested. The user-facing short version is in the
README ([Launching and settings](../README.md#launching-rustcord-and-opening-settings),
[Game overlay](../README.md#game-overlay-cef-build)).

Target environment for this work: Fedora 45, X11, Window Maker 0.96 with `wmsystemtray` in the
dock, two 1920x1080 monitors. Other platforms keep working as before but were not re-tested.

## Architecture in one picture

```
main.rs ── single instance (core/single_instance) ── second launch: focus / --settings / discord://
   │
   └─ CEF browser process ── browser_process.rs
        ├─ default_client  → Kind::Stray (windows Chromium opens itself: closed at once)
        ├─ on_context_initialized
        │     ├─ tray::start      SNI (ksni)  or  XEmbed (xembed.rs, x11rb)   ── one icon
        │     ├─ overlay::start   hotkey thread (x11.rs) + game-watch thread
        │     └─ main window      window.rs  Role::Main  (+ native ⚙ settings button)
        └─ handler.rs  one Handler: Discord browsers, overlay browser, settings browser
              ├─ Kind::Discord   main window and Discord pop-outs (navigation guard)
              ├─ Kind::Overlay   overlay window (same guard)
              └─ Kind::Settings  settings page (data: URL, changes via cancelled navigations)
```

All window work happens on the CEF UI thread. Other threads (tray, IPC listener, hotkey, game
watch) post closures with `ui::run`. The handler lock is held only briefly and never across CEF
calls that call back into it (`handler::with`).

## Window management and maximizing

**Symptom:** "Maximize" did not fill the screen; the content stayed at its first size.

**Root cause (verified with `xprop`):** the main window advertised
`WM_NORMAL_HINTS` minimum **and maximum** 1280x720, i.e. a fixed-size window. cef-rs generates
the `WindowDelegate` trait with `can_resize`, `can_maximize` and `can_minimize` returning
`Default::default()` = 0, while C++ CEF defaults them to true. Rustcord never overrode them, so
Chromium told the window manager the window could not be resized. Window Maker then marked it
maximized without being allowed to resize it.

**Fix:** `window.rs` returns 1 from all three (the overlay cannot maximize or minimize). Nothing is
hard-coded: the window manager computes the maximized geometry from its work area, and CEF's views
layout fills the window.

**Verified (X11, Window Maker):** maximize → client 1918x1045 at (1,26), plus the frame
(1, 1, 26, 9) = exactly the 1920x1080 monitor; Discord's page fills it (screenshot). Restore →
1280x720. A WM resize to 1100x700 is applied and the content follows. Size hints are now
`min 940x500`, no maximum. Different DPI scales were **not** tested (CEF converts DIP to pixels;
the code uses no pixel constants for the main window).

State persistence was already there (`state.json`: last normal bounds + maximized flag;
restoring a position only if it overlaps a connected screen).

## WM_CLASS, window roles and the application icon

**Root cause 2 (verified):** the live window had **no `WM_CLASS`**, although
`linux_window_properties` set one. cef-rs copies an out-parameter struct back to C only for
*borrowed* C strings; `CefString::from("rustcord")` is owned, and was silently written back as
an empty string. Without `WM_CLASS`, Window Maker cannot attach an app icon, per-app attributes or
dock settings to the window, and `StartupWMClass=rustcord` in the desktop entry never matched.

**Fix:** `ui::out_string` allocates the string with CEF's own allocator (it carries its
destructor) and hands that to CEF. Now `WM_CLASS = "rustcord", "Rustcord"` and
`WM_WINDOW_ROLE = main | popup | settings | overlay`. The overlay uses the instance name
`rustcord-overlay` so window managers can match it alone.

**Icons (two separate integrations):**

| Where | Source | How |
|---|---|---|
| Title bar / task switcher / Window Maker app icon | `_NET_WM_ICON` 64 and 128 px, generated at start (`core/icon.rs`, `app/icon.rs`) | `set_window_icon` + `set_window_app_icon` |
| Launchers and menus | `packaging/icons/rustcord-256.png` → `hicolor/256x256/apps/rustcord.png` | `scripts/install.sh` |
| Tray | 32 px ARGB (SNI) or a filled circle drawn with core X (XEmbed) | `tray.rs`, `xembed.rs` |

All three are the same accent-coloured circle; branding was not changed. Window Maker builds its
dock tile from `WM_CLASS` + `_NET_WM_ICON`, and `WM_COMMAND` is the command that started
Rustcord, so a docked tile restarts it correctly when launched from the installed path.

ReedBrowser was checked for reuse: it only installs a `.desktop` file (CMake `install(FILES ...)`),
so there was nothing CEF-specific to take over.

## Linux desktop entry and installation

`scripts/install.sh [PREFIX]` (default `~/.local`) copies `dist/rustcord` to `PREFIX/lib/rustcord`,
links `PREFIX/bin/rustcord`, installs the desktop entry with an **absolute** `Exec` (menus started
by the window manager often lack `~/.local/bin` in `PATH`) and the hicolor icon, and refreshes the
desktop and icon caches if those tools exist. `--uninstall` removes exactly those files and never
touches `~/.config/rustcord` or `~/.local/share/rustcord`. The binary finds `libcef.so` through
`RUNPATH=$ORIGIN`, which resolves the symlink.

`packaging/rustcord.desktop` has a **Settings** desktop action (`rustcord --settings`).
Window Maker's Applications menu here is generated by `xdgmenumaker`, which reads
`~/.local/share/applications`; the installed entry appears there (verified).

Every entry point runs the same `main()`: terminal, menu, dock tile, desktop action and
`discord://` links. A second start talks to the running instance over
`$XDG_RUNTIME_DIR/rustcord.sock` (focus, settings or deep link) and exits.

## System tray

**Why there was no icon:** the CEF build only spoke StatusNotifierItem (D-Bus, via `ksni`). This
session has no `org.kde.StatusNotifierWatcher` on the session bus; the tray in the Window Maker
dock is `wmsystemtray`, which implements only the older **XEmbed system tray** protocol.
`snixembed` (an SNI→XEmbed bridge) is not packaged for Fedora 45. So Rustcord retried for 30 s and
gave up, printing one line on stderr: the host-side requirement was missing, not the code broken.

**Implementation:** `tray.rs` tries SNI first (KDE, GNOME + AppIndicator, waybar, xfce4-panel…)
and XEmbed second (wmsystemtray, stalonetray, trayer, fbpanel), once a second for up to 30 s, and
registers **exactly one** icon. `xembed.rs` (new dependency `x11rb`, pure Rust) docks a small window
with `SYSTEM_TRAY_REQUEST_DOCK`, draws the icon, opens a menu on right click (core X font,
override-redirect window with a pointer grab so a click elsewhere closes it), and handles a tray
that exits (the main window is shown if it was hidden, the stray icon is unmapped, and the icon
docks again when a tray announces itself with `MANAGER`). No background service is added.

Menu (both protocols): **Open Rustcord**, **Open Settings**, **Show/Hide Main Window**,
**Exit Rustcord**. Left click opens Rustcord. Hiding needs a registered tray (otherwise the window
is minimized instead), and close-to-tray only applies while the tray is registered, so the app can
never become unreachable. If no tray appears: a clear stderr message, the settings window shows
"Tray icon: unavailable", and settings stay reachable (gear button, Ctrl+, , `rustcord --settings`).

**Shutdown:** Exit closes every browser (main, pop-outs, overlay, settings); the last
`on_before_close` ends the message loop, `shutdown()` runs, the tray thread ends with the process
and the X server removes its windows. Closing the main window (without close-to-tray) now also
closes pop-outs, overlay and settings, so Rustcord really exits.

### Chromium's own windows (found during testing)

A killed or crashed run came back with **extra plain Chromium windows** (address bar, none of
Rustcord's handlers, so no navigation guard), and CEF then refused to exit until they were closed
by hand. Cause: the profile's `session.restore_on_startup` is 1 ("continue where you left off"),
and CEF gives browsers that Chromium creates itself (session restore, also Ctrl+N) no client unless
`BrowserProcessHandler::default_client` returns one. Editing `Preferences` does not work (the value
is MAC-protected and Chromium resets it). Rustcord now returns a `Kind::Stray` client that closes
such browsers immediately and never lets them end the app. Verified: 5 restored windows closed at
startup, only the main window remained.

## Settings

The CEF build had no settings window; the Qt build had one, generated from `core::edit::fields`.
The CEF build now opens the **same field list** in a small CEF window (`settings_window.rs`): a
local `data:` page (strict CSP, everything inserted as text, never as HTML). A change navigates to
`https://rustcord.invalid/apply?k=..&v=..`; the request handler cancels that navigation
(`.invalid` never resolves, nothing leaves the machine), validates and saves the value with
`core::edit::apply_field` (the code behind `rustcord config set`), and reports back to the page.
There is only one settings window; opening it again focuses it; closing it never quits Rustcord.

Storage is unchanged: `~/.config/rustcord/settings.json`, atomic writes, unknown keys are defaults,
older files load unchanged (tested). Live changes: close-to-tray and the Game Overlay section; the
rest applies after a restart (the window says so).

Ways to open it: the **⚙ button** in the top-left corner of the main window (a native CEF Views
overlay, so Discord page updates cannot break it), **Ctrl+,**, the tray menu, the desktop
action, and `rustcord --settings` (focuses the running instance's window).

## Game overlay

### Three kinds of overlay

| Kind | What it is | Rustcord |
|---|---|---|
| Desktop overlay window | An ordinary window kept above others by the window manager | **Implemented** |
| Platform-supported game overlay | An OS/compositor service that draws over games (e.g. Steam overlay, Xbox Game Bar, a compositor protocol) | No such service on Linux/X11 for third-party apps |
| Game-integrated overlay | Drawn inside the game: graphics-API hooks, `LD_PRELOAD`, a Vulkan layer (MangoHud-style), DLL injection | **Not done on purpose**: invasive, fragile, and can trip anti-cheat |

A separate project, wmdiscord (GNUstep
voice overlay for Window Maker, Discord's local RPC), exists in the author's notes; this repository
has no voice bridge for it, so nothing was integrated.

### What the overlay does

A second, compact Discord view (`Kind::Overlay`, same navigation guard and permissions) in a small
window that is **always on top** (`_NET_WM_STATE_ABOVE`), placed in a corner of the **work area** of
the screen the main window is on (`core::overlay::place`, clamped to fit). Settings, all live:

| Key | Default | |
|---|---|---|
| `overlay.enabled` | `true` | Master switch; off closes the overlay and releases the hotkey |
| `overlay.hotkey` | `Ctrl+Shift+O` | Global show/hide (X11 `XGrabKey`, Caps/Num Lock ignored); `none` disables; a plain letter is refused |
| `overlay.show_with_game` | `true` | Show when a known game starts, hide when it exits (only if it was shown automatically) |
| `overlay.position` | `top-right` | `top-left`, `top-right`, `bottom-left`, `bottom-right` |
| `overlay.width`, `overlay.height` | 420, 600 | 240-4096 |

Game detection reuses Rich Presence's game list (`rustcord rpc update-games`) and `/proc` scan,
every 5 seconds. When the overlay appears for a game, a **focus guard** keeps handing keyboard focus
back to the game window: Chromium and Discord's page activate a new window several times while it
loads, so one hand-back is not enough. The guard ends 8 s after the overlay's page has loaded
(at most 30 s); clicking the overlay during that time will see focus go back to the game.

### Compatibility (honest)

| | Status |
|---|---|
| Windowed game, X11, Window Maker | Overlay above it, focus kept (tested with a stand-in game process and window) |
| Borderless fullscreen | Expected to work where the WM keeps "above" windows over it; **not tested with a real game** |
| Exclusive fullscreen / WM fullscreen layer above "above" | Covers the overlay; **not supported** |
| Wayland | **Not tested.** Clients get no global hotkey or focus control there, so the hotkey reports "unavailable" and the focus guard does nothing |
| Specific games | **None claimed**; no real game was run |

Window Maker 0.96 here decorates the overlay with a title bar although Chromium asks for none
(`_MOTIF_WM_HINTS` decorations 0), which also shifts it 25 px. To remove it: Window Maker →
right-click the overlay's title bar → Attributes → *Window Attributes*: disable title bar and
resize bar, then *Save*. Because the overlay's class is `rustcord-overlay.Rustcord`, this should
apply to the overlay only (not tried here).

The overlay is a separate Discord session of your account in the same profile: chat there, keep
voice in the main window.

## Equicord by default, and themes

- **Default mod:** `mod_client` defaults to `equicord`. `scripts/build.sh` runs
  `rustcord mods install equicord` against a temporary data directory and copies the result
  (bundle, manifest with SHA-256, `SOURCE.txt`) to `dist/rustcord/mods/equicord/`.
  `core::mods::source_dir` prefers a per-user install, then this bundled copy; the hash is
  checked on every start either way. The overlay window loads the same bundle.
- **Root cause, mods never ran in the CEF build:** `V8Context::eval` was called without a
  `retval` slot; CEF then returns failure without running the script and without an exception
  (the log said "mod bundle failed to run:" with an empty message). Both out-parameters are
  now passed.
- **Second cause:** the bundle's last statement has no semicolon, so anything appended after it
  was parsed as a call; the theme script is preceded by `;`.
- **Themes tab:** the userscript builds compile theme and QuickCSS loading out
  (`IS_USERSCRIPT`), and Equicord exports no API for it. `core::mods::THEME_SHIM` runs after the
  bundle and applies `enabledThemeLinks` (respecting `themeActivationModes`), `enabledThemes`
  through `VencordNative.themes.getThemeData`, and QuickCSS through `VencordNative.quickCss`,
  re-checking once a second.
- **CSP:** `Page.setBypassCSP` sent from `on_after_created` had no effect. Two reasons, both
  measured: CEF's internal DevTools session goes away unless an observer is registered (one is
  now kept per browser), and Chromium reads the bypass when a navigation starts. The first Discord
  navigation of each view is therefore held back in `on_before_browse` and restarted when the
  DevTools observer reports the method result. Restarting on a timer was racy (overlay failed).
- **Rustcord themes:** the settings window always has a Themes section (folder path, Open themes
  folder via `xdg-open`, Reload list, one switch per `.css` file). Theme, accent colour and colour
  scheme changes are re-injected into all Discord views at once; page loads read themes from
  `settings.json`, not the startup copy.

## Icon and Stylus (2026-12-13, later)

- **Icon:** `packaging/icons/rustcord.svg`, in ReedBrowser's style (rounded square, white line
  drawing, light-blue accents; ReedBrowser's own icon is `data/reedbrowser.svg` in its history).
  PNGs (64/128/256) and raw RGBA (16–64) are rendered from it and compiled in
  (`core::icon`): window icon, SNI tray (all sizes), XEmbed tray (largest that fits, drawn as
  points grouped by colour, transparent corners skipped), Qt build. `install.sh` installs the SVG
  and PNGs, and adds a Window Maker `WMWindowAttributes` icon entry for `rustcord.Rustcord` with
  `wdwrite` only if there is none. The old generated circle stays in `core::icon` for tools.
- **Stylus:** `build.sh` unpacks the pinned, checksum-verified `stylus-chrome-mv3-<v>-id.zip` into
  `dist/rustcord/extensions/stylus`; `main.rs` passes `--load-extension` when `stylus` is on
  (default) and the files exist. The fixed ID comes from the manifest key. A `Kind::Stylus`
  window (`stylus_window.rs`, one at a time) may show Stylus pages, userstyles.world and
  `.user.css` files (`core::stylus::window_allows`); everything else goes to the system browser.
  Stylus opens pages with `tabs.create`, which creates a browser Rustcord did not make (Stray):
  its Stylus URL is shown in the Stylus window instead and the stray is closed.
- Tested (X11, test profile): the extension's service worker runs; Settings → Open Stylus shows the
  manager; installing `https://userstyles.world/api/style/13759.user.css` from the Install field
  showed Stylus's install page, Install saved it and its CSS (1969 bytes) appeared in the Discord
  page; `tabs.create(edit.html)` from Stylus opened the editor in the Stylus window; the window
  icon carries the new colours; tray active. Not tested: the docked tray icon's look (the dock
  was covered), the overlay with Stylus styles, a logged-in Discord.

## Overlay voice guard and placement (2026-12-13)

- The overlay is a second Discord session on the same account. Loading it ran Discord's "rejoin
  the last voice channel", which moved the call out of the main window ("Your voice has been
  disconnected because you connected at another location"). The overlay now runs
  `core::overlay::VOICE_GUARD` before Discord's scripts: its gateway WebSocket never sends
  opcode 4 (Voice State Update). Voice is controlled from the main window only; joining voice
  from the overlay does nothing.
- The overlay opens on the screen of the focused window (normally the game), via
  `_NET_ACTIVE_WINDOW` geometry and `display_get_matching_bounds`; the main window's screen is
  the fallback.
- Tested on a test profile (logged out): in the overlay page an op-4 send is dropped and op 1
  passes; the main page is unpatched. With the focused window on the second monitor, the hotkey
  showed the overlay at that monitor's top-right. Not tested with a logged-in voice call.

## Audit (2026-12-13, X11 pass)

Fixed:
- **Blank window risk:** the first Discord navigation is held back until DevTools confirms the
  CSP bypass. If CEF refused the observer or never answered, the page would never load. Now it is
  held back only when the request was sent with an observer, and loads anyway after 3 s.
- **Game list:** "show while a game runs" is on by default but needed `rustcord rpc update-games`
  by hand. The overlay's game watcher now downloads Discord's public list once when it is missing.
  The download limit for the list is 128 MB (it was the 16 MB mod-bundle limit; the list is 13 MB).
- **Held hotkey:** key auto-repeat toggled the overlay on and off; presses less than 400 ms apart
  are ignored.

Known and left as is:
- The default hotkey `Ctrl+Shift+O` is grabbed for the whole X session while the overlay is on,
  so other programs do not receive it (Firefox and Chromium use it for bookmarks). Change it in
  Settings → Game Overlay if that matters.
- The focus guard hands focus back to the game for up to 8 s after the overlay's page loads (30 s
  at most); clicking into the overlay during that time loses focus again.
- `rustfmt` and `clippy` are not installed here, so neither was run.
- Wayland: not supported or tested. In a nested Weston session with `DISPLAY` also set, Chromium
  chose X11 (`--ozone-platform=x11`, i.e. Xwayland); nothing else was checked.

X11 regression after the audit (fresh profile, defaults): main window class, maximize
(1918x1045 + frame) and restore (1280x720), Equicord loaded, tray active (XEmbed), hotkey opens
the overlay always-on-top and hides it, settings via `--settings` and Ctrl+, , closing settings
keeps Rustcord running, a stand-in game shows the overlay, second launch focuses the main window,
closing the main window exits with no processes left. Themes (link, QuickCSS, Rustcord file) in
both views. Fresh profile downloaded the game list by itself (10184 executables).

## Testing done (2026-12-13, Fedora 45, X11, Window Maker 0.96)

Equicord and themes (second pass, same isolated setup, DevTools port only in the test profile):
- Equicord runs in the main window and the overlay (`Vencord` global, 377 plugins), from the
  bundled copy, on three cold starts. With `mod_client` null the page loads without it.
- From a cold start, in both views: an Equicord theme link (a `data:` CSS URL), Equicord QuickCSS
  and a Rustcord theme file all applied (checked with computed styles). A theme link added while
  running applied within a second. Before the CSP fix, the same import showed a `style-src-elem`
  violation.
- Settings window: Themes section listed the file, switching it off removed its style from the
  main window at once, a new file appeared after Reload list and applied when switched on.
  Overlay switches show on by default.
- Not tested: Equicord's own settings and Themes UI (needs a logged-in account), uploading a local
  theme, an `https://` theme from a real theme site, the QuickCSS editor window, Open themes folder
  (would open a file manager on the desktop), the Qt build with these defaults.

First pass:

Run with an isolated profile (`XDG_CONFIG_HOME`/`XDG_DATA_HOME`/`XDG_RUNTIME_DIR` in a scratch
directory), driven with `xprop`, XTest and synthetic X events; no Discord account was used.

- `cargo test -p rustcord-core`: 60 passed (new: hotkey parsing, overlay placement and validation,
  old settings files load). `./scripts/build.sh`: release build OK, no warnings.
- **Not run:** `cargo fmt`, `cargo clippy` (neither installed: `sudo dnf install rustfmt clippy`);
  the Qt build (no Qt 6 WebEngine development files here). Core API changes are additive, but the
  Qt frontend was not compiled.
- Startup from a terminal, from the desktop entry (`gio launch`), the Settings desktop action,
  cold `--settings`, second-instance `--settings` (single window): OK.
- Maximize, restore, WM resize: OK (numbers above). Window properties (WM_CLASS, role, icon): OK.
  The dock tile itself was not visible on screen (covered), so only its properties were checked.
- Tray: docked into the real `wmsystemtray`; menu drawn; Open Settings, Show/Hide, Open Rustcord,
  Exit all work; close-to-tray hides; second launch restores. Tray restart (wmsystemtray exiting)
  **not tested** (it is the user's live tray).
- Settings: changes saved and validated (bad values rejected and reverted in the page).
- Overlay: hotkey toggles; game start shows it bottom-right above other windows, focus returns to
  the "game"; game exit hides it.
- Shutdown via tray Exit: process exits, no child processes left, profile marked clean.
- Crash recovery: Chromium-restored windows are closed (5 of 5).
