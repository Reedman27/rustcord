#!/bin/sh
# SPDX-License-Identifier: LGPL-3.0-or-later
# Build Rustcord and assemble a runnable directory in dist/rustcord.
#
# The cef crate downloads a matching CEF (Chromium) build the first time it compiles. We pin
# CEF_PATH so the download lands in a known place and can be found afterwards. Override
# CEF_PATH to reuse an existing download. First build needs network access and a few
# hundred MB of disk.
set -eu

cd "$(dirname "$0")/.."

export CEF_PATH="${CEF_PATH:-${XDG_CACHE_HOME:-$HOME/.cache}/rustcord/cef}"

cargo build --release -p rustcord

# The runtime files (libcef.so, .pak resources, ICU data, locales, GPU libraries) are the
# directory that holds libcef.so.
libcef=$(find "$CEF_PATH" -name libcef.so 2>/dev/null | head -n 1 || true)
if [ -z "$libcef" ]; then
    echo "error: libcef.so not found under $CEF_PATH after the build." >&2
    echo "       Set CEF_PATH to a CEF distribution directory (the one holding libcef.so)." >&2
    exit 1
fi
cef_dir=$(dirname "$libcef")

out=dist/rustcord
rm -rf "$out"
mkdir -p "$out"
cp target/release/rustcord "$out/"
# Everything CEF needs at run time sits next to the executable. Headers, CMake files and
# the wrapper sources from the distribution are not needed.
for f in "$cef_dir"/*; do
    case "$(basename "$f")" in
        include|cmake|libcef_dll|CMakeLists.txt|*.a) ;;
        *) cp -r "$f" "$out"/ ;;
    esac
done

# Equicord (the default client mod) ships with the build: its official userscript release,
# fetched and hash-recorded by `rustcord mods install`, then placed in $out/mods/equicord.
# RUSTCORD_BUNDLE_EQUICORD=0 skips it (offline builds); Rustcord then runs unmodded until
# `rustcord mods install equicord`.
if [ "${RUSTCORD_BUNDLE_EQUICORD:-1}" != 0 ]; then
    tmp=$(mktemp -d)
    if XDG_DATA_HOME="$tmp" XDG_CONFIG_HOME="$tmp/config" "$out/rustcord" mods install equicord; then
        mkdir -p "$out/mods"
        cp -r "$tmp/rustcord/mods/equicord" "$out/mods/"
        cat > "$out/mods/equicord/SOURCE.txt" <<'EOT'
Equicord userscript build, unmodified: https://github.com/Equicord/Equicord
Downloaded from its "latest" release by scripts/build.sh. Equicord is GPL-3.0-or-later;
its source and licence are at the address above. manifest.json records the SHA-256.
EOT
    else
        echo "warning: could not download Equicord; the build runs without a client mod" >&2
    fi
    rm -rf "$tmp"
fi

# Stylus (userstyle manager, GPL-3.0) ships with the build, unpacked and unmodified, and is
# loaded with --load-extension. Pinned to a release and its SHA-256: it is an extension with
# access to Discord pages, so an unexpected file is refused. To update, change both values
# (sha256sum of the new stylus-chrome-mv3-<version>-id.zip). RUSTCORD_BUNDLE_STYLUS=0 skips it.
STYLUS_VERSION=2.4.19
STYLUS_SHA256=5fa0e9ea2e499f8afb5da279d4be4c4bf0d6c4d484d8b3be3c7b4ff3341c534b
if [ "${RUSTCORD_BUNDLE_STYLUS:-1}" != 0 ]; then
    tmp=$(mktemp -d)
    url="https://github.com/openstyles/stylus/releases/download/v$STYLUS_VERSION/stylus-chrome-mv3-v$STYLUS_VERSION-id.zip"
    if curl -sSLf -o "$tmp/stylus.zip" "$url" \
        && echo "$STYLUS_SHA256  $tmp/stylus.zip" | sha256sum -c --quiet - \
        && mkdir -p "$out/extensions/stylus" \
        && unzip -q "$tmp/stylus.zip" -d "$out/extensions/stylus"; then
        cat > "$out/extensions/stylus/SOURCE.txt" <<EOT
Stylus $STYLUS_VERSION, unmodified: https://github.com/openstyles/stylus (GPL-3.0-only)
From $url
SHA-256 of the zip: $STYLUS_SHA256
EOT
        echo "bundled Stylus $STYLUS_VERSION"
    else
        rm -rf "$out/extensions/stylus"
        echo "warning: could not bundle Stylus (download or checksum failed); building without it" >&2
    fi
    rm -rf "$tmp"
fi

# chrome-sandbox only works when setuid root. Without it Chromium falls back to user
# namespaces if the kernel allows them; if neither works, set "sandbox": false in
# ~/.config/rustcord/settings.json.
if [ -f "$out/chrome-sandbox" ]; then
    echo "note: to use the setuid sandbox: sudo chown root:root $out/chrome-sandbox && sudo chmod 4755 $out/chrome-sandbox"
fi

echo "built: $out/rustcord"
