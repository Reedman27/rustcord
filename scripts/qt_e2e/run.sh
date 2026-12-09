#!/bin/bash
# SPDX-FileCopyrightText: 2026 Reedman27
# SPDX-License-Identifier: LGPL-3.0-or-later
# End-to-end check of the Qt frontend in a virtual display, no Discord account or internet:
# discord.com is mapped to a local HTTPS stub that reports what it sees. Verifies that the
# real Equicord bundle runs at document start (plugins register), quick.css is applied, WebRTC
# exists, and a simulated game's Rich Presence reaches the page through the 127.0.0.1:1337 bridge.
# Also: a theme @import still loads with an accent colour set (hoisting), an online theme link loads
# through the CSP bypass, the theme stays last in the cascade, and user plugins run at document
# start (after the mod client) and document ready, isolated from each other.
# Needs: Xvfb, xdotool, xclock, dbus (dbus-daemon, dbus-monitor), openssl, python3, a built rustcord-qt. Usage: run.sh <Equicord.user.js> [binary]
set -u
BUNDLE=$(readlink -f "$1"); BIN=${2:-target/debug/rustcord-qt}; BIN=$(readlink -f "$BIN")
HERE=$(cd "$(dirname "$0")" && pwd); W=$(mktemp -d); cd "$W"
mkdir -p cfg/rustcord data run; chmod 700 run
openssl req -x509 -newkey rsa:2048 -nodes -keyout k.pem -out c.pem -days 2 -subj "/CN=discord.com" \
  -addext "subjectAltName=DNS:discord.com" 2>/dev/null
cat > cfg/rustcord/settings.json <<JSON
{"sandbox":false,"tray":false,"mod_client":"equicord","mod_script":"$BUNDLE",
 "extra_switches":["host-resolver-rules=MAP discord.com 127.0.0.1:8443, MAP themes.test 127.0.0.1:8443","ignore-certificate-errors","disable-gpu","no-proxy-server"],
 "notifications":{"mode":"allow","servers":["allowed guild"],"dms":false},
 "accent_color":"#123456","themes":["hoist"],"online_themes":["https://themes.test/online.css"],
 "plugins":["early","broken","hello"]}
JSON
mkdir -p cfg/rustcord/themes cfg/rustcord/plugins
# @import after the accent rule: browsers drop it unless Rustcord hoists it (the bug this guards).
printf '/** @name Hoist */\n@import url(https://themes.test/imp.css);\n#a{color:rgb(0,128,0)}\n' > cfg/rustcord/themes/hoist.css
printf '/**\n * @name Early\n * @run-at document-start\n */\nwindow.__rcEarly=typeof window.Vencord;\n' > cfg/rustcord/plugins/early.js
printf 'throw new Error("broken plugin");\n' > cfg/rustcord/plugins/broken.js
printf '/** @name Hello */\ndocument.body.dataset.rcPlugin="ready"; window.__rcAfterBroken=1;\n' > cfg/rustcord/plugins/hello.js
echo 'body{outline:7px solid rgb(1,2,3)!important}' > cfg/rustcord/quick.css
cp "$HERE/server.py" "$HERE/game.py" .
dbus-daemon --session --nofork --address=unix:path=$W/bus >/dev/null 2>&1 & DB=$!
export DBUS_SESSION_BUS_ADDRESS=unix:path=$W/bus
sleep 1
dbus-monitor "interface='org.freedesktop.Notifications'" "interface='com.canonical.Unity.LauncherEntry'" > dbus.log 2>&1 & DM=$!
Xvfb :77 -screen 0 1280x800x24 >/dev/null 2>&1 & XV=$!
python3 server.py > server.log 2>&1 & SV=$!
sleep 2
DISPLAY=:77 XDG_CONFIG_HOME=$W/cfg XDG_DATA_HOME=$W/data XDG_RUNTIME_DIR=$W/run QT_QPA_PLATFORM=xcb "$BIN" > app.log 2>&1 & APP=$!
# Move focus to another window (no window manager here) so the app counts as unfocused.
DISPLAY=:77 xclock >/dev/null 2>&1 & XC=$!
sleep 4
DISPLAY=:77 xdotool windowfocus "$(DISPLAY=:77 xdotool search --onlyvisible --class xclock | head -1)" 2>/dev/null
sleep 7
XDG_RUNTIME_DIR=$W/run python3 game.py 4; sleep 2
kill $XC $APP $SV $XV $DM $DB 2>/dev/null; pkill QtWebEngineProc 2>/dev/null
cat server.log; grep -hE 'Alice|Bob|Carol|count' dbus.log | head -8
ok=1
grep -q '"plugins": [1-9][0-9][0-9]' server.log || ok=0
grep -q '7px rgb(1, 2, 3)' server.log || ok=0
grep -q 'Playing test game' server.log || ok=0
grep -q 'Alice (#general' dbus.log || ok=0   # allowed server notified over D-Bus
grep -q 'Bob (#random' dbus.log && ok=0       # blocked server suppressed
grep -q 'Carol' dbus.log && ok=0              # DM suppressed (dms=false)
grep -q 'int64 1' dbus.log || ok=0            # launcher badge count = 1
grep '"extcss"' server.log | tail -1 | grep -q '9px' || ok=0   # CSP bypass: external stylesheet loaded
T=$(grep '"k": "theme"' server.log | tail -1)
echo "$T" | grep -q '"imported": "5px"' || ok=0        # theme @import honoured despite the accent rule
echo "$T" | grep -q '"online": "6px"' || ok=0          # online theme link loaded through the CSP bypass
echo "$T" | grep -q '"last": true' || ok=0             # theme stays last in the cascade
echo "$T" | grep -q 'rgb(0, 128, 0)' || ok=0           # ... so a later Discord stylesheet does not win
echo "$T" | grep -q '"accent": "#123456"' || ok=0
P=$(grep '"k": "plugins"' server.log | tail -1)
echo "$P" | grep -q '"early": "object"' || ok=0        # document-start plugin ran after Equicord, before the page
echo "$P" | grep -q '"ready": "ready"' || ok=0         # document-ready plugin ran
echo "$P" | grep -q '"broken_isolated": true' || ok=0  # a throwing plugin did not stop the next one
if [ $ok = 1 ]; then echo "PASS"; else echo "FAIL (see $W/app.log)"; exit 1; fi
