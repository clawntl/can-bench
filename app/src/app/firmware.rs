//! The Firmware page: the adapter, the firmware file, and flashing.

use super::{App, FwFile, Kind, Line};
use crate::device::{AdapterRef, FwTask};
use crate::fwmatch;
use crate::look::{self, Tone};
use eframe::egui::{self, Ui};
use std::path::PathBuf;
use std::time::Instant;
use tidy_ui::{Button, Glyph, Status, Theme};

/// Width of the column with the adapter.
const SIDE: f32 = 372.0;

impl App {
    fn fw_note(&mut self, kind: Kind, text: String) {
        let t = self.stamp(Instant::now());
        self.fw_log.push(Line::new(t, kind, text));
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
    pub(super) fn show_photos(&mut self, ui: &mut Ui, photos: &'static [crate::photos::Photo], width: f32, per_row: usize) {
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
    fn adapter_photos(&mut self, ui: &mut Ui) {
        let detected = self.fw_board.as_ref().filter(|d| !d.board.is_empty()).map(|d| d.board.clone());
        let chosen = self.fw_sel.and_then(|i| self.fw_files.get(i)).map(|f| f.board.clone()).filter(|b| !b.is_empty());
        let guess = detected.is_none();
        let Some(board) = detected.or(chosen) else { return };
        let photos = match crate::photos::for_board(&board) {
            [] => std::slice::from_ref(&crate::photos::UNKNOWN),
            photos => photos,
        };
        if guess {
            tidy_ui::note(ui, "The chosen file is for an adapter that looks like this:");
        }
        let avail = ui.available_width();
        match photos.len() {
            1 => {
                let side = ((avail - 250.0) / 2.0).max(0.0);
                ui.horizontal(|ui| {
                    ui.add_space(side);
                    self.show_photos(ui, photos, avail.min(250.0), 1);
                });
            }
            2 => self.show_photos(ui, photos, (avail - 12.0) / 2.0, 2),
            _ => self.show_photos(ui, photos, (avail - 24.0) / 3.0, 3),
        }
        ui.add_space(6.0);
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

    /// The adapter waits for new firmware.
    fn in_dfu(&self) -> bool {
        self.fw_posed || matches!(self.selected(), Some(AdapterRef::Bootloader { .. }))
    }

    pub(super) fn firmware_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if self.live {
            self.detect_adapter(&ctx);
        }
        self.check_firmware_release();
        self.outdated_prompt(ui);
        tidy_ui::heading(ui, "Firmware", "New firmware for the CAN adapter. If it fails, it can simply be done again.");
        if !self.fw_log.is_empty() || self.fw_busy() {
            let above = egui::Margin { top: 10, ..Default::default() };
            let strip = egui::Panel::bottom("fwlog").resizable(false).show_separator_line(false).frame(egui::Frame::NONE.inner_margin(above));
            strip.show(ui, |ui| self.fw_messages(ui));
        }
        let area = ui.available_rect_before_wrap();
        let split = area.right() - SIDE;
        let left = &mut ui.new_child(egui::UiBuilder::new().id_salt("fwfiles").max_rect(area.with_max_x(split - 14.0)));
        self.files_ui(left, &ctx);
        let right = &mut ui.new_child(egui::UiBuilder::new().id_salt("fwadapter").max_rect(area.with_min_x(split)));
        egui::ScrollArea::vertical().id_salt("fwadapter").auto_shrink(false).show(right, |ui| self.adapter_ui(ui, &ctx));
        ui.advance_cursor_after_rect(area);
    }

    /// The latest message in one line, or all of them.
    fn fw_messages(&mut self, ui: &mut Ui) {
        let t = Theme::of(ui.ctx());
        let open = self.fw_messages_open;
        tidy_ui::groove(ui, |ui| {
            ui.horizontal(|ui| {
                let (mark, name) = if open { (look::Mark::Down, "Hide the messages") } else { (look::Mark::Right, "Show all messages") };
                if look::mark(ui, mark, name).clicked() {
                    self.fw_messages_open = !open;
                }
                match self.fw_log.last().filter(|_| !open) {
                    Some(l) => {
                        look::mono(ui, &l.t, Tone::Dim);
                        look::small_dot(ui, l.kind.dot(&t));
                        look::log_line(ui, &l.text, l.kind.words().ink(&t));
                    }
                    None => _ = look::text(ui, "Messages", Tone::Dim),
                }
            });
            if !open {
                return;
            }
            ui.spacing_mut().interact_size.y = 18.0;
            ui.spacing_mut().item_spacing.y = 2.0;
            egui::ScrollArea::vertical().id_salt("fwlog").max_height(150.0).min_scrolled_height(150.0).auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
                for l in &self.fw_log {
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        look::mono(ui, &l.t, Tone::Dim);
                        look::small_dot(ui, l.kind.dot(&t));
                        ui.add(egui::Label::new(look::inked(&l.text, l.kind.words().ink(&t))).wrap());
                    });
                }
            });
        });
    }

    // ------------------------------------------------------------------ the adapter

    fn adapter_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let sel = self.selected();
        let in_dfu = self.in_dfu();
        ui.horizontal(|ui| {
            ui.set_min_height(tidy_ui::size::CONTROL);
            tidy_ui::title(ui, "Adapter");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.adapter_menu(ui, ctx, sel.clone(), in_dfu);
                if look::tool(ui, Glyph::Reset, "Search for connected adapters").clicked() {
                    self.refresh();
                }
            });
        });
        tidy_ui::card(ui, None, |ui| {
            ui.add_space(8.0);
            self.adapter_photos(ui);
            let width = ui.available_width();
            if self.adapter_choice(ui, width) {
                self.fw_board = None;
                self.fw_board_key = None;
                if self.fw_auto {
                    self.fw_sel = None;
                }
            }
            ui.add_space(2.0);
            let runs = self.fw_board.as_ref().filter(|d| !d.board.is_empty()).map(|d| d.describe());
            match (&sel, in_dfu) {
                (None, _) => tidy_ui::status(ui, Status::Idle, "Not connected"),
                (_, true) => tidy_ui::status(ui, Status::Good, "In DFU mode, ready for new firmware"),
                _ => tidy_ui::status(ui, Status::Idle, "Its firmware is running"),
            };
            if let Some(d) = runs {
                tidy_ui::note(ui, &d);
            } else if in_dfu {
                tidy_ui::note(ui, "Which board it is cannot be read now: choose the file for it yourself.");
            }
            ui.add_space(6.0);
        });
        self.step_ui(ui, ctx, sel, in_dfu);
    }

    /// What to do next, and the button for it.
    fn step_ui(&mut self, ui: &mut Ui, ctx: &egui::Context, sel: Option<AdapterRef>, in_dfu: bool) {
        let file = self.fw_sel.and_then(|i| self.fw_files.get(i));
        let (name, usable) = file.map_or((None, false), |f| (Some(f.name.clone()), f.file.is_some()));
        let other = file.is_some_and(|f| self.fw_board.as_ref().is_some_and(|d| !d.board.is_empty() && !fwmatch::fits_board(d, &f.board, &f.mcu)));
        let mut flash = false;
        tidy_ui::card(ui, None, |ui| {
            ui.add_space(8.0);
            if self.fw_busy() {
                let (part, text) = self.fw_progress.clone().unwrap_or((0.0, "Working\u{2026}".into()));
                let percent = if part > 0.0 { format!("{text} {:.0} %", part * 100.0) } else { text };
                look::strong(ui, &percent);
                ui.add_space(4.0);
                tidy_ui::progress(ui, "Firmware", part);
                tidy_ui::note(ui, "Leave the adapter plugged in.");
            } else if sel.is_none() && !in_dfu {
                look::strong(ui, "Plug in a CANable");
                tidy_ui::note(ui, "Then its board and firmware show up here.");
                ui.add_space(6.0);
                if tidy_ui::wide_button(ui, Glyph::Reset, "Search again", Button::Normal).clicked() {
                    self.refresh();
                }
            } else if !in_dfu {
                look::strong(ui, "First: DFU mode");
                tidy_ui::note(ui, "The adapter takes new firmware only in this mode. CANable 2.5 firmware needs no jumper for it.");
                ui.add_space(6.0);
                if tidy_ui::wide_button(ui, Glyph::Download, "Enter DFU mode", Button::Primary).clicked() {
                    if let Some(a) = sel.clone() {
                        self.fw_start(ctx, FwTask::EnterDfu(a), "Enter DFU mode");
                    }
                }
            } else {
                look::strong(ui, name.as_deref().unwrap_or("Now choose a file in the list"));
                if other {
                    look::banner(ui, "This file is not made for your adapter's board or processor.", Tone::Warning);
                }
                tidy_ui::row(ui, "Start it afterwards", "Leaves DFU mode", |ui| tidy_ui::switch(ui, "Start it afterwards", &mut self.fw_leave));
                flash = ui.add_enabled_ui(usable, |ui| tidy_ui::wide_button(ui, Glyph::Download, "Flash firmware", Button::Primary)).inner.clicked();
            }
            ui.add_space(8.0);
        });
        let Some(f) = self.fw_sel.and_then(|i| self.fw_files.get(i)).filter(|_| flash) else { return };
        if let Some(o) = self.fw_outdated(Some(f)) {
            self.fw_prompt = Some(o);
        } else if let Some(file) = f.file.clone() {
            let what = format!("Flashing {}", f.name);
            self.fw_start(ctx, FwTask::Flash(file, self.fw_leave), &what);
        }
    }

    /// What is needed now and then.
    fn adapter_menu(&mut self, ui: &mut Ui, ctx: &egui::Context, sel: Option<AdapterRef>, in_dfu: bool) {
        let ready = !self.fw_busy() && sel.is_some();
        let mut task: Option<(FwTask, &str)> = None;
        look::menu(ui, "More", 240.0, |ui| {
            if look::menu_item(ui, ready, "Show details") {
                task = sel.clone().map(|a| (FwTask::Describe(a), "Reading adapter details\u{2026}"));
            }
            let blink = if self.fw_identify { "Stop blinking" } else { "Blink its lights" };
            if look::menu_item(ui, ready && !in_dfu, blink) {
                self.fw_identify = !self.fw_identify;
                task = sel.clone().map(|a| (FwTask::Identify(a, self.fw_identify), "Identify"));
            }
            tidy_ui::rule(ui);
            if look::menu_item(ui, ready && in_dfu, "Back up its firmware\u{2026}") {
                let name = format!("Backup {}.dfu", chrono::Local::now().format("%Y-%m-%d %H-%M"));
                if let Some(p) = rfd::FileDialog::new().set_directory(&self.own_fw_dir).set_file_name(&name).add_filter("DFU", &["dfu"]).save_file() {
                    task = Some((FwTask::Backup(p), "Backing up the current firmware"));
                }
            }
            if look::menu_item(ui, ready && in_dfu, "Leave DFU mode") {
                task = Some((FwTask::Leave, "Leave DFU mode"));
            }
            // only boards that fall into DFU mode by themselves need (and allow) it
            if self.board_caps().is_none_or(|(_, c)| c.boot0_fix) && look::menu_item(ui, ready && !in_dfu, "Disable pin BOOT0") {
                task = sel.clone().map(|a| (FwTask::DisableBoot0(a), "Disable pin BOOT0"));
            }
            task.is_some()
        })
        .on_hover_text("Details, backup, and pin BOOT0 for boards that fall into DFU mode by themselves");
        if let Some((task, what)) = task {
            self.fw_messages_open = true;
            self.fw_start(ctx, task, what);
        }
    }

    // ------------------------------------------------------------------ the files

    fn add_firmware(&mut self, p: PathBuf) {
        let _ = std::fs::create_dir_all(&self.own_fw_dir);
        if let Some(n) = p.file_name() {
            if let Err(e) = std::fs::copy(&p, self.own_fw_dir.join(n)) {
                self.fw_note(Kind::Err, format!("Copy failed: {e}"));
            }
        }
        self.scan_firmware();
    }

    fn download_latest(&mut self, ctx: &egui::Context) {
        let d = self.own_fw_dir.clone();
        self.fw_start(ctx, FwTask::DownloadLatest(d), "Downloading the latest firmware");
    }

    fn files_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let idle = !self.fw_busy();
        ui.horizontal(|ui| {
            tidy_ui::title(ui, "Files");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.files_menu(ui);
                // the first thing to do as long as there are none
                let kind = if self.fw_files.is_empty() { Button::Primary } else { Button::Normal };
                let latest = ui.add_enabled_ui(idle, |ui| tidy_ui::icon_button(ui, Glyph::Download, "Get the latest", kind)).inner;
                if latest.on_hover_text("Downloads the newest CANable 2.5 firmware from GitHub").clicked() {
                    self.download_latest(ctx);
                }
            });
        });
        if let Some((local, latest)) = self.fw_outdated(None).filter(|_| idle) {
            if look::banner_with(ui, &format!("Release {latest} is available. Your files are from {local}."), Tone::Info, "Download") {
                self.download_latest(ctx);
            }
        }
        let missing = self.fw_board.clone().filter(|d| !d.board.is_empty() && !self.fw_files.is_empty() && !self.fw_files.iter().any(|f| self.fw_matches(f)));
        if let Some(d) = missing {
            look::banner(ui, &format!("There is no {} file for your adapter ({}) yet. Get the latest.", d.kind, d.describe()), Tone::Warning);
            ui.add_space(6.0);
        }
        let height = ui.available_height();
        tidy_ui::groove(ui, |ui| self.file_list(ui, height - 8.0));
    }

    fn files_menu(&mut self, ui: &mut Ui) {
        look::menu(ui, "More", 230.0, |ui| {
            if look::menu_item(ui, true, "Add a file\u{2026}") {
                if let Some(p) = rfd::FileDialog::new().add_filter("Firmware", &["dfu", "bin"]).pick_file() {
                    self.add_firmware(p);
                }
                return true;
            }
            if look::menu_item(ui, true, "Search the folders again") {
                self.scan_firmware();
                return true;
            }
            if look::menu_item(ui, true, "Open the folder") {
                self.open_firmware_folder();
                return true;
            }
            false
        });
    }

    /// The files, with those for the adapter first.
    fn file_list(&mut self, ui: &mut Ui, height: f32) {
        let photos: Vec<Vec<(egui::TextureHandle, &'static str)>> = (0..self.fw_files.len())
            .map(|i| crate::photos::for_board(&self.fw_files[i].board).iter().map(|p| (self.photo_texture(p), p.caption)).collect())
            .collect();
        let mut fitting = Vec::new();
        let mut rest = Vec::new();
        for (i, f) in self.fw_files.iter().enumerate() {
            if self.fw_matches(f) {
                fitting.insert(0, i);
            } else if self.fw_fits_other_kind(f) {
                fitting.push(i);
            } else {
                rest.push(i);
            }
        }
        let groups = if fitting.is_empty() { vec![("", rest)] } else { vec![("For your adapter", fitting), ("For other boards", rest)] };
        let mut clicked = None;
        egui::ScrollArea::vertical().id_salt("fwfiles").auto_shrink(false).max_height(height).min_scrolled_height(height).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            if self.fw_files.is_empty() {
                ui.add_space((height * 0.35).max(20.0));
                ui.vertical_centered(|ui| tidy_ui::note(ui, "No firmware here yet. Get the latest, or add a file of your own."));
            }
            for (name, files) in groups {
                if !name.is_empty() && !files.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        look::small(ui, name, Tone::Dim);
                    });
                }
                for i in files {
                    let f = &self.fw_files[i];
                    let on = self.fw_sel == Some(i);
                    let (row, ()) = look::table_row(ui, i, 46.0, on, |ui| self.file_cells(ui, f, &photos[i], on));
                    let row = row.on_hover_text(f.path.display().to_string());
                    if self.fw_scroll && on {
                        row.scroll_to_me(Some(egui::Align::Center));
                    }
                    if row.clicked() {
                        clicked = Some(i);
                    }
                }
            }
            self.fw_scroll = false;
        });
        if let Some(i) = clicked {
            self.fw_sel = Some(i);
            self.fw_auto = false;
        }
    }

    fn file_cells(&self, ui: &mut Ui, f: &FwFile, photos: &[(egui::TextureHandle, &'static str)], on: bool) {
        const THUMB: egui::Vec2 = egui::vec2(76.0, 34.0);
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
        ui.add_space(4.0);
        let kind = ["Candlelight", "Slcan"].into_iter().find(|k| f.kind.starts_with(k)).unwrap_or(&f.kind);
        let name = if f.board.is_empty() { &f.name } else { &f.board };
        let size = if f.size > 0 { format!("{:.1} KB", f.size as f32 / 1024.0) } else { String::new() };
        let detail: Vec<&str> = [kind, &f.mcu, &size].into_iter().filter(|s| !s.is_empty()).collect();
        let (detail, tone) = f.err.as_ref().map_or((detail.join(", "), Tone::Dim), |e| (e.clone(), Tone::Error));
        let note = if self.fw_matches(f) {
            "Recommended"
        } else if self.fw_fits_other_kind(f) {
            "The other type"
        } else {
            ""
        };
        look::two_lines(ui, name, &detail, tone, (note, ""), on);
    }
}
