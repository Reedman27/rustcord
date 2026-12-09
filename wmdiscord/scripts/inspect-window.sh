#!/bin/sh
# SPDX-License-Identifier: GPL-2.0-only
set -eu
printf '%s\n' '=== X session ==='
printf 'DISPLAY=%s\n' "${DISPLAY:-<unset>}"
printf 'XDG_SESSION_TYPE=%s\n' "${XDG_SESSION_TYPE:-<unset>}"
printf '\n%s\n' '=== WMDiscord processes ==='
pgrep -af 'WMDiscord.app/WMDiscord|WMDiscord --' || true
printf '\n%s\n' '=== Window ids from the log (panel / overlay) ==='
echo 'WMDiscord logs "X11 windows: panel 0x..., overlay 0x..." at startup.'
printf '\n%s\n' '=== WMDiscord X11 windows ==='
if command -v xwininfo >/dev/null 2>&1; then
    xwininfo -root -tree | grep -i -A3 -B2 'WMDiscord' || true
    printf '\n%s\n' '=== Overlay window ==='
    OVERLAY=$(xwininfo -root -tree | sed -n 's/^ *\(0x[0-9a-f]*\) "WMDiscord Overlay".*/\1/p' | head -n 1)
    if [ -n "$OVERLAY" ]; then xwininfo -id "$OVERLAY" | grep -E 'Map State|Override|geometry'; xwininfo -id "$OVERLAY" -shape | grep -i -A1 shape || true; fi
else
    echo 'xwininfo missing; install xorg-xwininfo.'
fi
printf '\n%s\n' '=== Root stacking list ==='
if command -v xprop >/dev/null 2>&1; then
    xprop -root _NET_CLIENT_LIST_STACKING 2>/dev/null || true
else
    echo 'xprop missing; install xorg-xprop.'
fi
