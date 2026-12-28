# CYD-M: Cheap Yellow Display Manager

[![Build](https://github.com/RayvenClaw/cydm/actions/workflows/build.yml/badge.svg)](https://github.com/RayvenClaw/cydm/actions/workflows/build.yml)

Flash a CYD once over USB. After that, plugins, settings and firmware updates all go through the web GUI, or for several displays through the [hub](wiki/Hub.md).

- 19 Lua [plugins](wiki/Plugins.md): weather, Home Assistant, Pi-hole, Proxmox, Sonarr, GitHub and more. [Write your own](wiki/Writing-Plugins.md) in the browser.
- Finds the panel and touch chip by itself on most 2.4", 2.8", 3.2" and 3.5" [boards](wiki/Boards.md).
- Goes back to the previous version if an update does not work.

## Install

Flash `cyd-m-full.bin` of the [latest release](https://github.com/RayvenClaw/cydm/releases/latest):

```sh
esptool --chip esp32 --baud 460800 write-flash 0x0 cyd-m-full.bin
```

Then follow the display: [Getting started](wiki/Getting-Started.md). Everything else is in the [wiki](wiki/Home.md), security reports go [here](SECURITY.md).

## License

Copyright (C) 2026 RayvenClaw

CYD-M is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License, version 3 only, as published by the Free Software Foundation. It is distributed without any warranty; without even the implied warranty of merchantability or fitness for a particular purpose. See [LICENSE](LICENSE), the additional permission in [LICENSE-EXCEPTION](LICENSE-EXCEPTION), and [Licensing](wiki/Licensing.md) for the works of others.
