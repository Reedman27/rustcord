# Rustcord

[![License: LGPL-3.0-or-later](https://img.shields.io/badge/license-LGPL--3.0--or--later-blue.svg)](COPYING.LESSER)
[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-green.svg)](https://reuse.software/)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Linux](https://img.shields.io/badge/platform-Linux%20(glibc%20%26%20musl)-FCC624?logo=linux&logoColor=black)](#install)
[![Qt 6 WebEngine](https://img.shields.io/badge/Qt%206-WebEngine-41CD52?logo=qt&logoColor=white)](#install)

**Rustcord is a Linux desktop client for Discord, written in Rust, with full theme and
plugin support and no Electron.** It hosts the official Discord web app in Chromium (Qt
WebEngine, or CEF) and adds what the browser tab lacks: a real settings menu, a theme
manager, Vencord / Equicord, its own plugins, Rich Presence for games, per-server
notifications and a tray icon. It runs on glibc **and musl** systems such as Chimera Linux.

You sign in to discord.com in the embedded browser like in any browser. Rustcord never touches
your token, automates your account or calls private endpoints.

| | |
|---|---|
| **Use it** | [Install](#install), launch `rustcord-qt`, sign in. Open the settings with `Ctrl+,` or the tray icon. |
| **Theme it** | Settings → Themes: install from a link, import BetterDiscord / Vencord themes, edit live. [Themes guide](docs/THEMES.md) |
| **Extend it** | Settings → Plugins: Vencord, Equicord, or your own JavaScript plugins. [Plugins guide](docs/PLUGINS.md) |
| **Build on it** | [How it works](#how-it-works) · [Audit](AUDIT.md) · [Changelog](docs/CHANGELOG.md) |

---

## Features

**Discord, as a desktop app**
- The official Discord web app (stable, PTB or Canary) in its own window, with login kept between starts
- Voice, video and screen share permissions for Discord only; links to other sites open in your browser
- Pop-out windows, `discord://` links, single instance, window size and position remembered
- Zoom (`Ctrl+=` / `Ctrl+-` / `Ctrl+0`, saved), reload (`Ctrl+R`), spell checking, downloads to `~/Downloads`
- Tray icon with an unread badge, close-to-tray, start minimized, start at login

**Themes**
- Theme manager: name, version, author and description from the theme's header
- Install from a link (GitHub file pages work), import a file, or write your own in the built-in editor
- BetterDiscord and Vencord `.theme.css` themes work unchanged, `@import` and remote fonts included
- Online theme links that always follow the author's latest version
- Accent colour picker exposed to every theme as `var(--rustcord-accent)`, forced dark / light
- Quick CSS, starter themes (*OLED Black*, *Accent Everywhere*), and every change **applies live**

**Plugins**
- **Vencord and Equicord** (opt-in): one-click install from the settings window, SHA-256 checked on every start
- **Rustcord plugins**: your own JavaScript files, run before Discord or once it's ready, isolated from each other
- Plugins start off and ask before they're enabled. No "install plugin from link", on purpose

**Notifications and presence**
- Choose which servers may notify you (allow list or block list, DMs on or off)
- Desktop notifications through your notification daemon or the XDG portal
- Built-in Rich Presence server in Rust: games that support Discord show up as "Playing", no arRPC or Node
- Optional detection of running games (including Wine / Proton)

## The settings menu

Everything is in one window, laid out like Discord's own settings. Every value is checked
before it's saved (by the same code as the `config set` command), and changes that can apply
live do so at once. The rest offer a **Restart now** button.

| Themes | Plugins |
|---|---|
| ![Themes page: installed themes with enable checkboxes, edit, reorder, install and import buttons, Quick CSS and online theme links](docs/screenshots/settings-themes.png) | ![Plugins page: Vencord/Equicord installer and the list of Rustcord plugins](docs/screenshots/settings-plugins.png) |
| **Appearance** | **Notifications** |
| ![Appearance page: colour scheme, accent colour picker, zoom and spell checking](docs/screenshots/settings-appearance.png) | ![Notifications page: per-server filter, DMs switch, unread badge and delivery method](docs/screenshots/settings-notifications.png) |

<sub>Screenshots of the Qt build on Qt 6.4 in a virtual display, with the default Qt style.
It follows your desktop's Qt theme. More in [docs/screenshots](docs/screenshots/).</sub>

The settings window is part of the Qt build. The CEF build reads the same settings file and
has the same command-line tools (`rustcord help`).

---

## Install

Rustcord has two frontends that share everything except the browser engine:

| Build | Browser engine | Use it on | Status |
|---|---|---|---|
| `rustcord-qt` (default) | Qt 6 WebEngine from your distribution | Any Linux, **including musl** (Chimera, Alpine) | Runs; tested in a virtual display |
| `rustcord` | Chromium Embedded Framework, downloaded at build time | glibc distributions | Type-checks; never run yet |

### Qt build (recommended)

Needs Rust (stable), a C++ compiler, `pkg-config` and the Qt 6 WebEngine development package.

```bash
# Debian / Ubuntu
sudo apt install qt6-webengine-dev qt6-base-dev pkg-config clang
# Chimera Linux (check names with `apk search`)
apk add qt6-qtwebengine-devel rust cargo clang pkgconf
```

```bash
git clone https://github.com/Reedman27/rustcord.git
cd rustcord
./scripts/install-qt.sh        # builds and installs to ~/.local (binary, desktop entry, icon)
rustcord-qt
```

### CEF build

Also needs CMake, Ninja and the usual Chromium runtime libraries (GTK3, NSS, ALSA or PipeWire,
X11). The `cef` crate downloads CEF once.

```bash
./scripts/build.sh             # full build into dist/rustcord
dist/rustcord/rustcord
```

The binary looks for `libcef.so` next to itself, so run it from `dist/rustcord`. If Chromium's
sandbox cannot start (no setuid `chrome-sandbox`), set `sandbox` off in the settings.

A Flatpak recipe (`scripts/flatpak.sh`) and a draft Chimera `cports` template
(`packaging/chimera/template.py`) exist; both are untested.

---

## Themes in 30 seconds

```bash
rustcord-qt themes starters                    # add OLED Black and Accent Everywhere
rustcord-qt themes enable oled-black
rustcord-qt themes install https://github.com/<user>/<repo>/blob/main/Theme.theme.css
rustcord-qt config set accent_color '#e91e63'
```

Or do all of it from **Settings → Themes** and watch it apply live. Full guide, including how
Rustcord makes `@import` themes work and why a theme beats Discord's own CSS:
**[docs/THEMES.md](docs/THEMES.md)**.

## Plugins in 30 seconds

```bash
rustcord-qt mods install equicord && rustcord-qt mods enable equicord   # or vencord
rustcord-qt plugins import ~/my-plugin.js && rustcord-qt plugins enable my-plugin
```

Discord's terms forbid client modifications; using them is your choice and your risk. Plugins
run with the same access as Discord, including your login, so only run code you trust. Full
guide, limits and the plugin API: **[docs/PLUGINS.md](docs/PLUGINS.md)**.

## Configuration

Everything lives in `~/.config/rustcord/` (or `$XDG_CONFIG_HOME/rustcord`):

| Path | What |
|---|---|
| `settings.json` | All settings. A malformed file is kept as `settings.json.bad` and defaults are used. |
| `themes/*.css`, `quick.css` | Themes and your own CSS |
| `plugins/*.js` | Rustcord plugins |

The settings window covers every key. From a terminal:

```bash
rustcord-qt config keys                      # every key `config set` accepts
rustcord-qt config set zoom 1.1
rustcord-qt config set extra_switches 'enable-features=WebRTCPipeWireCapturer'
rustcord-qt notify mode allow && rustcord-qt notify add Rust Programming
rustcord-qt help                             # everything else
```

### Rich Presence

Rustcord runs a Discord IPC server (`$XDG_RUNTIME_DIR/discord-ipc-N`) and the browser RPC
websocket (`127.0.0.1:6463`), so games and tools that set a presence work without arRPC or
Node. It feeds Vencord / Equicord's **WebRichPresence (arRPC)** plugin on `127.0.0.1:1337`;
turn that plugin on inside Discord. Browser pages may set a presence only from Discord's own
origins or ones you list under **Allowed web origins**. Only `SET_ACTIVITY` is implemented.
Game detection is opt-in: download the game list once (Settings → Rich Presence), then turn on
"Detect running games".

### Selective notifications (Qt build)

Choose which servers may notify you and raise the unread badge. The server is read from
Discord's notification title, `Author (#channel, Server)`; if Discord changes that format, such
notifications are treated as DMs.

---

## How it works

```mermaid
flowchart LR
    user(["You"]) --> window["Rustcord window<br/>Qt WebEngine or CEF"]
    window -- "HTTPS" --> discord["discord.com<br/>official web app"]
    subgraph rust["Rust (rustcord-core)"]
        settings["Settings + validation"]
        themes["Theme engine"]
        plugins["Plugins + mod loader"]
        rpc["Rich Presence server"]
        notify["Notification filter"]
    end
    menu["Settings menu<br/>(C++/Qt)"] -- "JSON calls" --> settings
    themes -- "style injection" --> window
    plugins -- "scripts at document start / ready" --> window
    games(["Games and tools"]) -- "discord-ipc / ws :6463" --> rpc
    rpc -- "ws :1337" --> window
    window -- "notifications" --> notify --> desktop(["Notification daemon / portal"])
```

All policy lives in `rustcord-core`, plain Rust with no browser engine, so it is unit-tested:
which URLs may load, settings validation, the theme engine, plugins, the RPC servers and the
notification filter. The frontends own only windows and the browser engine. The Qt settings
window holds no logic of its own: it sends JSON requests to `rustcord_core::control` and shows
the answers.

```
crates/core   all logic, unit-tested, no browser engine
crates/qt     Qt WebEngine frontend (binary: rustcord-qt), C++ shim in src/shim.cpp
crates/app    CEF frontend (binary: rustcord)
packaging/    desktop entry, icon, Flatpak recipe, draft Chimera template
scripts/      build, install and verification scripts (qt_e2e/ = virtual-display test)
docs/         guides, changelog, screenshots
```

**Tech stack:** Rust 2021, Qt 6 WebEngine (C++17 shim, no moc), CEF via
[`cef-rs`](https://github.com/tauri-apps/cef-rs), serde, tungstenite, zbus, ureq (rustls).

---

## Project status

Rustcord is young and changes often. What was actually checked:

| Check | Result |
|---|---|
| Unit tests, `cargo test --workspace` | 75 pass |
| `cargo clippy -D warnings` on every crate, CEF type-checked against the real bindings | clean |
| Qt build end-to-end in a virtual display (`scripts/qt_e2e/run.sh`) against a local stand-in for discord.com, with the real Equicord build | passes: 376 plugins load, themes (incl. `@import` and online links), plugins, CSP bypass, notifications, unread badge, Rich Presence |
| Theme injection in an independent Chromium (`scripts/verify_assets.py`) | passes |
| Settings window driven with real clicks | themes, reorder, editor, validation, zoom, devtools gate, restart |
| Real discord.com in the Qt build | login page loads, themes apply live |

**Not verified yet:** logging in to a real account (none available where this was tested), so
voice, video and screen share are unconfirmed; the CEF build has never been linked or run; the
tray and pop-outs on a real desktop; Qt versions other than 6.4.

**Known gaps:** no settings window in the CEF build (CLI only); screen-share source picker
only on Qt 6.7+; no per-app screen-share audio; no global shortcuts; Vencord / Equicord plugins
that need Vesktop's native layer are unavailable; the browser RPC handles `SET_ACTIVITY` only;
no AppImage or distro packages yet. The latest audit, with what was fixed and why, is in
**[AUDIT.md](AUDIT.md)**.

---

## Development & AI Assistance

Rustcord was developed with substantial assistance from Anthropic's Claude AI models.

These models assisted with software architecture, implementation, debugging, code reviews,
testing, documentation, and ongoing development.

The project is maintained by Reedman27, who directs development, makes project decisions and
reviews changes.

AI-assisted development is an important part of the project's workflow, with changes subject
to testing and review.

*Rustcord is an independent project. It is not affiliated with, sponsored by, or endorsed by
Anthropic or Discord. Vencord and Equicord are separate projects by their own authors.*

---

## Contributing

Bug reports, ideas and pull requests are welcome. Before a pull request, run:

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Logic belongs in `crates/core` with a unit test; the frontends should only wire it up.

## Bugs and support

- **Found a bug or have an idea?** [Open an issue](https://github.com/Reedman27/rustcord/issues/new).
- **Security problem?** Please don't post details publicly; contact the maintainer through GitHub first.
- Rustcord is a personal project maintained in spare time. Help is best-effort.

## License and credits

[![REUSE compliant](https://img.shields.io/badge/REUSE-compliant-green.svg)](https://reuse.software/)

Rustcord is free software under the **GNU Lesser General Public License, version 3 or later**
(`LGPL-3.0-or-later`). © 2026 Reedman27.

| File | What it is |
|---|---|
| [`COPYING.LESSER`](COPYING.LESSER) | The LGPL-3.0 text, verbatim from the FSF |
| [`COPYING`](COPYING) | The GPL-3.0 text, verbatim from the FSF. The LGPL is written as additional permissions on top of the GPL, so both must ship together. This is **not** a second license. |
| `LICENSES/`, `REUSE.toml` | Machine-readable licensing per the [REUSE](https://reuse.software/) specification; every file carries an SPDX header. Check with `reuse lint`. |
| `THIRD_PARTY_LICENSES.txt` | Generated at install time by `scripts/third_party_licenses.py`: the license texts of every Rust crate compiled into the binary (all MIT, Apache-2.0, BSD, ISC, Zlib, Unicode or similar permissive licenses, which are LGPL-compatible). Installed to `share/licenses/rustcord/`. |

**If you share a built copy** (a package, a tarball, a Flatpak), ship `COPYING`, `COPYING.LESSER`
and `THIRD_PARTY_LICENSES.txt` with it, and offer the source code of the version you built. The
install script, `build.sh`, the Flatpak recipe and the Chimera template already place the license
files. The CEF build also copies CEF/Chromium's own license and credits next to the binary;
the Qt build uses your distribution's Qt WebEngine (LGPL-3.0), linked dynamically.

- No code was copied from Vesktop, Vencord or other reference projects; behaviour was reimplemented in Rust.
- [Vencord](https://github.com/Vendicated/Vencord) and [Equicord](https://github.com/Equicord/Equicord) (GPL-3.0) are not part of Rustcord and are not distributed with it; they are downloaded from their official releases only when you ask for them.
- Built on [Qt WebEngine](https://doc.qt.io/qt-6/qtwebengine-index.html) and [CEF](https://bitbucket.org/chromiumembedded/cef) via [cef-rs](https://github.com/tauri-apps/cef-rs).
- Discord is a trademark of Discord Inc. Rustcord is not affiliated with or endorsed by Discord.
