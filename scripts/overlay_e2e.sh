#!/bin/sh
# SPDX-License-Identifier: LGPL-3.0-or-later
# Game overlay on Rustcord, end to end, in a virtual X server with Window Maker:
#   stand-in Discord page (headless Chromium, Rustcord's page script)
#     -> Rustcord's voice bridge and discord-ipc socket (the real code, as an example binary)
#     -> WMDiscord (built from wmdiscord/) showing the channel as a game overlay.
# Needs: Xvfb, wmaker, python3 with playwright, cargo, a built wmdiscord/WMDiscord.app
# (`make -C wmdiscord`), and optionally ImageMagick `import` for a screenshot:
#   scripts/overlay_e2e.sh [screenshot.png]
set -eu
cd "$(dirname "$0")/.."
ROOT=$(pwd)
SHOT=${1:-}
WORK=$(mktemp -d)
DISPLAY=:96
export DISPLAY
PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null || true; done; rm -rf "$WORK"; }
trap cleanup EXIT INT TERM
fail() { echo "FAIL: $*"; echo "--- wmdiscord log"; tail -20 "$WORK/wmdiscord.log" 2>/dev/null; echo "--- bridge"; cat "$WORK/bridge.log" 2>/dev/null; exit 1; }
pass() { echo "ok - $*"; }
waitfor() { t=$1; shift; i=0; while ! "$@" >/dev/null 2>&1; do i=$((i + 1)); [ $i -gt $((t * 4)) ] && return 1; sleep 0.25; done; }

APP="$ROOT/wmdiscord/WMDiscord.app/WMDiscord"
[ -x "$APP" ] || { echo "build WMDiscord first: make -C wmdiscord"; exit 2; }
cc -O2 -o "$WORK/xprobe" wmdiscord/Tests/e2e/xprobe.c -lX11 -lXext
P="$WORK/xprobe"
cargo build -q -p rustcord-core --examples

Xvfb "$DISPLAY" -screen 0 1280x800x24 -nolisten tcp >"$WORK/xvfb.log" 2>&1 & PIDS="$PIDS $!"
waitfor 10 xdpyinfo || waitfor 10 "$P" top || { cat "$WORK/xvfb.log"; fail "Xvfb did not start"; }
mkdir -p "$WORK/home"
HOME="$WORK/home" wmaker >"$WORK/wmaker.log" 2>&1 & PIDS="$PIDS $!"
sleep 3

python3 scripts/verify_voice_bridge.py --hold 30 >"$WORK/bridge.log" 2>&1 & BRIDGE=$!; PIDS="$PIDS $BRIDGE"
waitfor 90 grep -q '^ipc-dir ' "$WORK/bridge.log" || fail "voice bridge did not come up"
RUN=$(sed -n 's/^ipc-dir //p' "$WORK/bridge.log")
pass "Rustcord's voice bridge is serving a stand-in Discord page"

# No real Discord here: point WMDiscord's websocket probe at a closed port.
HOME="$WORK/home" XDG_RUNTIME_DIR="$RUN" XDG_CONFIG_HOME="$WORK/home/.config" WMDISCORD_RPC_PORT=47390 \
    "$APP" --reset --overlay=always --corner=top-right >"$WORK/wmdiscord.log" 2>&1 & PIDS="$PIDS $!"

waitfor 20 grep -q "Rustcord voice bridge ready" "$WORK/wmdiscord.log" || fail "WMDiscord did not use Rustcord"
pass "WMDiscord found Rustcord's socket and used its voice bridge (no Discord sign-in)"
waitfor 10 grep -q "Voice channel 100 with 3 member" "$WORK/wmdiscord.log" || fail "no voice channel in WMDiscord"
pass "WMDiscord shows Rustcord's voice channel (3 people)"
OVERLAY=$(sed -n 's/.*panel \(0x[0-9a-f]*\), overlay \(0x[0-9a-f]*\).*/\2/p' "$WORK/wmdiscord.log")
waitfor 5 "$P" mapped "$OVERLAY" || fail "overlay not on screen"
"$P" override "$OVERLAY" || fail "overlay is not unmanaged"
pass "game overlay is on screen"
sleep 2
if [ -n "$SHOT" ] && command -v import >/dev/null 2>&1; then
    import -window root "$SHOT" && echo "screenshot: $SHOT"
fi

waitfor 60 grep -q "closing the page clears the channel" "$WORK/bridge.log" || fail "page never closed"
waitfor 10 sh -c "! '$P' mapped '$OVERLAY'" || fail "overlay still shown after leaving voice"
pass "leaving voice in Rustcord hides the overlay"
wait "$BRIDGE" || fail "voice bridge checks failed"
pass "voice bridge checks passed"
echo "PASS: overlay on Rustcord"
