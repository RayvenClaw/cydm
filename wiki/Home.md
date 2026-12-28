# CYD-M wiki

- **CYD-M**, the Cheap Yellow Display Manager, is the firmware on the display. Its web GUI manages that one display.
- **CYD-M Hub** is an optional server in Docker that manages several displays in one place.
- A **plugin** is one `.lua` file that shows one thing on the display, such as the weather.

| <img src="images/display-home.png" width="260" alt="Home screen of a display with its plugins"> | <img src="images/web-gui.png" width="380" alt="Web GUI of a display"> | <img src="images/hub-displays.png" width="380" alt="Displays page of the hub"> |
|:---:|:---:|:---:|
| Display | Its web GUI | Hub |

All pictures in this wiki show the real firmware and hub, run on a computer with made-up names, addresses and data.

| Page | |
|---|---|
| [Getting started](Getting-Started.md) | First flash, updates, settings on the display |
| [Troubleshooting](Troubleshooting.md) | Wrong picture, touch, no Wi-Fi |
| [Boards](Boards.md) | Which displays work |
| [Plugins](Plugins.md) | What the bundled ones need; NerdMiner |
| [SD card](SD-Card.md) | More room for plugins; **unsuitable cards are formatted** |
| [Writing plugins](Writing-Plugins.md) | The Lua interface and its limits |
| [Hub](Hub.md) | Several displays in one place |
| [Development](Development.md) | Build, test, release |
| [Licensing](Licensing.md) | What to do when passing CYD-M on |
