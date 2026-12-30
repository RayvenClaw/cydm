Monitors, updates and manages CYD-M displays (firmware 1.1.0 or newer). The displays connect to the hub, so they need no fixed address.

It is optional: a single display is managed in its own [web GUI](https://github.com/RayvenClaw/cydm/wiki/Getting-Started#the-web-gui). The hub is worth it for several, and they go on working while it is off.

![Displays page: one waiting for approval, and the live screens of the others](https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/hub-displays.png)

## Start

In a new folder:

```sh
curl -fLO https://raw.githubusercontent.com/RayvenClaw/cydm/main/docker-compose.yaml
curl -fLo .env https://raw.githubusercontent.com/RayvenClaw/cydm/main/.env.example
mkdir my-plugins && sudo chown 10001 my-plugins    # the hub runs as this user and keeps all plugins in there
docker compose up -d
docker compose logs hub     # shows the generated password, on the first start only
```

Then open `http://localhost:8080`. Port, password, version and folders can be changed in `.env`; run `docker compose up -d` again afterwards. To upgrade: `docker compose pull && docker compose up -d`.

| In the container | |
|---|---|
| `/data` | Configuration: displays, plugin settings, firmware, password. A Docker volume, or the folder in `HUB_CONFIG_DIR` |
| `/data/plugins` | The plugin library as `.lua` files: bundled ones, those from the web GUI and those copied from displays. `my-plugins`, or the folder in `HUB_PLUGINS_DIR`. Read at every start: `docker compose restart` after adding or changing a file |

Without Compose:

```sh
docker run -d --name cydm-hub --restart unless-stopped -p 8080:8080 -v cydm-hub:/data ghcr.io/rayvenclaw/cyd-m-hub
docker logs cydm-hub        # shows the generated password, on the first start only
docker cp cydm-hub:/data/password - | tar -xO    # any time later
```

From source, in `hub/`: `docker compose up -d`. The published image is for x86-64 only; elsewhere, build it.

Set your own password with `-e HUB_PASSWORD=...`, or in `.env` with Compose. Everything is stored in `/data`; it contains plugin passwords and tokens, so protect its backups.

## Add a display

1. Under Settings on the display, "Set hub address": `COMPUTER-IP:8080`. Also possible in its web GUI, or over serial with `hub <url>`.
2. In the hub, compare the code with the one on the display, give it a name and approve.

<img src="https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/display-settings.png" width="360" alt="Settings on the display: Hub: Waiting for approval, with the code">

## Install plugins

On the page of a display, "Add plugins" lists what the library has and the display does not: press "Install". Your own `.lua` files go into the library and onto the display in one step, by choosing them there or dropping them anywhere on the Plugins tab. An offline display gets them when it is back.

![Page of one display with "Add plugins" open](https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/hub-add-plugins.png)

To put one plugin on several displays, open it under Plugins and tick them. Settings entered there are shared by all of them:

![Page of the Home Assistant plugin: its displays and shared settings](https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/hub-plugin-setup.png)

## Write plugins

Under Plugins, "New plugin" starts one. The Code tab of a plugin has an editor next to the live screen of a display that has the plugin. Save with Ctrl+S: the displays get the new version within seconds, and an error appears beside the code. Tab indents; press Escape first to leave the field with Tab.

![Page of the Home Assistant plugin, with its source and a live screen](https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/hub-plugin.png)

## Update the firmware

On the page of a display, open the Firmware tab and press "Install newest release". It shows when it is done, or why it failed. A `firmware.bin` of your own can be uploaded there, too, or dropped on that tab.

For another version, press "Choose another version", pick one of the list and press "Install". Older ones are marked.

Under Firmware are all released versions, with their date and what is new. "Download" keeps one on the hub, to install it on several displays:

![Firmware page: the versions on GitHub, one of them downloaded](https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/hub-firmware.png)

The hub contacts GitHub only when you press one of these buttons, so press "Look for new versions" to renew the list. Without internet access, download [firmware.bin](https://github.com/RayvenClaw/cydm/releases/latest/download/firmware.bin) on another computer and upload it.

The hub keeps every downloaded file: displays with an older version then say that a newer one is available, and install it with one click on their page, or all together under Firmware.

## Several displays at once

Tick them on the Displays page, choose what to do in the bar that appears and press the button. For something that should happen every day, use Schedules.

## What it does

| Page | |
|---|---|
| Displays | Screens and status of all, or a list; show a plugin, set the brightness, restart or update on [several at once](#several-displays-at-once); per display: live screen with taps, log, signal and memory of the last 24 hours, [plugins](#install-plugins) and their settings, [firmware](#update-the-firmware), brightness, rotation, display settings, restart |
| Plugins | A library, with everything in `plugins` from the start. Assigned displays get every change within seconds, offline ones when they return |
| Schedules | Show a plugin, set the brightness or restart, at a time of day on chosen weekdays and displays |
| Activity | The last 500 restarts, updates, errors and lost connections |
| Firmware | Download any released version or upload `firmware.bin`, choose displays. The first one alone, then four at a time; stops at a failure |

- Open pages stay up to date by themselves over a WebSocket: other browsers, the display's own web GUI and taps on it all show within about two seconds, without touching what you are typing. "Live" at the bottom left shows the connection. While a display's page is open, the hub asks that display every 2 seconds instead of every 10. The screens on the Displays page are renewed every 15 seconds, only while they are in view, and only if they changed (firmware 1.3 or newer).
- While no page is open, or only in background tabs, the hub asks each display every 30 seconds. Opening a page asks all of them at once. Errors and restarts can therefore appear in Activity up to 30 seconds late.
- After the first time, only the changed parts of a page are sent, and screens as PNG.
- Without JavaScript everything still works, with page loads and a slower refresh.
- Search finds entries with all the words, in any order, also `offline` or `plugin error` on Displays.
- The image contains `plugins/*.lua`. A newer one (`docker compose pull`, or `docker compose up -d --build` from source) adds new ones and updates the others, also on the displays they are assigned to. At every start the hub writes each of them to `/data/plugins` if it is missing there or differs. What was there is renamed to `NAME.lua.moved` (then `.moved.2` and so on), which the hub does not load. To go on using your changes, save them under another name.
- Other plugins stay as they are. Delete them in the web GUI: one whose file was only removed from the folder is written again.
- From source without Compose, in the main folder: `docker build --build-context repo=. -t cydm-hub hub`
- The library wins: an assigned plugin that is edited on the display is replaced again.
- Shared settings are sent once per save. Changing them on one display afterwards works until the next save.
- Plugins of 32 to 128 KB need a display with an SD card and firmware 1.4; others show why it is missing.
- A plugin's name and settings form come from a display that has installed it; the hub does not run Lua.
- "Different key" on an approval means the display's flash was erased. If it was not, do not approve it.
- Schedules use the time zone set on each display. One that is offline catches up if it returns within ten minutes.
- Rotation switches plugins every few minutes and waits while something outside its list is on screen.
- An absence counts as "offline" after 90 seconds, so restarts and updates do not fill the activity list.
- The 24-hour graphs are kept in memory: a hub restart empties them.
- An interrupted firmware download goes on where it stopped (firmware 1.3.4 or newer).
- A name given to an offline display is applied when it returns.

## Pictures

One display, with its live screen:

![Page of one display](https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/hub-display.png)

Its settings:

![Settings tab of one display](https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/hub-settings.png)

The plugin library:

![Plugins page](https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/hub-plugins.png)

Schedules:

![Schedules page](https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/hub-schedules.png)

Activity:

![Activity page](https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/hub-activity.png)

## Security

- Plain HTTP: use it on a trusted network, or put a reverse proxy with TLS in front that forwards WebSockets (`/live` for browsers, `/device/ws` for displays) and the `Host` header. Displays then need the `https://` address and accept Let's Encrypt and Google Trust Services certificates only.
- An `https://` hub connection leaves too little memory for a second encrypted one, so plugins that fetch `https://` addresses usually fail. Prefer `http://` if you use such plugins.
- Each display (firmware 1.2.0 or newer) creates a P-256 key pair and signs a fresh challenge at every connection. The hub stores only the public key.
- The private key is not encrypted in the display's flash: whoever holds the display can copy it.
- 1.1.x displays log in with their old token and switch to a key when updated. After two minutes on 1.2.0 the token is void, so a later downgrade to 1.1.x needs removing and adding the display again.
- An approved display is fully controlled by the hub, including the plugins it runs.

## Scripts

The password also works as a bearer token:

```sh
curl -H "Authorization: Bearer $HUB_PASSWORD" -F file=@.pio/build/cyd/firmware.bin http://localhost:8080/firmware
curl -H "Authorization: Bearer $HUB_PASSWORD" -F file=@plugins/ping.lua http://localhost:8080/plugins
```

## License

GPL-3.0-only: [LICENSE](https://github.com/RayvenClaw/cydm/blob/main/LICENSE). Works of others: [hub/THIRD-PARTY.txt](https://github.com/RayvenClaw/cydm/blob/main/hub/THIRD-PARTY.txt). The image has both in `/usr/share/doc/cydm-hub`.
