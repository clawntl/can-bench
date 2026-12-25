# CAN Bench user guide

- [Installing](#installing)
- [Finding your way](#finding-your-way)
- [Updating CAN Bench](#updating-can-bench)
- [Connecting an adapter](#connecting-an-adapter)
- [CAN Terminal page](#can-terminal-page)
- [Periodic transmit](#periodic-transmit)
- [Device page](#device-page)
- [Firmware Update page](#firmware-update-page)
- [Keyboard and command line](#keyboard-and-command-line)
- [Where files are stored](#where-files-are-stored)
- [Troubleshooting](#troubleshooting)

---

## Installing

Download the file for your system from the [Releases](https://github.com/clawntl/can-bench/releases) page.

| System | File | First start |
|---|---|---|
| Windows | `can-bench-…-windows-x64-setup.exe` | Run the installer (no admin rights needed; *install for all users* is offered too), then start CAN Bench from the Start menu |
| Windows, portable | `can-bench-…-windows-x64.zip` | Unpack, run `can-bench.exe` |
| Arch Linux / CachyOS | `can-bench-…-x86_64.pkg.tar.zst` | `sudo pacman -U can-bench-*.pkg.tar.zst` — installs the program, a menu entry and the udev rules; replug the adapter |
| Debian / Ubuntu | `can-bench_…_amd64.deb` | `sudo apt install ./can-bench_*.deb`, the same as for Arch |
| Other Linux (x64) | `can-bench-…-linux-x64.tar.gz` | Unpack, install the udev rules (below), then run `./can-bench` |
| macOS (Apple Silicon / Intel) | `can-bench-…-macos-arm64.zip` / `…-macos-x64.zip` | The app is not notarised: right-click **CAN Bench.app → Open** the first time |

**Coming from version 0.3.9 or older with the Windows installer?** That version cannot start the new
installer by itself: download it once from the Releases page and run it. It updates your installation in
its folder and keeps your settings. Later updates work from inside CAN Bench again.

### Drivers and permissions

| | Candlelight firmware | Slcan firmware | Firmware update (DFU) |
|---|---|---|---|
| **Windows** | WinUSB (installed by the CANable firmware updater or [Zadig](https://zadig.akeo.ie)) | COM port, no driver | WinUSB for `0483:DF11` |
| **Linux** | udev rule. CAN Bench detaches the kernel `gs_usb` driver while it has the adapter open | `/dev/ttyACM*`: udev rule, or be in the `dialout` group | udev rule |
| **macOS** | none | `/dev/cu.usbmodem*` | none |

Linux udev rules (from the download, or [`packaging/linux/60-can-bench.rules`](../packaging/linux/60-can-bench.rules)):

```sh
sudo cp 60-can-bench.rules /etc/udev/rules.d/
sudo udevadm control --reload && sudo udevadm trigger
# then unplug and replug the adapter
```

## Finding your way

The list at the left has the pages: **CAN Terminal**, **Device** and **Firmware Update**, and **Settings**
at the bottom. The bar at the bottom of the window is there on every page: whether the adapter is open and
the state of the bus, frames received, sent and acknowledged, the bus load, and the running sequence.

**Settings → General** has the theme (*System* follows the light or dark mode of your desktop) and the
folder with the firmware files; **Settings → Updates** has the updates of CAN Bench.

## Updating CAN Bench

CAN Bench asks GitHub for the latest release when it starts. When there is a newer one, **Settings** in the
list at the left gets a dot. **Settings → Updates** shows what is new and installs it, checks by hand,
switches off the check at start, offers previews if you want them, and can install a certain version, also
an older one. Everything that is sending stops first. What happens depends on how CAN Bench was installed:

| Installed with | What Install does |
|---|---|
| Windows installer | Runs the new installer silently; CAN Bench closes and starts again |
| Windows zip / Linux tar.gz | Replaces `can-bench(.exe)` in its folder, then **Restart now** |
| Arch / CachyOS and Debian / Ubuntu packages | Installs the new package with `pkexec pacman` or `apt-get` (asks for your password), then **Restart now** |
| macOS | Replaces `CAN Bench.app`, then **Restart now** |

If the folder is not writable (for example a zip unpacked into `Program Files`), use the release page instead.
`--no-update-check` skips the check at start for one run.

## Connecting an adapter

1. Plug in the CANable 2.5 adapter and click the round arrow next to the list if it is not there.
2. Set the **nominal baudrate and sample point** (for CAN FD also the data rate). CAN Bench calculates
   the bit timing for the adapter's clock; if the exact sample point is not possible it tells you
   what it uses.
3. Choose the **mode**: *Normal*, *Silent* (listen only, no ACK — safe for sniffing a running bus),
   *Loopback internal* (no bus needed) or *Loopback external*.
4. Click **Open**. The adapter's details (board, firmware, timing) appear in purple in the trace.

Settings are locked while the adapter is open; close it to change them.

## CAN Terminal page

![CAN Terminal with the periodic list and decoded trace](images/terminal-light.png)

**Trace colours:** blue = sent, green = received, olive = sent and acknowledged by another node
(echo), purple = adapter information, orange/red = warnings and bus errors.

**The controls follow the adapter.** For an adapter with the CANable 2.5 firmware, the line under the
page's title names the board and its limits (e.g. *WeAct Studio v2: CAN FD up to 5M baud*). Options the
board does not have are hidden or greyed out: the 120 Ω termination switch (no current board can switch
it by software), CAN FD on classic-only boards, data bitrates above the transceiver's limit. Adapters with
other firmware show every option.

- **Decoded frames.** With a [device profile](#device-page) loaded, frames are followed by
  `⇒ message n: signal=value …`. Turn this off with *Decode in trace* on the Device page.
- **Live ID table** shows one row per ID with the latest data, count and measured period.
- **Hide repeats** shows each identical frame only once. **Pause** freezes the trace (counters keep running).
- **Start logging** writes everything to a text file as it happens; **Save trace** saves what is on screen.
- **Comment** inserts a marker line, handy for "motor started here" notes in a log.
- **Host filter**: up to 8 `ID,mask` pairs; the adapter then only passes matching IDs to the PC.
- **Slcan command** (Slcan adapters only): send raw Slcan text commands.

**Sending:** type the ID in hex (3 digits = 11-bit, more = 29-bit) and the data bytes, then **Send** or Enter.

## Periodic transmit

Click **Periodic** in the Send bar to open the list.

- **Add from the Send bar** copies the current ID/data/flags into a new row.
- Tick **On** to start a row. Each row has its own interval (1 ms – 60 s) and counts what it sent.
- The arrow at the end of a row copies it back into the Send bar; the cross deletes it.
- **Esc stops every row** (and every Device output), wherever you are in the window.
- Timing runs in the adapter thread, not in the window, so it keeps going while CAN Bench is minimised.
  With Slcan adapters expect a few ms of jitter, with Candlelight about 1 ms.
- The list is saved automatically. Rows always start **off** after CAN Bench restarts.

## Device page

![Device page: two BLDC-Driver motor cards, STOP, plots and the event log](images/device-light.png)

The Device page is built from a **device profile** — a `.toml` file describing your protocol and
the page itself (see the [profile reference](../profiles/README.md)). Load one with **Load profile**;
CAN Bench remembers it. **Reload** re-reads the file after you edit it. **Apply** next to the bus
settings copies the profile's bitrate to the CAN Terminal page (while the adapter is closed).
**FD frames** sends the profile's commands, outputs and sequence frames as CAN FD with bit-rate switch
while the adapter is open in CAN FD mode (*Sent as classic CAN* next to it says when the adapter is open in classic mode, where
they stay classic). It starts as the profile's `fd_frames` says.

The page is a set of **cards** in columns. What a card shows depends on the profile — the BLDC-Driver
example has one card per motor (node chosen in the card's title), a "Both" card with STOP, a plot
card and a log. Typical pieces:

- **Status** — online/offline, state badges, flag chips, large readouts, values that turn grey when
  they stop arriving and red when they are in alarm.
- **Sliders** — tick **Send** to transmit the value every period; presets set it with one click.
  Unticking Send, **STOP** or **Esc** sends the profile's stop value once (for example 0 A).
  *Link* makes all cards' sliders move together.
- **Buttons** — commands (their argument boxes sit next to them; replies, refusals and timeouts go to
  the log), **sequences** (scripted tests, e.g. *Auto test*, with PASS/FAIL lines and a summary),
  and windows such as *Settings…*. Buttons that need it ask before acting.
- **Plots** — scrolling plots of chosen signals, one colour per card.
- **Log** — command replies, test results, state changes the profile marks with `log_changes`, and
  nodes going offline/online. **Copy log** copies every line to the clipboard; right-click a line for
  **Copy line** (the whole line, also when it is cut off with "…").
- **Bus** — frame counters, bus errors, nodes heard, the running sequence, and a warning when another
  node sends the same ID as your output (two controllers fighting).

Collapse a card with the arrow before its title. Without cards in the profile you get the built-in cards: Nodes, Outputs,
Commands, Sequences, Signals (tick values to plot them), Plot (with CSV export) and Log.

### Arranging the page

![Edit layout mode](images/edit-layout.png)

Click **Edit layout**. Drag cards by their dots to another place or column, drag the bars between columns
to change their widths, add or remove columns, hide cards with the cross and bring hidden or built-in
cards back from the list in the bar above. **Save to profile** writes the arrangement into the profile's `[layout]`
section (the rest of the file is kept); **Done** keeps it for this session; **Cancel** undoes.

### Sequences

A sequence runs as a script in the background; the page shows its name and progress and an **Abort** button.
**Esc**, **STOP** and **Abort** end it, and an aborted sequence always stops every output. A sequence can
ask you something (*OK / Cancel*), wait for you to do something ("unplug the CAN cable now…"), and
change the node of the card it was started from (e.g. after you renumber a board).

**No hardware?** Start CAN Bench with `--demo`: the adapter list gets a *Demo bus* with two simulated
BLDC-Driver boards. Open it and load `profiles/bldc-driver.toml` — everything above works, including
the Auto test.

![Settings window](images/settings-popup.png)

A profile can open windows from a card (*Settings…*, *Firmware…* in the BLDC-Driver profile). The
BLDC-Driver **Settings** window reads the board's settings when it opens and lists each one with its
value now, an input that starts from that value (a drop-down where there is a fixed set of choices),
and **Set**; the last column says when a change takes effect. **Firmware** shows the board, firmware
and bootloader versions and updates the firmware over CAN with a progress bar.

![Firmware window](images/firmware-popup.png)

## Firmware Update page

![Firmware Update page](images/firmware.png)

1. **Adapter:** pick the adapter and click **Enter DFU mode**. (Already in DFU mode, e.g. booted with
   the BOOT button? It is listed as *STM32 bootloader*.)
2. **Firmware file:** click **Get latest from GitHub**, or **Add file** for a `.dfu`/`.bin`.
   *Get latest* downloads the `.dfu` files of the latest release of
   [clawntl/CANable-2.5-firmware-Slcan-and-Candlelight](https://github.com/clawntl/CANable-2.5-firmware-Slcan-and-Candlelight/releases),
   the CANable 2.5 firmware CAN Bench is developed and tested with.
   **The right file is selected for you:** when the adapter runs a CANable 2.5 firmware, CAN Bench
   reads its firmware type, board and processor as soon as you open this page (while the adapter is
   not open on the CAN Terminal page), selects the matching file and says so above the list. The
   adapter is remembered by its serial number, so it is still recognised after *Enter DFU mode*,
   and the next time you use it. Files for the same board with the other firmware type are marked
   *Fits (other type)*: Slcan = COM port, Candlelight = USB. Choosing a file
   yourself always wins; a warning appears if it is not made for the detected board or processor.
   An adapter that was already in DFU mode when CAN Bench first saw it (BOOT button) cannot be
   recognised: pick the file for your board yourself.
3. Click **Flash firmware**. The flash is erased, written and verified, then the adapter restarts.
   If the selected file came from an older firmware release than the latest one on GitHub, CAN Bench
   asks first: **Download and flash** gets the new release and flashes the same file from it;
   **Flash this file anyway** keeps the old one.

The STM32 ROM bootloader cannot be overwritten, so a failed update can simply be repeated.
**Back up firmware** reads the current flash into a file first, if you want to be able to go back.
**Disable pin BOOT0** stops boards with a floating BOOT0 pin from starting in DFU mode by themselves.

## Keyboard and command line

| Key | Action |
|---|---|
| **Esc** | Stop all periodic rows, Device outputs (they send their stop values) and the running sequence |
| **Enter** | In the Send bar / Slcan box / Comment box: send |

| Option | Meaning |
|---|---|
| `--demo` | Add the simulated *Demo bus* adapter |
| `--profile FILE` | Load a device profile at start |
| `--open` | Open the selected adapter at start |
| `--sequence NAME [--node N]` | Run a sequence once the adapter is open and the node has been heard (up to 3 s), so the script sees its status (node: default the first card's) |
| `--command NAME [--node N]` | Send one command the same way; with `--exit` it prints the reply and the exit code says whether it was accepted (0) or refused / not answered (1) |
| `--arg NAME=VALUE` | With `--sequence` / `--command`, repeatable: sets that argument (a number, or a drop-down's text: `--arg battery_type=Li-Ion`). An unknown name or a value out of range stops with exit code 2, and so does an adapter that is not open 5 s after the start |
| `--exit` | With `--sequence` / `--command`: print the results and quit; exit code 0 = all checks passed, 1 = failed or aborted. Handy for a test station: `can-bench --profile p.toml --open --sequence "Auto test" --node 1 --exit` |
| `--file PATH` | With `--sequence`: the file a sequence's `pick_file` would ask for (for example the firmware image of **Update firmware**) |
| `--yes` | With `--sequence`: answer OK to every question the sequence asks (`confirm`) |
| `--device`, `--firmware`, `--settings`, `--periodic` | Start on the Device page / Firmware page / Settings / with the periodic list open |
| `--look light`, `--look dark` | The theme for this run (`--dark` still works) |
| `--no-update-check` | Do not ask GitHub for a new CAN Bench version at start |
| `--updates` | Start on Settings → Updates and check for a new version |
| `--edit-layout`, `--popup TITLE` | Start in Edit layout mode / with a popup card open (used for these screenshots) |
| `--screenshot FILE [--after SECONDS] [--click X,Y]` | Save a picture of the window and quit, without showing it. Clicks first if asked to (repeatable). `--shot-delay MS` still works |
| `--autopilot` | Scripted demo session (with `--demo --profile profiles/bldc-driver.toml --open`) |

On Windows CAN Bench is a windowed program, so PowerShell neither waits for it nor shows its output.
For a test station, start it like this to wait, capture the report and get the exit code:

```powershell
$p = Start-Process .\can-bench.exe -ArgumentList '--profile','bldc-driver.toml','--open','--sequence','Auto test','--node','1','--exit' -Wait -PassThru -RedirectStandardOutput result.txt
$p.ExitCode
```

## Where files are stored

| | Folder |
|---|---|
| Windows | `%APPDATA%\CanBench` |
| macOS | `~/Library/Application Support/CanBench` |
| Linux | `$XDG_DATA_HOME/CanBench` or `~/.local/share/CanBench` |

It holds `Firmware/` (downloaded and added firmware files), `periodic.json` (the periodic list),
`profile.txt` (the last device profile) and `adapters.txt` (adapters seen on the Firmware page, to recognise them in DFU mode). The Device page layout is stored in the
profile itself when you save it. The theme and the update options are in `settings.json`, in the same folder
(on Linux in `~/.config/CanBench`). The first time, they are taken from the `theme.txt` and
`update-check.txt` of older versions. The Windows uninstaller deletes the folder.

## Troubleshooting

| Problem | Try |
|---|---|
| Linux: "permission denied" when opening | The udev rules are missing or old: install `60-can-bench.rules` (the Arch package does), delete an old `/etc/udev/rules.d/99-can-bench.rules`, run `sudo udevadm control --reload && sudo udevadm trigger`, replug the adapter. |
| Adapter not listed | Click the round arrow next to the list. Windows: Candlelight needs the WinUSB driver. Linux: install the udev rules and replug. |
| "Cannot claim the adapter" | Another program (or another CAN Bench window) has it open. On Linux, check nothing else uses `can0`. |
| Frames are sent but never acknowledged (no olive echo) | No other node on the bus, wrong baudrate, missing 120 Ω termination, or the adapter is in Silent mode. |
| "Bus off" / error passive | Wrong baudrate or sample point, missing termination, CAN-H/CAN-L swapped. |
| Profile does not load | The red message names the message, signal and field. Unknown keys are errors — check spelling. |
| A sequence says "Open the adapter…" | Sequences need the adapter open on the CAN Terminal page. |
| A node shows *missing* | Its heartbeat message did not arrive within `timeout_ms`; check `[nodes].heartbeat` names the right message. |
| Periodic frames stall | The adapter's Tx buffer is full: no node is acknowledging, or the bus is overloaded (see Busload). |
