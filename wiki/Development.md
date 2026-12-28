# Development

| Folder | |
|---|---|
| `src/`, `include/`, `web/` | Firmware and its web GUI |
| `plugins/` | Lua plugins; `ping.lua` and `homeassistant.lua` are built in |
| `hub/` | The hub (Rust) |
| `licenses/` | License texts and the script that writes the `THIRD-PARTY.txt` files |

## Build and test

```sh
pio run                              # .pio/build/cyd/firmware.bin
test/plugins.sh                      # the plugins, on this computer; after `pio run`
python3 test/smoke.py IP PASSWORD    # the firmware, on a device
cd hub && cargo fmt --check && cargo test --locked
```

`hub/src/tests.rs` runs the real server against a simulated display. The other half of the protocol is `src/hub.cpp`.

## Fonts

`src/fonts/generate.sh` rebuilds the font files after changing sizes or characters; needs `bunx`.

## Dependencies

After changing one: `pio run`, then `python3 licenses/generate.py`. It stops at a license that is not known to fit the GPL; the build workflow fails if its result is not committed.

## Release

1. Raise `CYDM_VERSION` in `platformio.ini`, and `version` in `hub/Cargo.toml` if the hub changed.
2. `git tag v1.2.3 && git push origin v1.2.3`, with that version.

`.github/workflows/release.yml` then publishes the image `ghcr.io/rayvenclaw/cyd-m-hub` and a release with what `.github/package.py` makes. An unchanged hub version replaces the image of that version.
