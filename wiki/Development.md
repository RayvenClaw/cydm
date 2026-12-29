| Folder | |
|---|---|
| `src/`, `include/`, `web/` | Firmware and its web GUI |
| `plugins/` | Lua plugins; `ping.lua` and `homeassistant.lua` are built in |
| `hub/` | The hub (Rust) |
| `wiki/` | The pages of this wiki |
| `licenses/` | License texts and the script that writes the `THIRD-PARTY.txt` files |

## Build and test

```sh
pio run                              # .pio/build/cyd/firmware.bin
test/plugins.sh                      # the plugins, on this computer; after `pio run`
python3 test/smoke.py IP PASSWORD    # the firmware, on a device
cd hub && cargo fmt --check && cargo test --locked
python3 bench.py OLD NEW             # in hub/: traffic and processor time of two hub programs, 7 minutes
```

The hub renders all pages itself. `hub/src/live.rs` sends an open page what changed on it, and `hub/src/app.js` puts that in place; elements that can appear or vanish need an `id` for that.

`hub/src/tests.rs` runs the real server against a simulated display. The other half of the protocol is `src/hub.cpp`.

## Fonts

`src/fonts/generate.sh` rebuilds the font files after changing sizes or characters; needs `bunx`.

## Dependencies

After changing one: `pio run`, then `python3 licenses/generate.py`. It stops at a license that is not known to fit the GPL; the `firmware` workflow fails if its result is not committed, and the `container` workflow if the list of the hub is outdated. For the crates of the hub alone, `python3 licenses/generate.py hub` is enough and needs only cargo.

## Release

```sh
git tag v1.2.3 && git push origin v1.2.3
```

The version comes from the tag; the ones in `platformio.ini` and `hub/Cargo.toml` are only for builds without a tag. Two workflows run on GitHub, only for `v*` tags. A failure of one does not hold up the other.

- `firmware.yaml` builds the firmware, tests the plugins, checks the license notices and attaches what `.github/package.py` makes to the release of the tag. *Actions → firmware → Run workflow* does the same without releasing.
- `container.yaml` checks the hub, builds and smoke-tests its image and publishes it as `ghcr.io/rayvenclaw/cyd-m-hub` with the tags `v1.2.3`, `latest` and `sha-<commit>`. Another registry can be set in the repository's settings, see the top of the file.

Nothing is built or tested for a push to `main` or a pull request: run the commands under [Build and test](#build-and-test) before merging.

## Wiki

Change the pages in `wiki/`, not on the website: when a change there reaches `main`, `wiki.yaml` publishes the folder and overwrites what the wiki held. The name of a file is the title of its page, with dashes for spaces. Link with full addresses, which work in the wiki and in the repository, and add a new page to `_Sidebar.md`, too.
