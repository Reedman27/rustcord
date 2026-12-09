# Architecture

```text
Discord desktop client
   │  websocket 127.0.0.1:6463…  or  discord-ipc-N
   ▼
WMRPCTransport (IPC / websocket framing)
   ▼
WMRPCClient  (worker thread: connect → READY → auth → subscribe → events)
   │   └── WMOAuthStore (StreamKit or OAuth2 exchange, 0600 token files) ── WMCurlRuntime
   │ events on the main thread
   ▼
WMAppDelegate ── WMVoiceModel ── WMParticipant
   │
   ├── WMPanelView        → panel window (titled, managed by Window Maker)
   ├── WMGameOverlayView  → overlay window (override-redirect, shaped, no input)
   ├── WMAppIconView      → [NSApp iconWindow] content (the dock icon)
   │        all three draw through WMDrawing and WMAvatarCache (CDN worker + disk cache)
   │
   └── WMX11Watcher  (thread with its own X connection)
          ├── focused window → WMGameDetect (pure C rules) → "game on monitor N"
          ├── keeps the overlay topmost (but under lockers)
          └── global hotkeys (XGrabKey)
```

## Threads

| Thread | Owns | Talks to the main thread with |
|---|---|---|
| Main (AppKit) | All windows, the voice model, preferences | n/a |
| RPC worker | One transport at a time | `performSelectorOnMainThread:` with copied dictionaries |
| X watcher | Its own `Display *` | `performSelectorOnMainThread:` only when something changes |
| Avatar worker | libcurl easy handles | Writes PNGs to disk, then notifies the main thread |

The watcher never touches AppKit objects. The main thread only gives it plain values: the
overlay's XID, the rules, and the hotkey specs.

## Why the overlay works this way

**Finding the real X window.** GNUstep creates an invisible 1×1 group-leader window, which has
the same title as the app. 0.3 searched for windows by title, found that leader, and set its
hints and input shape on the wrong window, so the overlay never behaved. 0.4 asks the backend
directly with `[GSCurrentServer() windowDevice:[window windowNumber]]`.

**Override-redirect.** EWMH says fullscreen windows stack above `_NET_WM_STATE_ABOVE` windows,
and Window Maker follows that. Only a window the WM does not manage can sit on top of a
fullscreen game, so the overlay is made override-redirect before it is first mapped. The cost
is that nothing else restacks it for us, so the watcher does. It checks the stacking order
(`XQueryTree`) whenever a `ConfigureNotify`/`MapNotify` arrives on the root window, and raises
the overlay when something is above it.

**Shape.** The bounding shape is a 1-bit mask of rounded pills and circles, so the game shows
between them even without a compositor. The input shape is empty, so the X server delivers
every pointer event to the window below.

**Locker rule.** A full-monitor override-redirect window *without* a `WM_STATE` client inside
it (xscreensaver, i3lock, xsecurelock and the like) is treated as a locker, and the overlay
will not raise above it. Window Maker's frames are override-redirect too, but they contain a
client.

**X errors.** Xlib has one process-wide error handler. `WMX11InstallErrorHandler` chains to
GNUstep's handler. It swallows errors only on connections that WMDiscord registered (the
watcher's display), and records them per thread so the caller can check
`WMX11TakeError()`. Windows that disappear mid-query are therefore not fatal.

## Panel and app icon

The panel is an ordinary titled, resizable `NSWindow`, so Window Maker draws its titlebar, and
miniaturize, shading and workspaces all work. "Floating" sets `_NET_WM_STATE_ABOVE` and
`_NET_WM_STATE_STICKY`. Closing it hides it. The app keeps running, and the dock icon or a
second launch brings it back.

The app icon is GNUstep's `iconWindow`, which Window Maker docks. `WMAppIconView` draws Window
Maker's own tile image and then the state on top: offline, connected, in voice, someone talking,
you muted, and the people count.

## Control

`main.m` writes `$XDG_RUNTIME_DIR/wmdiscord.pid`. `--toggle-overlay`, `--toggle-panel`,
`--reconnect` and `--quit` send `SIGUSR1`, `SIGUSR2`, `SIGHUP` and `SIGTERM`. A second plain
launch sends `SIGUSR2`. The signal handlers only set flags. A 0.25 s timer on the main thread
acts on them.

## Tests

| Suite | Covers |
|---|---|
| `Tests/test_voice_model.m` | Roster transitions, speaking, NSNull values, self flag, channel switches, avatar buckets |
| `Tests/test_game_detect.c` | Every rule and its precedence, monitor coverage, multi-monitor lookup |
| `Tests/test_protocol.m` | Websocket frames (all length encodings, truncation, RSV, size cap), hotkey parsing |
| `Tests/e2e/run.sh` | Xvfb + Window Maker + a stand-in Discord (`fake_discord.py`) + a fullscreen fake game: 11 checks |
