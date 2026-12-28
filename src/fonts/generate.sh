#!/bin/sh
# Copyright (C) 2026 RayvenClaw
# SPDX-License-Identifier: GPL-3.0-only
# Rebuilds the fonts: sh src/fonts/generate.sh (needs bunx, or npx in its place)
set -e
cd "$(dirname "$0")"
tmp=$(mktemp -d)
# The last LVGL release that still ships these font files.
base=https://raw.githubusercontent.com/lvgl/lvgl/v9.4.0/scripts/built_in_font
curl -sfL -o "$tmp/text.ttf" $base/Montserrat-Medium.ttf
curl -sfL -o "$tmp/symbols.woff" "$base/FontAwesome5-Solid+Brands+Regular.woff"
symbols=61441,61448,61451,61452,61452,61453,61457,61459,61461,61465,61468,61473,61478,61479,61480,61502,61507,61512,61515,61516,61517,61521,61522,61523,61524,61543,61544,61550,61552,61553,61556,61559,61560,61561,61563,61587,61589,61636,61637,61639,61641,61664,61671,61674,61683,61724,61732,61787,61931,62016,62017,62018,62019,62020,62087,62099,62212,62189,62810,63426,63650
conv="bunx lv_font_conv@1.5.3 --format lvgl --lv-include lvgl.h"
for size in 14 20 28; do
  latin=0xA1-0x17F,0x2013,0x2014,0x2018-0x201E,0x2026,0x20AC
  [ $size = 28 ] && latin=0xA1-0xFF,0x2013,0x2014,0x2026,0x20AC
  $conv --size $size --bpp 4 --force-fast-kern-format -o text_$size.c \
    --font "$tmp/text.ttf" -r 0x20-0x7F,0x2022,$latin --font "$tmp/symbols.woff" -r $symbols
done
$conv --size 48 --bpp 2 -o big_48.c --font "$tmp/text.ttf" -r 0x20-0x7E,0xB0
# The OFL wants its notice to stay with the fonts.
for f in text_14.c text_20.c text_28.c big_48.c; do
  { echo "/* Made from the fonts in OFL.txt. SPDX-License-Identifier: OFL-1.1 */"; cat $f; } > "$tmp/f"
  cat "$tmp/f" > $f
done
rm -r "$tmp"
