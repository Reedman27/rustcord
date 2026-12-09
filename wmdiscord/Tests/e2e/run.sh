#!/bin/sh
# SPDX-License-Identifier: GPL-2.0-only
# End-to-end test in a private X server running Window Maker:
#   fake Discord (websocket + IPC + a Rustcord-style decoy) -> WMDiscord ->
#   panel, app icon, and the game overlay over a fake fullscreen game.
# Needs: Xvfb, wmaker, xdotool, ImageMagick `import` (optional, screenshots),
# a C compiler with X11/Xext headers, python3.  Run from anywhere:
#   Tests/e2e/run.sh [screenshot-dir]
set -eu
cd "$(dirname "$0")/../.."
ROOT=$(pwd)
SHOTS=${1:-}
WORK=$(mktemp -d "${TMPDIR:-/tmp}/wmdiscord-e2e.XXXXXX")
DISPLAY_NUM=${E2E_DISPLAY:-97}
export DISPLAY=":$DISPLAY_NUM"
PIDS=""
cleanup() {
    for p in $PIDS; do kill "$p" 2>/dev/null || true; done
    sleep 0.5
    rm -rf "$WORK"
}
trap cleanup EXIT INT TERM
fail() { echo "FAIL: $*" >&2; echo "--- WMDiscord log:" >&2; tail -40 "$WORK/wmdiscord.log" >&2 || true; exit 1; }
pass() { echo "ok - $*"; }
waitfor() { # waitfor SECONDS command...
    t=$1; shift
    while [ "$t" -gt 0 ]; do "$@" >/dev/null 2>&1 && return 0; sleep 1; t=$((t - 1)); done
    return 1
}
shot() { [ -n "$SHOTS" ] && command -v import >/dev/null 2>&1 && import -window root "$SHOTS/$1" || true; }

[ -x WMDiscord.app/WMDiscord ] || fail "build first: make"
cc -O2 -o "$WORK/fakegame" Tests/e2e/fakegame.c -lX11
cc -O2 -o "$WORK/xprobe" Tests/e2e/xprobe.c -lX11 -lXext
P="$WORK/xprobe"

mkdir -p "$WORK/home" "$WORK/run" "$WORK/config"
chmod 700 "$WORK/run"
export HOME="$WORK/home" XDG_RUNTIME_DIR="$WORK/run" XDG_CONFIG_HOME="$WORK/config"

Xvfb "$DISPLAY" -screen 0 1280x800x24 -nolisten tcp >"$WORK/xvfb.log" 2>&1 & PIDS="$PIDS $!"
waitfor 10 xdpyinfo || waitfor 10 "$P" top || fail "Xvfb did not start"
wmaker >"$WORK/wmaker.log" 2>&1 & PIDS="$PIDS $!"
sleep 3

python3 -I Tests/e2e/fake_discord.py --ws-port 47463 --ipc "$WORK/run/discord-ipc-0" \
    --token-port 47480 --log "$WORK/fake.log" >"$WORK/fake.out" 2>&1 & PIDS="$PIDS $!"
sleep 1

WMDISCORD_RPC_PORT=47463 WMDISCORD_STREAMKIT_TOKEN_URL=http://127.0.0.1:47480/overlay/token \
    ./WMDiscord.app/WMDiscord --reset >"$WORK/wmdiscord.log" 2>&1 & APP=$!; PIDS="$PIDS $APP"

waitfor 15 grep -q "Voice channel 555 with 4 member" "$WORK/wmdiscord.log" || fail "never got the voice channel"
grep -q "Skipping websocket 127.0.0.1:47463: that is Rustcord" "$WORK/wmdiscord.log" || fail "Rustcord decoy not skipped"
pass "skipped the Rustcord-style decoy, signed in through StreamKit, got the voice channel"
grep -q '"token_exchange": {"code": "fake-auth-code"}' "$WORK/fake.log" || fail "no StreamKit token exchange"
[ "$(stat -c %a "$WORK/config/wmdiscord/token-streamkit.json")" = 600 ] || fail "token file is not 0600"
pass "token exchanged and stored with mode 0600"

PANEL=$(sed -n 's/.*panel \(0x[0-9a-f]*\), overlay \(0x[0-9a-f]*\).*/\1/p' "$WORK/wmdiscord.log")
OVERLAY=$(sed -n 's/.*panel \(0x[0-9a-f]*\), overlay \(0x[0-9a-f]*\).*/\2/p' "$WORK/wmdiscord.log")
[ -n "$PANEL" ] && [ -n "$OVERLAY" ] || fail "no window ids in the log"
"$P" mapped "$PANEL" || fail "panel not visible"
"$P" override "$OVERLAY" || fail "overlay is not override-redirect"
pass "panel visible; overlay window is unmanaged (override-redirect)"
sleep 3 # let the scripted voice events arrive
"$P" mapped "$OVERLAY" && fail "overlay shown without a game"
pass "no game focused: overlay hidden"
shot desktop-panel.png

"$WORK/fakegame" steam_app_440 >"$WORK/game.log" 2>&1 & GAME=$!; PIDS="$PIDS $GAME"
waitfor 8 "$P" mapped "$OVERLAY" || fail "overlay did not appear over the game"
pass "fullscreen steam_app_440 focused: overlay appeared automatically"
sleep 2.5 # the fake game re-raises itself every second
[ "$("$P" top)" = "$OVERLAY" ] || fail "overlay is not the topmost window (top is $("$P" top))"
pass "overlay stays above the fullscreen game while the game keeps raising itself"
"$P" input-empty "$OVERLAY" >/dev/null || fail "overlay input region is not empty"
GEOM=$(xwininfo -id "$OVERLAY" 2>/dev/null | sed -n 's/.*-geometry [0-9]*x[0-9]*+\([0-9]*\)+\([0-9]*\).*/\1 \2/p')
set -- $GEOM
xdotool mousemove $(( $1 + 12 )) $(( $2 + 14 )) click 1
waitfor 4 grep -q "^CLICK" "$WORK/game.log" || fail "click on the overlay did not reach the game"
pass "clicks on the overlay go through to the game"
shot in-game-overlay.png

"$WORK/fakegame" i3lock locker >/dev/null 2>&1 & LOCK=$!; PIDS="$PIDS $LOCK"
sleep 2.5
[ "$("$P" top)" != "$OVERLAY" ] || fail "overlay was raised above a screen locker"
pass "overlay never covers an unmanaged fullscreen screen locker"
kill "$LOCK"; kill "$GAME"
waitfor 6 sh -c "! '$P' mapped $OVERLAY" || fail "overlay still shown after the game quit"
pass "game quit: overlay hidden again"

./WMDiscord.app/WMDiscord --toggle-panel
waitfor 4 sh -c "! '$P' mapped $PANEL" || fail "--toggle-panel did not hide the panel"
./WMDiscord.app/WMDiscord --toggle-panel
waitfor 4 "$P" mapped "$PANEL" || fail "--toggle-panel did not show the panel"
pass "--toggle-panel hides and shows the panel of the running instance"

./WMDiscord.app/WMDiscord --overlay=always >/dev/null 2>&1 || true # second launch: toggles panel, exits
./WMDiscord.app/WMDiscord --quit
waitfor 6 sh -c "! kill -0 $APP" || fail "--quit did not stop WMDiscord"
[ ! -e "$WORK/run/wmdiscord.pid" ] || fail "pid file left behind"
pass "--quit stops it and removes the pid file"
echo "PASS: end-to-end"
