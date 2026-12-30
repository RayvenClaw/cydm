## First flash

Over USB, with `cyd-m-full.bin` of the [latest release](https://github.com/RayvenClaw/cydm/releases/latest). This erases the settings of an earlier CYD-M.

```sh
pip install esptool
esptool --chip esp32 --baud 460800 write-flash 0x0 cyd-m-full.bin
```

Or build it yourself: `pio run -t upload`.

1. If the panel does not identify itself, test pictures cycle on the display. Tap when one looks right (no touch chip: press BOOT).
2. If arrows appear in the corners, tap each one.
3. Choose a Wi-Fi network and type the password on the display.
4. Open the address shown on the display. User `admin`; the password is under Settings on the display.

| <img src="https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/display-wifi.png" width="240" alt="List of Wi-Fi networks on the display"> | <img src="https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/display-wifi-password.png" width="240" alt="Keyboard for the Wi-Fi password"> | <img src="https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/display-settings.png" width="270" alt="Settings with the address and password of the web GUI"> |
|:---:|:---:|:---:|
| Choose the network | Type its password | Address and password of the web GUI |

## The web GUI

Shows the screen of the display, which you can tap with the mouse, and its plugins. Hub address, display settings, updates and the log are on their own tabs.

![Web GUI: screen and details on the left, plugins on the right](https://raw.githubusercontent.com/RayvenClaw/cydm/main/wiki/images/web-gui.png)

## Updating

Upload `firmware.bin` of a release under Update in the web GUI (20 s to over a minute, depending on Wi-Fi), or to the [hub](https://github.com/RayvenClaw/cydm/wiki/Hub).

- A version that crashes within its first 20 s, or hangs or has no Wi-Fi for 90 s, is replaced by the previous one. So is one that the hub installed and that does not get back to it.
- The bundled plugins are installed only on a blank device. Upload `plugins/*.lua` to update them later.
- `partitions.csv` cannot change through an update, only over USB.

## Name

Under Settings on the display, in its web GUI, or in the hub. The display stores it.

## Start with a plugin

"Start with" under Settings in the web GUI, or in the display's settings in the hub. Without a choice, or if the plugin is missing, the display starts with what was on screen last.

## Turn the picture

"Rotate by 180 degrees" under Settings on the display, in its web GUI, or in the hub. The display stores it.
