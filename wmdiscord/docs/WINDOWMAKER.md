# Using WMDiscord with Window Maker

## Dock it

Start WMDiscord once (`wmdiscord`) and drag its icon (the headset on Window Maker's tile) into the dock or
the clip. Then right-click the docked icon → *Settings…* and tick **Start when Window Maker is
started**. Or use autostart:

```sh
./scripts/install.sh --autostart
```

That adds this line to `~/GNUstep/Library/WindowMaker/autostart`:

```sh
/home/you/.local/bin/wmdiscord --hide-panel &
```

`--hide-panel` starts with only the dock icon and the overlay. Click the dock icon (or launch it
again) to open the panel.

## What the dock icon shows

| Look | Meaning |
|---|---|
| Dark grey disc, grey headset | Not connected to Discord |
| Slate disc | Connected, not in a voice channel |
| Blue disc and a number (bottom right) | In voice. The number is how many people are in the channel. |
| Green ring around the disc | Someone is talking |
| Red slash | You are muted or deafened |
| Orange disc | Needs attention: approve the connection in Discord, or reconnect |
| Small green square, top left | The game overlay is on screen |

## Root menu entries

Add a submenu with WPrefs (Menu → *Add a command*), or edit `~/GNUstep/Defaults/WMRootMenu`:

```
("Discord",
  ("Show/Hide Overlay", SHEXEC, "wmdiscord --toggle-overlay"),
  ("Show/Hide Panel",   SHEXEC, "wmdiscord --toggle-panel"),
  ("Reconnect",         SHEXEC, "wmdiscord --reconnect"),
  ("Quit WMDiscord",    SHEXEC, "wmdiscord --quit")
)
```

Each of these exits immediately and does nothing if WMDiscord is not running.

## Key bindings

The built-in hotkeys are **Ctrl+Alt+I** (overlay), **Ctrl+Alt+O** (panel click-through) and
**Ctrl+Alt+P** (panel). To change them:

```sh
defaults write WMDiscord WMDiscordHotkeyOverlay "super+grave"
defaults write WMDiscord WMDiscordHotkeyPanel ""     # off
```

You can also bind keys to the menu entries above in WPrefs → *Keyboard Shortcuts* (root menu
items accept a shortcut), and leave WMDiscord's own hotkeys off.

## The panel

The panel is a normal Window Maker window. It has a titlebar, and you can drag, shade,
miniaturize and resize it. By default it floats above other windows and is on every workspace.
Untick *Panel → Float Above Windows* in the app menu to make it an ordinary window. Its position
is saved.

With **click-through** on (Ctrl+Alt+O), the panel's content ignores the mouse, but the titlebar
still works, so you can move it out of the way.

## Preferences

All preferences live in the `WMDiscord` defaults domain:

```sh
defaults read WMDiscord
defaults write WMDiscord WMDiscordOverlayCorner top-right
defaults delete WMDiscord WMDiscordOverlayCorner     # back to default
```

The full list is in [OVERLAY.md](OVERLAY.md#preferences).

## Troubleshooting

- **Nothing shows over my game.** Check the panel footer while the game has focus. If it says
  *not a game*, add the game's class
  (`xprop WM_CLASS`) to `WMDiscordGameClasses`. If the footer is empty, you are not in a voice
  channel. `--overlay=always` is a quick test.
- **The overlay covers something it shouldn't.** Add that program's class to
  `WMDiscordIgnoreClasses`.
- **"Waiting for approval".** Switch to Discord and click Authorize. If you cancelled, use
  *Discord → Reconnect*.
- **A hotkey does nothing.** Another program grabbed it first. WMDiscord's log says
  which one failed. Pick another key.
