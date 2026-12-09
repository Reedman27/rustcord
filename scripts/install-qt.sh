#!/bin/sh
# SPDX-FileCopyrightText: 2026 Reedman27
# SPDX-License-Identifier: LGPL-3.0-or-later
# Build and install the Qt frontend (for musl systems such as Chimera Linux) under a prefix.
# Usage: ./scripts/install-qt.sh [PREFIX]    default PREFIX is ~/.local
set -eu
cd "$(dirname "$0")/.."
PREFIX=${1:-$HOME/.local}

cargo build --release -p rustcord-qt
# POSIX only (no `install -D`, which BSD userlands such as Chimera's may lack).
put() { mkdir -p "$(dirname "$3")" && install -m "$1" "$2" "$3"; }
put 755 target/release/rustcord-qt "$PREFIX/bin/rustcord-qt"
put 644 packaging/rustcord-qt.desktop "$PREFIX/share/applications/rustcord-qt.desktop"
# License texts travel with the binary: Rustcord's (LGPL-3.0-or-later, which incorporates the
# GPL-3.0 text) and those of the Rust crates compiled into it.
python3 scripts/third_party_licenses.py rustcord-qt target/release/THIRD_PARTY_LICENSES.txt
for f in COPYING COPYING.LESSER target/release/THIRD_PARTY_LICENSES.txt; do
    put 644 "$f" "$PREFIX/share/licenses/rustcord/$(basename "$f")"
done
put 644 packaging/icons/rustcord-256.png "$PREFIX/share/icons/hicolor/256x256/apps/rustcord.png"

echo "installed to $PREFIX (make sure $PREFIX/bin is in PATH)"
echo "discord:// links: xdg-mime default rustcord-qt.desktop x-scheme-handler/discord"
