//! The CAN Terminal page: adapter and bus settings, sending, the trace and the table of IDs.

use super::{App, Kind, DATA, NOMINAL};
use crate::device::{AdapterRef, BusMode, Cmd};
use crate::look::{self, Tone};
use crate::periodic::Entry;
use eframe::egui::{self, Ui};
use std::time::Duration;
use tidy_ui::{Button, Choice, Glyph, Theme};

fn baud_text(b: u32) -> String {
    if b == 0 {
        "Custom".into()
    } else {
        format!("{} baud", crate::timing::fmt_baud(b as f64))
    }
}

/// What a bit rate can be: those of the list, from and to if typed in, and the sample points.
struct Speeds<'a>(&'a [u32], (u32, u32), (f64, f64));

/// A bit rate from a list or typed in, and its sample point.
fn speed(ui: &mut Ui, name: &str, baud: &mut u32, custom: &mut u32, point: &mut f64, Speeds(list, range, points): Speeds) {
    let names: Vec<String> = list.iter().map(|b| baud_text(*b)).collect();
    let choices: Vec<Choice<u32>> = list.iter().zip(&names).map(|(b, n)| Choice::new(*b, n)).collect();
    look::long_choice(ui, &format!("{name} bit rate"), baud, &choices, 122.0);
    if *baud == 0 {
        look::number(ui, egui::DragValue::new(custom).range(range.0..=range.1).suffix(" baud"), 112.0);
    }
    look::number(ui, egui::DragValue::new(point).range(points.0..=points.1).speed(0.5).suffix(" %"), 64.0).on_hover_text(format!("{name} sample point"));
}

fn entered(ui: &Ui, field: &egui::Response) -> bool {
    field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

impl App {
    /// The list of adapters. True if another one was chosen.
    pub(super) fn adapter_choice(&mut self, ui: &mut Ui, width: f32) -> bool {
        let mut choices: Vec<Choice<usize>> = self.adapters.iter().enumerate().map(|(i, a)| Choice::new(i, a.label())).collect();
        if choices.is_empty() {
            choices.push(Choice { enabled: false, ..Choice::new(self.sel, "No adapter found") });
        }
        tidy_ui::dropdown(ui, "Adapter", &mut self.sel, &choices, width)
    }

    fn board_text(&self) -> String {
        let Some((board, c)) = self.board_caps() else {
            return if self.is_open { self.link_desc.clone() } else { "Connect a CANable, choose it and open it".into() };
        };
        let kind = if c.can_fd { "CAN FD" } else { "classic CAN" };
        let channels = if c.channels > 1 { format!(", {} channels", c.channels) } else { String::new() };
        format!("{board}: {kind} up to {} baud{channels}", crate::timing::fmt_baud(c.max_bitrate as f64))
    }

    pub(super) fn terminal_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let locked = self.link.is_some();
        let hint = self.board_text();
        tidy_ui::heading_with(ui, "CAN Terminal", &hint, |ui| {
            if !locked {
                if tidy_ui::button(ui, "Open", Button::Primary).clicked() {
                    self.open(&ctx);
                }
            } else if tidy_ui::button(ui, "Close", Button::Normal).clicked() {
                self.close();
            }
            ui.add_enabled_ui(!locked, |ui| {
                if look::tool(ui, Glyph::Reset, "Search for connected adapters").clicked() {
                    self.refresh();
                }
                self.adapter_choice(ui, 330.0);
            });
            ui.add_enabled_ui(self.is_open, |ui| {
                if look::tick(ui, &mut self.identify, "Identify").on_hover_text("Blink the adapter's LEDs").changed() {
                    if let Some(l) = &self.link {
                        let _ = l.tx.send(Cmd::Identify(self.identify));
                    }
                }
            });
        });
        tidy_ui::card(ui, None, |ui| {
            ui.add_enabled_ui(!locked, |ui| self.bus_settings(ui));
        });
        tidy_ui::card(ui, None, |ui| self.send_ui(ui));
        self.tools(ui);
        look::well(ui, |ui| {
            if self.view_table {
                self.table_view(ui);
            } else {
                self.trace_view(ui);
            }
        });
    }

    fn bus_settings(&mut self, ui: &mut Ui) {
        let caps = self.board_caps();
        let fd_ok = caps.as_ref().is_none_or(|(_, c)| c.can_fd);
        let max_data = caps.as_ref().map_or(10_000_000, |(_, c)| c.max_bitrate);
        if !fd_ok {
            self.fd = false;
        }
        ui.horizontal_wrapped(|ui| {
            look::text(ui, "Bit rate", Tone::Dim);
            speed(ui, "Nominal", &mut self.nom_baud, &mut self.nom_custom, &mut self.nom_sp, Speeds(&NOMINAL, (1_000, 1_000_000), (50.0, 90.0)));
            ui.add_space(10.0);
            let fd = look::tick_enabled(ui, fd_ok, &mut self.fd, "CAN FD");
            if let Some((board, _)) = caps.as_ref().filter(|_| !fd_ok) {
                fd.on_disabled_hover_text(format!("{board} supports classic CAN only"));
            }
            ui.add_enabled_ui(self.fd, |ui| {
                let list: Vec<u32> = DATA.into_iter().filter(|&b| b <= max_data).collect();
                speed(ui, "Data", &mut self.data_baud, &mut self.data_custom, &mut self.data_sp, Speeds(&list, (100_000, max_data), (50.0, 80.0)));
            });
            look::keep_together(ui, 250.0);
            look::text(ui, "Mode", Tone::Dim);
            let modes = [
                Choice::new(BusMode::Normal, "Normal"),
                Choice { note: "No acknowledge", ..Choice::new(BusMode::ListenOnly, "Silent") },
                Choice::new(BusMode::LoopbackInternal, "Loopback internal"),
                Choice::new(BusMode::LoopbackExternal, "Loopback external"),
            ];
            tidy_ui::dropdown(ui, "Mode", &mut self.mode, &modes, 180.0);
        });
        ui.horizontal_wrapped(|ui| {
            look::tick(ui, &mut self.auto_retx, "Auto retransmit").on_hover_text("Off = one-shot: a packet that is not acknowledged is sent only once");
            look::tick(ui, &mut self.echo, "Show Tx echo (ACK)").on_hover_text("Show sent packets again in olive when another node acknowledged them");
            // only for boards with a software switch
            if caps.as_ref().is_none_or(|(_, c)| c.termination) {
                look::tick(ui, &mut self.termination, "120 \u{2126} termination").on_hover_text("Only boards with a software switch");
            }
            look::tick(ui, &mut self.busload_on, "Bus load report");
            look::keep_together(ui, 380.0);
            look::text(ui, "Host filter", Tone::Dim);
            look::code_field(ui, &mut self.filters, "e.g. 7E8,7FF; 18DA00F1,1FFF00FF", 290.0)
                .on_hover_text("Up to 8 'ID,mask' pairs. Only matching IDs are sent from the adapter to the PC. Empty = everything.");
        });
    }

    fn send_ui(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            look::text(ui, "ID", Tone::Dim);
            look::code_field(ui, &mut self.tx.id, "", 90.0);
            look::text(ui, "Data", Tone::Dim);
            let data = look::code_field(ui, &mut self.tx.data, "hex bytes", 300.0);
            let enter = entered(ui, &data);
            look::tick(ui, &mut self.tx.ext, "29 bit");
            look::tick(ui, &mut self.tx.rtr, "RTR");
            look::tick_enabled(ui, self.fd, &mut self.tx.fd, "FD");
            look::tick_enabled(ui, self.fd && self.tx.fd, &mut self.tx.brs, "BRS");
            look::tick(ui, &mut self.pad8, "Pad to 8");
            let kind = if self.is_open { Button::Primary } else { Button::Normal };
            look::keep_together(ui, 200.0);
            if tidy_ui::button_enabled(ui, self.is_open, "Send", kind).clicked() || (enter && self.is_open) {
                self.send();
            }
            let active = self.periodic.iter().filter(|e| e.on).count();
            let name = match (self.show_periodic, active) {
                (true, _) => "Hide periodic".into(),
                (false, 0) => "Periodic".into(),
                (false, n) => format!("Periodic ({n} on)"),
            };
            if tidy_ui::button(ui, &name, Button::Normal).on_hover_text("Frames sent automatically at a fixed interval").clicked() {
                self.show_periodic = !self.show_periodic;
            }
        });
        if self.show_periodic {
            tidy_ui::rule(ui);
            self.periodic_ui(ui);
        }
        if matches!(self.selected(), Some(AdapterRef::Slcan { .. })) && self.is_open {
            tidy_ui::rule(ui);
            ui.horizontal(|ui| {
                look::text(ui, "Slcan command", Tone::Dim);
                let field = look::code_field(ui, &mut self.raw_cmd, "e.g. V", 200.0);
                let enter = entered(ui, &field);
                if (tidy_ui::button(ui, "Send command", Button::Normal).clicked() || enter) && !self.raw_cmd.is_empty() {
                    if let Some(l) = &self.link {
                        let _ = l.tx.send(Cmd::Raw(self.raw_cmd.clone()));
                    }
                }
            });
        }
    }

    fn periodic_ui(&mut self, ui: &mut Ui) {
        let mut changed = false;
        let mut remove = None;
        let mut to_send_bar = None;
        ui.horizontal_wrapped(|ui| {
            look::strong(ui, "Periodic transmit");
            if tidy_ui::button(ui, "Stop all (Esc)", Button::Normal).on_hover_text("Untick every row. Esc works anywhere in the window.").clicked() {
                self.stop_periodic();
            }
            if tidy_ui::button(ui, "Start all", Button::Normal).clicked() {
                for e in &mut self.periodic {
                    e.on = true;
                    e.sent = 0;
                }
                changed = true;
            }
            if tidy_ui::icon_button(ui, Glyph::Plus, "Add from the Send bar", Button::Normal).clicked() {
                self.periodic.push(Entry::new(self.tx.clone()));
                changed = true;
            }
            look::tick(ui, &mut self.hide_periodic_tx, "Hide periodic Tx in trace");
            if !self.is_open {
                look::keep_together(ui, 330.0);
                look::small(ui, "Ticked rows start sending when the adapter is open.", Tone::Dim);
            }
        });
        if self.periodic.is_empty() {
            tidy_ui::note(ui, "No rows yet. Fill in the Send bar and click Add from the Send bar.");
            return;
        }
        let fd_ok = self.fd;
        egui::ScrollArea::both().id_salt("periodic").max_height(200.0).auto_shrink([false, true]).show(ui, |ui| {
            egui::Grid::new("periodic").num_columns(13).spacing([10.0, 4.0]).min_col_width(20.0).min_row_height(20.0).show(ui, |ui| {
                for h in ["On", "Name", "ID", "Data", "29 bit", "RTR", "FD", "BRS", "Every", "Sent", "", "", ""] {
                    look::column(ui, h);
                }
                ui.end_row();
                for (i, e) in self.periodic.iter_mut().enumerate() {
                    let before = (e.on, e.spec.clone(), e.period_ms, e.name.clone());
                    if look::tick_only(ui, &mut e.on, "On").changed() && e.on {
                        e.sent = 0;
                    }
                    look::code_field(ui, &mut e.name, "name", 130.0);
                    look::code_field(ui, &mut e.spec.id, "", 80.0);
                    look::code_field(ui, &mut e.spec.data, "", 215.0);
                    look::tick_only(ui, &mut e.spec.ext, "29 bit");
                    look::tick_only(ui, &mut e.spec.rtr, "RTR");
                    ui.add_enabled_ui(fd_ok || e.spec.fd, |ui| look::tick_only(ui, &mut e.spec.fd, "FD"));
                    ui.add_enabled_ui(e.spec.fd, |ui| look::tick_only(ui, &mut e.spec.brs, "BRS"));
                    look::number(ui, egui::DragValue::new(&mut e.period_ms).range(1..=60_000).suffix(" ms"), 84.0);
                    look::mono(ui, &e.sent.to_string(), Tone::Info);
                    if look::mark(ui, look::Mark::Up, "Copy into the Send bar").clicked() {
                        to_send_bar = Some(e.spec.clone());
                    }
                    if look::mark(ui, look::Mark::Close, "Delete this row").clicked() {
                        remove = Some(i);
                    }
                    look::small(ui, e.err.as_deref().unwrap_or_default(), Tone::Error);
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

    fn tools(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            tidy_ui::segments(ui, &mut self.view_table, &[(false, "Trace"), (true, "Live ID table")]);
            if tidy_ui::button(ui, "Clear", Button::Normal).clicked() {
                self.trace.clear();
                self.table.clear();
                self.seen.clear();
                self.rx_count = 0;
                self.tx_count = 0;
                self.echo_count = 0;
            }
            look::tick(ui, &mut self.autoscroll, "Scroll to bottom");
            look::tick(ui, &mut self.paused, "Pause");
            if look::tick(ui, &mut self.suppress, "Hide repeats").on_hover_text("Show each identical packet (same ID and data) only once").changed() {
                self.seen.clear();
            }
            let logging = self.logfile.is_some();
            if tidy_ui::button(ui, if logging { "Stop logging" } else { "Start logging" }, Button::Normal).clicked() {
                self.toggle_log();
            }
            if tidy_ui::button(ui, "Save trace", Button::Normal).clicked() {
                if let Some(p) = rfd::FileDialog::new().set_file_name("trace.txt").save_file() {
                    let text: String = self.trace.iter().map(|l| format!("{}  {}\n", l.t, l.text)).collect();
                    if let Err(e) = std::fs::write(&p, text) {
                        self.note(Kind::Err, &format!("Cannot save: {e}"));
                    }
                }
            }
            let field = tidy_ui::text_field(ui, &mut self.comment, "comment", 150.0);
            let enter = entered(ui, &field);
            if (tidy_ui::button(ui, "Add comment", Button::Normal).clicked() || enter) && !self.comment.is_empty() {
                let c = std::mem::take(&mut self.comment);
                self.note(Kind::Note, &c);
            }
        });
        ui.add_space(2.0);
    }

    fn trace_view(&mut self, ui: &mut Ui) {
        let t = Theme::of(ui.ctx());
        let row_h = ui.text_style_height(&egui::TextStyle::Monospace) + 2.0;
        // lines of a trace, not of controls
        ui.spacing_mut().interact_size.y = row_h;
        ui.spacing_mut().item_spacing.y = 2.0;
        egui::ScrollArea::both().id_salt("trace").auto_shrink([false, false]).stick_to_bottom(self.autoscroll).show_rows(ui, row_h, self.trace.len(), |ui, range| {
            for l in &self.trace[range] {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    look::mono(ui, &l.t, Tone::Dim);
                    look::mono_in(ui, &l.text, l.kind.ink(&t), false);
                });
            }
        });
    }

    fn table_view(&mut self, ui: &mut Ui) {
        egui::ScrollArea::both().id_salt("ids").auto_shrink([false, false]).show(ui, |ui| {
            if self.table.is_empty() {
                tidy_ui::note(ui, "Received IDs appear here with their latest data, count and repeat period.");
                return;
            }
            egui::Grid::new("ids").num_columns(5).spacing([24.0, 3.0]).min_row_height(18.0).show(ui, |ui| {
                for h in ["ID", "Data", "Flags", "Count", "Period"] {
                    look::column(ui, h);
                }
                ui.end_row();
                for s in self.table.values() {
                    let tone = if s.last.elapsed() < Duration::from_millis(300) { Tone::Good } else { Tone::Plain };
                    look::mono(ui, &s.frame.id_text(), tone);
                    look::mono(ui, &if s.frame.rtr { "RTR".into() } else { s.frame.data_text() }, tone);
                    look::small(ui, s.frame.flags_text().trim().trim_matches(['(', ')']), Tone::Dim);
                    look::mono(ui, &s.count.to_string(), Tone::Plain);
                    look::mono(ui, &if s.count > 1 { format!("{:.1} ms", s.period_ms) } else { "\u{2013}".into() }, Tone::Plain);
                    ui.end_row();
                }
            });
        });
    }
}

