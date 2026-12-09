#!/bin/sh
# SPDX-License-Identifier: GPL-2.0-only
# Build and install WMDiscord for the current user:
#   ~/GNUstep/Applications/WMDiscord.app   (GNUstep user domain; `openapp WMDiscord` works)
#   ~/.local/bin/wmdiscord                  (wrapper, takes the same options)
#   ~/.local/share/applications/wmdiscord.desktop
# Options:
#   --autostart   also start it with Window Maker (~/GNUstep/Library/WindowMaker/autostart)
#   --uninstall   remove all of the above
set -eu
cd "$(dirname "$0")/.."

APPS="$HOME/GNUstep/Applications"
BIN="$HOME/.local/bin"
DESKTOP="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
AUTOSTART="$HOME/GNUstep/Library/WindowMaker/autostart"
MARK="# WMDiscord voice overlay"

if [ "${1:-}" = "--uninstall" ]; then
    rm -rf "$APPS/WMDiscord.app" "$BIN/wmdiscord" "$DESKTOP/wmdiscord.desktop"
    if [ -f "$AUTOSTART" ]; then
        grep -v -e "$MARK" -e 'wmdiscord" --hide-panel &$' "$AUTOSTART" > "$AUTOSTART.tmp" || true
        mv "$AUTOSTART.tmp" "$AUTOSTART"
    fi
    echo "WMDiscord removed. Saved sign-in: ${XDG_CONFIG_HOME:-$HOME/.config}/wmdiscord (delete it to forget Discord)."
    exit 0
fi

if [ -z "${GNUSTEP_MAKEFILES:-}" ]; then
    GNUSTEP_MAKEFILES=$(gnustep-config --variable=GNUSTEP_MAKEFILES 2>/dev/null || true)
    export GNUSTEP_MAKEFILES
fi
[ -n "$GNUSTEP_MAKEFILES" ] || { echo "GNUstep Make not found; run scripts/dev-check.sh" >&2; exit 1; }
MAKE_BIN=$(command -v gmake 2>/dev/null || command -v make)
"$MAKE_BIN" -s
mkdir -p "$APPS" "$BIN" "$DESKTOP"
rm -rf "$APPS/WMDiscord.app"
cp -R WMDiscord.app "$APPS/"

cat > "$BIN/wmdiscord" <<WRAP
#!/bin/sh
exec "$APPS/WMDiscord.app/WMDiscord" "\$@"
WRAP
chmod 755 "$BIN/wmdiscord"
sed "s|^Exec=.*|Exec=$BIN/wmdiscord|" packaging/wmdiscord.desktop > "$DESKTOP/wmdiscord.desktop"

if [ "${1:-}" = "--autostart" ]; then
    mkdir -p "$(dirname "$AUTOSTART")"
    [ -f "$AUTOSTART" ] || printf '#!/bin/sh\n' > "$AUTOSTART"
    if ! grep -q "$MARK" "$AUTOSTART"; then
        printf '%s\n"%s" --hide-panel &\n' "$MARK" "$BIN/wmdiscord" >> "$AUTOSTART"
    fi
    chmod +x "$AUTOSTART"
    echo "Added to $AUTOSTART"
fi

echo "Installed WMDiscord to $APPS/WMDiscord.app"
echo "Run: wmdiscord   (make sure $BIN is in PATH)   or: openapp WMDiscord"
echo "Window Maker: drag its app icon into the dock to keep it. Menu and key bindings: docs/WINDOWMAKER.md"
