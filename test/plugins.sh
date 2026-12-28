#!/bin/sh
# Copyright (C) 2026 RayvenClaw
# SPDX-License-Identifier: GPL-3.0-only
# Tests plugins/*.lua on this computer, with the Lua that `pio run` downloaded for the firmware.
set -e
cd "$(dirname "$0")/.."
src=.pio/libdeps/cyd/Esp32Lua/src/lua
bin=.pio/build/lua-host
if [ ! -x $bin ]; then
  mkdir -p .pio/build
  gcc -O1 -DLUA_32BITS=1 -DLUA_USE_POSIX -o $bin $(ls $src/*.c | grep -v luac.c) -lm
fi
TZ=UTC exec $bin test/plugins.lua
