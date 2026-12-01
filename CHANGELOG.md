# Changelog

Write changes under **Unreleased** as you make them. Releasing (Actions → Release → Run workflow)
turns that heading into the new version, and the section becomes the release notes on GitHub.

## Unreleased

## v0.2.0 (2026-12-01)

- **Updates itself:** CAN Bench checks GitHub for a new release when it starts and shows
  *⬆ Update to x.y.z* in the top-right corner. Install downloads the right file for how CAN Bench
  was installed (Windows installer, portable zip or tar.gz, Arch package via pacman, macOS app)
  and restarts it. The check at start can be switched off in the Updates window.
- **Windows installer** (`…-windows-x64-setup.exe`): Start menu entry, uninstaller, installs per
  user without admin rights (or for all users).
- **Arch Linux / CachyOS package** (`…-x86_64.pkg.tar.zst`) with a menu entry, icon and the udev rules.
- Firmware Update page: *Get latest from GitHub* downloads the latest release of
  [clawntl/CANable-2.5-firmware-Slcan-and-Candlelight](https://github.com/clawntl/CANable-2.5-firmware-Slcan-and-Candlelight),
  the firmware fork CAN Bench is kept compatible with.
- Downloads use the operating system's certificates, so they also work behind company proxies
  that inspect HTTPS.
- CAN Bench is now licensed under the GNU AGPL v3 or later.

## v0.1.0 (2026-11-21)

- First release: CAN terminal (Candlelight and Slcan, CAN FD), periodic transmit, the Device page
  with device profiles, cards, widgets and sequences, the demo bus, and the firmware updater.
