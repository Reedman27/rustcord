#!/bin/sh
# SPDX-License-Identifier: GPL-2.0-only
# Unit tests: no X server, Discord or network needed.
set -eu
cd "$(dirname "$0")/.."

command -v gnustep-config >/dev/null 2>&1 || {
    echo "gnustep-config is required to build the tests." >&2
    exit 1
}
mkdir -p obj
# GNUstep's own compiler flags select the runtime and Foundation headers.
# OBJC may be overridden to clang if GCC Objective-C is not installed.
OBJC=${OBJC:-gcc}
CC=${CC:-cc}
# shellcheck disable=SC2046
$OBJC $(gnustep-config --objc-flags) -std=gnu11 -w -ISources \
    Tests/test_voice_model.m Sources/Models/WMParticipant.m Sources/Models/WMVoiceModel.m \
    -o obj/test-voice-model $(gnustep-config --base-libs)
$CC -std=gnu11 -Wall -Wextra -o obj/test-game-detect Tests/test_game_detect.c Sources/Platform/WMGameDetect.c
# shellcheck disable=SC2046
$OBJC $(gnustep-config --objc-flags) -std=gnu11 -w -ISources \
    Tests/test_protocol.m Sources/Discord/WMRPCTransport.m Sources/Platform/WMX11Watcher.m \
    Sources/Platform/WMX11.m Sources/Platform/WMGameDetect.c \
    -o obj/test-protocol $(gnustep-config --gui-libs) -lX11 -lXext -lXrandr -pthread

./obj/test-voice-model
./obj/test-game-detect
./obj/test-protocol
