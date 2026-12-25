//! The Connection page: which adapter, and how the bus is.

use super::{App, DATA, NOMINAL};
use crate::device::{AdapterRef, BusMode, Cmd};
use crate::look::{self, Tone};
use eframe::egui::{self, Ui};
use tidy_ui::{Button, Choice, Glyph, Row};

fn baud_text(b: u32) -> String {
    if b == 0 {
        "Custom".into()
    } else {
        format!("{} baud", crate::timing::fmt_baud(b as f64))
    }
}

/// A bit rate from a list or typed in. Starts at the right end.
fn rate(ui: &mut Ui, name: &str, baud: &mut u32, custom: &mut u32, list: &[u32], range: (u32, u32)) {
    let names: Vec<String> = list.iter().map(|b| baud_text(*b)).collect();
    let choices: Vec<Choice<u32>> = list.iter().zip(&names).map(|(b, n)| Choice::new(*b, n)).collect();
    look::long_choice(ui, name, baud, &choices, 150.0);
    if *baud == 0 {
        look::number(ui, egui::DragValue::new(custom).range(range.0..=range.1).suffix(" baud"), 120.0);
    }
}

fn point(ui: &mut Ui, value: &mut f64, range: (f64, f64)) {
    look::number(ui, egui::DragValue::new(value).range(range.0..=range.1).speed(0.5).suffix(" %"), 80.0);
}

/// An adapter's name and the rest of its label.
pub(super) fn name_and_detail(label: &str) -> (&str, &str) {
    label.split_once(" – ").unwrap_or((label, ""))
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

    /// The bus in a few words: `500k, FD 2M`.
    pub(super) fn bus_text(&self) -> String {
        let rate = |data| crate::timing::fmt_baud(self.baud(data) as f64);
        if self.fd { format!("{}, FD {}", rate(false), rate(true)) } else { rate(false) }
    }

    pub(super) fn connection_ui(&mut self, ui: &mut Ui) {
        let hint = if self.link.is_some() { "Close the adapter to change how it is used." } else { "Choose the adapter and how the bus is, then open it." };
        tidy_ui::heading(ui, "Connection", hint);
        if let Some(problem) = &self.problem {
            look::banner(ui, problem, Tone::Error);
            ui.add_space(6.0);
        }
        let area = ui.available_rect_before_wrap();
        let split = area.left() + (area.width() * 0.36).clamp(270.0, 380.0);
        let column = |ui: &mut Ui, name: &str, rect: egui::Rect, add: &mut dyn FnMut(&mut Ui)| {
            let ui = &mut ui.new_child(egui::UiBuilder::new().id_salt(name).max_rect(rect));
            egui::ScrollArea::vertical().id_salt(name).auto_shrink(false).show(ui, |ui| {
                // clear of the bar
                ui.set_max_width(ui.available_width() - 8.0);
                add(ui);
            });
        };
        column(ui, "adapters", area.with_max_x(split), &mut |ui| self.adapters_ui(ui));
        column(ui, "bus", area.with_min_x(split + 14.0), &mut |ui| {
            let closed = self.link.is_none();
            ui.add_enabled_ui(closed, |ui| self.bus_ui(ui));
        });
        ui.advance_cursor_after_rect(area);
    }

    fn adapters_ui(&mut self, ui: &mut Ui) {
        let locked = self.link.is_some();
        ui.horizontal(|ui| {
            ui.set_min_height(tidy_ui::size::CONTROL);
            tidy_ui::title(ui, "Adapter");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(!locked, |ui| {
                    if look::tool(ui, Glyph::Reset, "Search for connected adapters").clicked() {
                        self.refresh();
                    }
                });
            });
        });
        ui.add_enabled_ui(!locked, |ui| {
            tidy_ui::groove(ui, |ui| {
                if self.adapters.is_empty() {
                    tidy_ui::list_row(ui, Row { name: "No adapter found", detail: "Plug in a CANable", icon: Some(Glyph::None.into()), ..Row::default() });
                }
                let mut chosen = None;
                for (i, a) in self.adapters.iter().enumerate() {
                    let (name, detail) = name_and_detail(a.label());
                    let icon = if matches!(a, AdapterRef::Demo { .. }) { Glyph::Play } else { Glyph::Cube };
                    let row = Row { name, detail, icon: Some(icon.into()), selected: i == self.sel, ..Row::default() };
                    if tidy_ui::list_row(ui, row).clicked() {
                        chosen = Some(i);
                    }
                }
                if let Some(i) = chosen {
                    self.sel = i;
                    self.problem = None;
                }
            });
        });
        ui.add_space(8.0);
        if let Some((board, c)) = self.board_caps() {
            tidy_ui::card(ui, None, |ui| {
                if let Some(photo) = crate::photos::for_board(&board).get(..1) {
                    ui.add_space(8.0);
                    let side = (ui.available_width() - 220.0).max(0.0) / 2.0;
                    ui.horizontal(|ui| {
                        ui.add_space(side);
                        self.show_photos(ui, photo, 220.0, 1);
                    });
                }
                let fd = if c.can_fd { "CAN FD" } else { "Classic CAN" };
                let channels = if c.channels > 1 { format!(", {} channels", c.channels) } else { String::new() };
                let hint = format!("{fd} up to {} baud{channels}", crate::timing::fmt_baud(c.max_bitrate as f64));
                tidy_ui::row(ui, &board, &hint, |_| ());
            });
        }
        if self.is_open {
            tidy_ui::card(ui, None, |ui| {
                let changed = tidy_ui::row(ui, "Identify", "Blinks the adapter's lights", |ui| tidy_ui::switch(ui, "Identify", &mut self.identify).changed());
                if let Some(l) = self.link.as_ref().filter(|_| changed) {
                    let _ = l.tx.send(Cmd::Identify(self.identify));
                }
            });
        }
        if matches!(self.selected(), Some(AdapterRef::Bootloader { .. })) && !locked {
            let text = "This adapter is waiting for new firmware. It cannot use the bus until it leaves DFU mode.";
            if look::banner_with(ui, text, Tone::Warning, "Firmware") {
                self.tab = super::Tab::Firmware;
            }
        }
    }

    fn bus_ui(&mut self, ui: &mut Ui) {
        let caps = self.board_caps();
        let fd_ok = caps.as_ref().is_none_or(|(_, c)| c.can_fd);
        let max_data = caps.as_ref().map_or(10_000_000, |(_, c)| c.max_bitrate);
        if !fd_ok {
            self.fd = false;
        }
        ui.horizontal(|ui| {
            ui.set_min_height(tidy_ui::size::CONTROL);
            tidy_ui::title(ui, "Speed");
        });
        tidy_ui::card(ui, None, |ui| {
            tidy_ui::row(ui, "Bit rate", "", |ui| rate(ui, "Bit rate", &mut self.nom_baud, &mut self.nom_custom, &NOMINAL, (1_000, 1_000_000)));
            tidy_ui::rule(ui);
            tidy_ui::row(ui, "Sample point", "", |ui| point(ui, &mut self.nom_sp, (50.0, 90.0)));
            tidy_ui::rule(ui);
            let hint = if fd_ok { "Longer frames, with their data at a higher rate" } else { "Not with this adapter" };
            tidy_ui::row(ui, "CAN FD", hint, |ui| ui.add_enabled_ui(fd_ok, |ui| tidy_ui::switch(ui, "CAN FD", &mut self.fd)));
            if self.fd {
                let list: Vec<u32> = DATA.into_iter().filter(|&b| b <= max_data).collect();
                tidy_ui::rule(ui);
                tidy_ui::row(ui, "Data bit rate", "", |ui| rate(ui, "Data bit rate", &mut self.data_baud, &mut self.data_custom, &list, (100_000, max_data)));
                tidy_ui::rule(ui);
                tidy_ui::row(ui, "Data sample point", "", |ui| point(ui, &mut self.data_sp, (50.0, 80.0)));
            }
        });
        tidy_ui::card(ui, Some("On the bus"), |ui| {
            let hint = match self.mode {
                BusMode::Normal => "Sends, receives and acknowledges",
                BusMode::ListenOnly => "Only listens, without a trace on the bus",
                BusMode::LoopbackInternal => "Receives what it sends, without a bus",
                BusMode::LoopbackExternal => "Receives what it sends, and sends it on the bus too",
            };
            tidy_ui::row(ui, "Mode", hint, |ui| {
                let modes = [
                    Choice::new(BusMode::Normal, "Normal"),
                    Choice::new(BusMode::ListenOnly, "Silent"),
                    Choice::new(BusMode::LoopbackInternal, "Loopback internal"),
                    Choice::new(BusMode::LoopbackExternal, "Loopback external"),
                ];
                tidy_ui::dropdown(ui, "Mode", &mut self.mode, &modes, 180.0);
            });
            tidy_ui::rule(ui);
            tidy_ui::row(ui, "Send again until acknowledged", "Otherwise every frame is sent once", |ui| tidy_ui::switch(ui, "Send again until acknowledged", &mut self.auto_retx));
            tidy_ui::rule(ui);
            tidy_ui::row(ui, "Report acknowledged frames", "A check mark in the trace", |ui| tidy_ui::switch(ui, "Report acknowledged frames", &mut self.echo));
            tidy_ui::rule(ui);
            tidy_ui::row(ui, "Report the bus load", "In the bar at the bottom", |ui| tidy_ui::switch(ui, "Report the bus load", &mut self.busload_on));
            // only for boards with a software switch
            if caps.as_ref().is_none_or(|(_, c)| c.termination) {
                tidy_ui::rule(ui);
                tidy_ui::row(ui, "120 \u{2126} termination", "Only boards with a software switch", |ui| tidy_ui::switch(ui, "Termination", &mut self.termination));
            }
        });
        tidy_ui::card(ui, Some("Filter"), |ui| {
            tidy_ui::row(ui, "Only these IDs", "Up to 8 of ID,mask. Empty receives everything", |ui| {
                look::code_field(ui, &mut self.filters, "7E8,7FF; 18DA00F1,1FFF00FF", 260.0);
            });
        });
    }

    /// Opens or closes the adapter, from any page.
    pub(super) fn open_button(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        // The firmware page has a main action of its own.
        let main = if self.tab == super::Tab::Firmware || self.adapters.is_empty() { Button::Normal } else { Button::Primary };
        if self.link.is_some() {
            if tidy_ui::wide_button(ui, Glyph::Power, "Close adapter", Button::Normal).clicked() {
                self.close();
            }
        } else if tidy_ui::wide_button(ui, Glyph::Power, "Open adapter", main).on_hover_text(self.bus_text()).clicked() {
            self.refresh_if_none();
            self.open(&ctx);
            // where it says what is wrong, or what happens
            if self.problem.is_some() {
                self.tab = super::Tab::Connection;
            } else if self.tab == super::Tab::Connection {
                self.tab = super::Tab::Traffic;
            }
        }
    }

    /// An adapter that was plugged in a moment ago.
    fn refresh_if_none(&mut self) {
        if self.adapters.is_empty() {
            self.refresh();
        }
    }
}
