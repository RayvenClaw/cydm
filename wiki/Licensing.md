Copyright (C) 2026 RayvenClaw. GNU General Public License, version 3 only: [LICENSE](https://github.com/RayvenClaw/cydm/blob/main/LICENSE). No warranty.

- Files whose header names it also have an additional permission: [LICENSE-EXCEPTION](https://github.com/RayvenClaw/cydm/blob/main/LICENSE-EXCEPTION). Espressif's Wi-Fi libraries exist only as binaries, and without it nobody else could pass on a compiled firmware.
- Works of others in the binaries: [THIRD-PARTY.txt](https://github.com/RayvenClaw/cydm/blob/main/THIRD-PARTY.txt), [hub/THIRD-PARTY.txt](https://github.com/RayvenClaw/cydm/blob/main/hub/THIRD-PARTY.txt).

## Passing on a firmware

- Together with `LICENSE`, `LICENSE-EXCEPTION`, `THIRD-PARTY.txt` and the source of exactly that version. A release has all of them; `cyd-m-VERSION-source.tar.xz` includes the libraries, `cyd-m-VERSION-esp32-source.tar.xz` the Arduino core, ESP-IDF, ESP Insights and esp_littlefs.
- Changed it? Say so and when, keep the notices, and publish your source under the same license.
- Selling displays with CYD-M on them is allowed under the same terms. Buyers must be able to install their own version, which an unlocked ESP32 lets them do.

## Taken from other projects

| Where | From | License |
|---|---|---|
| Hub, web GUI and display: design and icons | [whitepaper](https://github.com/RayvenClaw/whitepaper), by the same author | GPL-3.0-only; in the firmware with the additional permission |
| `src/miner.cpp`, `plugins/nerdminer.lua` | [NerdMiner v2](https://github.com/bitmaker-hub/nerdminer_v2), based on [HAN Miner](https://github.com/valerio-vaccaro/HAN) | MIT |
| `plugins/tdarr.lua`, `plugins/proxmox-bs.lua` | [homepage](https://github.com/gethomepage/homepage) | GPL-3.0 |
| `plugins/tdarr.lua` | [Homarr](https://github.com/homarr-labs/homarr) | Apache-2.0 |
| `src/fonts/*.c` | [Montserrat](https://github.com/JulietaUla/Montserrat), [Font Awesome 5 Free](https://fontawesome.com) | [OFL-1.1](https://github.com/RayvenClaw/cydm/blob/main/src/fonts/OFL.txt) |
