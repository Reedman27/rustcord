#!/bin/sh
# SPDX-License-Identifier: LGPL-3.0-or-later
# Install the CEF build (dist/rustcord, made by ./scripts/build.sh) under a prefix, with its
# desktop entry and icon, so Rustcord starts the same way from a terminal, an application menu
# (Window Maker's xdgmenumaker menu, GNOME, KDE, ...) or the dock.
#
# Usage: ./scripts/install.sh [PREFIX]          default PREFIX is ~/.local
#        ./scripts/install.sh --uninstall [PREFIX]
#
# Layout: PREFIX/lib/rustcord/        the CEF runtime directory (binary, libcef.so, resources)
#         PREFIX/bin/rustcord         symlink to it (libcef.so is found through $ORIGIN)
#         PREFIX/share/applications/rustcord.desktop
#         PREFIX/share/icons/hicolor/{64x64,128x128,256x256}/apps/rustcord.png, scalable/apps/rustcord.svg
# Your settings (~/.config/rustcord) and login (~/.local/share/rustcord) are never touched.
set -eu
cd "$(dirname "$0")/.."

uninstall=0
if [ "${1:-}" = "--uninstall" ]; then
    uninstall=1
    shift
fi
PREFIX=${1:-$HOME/.local}
case "$PREFIX" in
    *[[:space:]]*) echo "error: PREFIX must not contain spaces (desktop entry Exec)" >&2; exit 1 ;;
esac

lib="$PREFIX/lib/rustcord"
apps="$PREFIX/share/applications"
hicolor="$PREFIX/share/icons/hicolor"
icons="$hicolor/64x64/apps/rustcord.png $hicolor/128x128/apps/rustcord.png $hicolor/256x256/apps/rustcord.png $hicolor/scalable/apps/rustcord.svg"

refresh() {
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$apps" 2>/dev/null || true
    command -v gtk-update-icon-cache >/dev/null 2>&1 && \
        gtk-update-icon-cache -q -t "$PREFIX/share/icons/hicolor" 2>/dev/null || true
}

if [ "$uninstall" = 1 ]; then
    # Only the files this script installs.
    [ -L "$PREFIX/bin/rustcord" ] && rm -f "$PREFIX/bin/rustcord"
    [ -f "$lib/rustcord" ] && rm -rf "$lib"
    # shellcheck disable=SC2086 # $icons is a space-separated list without spaces in paths
    rm -f "$apps/rustcord.desktop" $icons
    refresh
    echo "removed Rustcord from $PREFIX (settings and login data kept)"
    exit 0
fi

if [ ! -x dist/rustcord/rustcord ] || [ ! -f dist/rustcord/libcef.so ]; then
    echo "error: dist/rustcord is missing; run ./scripts/build.sh first" >&2
    exit 1
fi

# Copy to a new directory, then swap, so a failed copy never leaves a half-installed app.
mkdir -p "$PREFIX/lib"
rm -rf "$lib.new"
cp -R dist/rustcord "$lib.new"
rm -rf "$lib"
mv "$lib.new" "$lib"

mkdir -p "$PREFIX/bin" "$apps"
ln -sf "$lib/rustcord" "$PREFIX/bin/rustcord"
# Absolute Exec: menus started by the window manager often do not have PREFIX/bin in PATH.
sed "s|^Exec=rustcord|Exec=$PREFIX/bin/rustcord|" packaging/rustcord.desktop > "$apps/rustcord.desktop"
chmod 644 "$apps/rustcord.desktop"
for s in 64 128 256; do
    install -D -m 644 "packaging/icons/rustcord-$s.png" "$hicolor/${s}x$s/apps/rustcord.png"
done
install -D -m 644 packaging/icons/rustcord.svg "$hicolor/scalable/apps/rustcord.svg"
refresh

# Window Maker: dock and app icon for windows of class rustcord.Rustcord. Only added when there
# is no entry yet, so an icon you chose yourself is never replaced.
wm_icon=""
if command -v wdread >/dev/null 2>&1 && command -v wdwrite >/dev/null 2>&1 \
    && [ -d "${GNUSTEP_USER_ROOT:-$HOME/GNUstep}/Defaults" ] \
    && [ -z "$(wdread WMWindowAttributes rustcord.Rustcord 2>/dev/null)" ]; then
    wdwrite WMWindowAttributes rustcord.Rustcord "{Icon = \"$hicolor/256x256/apps/rustcord.png\";}" \
        && wm_icon="  Window Maker: icon set for rustcord.Rustcord (WMWindowAttributes)"
fi

echo "installed to $PREFIX"
[ -n "$wm_icon" ] && echo "$wm_icon"
case ":$PATH:" in
    *":$PREFIX/bin:"*) echo "  run:      rustcord" ;;
    *) echo "  run:      $PREFIX/bin/rustcord          (add $PREFIX/bin to PATH to type just 'rustcord')" ;;
esac
echo "  settings: $PREFIX/bin/rustcord --settings, the gear button, Ctrl+, or the tray menu"
echo "  discord:// links: xdg-mime default rustcord.desktop x-scheme-handler/discord"
if [ -f "$lib/chrome-sandbox" ]; then
    echo "  note: for the setuid sandbox: sudo chown root:root $lib/chrome-sandbox && sudo chmod 4755 $lib/chrome-sandbox"
fi
