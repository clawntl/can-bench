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
  main.rs        window setup, command-line flags
  app.rs         the window: CAN Terminal + Firmware pages, periodic list UI
  app/devtab.rs  Device page state: profile, decoded signals, nodes, outputs, commands, sequences
  app/dash.rs    Device page UI: cards in columns, widgets, edit-layout drag and drop, popups, plots
  periodic.rs    TxSpec (what the user typed), the saved periodic list, the Scheduler
  profile.rs     device profiles: TOML schema, expressions, decoder, encoder, command builder,
                 card/widget/layout/sequence definitions and their validation
  script.rs      sequences: the Rhai engine, script functions, measurement windows, reply waiting
  device.rs      adapter discovery and the worker threads (Candlelight, Slcan, demo, firmware tasks)
  photos.rs      adapter photos for the Firmware page (app/assets/adapters, backgrounds removed)
  fwmatch.rs     adapters remembered across DFU mode by serial number (matching is in the crate)
  update.rs      in-app updates from the latest GitHub release (per installation type)
  sim.rs         the --demo bus: two simulated BLDC-Driver nodes
profiles/        device profiles and the profile format reference
tools/           bump_version.py (used by the Release workflow)
packaging/       udev rules, .desktop file and icon (Linux), PKGBUILD (Arch), Inno Setup script (Windows),
                 Info.plist (macOS .app)
docs/            user guide, these notes, screenshots
app/MECHANICS.md protocol constants the adapter code relies on, with sources
```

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
including the Auto test (`--sequence "Auto test" --exit` passes 20/20 against it).

## Screenshots

The images in `docs/images` are made by the app itself on the demo bus:

```sh
cd app
cargo build
P=../profiles/bldc-driver.toml
D=../docs/images
./target/debug/can-bench --demo --open --autopilot --profile $P --device --dark --shot-delay 7500 --screenshot $D/device-dark.png
./target/debug/can-bench --demo --open --autopilot --profile $P --device        --shot-delay 7500 --screenshot $D/device-light.png
./target/debug/can-bench --demo --open --profile $P --device --edit-layout --dark --shot-delay 2500 --screenshot $D/edit-layout.png
./target/debug/can-bench --demo --open --profile $P --device --popup Settings --sequence "Read settings" --node 1 --shot-delay 3000 --screenshot $D/settings-popup.png
./target/debug/can-bench --demo --open --autopilot --profile $P --periodic --shot-delay 4000 --screenshot $D/terminal-light.png
./target/debug/can-bench --firmware --shot-delay 2500 --screenshot $D/firmware.png
```

Point `APPDATA` (Windows) / `HOME` at an empty folder first if you do not want your own periodic
list, theme or firmware folder paths in the pictures.

## Releases

[`.github/workflows/build.yml`](../.github/workflows/build.yml) runs for every push and pull
request: it tests and builds Windows (zip **and** Inno Setup installer), Linux (tar.gz, on Ubuntu
22.04 for an older glibc), the Arch package (`makepkg` in an `archlinux:base-devel` container, then
installed with `pacman -U` as a check) and macOS arm64/x64. Pushes to `main` never publish anything;
pushes to other branches publish their build as a pre-release `test-<branch>` (replaced on every push),
so it can be downloaded without signing in to GitHub. Pre-releases are never "latest": the in-app
updater does not offer them.

To release:

1. Write what changed under `## Unreleased` in [`CHANGELOG.md`](../CHANGELOG.md) (best as you go).
2. Actions tab → **Release** → *Run workflow*, pick **patch**, **minor** or **major** (or *none* to
   release the version in `app/Cargo.toml` as it is).

[`release.yml`](../.github/workflows/release.yml) runs [`tools/bump_version.py`](../tools/bump_version.py)
(raises the version in `app/Cargo.toml` and `Cargo.lock`, turns `## Unreleased` into
`## vX.Y.Z (date)`), commits that to `main`, and calls `build.yml` with the new commit. Because the
tag `vX.Y.Z` does not exist yet, that run's last job publishes the release: the changelog section
as notes, a downloads table, and these files:

| File | Made by |
|---|---|
| `can-bench-<v>-windows-x64-setup.exe` | Inno Setup, [`packaging/windows/can-bench.iss`](../packaging/windows/can-bench.iss) (per-user install by default) |
| `can-bench-<v>-windows-x64.zip`, `-linux-x64.tar.gz`, `-macos-arm64.zip`, `-macos-x64.zip` | the build matrix |
| `can-bench-<v>-1-x86_64.pkg.tar.zst` | [`packaging/arch/PKGBUILD`](../packaging/arch/PKGBUILD), which builds the checked-out repository |
| `SHA256SUMS.txt` | |

`python3 tools/bump_version.py patch` works locally too, if you want to bump in a normal commit.

**Caches:** one Rust cache per target (`Swatinem/rust-cache`, `shared-key`); only `main` saves it,
branches and pull requests restore main's. Tests run with `--release` so they reuse the release
build's compiled dependencies. The Arch job caches cargo's downloads and makepkg's `src/target`.

The **in-app updater** (`update.rs`) reads `releases/latest` of `clawntl/can-bench` and picks the
asset by its file-name ending, so keep the names above. It tells installations apart by where the
program is: `unins000.exe` next to it = Windows installer, under `/usr` = Arch package, inside a
`.app` = macOS bundle, otherwise portable. For the installer it runs the setup with `/VERYSILENT`
(`/CURRENTUSER` or `/ALLUSERS` as before, log in `%TEMP%\can-bench-setup.log`) and exits; the setup
waits until the `CanBench.Running` mutex is gone, replaces the program and starts it again.
Network tests (`cargo test -- --ignored`) download the latest release and the firmware.

macOS builds are ad-hoc signed only (no Developer ID / notarisation), so users have to right-click →
Open the first time.

## Firmware

*Get latest from GitHub* on the Firmware page downloads the `.dfu` assets of the latest release of
[clawntl/CANable-2.5-firmware-Slcan-and-Candlelight](https://github.com/clawntl/CANable-2.5-firmware-Slcan-and-Candlelight)
(`device::FIRMWARE_REPO`), falling back to its `Binary Files` folder when it has no release yet.
That fork has its own release workflow: bumping `FIRMWARE_VERSION` in `Build/GCC_Rules.mk` and
pushing to `main` builds every board with `arm-none-eabi-gcc` and publishes release `vYY.MM.DD`.
