# Development notes

## Building

```sh
cd app
cargo run              # debug build
cargo run --release    # optimised
cargo test             # unit tests (bit timing, Slcan parsing, DfuSe files, periodic scheduler, profiles)
```

Linux needs `pkg-config libudev-dev libxkbcommon-dev libwayland-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libgl1-mesa-dev`.

## Layout

```
app/src/
  main.rs        starts the window (tidy-app)
  app.rs         the window's state and logic, command-line flags
  app/shell.rs   list of pages, status bar, Settings and updates
  app/connection.rs  Connection page: adapter, speed, mode, filter
  app/traffic.rs   Traffic page: trace, ID table, sending, repeated frames
  app/trace.rs     the lines of the trace: limit, search, acknowledgements
  app/firmware.rs  Firmware page
  app/devtab.rs  Device page state: profile, decoded signals, nodes, outputs, commands, sequences
  app/dash.rs    Device page UI: cards in columns, widgets, edit-layout drag and drop, popups, plots
  app/widgets.rs   widgets that lay out others (setting, tabs, section, details) and the strip of values
  app/ink.rs     colours that a profile names, and those of plotted lines
  look.rs        small controls tidy-ui does not have, drawn with its theme
  settings.rs    theme and update options (tidy-store), folder names
  net.rs         HTTP client for firmware downloads
  periodic.rs    TxSpec (what the user typed), the saved periodic list, the Scheduler
  profile.rs     device profiles: TOML schema, expressions, decoder, encoder, command builder,
                 card/widget/layout/sequence definitions and their validation
  script.rs      sequences: the Rhai engine, script functions, measurement windows, reply waiting
  device.rs      adapter discovery and the worker threads (Candlelight, Slcan, demo, firmware tasks)
  photos.rs      adapter photos for the Firmware page (app/assets/adapters, backgrounds removed)
  fwmatch.rs     adapters remembered across DFU mode by serial number (matching is in the crate)
  sim.rs         the --demo bus: two simulated BLDC-Driver nodes
profiles/        device profiles and the profile format reference
tidy.toml        what goes into the installer and the packages, made by tidy-kit's tidy-pack
packaging/       icons and the udev rules
docs/            user guide, these notes, screenshots
app/MECHANICS.md protocol constants the adapter code relies on, with sources
```

### The look: tidy-kit

[tidy-kit](https://github.com/clawntl/tidy-kit) is shared by all our apps, so that they look and work alike:

| Crate | Does here |
|---|---|
| `tidy-ui` | theme, fonts, sidebar, status bar, cards, buttons, fields, dialogs |
| `tidy-app` | the window, the `CanBench.Running` mutex, `--screenshot` |
| `tidy-store` | `settings.json` and where files are kept |
| `tidy-update-ui` | Settings → Updates, installing an update for each way of installing |
| `tidy-pack`, `tidy-setup` | the release files and the Windows installer |

No colours, fonts or sizes in the pages: a test in `main.rs` checks it. What the kit lacks (ticks, sliders
with units, number fields, tags, banners, floating windows) is in `look.rs`, drawn from the kit's theme.
Popups and questions of the Device page are floating windows, not the kit's dialogs: a dialog blocks
the page behind it, and **STOP** must stay within reach.

`cargo update -p tidy-ui` takes the newest kit from its `main`. To build against a local checkout, use a
`[patch]` in `app/.cargo/config.toml` (not committed), like for the protocol crate.

### Protocol crate

The code that talks to the adapters is the crate `canable25` in the firmware repository
([`Rust/`](https://github.com/clawntl/CANable-2.5-firmware-Slcan-and-Candlelight/tree/main/Rust)), so a
firmware protocol change and the host code for it are made and tested together there:

```
canable25::
  candle    Candlelight / gs_usb + extended CANable 2.5 protocol over USB (nusb)
  slcan     Slcan ASCII protocol over the serial port
  dfu       DfuSe flashing through the STM32 ROM bootloader; dfufile: .dfu file parser
  boards    what each board can do (CAN FD, max bitrate, BOOT0, channels), mirrors Firmware/settings.h
  fwmatch   which firmware file fits an adapter, board name aliases, serial-number key
  can       CanFrame, hex parsing, host filters; timing: bit-timing search (baud + sample point)
```

`app/Cargo.toml` takes it from git, pinned with `rev` to a commit on the firmware's `main`, so builds don't
depend on a branch. After a change there, set the new `rev` and run `cargo update -p canable25`. To build
against a local checkout of the firmware repository, add a
`[patch]` in `app/.cargo/config.toml` (not committed) as its `Rust/README.md` shows.

## Threads

The window never talks to USB directly. Opening an adapter starts one worker thread
(`device::open`) that owns the connection:

```
 window (egui)                     adapter thread
 ─────────────                     ──────────────
 Cmd::Send(frame)          ───▶    write to adapter
 Cmd::SetPeriodic(jobs)    ───▶    Scheduler: sends due frames itself
 Cmd::Identify / Raw / Close ─▶
                           ◀───    Ev::Rx / Tx(frame, tag) / Echo / Error / Busload / Opened / Closed
```

Periodic rows and Device outputs are both just `Job`s in that thread's `Scheduler`, so their timing
does not depend on the window repainting (which stops while it is minimised). The `tag` on each
`Ev::Tx` tells the window which row or output sent the frame (outputs use tags from `OUTPUT_TAG`).
`Scheduler::set` keeps a job's phase when only its data changes (dragging a slider), and skips
missed slots instead of sending a burst after a stall.

Decoding happens in the window thread (`DevState::on_frame`), for received and sent frames.

A running **sequence** has a third thread (`script::spawn`), with its own Rhai engine:

```
 sequence thread                    window                          adapter thread
 ───────────────                    ──────                          ──────────────
 send(cmd) ──── Cmd::Send ───────────────────────────────────────▶ write
     waits on a Waiter  ◀── Shared::feed (every decoded frame) ◀── Ev::Rx
 measure(ms): a Window in Shared, filled by the same feed
 drive/release/stop/log/confirm ── ScriptEv ──▶ poll_dev() applies them (outputs, log, dialogs)
```

`Shared` (in an `Arc<Mutex>`) holds the latest values, heartbeats, slider values, open measurement
windows and reply waiters. Blocking script functions sleep in small steps and check the abort flag,
and Rhai's `on_progress` hook stops loops, so Esc / Abort end a script within a few milliseconds.
Note that frames reach `Shared` through the window thread, so a sequence only sees new data while
the window is updating (it is, whenever the adapter delivers frames).

## Device profiles

`profile.rs` compiles the TOML once on load: expressions are parsed, types checked, and an index
`(ext, id) → [(message, node)]` is built by evaluating every message's ID for every node in
`[nodes].range`. Decoding a frame is then one hash lookup; a frame shared by several nodes
(BLDC-Driver's current frame) decodes once per node. `encode_output` does the reverse, grouping
driven nodes by ID and filling undriven nodes' slots with the signal `default`.

Cards and widgets (`CardDef`, `WidgetDef`) are deserialised as they are and checked once by
`validate_ui`: every signal key, placeholder, output, command, sequence and card a widget refers to
must exist, so typos are load errors rather than empty widgets. Card `instances` are expanded into
separate cards. The page draws them in `dash.rs`; `Edit layout` changes `DevState::layout` and
**Save to profile** rewrites only the `[layout]` table with `toml_edit`, keeping comments.

The format reference is [`profiles/README.md`](../profiles/README.md); keep it in step with the
`*Def` structs in `profile.rs`. Unit tests load `profiles/bldc-driver.toml` (and syntax-check its
sequences) and every complete example in the README, so a broken example fails `cargo test`.

The `--demo` simulator (`sim.rs`) implements enough of BLDC-Driver to run the whole profile,
including the Auto test (`--sequence "Auto test" --exit` passes 21/21 against it).

## Screenshots

The images in `docs/images` are made by the app itself on the demo bus:

```sh
cd app
cargo build
P=../profiles/bldc-driver.toml
D=../docs/images
X="./target/debug/can-bench --demo --open --profile $P"
$X --autopilot --device --dark --after 7.5 --screenshot $D/device-dark.png
$X --autopilot --device --look light --after 7.5 --screenshot $D/device-light.png
$X --device --edit-layout --dark --after 2.5 --screenshot $D/edit-layout.png
$X --device --popup Settings --look light --after 4 --screenshot $D/settings-popup.png
$X --device --popup Firmware --dark --after 4 --screenshot $D/firmware-popup.png
$X --autopilot --periodic --look light --after 4 --screenshot $D/traffic-light.png
$X --autopilot --periodic --dark --after 4 --screenshot $D/traffic-dark.png
./target/debug/can-bench --demo --look light --after 2 --screenshot $D/connection-light.png
./target/debug/can-bench --demo --firmware --board WeActStudioV2 --mcu STM32G431 --look light --after 2.5 --screenshot $D/firmware.png
```

Point `APPDATA` (Windows) / `HOME` at an empty folder first if you do not want your own periodic
list, theme or firmware folder paths in the pictures. The Traffic pictures need a few repeated frames in it, the
Firmware picture the downloaded files.

## Releases

[`.github/workflows/build.yml`](../.github/workflows/build.yml) calls
[tidy-kit's workflow](https://github.com/clawntl/tidy-kit/blob/main/.github/workflows/app.yml). For every push
and pull request it tests the app and makes all release files for Windows, Linux (on Ubuntu 22.04 for an older
glibc) and macOS arm64/x64; they are in the run's artifacts. That never publishes anything.

To release:

1. Write what changed under `## Unreleased` in [`CHANGELOG.md`](../CHANGELOG.md) (best as you go).
2. Actions tab → **Build** → *Run workflow*, pick **patch**, **minor** or **major** (or *none* to
   release the version in `app/Cargo.toml` as it is).

That raises the version in `app/Cargo.toml` and `Cargo.lock`, turns `## Unreleased` into
`## vX.Y.Z (date)`, commits that to `main` and publishes the release with the changelog section as notes and
these files:

| File | For |
|---|---|
| `can-bench-<v>-windows-x64-setup.exe` | Windows, installer (`tidy-setup`), per user by default |
| `can-bench-<v>-windows-x64.zip`, `-linux-x64.tar.gz`, `-macos-arm64.zip`, `-macos-x64.zip` | portable, macOS |
| `can-bench-<v>-1-x86_64.pkg.tar.zst` | Arch Linux, CachyOS |
| `can-bench_<v>_amd64.deb` | Debian, Ubuntu |
| `SHA256SUMS` | |

What goes into them is in [`tidy.toml`](../tidy.toml); its `id`, `inno` and the mutex must not change, or
updates no longer find the installed version. Up to 0.3.9 the installer was Inno Setup's: `inno` lets the new
one take over such an installation, but those versions start it with options it does not know, so
their users have to run it once themselves.

The network test (`cargo test -- --ignored`) downloads the latest firmware release.

macOS builds are ad-hoc signed only (no Developer ID / notarisation), so users have to right-click →
Open the first time.

## Firmware

*Get latest from GitHub* on the Firmware page downloads the `.dfu` assets of the latest release of
[clawntl/CANable-2.5-firmware-Slcan-and-Candlelight](https://github.com/clawntl/CANable-2.5-firmware-Slcan-and-Candlelight)
(`device::FIRMWARE_REPO`), falling back to its `Binary Files` folder when it has no release yet.
That fork has its own release workflow: bumping `FIRMWARE_VERSION` in `Build/GCC_Rules.mk` and
pushing to `main` builds every board with `arm-none-eabi-gcc` and publishes release `vYY.MM.DD`.
