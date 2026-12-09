# WMDiscord

[![WMDiscord tests](https://github.com/Reedman27/rustcord/actions/workflows/wmdiscord.yml/badge.svg?branch=main)](https://github.com/Reedman27/rustcord/actions/workflows/wmdiscord.yml)
[![License: GPL-2.0-only](https://img.shields.io/badge/license-GPL--2.0--only-blue.svg)](LICENSE)
[![GNUstep](https://img.shields.io/badge/GNUstep-AppKit-555?logo=gnu&logoColor=white)](https://www.gnustep.org/)
[![Window Maker](https://img.shields.io/badge/Window%20Maker-X11-4a6b8a)](https://www.windowmaker.org/)

**WMDiscord is a Discord voice overlay for Window Maker and X11.** It shows
who is in your voice channel and who is talking. When you focus a game, it
appears on top of the game by itself, the way Discord's own overlay does on
Windows, and it never takes your clicks.

It is a native GNUstep application: a real Window Maker window, a live dock
icon, and a NeXT-style menu. It reads voice data from the Discord desktop
client you are already signed in to. No bot, no token scraping, no Developer
Portal app.

| | |
|---|---|
| **Use it** | [Install](#install) · run `wmdiscord` · approve it once in Discord · start a game |
| **Set it up** | [Window Maker guide](docs/WINDOWMAKER.md) (dock, menu, autostart, key bindings) · [Overlay options](docs/OVERLAY.md) |
| **Build on it** | [Architecture](docs/ARCHITECTURE.md) · [Discord RPC notes](docs/DISCORD-RPC.md) · [Building](docs/BUILDING.md) · [Changelog](docs/CHANGELOG.md) |

---

## What it looks like

**In a game.** You focus a fullscreen or Steam game and the overlay appears
in the corner: avatar and name pills, a green ring on whoever is talking, red
markers for muted and deafened people, and a banner when *you* are muted.
The window is cut to the shape of the pills, so the game shows between them
even without a compositor. Clicks go through to the game.

![The game overlay over a fullscreen game: avatar and name pills with a MUTED banner](docs/screenshots/in-game-overlay.png)

**On the desktop.** The panel is a normal Window Maker window with a real
titlebar. It floats above other windows and sits on every workspace. The
docked app icon (bottom left) is live: a green ring while someone talks, a
red slash when you are muted, and the number of people in the channel.

![The panel on the Window Maker desktop with the GNUstep menu and the live dock icon](docs/screenshots/desktop-panel.png)

<sub>Screenshots come from the end-to-end test (`Tests/e2e/run.sh docs/screenshots`):
Window Maker 0.96 in a virtual X server, a stand-in Discord client and a stand-in
fullscreen "game" (the red area). No real accounts or servers appear.</sub>

---

## Features

**Game overlay**
- Shows up **automatically over games**: Steam (`steam_app_*`), Wine/Proton (`*.exe`), gamescope, and anything fullscreen or borderless-fullscreen on its monitor
- Stays on top even when the game raises itself, but **never over a screen locker**
- **Click-through**, never takes keyboard focus, and appears on the monitor the game is on
- Skips fullscreen video players and browsers (mpv, VLC, Firefox, Chromium…); add your own allow and ignore lists
- *Only show speakers* mode, a choice of four corners, and a hotkey to hide it for now (**Ctrl+Alt+I**)

**Window Maker integration**
- Real titled window, NeXT-style application menu, and a **live dock icon**
- Remote control for root-menu entries and key bindings: `wmdiscord --toggle-overlay`, `--toggle-panel`, `--reconnect`, `--quit`
- Single instance: launching it again from the dock brings the panel back
- `scripts/install.sh --autostart` adds it to Window Maker's autostart

**Discord**
- Connects to the **official Discord desktop client** (including the Flatpak and Snap builds) over its local RPC
- You approve it once in Discord. No client secret and no Developer Portal app ([how](docs/DISCORD-RPC.md)). Your own app is still supported.
- Live roster, speaking, mute, deafen, server-suppressed, people joining and leaving
- Avatars from Discord's CDN, cached on disk; initials until they load
- Reconnects by itself when Discord restarts. If you cancel the approval prompt, it waits for you instead of asking again and again.
- **Works with [Rustcord](../README.md)**: turn on Rustcord's `overlay` setting and WMDiscord shows the voice channel you are in *inside Rustcord*, with no official client and no sign-in. Rustcord can start it for you.

## Install

You need GCC with Objective-C, GNUstep (make, base, gui, back), libX11, libXext,
libXrandr and libcurl. On Arch / EndeavourOS:

```sh
sudo pacman -S --needed base-devel gcc-objc libx11 libxext libxrandr curl fontconfig noto-fonts noto-fonts-cjk
yay -S --needed gnustep-make gnustep-base gnustep-gui gnustep-back
```

On Debian / Ubuntu: `sudo apt install gnustep-devel gobjc libx11-dev libxext-dev libxrandr-dev libcurl4-openssl-dev fonts-noto-core fonts-noto-cjk`.

Then build, test and install for your user:

```sh
cd wmdiscord
./scripts/dev-check.sh            # tells you exactly what is missing
make
./scripts/test.sh                 # unit tests, no X or Discord needed
./scripts/install.sh --autostart  # ~/GNUstep/Applications + ~/.local/bin/wmdiscord
```

Start the Discord desktop client, then run `wmdiscord`. The first time,
Discord asks you to authorize the connection. Click **Authorize**. Join a
voice channel and start a game.

**Using Rustcord instead?** Run `rustcord config set overlay on` and restart
Rustcord. It starts WMDiscord itself, and there is nothing to authorize.

![WMDiscord showing a voice channel from Rustcord](docs/screenshots/overlay-on-rustcord.png)

No Discord handy? `wmdiscord --demo` shows a simulated channel, and
`wmdiscord --demo --overlay=always` puts the game overlay on screen right away.

## Using it

| You want to… | Do this |
|---|---|
| Hide or show the panel | Menu → *Hide Panel*, **Ctrl+Alt+P**, the panel's close button, or `wmdiscord --toggle-panel` |
| Hide the overlay in this game | **Ctrl+Alt+I** or `wmdiscord --toggle-overlay` (press again to bring it back) |
| Always show the overlay, or never | Menu → *Game Overlay* → *Always on Screen* / *Off*, or `--overlay=always\|never` |
| Move the overlay | Menu → *Game Overlay* → *Position*, or `--corner=top-right` |
| Only list people who are talking | Menu → *Game Overlay* → *Show Only Speakers*, or `--only-speaking` |
| Let clicks pass through the panel | **Ctrl+Alt+O** (the titlebar still drags it) |
| Make a game count as a game, or stop one from counting | `defaults write WMDiscord WMDiscordGameClasses '(MyGame)'` / `WMDiscordIgnoreClasses`, see [OVERLAY.md](docs/OVERLAY.md) |
| Sign in again | Menu → *Discord* → *Sign Out*, then *Reconnect* |

Every option and hotkey is in `wmdiscord --help` and [docs/OVERLAY.md](docs/OVERLAY.md).

---

## How it works

```mermaid
flowchart LR
    discord(["Discord desktop client"]) -- "local RPC<br/>websocket 6463 or discord-ipc-N" --> rpc["WMRPCClient<br/>(worker thread)"]
    rpc -- "approve once" --> streamkit["StreamKit token exchange"]
    rpc -- "voice events" --> model["WMVoiceModel"]
    model --> panel["Panel window<br/>(managed by Window Maker)"]
    model --> overlay["Game overlay<br/>(unmanaged, shaped, click-through)"]
    model --> icon["Live dock icon"]
    watcher["WMX11Watcher<br/>(own X connection)"] -- "focused window is a game?" --> overlay
    watcher -- "keep on top · hotkeys" --> overlay
    cdn["Discord CDN"] -- "avatars" --> cache["WMAvatarCache"] --> overlay
```

The game overlay is an override-redirect X window, so Window Maker does not
manage it. EWMH stacking rules, which put fullscreen windows above "always on
top" ones, therefore do not apply to it. A watcher thread follows the focused
window (`_NET_ACTIVE_WINDOW`). It classifies that window by its `WM_CLASS`,
its fullscreen state and how much of its monitor it covers, and it raises the
overlay whenever something is stacked above it. X Shape gives the window the
shape of the pills and an empty input region. Full explanation:
**[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)**.

**Tech stack:** Objective-C (GNUstep AppKit, manual reference counting),
Xlib with the Shape and RandR extensions, POSIX threads and sockets, libcurl,
GNUstep Make. Tests: plain C/Objective-C unit tests, plus a Python stand-in
for Discord and a shell end-to-end test in Xvfb with Window Maker.

---

## Development & AI Assistance

WMDiscord was developed with substantial assistance from Anthropic's Claude
AI models.

These models assisted with software architecture, implementation, debugging,
code reviews, testing and documentation. That includes the 0.4 rewrite that
found and fixed why the overlay never stayed over games (see the
[changelog](docs/CHANGELOG.md)).

The project is maintained by Reedman27, who directs development, makes project
decisions and reviews changes.

AI-assisted development is an important part of the project's workflow, and
changes go through testing and review.

*WMDiscord is an independent project. It is not affiliated with, sponsored by,
or endorsed by Anthropic or Discord.*

---

## Contributing

Bug reports, ideas and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md)
says how to run both test suites and what a good report looks like. For overlay
bugs, the output of `scripts/inspect-window.sh` while the problem is on
screen helps a lot.

## Bugs and support

- **Found a bug or have an idea?** [Open an issue](https://github.com/Reedman27/rustcord/issues/new) and put "WMDiscord" in the title.
- **Security problem?** Don't post details publicly. See [docs/SECURITY.md](docs/SECURITY.md).
- WMDiscord is a personal project maintained in spare time. Help is best-effort.

## Project status

**Version 0.4.0.** WMDiscord was archived at 0.3.2, and 0.4 picks it back up.

**Verified here**, on Ubuntu 24.04 with GNUstep GUI 0.30, GCC Objective-C and Window Maker 0.96:
- It builds with no warnings, and the three unit-test suites pass (voice model, game detection, websocket framing and hotkey parsing).
- With Rustcord, `scripts/overlay_e2e.sh` in the Rustcord repository passes: a stand-in Discord page feeds Rustcord's real voice bridge, and WMDiscord shows the channel over the desktop, with speaking, mute and deafen live.
- `Tests/e2e/run.sh` passes 11 checks in a virtual X server running Window Maker. Against a stand-in Discord, the overlay appears over a fullscreen game on its own and stays on top while the game raises itself. Clicks reach the game, the overlay stays under a screen locker, and it hides when the game quits. Sign-in goes through StreamKit and skips a Rustcord-style decoy. The token file is `0600`, and the remote-control flags work. The IPC transport, reconnecting after Discord restarts, and waiting after a declined prompt were tested by hand the same way.

**Not verified** (no Discord account or GPU here):
- **The real Discord client.** The sign-in copies what the open-source [Discover overlay](https://github.com/trigg/Discover) does over the websocket. Discord can change or restrict it at any time.
- **Real games, compositors and multi-monitor setups.** That includes Proton/Vulkan, picom with `unredir-if-possible`, and true exclusive-fullscreen modes.

**Known limits:**
- **Color emoji** in names show as `?`, because GNUstep's text system cannot draw color fonts.
- **Arabic and Hebrew names** are not shaped right to left, because GNUstep has no bidirectional text layout.
- **Wayland** is not supported. Games running in XWayland under a Wayland compositor are not covered.
- **With Rustcord**, voice data comes from Discord's web page through Rustcord's voice bridge. That page code reads Discord's internal stores, which Discord can rename at any time.

## License and credits

WMDiscord is released under the [GNU General Public License, version 2 only](LICENSE).
© 2026 Reedman27. It is a separate program from Rustcord (LGPL-3.0-or-later)
and is not linked into it.

- The StreamKit sign-in approach is from [Discover](https://github.com/trigg/Discover) by trigg (GPL-3.0). It is reimplemented here, and no code was copied.
- Discord is a trademark of Discord Inc. Avatars are downloaded from Discord's CDN at runtime and are not shipped.
