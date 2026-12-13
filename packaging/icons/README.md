# Rustcord icon

`rustcord.svg` is the source (same style as ReedBrowser's icon: rounded square, white line
drawing, light-blue accents). Everything else here is rendered from it and compiled into the
program (`crates/core/src/icon.rs`) or installed by `scripts/install.sh`. After editing the SVG:

```sh
cd packaging/icons
for s in 64 128 256; do rsvg-convert -w $s -h $s rustcord.svg -o rustcord-$s.png; done
for s in 16 22 24 32 48 64; do
    rsvg-convert -w $s -h $s rustcord.svg | magick png:- -depth 8 rgba:rustcord-$s.rgba
done
```
