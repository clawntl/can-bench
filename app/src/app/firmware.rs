//! The Firmware Update page: the adapter, the firmware file, and flashing.

use super::{App, FwFile, Kind, Line};
use crate::device::{AdapterRef, FwTask};
use crate::fwmatch;
use crate::look::{self, Tone};
use eframe::egui::{self, Ui};
use std::path::PathBuf;
use std::time::Instant;
use tidy_ui::{Button, Glyph, Theme};

/// Width of the column with the adapter.
const LEFT: f32 = 350.0;

impl App {
    fn fw_note(&mut self, kind: Kind, text: String) {
        let t = self.stamp(Instant::now());
        self.fw_log.push(Line { t, kind, text });
    }

    pub(super) fn open_firmware_folder(&self) {
        let _ = std::fs::create_dir_all(&self.own_fw_dir);
        let program = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        let _ = std::process::Command::new(program).arg(&self.own_fw_dir).spawn();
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
    fn show_photos(&mut self, ui: &mut Ui, photos: &'static [crate::photos::Photo], width: f32, per_row: usize) {
        let tex: Vec<_> = photos.iter().map(|p| (self.photo_texture(p), p.caption)).collect();
        let box_h = width * 0.62;
        for row in tex.chunks(per_row.max(1)) {
            ui.horizontal(|ui| {
                for (t, caption) in row {
                    let [w, h] = t.resolution();
                    let scale = (width / w as f32).min(box_h / h as f32);
                    let size = egui::vec2(w as f32 * scale, h as f32 * scale);
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        if per_row > 1 {
                            ui.add_space(box_h - size.y); // side by side: align the photos at the bottom
                        }
                        ui.image((t.id(), size));
                        look::small(ui, caption, Tone::Dim);
                    });
                }
            });
        }
    }

    /// What the adapter looks like, to check the right firmware is chosen.
    fn adapter_photos(&mut self, ui: &mut Ui, in_dfu: bool) {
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
        tidy_ui::card(ui, Some(&title), |ui| {
            ui.add_space(4.0);
            if !hint.is_empty() {
                tidy_ui::note(ui, hint);
            }
            let avail = ui.available_width();
            match photos.len() {
                1 => self.show_photos(ui, photos, avail.min(300.0), 1),
                2 => self.show_photos(ui, photos, (avail - 12.0) / 2.0, 2),
                _ => self.show_photos(ui, photos, (avail - 24.0) / 3.0, 3),
            }
            ui.add_space(4.0);
        });
    }

    /// "Newer firmware available" question after clicking Flash on an outdated file.
    fn outdated_prompt(&mut self, ui: &Ui) {
        let Some((local, latest)) = self.fw_prompt.clone() else { return };
        let Some(f) = self.fw_sel.and_then(|i| self.fw_files.get(i)) else {
            self.fw_prompt = None;
            return;
        };
        let (name, file, leave) = (f.name.clone(), f.file.clone(), self.fw_leave);
        let (mut open, mut download, mut anyway) = (true, false, false);
        let done = tidy_ui::dialog(ui, "Newer firmware available", 460.0, &mut open, |ui| {
            ui.label(format!("{name} comes from {local}. The latest release is {latest}."));
            tidy_ui::note(ui, "Download the latest files first, then flash the same board's file from it?");
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                download = tidy_ui::icon_button(ui, Glyph::Download, "Download and flash", Button::Primary).clicked();
                anyway = tidy_ui::button(ui, "Flash this file anyway", Button::Normal).clicked();
                tidy_ui::button(ui, "Cancel", Button::Quiet).clicked()
            })
            .inner
        });
        if !open || done == Some(true) || download || anyway {
            self.fw_prompt = None;
        }
        let ctx = ui.ctx().clone();
        if download {
            self.fw_flash_after = Some((name, leave));
            let d = self.own_fw_dir.clone();
            self.fw_start(&ctx, FwTask::DownloadLatest(d), &format!("Downloading firmware {latest}"));
        } else if let Some(file) = file.filter(|_| anyway) {
            self.fw_start(&ctx, FwTask::Flash(file, leave), &format!("Flashing {name}"));
        }
    }

    pub(super) fn firmware_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if self.live {
            self.detect_adapter(&ctx);
        }
        self.check_firmware_release();
        self.outdated_prompt(ui);
        tidy_ui::heading(ui, "Firmware Update", "Choose the adapter and enter DFU mode, choose the file for its board, then flash it. A failed update can simply be repeated.");
        egui::Panel::bottom("fwlog").resizable(true).default_size(150.0).min_size(90.0).show_separator_line(false).frame(egui::Frame::NONE.inner_margin(egui::Margin { top: 10, ..Default::default() })).show(ui, |ui| self.fw_messages(ui));
        let area = ui.available_rect_before_wrap();
        let (left, right) = (area.with_max_x(area.left() + LEFT), area.with_min_x(area.left() + LEFT + 18.0));
        let ui_left = &mut ui.new_child(egui::UiBuilder::new().id_salt("fwleft").max_rect(left));
        egui::ScrollArea::vertical().id_salt("fwleft").auto_shrink(false).show(ui_left, |ui| {
            // clear of the bar
            ui.set_max_width(LEFT - 8.0);
            self.adapter_card(ui, &ctx);
        });
        let ui_right = &mut ui.new_child(egui::UiBuilder::new().id_salt("fwright").max_rect(right));
        self.file_card(ui_right, &ctx);
        ui.advance_cursor_after_rect(area);
    }

    fn fw_messages(&mut self, ui: &mut Ui) {
        let t = Theme::of(ui.ctx());
        let (part, text) = match &self.fw_progress {
            Some((p, s)) => (*p, format!("{s} {:.0} %", p * 100.0)),
            None => (0.0, if self.fw_busy() { "Working\u{2026}".into() } else { "Messages".into() }),
        };
        tidy_ui::caption(ui, &text);
        if self.fw_busy() || part > 0.0 {
            tidy_ui::progress(ui, "Firmware", part);
        }
        look::well(ui, |ui| {
            ui.spacing_mut().interact_size.y = 18.0;
            egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                if self.fw_log.is_empty() {
                    tidy_ui::note(ui, "Firmware messages appear here.");
                }
                for l in &self.fw_log {
                    ui.horizontal(|ui| {
                        look::mono(ui, &l.t, Tone::Dim);
                        ui.colored_label(l.kind.ink(&t), &l.text);
                    });
                }
            });
        });
    }

    fn adapter_card(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let sel = self.selected();
        let busy = self.fw_busy();
        let in_dfu = matches!(sel, Some(AdapterRef::Bootloader { .. }));
        // level with the one of the files, which has buttons
        ui.horizontal(|ui| {
            ui.set_min_height(tidy_ui::size::CONTROL);
            tidy_ui::title(ui, "1. Adapter");
        });
        tidy_ui::card(ui, None, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let width = ui.available_width() - 36.0;
                if self.adapter_choice(ui, width) {
                    self.fw_board = None;
                    self.fw_board_key = None;
                    if self.fw_auto {
                        self.fw_sel = None;
                    }
                }
                if look::tool(ui, Glyph::Reset, "Search for adapters again").clicked() {
                    self.refresh();
                }
            });
            match &sel {
                None => look::chip(ui, "Not connected: plug in a CANable", Tone::Dim),
                Some(AdapterRef::Bootloader { .. }) => look::chip(ui, "DFU mode, ready to flash", Tone::Good),
                Some(_) => look::chip(ui, "Firmware running: enter DFU mode to flash", Tone::Info),
            };
            if let Some(d) = self.fw_board.as_ref().filter(|d| !d.board.is_empty()) {
                let what = if in_dfu { "Recognised" } else { "Running" };
                ui.label(format!("{what}: {}", d.describe()));
            } else if self.fw_board.is_none() && in_dfu {
                tidy_ui::note(ui, "Board unknown: choose the firmware for your board yourself. Next time, use Enter DFU mode here so CAN Bench can recognise it.");
            }
            ui.add_space(4.0);
            ui.add_enabled_ui(!busy && sel.is_some(), |ui| self.adapter_buttons(ui, ctx, sel.clone(), in_dfu));
            ui.add_space(4.0);
        });
        self.adapter_photos(ui, in_dfu);
    }

    fn adapter_buttons(&mut self, ui: &mut Ui, ctx: &egui::Context, sel: Option<AdapterRef>, in_dfu: bool) {
        let mut task: Option<(FwTask, &str)> = None;
        // each half as wide as the card; the buttons may be off on their own
        let wide = |ui: &mut Ui, on: bool, icon: Glyph, text: &str, kind: Button, hint: &str| {
            let r = ui.add_enabled_ui(on, |ui| tidy_ui::wide_button(ui, icon, text, kind)).inner;
            if hint.is_empty() { r.clicked() } else { r.on_hover_text(hint).clicked() }
        };
        ui.columns(2, |c| {
            if wide(&mut c[0], true, Glyph::Window, "Show details", Button::Normal, "") {
                task = sel.clone().map(|a| (FwTask::Describe(a), "Reading adapter details\u{2026}"));
            }
            let blink = if self.fw_identify { "Stop blinking" } else { "Identify (blink)" };
            if wide(&mut c[1], !in_dfu, Glyph::Play, blink, Button::Normal, "") {
                self.fw_identify = !self.fw_identify;
                task = sel.clone().map(|a| (FwTask::Identify(a, self.fw_identify), "Identify"));
            }
            let enter = if in_dfu { Button::Normal } else { Button::Primary };
            if wide(&mut c[0], !in_dfu, Glyph::Download, "Enter DFU mode", enter, "Switch the adapter into firmware update mode (no jumper needed with CANable 2.5 firmware)") {
                task = sel.clone().map(|a| (FwTask::EnterDfu(a), "Enter DFU mode"));
            }
            if wide(&mut c[1], in_dfu, Glyph::Reset, "Leave DFU mode", Button::Normal, "Restart the adapter with its firmware") {
                task = Some((FwTask::Leave, "Leave DFU mode"));
            }
            if wide(&mut c[0], in_dfu, Glyph::Folder, "Back up firmware", Button::Normal, "Read the current firmware into a .dfu file") {
                let name = format!("Backup {}.dfu", chrono::Local::now().format("%Y-%m-%d %H-%M"));
                if let Some(p) = rfd::FileDialog::new().set_directory(&self.own_fw_dir).set_file_name(&name).add_filter("DFU", &["dfu"]).save_file() {
                    task = Some((FwTask::Backup(p), "Backing up the current firmware"));
                }
            }
            // only boards that fall into DFU mode by themselves need (and allow) it
            if self.board_caps().is_none_or(|(_, c)| c.boot0_fix)
                && wide(&mut c[1], !in_dfu, Glyph::Power, "Disable pin BOOT0", Button::Normal, "For boards that fall into DFU mode by themselves (e.g. MKS Makerbase, Oleksii). 'Enter DFU mode' re-enables it.")
            {
                task = sel.clone().map(|a| (FwTask::DisableBoot0(a), "Disable pin BOOT0"));
            }
        });
        if let Some((task, what)) = task {
            self.fw_start(ctx, task, what);
        }
    }

    fn add_firmware(&mut self, p: PathBuf) {
        let _ = std::fs::create_dir_all(&self.own_fw_dir);
        if let Some(n) = p.file_name() {
            if let Err(e) = std::fs::copy(&p, self.own_fw_dir.join(n)) {
                self.fw_note(Kind::Err, format!("Copy failed: {e}"));
            }
        }
        self.scan_firmware();
    }

    fn file_card(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let busy = self.fw_busy();
        ui.horizontal(|ui| {
            tidy_ui::title(ui, "2. Firmware file");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let latest = ui.add_enabled_ui(!busy, |ui| tidy_ui::icon_button(ui, Glyph::Download, "Get latest from GitHub", Button::Normal)).inner;
                if latest.on_hover_text("Download the newest CANable 2.5 .dfu files").clicked() {
                    let d = self.own_fw_dir.clone();
                    self.fw_start(ctx, FwTask::DownloadLatest(d), "Downloading the latest firmware");
                }
                if tidy_ui::icon_button(ui, Glyph::Plus, "Add file", Button::Normal).on_hover_text("Copy a .dfu or .bin file into the firmware folder").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Firmware", &["dfu", "bin"]).pick_file() {
                        self.add_firmware(p);
                    }
                }
                let dirs: Vec<String> = self.fw_dirs.iter().map(|d| d.display().to_string()).collect();
                if look::tool(ui, Glyph::Folder, &format!("Open the firmware folder\n{}", dirs.join("\n"))).clicked() {
                    self.open_firmware_folder();
                }
                if look::tool(ui, Glyph::Reset, "Rescan the firmware folders").clicked() {
                    self.scan_firmware();
                }
            });
        });
        if let Some(d) = self.fw_board.clone().filter(|d| !d.board.is_empty()) {
            match self.fw_sel.and_then(|i| self.fw_files.get(i)) {
                Some(f) if self.fw_auto => look::banner(ui, &format!("Selected for your adapter ({}): {}", d.describe(), f.name), Tone::Good),
                _ if !self.fw_files.iter().any(|f| self.fw_matches(f)) => {
                    look::banner(ui, &format!("No {} file for your adapter ({}) yet: click Get latest from GitHub.", d.kind, d.describe()), Tone::Warning)
                }
                _ => look::banner(ui, &format!("Your adapter: {}. The files that fit it say so.", d.describe()), Tone::Info),
            }
        }
        if let Some((local, latest)) = self.fw_outdated(None) {
            look::banner(ui, &format!("Newer firmware is available: {latest} (your files: {local}). Click Get latest from GitHub."), Tone::Warning);
        }
        let height = (ui.available_height() - 104.0).max(120.0);
        ui.allocate_ui(egui::vec2(ui.available_width(), height), |ui| {
            tidy_ui::groove(ui, |ui| self.file_list(ui, height - 8.0));
        });
        self.flash_card(ui, ctx);
    }

    fn file_list(&mut self, ui: &mut Ui, height: f32) {
        let photos: Vec<Vec<(egui::TextureHandle, &'static str)>> = (0..self.fw_files.len())
            .map(|i| crate::photos::for_board(&self.fw_files[i].board).iter().map(|p| (self.photo_texture(p), p.caption)).collect())
            .collect();
        let mut clicked = None;
        egui::ScrollArea::vertical().id_salt("fwfiles").auto_shrink([false, false]).max_height(height).min_scrolled_height(height).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            if self.fw_files.is_empty() {
                ui.add_space(20.0);
                ui.vertical_centered(|ui| tidy_ui::note(ui, "No firmware files yet. Click Get latest from GitHub, or Add file."));
            }
            for (i, f) in self.fw_files.iter().enumerate() {
                let on = self.fw_sel == Some(i);
                let (row, ()) = look::table_row(ui, i, 42.0, on, |ui| self.file_cells(ui, f, &photos[i]));
                let row = row.on_hover_text(f.path.display().to_string());
                if self.fw_scroll && on {
                    row.scroll_to_me(Some(egui::Align::Center));
                }
                if row.clicked() {
                    clicked = Some(i);
                }
            }
            self.fw_scroll = false;
        });
        if let Some(i) = clicked {
            self.fw_sel = Some(i);
            self.fw_auto = false;
        }
    }

    fn file_cells(&self, ui: &mut Ui, f: &FwFile, photos: &[(egui::TextureHandle, &'static str)]) {
        const THUMB: egui::Vec2 = egui::vec2(76.0, 32.0);
        let narrow = ui.available_width() < 610.0;
        let (place, _) = ui.allocate_exact_size(THUMB, egui::Sense::hover());
        if let Some((t, _)) = photos.first() {
            let [w, h] = t.resolution();
            let size = egui::vec2((THUMB.y * w as f32 / h as f32).min(THUMB.x), THUMB.y);
            ui.put(place, egui::Image::new((t.id(), size))).on_hover_ui(|ui| {
                for (tex, caption) in photos {
                    let [w, h] = tex.resolution();
                    ui.image((tex.id(), egui::vec2(260.0, 260.0 * h as f32 / w as f32)));
                    tidy_ui::note(ui, caption);
                }
            });
        }
        let name = if f.kind.is_empty() {
            f.name.as_str()
        } else if f.kind.starts_with("Candlelight") {
            "Candlelight"
        } else {
            "Slcan"
        };
        if f.board.is_empty() && f.mcu.is_empty() {
            look::cell(ui, 330.0, name, Tone::Plain);
        } else {
            look::cell(ui, 78.0, name, Tone::Plain);
            look::cell(ui, 118.0, &f.board, Tone::Plain);
            look::cell(ui, 78.0, &f.mcu, Tone::Dim);
        }
        if !narrow {
            look::cell(ui, 64.0, &if f.size > 0 { format!("{:.1} KB", f.size as f32 / 1024.0) } else { "\u{2013}".into() }, Tone::Dim);
        }
        if let Some(e) = &f.err {
            look::cell(ui, ui.available_width(), e, Tone::Error);
        } else if self.fw_matches(f) {
            look::chip(ui, if narrow { "Matches" } else { "Matches your adapter" }, Tone::Good);
        } else if self.fw_fits_other_kind(f) {
            look::chip(ui, if narrow { "Fits" } else { "Fits (other type)" }, Tone::Info).on_hover_text("Made for your adapter, but the other firmware type");
        }
    }

    fn flash_card(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let in_dfu = matches!(self.selected(), Some(AdapterRef::Bootloader { .. }));
        let file = self.fw_sel.and_then(|i| self.fw_files.get(i));
        let file_ok = file.is_some_and(|f| f.file.is_some());
        let ready = !self.fw_busy() && file_ok && in_dfu;
        let mut flash = false;
        tidy_ui::card(ui, Some("3. Flash"), |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(48.0);
                ui.vertical(|ui| {
                    match file {
                        Some(f) if self.fw_board.as_ref().is_some_and(|d| !d.board.is_empty() && !fwmatch::fits_board(d, &f.board, &f.mcu)) => {
                            tidy_ui::warning(ui, &format!("{} is not made for your adapter's board or processor", f.name))
                        }
                        Some(f) => _ = ui.label(&f.name),
                        None => tidy_ui::note(ui, "No firmware file selected"),
                    }
                    look::tick(ui, &mut self.fw_leave, "Start the new firmware afterwards").on_hover_text("Leave DFU mode when it is written");
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let kind = if in_dfu { Button::Primary } else { Button::Normal };
                    let button = tidy_ui::button_enabled(ui, ready, "Flash firmware", kind);
                    let button = match (in_dfu, file_ok) {
                        (false, _) => button.on_disabled_hover_text("Switch the adapter into DFU mode first"),
                        (true, false) => button.on_disabled_hover_text("Choose a firmware file"),
                        _ => button,
                    };
                    flash = button.clicked();
                });
            });
        });
        let Some(f) = self.fw_sel.and_then(|i| self.fw_files.get(i)).filter(|_| flash) else { return };
        if let Some(o) = self.fw_outdated(Some(f)) {
            self.fw_prompt = Some(o);
        } else if let Some(file) = f.file.clone() {
            let what = format!("Flashing {}", f.name);
            self.fw_start(ctx, FwTask::Flash(file, self.fw_leave), &what);
        }
    }
}
