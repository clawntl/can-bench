//! The Traffic page: what goes over the bus, and next to it what we send.

use super::{App, Kind, Line};
use crate::can::CanFrame;
use crate::device::{AdapterRef, Cmd};
use crate::look::{self, LogRow, Tone, Way};
use crate::periodic::{Entry, TxSpec};
use eframe::egui::{self, Ui};
use std::time::Duration;
use tidy_ui::{Button, Glyph};

/// Width of the column at the right.
const SIDE: f32 = 316.0;

fn entered(ui: &Ui, field: &egui::Response) -> bool {
    field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

/// The bytes, or what a remote frame asks for, and the frame's flags.
fn data_text(f: &CanFrame) -> String {
    let data = if f.rtr { format!("RTR, {} bytes", f.data.first().copied().unwrap_or(0)) } else { f.data_text() };
    match (f.fd, f.brs) {
        (true, true) => format!("{data}  FD+"),
        (true, false) => format!("{data}  FD"),
        _ => data,
    }
}

/// A frame as it was, to send it again.
fn as_spec(f: &CanFrame) -> TxSpec {
    let data = if f.rtr { String::new() } else { f.data_text() };
    TxSpec { id: f.id_text(), data, ext: f.ext, rtr: f.rtr, fd: f.fd, brs: f.brs }
}

/// What was chosen in a line's menu.
enum Pick {
    Send(TxSpec),
    Find(String),
}

impl App {
    pub(super) fn traffic_ui(&mut self, ui: &mut Ui) {
        self.traffic_heading(ui);
        let area = ui.available_rect_before_wrap();
        let shown = self.settings.value.transmit;
        let split = if shown { area.right() - SIDE - 14.0 } else { area.right() };
        let left = &mut ui.new_child(egui::UiBuilder::new().id_salt("trace").max_rect(area.with_max_x(split)));
        let pick = look::well(left, |ui| if self.view_table { self.table_view(ui) } else { self.trace_view(ui) });
        if shown {
            let right = &mut ui.new_child(egui::UiBuilder::new().id_salt("transmit").max_rect(area.with_min_x(split + 14.0)));
            self.transmit_ui(right);
        }
        ui.advance_cursor_after_rect(area);
        match pick {
            Some(Pick::Send(spec)) => {
                self.tx = spec;
                self.editing = None;
                self.settings.value.transmit = true;
            }
            Some(Pick::Find(id)) => self.trace.find(&id),
            None => {}
        }
    }

    fn traffic_heading(&mut self, ui: &mut Ui) {
        tidy_ui::heading_with(ui, "Traffic", "", |ui| {
                self.traffic_menu(ui);
                if tidy_ui::button(ui, "Clear", Button::Normal).clicked() {
                    self.trace.clear();
                    self.table.clear();
                    self.seen.clear();
                    self.rx_count = 0;
                    self.tx_count = 0;
                    self.echo_count = 0;
                }
                let pause = if self.paused { "Resume" } else { "Pause" };
                if tidy_ui::button(ui, pause, Button::Normal).on_hover_text("The counters go on").clicked() {
                    self.paused = !self.paused;
                }
                let width = (ui.available_width() - 160.0).clamp(90.0, 240.0);
                let mut query = self.trace.query().to_string();
                tidy_ui::search(ui, &mut query, "ID, name or value", width);
                self.trace.find(&query);
                tidy_ui::segments(ui, &mut self.view_table, &[(false, "Trace"), (true, "By ID")]);
        });
        ui.add_space(4.0);
    }

    fn traffic_menu(&mut self, ui: &mut Ui) {
        look::menu(ui, "More", 270.0, |ui| {
            look::menu_switch(ui, "Transmit", &mut self.settings.value.transmit);
            if look::menu_switch(ui, "Identical frames once", &mut self.suppress).changed() {
                self.seen.clear();
            }
            look::menu_switch(ui, "Hide what we repeat", &mut self.hide_periodic_tx);
            look::menu_switch(ui, "Names from the profile", &mut self.dev.decode_trace);
            tidy_ui::rule(ui);
            let mut close = false;
            if look::menu_item(ui, true, "Save the trace\u{2026}") {
                close = true;
                self.save_trace();
            }
            if look::menu_item(ui, true, if self.logfile.is_some() { "Stop writing to the file" } else { "Write to a file\u{2026}" }) {
                close = true;
                self.toggle_log();
            }
            tidy_ui::rule(ui);
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                let field = tidy_ui::text_field(ui, &mut self.comment, "Comment", 180.0);
                let enter = entered(ui, &field);
                if (tidy_ui::button(ui, "Add", Button::Normal).clicked() || enter) && !self.comment.is_empty() {
                    let c = std::mem::take(&mut self.comment);
                    self.note(Kind::Note, &c);
                    close = true;
                }
            });
            ui.add_space(4.0);
            close
        });
    }

    fn save_trace(&mut self) {
        if let Some(p) = rfd::FileDialog::new().set_file_name("trace.txt").save_file() {
            let text: String = self.trace.lines().iter().map(|l| format!("{}  {}\n", l.t, l.full_text())).collect();
            if let Err(e) = std::fs::write(&p, text) {
                self.note(Kind::Err, &format!("Cannot save: {e}"));
            }
        }
    }

    // ------------------------------------------------------------------ the trace

    fn trace_view(&mut self, ui: &mut Ui) -> Option<Pick> {
        const ROW: f32 = 20.0;
        let mut pick = None;
        let place = ui.max_rect();
        ui.spacing_mut().item_spacing.y = 0.0;
        let found = self.trace.found();
        let count = found.as_ref().map_or(self.trace.lines().len(), |f| f.len());
        if count == 0 {
            let text = match (found.is_some(), self.is_open) {
                (true, _) => "Nothing found.",
                (_, true) => "Nothing on the bus yet.",
                (_, false) => "Open the adapter to see what goes over the bus.",
            };
            tidy_ui::note(ui, text);
            return None;
        }
        let mut area = egui::ScrollArea::vertical().id_salt("trace").auto_shrink(false).stick_to_bottom(true);
        if std::mem::take(&mut self.to_newest) {
            area = area.vertical_scroll_offset((count as f32 * ROW - place.height()).max(0.0));
        }
        let out = area.show_rows(ui, ROW, count, |ui, range| {
            for i in range {
                let line = &self.trace.lines()[found.as_ref().map_or(i, |f| f[i])];
                let row = draw_line(ui, ROW, line);
                line_menu(&row, line, &mut pick);
            }
        });
        // Whoever scrolls up reads something: it stays there until they are done.
        let below = out.content_size.y - out.state.clamped_offset().y - out.inner_rect.height();
        if below > 2.5 * ROW {
            let at = egui::Rect::from_center_size(egui::pos2(place.center().x, place.bottom() - 22.0), egui::vec2(120.0, 30.0));
            let over = &mut ui.new_child(egui::UiBuilder::new().id_salt("newest").max_rect(at));
            if tidy_ui::wide_button(over, Glyph::Download, "Newest", Button::Normal).clicked() {
                self.to_newest = true;
            }
        }
        pick
    }

    fn table_view(&mut self, ui: &mut Ui) -> Option<Pick> {
        const ROW: f32 = 22.0;
        let mut pick = None;
        let query = self.trace.query().to_lowercase();
        egui::ScrollArea::vertical().id_salt("ids").auto_shrink(false).show(ui, |ui| {
            if self.table.is_empty() {
                tidy_ui::note(ui, "Every ID that is received gets a line here, with its latest data.");
                return;
            }
            let right = ui.max_rect().right() - 10.0;
            egui::Grid::new("ids").num_columns(5).spacing([20.0, 2.0]).min_row_height(ROW).show(ui, |ui| {
                for h in ["ID", "Frames", "Every", "Data", "Meaning"] {
                    look::column(ui, h);
                }
                ui.end_row();
                for s in self.table.values() {
                    let (id, words) = (s.frame.id_text(), if self.dev.decode_trace { s.dec.as_str() } else { "" });
                    if !query.is_empty() && !id.to_lowercase().contains(&query) && !words.to_lowercase().contains(&query) {
                        continue;
                    }
                    // What no longer comes fades back.
                    let late = s.last.elapsed() > Duration::from_secs_f64((s.period_ms * 5.0 / 1000.0).clamp(1.5, 20.0));
                    let tone = if late { Tone::Dim } else { Tone::Plain };
                    let name = look::mono(ui, &id, tone).interact(egui::Sense::click());
                    name.context_menu(|ui| {
                        if ui.button("Send one like this").clicked() {
                            pick = Some(Pick::Send(as_spec(&s.frame)));
                            ui.close();
                        }
                    });
                    look::text(ui, &s.count.to_string(), tone);
                    look::text(ui, &if s.count > 1 { format!("{:.1} ms", s.period_ms) } else { "\u{2013}".into() }, tone);
                    look::mono(ui, &data_text(&s.frame), if words.is_empty() { tone } else { Tone::Dim });
                    let last = (right - ui.cursor().left()).max(60.0);
                    look::cell(ui, last, &meaning(words), tone);
                    ui.end_row();
                }
            });
        });
        pick
    }

    // ------------------------------------------------------------------ transmit

    fn transmit_ui(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical().id_salt("transmit").auto_shrink(false).show(ui, |ui| {
            self.editing = self.editing.filter(|i| *i < self.periodic.len());
            match self.editing {
                Some(i) => self.edit_repeated(ui, i),
                None => self.new_frame(ui),
            }
            self.repeated_list(ui);
            if matches!(self.selected(), Some(AdapterRef::Slcan { .. })) && self.is_open {
                self.slcan_ui(ui);
            }
        });
    }

    fn new_frame(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.set_min_height(tidy_ui::size::CONTROL);
            tidy_ui::title(ui, "Send");
        });
        tidy_ui::card(ui, None, |ui| {
            ui.add_space(4.0);
            let enter = frame_fields(ui, &mut self.tx, self.fd);
            tidy_ui::field(ui, "", |ui| look::tick(ui, &mut self.pad8, "Fill up to 8 bytes"));
            ui.add_space(2.0);
            ui.columns(2, |c| {
                let kind = if self.is_open { Button::Primary } else { Button::Normal };
                let send = c[0].add_enabled_ui(self.is_open, |ui| tidy_ui::wide_button(ui, Glyph::Play, "Send", kind)).inner;
                if send.on_disabled_hover_text("Open the adapter first").clicked() || (enter && self.is_open) {
                    self.send();
                }
                if tidy_ui::wide_button(&mut c[1], Glyph::Plus, "Repeat", Button::Normal).on_hover_text("Adds it to the list below").clicked() {
                    self.periodic.push(Entry::new(self.tx.clone()));
                    self.editing = Some(self.periodic.len() - 1);
                    self.sync_periodic();
                }
            });
            ui.add_space(4.0);
        });
    }

    fn edit_repeated(&mut self, ui: &mut Ui, i: usize) {
        let mut done = false;
        ui.horizontal(|ui| {
            ui.set_min_height(tidy_ui::size::CONTROL);
            tidy_ui::title(ui, "Repeated frame");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| done = look::mark(ui, look::Mark::Close, "Back to a new frame").clicked());
        });
        let (fd, pad8, link_fd, open) = (self.fd, self.pad8, self.link_fd, self.is_open);
        let e = &mut self.periodic[i];
        let before = (e.spec.clone(), e.period_ms, e.name.clone());
        let (mut send, mut remove, mut copy) = (false, false, false);
        tidy_ui::card(ui, None, |ui| {
            ui.add_space(4.0);
            tidy_ui::field(ui, "Name", |ui| tidy_ui::text_field(ui, &mut e.name, "", ui.available_width()));
            let enter = frame_fields(ui, &mut e.spec, fd);
            tidy_ui::field(ui, "Every", |ui| look::number(ui, egui::DragValue::new(&mut e.period_ms).range(1..=60_000).suffix(" ms"), 96.0));
            if let Some(err) = &e.err {
                look::banner(ui, err, Tone::Error);
            }
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                send = tidy_ui::button_enabled(ui, open, "Send once", Button::Normal).clicked() || (enter && open);
                copy = tidy_ui::button(ui, "Copy", Button::Normal).on_hover_text("Starts a new frame like this one").clicked();
                remove = tidy_ui::button(ui, "Delete", Button::Normal).clicked();
            });
            ui.add_space(4.0);
        });
        let spec = e.spec.clone();
        let changed = before != (e.spec.clone(), e.period_ms, e.name.clone());
        if send {
            match spec.build(link_fd, pad8) {
                Ok(f) => {
                    if let Some(l) = &self.link {
                        let _ = l.tx.send(Cmd::Send(f));
                    }
                }
                Err(e) => self.note(Kind::Err, &e),
            }
        }
        if copy {
            self.tx = spec;
        }
        if remove {
            self.periodic.remove(i);
        }
        if done || copy || remove {
            self.editing = None;
        }
        if changed || remove {
            self.sync_periodic();
        }
    }

    fn repeated_list(&mut self, ui: &mut Ui) {
        let any = self.periodic.iter().any(|e| e.on);
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.set_min_height(tidy_ui::size::CONTROL);
            tidy_ui::title(ui, "Repeated");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.periodic.is_empty() {
                    return;
                }
                if any {
                    if tidy_ui::button(ui, "Stop", Button::Quiet).on_hover_text("Esc does it too, anywhere in the window").clicked() {
                        self.stop_periodic();
                    }
                } else if tidy_ui::button(ui, "Start all", Button::Quiet).clicked() {
                    for e in &mut self.periodic {
                        (e.on, e.sent) = (true, 0);
                    }
                    changed = true;
                }
            });
        });
        tidy_ui::groove(ui, |ui| {
            if self.periodic.is_empty() {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    tidy_ui::note(ui, "Frames that are sent again and again.");
                });
                ui.add_space(4.0);
            }
            for (i, e) in self.periodic.iter_mut().enumerate() {
                let name = if e.name.is_empty() { e.spec.id.clone() } else { e.name.clone() };
                let what = format!("{}  {}", e.spec.id, e.spec.data);
                let (detail, tone) = match &e.err {
                    Some(err) => (err.as_str(), Tone::Error),
                    None => (what.as_str(), Tone::Dim),
                };
                let every = format!("{} ms", e.period_ms);
                let sent = if e.sent > 0 { format!("{} sent", e.sent) } else { String::new() };
                let (row, ticked) = look::running_row(ui, i, &mut e.on, &name, detail, tone, (&every, &sent), self.editing == Some(i));
                if ticked {
                    if e.on {
                        e.sent = 0;
                    }
                    changed = true;
                } else if row.clicked() {
                    self.editing = if self.editing == Some(i) { None } else { Some(i) };
                }
            }
        });
        if !self.is_open && any {
            tidy_ui::note(ui, "They start when the adapter is open.");
        }
        ui.add_space(8.0);
        if changed {
            self.sync_periodic();
        }
    }

    fn slcan_ui(&mut self, ui: &mut Ui) {
        tidy_ui::card(ui, Some("Slcan command"), |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let field = look::code_field(ui, &mut self.raw_cmd, "e.g. V", ui.available_width() - 72.0);
                let enter = entered(ui, &field);
                if (tidy_ui::button(ui, "Send", Button::Normal).clicked() || enter) && !self.raw_cmd.is_empty() {
                    if let Some(l) = &self.link {
                        let _ = l.tx.send(Cmd::Raw(self.raw_cmd.clone()));
                    }
                }
            });
            ui.add_space(4.0);
        });
    }
}

/// ID, data and kind of a frame. True if Enter was pressed in one of them.
fn frame_fields(ui: &mut Ui, spec: &mut TxSpec, fd: bool) -> bool {
    let mut enter = false;
    tidy_ui::field(ui, "ID", |ui| {
        let field = look::code_field(ui, &mut spec.id, "", 96.0);
        enter |= entered(ui, &field);
        look::tick(ui, &mut spec.ext, "29 bit");
    });
    tidy_ui::field(ui, "Data", |ui| {
        let field = look::code_field(ui, &mut spec.data, "hex bytes", ui.available_width());
        enter |= entered(ui, &field);
    });
    tidy_ui::field(ui, "", |ui| {
        look::tick(ui, &mut spec.rtr, "RTR").on_hover_text("Asks for a frame instead of sending one");
        // Only where the bus has it.
        if fd || spec.fd {
            look::tick(ui, &mut spec.fd, "FD");
            look::tick_enabled(ui, spec.fd, &mut spec.brs, "BRS").on_hover_text("Its data at the higher rate");
        }
    });
    enter
}

/// What a frame says, without the values it does not have (`battery=\u{2013}`).
fn meaning(words: &str) -> String {
    words.split(' ').filter(|w| !w.ends_with("=\u{2013}")).collect::<Vec<_>>().join(" ")
}

fn draw_line(ui: &mut Ui, height: f32, line: &Line) -> egui::Response {
    let tone = match line.kind {
        Kind::Warn => Tone::Warning,
        Kind::Err => Tone::Error,
        Kind::Info => Tone::Dim,
        _ => Tone::Plain,
    };
    match &line.frame {
        None => look::log_row(ui, height, LogRow { time: &line.t, way: None, done: false, id: "", data: "", words: &line.text, tone }),
        Some(f) => {
            let way = if line.kind == Kind::Rx { Way::In } else { Way::Out };
            let done = line.acked || line.kind == Kind::Echo;
            look::log_row(ui, height, LogRow { time: &line.t, way: Some(way), done, id: &f.id_text(), data: &data_text(f), words: &meaning(&line.text), tone })
        }
    }
}

fn line_menu(row: &egui::Response, line: &Line, pick: &mut Option<Pick>) {
    if row.hovered() {
        let more = match line.kind {
            Kind::Rx => "Received",
            Kind::Tx if line.acked => "Sent, and acknowledged by another node",
            Kind::Tx => "Sent",
            _ => "",
        };
        if line.text.len() > 40 || !more.is_empty() {
            let text = format!("{more}\n{}", line.full_text());
            row.clone().on_hover_text_at_pointer(text.trim());
        }
    }
    row.context_menu(|ui| {
        if let Some(f) = &line.frame {
            if ui.button("Send one like this").clicked() {
                *pick = Some(Pick::Send(as_spec(f)));
                ui.close();
            }
            if ui.button(format!("Find {}", f.id_text())).clicked() {
                *pick = Some(Pick::Find(f.id_text()));
                ui.close();
            }
        }
        if ui.button("Copy line").clicked() {
            ui.ctx().copy_text(format!("{}  {}", line.t, line.full_text()));
            ui.close();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_from_the_trace_can_be_sent_again() {
        for (id, data, ext, fd) in [("123", "11 22", false, false), ("18DA00F1", "01 02 03", true, true)] {
            let spec = TxSpec { id: id.into(), data: data.into(), ext, rtr: false, fd, brs: fd };
            let frame = spec.build(true, false).unwrap();
            assert_eq!(as_spec(&frame).build(true, false).unwrap(), frame);
        }
    }

    #[test]
    fn values_that_are_not_there_are_left_out() {
        assert_eq!(meaning("status n1: state=IDLE flags=\u{2013} supply=23.99 V"), "status n1: state=IDLE supply=23.99 V");
    }
}
