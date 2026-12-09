# Contributing to WMDiscord

Thanks for helping! WMDiscord lives in the Rustcord repository but is a separate program under
**GPL-2.0-only**, so contributions to it are accepted under that license.

## Before you open a pull request

```sh
cd wmdiscord
make                 # must build without warnings
./scripts/test.sh    # unit tests
Tests/e2e/run.sh     # if you touched windows, X11, the overlay or RPC (needs Xvfb, wmaker, xdotool)
```

- Keep the code GNUstep-compatible: manual retain/release, no ARC, no blocks, and only AppKit
  APIs that GNUstep GUI implements.
- Nothing on a worker thread may touch AppKit. Hand data to the main thread.
- Game-detection rules belong in `WMGameDetect.c` (pure C) with a test in
  `Tests/test_game_detect.c`.
- New RPC behavior needs a case in `Tests/e2e/fake_discord.py`.
- Update the docs and `docs/CHANGELOG.md` when behavior changes.

## Good bug reports

- Your distro, `gnustep-config --variable=GNUSTEP_BASE_VERSION` if it is available, the
  Window Maker version, and whether a compositor is running.
- WMDiscord's stderr output.
- For overlay problems: `scripts/inspect-window.sh` while the problem is on screen, plus
  `xprop WM_CLASS _NET_WM_STATE` of the game window.

Never paste your `token*.json` files or Discord tokens into an issue.
