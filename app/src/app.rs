//! The window: state and logic. The pages are in `app/`: `shell.rs` (list of pages, status bar,
//! settings), `connection.rs`, `traffic.rs`, `dash.rs` (Device) and `firmware.rs`.

use crate::can::{self, CanFrame};
use crate::device::{self, AdapterRef, BusMode, Cmd, Ev, FwEv, FwTask, Link, OpenConfig};
use crate::dfufile;
use crate::fwmatch::{self, Detected};
use crate::periodic::{self, Entry, Job, TxSpec};
use crate::settings::{self, Look, Settings};
use eframe::egui::{self, Color32};
use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use tidy_store::Store;
use tidy_ui::Theme;
use tidy_update_ui::Updates;

mod connection;
mod dash;
mod devtab;
mod firmware;
mod ink;
mod shell;
mod trace;
mod traffic;
mod widgets;
use devtab::{DevState, OUTPUT_TAG};
use trace::{Line, Trace};
pub use shell::Restart;

const NOMINAL: [u32; 14] = [5_000, 10_000, 20_000, 33_333, 50_000, 62_500, 83_333, 100_000, 125_000, 250_000, 500_000, 800_000, 1_000_000, 0];
const DATA: [u32; 9] = [1_000_000, 2_000_000, 4_000_000, 5_000_000, 8_000_000, 10_000_000, 500_000, 3_000_000, 0];

#[derive(Clone, Copy, PartialEq, Debug)]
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
    /// Its colour in the logs, made from those of the theme.
    fn ink(self, t: &Theme) -> Color32 {
        match self {
            Kind::Tx | Kind::Info => t.dim,
            Kind::Rx => t.good,
            Kind::Echo => t.good.lerp_to_gamma(t.warning, 0.55),
            Kind::Text | Kind::Note => t.text,
            Kind::Warn => t.warning,
            Kind::Err => t.error,
        }
    }

    /// The dot before its line in a log, if it stands out from the others.
    fn dot(self, t: &Theme) -> Option<Color32> {
        matches!(self, Kind::Rx | Kind::Warn | Kind::Err).then(|| self.ink(t))
    }

    fn words(self) -> crate::look::Tone {
        if matches!(self, Kind::Tx | Kind::Info) { crate::look::Tone::Dim } else { crate::look::Tone::Plain }
    }
}

struct IdStat {
    frame: CanFrame,
    /// what it means, by the profile
    dec: String,
    count: u64,
    last: Instant,
    period_ms: f64,
}

#[derive(PartialEq, Clone, Copy, Debug)]
enum Tab {
    Connection,
    Traffic,
    Device,
    Firmware,
    Settings,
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
    /// why the adapter does not open, or is closed
    problem: Option<String>,
    identify: bool,
    // trace
    trace: Trace,
    /// go to the newest line, once
    to_newest: bool,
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
    /// the frame of the list that is being changed
    editing: Option<usize>,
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
    fw_messages_open: bool,
    /// for pictures: as if the adapter were in DFU mode
    fw_posed: bool,
    // the app itself
    settings: Store<Settings>,
    /// `--look`, `--dark`: until the theme is changed. With the setting it stands in for.
    look_once: Option<(Look, Look)>,
    section: shell::Section,
    updates: Updates,
    /// look for updates when the app starts, if the user wants that
    look_for_updates: bool,
    /// an update is being installed: what was sending has been stopped
    updating: bool,
    restart: Restart,
    /// not a picture for the documentation
    live: bool,
    // device profile page
    dev: DevState,
    started: Instant,
    auto: Option<devtab::Auto>,
    /// `--sequence NAME` / `--command NAME`: run it once the adapter is open
    start_seq: Option<StartRun>,
    /// --exit: print the sequence's log and quit when it ends (exit code 1 on failure)
    exit_after_seq: Option<usize>,
    /// `--file PATH` (with --sequence): what that sequence's `pick_file` returns; taken by the first run
    pub(crate) seq_file: Option<String>,
    /// `--yes` (with --sequence): that sequence's `confirm` answers OK; taken by the first run
    pub(crate) seq_yes: bool,
}

fn own_firmware_dir() -> PathBuf {
    settings::data_dir().join("Firmware")
}

fn known_adapters_file() -> PathBuf {
    settings::data_dir().join("adapters.txt")
}

fn periodic_file() -> PathBuf {
    settings::data_dir().join("periodic.json")
}

impl App {
    /// `args` are the command line's; `live` is off for pictures of the window.
    pub fn new(ctx: &egui::Context, args: Vec<String>, live: bool, restart: Restart) -> Self {
        let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
        let flag = |name: &str| args.iter().any(|a| a == name);
        let settings = settings::open();
        let look = match arg("--look").as_deref() {
            Some("light") => Some(Look::Light),
            Some("dark") => Some(Look::Dark),
            _ => flag("--dark").then_some(Look::Dark),
        };
        let look_once = look.map(|l| (l, settings.value.look));
        let own = own_firmware_dir();
        let mut dirs = vec![own.clone()];
        let hud = PathBuf::from(r"C:\Program Files (x86)\HUD ECU Hacker\Driver\CANable Firmware Update\Firmware");
        if hud.is_dir() {
            dirs.push(hud);
        }
        let mut app = App {
            ctx: ctx.clone(),
            tab: Tab::Connection,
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
            problem: None,
            identify: false,
            trace: Trace::default(),
            to_newest: false,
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
            editing: None,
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
            fw_messages_open: false,
            fw_posed: false,
            settings,
            look_once,
            section: shell::Section::General,
            updates: shell::updates(),
            look_for_updates: live && !flag("--exit") && !flag("--no-update-check"),
            updating: false,
            restart,
            live,
            dev: DevState::new(),
            started: Instant::now(),
            auto: None,
            start_seq: None,
            exit_after_seq: None,
            seq_file: None,
            seq_yes: false,
        };
        app.refresh();
        app.scan_firmware();
        app.sync_periodic();
        // command-line options used for demos and documentation screenshots
        if let Some(p) = arg("--profile") {
            app.dev.load(PathBuf::from(p));
            // The adapter isn't open yet, so use the profile's bus settings
            // (otherwise `--open` would open at the 500k default).
            if let Some(b) = app.dev.profile.as_ref().and_then(|p| p.bus.clone()) {
                app.apply_bus(&b);
            }
        }
        if flag("--open") {
            app.open(ctx);
        }
        if app.link.is_some() || flag("--periodic") {
            app.tab = Tab::Traffic;
        }
        if flag("--edit-layout") {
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
            app.seq_yes = flag("--yes");
            let run_args = args.windows(2).filter(|w| w[0] == "--arg").map(|w| match w[1].split_once('=') {
                Some((k, v)) => (k.trim().to_string(), v.to_string()),
                None => (w[1].clone(), String::new()),
            });
            app.start_seq = Some(StartRun { name, command, node: arg("--node").and_then(|n| n.parse().ok()), args: run_args.collect(), since: None });
            if flag("--exit") {
                app.exit_after_seq = Some(0);
            }
        }
        if flag("--autopilot") {
            app.auto = Some(devtab::Auto::default());
        }
        if flag("--device") {
            app.tab = Tab::Device;
        }
        if let Some(board) = arg("--board").filter(|_| !live) {
            app.fw_board = Some(Detected { kind: "Candlelight".into(), board, mcu: arg("--mcu").unwrap_or_default() });
            app.fw_posed = flag("--dfu");
            app.auto_select_firmware();
        }
        if flag("--firmware") {
            app.tab = Tab::Firmware;
        }
        if flag("--periodic") {
            app.settings.value.transmit = true;
        }
        if flag("--settings") {
            app.tab = Tab::Settings;
        }
        if flag("--updates") {
            app.tab = Tab::Settings;
            app.section = shell::Section::Updates;
            app.look_for_updates = true;
        }
        app
    }

    fn stamp(&self, at: Instant) -> String {
        let d = at.saturating_duration_since(self.base_inst);
        let w = self.base_wall + chrono::Duration::from_std(d).unwrap_or_default();
        w.format("%H:%M:%S%.3f").to_string()
    }

    fn push(&mut self, at: Instant, kind: Kind, text: String) {
        self.push_line(Line::new(self.stamp(at), kind, text));
    }

    fn push_line(&mut self, line: Line) {
        self.log_to_file(&line.t, &line.full_text());
        self.trace.push(line);
    }

    /// A line for the file only: the trace shows it in another way.
    fn log_to_file(&mut self, t: &str, text: &str) {
        if let Some((w, _)) = &mut self.logfile {
            let _ = writeln!(w, "{t}  {text}");
        }
    }

    fn push_frame(&mut self, at: Instant, kind: Kind, f: &CanFrame, dec: String) {
        let text = if self.dev.decode_trace { dec } else { String::new() };
        self.push_line(Line { frame: Some(f.clone()), ..Line::new(self.stamp(at), kind, text) });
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
        if let Err(e) = self.try_open(ctx) {
            self.note(Kind::Err, &e);
            self.problem = Some(e);
        }
    }

    fn try_open(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.problem = None;
        let adapter = self.selected().ok_or("No adapter found. Plug in a CANable.")?;
        let filters = can::parse_filters(&self.filters)?;
        let caps = self.board_caps();
        if let Some((board, c)) = &caps {
            if self.fd && !c.can_fd {
                return Err(format!("{board} supports classic CAN only: switch off CAN FD."));
            }
            let fastest = if self.fd { self.baud(true).max(self.baud(false)) } else { self.baud(false) };
            if fastest > c.max_bitrate {
                let max = crate::timing::fmt_baud(c.max_bitrate as f64);
                return Err(format!("{board}: its CAN transceiver allows at most {max} baud."));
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
        Ok(())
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
                    let (dec, results) = self.dev.on_frame(&f, at, true);
                    self.update_table(&f, at, &dec);
                    for (k, t) in results {
                        self.dev_log(k, t);
                    }
                    if self.paused {
                        continue;
                    }
                    if self.suppress && !self.seen.insert(f.clone()) {
                        continue;
                    }
                    self.push_frame(at, Kind::Rx, &f, dec);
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
                        self.push_frame(at, Kind::Tx, &f, dec);
                    }
                }
                Ev::Echo(f) => {
                    self.echo_count += 1;
                    if !self.paused {
                        // a check mark at the frame; a line of its own only if that is not there
                        if self.trace.acknowledge(&f) {
                            let t = self.stamp(at);
                            self.log_to_file(&t, &f.display());
                        } else if !self.hide_periodic_tx {
                            self.push_frame(at, Kind::Echo, &f, String::new());
                        }
                    }
                }
                Ev::Busload(p) => {
                    self.busload = Some((p, at));
                    // the bar at the bottom shows it
                    if p > 0 && !self.paused {
                        let t = self.stamp(at);
                        self.log_to_file(&t, &format!("Busload: {p} %"));
                    }
                }
                Ev::Opened { fd, desc } => {
                    self.is_open = true;
                    self.link_fd = fd;
                    self.dev.shared.lock().unwrap().link_fd = fd;
                    self.link_desc = desc;
                    self.bus_state = ("Bus Active".into(), 0);
                    self.push(at, Kind::Note, "Adapter is open".into());
                    self.dev.read_since = Some(Instant::now());
                    self.sync_periodic();
                }
                Ev::Closed(err) => {
                    if let Some(e) = err {
                        self.push(at, Kind::Err, e.clone());
                        // it did not open: back to where that is put right
                        if !self.is_open && self.tab == Tab::Traffic {
                            self.tab = Tab::Connection;
                        }
                        self.problem = Some(e);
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

    fn update_table(&mut self, f: &CanFrame, at: Instant, dec: &str) {
        let key = (f.ext, f.id);
        match self.table.get_mut(&key) {
            Some(s) => {
                let dt = at.saturating_duration_since(s.last).as_secs_f64() * 1000.0;
                s.period_ms = if s.count == 1 { dt } else { s.period_ms * 0.8 + dt * 0.2 };
                s.count += 1;
                s.last = at;
                s.frame = f.clone();
                s.dec = dec.into();
            }
            None => {
                self.table.insert(key, IdStat { frame: f.clone(), dec: dec.into(), count: 1, last: at, period_ms: 0.0 });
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
            // before opening, FD rows are checked against the CAN FD setting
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
        self.fw_log.push(Line::new(self.stamp(Instant::now()), Kind::Note, what.to_string()));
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
                    self.fw_log.push(Line::new(self.stamp(Instant::now()), kind, s));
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
                    (true, None) => self.fw_log.push(Line::new(self.stamp(Instant::now()), Kind::Err, format!("The latest release has no file called {name}; nothing was flashed. Choose a file."))),
                    (false, _) => self.fw_log.push(Line::new(self.stamp(Instant::now()), Kind::Err, "The download did not finish; nothing was flashed.".into())),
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
        if !self.fw_tag_asked && self.live {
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
    /// - normal mode: ask its firmware once (only while it is not open,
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
                self.fw_log.push(Line::new(self.stamp(Instant::now()), Kind::Info, text));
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

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_link();
        self.poll_fw();
        self.poll_dev();

        // before anything else, whatever is open or has the keyboard
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.stop_periodic();
        }
        if self.link.is_some() || self.fw_busy() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        self.frame(ui);

        self.read_popup(&ctx);
        if self.is_open && self.start_seq.is_some() {
            self.start_run(&ctx);
        } else if self.start_seq.is_some() && self.exit_after_seq.is_some() {
            // --exit (scripted): don't wait for ever on an adapter that didn't open
            if self.started.elapsed() > Duration::from_secs(5) {
                self.start_seq = None;
                self.cli_fail("--exit: the CAN adapter is not open (not connected, the wrong one chosen on the Connection page, or open in another program)");
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        if self.auto.is_some() {
            self.autopilot();
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_settings();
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
