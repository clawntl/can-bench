# Changelog

Write changes under **Unreleased** as you make them. Releasing (Actions → Build → Run workflow)
turns that heading into the new version, and the section becomes the release notes on GitHub.

## Unreleased

- **New look**, shared with our other apps: a list of pages at the left, one bar with the adapter's state at
  the bottom of every page, and light and dark colours that can follow your desktop.
- **Settings** has the theme, the firmware folder and the updates. Updates can also offer previews or
  install a certain version.
- **New pages.** *Connection* has the adapter and how the bus is. *Traffic* has the trace, now in columns and with a
  search, one line per ID, and sending and repeating frames at the right. Right-click a line to send one like it.
  *Firmware* shows the files that fit your adapter first, and one button for the next step.
- **Device page:** settings windows are calm lines in tabs. A **Set** button is there only for what you changed,
  next to the value the board has now, and a bar at the bottom says what is not saved. Cards have their main
  buttons in the title, values with small curves, and details that stay out of the way. Plots show the latest
  values; click a name to hide its line. **Stop all** is always at the top.
- **Device profiles** can use all of that: new widgets `setting`, `tabs`, `section`, `details` and `values`, a
  `header` and `footer` for cards, `icon` and `primary` for buttons, `only_set` for flags. Profiles you have keep
  working; the bundled BLDC-Driver profile now needs this version.
- The bus load is in the bar at the bottom instead of the trace (and in the log file, as before).
- New: a **Debian / Ubuntu** package.
- **Windows installer:** it is a new one. Versions up to 0.3.9 cannot start it by themselves: download
  `can-bench-…-windows-x64-setup.exe` once and run it. It updates your installation and keeps your settings.

## v0.3.9 (2026-12-12)

- **Tidier settings windows.** Command and sequence arguments can have a label, a unit, a number of
  decimals, a scale (enter mH, send H) and a drop-down of `choices`, and can start from the device's
  current value (`from`). New widgets: `grid` (aligned columns), `inputs` (an argument row without its
  button) and `progress`; scripts report progress with `progress(done, total, text)`; a popup can run
  a sequence when it opens (`on_open`).
- The bundled BLDC-Driver profile uses them: the **Settings** window is one table (value now, new value,
  Set, when it applies) with drop-downs for the direction, battery and anti-cogging, units everywhere,
  and it reads the settings when it opens. Firmware updates moved to their own **Firmware…** window
  with a progress bar. New sequences: **Settings report** (everything stored, in words, plus one line
  for scripts) and **Both motors test**.
- **Command line:** `--arg NAME=VALUE` sets a sequence's arguments, `--command NAME` sends a single
  command, and `--sequence` / `--command` wait until the node has been heard before starting. With
  `--exit`, a run whose adapter does not open quits after 5 s with exit code 2 instead of waiting.
- **Fixed:** sequences started with `--sequence` saw no status yet, so ones that check the state
  first (Anti-cogging calibration) refused with "start FOC first".
- **Fixed:** the BLDC-Driver profile showed "firmware: press Info" even after Info for models with
  short names (it now reads every name page).

## v0.3.8 (2026-12-11)

- **Files and bulk data in sequences.** New script functions `pick_file`, `read_file`, `crc32` and
  `send_bytes` let a sequence send a file over the bus, for example a firmware image to a bootloader.
  `--file PATH` and `--yes` run such a sequence from the command line without questions.
- **Fixed: frames were dropped when the adapter's send queue was full.** Candlelight adapters now keep
  the frames waiting and send them as soon as there is room.
- The bundled BLDC-Driver profile is now the current one (protocol 11, firmware 1.12): **Update
  firmware…** updates a board over CAN or CAN FD through its CAN bootloader, and the Info sequence shows
  the board ID and bootloader version.

## v0.3.7 (2026-12-11)

- **Copy from the Device page log.** **Copy log** (next to Clear log) copies every line with its time
  to the clipboard; right-click a line for **Copy line**, which copies the whole line even when it is
  cut off with "…".
- The bundled BLDC-Driver profile is now the current one (protocol 10, firmware 1.11): motor identification
  (**Identify motor…**) and the motor's settings, and the battery type "DC supply" / "not set".

## v0.3.6 (2026-12-11)

## v0.3.5 (2026-12-11)

- **CAN FD frames from device profiles.** With the adapter open in CAN FD mode, commands, outputs and
  sequence frames can go out as CAN FD with bit-rate switch: `fd_frames` in the profile's `[bus]` (on by
  default when it sets `data_bitrate`), the **FD frames** switch on the Device page, or `fd_frames(on)`
  in a sequence. Sequences can read the format a device answers in with `rx_format(message, node)`.
- The bundled BLDC-Driver profile is now the current one (protocol 9, firmware 1.9): battery, anti-cogging
  and settings, and CAN FD at 1 / 5 Mbit/s.

## v0.3.4 (2026-12-11)

- **Fixed: Candlelight adapters stopped sending after the bus had no other node for a moment**
  (CAN cable unplugged, the other node off or rebooting). The adapter drops frames that get no ACK for
  500 ms, and CAN Bench kept waiting for their echoes, so it reported "Tx buffer is full" and sent
  nothing more until the adapter was closed and opened again. Frames not echoed within 600 ms now count
  as dropped, and the log says so.

## v0.3.3 (2026-12-11)

- **Fixed: `--profile` on the command line now uses the profile's bus settings.** With `--open` (or
  `--sequence … --exit`) the adapter opened at the 500k default, so a 1 Mbit/s device such as
  BLDC-Driver was never heard and every frame errored.

## v0.3.2 (2026-12-11)

- **Fixed: flag chips, badges and online tags no longer break up when a row runs out of room.**
  A `flags` widget with many flags squeezed its last chip into a narrow column, one letter per
  line; a chip that doesn't fit now moves to the next line whole.

## v0.3.1 (2026-12-02)

- **Slcan: sending no longer fails after a short delay** of the computer ("Write failed: The semaphore timeout
  period has expired" on Windows): a write may now take up to 1 s instead of 5 ms.

## v0.3.0 (2026-12-02)

- **Fixed: flashing failed with "Bootloader error: ?"** on STM32G4 adapters such as the WeAct Studio
  v2 (Windows and Linux). CAN Bench sent the firmware in blocks larger than the STM32 bootloader takes;
  it now uses the block size the bootloader reports. Verifying after flashing and *Back up firmware* failed
  after the first block ("endpoint stalled"); they now read the flash the way the bootloader expects.

- **Fixed: firmware downloaded from GitHub was not matched to the adapter.** GitHub stores the files
  with dots instead of spaces ("Candlelight2.5.-.WeActStudioV2.-.STM32G431.dfu"), so the board and
  processor were not recognised: no automatic selection, no photo. Files are now saved under their
  proper names, and files already downloaded are recognised too.

- The code that talks to the adapters now comes from the firmware repository (Rust crate
  `canable25`), so CAN Bench and the CANable 2.5 firmware cannot drift apart. No change in use.

- The Adapter, Bus speed and Options boxes on the CAN Terminal page are the same height.

- Empty progress bars (firmware *Idle*, busload 0 %) no longer show a small filled stub.

- **Flashing warns about old firmware.** When the downloaded firmware files are older than the latest
  release on GitHub, *Flash firmware* offers to download the new release and flash that instead.
- **Firmware Update page without scrolling.** The steps are shown in a strip across the top instead of a
  *How it works* box. The BigTreeTech U2C photo shows its
  white connector again, and WeAct Studio v2 has a new photo.
- **Clearer updates.** The header shows the CAN Bench logo; the version button reads
  *ⓘ vX.Y.Z · Updates*, and its window is laid out more clearly with readable release notes. When a new
  version is out, the window opens by itself when CAN Bench starts.

- **Adapter photos on the Firmware Update page.** Each firmware file shows a photo of the adapters it
  is for (hover for all of them), and the left side shows your adapter, or the adapters the selected
  file is for, so you can compare with the one in your hand. Boards without a photo yet show a
  placeholder.

- **Controls follow the adapter.** For adapters with the CANable 2.5 firmware, CAN Bench knows the
  board from its USB name and shows it under the adapter list (e.g. "WeAct Studio v2 · CAN FD up to
  5M baud"). It hides the termination switch on boards without a software switch (all current ones),
  disables CAN FD on classic-only boards (BigTreeTech U2C), offers only data bitrates the transceiver
  can do, and shows *Disable pin BOOT0* only on boards that need it. Settings the adapter cannot do are
  refused with a clear message before opening.
- **Windows: CAN Bench has its icon** in Explorer, the taskbar, the title bar and the installer; macOS
  app bundle too.

- Adapters with the CANable 2.5 firmware are now called just that ("CANable 2.5") in the adapter
  details, and messages about the extended protocol no longer name a person or company.

- **Firmware Update page selects the right firmware for you.** It reads the adapter's firmware
  type, board and processor when you open the page, pre-selects the matching file, and still knows
  the adapter after *Enter DFU mode* (it is recognised by its serial number). Files for the other
  firmware type that fit the board are marked, and a warning appears if the chosen file is for a
  different board or processor. Before, *matches your adapter* never appeared for boards whose
  name has spaces, such as WeAct Studio v2.

- **Linux: adapters could not be opened ("permission denied")**, also with the Arch package. The
  udev rule file is now `60-can-bench.rules`: as `99-…` it ran after systemd hands out access to
  the logged-in user, so it had no effect. If you copied `99-can-bench.rules` to
  `/etc/udev/rules.d/` yourself, delete it and install the new file. When Linux refuses access,
  CAN Bench now says what to do.
- **Firmware update failed with "Bootloader error: ?"** (seen on Windows with a WeAct Studio v2).
  The last block of a firmware file is now padded to a multiple of 8 bytes, as STM32G0/G4 flash is
  written in 8-byte steps, and bootloader errors now name the step, the address and the
  bootloader's status codes.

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
