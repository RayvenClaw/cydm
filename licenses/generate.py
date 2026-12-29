#!/usr/bin/env python3
# Copyright (C) 2026 RayvenClaw
# SPDX-License-Identifier: GPL-3.0-only
"""Writes THIRD-PARTY.txt (firmware) and hub/THIRD-PARTY.txt: python3 licenses/generate.py, after `pio run` and
`pio pkg install -g -t "platformio/framework-espidf@3.40406.240122"` (license texts only, the build does not use it).
With `hub` as argument only the second one, which needs nothing but cargo.

Stops at anything in the firmware or the hub that has no entry here, or a license that is not known to fit GPL-3.0.
"""
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PIO = Path.home() / ".platformio/packages"
IDF, ARDUINO = PIO / "framework-espidf/components", PIO / "framework-arduinoespressif32"
LIBS, TEXTS = ROOT / ".pio/libdeps/cyd", ROOT / "licenses"


def comment(path):
    """The license text in the first comments of a source file."""
    for c in re.findall(r"/\*.*?\*/|(?://[^\n]*\n)+", path.read_text(errors="replace"), re.S):
        if re.search("Permission is hereby|Redistribution and use", c):
            return re.sub(r"(?m)^\s*(/\*+|\*+/|\*\*|\*|//|/)? ?|\s*\*/$", "", c).strip()
    raise SystemExit(f"No license text in {path}")


def version(name):
    return json.loads((LIBS / name / "library.json").read_text())["version"]


APACHE, LGPL = TEXTS / "Apache-2.0.txt", TEXTS / "LGPL-2.1.txt"
ESPRESSIF = "https://github.com/espressif/"


def firmware():
    """name, license, where its source is, license texts, archives in the linker map"""
    idf_version = (IDF.parent / "version.txt").read_text().strip()
    return [
        ("LVGL " + version("lvgl"), "MIT", "https://github.com/lvgl/lvgl", [LIBS / "lvgl/LICENCE.txt"], "lvgl"),
        ("LovyanGFX " + version("LovyanGFX"), "BSD-2-Clause, BSD-3-Clause and MIT", "https://github.com/lovyan03/LovyanGFX",
         [LIBS / "LovyanGFX/license.txt"], "LovyanGFX"),
        ("Esp32Lua " + version("Esp32Lua") + " with Lua", "MIT", "https://registry.platformio.org/libraries/inanimate/Esp32Lua",
         [LIBS / "Esp32Lua/LICENSE"], "Esp32Lua"),
        ("ArduinoJson " + version("ArduinoJson"), "MIT", "https://github.com/bblanchon/ArduinoJson", [LIBS / "ArduinoJson/LICENSE.txt"], ""),
        ("NerdMiner v2 and HAN Miner (parts, in src/miner.cpp)", "MIT", "https://github.com/bitmaker-hub/nerdminer_v2",
         [comment(ROOT / "src/miner.cpp")], ""),
        ("Montserrat and Font Awesome 5 Free (as bitmaps, in src/fonts)", "OFL-1.1", "https://github.com/JulietaUla/Montserrat, https://fontawesome.com",
         [ROOT / "src/fonts/OFL.txt"], ""),
        ("Arduino core for the ESP32 2.0.14", "LGPL-2.1-or-later and Apache-2.0; ESPmDNS also MIT; libb64 is in the public domain",
         ESPRESSIF + "arduino-esp32/tree/2.0.14", [LGPL, APACHE, comment(ARDUINO / "libraries/ESPmDNS/src/ESPmDNS.cpp")],
         "FrameworkArduino WiFi FS SD ESPmDNS Preferences Wire Update LittleFS SPI"),
        (f"ESP-IDF {idf_version}", "Apache-2.0", ESPRESSIF + "esp-idf/tree/v4.4.6", [APACHE, comment(IDF / "esp_system/ubsan.c")],
         "driver nvs_flash esp_system esp_hw_support spi_flash hal esp_http_server bootloader_support esp_wifi espcoredump esp_netif vfs "
         "tcp_transport newlib esp-tls esp_http_client efuse bt esp_timer esp_event soc wifi_provisioning esp_phy pthread esp_ringbuf "
         "esp_websocket_client esp_pm app_update esp_eth tcpip_adapter esp_ipc esp_common log protocomm cxx esp_rom mdns"),
        # The commit that esp-rainmaker d8e9345 contains, see tools/sdk/versions.txt of the Arduino core.
        ("esp_diagnostics of ESP Insights", "Apache-2.0",
         ESPRESSIF + "esp-insights/tree/203a87f671710295579404f7d4c62a8a5e25ae7c/components/esp_diagnostics", [APACHE], "esp_diagnostics"),
        ("Wi-Fi and radio libraries of ESP-IDF, distributed as binaries only", "Apache-2.0; see LICENSE-EXCEPTION",
         ESPRESSIF + "esp32-wifi-lib, " + ESPRESSIF + "esp-phy-lib", [APACHE], "phy rtc pp net80211 core coexist smartconfig"),
        ("Mbed TLS", "Apache-2.0", ESPRESSIF + "mbedtls", [APACHE], "mbedcrypto mbedtls_2 mbedx509"),
        ("Root certificates of Mozilla (in ESP-IDF's certificate bundle)", "MPL-2.0", "https://curl.se/docs/caextract.html", [TEXTS / "MPL-2.0.txt"], "mbedtls"),
        ("lwIP", "BSD-3-Clause", ESPRESSIF + "esp-lwip", [IDF / "lwip/lwip/COPYING"], "lwip"),
        ("wpa_supplicant", "BSD-3-Clause", "https://w1.fi", [TEXTS / "wpa_supplicant.txt"], "wpa_supplicant"),
        ("FreeRTOS", "MIT", "https://www.freertos.org", [IDF / "freertos/LICENSE.md"], "freertos"),
        ("Xtensa HAL and port, Cadence Design Systems", "MIT", ESPRESSIF + "esp-idf/tree/v4.4.6/components/xtensa",
         [comment(IDF / "xtensa/include/xtensa/hal.h")], "xtensa xt_hal"),
        ("TLSF memory allocator", "BSD-3-Clause", ESPRESSIF + "esp-idf/tree/v4.4.6/components/heap", [comment(IDF / "heap/heap_tlsf.c")], "heap"),
        ("FatFs", "FatFs license (BSD style)", "http://elm-chan.org/fsw/ff/", [(IDF / "fatfs/src/ff.c").read_text(errors="replace").split("*/")[0]], "fatfs"),
        ("littlefs", "BSD-3-Clause", "https://github.com/littlefs-project/littlefs", [TEXTS / "littlefs.txt"], "esp_littlefs"),
        ("esp_littlefs", "MIT", "https://github.com/joltwallet/esp_littlefs", [TEXTS / "esp_littlefs.txt"], ""),
        ("cJSON", "MIT", "https://github.com/DaveGamble/cJSON", [IDF / "json/cJSON/LICENSE"], "json"),
        ("http_parser", "MIT", "https://github.com/nodejs/http-parser", [comment(IDF / "nghttp/port/http_parser.c")], "nghttp"),
        ("newlib", "BSD style", "https://github.com/espressif/newlib-esp32", [IDF / "newlib/COPYING.NEWLIB"], "c m"),
        ("GCC runtime libraries", "GPL-3.0-or-later WITH GCC-exception-3.1", ESPRESSIF + "crosstool-NG", [TEXTS / "GCC-exception-3.1.txt"], "gcc stdc++"),
    ]


# What GPL-3.0 allows in a combined work. Of several, the first one is used.
CRATES = ["MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unicode-3.0"]
HUB_EXTRA = [("Root certificates of Mozilla (in /etc/ssl/certs)", "MPL-2.0", "https://gitlab.alpinelinux.org/alpine/ca-certificates", [TEXTS / "MPL-2.0.txt"]),
    ("musl", "MIT", "https://musl.libc.org", [TEXTS / "musl.txt"]),
    ("NerdMiner v2 and HAN Miner (parts, in /plugins/nerdminer.lua)", "MIT", "https://github.com/bitmaker-hub/nerdminer_v2",
     [comment(ROOT / "src/miner.cpp")]),
    ("homepage (parts, in /plugins/tdarr.lua and proxmox-bs.lua)", "GPL-3.0", "https://github.com/gethomepage/homepage", [ROOT / "LICENSE"]),
    ("Homarr (parts, in /plugins/tdarr.lua)", "Apache-2.0", "https://github.com/homarr-labs/homarr", [APACHE])]


def write(path, what, entries):
    texts, out = {}, [f"Works of others in {what}, with their licenses. Written by licenses/generate.py.", ""]
    for name, license_, url, files in entries:
        refs = []
        for f in files:
            t = f.read_text(errors="replace") if isinstance(f, Path) else f
            t = "\n".join(l.rstrip() for l in t.replace("\r", "").strip("\n").split("\n"))
            refs.append(texts.setdefault(re.sub(r"\s+", " ", t), (len(texts) + 1, t))[0])
        out += [name, f"  License: {license_}", f"  Source:  {url}", "  Text:    " + ", ".join(f"[{n}]" for n in refs), ""]
    for n, t in texts.values():
        out += ["=" * 78, f"[{n}]", "", t, ""]
    path.write_text("\n".join(out))
    print(f"{path.relative_to(ROOT)}: {len(entries)} works, {len(texts)} texts, {path.stat().st_size // 1024} KB")


def check_firmware(works):
    text = (ROOT / ".pio/build/cyd/firmware.map").read_text(errors="replace")
    text = text[text.index("Linker script and memory map"):]
    linked = {m[1] for m in re.finditer(r"0x0*[1-9a-f][0-9a-f]*\s+0x[1-9a-f][0-9a-f]*\s+\S*/lib([^/\s]+)\.a\(", text)}
    unknown = linked - {a for e in works for a in e[4].split()}
    if unknown:
        raise SystemExit(f"Linked into the firmware, but not listed here: {sorted(unknown)}")
    idf = next(e[4] for e in works if e[0].startswith("ESP-IDF "))
    foreign = [a for a in idf.split() if not (IDF / a).is_dir()]
    if foreign:
        raise SystemExit(f"Listed under ESP-IDF, but not part of its source: {foreign}")
    # GNU FreeFont is under the GPL without the permission that the Wi-Fi libraries need; the IPA font license does not fit the GPL.
    symbols = subprocess.check_output([PIO / "toolchain-xtensa-esp32/bin/xtensa-esp32-elf-nm", ROOT / ".pio/build/cyd/firmware.elf"], text=True)
    bad = set(re.findall(r"(Free(?:Sans|Serif|Mono)\w*|lgfx_font_japan\w*)", symbols))
    if bad:
        raise SystemExit(f"These fonts must not be in the firmware: {sorted(bad)}")


def crates():
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", "x86_64-unknown-linux-musl"], cwd=ROOT / "hub"))
    packages, nodes = {p["id"]: p for p in meta["packages"]}, {n["id"]: n for n in meta["resolve"]["nodes"]}
    seen, todo = set(), [meta["resolve"]["root"]]
    while todo:
        i = todo.pop()
        if i in seen:
            continue
        seen.add(i)
        todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    for i in sorted(seen - {meta["resolve"]["root"]}, key=lambda i: (packages[i]["name"], packages[i]["version"])):
        p = packages[i]
        folder, used = Path(p["manifest_path"]).parent, []
        for part in p["license"].replace("/", " OR ").split(" AND "):
            choice = [c for c in CRATES if c in part.strip("() ").split(" OR ")]
            if not choice:
                raise SystemExit(f"{p['name']}: {part} is not known to fit GPL-3.0")
            used.append(choice[0])
        files = sorted(f for f in folder.iterdir() if re.match("(?i)licen[cs]e|copying|copyright|notice", f.name))
        if "Apache-2.0" not in used and len(files) > 1:
            files = [f for f in files if not re.search("(?i)apache|boost|unlicense", f.name)]
        if not files:
            if p["name"] not in ("maud", "maud_macros"):
                raise SystemExit(f"{p['name']} has no license text")
            files = [TEXTS / "maud.txt"]
        yield f"{p['name']} {p['version']}", " and ".join(used), p["repository"] or f"https://crates.io/crates/{p['name']}", files


if sys.argv[1:] != ["hub"]:
    works = firmware()
    check_firmware(works)
    write(ROOT / "THIRD-PARTY.txt", "the CYD-M firmware", [e[:4] for e in works])
write(ROOT / "hub/THIRD-PARTY.txt", "CYD-M Hub (the Rust standard library: rust.html in the image)", HUB_EXTRA + list(crates()))
