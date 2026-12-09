# Building

## Dependencies

- GCC with Objective-C (`gcc-objc`), or clang with a GNUstep runtime
- GNUstep Make, Base, GUI and Back (the X11 backend)
- libX11, libXext (Shape), libXrandr (1.5 or newer, for monitors)
- libcurl
- Fontconfig and Noto fonts, recommended so that non-Latin names render

**Arch / EndeavourOS**

```sh
sudo pacman -S --needed base-devel gcc-objc libx11 libxext libxrandr curl fontconfig noto-fonts noto-fonts-cjk
yay -S --needed gnustep-make gnustep-base gnustep-gui gnustep-back
```

**Debian / Ubuntu**

```sh
sudo apt install gnustep-devel gobjc libx11-dev libxext-dev libxrandr-dev libcurl4-openssl-dev fonts-noto-core fonts-noto-cjk
```

`./scripts/dev-check.sh` tells you what is missing.

## Build and run

```sh
. "$(gnustep-config --variable=GNUSTEP_MAKEFILES)/GNUstep.sh"   # if your shell doesn't already
make
./WMDiscord.app/WMDiscord --demo
```

`make clean` removes `obj/` and `WMDiscord.app/`.

## Test

```sh
./scripts/test.sh          # or: make check
```

These are unit tests. They need no X server, Discord or network.

The end-to-end test needs `Xvfb`, `wmaker`, `xdotool` and Python 3. It starts its own virtual
display (`:97`), so it does not touch your session:

```sh
Tests/e2e/run.sh                      # prints ok/FAIL for each check
Tests/e2e/run.sh docs/screenshots     # also saves the README screenshots
```

## Install

```sh
./scripts/install.sh               # ~/GNUstep/Applications/WMDiscord.app, ~/.local/bin/wmdiscord, .desktop entry
./scripts/install.sh --autostart   # also adds it to ~/GNUstep/Library/WindowMaker/autostart
./scripts/install.sh --uninstall
```

See [WINDOWMAKER.md](WINDOWMAKER.md) for docking it, menus and key bindings.

## Debugging

- `scripts/inspect-window.sh` prints the X properties, shape and stacking of the panel and
  overlay windows.
- WMDiscord logs to stderr. The line `X11 windows: panel 0x…, overlay 0x…` gives you the XIDs
  for `xprop -id` and `xwininfo -id`.
- `scripts/check-fonts.sh` shows which fonts cover which scripts.
