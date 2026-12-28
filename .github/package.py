#!/usr/bin/env python3
# Copyright (C) 2026 RayvenClaw
# SPDX-License-Identifier: GPL-3.0-only
"""Puts the files of a release into dist/: python3 .github/package.py, after `pio run`.

The GPL wants the source next to the binaries, so the archive also holds the libraries that PlatformIO downloaded.
"""
import hashlib
import re
import shutil
import subprocess
import tarfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BUILD, LIBS, DIST = ROOT / ".pio/build/cyd", ROOT / ".pio/libdeps/cyd", ROOT / "dist"
PACKAGES = Path.home() / ".platformio/packages"
VERSION = re.search(r'CYDM_VERSION=\\"([^"\\]+)', (ROOT / "platformio.ini").read_text())[1]
# Not compiled into the firmware, and most of the size of LVGL.
UNUSED = {"lvgl/demos", "lvgl/examples", "lvgl/docs", "LovyanGFX/examples", "LovyanGFX/examples_for_PC"}

shutil.rmtree(DIST, ignore_errors=True)
DIST.mkdir()
for f in (BUILD / "firmware.bin", ROOT / "LICENSE", ROOT / "LICENSE-EXCEPTION", ROOT / "THIRD-PARTY.txt"):
    shutil.copy(f, DIST)

# Through PlatformIO, whose Python has the modules that esptool needs. The addresses are those of `pio run -t upload`.
subprocess.run(["pio", "pkg", "exec", "-p", "tool-esptoolpy", "--", "esptool.py", "--chip", "esp32", "merge_bin", "-o", DIST / "cyd-m-full.bin",
    "--flash_mode", "dio", "--flash_freq", "80m", "--flash_size", "4MB",
    "0x1000", BUILD / "bootloader.bin", "0x8000", BUILD / "partitions.bin",
    "0xe000", PACKAGES / "framework-arduinoespressif32/tools/partitions/boot_app0.bin", "0x10000", BUILD / "firmware.bin"], cwd=ROOT, check=True)

with zipfile.ZipFile(DIST / "plugins.zip", "w", zipfile.ZIP_DEFLATED) as z:
    for f in [*sorted((ROOT / "plugins").glob("*.lua")), ROOT / "LICENSE", ROOT / "LICENSE-EXCEPTION"]:
        z.write(f, f.name)

name = f"cyd-m-{VERSION}"
files = subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT, text=True).split("\0")[:-1]


def plain(t):
    t.uid = t.gid = 0
    t.uname = t.gname = ""
    return None if t.name.removeprefix(f"{name}/libraries/") in UNUSED else t


with tarfile.open(DIST / f"{name}-source.tar.xz", "w:xz") as t:
    for f in files:
        t.add(ROOT / f, f"{name}/{f}", filter=plain)
    t.add(LIBS, f"{name}/libraries", filter=plain)

sums = [f"{hashlib.sha256(f.read_bytes()).hexdigest()}  {f.name}\n" for f in sorted(DIST.iterdir())]
(DIST / "SHA256SUMS").write_text("".join(sums))
for f in sorted(DIST.iterdir()):
    print(f"{f.stat().st_size:>10} {f.name}")
