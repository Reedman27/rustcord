# Overlay and panel

WMDiscord draws voice state in three places:

| Surface | What it is | Managed by Window Maker? |
|---|---|---|
| **Game overlay** | Avatar/name pills in a corner of the monitor the game is on | No: override-redirect, shaped, click-through |
| **Panel** | The roster window with a titlebar | Yes: a normal titled window, floating and on every workspace by default |
| **App icon** | The live icon in the dock or on the desktop | Yes: GNUstep's appicon window |

## When the game overlay shows

`WMDiscordOverlayMode` (or `--overlay=`) decides:

- `auto` (default): only while the focused window looks like a game *and* you are in a voice channel.
- `always`: whenever you are in a voice channel, over whatever is focused.
- `never`: off.

**Ctrl+Alt+I** (or `wmdiscord --toggle-overlay`) hides it for now without changing the mode. Press it again to bring it back.

### What counts as a game

The watcher looks at the focused toplevel's client window (`_NET_ACTIVE_WINDOW`, or input focus if
the window manager does not set it) and checks these rules in order. The first rule that matches
decides.

1. The class or instance matches **your** `WMDiscordGameClasses`. It is a game.
2. It matches **your** `WMDiscordIgnoreClasses` or the built-in ignore list. It is not a game.
   The built-in list covers browsers, video players, image and PDF viewers, screen lockers, OBS,
   Discord, Rustcord, Steam's own windows and WMDiscord itself.
3. It is an override-redirect window (menus, tooltips, lockers). It is not a game.
4. It matches a built-in game pattern: `steam_app_*`, `*.exe` (Wine/Proton), `gamescope`,
   `steam_proton`, `minecraft*` or `retroarch`. It is a game.
5. It is `_NET_WM_STATE_FULLSCREEN`, or it covers its whole monitor (borderless fullscreen). It is
   a game. Set `WMDiscordFullscreenIsGame NO` to turn this rule off.

Patterns are case-insensitive shell globs (`*`, `?`) matched against both parts of `WM_CLASS`.
To find a window's class, run `xprop WM_CLASS` and click the window.

```sh
defaults write WMDiscord WMDiscordGameClasses '("Factorio", "love")'
defaults write WMDiscord WMDiscordIgnoreClasses '("krita", "blender")'
```

The panel footer tells you what the watcher decided: *game detected* or *not a game (ignored)*.

### Staying on top

Window Maker stacks fullscreen windows above "keep on top" windows, so a normal floating window
cannot stay over a game. The overlay therefore bypasses the window manager (override-redirect).
The watcher raises it again whenever another window is stacked above it, at most every 50 ms.

It will **not** raise itself above a screen locker. A locker is an override-redirect window that
covers a whole monitor and has no `WM_STATE` client inside it. Window Maker's own frames are
override-redirect too, but they contain a client, so they are not mistaken for lockers.

The overlay has an empty X input region, so every click and scroll goes to the game. It never
takes keyboard focus, and it sets `_NET_WM_BYPASS_COMPOSITOR=2` so that compositors do not
unredirect the game because of it.

## Preferences

Set these with `defaults write WMDiscord <key> <value>` and restart WMDiscord. Most of them are
also in the app menu.

| Key | Default | Meaning |
|---|---|---|
| `WMDiscordOverlayMode` | `auto` | `auto`, `always` or `never` |
| `WMDiscordOverlayCorner` | `top-left` | `top-left`, `top-right`, `bottom-left`, `bottom-right` |
| `WMDiscordOverlayOnlySpeaking` | `NO` | List only people who are talking |
| `WMDiscordOverlayMaxRows` | `8` | Further people show as a `+N` pill |
| `WMDiscordGameClasses` | `()` | Extra game patterns; these beat every other rule |
| `WMDiscordIgnoreClasses` | `()` | Extra patterns that are never games |
| `WMDiscordFullscreenIsGame` | `YES` | Treat any fullscreen window as a game |
| `WMDiscordPanelVisible` | `YES` | Show the panel at startup |
| `WMDiscordPanelFloating` | `YES` | Panel stays above normal windows and on all workspaces |
| `WMDiscordClickThrough` | `NO` | Clicks pass through the panel's content |
| `WMDiscordHotkeyOverlay` | `ctrl+alt+i` | Hide or show the overlay |
| `WMDiscordHotkeyClickThrough` | `ctrl+alt+o` | Toggle click-through on the panel |
| `WMDiscordHotkeyPanel` | `ctrl+alt+p` | Hide or show the panel |
| `WMDiscordAuth` | `streamkit` | See [DISCORD-RPC.md](DISCORD-RPC.md) |
| `WMDiscordTransport` | `auto` | `auto`, `ipc` or `ws` |

Hotkeys are written as modifiers and a key joined with `+`. The modifiers are `ctrl`, `alt`,
`shift` and `super`, and the key is an X keysym name (`F9`, `grave`, `o`). An empty string turns
a hotkey off. If another program already grabs a key, WMDiscord logs it and carries on without
that hotkey.

`wmdiscord --reset` puts click-through, panel visibility and the panel position back to the
defaults.

## Text

Names are drawn with GNUstep's text system and Fontconfig fallback, so Latin, Greek, Cyrillic and
CJK names render when Noto fonts are installed (`scripts/check-fonts.sh`). Two limits:

- **Color emoji** render as `?`. GNUstep cannot draw color (CBDT/COLR) glyphs.
- **Right-to-left scripts** are not shaped or reordered. GNUstep has no bidi layout.

Names that do not fit are shortened with `…` on a whole character, so surrogate pairs are never
split.
