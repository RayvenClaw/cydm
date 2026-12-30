# CYD-M: Cheap Yellow Display Manager

CYD-M turns a Cheap Yellow Display, a small ESP32 board with a touch screen, into a panel for your smart home, servers and services. Flash it once over USB. After that, plugins, settings and updates all go through the browser.

| <img src="wiki/images/display-home-assistant.png" width="240" alt="Home Assistant on the display"> | <img src="wiki/images/display-weather.png" width="240" alt="Weather on the display"> | <img src="wiki/images/display-server-stats.png" width="240" alt="Server stats on the display"> |
|:---:|:---:|:---:|
| Home Assistant | Weather | Server stats |
| <img src="wiki/images/display-pihole.png" width="240" alt="Pi-hole on the display"> | <img src="wiki/images/display-clock.png" width="240" alt="Clock on the display"> | <img src="wiki/images/display-github.png" width="240" alt="GitHub on the display"> |
| Pi-hole | Clock | GitHub |

- 22 [plugins](wiki/Plugins.md): Home Assistant, weather, Pi-hole, Proxmox, Sonarr, GitHub, uptime checks and more. [Write your own](wiki/Writing-Plugins.md) in Lua, in the browser.
- Finds the panel and touch chip by itself on most 2.4", 2.8", 3.2" and 3.5" [boards](wiki/Boards.md).
- Goes back to the previous version if an update does not work.

The pictures show the real firmware and hub, run on a computer with made-up names, addresses and data.

## What is what

| | What it is | Where it runs | Do I need it? |
|---|---|---|---|
| **CYD-M**, the manager | The firmware. It draws the screen, runs the plugins and has a web GUI to manage this one display | On every display | Yes |
| **CYD-M Hub** | A server with a web interface that manages all your displays in one place | In Docker, on a computer that is always on | No, only useful for several displays |
| **Plugin** | One `.lua` file that shows one thing, such as the weather. The display runs the one on its screen | On the display | Two are preinstalled |

```
one display:        browser ──> web GUI of the display
several displays:   browser ──> CYD-M Hub <── display, display, display
```

The displays fetch their data themselves, so they go on working when the hub is off.

### The manager: one display

Every display has its own web GUI. See and tap its screen from the browser, add plugins, fill in their settings, edit their code and install updates.

![Web GUI of a display: its live screen, details and plugins](wiki/images/web-gui.png)

### The hub: all displays

The displays connect to the hub, and you approve each one once. The hub then shows all their screens live, sends plugins and settings to several at a time, switches plugins or dims by schedule, and rolls out updates one display first.

![CYD-M Hub: a new display waiting for approval, and the live screens of the others](wiki/images/hub-displays.png)

More pictures and all functions: [Hub](wiki/Hub.md).

## Install

### 1. The display

Connect it over USB and flash `cyd-m-full.bin` of the [latest release](https://github.com/RayvenClaw/cydm/releases/latest):

```sh
pip install esptool
esptool --chip esp32 --baud 460800 write-flash 0x0 cyd-m-full.bin
```

Choose your Wi-Fi on the display, then open the address it shows. The user is `admin`, the password is under Settings on the display. Step by step: [Getting started](wiki/Getting-Started.md).

### 2. The hub, if you want it

In a new folder on a computer with Docker:

```sh
curl -fLO https://raw.githubusercontent.com/RayvenClaw/cydm/main/docker-compose.yaml
curl -fLo .env https://raw.githubusercontent.com/RayvenClaw/cydm/main/.env.example
mkdir my-plugins && sudo chown 10001 my-plugins
docker compose up -d
docker compose logs hub     # shows the password, on the first start only
```

Open `http://localhost:8080`. On each display, enter `COMPUTER-IP:8080` under Settings, "Set hub address", then approve it in the hub.

`my-plugins` holds all plugins of the hub as `.lua` files, also those you add in its web interface or copy from a display. At every start the hub restores the ones it comes with; a file you changed is kept as `NAME.lua.moved`. Details: [Hub](wiki/Hub.md).

## Help

[Troubleshooting](wiki/Troubleshooting.md), everything else in the [wiki](https://github.com/RayvenClaw/cydm/wiki). Report security problems as described in [SECURITY.md](SECURITY.md). To build it yourself: [Development](wiki/Development.md).

## License

Copyright (C) 2026 RayvenClaw

CYD-M is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License, version 3 only, as published by the Free Software Foundation. It is distributed without any warranty; without even the implied warranty of merchantability or fitness for a particular purpose. See [LICENSE](LICENSE), the additional permission in [LICENSE-EXCEPTION](LICENSE-EXCEPTION), and [Licensing](wiki/Licensing.md) for the works of others.
