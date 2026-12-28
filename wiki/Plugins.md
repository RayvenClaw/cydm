# Plugins

Ping and Home Assistant are preinstalled. Upload the others from [plugins/](../plugins), or `plugins.zip` of a release, in the web GUI, then fill in their settings.

| File | Needs |
|---|---|
| `weather.lua`, `air.lua` | Latitude, longitude |
| `clock.lua` | World clocks: `New York \| -5 \| us` (hours from UTC in winter; `eu` or `us` summer time, or nothing) |
| `pihole.lua` | Pi-hole 6 or newer; an app password if 2FA is on |
| `services.lua` | `name \| URL \| expected status`; pages over 24 KB show "Answers" instead of a status |
| `github.lua` | An access token, also for public repositories |
| `wake-run.lua` | `name \| URL \| JSON body`; sends a POST |
| `gitea.lua` | URL, token with read access to repositories, `owner/repo` lines; also for Forgejo |
| `glances.lua` | Glances 4 or newer, started with `glances -w`, no password |
| `proxmox-ve.lua` | API token `user@pam!name=secret`, role `PVEAuditor` on `/`; `/etc/pve/pve-root-ca.pem` |
| `proxmox-bs.lua` | API token `user@pbs!name:secret`, role `Audit` on `/`; `/etc/proxmox-backup/proxy.pem` |
| `tdarr.lua` | URL, API key if authentication is on |
| `sonarr.lua`, `radarr.lua` | URL, API key |
| `2048.lua`, `tictactoe.lua` | |
| `nerdminer.lua` | A Bitcoin address; see [NerdMiner](#nerdminer) |

With privilege separation on, a Proxmox token needs the role itself, not only its user.

## NerdMiner

Solo Bitcoin mining with the hashing code of [NerdMiner v2](https://github.com/bitmaker-hub/nerdminer_v2) by Bitmaker, MIT License, based on HAN Miner by Valerio Vaccaro. Notice and licence text: `src/miner.cpp`.

- A lottery ticket, not an income: the chance of ever finding a block is practically nil.
- Mines only while it is on screen. The display gets warmer and uses more power.
- The pool must accept very low difficulties: `public-pool.io:3333`, `pool.nerdminers.org:3333`.

## Weather data

`weather.lua` and `air.lua` show data of [Open-Meteo](https://open-meteo.com) (CC BY 4.0; its free API is for non-commercial use), `air.lua` from the Copernicus Atmosphere Monitoring Service.
