# Security

## Report a vulnerability

Privately, under "Security", "Report a vulnerability" of the [repository](https://github.com/RayvenClaw/cydm/security/advisories/new), not in a public issue. Please include the version (web GUI, bottom left; hub: same place), the steps and what an attacker gains.

## Supported versions

Only the [latest release](https://github.com/RayvenClaw/cydm/releases/latest) gets fixes.

## Known limits, not vulnerabilities

| Part | Limit |
|---|---|
| Display, hub | Plain HTTP: for a trusted network only. TLS for the hub: [wiki/Hub.md](wiki/Hub.md#security) |
| Display | Flash is not encrypted. Whoever holds the display can read the Wi-Fi password, plugin tokens and its hub key |
| Display | The web password is shown under Settings on the display |
| SD card | Tokens and passwords in plugin settings are readable on it |
| Updates | `firmware.bin` is not signed. The web password or the hub is enough to install one; compare it with `SHA256SUMS` of the release |
| Plugins | Can reach every address on the network. Read one before installing it |
| Hub | Fully controls approved displays. Its `data` volume holds plugin passwords and tokens |
