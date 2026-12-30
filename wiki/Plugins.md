Ping and Home Assistant are preinstalled. Upload the others from [plugins/](https://github.com/RayvenClaw/cydm/tree/main/plugins), or `plugins.zip` of a release, in the web GUI, then fill in their settings. With a [hub](https://github.com/RayvenClaw/cydm/wiki/Hub), all of them are in its library.

| <img src="https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/display-home-assistant.png" width="240" alt="Home Assistant on the display"> | <img src="https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/display-weather.png" width="240" alt="Weather on the display"> | <img src="https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/display-clock.png" width="240" alt="Clock on the display"> |
|:---:|:---:|:---:|
| Home Assistant | Weather | Clock |
| <img src="https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/display-air-quality.png" width="240" alt="Air quality on the display"> | <img src="https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/display-pihole.png" width="240" alt="Pi-hole on the display"> | <img src="https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/display-services.png" width="240" alt="Services on the display"> |
| Air quality | Pi-hole | Services |
| <img src="https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/display-server-stats.png" width="240" alt="Server stats on the display"> | <img src="https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/display-github.png" width="240" alt="GitHub on the display"> | <img src="https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/display-sonarr.png" width="240" alt="Sonarr on the display"> |
| Server stats | GitHub | Sonarr |
| <img src="https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/display-ping.png" width="240" alt="Ping on the display"> | <img src="https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/display-2048.png" width="240" alt="2048 on the display"> | <img src="https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/display-proxmox-ve.png" width="240" alt="Proxmox VE on a larger display"> |
| Ping | 2048 | Proxmox VE, on a 3.5" display |
| <img src="https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/display-unraid.png" width="240" alt="Unraid on the display"> | | |
| Unraid | | |

"Settings" next to a plugin in the web GUI:

![Settings of the Home Assistant plugin](https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/web-gui-settings.png)

## What they need

| File | Needs |
|---|---|
| `weather.lua`, `air.lua` | Latitude, longitude |
| `clock.lua` | World clocks: `New York \| -5 \| us` (hours from UTC in winter; `eu` or `us` summer time, or nothing) |
| `pihole.lua` | Pi-hole 6 or newer; an app password if 2FA is on |
| `services.lua` | `name \| URL \| expected status`; pages over 24 KB show "Answers" instead of a status |
| `uptime.lua` | `name \| https://... \| expected status` (a web page), `name \| host:port` (a port) or `name \| host` (a ping); see [Uptime](#uptime) |
| `github.lua` | An access token, also for public repositories |
| `wake-run.lua` | `name \| URL \| JSON body`; sends a POST |
| `gitea.lua` | URL, token with read access to repositories, `owner/repo` lines; also for Forgejo |
| `glances.lua` | Glances 4 or newer, started with `glances -w`, no password |
| `proxmox-ve.lua` | API token `user@pam!name=secret`, role `PVEAuditor` on `/`; `/etc/pve/pve-root-ca.pem` |
| `proxmox-bs.lua` | API token `user@pbs!name:secret`, role `Audit` on `/`; `/etc/proxmox-backup/proxy.pem` |
| `unraid.lua` | Unraid 7.2 or newer; its URL and an API key with the role `VIEWER` (Settings > Management Access > API Keys). With `http://` the key is sent unencrypted; for `https://` with a self-signed certificate also that certificate, without the private key in the same file |
| `tdarr.lua` | URL, API key if authentication is on |
| `sonarr.lua`, `radarr.lua` | URL, API key |
| `predatarr.lua` | URL, API key (read-only is enough); `tls/ca.pem` from predatarr's data directory if it uses its own certificate |
| `2048.lua`, `tictactoe.lua` | |
| `nerdminer.lua` | A Bitcoin address; see [NerdMiner](#nerdminer) |

With privilege separation on, a Proxmox token needs the role itself, not only its user.

## Uptime

<img src="https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/display-uptime.png" width="360" alt="Uptime on a larger display: one endpoint down, the others up, each with a graph">

The display does the checks itself, one after the other. Each endpoint has a tile with its uptime, green or red for the last check, and what is down moves to the top. Next to it is a graph of the response times of the last 60 checks. A gap in the graph is a failed check.

- A check that fails is repeated once after a second before it counts.
- Checks that this display could not do, because its Wi-Fi was gone or its memory too short for https ("Not enough memory"), do not count.
- It checks only while it is on screen, and starts at zero when it is shown again. For a record without gaps, leave it on one display.
- https needs a certificate from a public authority. Check a server with its own certificate by port, for example `NAS | 192.168.1.10:443`.
- At most 10 endpoints. An endpoint that does not answer can hold up a round for about 20 seconds.

## NerdMiner

Solo Bitcoin mining with the hashing code of [NerdMiner v2](https://github.com/bitmaker-hub/nerdminer_v2) by Bitmaker, MIT License, based on HAN Miner by Valerio Vaccaro. Notice and licence text: `src/miner.cpp`.

- A lottery ticket, not an income: the chance of ever finding a block is practically nil.
- Mines only while it is on screen. The display gets warmer and uses more power.
- The pool must accept very low difficulties: `public-pool.io:3333`, `pool.nerdminers.org:3333`.

## Weather data

`weather.lua` and `air.lua` show data of [Open-Meteo](https://open-meteo.com) (CC BY 4.0; its free API is for non-commercial use), `air.lua` from the Copernicus Atmosphere Monitoring Service.
