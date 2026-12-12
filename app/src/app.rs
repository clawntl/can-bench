//! The window: CAN terminal + firmware updater.

use crate::can::{self, CanFrame};
use crate::device::{self, AdapterRef, BusMode, Cmd, Ev, FwEv, FwTask, Link, OpenConfig};
use crate::dfufile;
use crate::fwmatch::{self, Detected};
use crate::update;
use crate::periodic::{self, Entry, Job, TxSpec};
use eframe::egui::{self, Color32, RichText};
use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

mod dash;
mod devtab;
use devtab::{DevState, OUTPUT_TAG};

const NOMINAL: [u32; 14] = [5_000, 10_000, 20_000, 33_333, 50_000, 62_500, 83_333, 100_000, 125_000, 250_000, 500_000, 800_000, 1_000_000, 0];
const DATA: [u32; 9] = [1_000_000, 2_000_000, 4_000_000, 5_000_000, 8_000_000, 10_000_000, 500_000, 3_000_000, 0];



static DARK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn is_dark() -> bool {
    DARK.load(std::sync::atomic::Ordering::Relaxed)
}

/// Picks the light or the dark variant of a colour.
fn th(l: (u8, u8, u8), d: (u8, u8, u8)) -> Color32 {
    let (r, g, b) = if is_dark() { d } else { l };
    Color32::from_rgb(r, g, b)
}
#[allow(non_snake_case)]
fn C_TX() -> Color32 {
    th((20, 40, 220), (120, 160, 255))
}
#[allow(non_snake_case)]
fn C_RX() -> Color32 {
    th((0, 135, 30), (90, 210, 110))
}
#[allow(non_snake_case)]
fn C_ECHO() -> Color32 {
    th((128, 128, 0), (205, 200, 90))
}
#[allow(non_snake_case)]
fn C_INFO() -> Color32 {
    th((180, 0, 180), (230, 125, 230))
}
#[allow(non_snake_case)]
fn C_TEXT() -> Color32 {
    th((30, 30, 30), (220, 222, 228))
}
#[allow(non_snake_case)]
fn C_WARN() -> Color32 {
    th((205, 110, 0), (245, 165, 70))
}
#[allow(non_snake_case)]
fn C_ERR() -> Color32 {
    th((210, 0, 0), (255, 100, 100))
}
#[allow(non_snake_case)]
fn C_TIME() -> Color32 {
    th((120, 130, 150), (130, 140, 160))
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Tx,
    Rx,
    Echo,
    Info,
    Text,
    Warn,
    Err,
    Note,
}

impl Kind {
    fn color(self) -> Color32 {
        match self {
            Kind::Tx => C_TX(),
            Kind::Rx => C_RX(),
            Kind::Echo => C_ECHO(),
            Kind::Info => C_INFO(),
            Kind::Text => C_TEXT(),
            Kind::Warn => C_WARN(),
            Kind::Err => C_ERR(),
            Kind::Note => C_TEXT(),
        }
    }
}

struct Line {
    t: String,
    kind: Kind,
    text: String,
}

struct IdStat {
    frame: CanFrame,
    count: u64,
    last: Instant,
    period_ms: f64,
}

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Terminal,
    Device,
    Firmware,
}

struct FwFile {
    path: PathBuf,
    name: String,
    kind: String,
    board: String,
    mcu: String,
    size: usize,
    file: Option<dfufile::DfuFile>,
    err: Option<String>,
}

pub struct App {
    ctx: egui::Context,
    tab: Tab,
    adapters: Vec<AdapterRef>,
    sel: usize,
    // bus settings
    nom_baud: u32,
    nom_custom: u32,
    nom_sp: f64,
    fd: bool,
    data_baud: u32,
    data_custom: u32,
    data_sp: f64,
    mode: BusMode,
    auto_retx: bool,
    echo: bool,
    termination: bool,
    busload_on: bool,
    filters: String,
    suppress: bool,
    pad8: bool,
    // connection
    link: Option<Link>,
    is_open: bool,
    link_fd: bool,
    link_desc: String,
    identify: bool,
    // trace
    trace: Vec<Line>,
    autoscroll: bool,
    paused: bool,
    seen: HashSet<CanFrame>,
    table: BTreeMap<(bool, u32), IdStat>,
    view_table: bool,
    comment: String,
    logfile: Option<(std::io::BufWriter<std::fs::File>, PathBuf)>,
    base_inst: Instant,
    base_wall: chrono::DateTime<chrono::Local>,
    // send
    tx: TxSpec,
    // periodic transmit
    periodic: Vec<Entry>,
    show_periodic: bool,
    hide_periodic_tx: bool,
    raw_cmd: String,
    // stats
    rx_count: u64,
    tx_count: u64,
    echo_count: u64,
    busload: Option<(u8, Instant)>,
    bus_state: (String, u8),
    // firmware
    fw_dirs: Vec<PathBuf>,
    own_fw_dir: PathBuf,
    fw_files: Vec<FwFile>,
    fw_sel: Option<usize>,
    fw_log: Vec<Line>,
    fw_rx: Option<Receiver<FwEv>>,
    fw_progress: Option<(f32, String)>,
    fw_leave: bool,
    /// what the selected adapter's firmware reported (or was remembered under its serial number)
    fw_board: Option<Detected>,
    /// adapter key (fwmatch::adapter_key) that `fw_board` belongs to
    fw_board_key: Option<String>,
    /// the selected file was chosen automatically, so a better match may replace it
    fw_auto: bool,
    /// scroll the file list to the selected file (after an automatic selection)
    fw_scroll: bool,
    /// latest firmware release on GitHub (asked once when the Firmware page is first shown)
    fw_latest_tag: Option<String>,
    fw_tag_rx: Option<Receiver<Result<String, String>>>,
    fw_tag_asked: bool,
    /// Flash was clicked on an outdated file: (file's release, latest release)
    fw_prompt: Option<(String, String)>,
    /// flash this file (name, leave DFU) once the download that is running has finished
    fw_flash_after: Option<(String, bool)>,
    /// adapter photos, decoded on first use
    photo_tex: std::collections::HashMap<&'static str, egui::TextureHandle>,
    /// adapters seen before, so they are recognised in DFU mode
    fw_known: fwmatch::Known,
    /// adapters (by label) whose firmware was already asked automatically
    fw_detect_tried: HashSet<String>,
    fw_identify: bool,
    // app updates
    upd: Upd,
    // screenshot
    // device profile page
    dev: DevState,
    shot: Option<PathBuf>,
    frames: u32,
    started: Instant,
    shot_delay: Duration,
    auto: Option<devtab::Auto>,
    /// `--sequence NAME` / `--command NAME`: run it once the adapter is open
    start_seq: Option<StartRun>,
    /// --exit: print the sequence's log and quit when it ends (exit code 1 on failure)
    exit_after_seq: Option<usize>,
    /// `--file PATH` (with --sequence): what that sequence's `pick_file` returns; taken by the first run
    pub(crate) seq_file: Option<String>,
    /// `--yes` (with --sequence): that sequence's `confirm` answers OK; taken by the first run
    pub(crate) seq_yes: bool,
    shot_requested: bool,
    shot_done: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

fn own_firmware_dir() -> PathBuf {
    let home = || std::env::var_os("HOME").map(PathBuf::from);
    // Windows: %APPDATA%; macOS: ~/Library/Application Support; Linux: $XDG_DATA_HOME or ~/.local/share
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library").join("Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| home().map(|h| h.join(".local").join("share")))
    }
    .unwrap_or_else(|| PathBuf::from("."));
    base.join("CanBench").join("Firmware")
}

/// State of the in-app updater (header button and Updates window).
#[derive(Default)]
struct Upd {
    rx: Option<Receiver<update::Ev>>,
    latest: Option<update::Release>,
    /// last check / install result: (text, is error)
    status: Option<(String, bool)>,
    progress: Option<(f32, String)>,
    installing: bool,
    installed: bool,
    window: bool,
    /// check at start (saved in update-check.txt)
    auto: bool,
    /// the window has been opened once for a new version (so it does not pop up again)
    prompted: bool,
}

fn known_adapters_file() -> PathBuf {
    own_firmware_dir().parent().map(|p| p.join("adapters.txt")).unwrap_or_else(|| PathBuf::from("adapters.txt"))
}

fn update_check_file() -> PathBuf {
    own_firmware_dir().parent().map(|p| p.join("update-check.txt")).unwrap_or_else(|| PathBuf::from("update-check.txt"))
}

fn theme_file() -> PathBuf {
    own_firmware_dir().parent().map(|p| p.join("theme.txt")).unwrap_or_else(|| PathBuf::from("theme.txt"))
}

fn periodic_file() -> PathBuf {
    own_firmware_dir().parent().map(|p| p.join("periodic.json")).unwrap_or_else(|| PathBuf::from("periodic.json"))
}

fn apply_theme(ctx: &egui::Context, dark: bool) {
    DARK.store(dark, std::sync::atomic::Ordering::Relaxed);
    ctx.set_visuals(if dark { egui::Visuals::dark() } else { egui::Visuals::light() });
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, shot: Option<PathBuf>) -> Self {
        let dark = std::env::args().any(|a| a == "--dark")
            || std::fs::read_to_string(theme_file()).map(|s| s.trim() == "dark").unwrap_or(false);
        apply_theme(&cc.egui_ctx, dark);
        let mut style = (*cc.egui_ctx.global_style()).clone();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
        cc.egui_ctx.set_global_style(style);

        let own = own_firmware_dir();
        let mut dirs = vec![own.clone()];
        let hud = PathBuf::from(r"C:\Program Files (x86)\HUD ECU Hacker\Driver\CANable Firmware Update\Firmware");
        if hud.is_dir() {
            dirs.push(hud);
        }
        let mut app = App {
            ctx: cc.egui_ctx.clone(),
            tab: Tab::Terminal,
            adapters: Vec::new(),
            sel: 0,
            nom_baud: 500_000,
            nom_custom: 500_000,
            nom_sp: 87.5,
            fd: false,
            data_baud: 2_000_000,
            data_custom: 2_000_000,
            data_sp: 75.0,
            mode: BusMode::Normal,
            auto_retx: true,
            echo: true,
            termination: false,
            busload_on: true,
            filters: String::new(),
            suppress: false,
            pad8: false,
            link: None,
            is_open: false,
            link_fd: false,
            link_desc: String::new(),
            identify: false,
            trace: Vec::new(),
            autoscroll: true,
            paused: false,
            seen: HashSet::new(),
            table: BTreeMap::new(),
            view_table: false,
            comment: String::new(),
            logfile: None,
            base_inst: Instant::now(),
            base_wall: chrono::Local::now(),
            tx: TxSpec::default(),
            periodic: periodic::load(&periodic_file()),
            show_periodic: false,
            hide_periodic_tx: false,
            raw_cmd: String::new(),
            rx_count: 0,
            tx_count: 0,
            echo_count: 0,
            busload: None,
            bus_state: ("Closed".into(), 0),
            fw_dirs: dirs,
            own_fw_dir: own,
            fw_files: Vec::new(),
            fw_sel: None,
            fw_log: Vec::new(),
            fw_rx: None,
            fw_progress: None,
            fw_leave: true,
            fw_board: None,
            fw_board_key: None,
            fw_auto: false,
            fw_scroll: false,
            fw_latest_tag: None,
            fw_tag_rx: None,
            fw_tag_asked: false,
            fw_prompt: None,
            fw_flash_after: None,
            photo_tex: Default::default(),
            fw_known: fwmatch::Known::load(&known_adapters_file()),
            fw_detect_tried: HashSet::new(),
            fw_identify: false,
            upd: Upd { auto: std::fs::read_to_string(update_check_file()).map(|s| s.trim() != "off").unwrap_or(true), ..Default::default() },
            dev: DevState::new(),
            shot,
            frames: 0,
            started: Instant::now(),
            shot_delay: Duration::from_millis(2000),
            auto: None,
            start_seq: None,
            exit_after_seq: None,
            seq_file: None,
            seq_yes: false,
            shot_requested: false,
            shot_done: Default::default(),
        };
        app.note(Kind::Tx, "Blue:   packets sent to the CAN bus");
        app.note(Kind::Rx, "Green:  packets received from the CAN bus");
        app.note(Kind::Echo, "Olive:  echo of sent packets that were acknowledged");
        app.note(Kind::Info, "Purple: adapter information");
        app.refresh();
        app.scan_firmware();
        app.sync_periodic();
        if std::env::args().any(|a| a == "--firmware") {
            app.tab = Tab::Firmware;
        }
        // command-line options used for demos and documentation screenshots
        let args: Vec<String> = std::env::args().collect();
        let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
        if let Some(p) = arg("--profile") {
            app.dev.load(PathBuf::from(p));
            // The adapter isn't open yet, so use the profile's bus settings
            // (otherwise `--open` would open at the 500k default).
            if let Some(b) = app.dev.profile.as_ref().and_then(|p| p.bus.clone()) {
                app.apply_bus(&b);
            }
        }
        if let Some(ms) = arg("--shot-delay").and_then(|v| v.parse().ok()) {
            app.shot_delay = Duration::from_millis(ms);
        }
        if args.iter().any(|a| a == "--open") {
            app.open(&cc.egui_ctx);
        }
        if args.iter().any(|a| a == "--edit-layout") {
            app.dev.edit = Some(devtab::Edit { before: (app.dev.layout.clone(), app.dev.widths.clone()), drag: None });
        }
        if let Some(t) = arg("--popup") {
            let opener = app.dev.profile.as_ref().and_then(|p| p.cards.iter().find(|c| !c.popup && c.node.is_some()).map(|c| c.title.clone()));
            let n = opener.as_ref().map(|o| app.dev.card_node(o)).unwrap_or(app.dev.sel_node);
            app.dev.popups.push((t, n, opener));
        }
        let run = arg("--sequence").map(|n| (n, false)).or_else(|| arg("--command").map(|n| (n, true)));
        if let Some((name, command)) = run {
            app.seq_file = arg("--file");
            app.seq_yes = args.iter().any(|a| a == "--yes");
            let run_args = args.windows(2).filter(|w| w[0] == "--arg").map(|w| match w[1].split_once('=') {
                Some((k, v)) => (k.trim().to_string(), v.to_string()),
                None => (w[1].clone(), String::new()),
            });
            app.start_seq = Some(StartRun { name, command, node: arg("--node").and_then(|n| n.parse().ok()), args: run_args.collect(), since: None });
            if args.iter().any(|a| a == "--exit") {
                app.exit_after_seq = Some(0);
            }
        }
        if args.iter().any(|a| a == "--autopilot") {
            app.auto = Some(devtab::Auto::default());
        }
        if std::env::args().any(|a| a == "--device") {
            app.tab = Tab::Device;
        }
        if std::env::args().any(|a| a == "--periodic") {
            app.show_periodic = true;
        }
        if args.iter().any(|a| a == "--updates") {
            app.upd.window = true;
            app.check_update();
        } else if app.upd.auto && app.shot.is_none() && app.exit_after_seq.is_none() && !args.iter().any(|a| a == "--no-update-check") {
            app.check_update();
        }
        app
    }

    fn check_update(&mut self) {
        let c = self.ctx.clone();
        self.upd.rx = Some(update::check(move || c.request_repaint()));
        self.upd.status = Some(("Checking GitHub for a new version…".into(), false));
    }

    fn poll_upd(&mut self) {
        let Some(rx) = &self.upd.rx else { return };
        let mut evs = Vec::new();
        while let Ok(e) = rx.try_recv() {
            evs.push(e);
        }
        for e in evs {
            match e {
                update::Ev::Checked(Ok(rel)) => {
                    // a new version found (at start or by hand): show it once
                    if rel.newer() && !self.upd.prompted {
                        self.upd.prompted = true;
                        self.upd.window = true;
                    }
                    self.upd.status = Some(if rel.newer() {
                        (format!("Version {} is available (you have {}).", rel.version, update::VERSION), false)
                    } else {
                        (format!("CAN Bench is up to date (latest release: {}).", rel.version), false)
                    });
                    self.upd.latest = Some(rel);
                    self.upd.rx = None;
                }
                update::Ev::Checked(Err(e)) => {
                    self.upd.status = Some((format!("Update check failed: {e}"), true));
                    self.upd.rx = None;
                }
                update::Ev::Progress(p, s) => self.upd.progress = Some((p, s)),
                update::Ev::Installed => {
                    self.upd.installing = false;
                    self.upd.installed = true;
                    self.upd.progress = None;
                    self.upd.status = Some(("Update installed. Restart CAN Bench to use the new version.".into(), false));
                    self.upd.rx = None;
                }
                update::Ev::QuitForInstaller => {
                    // the installer waits for this process to end, replaces it and starts the new one
                    self.close();
                    std::process::exit(0);
                }
                update::Ev::Failed(e) => {
                    self.upd.installing = false;
                    self.upd.progress = None;
                    self.upd.status = Some((format!("Update failed: {e}"), true));
                    self.upd.rx = None;
                }
            }
        }
    }

    fn logo_texture(&mut self) -> egui::TextureHandle {
        if let Some(t) = self.photo_tex.get("logo") {
            return t.clone();
        }
        let img = image::load_from_memory(include_bytes!("../assets/icon-256.png")).map(|i| i.into_rgba8()).unwrap_or_else(|_| image::RgbaImage::new(1, 1));
        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
        let t = self.ctx.load_texture("logo", ci, egui::TextureOptions::LINEAR);
        self.photo_tex.insert("logo", t.clone());
        t
    }

    fn update_window(&mut self, ctx: &egui::Context) {
        let mut open = self.upd.window;
        let logo = self.logo_texture();
        let kind = update::install_kind();
        let busy = self.upd.rx.is_some();
        let newer = self.upd.latest.as_ref().filter(|r| r.newer()).cloned();
        egui::Window::new("CAN Bench updates")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .fixed_size([520.0, 0.0])
            .anchor(egui::Align2::CENTER_TOP, [0.0, 70.0])
            .show(ctx, |ui| {
                // who and what
                ui.horizontal(|ui| {
                    ui.image((logo.id(), egui::vec2(52.0, 52.0)));
                    ui.vertical(|ui| {
                        ui.label(RichText::new("CAN Bench").strong().size(20.0));
                        ui.label(RichText::new(format!("Version {} · {}", update::VERSION, kind.describe())).color(C_TIME()));
                    });
                });
                ui.add_space(8.0);

                // status
                if self.upd.installed {
                    fw_banner(ui, "✔  Update installed. Restart CAN Bench to use it.", Kind::Rx);
                } else if let Some(rel) = &newer {
                    fw_banner(ui, &format!("⬆  Version {} is available — you have {}.", rel.version, update::VERSION), Kind::Rx);
                } else if busy {
                    fw_banner(ui, "Checking GitHub for a new version…", Kind::Info);
                } else if let Some((s, err)) = &self.upd.status {
                    fw_banner(ui, s, if *err { Kind::Warn } else { Kind::Info });
                }
                if let Some((p, s)) = &self.upd.progress {
                    ui.add_space(6.0);
                    ui.add(empty_bar(egui::ProgressBar::new(*p), *p).text(s.as_str()).corner_radius(6.0));
                }

                // what's new
                if let Some(rel) = newer.as_ref().filter(|r| !r.notes.trim().is_empty()) {
                    ui.add_space(8.0);
                    ui.label(RichText::new(format!("What's new in {}", rel.tag)).strong().size(15.0));
                    egui::Frame::new()
                        .fill(th((248, 249, 252), (32, 35, 42)))
                        .stroke(egui::Stroke::new(1.0, th((218, 224, 235), (58, 63, 75))))
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical().max_height(280.0).min_scrolled_height(280.0).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                release_notes(ui, &rel.notes);
                            });
                        });
                }

                // actions
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if self.upd.installed {
                        let b = egui::Button::new(RichText::new("⟳  Restart now").strong().size(15.0).color(Color32::WHITE)).fill(th((40, 140, 70), (45, 125, 70))).min_size(egui::vec2(150.0, 34.0));
                        if ui.add(b).clicked() {
                            match update::restart() {
                                Ok(()) => {
                                    self.close();
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                                Err(e) => self.upd.status = Some((e, true)),
                            }
                        }
                    } else if let Some(rel) = &newer {
                        let can = rel.asset(kind).is_some();
                        let b = egui::Button::new(RichText::new(format!("⬇  Install {}", rel.version)).strong().size(15.0).color(Color32::WHITE))
                            .fill(th((40, 140, 70), (45, 125, 70)))
                            .min_size(egui::vec2(170.0, 34.0));
                        let r = ui.add_enabled(!busy && can, b);
                        let r = if can {
                            r.on_hover_text(match kind {
                                update::Install::WindowsSetup => "Downloads the installer and runs it; CAN Bench closes and restarts",
                                update::Install::Pacman => "Downloads the package and installs it with pacman (asks for your password)",
                                _ => "Downloads the new version and replaces this one",
                            })
                        } else {
                            r.on_disabled_hover_text("This release has no download for this installation; use the release page")
                        };
                        if r.clicked() {
                            if self.link.is_some() {
                                self.stop_periodic();
                            }
                            let c = ctx.clone();
                            self.upd.installing = true;
                            self.upd.status = Some((format!("Installing {}…", rel.version), false));
                            self.upd.rx = Some(update::install(rel.clone(), move || c.request_repaint()));
                        }
                        if !rel.page.is_empty() {
                            ui.hyperlink_to("Release page", &rel.page);
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(!busy && !self.upd.installed, egui::Button::new("⟳  Check now")).clicked() {
                            self.check_update();
                        }
                    });
                });
                ui.add_space(8.0);
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut self.upd.auto, "Check for updates when CAN Bench starts").changed() {
                        let f = update_check_file();
                        if let Some(d) = f.parent() {
                            let _ = std::fs::create_dir_all(d);
                        }
                        let _ = std::fs::write(f, if self.upd.auto { "on" } else { "off" });
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.hyperlink_to("All releases", format!("https://github.com/{}/releases", update::REPO));
                    });
                });
            });
        if !self.upd.installing {
            self.upd.window = open;
        }
    }

    fn stamp(&self, at: Instant) -> String {
        let d = at.saturating_duration_since(self.base_inst);
        let w = self.base_wall + chrono::Duration::from_std(d).unwrap_or_default();
        w.format("%H:%M:%S%.3f").to_string()
    }

    fn push(&mut self, at: Instant, kind: Kind, text: String) {
        let t = self.stamp(at);
        if let Some((w, _)) = &mut self.logfile {
            let _ = writeln!(w, "{t}  {text}");
        }
        self.trace.push(Line { t, kind, text });
        if self.trace.len() > 50_000 {
            self.trace.drain(..10_000);
        }
    }

    fn note(&mut self, kind: Kind, text: &str) {
        self.push(Instant::now(), kind, text.to_string());
    }

    fn refresh(&mut self) {
        let prev = self.adapters.get(self.sel).map(|a| a.label().to_string());
        self.adapters = device::scan();
        self.sel = prev.and_then(|p| self.adapters.iter().position(|a| a.label() == p)).unwrap_or(0);
        if self.sel >= self.adapters.len() {
            self.sel = 0;
        }
    }

    fn scan_firmware(&mut self) {
        self.fw_files.clear();
        for dir in self.fw_dirs.clone() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            paths.sort();
            for p in paths {
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                if ext != "dfu" && ext != "bin" {
                    continue;
                }
                let name = p.file_name().unwrap().to_string_lossy().to_string();
                if self.fw_files.iter().any(|f| f.name == name) {
                    continue;
                }
                // "Candlelight2.5 - WeActStudioV2 - STM32G431"; saved directly from GitHub: "Candlelight2.5.-.WeActStudioV2.-.STM32G431"
                let stem = p.file_stem().unwrap().to_string_lossy().replace(".-.", " - ");
                let parts: Vec<&str> = stem.split(" - ").map(str::trim).collect();
                let (mut kind, mut board, mut mcu) = (String::new(), String::new(), String::new());
                for part in &parts {
                    if part.starts_with("STM32") {
                        mcu = part.to_string();
                    } else if part.starts_with("Candlelight") || part.starts_with("Slcan") {
                        kind = part.to_string();
                    } else {
                        board = part.to_string();
                    }
                }
                let (file, err, size) = match std::fs::read(&p) {
                    Ok(bytes) => {
                        if ext == "bin" {
                            let n = bytes.len();
                            (Some(dfufile::from_bin(bytes, crate::dfu::FLASH_START)), None, n)
                        } else {
                            match dfufile::parse(&bytes) {
                                Ok(f) => {
                                    let n = f.total_bytes();
                                    (Some(f), None, n)
                                }
                                Err(e) => (None, Some(e), 0),
                            }
                        }
                    }
                    Err(e) => (None, Some(e.to_string()), 0),
                };
                self.fw_files.push(FwFile { path: p, name, kind, board, mcu, size, file, err });
            }
        }
        if self.fw_sel.is_some_and(|s| s >= self.fw_files.len()) {
            self.fw_sel = None;
        }
    }

    fn selected(&self) -> Option<AdapterRef> {
        self.adapters.get(self.sel).cloned()
    }

    /// Bus settings from a device profile (adapter must be closed).
    fn apply_bus(&mut self, b: &crate::profile::BusDef) {
        if self.link.is_some() {
            return;
        }
        if NOMINAL.contains(&b.bitrate) {
            self.nom_baud = b.bitrate;
        } else {
            self.nom_baud = 0;
            self.nom_custom = b.bitrate;
        }
        self.nom_sp = b.sample_point;
        self.fd = b.data_bitrate.is_some();
        if let Some(d) = b.data_bitrate {
            if DATA.contains(&d) {
                self.data_baud = d;
            } else {
                self.data_baud = 0;
                self.data_custom = d;
            }
            self.data_sp = b.data_sample_point;
        }
        self.note(Kind::Note, &format!("Bus settings from the profile: {} baud, {:.1} %", crate::timing::fmt_baud(b.bitrate as f64), b.sample_point));
    }

    fn baud(&self, data: bool) -> u32 {
        if data {
            if self.data_baud == 0 { self.data_custom } else { self.data_baud }
        } else if self.nom_baud == 0 {
            self.nom_custom
        } else {
            self.nom_baud
        }
    }

    fn open(&mut self, ctx: &egui::Context) {
        let Some(adapter) = self.selected() else {
            self.note(Kind::Err, "No adapter selected. Connect a CANable and click Refresh.");
            return;
        };
        let filters = match can::parse_filters(&self.filters) {
            Ok(f) => f,
            Err(e) => {
                self.note(Kind::Err, &e);
                return;
            }
        };
        let caps = self.board_caps();
        if let Some((board, c)) = &caps {
            if self.fd && !c.can_fd {
                self.note(Kind::Err, &format!("{board} supports classic CAN only: switch off CAN FD."));
                return;
            }
            let fastest = if self.fd { self.baud(true).max(self.baud(false)) } else { self.baud(false) };
            if fastest > c.max_bitrate {
                let max = crate::timing::fmt_baud(c.max_bitrate as f64);
                self.note(Kind::Err, &format!("{board}: its CAN transceiver allows at most {max} baud."));
                return;
            }
        }
        // a hidden termination switch must not be sent
        let termination = self.termination && caps.as_ref().is_none_or(|(_, c)| c.termination);
        let cfg = OpenConfig {
            adapter: adapter.clone(),
            nominal: (self.baud(false), self.nom_sp),
            data: if self.fd { Some((self.baud(true), self.data_sp)) } else { None },
            mode: self.mode,
            auto_retransmit: self.auto_retx,
            echo: self.echo,
            termination,
            busload: self.busload_on,
            filters,
        };
        self.note(Kind::Note, &format!("Opening {}", adapter.label()));
        self.seen.clear();
        let c = ctx.clone();
        self.link = Some(device::open(cfg, move || c.request_repaint()));
        self.bus_state = ("Opening…".into(), 0);
    }

    fn close(&mut self) {
        if let Some(l) = &self.link {
            let _ = l.tx.send(Cmd::Close);
        }
    }

    fn poll_link(&mut self) {
        let Some(link) = &self.link else { return };
        let mut evs = Vec::new();
        while let Ok(e) = link.rx.try_recv() {
            evs.push(e);
            if evs.len() > 20_000 {
                break;
            }
        }
        let mut closed = false;
        for (at, e) in evs {
            match e {
                Ev::Info(s) => self.push(at, Kind::Info, s),
                Ev::Text(s) => self.push(at, Kind::Text, s),
                Ev::Error(s, lvl) => {
                    if lvl >= 1 {
                        self.dev.bus_errors += 1;
                        self.dev.shared.lock().unwrap().bus_error();
                    }
                    if s.starts_with("Bus ") || s.starts_with("Back to") {
                        self.bus_state = (s.split(',').next().unwrap_or("").to_string(), lvl);
                    }
                    self.push(at, if lvl >= 2 { Kind::Err } else { Kind::Warn }, s)
                }
                Ev::Rx(f) => {
                    self.rx_count += 1;
                    self.update_table(&f, at);
                    let (dec, results) = self.dev.on_frame(&f, at, true);
                    for (k, t) in results {
                        self.dev_log(k, t);
                    }
                    if self.paused {
                        continue;
                    }
                    if self.suppress && !self.seen.insert(f.clone()) {
                        continue;
                    }
                    let text = if self.dev.decode_trace && !dec.is_empty() { format!("{}    ⇒ {dec}", f.display()) } else { f.display() };
                    self.push(at, Kind::Rx, text);
                }
                Ev::Tx(_, Some(device::BULK_TAG)) => self.tx_count += 1, // a script's send_bytes: not traced
                Ev::Tx(f, tag) => {
                    self.tx_count += 1;
                    match tag {
                        Some(i) if i >= OUTPUT_TAG => {
                            if let Some(o) = self.dev.outputs.get_mut(i - OUTPUT_TAG) {
                                o.sent += 1;
                            }
                        }
                        Some(i) => {
                            if let Some(e) = self.periodic.get_mut(i) {
                                e.sent += 1;
                            }
                        }
                        None => {}
                    }
                    let (dec, _) = self.dev.on_frame(&f, at, false);
                    if !self.paused && !(tag.is_some() && self.hide_periodic_tx) {
                        let text = if self.dev.decode_trace && !dec.is_empty() { format!("{}    ⇒ {dec}", f.display()) } else { f.display() };
                        self.push(at, Kind::Tx, text);
                    }
                }
                Ev::Echo(f) => {
                    self.echo_count += 1;
                    if !self.paused {
                        self.push(at, Kind::Echo, f.display());
                    }
                }
                Ev::Busload(p) => {
                    self.busload = Some((p, at));
                    if p > 0 && !self.paused {
                        self.push(at, Kind::Info, format!("Busload: {p} %"));
                    }
                }
                Ev::Opened { fd, desc } => {
                    self.is_open = true;
                    self.link_fd = fd;
                    self.dev.shared.lock().unwrap().link_fd = fd;
                    self.link_desc = desc;
                    self.bus_state = ("Bus Active".into(), 0);
                    self.push(at, Kind::Note, "Adapter is open".into());
                    self.sync_periodic();
                }
                Ev::Closed(err) => {
                    if let Some(e) = err {
                        self.push(at, Kind::Err, e);
                    }
                    self.push(at, Kind::Note, "Adapter closed".into());
                    closed = true;
                }
            }
        }
        if closed {
            self.link = None;
            self.is_open = false;
            self.dev.shared.lock().unwrap().link_fd = false;
            self.identify = false;
            self.busload = None;
            self.bus_state = ("Closed".into(), 0);
            // never resume driving outputs by itself when the adapter is opened again
            for o in &mut self.dev.outputs {
                o.nodes.clear();
            }
            self.abort_sequence();
        }
    }

    fn update_table(&mut self, f: &CanFrame, at: Instant) {
        let key = (f.ext, f.id);
        match self.table.get_mut(&key) {
            Some(s) => {
                let dt = at.saturating_duration_since(s.last).as_secs_f64() * 1000.0;
                s.period_ms = if s.count == 1 { dt } else { s.period_ms * 0.8 + dt * 0.2 };
                s.count += 1;
                s.last = at;
                s.frame = f.clone();
            }
            None => {
                self.table.insert(key, IdStat { frame: f.clone(), count: 1, last: at, period_ms: 0.0 });
            }
        }
    }

    fn send(&mut self) {
        match self.tx.build(self.link_fd, self.pad8) {
            Ok(f) => {
                if let Some(l) = &self.link {
                    let _ = l.tx.send(Cmd::Send(f));
                }
            }
            Err(e) => self.note(Kind::Err, &e),
        }
    }

    /// Validates every row, sends the enabled ones to the adapter thread and saves the list.
    fn sync_periodic(&mut self) {
        let mut jobs = Vec::new();
        for (i, e) in self.periodic.iter_mut().enumerate() {
            // before opening, FD rows are checked against the 'CAN FD' tick box
            let fd_ok = if self.is_open { self.link_fd } else { self.fd };
            match e.spec.build(fd_ok, self.pad8) {
                Ok(frame) => {
                    e.err = None;
                    if e.on {
                        jobs.push(Job { tag: i, frame, period: Duration::from_millis(e.period_ms.max(1) as u64) });
                    }
                }
                Err(err) => e.err = Some(err),
            }
        }
        let (more, errs) = self.dev.jobs();
        jobs.extend(more);
        for e in errs {
            self.note(Kind::Err, &e);
        }
        if self.is_open {
            if let Some(l) = &self.link {
                let _ = l.tx.send(Cmd::SetPeriodic(jobs));
            }
        }
        if let Err(e) = periodic::save(&periodic_file(), &self.periodic) {
            self.note(Kind::Warn, &format!("Cannot save the periodic list: {e}"));
        }
    }

    fn stop_periodic(&mut self) {
        let any = self.periodic.iter().any(|e| e.on) || self.dev.any_output_on();
        if !any {
            return;
        }
        self.stop_everything();
        for e in &mut self.periodic {
            e.on = false;
        }
        self.sync_periodic();
        self.note(Kind::Note, "Periodic transmit stopped");
    }

    fn periodic_ui(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mut remove = None;
        let mut to_send_bar = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Periodic transmit").strong().color(th((40, 70, 140), (130, 170, 240))));
            if ui.button("⏹ Stop all  (Esc)").on_hover_text("Untick every row. Esc works anywhere in the window.").clicked() {
                self.stop_periodic();
            }
            if ui.button("▶ Start all").clicked() {
                for e in &mut self.periodic {
                    e.on = true;
                    e.sent = 0;
                }
                changed = true;
            }
            if ui.button("➕ Add row from Send bar").clicked() {
                self.periodic.push(Entry::new(self.tx.clone()));
                changed = true;
            }
            ui.checkbox(&mut self.hide_periodic_tx, "Hide periodic Tx in trace");
            if !self.is_open {
                ui.label(RichText::new("Ticked rows start sending when the adapter is open.").color(C_TIME()));
            }
        });
        if self.periodic.is_empty() {
            ui.label(RichText::new("No rows yet. Fill in the Send bar and click '➕ Add row from Send bar'.").color(C_TIME()));
            return;
        }
        let fd_ok = self.fd;
        let h = ui.spacing().interact_size.y;
        let rows_h = (self.periodic.len() + 1) as f32 * (h + 4.0) + 4.0;
        egui::ScrollArea::vertical().max_height(200.0).min_scrolled_height(rows_h.min(200.0)).show(ui, |ui| {
            egui::Grid::new("periodic").num_columns(13).spacing([8.0, 4.0]).striped(true).show(ui, |ui| {
                for h in ["On", "Name", "ID", "Data", "29 bit", "RTR", "FD", "BRS", "Every", "Sent", "", "", ""] {
                    ui.label(RichText::new(h).strong());
                }
                ui.end_row();
                for (i, e) in self.periodic.iter_mut().enumerate() {
                    let before = (e.on, e.spec.clone(), e.period_ms, e.name.clone());
                    if ui.checkbox(&mut e.on, "").changed() && e.on {
                        e.sent = 0;
                    }
                    ui.add_sized([150.0, h], egui::TextEdit::singleline(&mut e.name).hint_text("name"));
                    ui.add_sized([80.0, h], egui::TextEdit::singleline(&mut e.spec.id).font(egui::TextStyle::Monospace));
                    ui.add_sized([260.0, h], egui::TextEdit::singleline(&mut e.spec.data).font(egui::TextStyle::Monospace));
                    ui.checkbox(&mut e.spec.ext, "");
                    ui.checkbox(&mut e.spec.rtr, "");
                    ui.add_enabled(fd_ok || e.spec.fd, egui::Checkbox::without_text(&mut e.spec.fd));
                    ui.add_enabled(e.spec.fd, egui::Checkbox::without_text(&mut e.spec.brs));
                    ui.add(egui::DragValue::new(&mut e.period_ms).range(1..=60_000).suffix(" ms"));
                    ui.label(RichText::new(e.sent.to_string()).monospace().color(C_TX()));
                    if ui.small_button("⬆").on_hover_text("Copy into the Send bar").clicked() {
                        to_send_bar = Some(e.spec.clone());
                    }
                    if ui.small_button("✖").on_hover_text("Delete this row").clicked() {
                        remove = Some(i);
                    }
                    match &e.err {
                        Some(err) => ui.label(RichText::new(err).small().color(C_ERR())),
                        None => ui.label(""),
                    };
                    ui.end_row();
                    if before != (e.on, e.spec.clone(), e.period_ms, e.name.clone()) {
                        changed = true;
                    }
                }
            });
        });
        if let Some(i) = remove {
            self.periodic.remove(i);
            changed = true;
        }
        if let Some(t) = to_send_bar {
            self.tx = t;
        }
        if changed {
            self.sync_periodic();
        }
    }

    fn toggle_log(&mut self) {
        if let Some((mut w, p)) = self.logfile.take() {
            let _ = w.flush();
            self.note(Kind::Note, &format!("Logging stopped: {}", p.display()));
            return;
        }
        let name = format!("can-log-{}.txt", chrono::Local::now().format("%Y%m%d-%H%M%S"));
        if let Some(p) = rfd::FileDialog::new().set_file_name(&name).add_filter("Text", &["txt", "log"]).save_file() {
            match std::fs::File::create(&p) {
                Ok(f) => {
                    self.logfile = Some((std::io::BufWriter::new(f), p.clone()));
                    self.note(Kind::Note, &format!("Logging to {}", p.display()));
                }
                Err(e) => self.note(Kind::Err, &format!("Cannot create log file: {e}")),
            }
        }
    }

    // ------------------------------------------------------------------ firmware

    fn fw_busy(&self) -> bool {
        self.fw_rx.is_some()
    }

    fn fw_start(&mut self, ctx: &egui::Context, task: FwTask, what: &str) {
        if self.fw_busy() {
            return;
        }
        if self.link.is_some() {
            self.close();
            std::thread::sleep(Duration::from_millis(200));
            self.poll_link();
        }
        self.fw_log.push(Line { t: self.stamp(Instant::now()), kind: Kind::Note, text: what.to_string() });
        self.fw_progress = None;
        let c = ctx.clone();
        self.fw_rx = Some(device::run_fw(task, move || c.request_repaint()));
    }

    fn poll_fw(&mut self) {
        let Some(rx) = &self.fw_rx else { return };
        let mut evs = Vec::new();
        while let Ok(e) = rx.try_recv() {
            evs.push(e);
        }
        let mut done = false;
        for e in evs {
            match e {
                FwEv::Log(s, 9) => {
                    let mut p = s.split('|');
                    let d = Detected {
                        kind: p.next().unwrap_or("").to_string(),
                        board: p.next().unwrap_or("").to_string(),
                        mcu: p.next().unwrap_or("").to_string(),
                    };
                    let key = self.selected().and_then(|a| fwmatch::adapter_key(a.serial()));
                    if let Some(k) = &key {
                        if !d.board.is_empty() {
                            self.fw_known.remember(k, &d);
                        }
                    }
                    self.fw_board = Some(d);
                    self.fw_board_key = key;
                    self.auto_select_firmware();
                }
                FwEv::Log(s, lvl) => {
                    let kind = match lvl {
                        0 => Kind::Info,
                        1 => Kind::Warn,
                        _ => Kind::Err,
                    };
                    self.fw_log.push(Line { t: self.stamp(Instant::now()), kind, text: s });
                }
                FwEv::Progress(p, s) => self.fw_progress = Some((p, s)),
                FwEv::Done => done = true,
            }
        }
        if done {
            self.fw_rx = None;
            self.refresh();
            self.scan_firmware();
            self.auto_select_firmware();
            if let Some((name, leave)) = self.fw_flash_after.take() {
                let fresh = device::read_downloaded_release(&self.own_fw_dir).map(|r| r.tag) == self.fw_latest_tag;
                let file = self.fw_files.iter().position(|f| f.name == name && f.file.is_some());
                match (fresh, file) {
                    (true, Some(i)) => {
                        self.fw_sel = Some(i);
                        self.fw_auto = false;
                        let file = self.fw_files[i].file.clone().unwrap();
                        let ctx = self.ctx.clone();
                        self.fw_start(&ctx, FwTask::Flash(file, leave), &format!("Flashing {name}"));
                    }
                    (true, None) => self.fw_log.push(Line { t: self.stamp(Instant::now()), kind: Kind::Err, text: format!("The latest release has no file called {name}; nothing was flashed. Choose a file.") }),
                    (false, _) => self.fw_log.push(Line { t: self.stamp(Instant::now()), kind: Kind::Err, text: "The download did not finish; nothing was flashed.".into() }),
                }
            }
        }
    }

    /// The selected adapter's board and what it can do: from the USB product string of a CANable 2.5
    /// firmware, else from what the Firmware page detected for this adapter. None = unknown (show all).
    fn board_caps(&self) -> Option<(String, crate::boards::BoardCaps)> {
        let a = self.selected()?;
        let board = a.board().or_else(|| {
            let key = fwmatch::adapter_key(a.serial())?;
            self.fw_known.get(&key).map(|d| d.board.clone())
        })?;
        crate::boards::caps_of(&board).map(|c| (board, c))
    }

    /// Ask GitHub once for the latest firmware release, in the background.
    fn check_firmware_release(&mut self) {
        if !self.fw_tag_asked && self.shot.is_none() {
            self.fw_tag_asked = true;
            let (tx, rx) = std::sync::mpsc::channel();
            let c = self.ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(device::latest_firmware_tag());
                c.request_repaint();
            });
            self.fw_tag_rx = Some(rx);
        }
        if let Some(Ok(r)) = self.fw_tag_rx.as_ref().map(|rx| rx.try_recv()) {
            self.fw_tag_rx = None;
            self.fw_latest_tag = r.ok();
        }
    }

    /// (release of the downloaded files, latest release) when a newer release exists for files that
    /// came from GitHub. None for files the user added, or while the latest release is unknown.
    fn fw_outdated(&self, f: Option<&FwFile>) -> Option<(String, String)> {
        let latest = self.fw_latest_tag.clone()?;
        let downloaded = device::read_downloaded_release(&self.own_fw_dir);
        let ours = |name: &str| match &downloaded {
            Some(r) => r.files.iter().any(|n| n == name),
            None => name.starts_with("Candlelight2.5 - ") || name.starts_with("Slcan2.5 - "),
        };
        let from_github = match f {
            Some(f) => f.path.parent() == Some(self.own_fw_dir.as_path()) && ours(&f.name),
            None => self.fw_files.iter().any(|f| f.path.parent() == Some(self.own_fw_dir.as_path()) && ours(&f.name)),
        };
        let local = downloaded.map(|r| r.tag).filter(|t| !t.is_empty());
        (from_github && local.as_deref() != Some(latest.as_str())).then(|| (local.unwrap_or_else(|| "an earlier download".into()), latest))
    }

    /// Same firmware type as the adapter runs now, for its board and processor.
    fn fw_matches(&self, f: &FwFile) -> bool {
        self.fw_board.as_ref().is_some_and(|d| fwmatch::matches(d, &f.kind, &f.board, &f.mcu))
    }

    /// For the adapter's board and processor, but the other firmware type (Slcan / Candlelight).
    fn fw_fits_other_kind(&self, f: &FwFile) -> bool {
        !self.fw_matches(f) && self.fw_board.as_ref().is_some_and(|d| fwmatch::fits_board(d, &f.board, &f.mcu))
    }

    fn photo_texture(&mut self, p: &'static crate::photos::Photo) -> egui::TextureHandle {
        if let Some(t) = self.photo_tex.get(p.id) {
            return t.clone();
        }
        let img = image::load_from_memory(p.png).map(|i| i.into_rgba8()).unwrap_or_else(|_| image::RgbaImage::new(1, 1));
        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
        let t = self.ctx.load_texture(p.id, ci, egui::TextureOptions::LINEAR);
        self.photo_tex.insert(p.id, t.clone());
        t
    }

    /// Photos with captions, `per_row` side by side, each fitted into a box `width` wide.
    fn show_photos(&mut self, ui: &mut egui::Ui, photos: &'static [crate::photos::Photo], width: f32, per_row: usize) {
        let tex: Vec<_> = photos.iter().map(|p| (self.photo_texture(p), p.caption)).collect();
        let box_h = width * 0.62;
        for row in tex.chunks(per_row.max(1)) {
            ui.horizontal(|ui| {
                for (t, caption) in row {
                    let [w, h] = t.size();
                    let scale = (width / w as f32).min(box_h / h as f32);
                    let size = egui::vec2(w as f32 * scale, h as f32 * scale);
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        if per_row > 1 {
                            ui.add_space(box_h - size.y); // side by side: align the photos at the bottom
                        }
                        ui.image((t.id(), size));
                        ui.label(RichText::new(*caption).small().color(C_TIME()));
                    });
                }
            });
        }
    }

    /// Left panel: what the adapter looks like, to check the right firmware is chosen.
    fn adapter_photo_panel(&mut self, ui: &mut egui::Ui, in_dfu: bool) {
        let detected = self.fw_board.as_ref().filter(|d| !d.board.is_empty()).map(|d| d.board.clone());
        let selected = self.fw_sel.and_then(|i| self.fw_files.get(i)).map(|f| f.board.clone()).filter(|b| !b.is_empty());
        let (title, hint, photos): (String, &str, &'static [crate::photos::Photo]) = if let Some(b) = &detected {
            (format!("Your adapter ({b})"), "", crate::photos::for_board(b))
        } else if let Some(b) = &selected {
            ("The selected firmware is for".into(), "Check that your adapter is one of these.", crate::photos::for_board(b))
        } else if in_dfu {
            ("Adapter unknown".into(), "Select a firmware file to see which adapter it is for.", std::slice::from_ref(&crate::photos::UNKNOWN))
        } else {
            return;
        };
        let photos = if photos.is_empty() { std::slice::from_ref(&crate::photos::UNKNOWN) } else { photos };
        fw_card(ui, |ui| {
        ui.label(RichText::new(title).strong());
        if !hint.is_empty() {
            ui.label(RichText::new(hint).small().color(C_TIME()));
        }
        // the panel grows with its content, so never ask for more than its usual width
        let avail = ui.available_width().min(370.0);
        match photos.len() {
            1 => self.show_photos(ui, photos, avail.min(300.0), 1),
            2 => self.show_photos(ui, photos, (avail - 12.0) / 2.0, 2),
            _ => self.show_photos(ui, photos, (avail - 24.0) / 3.0, 3),
        }
        });
    }

    /// Selects the file that matches the adapter, unless the user picked one.
    fn auto_select_firmware(&mut self) {
        if self.fw_sel.is_some() && !self.fw_auto {
            return;
        }
        let best = (0..self.fw_files.len()).find(|&i| self.fw_files[i].file.is_some() && self.fw_matches(&self.fw_files[i]));
        self.fw_scroll |= best.is_some() && best != self.fw_sel;
        self.fw_sel = best;
        self.fw_auto = best.is_some();
    }

    /// Firmware page, every frame: work out which adapter is selected and what it is.
    /// - normal mode: ask its firmware once (only while it is not open on the CAN Terminal page,
    ///   since a firmware task closes the connection);
    /// - DFU mode: the bootloader cannot say, so use what was detected under its serial number.
    fn detect_adapter(&mut self, ctx: &egui::Context) {
        let Some(a) = self.selected() else { return };
        let key = fwmatch::adapter_key(a.serial());
        if key.is_some() && key != self.fw_board_key {
            // another adapter: forget the old one's board and an automatic selection
            self.fw_board = key.as_deref().and_then(|k| self.fw_known.get(k)).cloned();
            self.fw_board_key = key.clone();
            if self.fw_auto {
                self.fw_sel = None;
            }
            if let (AdapterRef::Bootloader { .. }, Some(d)) = (&a, &self.fw_board) {
                let text = format!("Recognised this adapter from before: {}.", d.describe());
                self.fw_log.push(Line { t: self.stamp(Instant::now()), kind: Kind::Info, text });
            }
            self.auto_select_firmware();
        }
        let ask = matches!(a, AdapterRef::Candle { .. } | AdapterRef::Slcan { .. })
            && self.link.is_none()
            && !self.fw_busy()
            && !self.fw_detect_tried.contains(a.label());
        if ask {
            self.fw_detect_tried.insert(a.label().to_string());
            self.fw_start(ctx, FwTask::Describe(a), "Reading the adapter's firmware, board and processor…");
        }
    }
}

fn baud_text(b: u32) -> String {
    if b == 0 {
        "Custom…".into()
    } else {
        format!("{} baud", crate::timing::fmt_baud(b as f64))
    }
}

/// egui draws a progress bar's fill at least as wide as its rounded corners, which leaves a stub
/// at 0: hide the fill then.
fn empty_bar(bar: egui::ProgressBar, value: f32) -> egui::ProgressBar {
    if value <= 0.0 { bar.fill(Color32::TRANSPARENT) } else { bar }
}

/// Release notes (GitHub Markdown) as readable text: headings, bullets (with their wrapped lines
/// joined), tables; emphasis and code marks removed.
fn release_notes(ui: &mut egui::Ui, md: &str) {
    enum Block {
        Heading(String),
        Bullet(usize, String),
        Para(String),
        Table(String),
        Gap,
    }
    let clean = |t: &str| t.replace("**", "").replace(['`', '*'], "").replace("\\", "");
    let mut blocks: Vec<Block> = Vec::new();
    for line in md.lines() {
        let t = line.trim();
        let indent = line.len() - line.trim_start().len();
        if t.is_empty() {
            blocks.push(Block::Gap);
        } else if let Some(h) = t.strip_prefix('#') {
            blocks.push(Block::Heading(clean(h.trim_start_matches('#').trim())));
        } else if let Some(item) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            blocks.push(Block::Bullet(indent, clean(item)));
        } else if t.starts_with('|') {
            if !t.trim_start_matches('|').trim_start().starts_with("---") {
                blocks.push(Block::Table(clean(t)));
            }
        } else {
            // a wrapped line continues the bullet or paragraph above it
            match blocks.last_mut() {
                Some(Block::Bullet(_, text)) | Some(Block::Para(text)) => {
                    text.push(' ');
                    text.push_str(&clean(t));
                }
                _ => blocks.push(Block::Para(clean(t))),
            }
        }
    }
    for b in blocks {
        match b {
            Block::Gap => ui.add_space(4.0),
            Block::Heading(h) => {
                ui.add_space(2.0);
                ui.label(RichText::new(h).strong().size(14.5));
            }
            Block::Bullet(indent, text) => {
                ui.horizontal_top(|ui| {
                    ui.add_space(indent as f32 * 4.0);
                    ui.label("•");
                    ui.add(egui::Label::new(text).wrap());
                });
            }
            Block::Para(text) => {
                ui.add(egui::Label::new(text).wrap());
            }
            Block::Table(row) => {
                let cells: Vec<&str> = row.trim_matches('|').split('|').map(str::trim).collect();
                ui.horizontal_wrapped(|ui| {
                    for (k, c) in cells.iter().enumerate() {
                        if k > 0 {
                            ui.label(RichText::new("·").color(C_TIME()));
                        }
                        ui.label(*c);
                    }
                });
            }
        }
    }
}

// ---- Firmware page building blocks ------------------------------------------------------------

/// A rounded white (dark: slate) card, full width.
fn fw_card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(th((255, 255, 255), (40, 44, 53)))
        .stroke(egui::Stroke::new(1.0, th((218, 224, 235), (58, 63, 75))))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// "① Title" heading of a card.
fn fw_step(ui: &mut egui::Ui, n: &str, title: &str) {
    ui.horizontal(|ui| {
        let accent = th((45, 90, 170), (110, 160, 240));
        let (r, painter) = ui.allocate_painter(egui::vec2(24.0, 24.0), egui::Sense::hover());
        painter.circle_filled(r.rect.center(), 12.0, accent);
        painter.text(r.rect.center(), egui::Align2::CENTER_CENTER, n, egui::FontId::proportional(14.0), Color32::WHITE);
        ui.label(RichText::new(title).strong().size(17.0).color(accent));
    });
    ui.add_space(4.0);
}

/// A small coloured pill with text.
fn fw_chip(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) -> egui::Response {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| ui.label(RichText::new(text).color(fg)))
        .response
}

/// A full-width coloured note (success / warning / info).
fn fw_banner(ui: &mut egui::Ui, text: &str, kind: Kind) {
    let (fg, bg) = match kind {
        Kind::Rx => (th((20, 105, 45), (140, 225, 160)), th((223, 244, 228), (30, 62, 40))),
        Kind::Warn => (th((150, 80, 0), (250, 195, 120)), th((255, 241, 220), (70, 52, 25))),
        _ => (th((40, 70, 140), (150, 185, 245)), th((228, 236, 252), (35, 48, 75))),
    };
    egui::Frame::new().fill(bg).corner_radius(6.0).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(text).color(fg));
    });
}

/// A titled card `width` wide and at least `min_height` high; returns the height its content needs.
fn group(ui: &mut egui::Ui, title: &str, width: f32, min_height: f32, add: impl FnOnce(&mut egui::Ui)) -> f32 {
    egui::Frame::group(ui.style())
        .fill(th((246, 248, 252), (36, 40, 48)))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.label(RichText::new(title).strong().color(th((40, 70, 140), (130, 170, 240))));
                add(ui);
                let needed = ui.min_rect().height();
                ui.add_space((min_height - needed).max(0.0));
                needed
            })
            .inner
        })
        .inner
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_link();
        self.poll_fw();
        self.poll_dev();
        self.poll_upd();

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.stop_periodic();
        }
        if self.link.is_some() || self.fw_busy() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        egui::Panel::top("header")
            .frame(egui::Frame::new().fill(Color32::from_rgb(34, 52, 92)).inner_margin(egui::Margin::symmetric(12, 8)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let logo = self.logo_texture();
                    egui::Frame::new().fill(Color32::from_rgb(232, 238, 250)).corner_radius(8.0).inner_margin(egui::Margin::same(2)).show(ui, |ui| {
                        ui.image((logo.id(), egui::vec2(28.0, 28.0)));
                    });
                    ui.label(RichText::new("CAN Bench").size(20.0).strong().color(Color32::WHITE));
                    ui.add_space(24.0);
                    for (t, name) in [(Tab::Terminal, "📟  CAN Terminal"), (Tab::Device, "🧩  Device"), (Tab::Firmware, "⬆  Firmware Update")] {
                        let on = self.tab == t;
                        let b = egui::Button::new(RichText::new(name).color(if on { Color32::from_rgb(20, 30, 60) } else { Color32::WHITE }))
                            .fill(if on { Color32::from_rgb(220, 230, 250) } else { Color32::from_rgb(55, 76, 125) });
                        if ui.add(b).clicked() {
                            self.tab = t;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        match self.upd.latest.as_ref().filter(|r| r.newer()) {
                            Some(rel) => {
                                let b = egui::Button::new(RichText::new(format!("⬆  Update to {}", rel.version)).color(Color32::WHITE).strong()).fill(Color32::from_rgb(40, 140, 70));
                                if ui.add(b).on_hover_text("A new version of CAN Bench is available").clicked() {
                                    self.upd.window = true;
                                }
                            }
                            None => {
                                let text = if self.upd.rx.is_some() && !self.upd.installing {
                                    format!("ⓘ  v{} · checking…", update::VERSION)
                                } else {
                                    format!("ⓘ  v{} · Updates", update::VERSION)
                                };
                                let b = egui::Button::new(RichText::new(text).color(Color32::WHITE))
                                    .fill(Color32::from_rgb(55, 76, 125))
                                    .stroke(egui::Stroke::new(1.0, Color32::from_rgb(110, 135, 190)));
                                if ui.add(b).on_hover_text("Version, release notes and updates").clicked() {
                                    self.upd.window = true;
                                }
                            }
                        }
                        ui.add_space(8.0);
                        let dark = is_dark();
                        let tb = egui::Button::new(RichText::new(if dark { "☀  Light mode" } else { "🌙  Dark mode" }).color(Color32::WHITE))
                            .fill(Color32::from_rgb(55, 76, 125));
                        if ui.add(tb).on_hover_text("Switch between light and dark colours").clicked() {
                            apply_theme(&ctx, !dark);
                            let f = theme_file();
                            if let Some(d) = f.parent() {
                                let _ = std::fs::create_dir_all(d);
                            }
                            let _ = std::fs::write(f, if !dark { "dark" } else { "light" });
                        }
                        ui.add_space(12.0);
                        let (txt, col) = if self.is_open {
                            ("● Open", Color32::from_rgb(110, 230, 120))
                        } else if self.link.is_some() {
                            ("● Opening", Color32::from_rgb(250, 200, 80))
                        } else {
                            ("● Closed", Color32::from_rgb(190, 190, 200))
                        };
                        ui.label(RichText::new(txt).color(col).strong());
                    });
                });
            });

        match self.tab {
            Tab::Terminal => self.terminal_ui(ui, &ctx),
            Tab::Device => self.device_ui(ui),
            Tab::Firmware => self.firmware_ui(ui, &ctx),
        }
        if self.upd.window {
            self.update_window(&ctx);
        }

        if self.is_open && self.start_seq.is_some() {
            self.start_run(&ctx);
        } else if self.start_seq.is_some() && self.exit_after_seq.is_some() {
            // --exit (scripted): don't wait for ever on an adapter that didn't open
            if self.started.elapsed() > Duration::from_secs(5) {
                self.start_seq = None;
                self.cli_fail("--exit: the CAN adapter is not open (not connected, the wrong one selected on the CAN Terminal page, or open in another program)");
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        if self.auto.is_some() {
            self.autopilot();
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        // --screenshot
        if let Some(path) = self.shot.clone() {
            self.frames += 1;
            ctx.request_repaint();
            if self.frames >= 60 && self.started.elapsed() >= self.shot_delay && !self.shot_requested {
                self.shot_requested = true;
                let done = self.shot_done.clone();
                let c2 = ctx.clone();
                ctx.request_screenshot(move |img| {
                    let [w, h] = img.size;
                    let mut raw = Vec::with_capacity(w * h * 4);
                    for p in &img.pixels {
                        raw.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
                    }
                    if let Some(parent) = path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, raw) {
                        let _ = buf.save(&path);
                    }
                    done.store(true, std::sync::atomic::Ordering::SeqCst);
                    c2.request_repaint();
                });
            }
            if self.shot_done.load(std::sync::atomic::Ordering::SeqCst) || self.started.elapsed() > self.shot_delay + Duration::from_secs(10) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

impl App {
    fn terminal_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let locked = self.link.is_some();

        egui::Panel::top("settings").frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 8)).fill(th((236, 240, 247), (30, 33, 40)))).show(ui, |ui| {
            // the three cards are as high as the highest (measured in the frame before)
            let h_id = egui::Id::unique("settings-cards-height");
            let card_h = ctx.data(|d| d.get_temp::<f32>(h_id)).unwrap_or(0.0);
            let mut needed = 0.0f32;
            ui.horizontal_top(|ui| {
                needed = needed.max(group(ui, "Adapter", 380.0, card_h, |ui| {
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(!locked, |ui| {
                            let text = self.adapters.get(self.sel).map(|a| a.label().to_string()).unwrap_or_else(|| "No adapter found".into());
                            egui::ComboBox::from_id_salt("adapter").width(280.0).selected_text(text).show_ui(ui, |ui| {
                                for (i, a) in self.adapters.iter().enumerate() {
                                    ui.selectable_value(&mut self.sel, i, a.label());
                                }
                            });
                            if ui.button("⟳ Refresh").on_hover_text("Search for connected adapters").clicked() {
                                self.refresh();
                            }
                        });
                    });
                    if let Some((board, c)) = self.board_caps() {
                        let speed = if c.can_fd {
                            format!("CAN FD up to {} baud", crate::timing::fmt_baud(c.max_bitrate as f64))
                        } else {
                            format!("classic CAN up to {} baud", crate::timing::fmt_baud(c.max_bitrate as f64))
                        };
                        let ch = if c.channels > 1 { format!(" · {} channels", c.channels) } else { String::new() };
                        ui.label(RichText::new(format!("{board} · {speed}{ch}")).small().color(C_TIME()));
                    }
                    ui.horizontal(|ui| {
                        if !locked {
                            if ui.add(egui::Button::new(RichText::new("▶  Open").strong()).fill(th((200, 235, 205), (40, 90, 50)))).clicked() {
                                self.open(ctx);
                            }
                        } else if ui.add(egui::Button::new(RichText::new("■  Close").strong()).fill(th((245, 210, 205), (110, 45, 40)))).clicked() {
                            self.close();
                        }
                        ui.add_enabled_ui(self.is_open, |ui| {
                            if ui.toggle_value(&mut self.identify, "💡 Identify").on_hover_text("Blink the adapter's LEDs").changed() {
                                if let Some(l) = &self.link {
                                    let _ = l.tx.send(Cmd::Identify(self.identify));
                                }
                            }
                        });
                        ui.label("Mode:");
                        ui.add_enabled_ui(!locked, |ui| {
                            egui::ComboBox::from_id_salt("mode")
                                .selected_text(match self.mode {
                                    BusMode::Normal => "Normal",
                                    BusMode::ListenOnly => "Silent (sniff)",
                                    BusMode::LoopbackInternal => "Loopback internal",
                                    BusMode::LoopbackExternal => "Loopback external",
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.mode, BusMode::Normal, "Normal");
                                    ui.selectable_value(&mut self.mode, BusMode::ListenOnly, "Silent (sniff)").on_hover_text("Listen only: packets are not acknowledged");
                                    ui.selectable_value(&mut self.mode, BusMode::LoopbackInternal, "Loopback internal");
                                    ui.selectable_value(&mut self.mode, BusMode::LoopbackExternal, "Loopback external");
                                });
                        });
                    });
                }));
                needed = needed.max(group(ui, "Bus speed  (baudrate · samplepoint)", 320.0, card_h, |ui| {
                    ui.add_enabled_ui(!locked, |ui| {
                        egui::Grid::new("speed").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                            ui.label("Nominal");
                            ui.horizontal(|ui| {
                                egui::ComboBox::from_id_salt("nom").width(100.0).selected_text(baud_text(self.nom_baud)).show_ui(ui, |ui| {
                                    for b in NOMINAL {
                                        ui.selectable_value(&mut self.nom_baud, b, baud_text(b));
                                    }
                                });
                                if self.nom_baud == 0 {
                                    ui.add(egui::DragValue::new(&mut self.nom_custom).range(1_000..=1_000_000).suffix(" baud"));
                                }
                                ui.add(egui::DragValue::new(&mut self.nom_sp).range(50.0..=90.0).speed(0.5).suffix(" %")).on_hover_text("Samplepoint");
                            });
                            ui.end_row();
                            let caps = self.board_caps();
                            let fd_ok = caps.as_ref().is_none_or(|(_, c)| c.can_fd);
                            let max_data = caps.as_ref().map_or(10_000_000, |(_, c)| c.max_bitrate);
                            if !fd_ok {
                                self.fd = false;
                            }
                            let r = ui.add_enabled(fd_ok, egui::Checkbox::new(&mut self.fd, "CAN FD"));
                            if let Some((board, _)) = caps.as_ref().filter(|_| !fd_ok) {
                                r.on_disabled_hover_text(format!("{board} supports classic CAN only"));
                            }
                            ui.add_enabled_ui(self.fd, |ui| {
                                ui.horizontal(|ui| {
                                    egui::ComboBox::from_id_salt("data").width(100.0).selected_text(baud_text(self.data_baud)).show_ui(ui, |ui| {
                                        for b in DATA.into_iter().filter(|&b| b <= max_data) {
                                            ui.selectable_value(&mut self.data_baud, b, baud_text(b));
                                        }
                                    });
                                    if self.data_baud == 0 {
                                        ui.add(egui::DragValue::new(&mut self.data_custom).range(100_000..=max_data).suffix(" baud"));
                                    }
                                    ui.add(egui::DragValue::new(&mut self.data_sp).range(50.0..=80.0).speed(0.5).suffix(" %")).on_hover_text("Data samplepoint");
                                });
                            });
                            ui.end_row();
                        });
                    });
                }));
                needed = needed.max(group(ui, "Options", 420.0, card_h, |ui| {
                    ui.add_enabled_ui(!locked, |ui| {
                        egui::Grid::new("opts").num_columns(2).spacing([14.0, 4.0]).show(ui, |ui| {
                            ui.checkbox(&mut self.auto_retx, "Auto retransmit").on_hover_text("Off = one-shot: a packet that is not acknowledged is sent only once");
                            ui.checkbox(&mut self.echo, "Show Tx echo (ACK)").on_hover_text("Show sent packets again in olive when another node acknowledged them");
                            ui.end_row();
                            if self.board_caps().is_none_or(|(_, c)| c.termination) {
                                ui.checkbox(&mut self.termination, "120 Ω termination").on_hover_text("Only boards with a software switch");
                            } else {
                                // keeps the grid's columns; this board has no software switch
                                ui.label("");
                            }
                            ui.checkbox(&mut self.busload_on, "Busload report");
                            ui.end_row();
                        });
                        ui.horizontal(|ui| {
                            ui.label("Host filter:");
                            ui.add(egui::TextEdit::singleline(&mut self.filters).desired_width(310.0).hint_text("e.g. 7E8,7FF; 18DA00F1,1FFF00FF"))
                                .on_hover_text("Up to 8 'ID,mask' pairs. Only matching IDs are sent from the adapter to the PC. Empty = everything.");
                        });
                    });
                }));
            });
            if (needed - card_h).abs() > 0.5 {
                ctx.data_mut(|d| d.insert_temp(h_id, needed));
                ctx.request_repaint();
            }
        });

        egui::Panel::top("send").frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 6)).fill(th((244, 246, 251), (34, 37, 45)))).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Send").strong().color(th((40, 70, 140), (130, 170, 240))));
                ui.label("ID:");
                ui.add(egui::TextEdit::singleline(&mut self.tx.id).desired_width(80.0).font(egui::TextStyle::Monospace));
                ui.label("Data:");
                let r = ui.add(egui::TextEdit::singleline(&mut self.tx.data).desired_width(300.0).font(egui::TextStyle::Monospace).hint_text("hex bytes"));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.checkbox(&mut self.tx.ext, "29 bit");
                ui.checkbox(&mut self.tx.rtr, "RTR");
                ui.add_enabled_ui(self.fd, |ui| {
                    ui.checkbox(&mut self.tx.fd, "FD");
                    ui.add_enabled(self.tx.fd, egui::Checkbox::new(&mut self.tx.brs, "BRS"));
                });
                ui.checkbox(&mut self.pad8, "Pad to 8");
                let send = ui.add_enabled(self.is_open, egui::Button::new(RichText::new("Send").strong()).fill(th((205, 220, 250), (45, 70, 120))));
                if send.clicked() || (enter && self.is_open) {
                    self.send();
                }
                ui.separator();
                let active = self.periodic.iter().filter(|e| e.on).count();
                let label = if active > 0 { format!("⏱ Periodic ({active} on)") } else { "⏱ Periodic".to_string() };
                ui.toggle_value(&mut self.show_periodic, label).on_hover_text("Frames sent automatically at a fixed interval");
            });
            if self.show_periodic {
                ui.separator();
                self.periodic_ui(ui);
            }
            if matches!(self.selected(), Some(AdapterRef::Slcan { .. })) && self.is_open {
                ui.horizontal(|ui| {
                    ui.label("Slcan command:");
                    let r = ui.add(egui::TextEdit::singleline(&mut self.raw_cmd).desired_width(200.0).font(egui::TextStyle::Monospace).hint_text("e.g. V"));
                    if (ui.button("Send command").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))) && !self.raw_cmd.is_empty() {
                        if let Some(l) = &self.link {
                            let _ = l.tx.send(Cmd::Raw(self.raw_cmd.clone()));
                        }
                    }
                });
            }
        });

        egui::Panel::bottom("status").frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 5)).fill(th((230, 234, 242), (26, 29, 35)))).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Rx {}", self.rx_count)).color(C_RX()));
                ui.label(RichText::new(format!("Tx {}", self.tx_count)).color(C_TX()));
                ui.label(RichText::new(format!("ACK {}", self.echo_count)).color(C_ECHO()));
                ui.separator();
                let bl = self.busload.filter(|(_, t)| t.elapsed() < Duration::from_secs(5)).map(|b| b.0).unwrap_or(0);
                ui.label("Busload:");
                ui.add(empty_bar(egui::ProgressBar::new(bl as f32 / 100.0), bl as f32).desired_width(120.0).text(format!("{bl} %")));
                ui.separator();
                let col = match self.bus_state.1 {
                    0 => th((40, 120, 40), (110, 210, 110)),
                    1 => C_WARN(),
                    _ => C_ERR(),
                };
                ui.label(RichText::new(&self.bus_state.0).color(col).strong());
                if self.is_open {
                    ui.separator();
                    ui.label(RichText::new(&self.link_desc).small().color(C_TIME()));
                }
            });
        });

        egui::Panel::top("tools").frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 4)).fill(th((250, 251, 253), (32, 35, 42)))).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.view_table, false, "Trace");
                ui.selectable_value(&mut self.view_table, true, "Live ID table");
                ui.separator();
                if ui.button("Clear").clicked() {
                    self.trace.clear();
                    self.table.clear();
                    self.seen.clear();
                    self.rx_count = 0;
                    self.tx_count = 0;
                    self.echo_count = 0;
                }
                ui.checkbox(&mut self.autoscroll, "Scroll to bottom");
                ui.checkbox(&mut self.paused, "Pause");
                if ui.checkbox(&mut self.suppress, "Hide repeats").on_hover_text("Show each identical packet (same ID and data) only once").changed() {
                    self.seen.clear();
                }
                let logging = self.logfile.is_some();
                if ui.button(if logging { "⏹ Stop logging" } else { "⏺ Start logging" }).clicked() {
                    self.toggle_log();
                }
                if ui.button("💾 Save trace").clicked() {
                    if let Some(p) = rfd::FileDialog::new().set_file_name("trace.txt").save_file() {
                        let text: String = self.trace.iter().map(|l| format!("{}  {}\n", l.t, l.text)).collect();
                        if let Err(e) = std::fs::write(&p, text) {
                            self.note(Kind::Err, &format!("Cannot save: {e}"));
                        }
                    }
                }
                ui.separator();
                let r = ui.add(egui::TextEdit::singleline(&mut self.comment).desired_width(160.0).hint_text("comment"));
                if (ui.button("Comment").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))) && !self.comment.is_empty() {
                    let c = std::mem::take(&mut self.comment);
                    self.note(Kind::Note, &c);
                }
            });
        });

        egui::CentralPanel::default_margins().show(ui, |ui| {
            egui::Frame::new()
                .fill(th((255, 255, 255), (20, 22, 27)))
                .stroke(egui::Stroke::new(1.0, th((190, 198, 215), (70, 76, 90))))
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    if self.view_table {
                        self.table_view(ui);
                    } else {
                        self.trace_view(ui);
                    }
                });
        });
    }

    fn trace_view(&mut self, ui: &mut egui::Ui) {
        let row_h = ui.text_style_height(&egui::TextStyle::Monospace) + 2.0;
        let n = self.trace.len();
        egui::ScrollArea::both().auto_shrink([false, false]).stick_to_bottom(self.autoscroll).show_rows(ui, row_h, n, |ui, range| {
            for l in &self.trace[range] {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.label(RichText::new(&l.t).monospace().color(C_TIME()));
                    let mut t = RichText::new(&l.text).monospace().color(l.kind.color());
                    if l.kind == Kind::Note {
                        t = t.strong();
                    }
                    ui.label(t);
                });
            }
        });
    }

    fn table_view(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("ids").striped(true).num_columns(5).spacing([24.0, 3.0]).show(ui, |ui| {
                for h in ["ID", "Data", "Flags", "Count", "Period"] {
                    ui.label(RichText::new(h).strong());
                }
                ui.end_row();
                for s in self.table.values() {
                    let fresh = s.last.elapsed() < Duration::from_millis(300);
                    let col = if fresh { C_RX() } else { C_TEXT() };
                    ui.label(RichText::new(s.frame.id_text()).monospace().color(col));
                    ui.label(RichText::new(if s.frame.rtr { "RTR".into() } else { s.frame.data_text() }).monospace().color(col));
                    ui.label(RichText::new(s.frame.flags_text().trim().trim_matches(['(', ')'])).small());
                    ui.label(RichText::new(s.count.to_string()).monospace());
                    ui.label(RichText::new(if s.count > 1 { format!("{:.1} ms", s.period_ms) } else { "–".into() }).monospace());
                    ui.end_row();
                }
            });
            if self.table.is_empty() {
                ui.label(RichText::new("Received IDs appear here with their latest data, count and repeat period.").color(C_TIME()));
            }
        });
    }

    /// "Newer firmware available" question after clicking Flash on an outdated file.
    fn outdated_prompt(&mut self, ctx: &egui::Context) {
        let Some((local, latest)) = self.fw_prompt.clone() else { return };
        let Some(f) = self.fw_sel.and_then(|i| self.fw_files.get(i)) else {
            self.fw_prompt = None;
            return;
        };
        let (name, file, leave) = (f.name.clone(), f.file.clone(), self.fw_leave);
        let mut choice = 0;
        egui::Modal::new(egui::Id::unique("fw_outdated")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(RichText::new("Newer firmware available").strong().size(18.0));
            ui.add_space(6.0);
            ui.label(format!("{name} comes from {local}. The latest release is {latest}."));
            ui.label(RichText::new("Download the latest files first, then flash the same board's file from it?").color(C_TIME()));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new(format!("⬇  Download {latest} and flash")).strong().color(Color32::WHITE)).fill(th((40, 140, 70), (45, 125, 70)))).clicked() {
                    choice = 1;
                }
                if ui.button("Flash this file anyway").clicked() {
                    choice = 2;
                }
                if ui.button("Cancel").clicked() {
                    choice = 3;
                }
            });
        });
        match choice {
            1 => {
                self.fw_prompt = None;
                self.fw_flash_after = Some((name, leave));
                let d = self.own_fw_dir.clone();
                self.fw_start(ctx, FwTask::DownloadLatest(d), &format!("Downloading firmware {latest}"));
            }
            2 => {
                self.fw_prompt = None;
                if let Some(file) = file {
                    self.fw_start(ctx, FwTask::Flash(file, leave), &format!("Flashing {name}"));
                }
            }
            3 => self.fw_prompt = None,
            _ => {}
        }
    }

    fn firmware_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.shot.is_none() {
            self.detect_adapter(ctx);
        }
        self.check_firmware_release();
        self.outdated_prompt(ctx);
        let busy = self.fw_busy();
        let page_bg = th((241, 244, 249), (28, 31, 38));

        // ---- how it works: three steps across the top ------------------------------------------
        egui::Panel::top("fwsteps").frame(egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 12, top: 10, bottom: 12 }).fill(page_bg)).show(ui, |ui| {
            ui.columns(3, |cols| {
                let steps = [
                    ("1", "Adapter", "Pick it and click Enter DFU mode."),
                    ("2", "Firmware file", "Choose the file for your board: Candlelight = USB, Slcan = serial port."),
                    ("3", "Flash", "Erased, written and verified, then it restarts. A failed update can simply be repeated."),
                ];
                // all three cards as high as the one whose text wraps to the most lines
                let text_w = cols[0].available_width() - 20.0 - 22.0 - cols[0].spacing().item_spacing.x;
                let text_h = steps
                    .iter()
                    .map(|(_, _, text)| {
                        egui::WidgetText::from(RichText::new(*text))
                            .into_galley(&cols[0], Some(egui::TextWrapMode::Wrap), text_w, egui::TextStyle::Body)
                            .size()
                            .y
                    })
                    .fold(0.0, f32::max);
                let card_h = cols[0].text_style_height(&egui::TextStyle::Body) + cols[0].spacing().item_spacing.y + text_h;
                for (col, (n, title, text)) in cols.iter_mut().zip(steps) {
                    egui::Frame::new()
                        .fill(th((228, 236, 250), (36, 45, 64)))
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(col, |ui| {
                            ui.set_width(ui.available_width());
                            ui.set_min_height(card_h);
                            ui.horizontal(|ui| {
                                let accent = th((45, 90, 170), (110, 160, 240));
                                let (r, painter) = ui.allocate_painter(egui::vec2(22.0, 22.0), egui::Sense::hover());
                                painter.circle_filled(r.rect.center(), 11.0, accent);
                                painter.text(r.rect.center(), egui::Align2::CENTER_CENTER, n, egui::FontId::proportional(13.0), Color32::WHITE);
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(title).strong().color(accent));
                                    ui.label(RichText::new(text).color(C_TEXT()));
                                });
                            });
                        });
                }
            });
        });

        // ---- log at the bottom -------------------------------------------------------------
        egui::Panel::bottom("fwlog").resizable(true).default_size(150.0).frame(egui::Frame::new().inner_margin(egui::Margin::same(12)).fill(page_bg)).show(ui, |ui| {
            match &self.fw_progress {
                Some((p, s)) => ui.add(empty_bar(egui::ProgressBar::new(*p), *p).text(s.as_str()).show_percentage().corner_radius(6.0)),
                None => ui.add(empty_bar(egui::ProgressBar::new(0.0), 0.0).text(if busy { "Working…" } else { "Idle" }).corner_radius(6.0)),
            };
            ui.add_space(6.0);
            fw_card(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                    if self.fw_log.is_empty() {
                        ui.label(RichText::new("Firmware messages appear here.").color(C_TIME()));
                    }
                    for l in &self.fw_log {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&l.t).monospace().color(C_TIME()));
                            ui.label(RichText::new(&l.text).color(l.kind.color()));
                        });
                    }
                });
            });
        });

        // ---- left: the adapter ---------------------------------------------------------------
        egui::Panel::left("fwdev").default_size(400.0).resizable(true).frame(egui::Frame::new().inner_margin(egui::Margin::same(12)).fill(page_bg)).show(ui, |ui| {
            let sel = self.selected();
            let in_dfu = matches!(sel, Some(AdapterRef::Bootloader { .. }));
            fw_card(ui, |ui| {
                fw_step(ui, "1", "Adapter");
                ui.horizontal(|ui| {
                    let text = self.adapters.get(self.sel).map(|a| a.label().to_string()).unwrap_or_else(|| "No adapter found".into());
                    egui::ComboBox::from_id_salt("fwadapter").width(ui.available_width() - 44.0).selected_text(text).show_ui(ui, |ui| {
                        for (i, a) in self.adapters.iter().enumerate() {
                            if ui.selectable_value(&mut self.sel, i, a.label()).clicked() {
                                self.fw_board = None;
                                self.fw_board_key = None;
                                if self.fw_auto {
                                    self.fw_sel = None;
                                }
                            }
                        }
                    });
                    if ui.add_sized([32.0, 24.0], egui::Button::new("⟳")).on_hover_text("Search for adapters again").clicked() {
                        self.refresh();
                    }
                });
                ui.add_space(6.0);
                let (txt, fg, bg) = match &sel {
                    None => ("Not connected: plug in a CANable", C_TIME(), th((233, 236, 242), (50, 54, 64))),
                    Some(AdapterRef::Bootloader { .. }) => ("DFU mode · ready to flash", th((20, 105, 45), (140, 225, 160)), th((223, 244, 228), (30, 62, 40))),
                    Some(_) => ("Firmware running · enter DFU mode to flash", th((40, 70, 140), (150, 185, 245)), th((228, 236, 252), (35, 48, 75))),
                };
                fw_chip(ui, txt, fg, bg);
                if let Some(d) = &self.fw_board {
                    if !d.board.is_empty() {
                        let what = if in_dfu { "Recognised" } else { "Running" };
                        ui.add_space(2.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(format!("{what}:")).strong().color(C_TEXT()));
                            ui.label(RichText::new(d.describe()).color(C_TEXT()));
                        });
                    }
                } else if in_dfu {
                    ui.add_space(2.0);
                    ui.label(RichText::new("Board unknown: choose the firmware for your board yourself. Next time, use Enter DFU mode here so CAN Bench can recognise it.").color(C_TIME()));
                }
                ui.add_space(8.0);
                ui.add_enabled_ui(!busy && sel.is_some(), |ui| {
                    let w = egui::vec2((ui.available_width() - 8.0) / 2.0, 30.0);
                    egui::Grid::new("fwbtn").num_columns(2).spacing([8.0, 8.0]).show(ui, |ui| {
                        if ui.add_sized(w, egui::Button::new("ℹ  Show details")).clicked() {
                            let a = sel.clone().unwrap();
                            self.fw_start(ctx, FwTask::Describe(a), "Reading adapter details…");
                        }
                        if ui.add_enabled_ui(!in_dfu, |ui| ui.add_sized(w, egui::Button::new(if self.fw_identify { "💡  Stop blinking" } else { "💡  Identify (blink)" }))).inner.clicked() {
                            self.fw_identify = !self.fw_identify;
                            let a = sel.clone().unwrap();
                            self.fw_start(ctx, FwTask::Identify(a, self.fw_identify), "Identify");
                        }
                        ui.end_row();
                        if ui.add_enabled_ui(!in_dfu, |ui| ui.add_sized(w, egui::Button::new(RichText::new("⬇  Enter DFU mode").strong()).fill(th((255, 232, 190), (110, 80, 30))))).inner.on_hover_text("Switch the adapter into firmware update mode (no jumper needed with CANable 2.5 firmware)").clicked() {
                            let a = sel.clone().unwrap();
                            self.fw_start(ctx, FwTask::EnterDfu(a), "Enter DFU mode");
                        }
                        if ui.add_enabled_ui(in_dfu, |ui| ui.add_sized(w, egui::Button::new("⬆  Leave DFU mode"))).inner.on_hover_text("Restart the adapter with its firmware").clicked() {
                            self.fw_start(ctx, FwTask::Leave, "Leave DFU mode");
                        }
                        ui.end_row();
                        if ui.add_enabled_ui(in_dfu, |ui| ui.add_sized(w, egui::Button::new("💾  Back up firmware"))).inner.on_hover_text("Read the current firmware into a .dfu file").clicked() {
                            let name = format!("Backup {}.dfu", chrono::Local::now().format("%Y-%m-%d %H-%M"));
                            if let Some(p) = rfd::FileDialog::new().set_directory(&self.own_fw_dir).set_file_name(&name).add_filter("DFU", &["dfu"]).save_file() {
                                self.fw_start(ctx, FwTask::Backup(p), "Backing up the current firmware");
                            }
                        }
                        // only boards that fall into DFU mode by themselves need (and allow) it
                        let boot0 = self.board_caps().is_none_or(|(_, c)| c.boot0_fix);
                        if boot0 && ui.add_enabled_ui(!in_dfu, |ui| ui.add_sized(w, egui::Button::new("⏚  Disable pin BOOT0"))).inner.on_hover_text("For boards that fall into DFU mode by themselves (e.g. MKS Makerbase, Oleksii). 'Enter DFU mode' re-enables it.").clicked() {
                            let a = sel.clone().unwrap();
                            self.fw_start(ctx, FwTask::DisableBoot0(a), "Disable pin BOOT0");
                        }
                        ui.end_row();
                    });
                });
            });
            ui.add_space(10.0);
            self.adapter_photo_panel(ui, in_dfu);
        });

        // ---- right: the firmware file ----------------------------------------------------------
        egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin::same(12)).fill(page_bg)).show(ui, |ui| {
            fw_card(ui, |ui| {
                ui.horizontal(|ui| {
                    fw_step(ui, "2", "Firmware file");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(!busy, egui::Button::new(RichText::new("🌐  Get latest from GitHub").strong())).on_hover_text("Download the newest CANable 2.5 .dfu files").clicked() {
                            let d = self.own_fw_dir.clone();
                            self.fw_start(ctx, FwTask::DownloadLatest(d), "Downloading the latest firmware");
                        }
                        if ui.button("➕  Add file…").on_hover_text("Copy a .dfu or .bin file into the firmware folder").clicked() {
                            if let Some(p) = rfd::FileDialog::new().add_filter("Firmware", &["dfu", "bin"]).pick_file() {
                                let _ = std::fs::create_dir_all(&self.own_fw_dir);
                                if let Some(n) = p.file_name() {
                                    if let Err(e) = std::fs::copy(&p, self.own_fw_dir.join(n)) {
                                        self.fw_log.push(Line { t: self.stamp(Instant::now()), kind: Kind::Err, text: format!("Copy failed: {e}") });
                                    }
                                }
                                self.scan_firmware();
                            }
                        }
                        if ui.button("⟳").on_hover_text("Rescan the firmware folders").clicked() {
                            self.scan_firmware();
                        }
                        let dirs: Vec<String> = self.fw_dirs.iter().map(|d| d.display().to_string()).collect();
                        if ui.button("📂").on_hover_text(format!("Open the firmware folder\n{}", dirs.join("\n"))).clicked() {
                            let _ = std::fs::create_dir_all(&self.own_fw_dir);
                            let _ = std::process::Command::new(if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" }).arg(&self.own_fw_dir).spawn();
                        }
                    });
                });
                if let Some(d) = self.fw_board.clone().filter(|d| !d.board.is_empty()) {
                    let sel = self.fw_sel.and_then(|i| self.fw_files.get(i));
                    match sel {
                        Some(f) if self.fw_auto => fw_banner(ui, &format!("✔  Selected for your adapter ({}): {}", d.describe(), f.name), Kind::Rx),
                        _ if !self.fw_files.iter().any(|f| self.fw_matches(f)) => {
                            fw_banner(ui, &format!("No {} file for your adapter ({}) yet: click Get latest from GitHub.", d.kind, d.describe()), Kind::Warn)
                        }
                        _ => fw_banner(ui, &format!("Your adapter: {}. Files marked ✔ fit it.", d.describe()), Kind::Info),
                    }
                    ui.add_space(6.0);
                }

                if let Some((local, latest)) = self.fw_outdated(None) {
                    fw_banner(ui, &format!("Newer firmware is available: {latest} (your files: {local}). Click Get latest from GitHub."), Kind::Warn);
                    ui.add_space(6.0);
                }

                // the list
                let list_h = (ui.available_height() - 70.0).max(140.0);
                let thumbs: Vec<Option<(egui::TextureHandle, &'static [crate::photos::Photo])>> = (0..self.fw_files.len())
                    .map(|i| {
                        let photos = crate::photos::for_board(&self.fw_files[i].board);
                        photos.first().map(|p| (self.photo_texture(p), photos))
                    })
                    .collect();
                let mut hover_tex: Vec<(&'static [crate::photos::Photo], Vec<egui::TextureHandle>)> = Vec::new();
                for t in thumbs.iter().flatten() {
                    if !hover_tex.iter().any(|(p, _)| std::ptr::eq(*p, t.1)) {
                        let all = t.1.iter().map(|p| self.photo_texture(p)).collect();
                        hover_tex.push((t.1, all));
                    }
                }
                egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(list_h).min_scrolled_height(list_h).show(ui, |ui| {
                    egui::Grid::new("fwfiles").striped(true).num_columns(6).spacing([16.0, 8.0]).min_row_height(36.0).show(ui, |ui| {
                        for h in ["", "Firmware", "Board", "Processor", "Size", ""] {
                            ui.label(RichText::new(h).strong().color(C_TIME()));
                        }
                        ui.end_row();
                        let mut clicked = None;
                        for (i, f) in self.fw_files.iter().enumerate() {
                            match &thumbs[i] {
                                Some((t, photos)) => {
                                    let [w, h] = t.size();
                                    let th_h = 32.0;
                                    let size = egui::vec2((th_h * w as f32 / h as f32).min(76.0), th_h);
                                    let r = ui.add_sized([76.0, th_h], egui::Image::new((t.id(), size)).sense(egui::Sense::click()));
                                    let all = hover_tex.iter().find(|(p, _)| std::ptr::eq(*p, *photos)).map(|(_, v)| v.clone()).unwrap_or_default();
                                    let r = r.on_hover_ui(|ui| {
                                        for (tex, p) in all.iter().zip(photos.iter()) {
                                            let [w, h] = tex.size();
                                            ui.image((tex.id(), egui::vec2(260.0, 260.0 * h as f32 / w as f32)));
                                            ui.label(RichText::new(p.caption).color(C_TIME()));
                                        }
                                    });
                                    if r.clicked() {
                                        clicked = Some(i);
                                    }
                                }
                                None => {
                                    ui.label("");
                                }
                            }
                            let m = self.fw_matches(f);
                            // firmware type as a selectable tag: Candlelight blue, Slcan purple
                            let candle = f.kind.starts_with("Candlelight");
                            let label = if f.kind.is_empty() { f.name.clone() } else if candle { "Candlelight".into() } else { "Slcan".into() };
                            let tint = if candle { th((40, 90, 170), (130, 175, 245)) } else { th((130, 60, 150), (210, 150, 230)) };
                            let row = ui.selectable_label(self.fw_sel == Some(i), RichText::new(label).strong().color(tint)).on_hover_text(f.path.display().to_string());
                            if self.fw_scroll && self.fw_sel == Some(i) {
                                row.scroll_to_me(Some(egui::Align::Center));
                            }
                            if row.clicked() {
                                clicked = Some(i);
                            }
                            let other = self.fw_fits_other_kind(f);
                            ui.label(RichText::new(&f.board).color(C_TEXT()));
                            ui.label(RichText::new(&f.mcu).color(C_TIME()));
                            ui.label(RichText::new(if f.size > 0 { format!("{:.1} KB", f.size as f32 / 1024.0) } else { "–".into() }).color(C_TIME()));
                            if let Some(e) = &f.err {
                                ui.label(RichText::new(e).color(C_ERR()));
                            } else if m {
                                fw_chip(ui, "✔ matches your adapter", th((20, 105, 45), (140, 225, 160)), th((223, 244, 228), (30, 62, 40)));
                            } else if other {
                                fw_chip(ui, "✔ fits (other type)", th((40, 70, 140), (150, 185, 245)), th((228, 236, 252), (35, 48, 75)))
                                    .on_hover_text("Made for your adapter, but the other firmware type");
                            } else {
                                ui.label("");
                            }
                            ui.end_row();
                        }
                        self.fw_scroll = false;
                        if let Some(i) = clicked {
                            self.fw_sel = Some(i);
                            self.fw_auto = false;
                        }
                    });
                    if self.fw_files.is_empty() {
                        ui.add_space(20.0);
                        ui.label(RichText::new("No firmware files yet. Click Get latest from GitHub, or Add file….").color(C_TIME()).size(15.0));
                    }
                });

                // the action
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let sel_dfu = matches!(self.selected(), Some(AdapterRef::Bootloader { .. }));
                    let file_ok = self.fw_sel.and_then(|i| self.fw_files.get(i)).is_some_and(|f| f.file.is_some());
                    let b = egui::Button::new(RichText::new("⚡  Flash firmware").strong().size(16.0).color(if !busy && file_ok && sel_dfu { Color32::WHITE } else { C_TIME() }))
                        .fill(th((40, 140, 70), (45, 125, 70)))
                        .corner_radius(8.0)
                        .min_size(egui::vec2(190.0, 38.0));
                    let resp = ui.add_enabled(!busy && file_ok && sel_dfu, b);
                    if !sel_dfu {
                        resp.clone().on_disabled_hover_text("Switch the adapter into DFU mode first");
                    } else if !file_ok {
                        resp.clone().on_disabled_hover_text("Choose a firmware file");
                    }
                    if resp.clicked() {
                        let f = &self.fw_files[self.fw_sel.unwrap()];
                        if let Some(o) = self.fw_outdated(Some(f)) {
                            self.fw_prompt = Some(o);
                        } else {
                            let file = f.file.clone().unwrap();
                            let msg = format!("Flashing {}", f.name);
                            let leave = self.fw_leave;
                            self.fw_start(ctx, FwTask::Flash(file, leave), &msg);
                        }
                    }
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        if let Some(f) = self.fw_sel.and_then(|i| self.fw_files.get(i)) {
                            let wrong = self.fw_board.as_ref().is_some_and(|d| !d.board.is_empty() && !fwmatch::fits_board(d, &f.board, &f.mcu));
                            if wrong {
                                ui.label(RichText::new(format!("⚠ {} is not made for your adapter's board or processor", f.name)).color(C_WARN()).strong());
                            } else {
                                ui.label(RichText::new(&f.name).strong().color(C_TEXT()));
                            }
                        } else {
                            ui.label(RichText::new("No firmware file selected").color(C_TIME()));
                        }
                        ui.checkbox(&mut self.fw_leave, "Start the new firmware afterwards (leave DFU mode)");
                    });
                });
            });
        });
    }
}

/// `--sequence NAME` or `--command NAME` from the command line, with its `--arg`s.
struct StartRun {
    name: String,
    command: bool,
    node: Option<i64>,
    args: Vec<(String, String)>,
    /// when the adapter was first seen open (the wait for the node starts there)
    since: Option<Instant>,
}

impl App {
    /// Starts the `--sequence` / `--command` run once the node has been heard (its status is then
    /// known to the script), or after 3 s without it.
    fn start_run(&mut self, ctx: &egui::Context) {
        let Some(p) = self.dev.profile.clone() else {
            self.start_seq = None;
            return self.cli_fail("--sequence / --command: load a profile with --profile");
        };
        let r = self.start_seq.as_mut().unwrap();
        let since = *r.since.get_or_insert_with(Instant::now);
        let n = r.node.or_else(|| self.dev.card_node_list().first().copied()).unwrap_or(self.dev.sel_node);
        let heard = self.dev.heard.get(&n).is_some_and(|t| t.elapsed() < Duration::from_millis(1000));
        if p.nodes.is_some() && !heard && since.elapsed() < Duration::from_secs(3) {
            ctx.request_repaint_after(Duration::from_millis(20));
            return;
        }
        let r = self.start_seq.take().unwrap();
        let what = if r.command { "command" } else { "sequence" };
        let arg_defs = if r.command { p.commands.iter().find(|c| c.name == r.name).map(|c| &c.args) } else { p.sequences.iter().find(|s| s.name == r.name).map(|s| &s.args) };
        let Some(defs) = arg_defs else {
            return self.cli_fail(&format!("--{what}: the profile has no {what} called \"{}\"", r.name));
        };
        let mut vals: Vec<f64> = defs.iter().map(|a| a.default).collect();
        for (k, v) in &r.args {
            let Some(i) = defs.iter().position(|a| &a.name == k) else {
                let names: Vec<&str> = defs.iter().map(|a| a.name.as_str()).collect();
                return self.cli_fail(&format!("--arg {k}: {what} \"{}\" has no argument called {k} (it has: {})", r.name, if names.is_empty() { "none".to_string() } else { names.join(", ") }));
            };
            match defs[i].parse_value(v) {
                Ok(x) => vals[i] = x,
                Err(e) => return self.cli_fail(&format!("--arg {e}")),
            }
        }
        if self.exit_after_seq.is_some() {
            self.exit_after_seq = Some(self.dev.log.len());
        }
        if r.command {
            let ci = p.commands.iter().position(|c| c.name == r.name).unwrap();
            let name = r.name.replace('\\', "\\\\").replace('"', "\\\"");
            let list = vals.iter().map(|v| format!("{v:?}")).collect::<Vec<_>>().join(", ");
            let script = if p.reply_match(ci, n).is_some() {
                format!(
                    "let r = send(\"{name}\", n, [{list}]);\n\
                     if is_none(r) {{ check(\"{name}\", false, \"no reply\"); }}\n\
                     else {{ check(\"{name}\", !(\"nack\" in r) && (!(\"status\" in r) || r.status == \"OK\"), `${{r}}`); }}\n"
                )
            } else {
                format!("send_only(\"{name}\", n, [{list}]);\nlog(\"sent\");\n")
            };
            self.run_script(r.name.clone(), script, Vec::new(), false, n, None);
        } else {
            let si = p.sequences.iter().position(|s| s.name == r.name).unwrap();
            if let Some(a) = self.dev.seq_args.get_mut(si) {
                *a = vals;
            }
            self.run_sequence(si, n, None);
        }
    }

    /// A command-line run that cannot start: with --exit, say why and quit (exit code 2).
    fn cli_fail(&mut self, msg: &str) {
        self.note(Kind::Err, msg);
        if self.exit_after_seq.is_some() {
            eprintln!("{msg}");
            std::process::exit(2);
        }
    }
}
