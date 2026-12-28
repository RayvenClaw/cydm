#!/usr/bin/env python3
# Copyright (C) 2026 RayvenClaw
# SPDX-License-Identifier: GPL-3.0-only
"""Puts the files of a release into dist/: python3 .github/package.py, after `pio run` and
`pio pkg install -g -t "platformio/framework-espidf@3.40406.240122"`.

The GPL wants the source next to the binaries. One archive holds this repository and the libraries that PlatformIO
downloaded, the other one the Arduino core and what the libraries that come compiled with it were made from.
"""
import hashlib
import re
import shutil
import subprocess
import tarfile
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BUILD, LIBS, DIST = ROOT / ".pio/build/cyd", ROOT / ".pio/libdeps/cyd", ROOT / "dist"
PACKAGES = Path.home() / ".platformio/packages"
VERSION = re.search(r'CYDM_VERSION=\\"([^"\\]+)', (ROOT / "platformio.ini").read_text())[1]
# Not compiled into the firmware, and most of the size of LVGL.
UNUSED = {"lvgl/demos", "lvgl/examples", "lvgl/docs", "LovyanGFX/examples", "LovyanGFX/examples_for_PC"}
# Of the Arduino core and ESP-IDF: examples, documentation, tests and the compiled libraries of other chips.
UNUSED_SDK = {"arduino-esp32/tools/sdk/" + chip for chip in ("esp32c3", "esp32s2", "esp32s3")} | {
    "esp-idf/docs", "esp-idf/examples", "esp-insights/examples"}
COMPILED = (".a", ".elf", ".exe", ".o", ".pyc")
# Compiled into the Arduino core, but not part of ESP-IDF: see tools/sdk/versions.txt there and licenses/generate.py.
EXTRA = {
    "esp-insights": ("https://github.com/espressif/esp-insights", "203a87f671710295579404f7d4c62a8a5e25ae7c", []),
    "esp_littlefs": ("https://github.com/joltwallet/esp_littlefs", "032f9eb2e291e7c4df63c3e6a3cb3bc766ded495", ["src/littlefs"]),
}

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
    # Two plugins have parts under the MIT and Apache licenses, whose texts have to come with them.
    for f in [*sorted((ROOT / "plugins").glob("*.lua")), ROOT / "LICENSE", ROOT / "LICENSE-EXCEPTION", ROOT / "THIRD-PARTY.txt",
              ROOT / "licenses/Apache-2.0.txt"]:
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

# One file of each work in the second archive, those that ESP-IDF takes from elsewhere included. A package without them
# would otherwise go unnoticed.
NEEDED = {
    "arduino-esp32/cores/esp32/main.cpp", "arduino-esp32/libraries/WiFi/src/WiFi.cpp", "arduino-esp32/tools/sdk/esp32/sdkconfig",
    "arduino-esp32/tools/sdk/versions.txt", "esp-idf/LICENSE", "esp-idf/components/bootloader_support/src/bootloader_utility.c",
    "esp-idf/components/esp_system/panic.c", "esp-idf/components/freertos/tasks.c", "esp-idf/components/json/cJSON/cJSON.c",
    "esp-idf/components/lwip/lwip/src/core/tcp.c", "esp-idf/components/mbedtls/mbedtls/library/ssl_tls.c",
    "esp-idf/components/fatfs/src/ff.c", "esp-idf/components/wpa_supplicant/src/rsn_supp/wpa.c",
    "esp-insights/components/esp_diagnostics/src/esp_diagnostics_log_hook.c", "esp_littlefs/src/littlefs/lfs.c",
}


def git(folder, *args):
    subprocess.run(["git", "-C", folder, *args], check=True)


sdk, packed = f"cyd-m-{VERSION}-esp32-source", set()


def source(t):
    path = t.name.removeprefix(f"{sdk}/")
    if path in UNUSED_SDK or ".git" in path.split("/") or path.endswith(COMPILED):
        return None
    packed.add(path)
    return plain(t)


with tempfile.TemporaryDirectory() as tmp, open(DIST / f"{sdk}.tar.xz", "wb") as out:
    folders = {"arduino-esp32": PACKAGES / "framework-arduinoespressif32", "esp-idf": PACKAGES / "framework-espidf"}
    for folder, (url, commit, submodules) in EXTRA.items():
        folders[folder] = Path(tmp) / folder
        subprocess.run(["git", "init", "-q", folders[folder]], check=True)
        git(folders[folder], "fetch", "-q", "--depth", "1", url, commit)
        git(folders[folder], "checkout", "-q", "FETCH_HEAD")
        for path in submodules:
            git(folders[folder], "submodule", "update", "-q", "--init", "--depth", "1", path)
    # Through xz itself, which uses all processors.
    with subprocess.Popen(["xz", "-T0", "-c"], stdin=subprocess.PIPE, stdout=out) as xz:
        with tarfile.open(fileobj=xz.stdin, mode="w|") as t:
            for folder, path in folders.items():
                t.add(path, f"{sdk}/{folder}", filter=source)
    if xz.returncode:
        raise SystemExit("xz failed")
if NEEDED - packed:
    raise SystemExit(f"Not in {sdk}.tar.xz: {sorted(NEEDED - packed)}")

sums = [f"{hashlib.sha256(f.read_bytes()).hexdigest()}  {f.name}\n" for f in sorted(DIST.iterdir())]
(DIST / "SHA256SUMS").write_text("".join(sums))
for f in sorted(DIST.iterdir()):
    print(f"{f.stat().st_size:>10} {f.name}")
