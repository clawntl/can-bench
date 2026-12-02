# CAN Bench

Native CAN bus terminal, device dashboard and firmware updater for CANable 2.5 adapters
(Candlelight over USB, Slcan over serial). Rust + egui/eframe. Windows, Linux (incl. Arch /
CachyOS package) and macOS. Licensed AGPL-3.0-or-later.

## Build and test

All Rust code lives in `app/` (not the repo root):

```sh
cd app
cargo build                          # debug
cargo test --release --locked        # what CI runs; --locked: keep Cargo.lock in sync
cargo test -- --ignored              # network tests: GitHub releases of the app and firmware
cargo run -- --demo                  # simulated "Demo bus" adapter, no hardware needed
```

Linux needs `pkg-config libudev-dev libxkbcommon-dev libwayland-dev libxcb-render0-dev
libxcb-shape0-dev libxcb-xfixes0-dev libgl1-mesa-dev` (and `libxkbcommon-x11` at run time).
To check Windows-only code from Linux: `cargo check --target x86_64-pc-windows-gnu`
(needs `gcc-mingw-w64-x86-64`).

To see a UI change, take a screenshot instead of guessing (headless: wrap in `xvfb-run -a`):
`./target/debug/can-bench --demo --open --profile ../profiles/bldc-driver.toml --device --shot-delay 3000 --screenshot out.png`.
Other start flags (`--firmware`, `--updates`, `--dark`, `--popup`, …) are listed in
`docs/user-guide.md`; the commands that make `docs/images` are in `docs/development.md`.

## Layout

See `docs/development.md` for the full map and the thread model. Key points:

- `app/src/app.rs` is the window (Terminal + Firmware pages, header, Updates window);
  `app/src/app/devtab.rs` + `dash.rs` are the Device page.
- The window never touches USB: `device.rs` runs one worker thread per open adapter
  (`Cmd` in, `Ev` out). Periodic frames are scheduled in that thread (`periodic.rs`).
- **Protocol code is not in this repo**: it is the crate `canable25` in the firmware fork's `Rust/`
  (git dependency in `app/Cargo.toml`, pinned with `rev` to a commit on its `main`, never to a branch): `candle`, `slcan`, `dfu`, `dfufile`,
  `boards`, `fwmatch`, `can`, `timing`. `main.rs` imports these modules, so `crate::candle` etc. still
  work. Change them there, then set the new `rev` in `app/Cargo.toml` and run `cargo update -p canable25` here (to build against a local checkout,
  see the crate's `Rust/README.md`). Protocol constants and their sources: `app/MECHANICS.md`.
- `profile.rs` = device profile TOML schema/decoder; its reference is `profiles/README.md` —
  keep them in step. Unit tests load `profiles/bldc-driver.toml` and every complete README
  example, so a broken example fails `cargo test`.
- `update.rs` = in-app updater; `device::FIRMWARE_REPO` = where firmware is downloaded from.

## Coupling to watch

- **Release asset names** are read by `update.rs` (`Install::asset_suffix`): `-windows-x64-setup.exe`,
  `-windows-x64.zip`, `-linux-x64.tar.gz`, `-x86_64.pkg.tar.zst`, `-macos-arm64.zip`, `-macos-x64.zip`.
  Changing a name in `.github/workflows/build.yml` breaks updates for installed copies.
- **Installation type** is detected from where the program runs (`unins000.exe` next to it,
  under `/usr`, inside a `.app`). The Windows installer (`packaging/windows/can-bench.iss`)
  waits for the `CanBench.Running` mutex created in `main.rs`; keep both names equal.
- **Firmware** comes from the fork `clawntl/CANable-2.5-firmware-Slcan-and-Candlelight`
  (latest release's `.dfu` assets, else its `Binary Files` folder). The protocol code lives in that
  repo (`Rust/`), so firmware and protocol change together there; CAN Bench then updates the crate.
- **Board names**: the firmware reports `ADAPTER_NAME` ("WeAct Studio v2"), files are named by
  `TARGET_BOARD` ("WeActStudioV2"). `fwmatch::board_key` (crate) compares them without spaces/case and has
  aliases for names that differ more ("MKS Makerbase V2.5" → `MakerbaseV25`); add one when the
  firmware gets a board whose two names differ. Unit tests list every board.
- **Board capabilities**: `boards` (crate) mirrors the firmware's `Firmware/settings.h` (CAN FD,
  transceiver limit, BOOT0 fix, channels, termination). The window hides or limits controls from it.
  It is updated in the firmware repo with the board; `photos.rs` here needs a photo for a new board.
- **Icons**: `packaging/linux/can-bench.svg` is the source; `packaging/windows/can-bench.ico` (embedded
  by `app/build.rs`), `packaging/macos/can-bench.icns` and `app/assets/icon-256.png` (window icon) are
  rendered from it.
- The Arch `PKGBUILD` builds the checkout it lives in and reads the version from `app/Cargo.toml`.

## Releases

Never tag or bump versions by hand. Add user-facing changes under `## Unreleased` in
`CHANGELOG.md` as part of each change (written for users, not as a commit log). Releasing is
Actions → **Release** → Run workflow (patch/minor/major/none): `tools/bump_version.py` bumps
`app/Cargo.toml` + `Cargo.lock` and the changelog, commits to `main`, and `build.yml` publishes.
`build.yml` runs on every push and builds everything (incl. installer and Arch package) but only
publishes when called by the Release workflow for a version without a tag. Pushes to other branches
than `main` publish a pre-release `test-<branch>` (replaced each push; never "latest", so the updater
ignores it) for testers and the firmware repo's `canable-hwtest`.

## Conventions

- Commit messages: a short imperative summary line, then a body explaining what and why.
- Keep the user guide (`docs/user-guide.md`), README feature list and development notes current
  when behaviour, flags, files or the release process change.
- User-facing text is plain and short; errors say what to do next.
- Safety: Esc / STOP must keep stopping every output and sequence; nothing restarts on its own.
