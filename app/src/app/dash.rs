//! Device page UI: a dashboard of cards in columns. Cards and their widgets come from the profile
//! (`[[card]]`); built-in cards (@nodes, @signals, …) are always available. "Edit layout" lets you
//! drag cards between columns, resize columns, hide/add cards and save the layout to the profile.

use super::devtab::{Confirm, Edit, BUILTINS, HISTORY_SECS};
use super::ink::{auto_color, parse_color};
use super::{widgets, App, Kind};
use crate::look::{self, Tone, Words};
use crate::profile::{placeholders, Arg, Card, NodeSel, Profile, WidgetDef};
use eframe::egui::{self, Color32, Sense};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tidy_ui::{size, Button, Choice, Glyph, Status, Theme};

/// Where a widget is drawn: which card, for which node.
#[derive(Clone)]
pub(super) struct Wc {
    pub card: String,
    pub node: i64,
    pub color: Option<Color32>,
    /// card that sequences started here report node changes to (the opener for popups)
    pub owner: String,
}

pub(super) enum Act {
    Load(PathBuf),
    Reload,
    Unload,
    Command(usize, i64),
    Sequence(usize, i64, String),
    Open(String, i64, String),
    StopAll,
    Abort,
    StopOutput(usize),
    Output(usize, i64, Option<Vec<f64>>, Option<bool>),
    ApplyBus,
    FdFrames(bool),
    SaveLayout,
}
/// How far a sequence is, with its own words if it has any. As wide as `width`.
fn progress(ui: &mut egui::Ui, part: f32, text: &str, width: f32) {
    ui.allocate_ui(egui::vec2(width, size::CONTROL), |ui| {
        ui.vertical(|ui| {
            ui.set_width(width);
            let percent = format!("{:.0} %", part * 100.0);
            look::small(ui, if text.is_empty() { &percent } else { text }, Tone::Dim);
            tidy_ui::progress(ui, "Sequence", part);
        });
    });
}

impl App {
    pub(super) fn sig_text(&self, key: &str, node: i64) -> Option<(String, bool, Duration, Option<f64>)> {
        let s = self.dev.signals.get(&(Some(node), key.to_string())).or_else(|| self.dev.signals.get(&(None, key.to_string())))?;
        Some((s.text.clone(), s.alarm, s.last.elapsed(), s.num))
    }

    /// Fills `{key}` placeholders. Returns None when `stale_ms` is set and a value is missing/old.
    pub(super) fn fill(&self, text: &str, node: i64, stale_ms: Option<u64>) -> Option<String> {
        let mut out = text.to_string();
        for ph in placeholders(text) {
            let v = match ph.split_once(':') {
                Some(("count", m)) => self.dev.counts.get(&(Some(node), m.to_string())).or_else(|| self.dev.counts.get(&(None, m.to_string()))).copied().unwrap_or(0).to_string(),
                Some(("raw", k)) => match self.sig_text(k, node) {
                    Some((_, _, age, num)) if stale_ms.is_none_or(|s| age.as_millis() as u64 <= s) => num.map(|x| format!("{x}")).unwrap_or_else(|| "\u{2013}".into()),
                    _ if stale_ms.is_some() => return None,
                    _ => "\u{2013}".into(),
                },
                Some(("hex", k)) => match self.sig_text(k, node) {
                    Some((_, _, _, Some(x))) => format!("0x{:X}", x as i64),
                    _ => "\u{2013}".into(),
                },
                _ => match ph.as_str() {
                    "n" => node.to_string(),
                    "bus_errors" => self.dev.bus_errors.to_string(),
                    "rx" => self.rx_count.to_string(),
                    "tx" => self.tx_count.to_string(),
                    k => match self.sig_text(k, node) {
                        Some((t, _, age, _)) => {
                            // with stale_ms, "no value" (NaN / invalid) counts as missing too
                            if stale_ms.is_some_and(|s| age.as_millis() as u64 > s || t == "NaN" || t == "\u{2013}") {
                                return None;
                            }
                            t
                        }
                        None if stale_ms.is_some() => return None,
                        None => "\u{2013}".into(),
                    },
                },
            };
            out = out.replacen(&format!("{{{ph}}}"), &v, 1);
        }
        Some(out)
    }

    pub(super) fn device_ui(&mut self, ui: &mut egui::Ui) {
        let mut acts = Vec::new();
        self.header_ui(ui, &mut acts);
        if self.dev.edit.is_some() {
            self.edit_bar(ui, &mut acts);
        }
        self.columns_ui(ui, &mut acts);
        self.popups_ui(ui.ctx(), &mut acts);
        self.confirm_ui(ui.ctx(), &mut acts);
        self.apply(acts);
    }

    fn header_ui(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        let hint = match &self.dev.profile {
            Some(p) => p.name.clone(),
            None => "Values, controls and tests for your own boards.".into(),
        };
        tidy_ui::heading_with(ui, "Device", &hint, |ui| {
            if self.dev.profile.is_none() && self.dev.edit.is_none() {
                return;
            }
            self.profile_menu(ui, acts);
            if self.is_open {
                // always there and always in the same place; red while there is something to stop
                let busy = self.dev.any_output_on() || self.periodic.iter().any(|e| e.on);
                let stop = if busy { look::danger(ui, true, "Stop all") } else { tidy_ui::button(ui, "Stop all", Button::Normal) };
                if stop.on_hover_text("Esc does it too, anywhere in the window").clicked() {
                    self.stop_periodic();
                }
            }
            if let Some(r) = &self.dev.running {
                if tidy_ui::button(ui, "Abort", Button::Normal).on_hover_text(format!("Ends {}", r.name)).clicked() {
                    acts.push(Act::Abort);
                }
                let (part, text) = r.progress.clone().unwrap_or_default();
                let text = if text.is_empty() { r.name.clone() } else { format!("{}: {text}", r.name) };
                progress(ui, part, &text, 190.0);
            }
        });
        if let Some(e) = &self.dev.load_err {
            look::banner(ui, &format!("Cannot load the profile: {e}"), Tone::Error);
            ui.add_space(6.0);
        }
        self.bus_banner(ui, acts);
    }

    /// Says so if the adapter is not as the profile needs it, with the button that puts it right.
    fn bus_banner(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        let Some(p) = self.dev.profile.clone() else { return };
        if let Some(b) = &p.bus {
            let matches = self.baud(false) == b.bitrate && (self.nom_sp - b.sample_point).abs() < 0.05 && self.fd == b.data_bitrate.is_some();
            let fd = b.data_bitrate.map(|d| format!(", FD {}", crate::timing::fmt_baud(d as f64))).unwrap_or_default();
            let bus = format!("{}, {:.1} %{fd}", crate::timing::fmt_baud(b.bitrate as f64), b.sample_point);
            if !matches && self.link.is_none() {
                if look::banner_with(ui, &format!("This profile is for a bus with {bus}. The connection is set to {}.", self.bus_text()), Tone::Warning, "Use the profile's") {
                    acts.push(Act::ApplyBus);
                }
                return;
            } else if !matches {
                look::banner(ui, &format!("This profile is for a bus with {bus}, but the adapter is open with {}.", self.bus_text()), Tone::Warning);
                ui.add_space(6.0);
                return;
            }
        }
        if self.link.is_none() && self.dev.edit.is_none() {
            look::banner(ui, "The adapter is closed. Open it to see values and to send.", Tone::Info);
            ui.add_space(6.0);
        } else if self.is_open && !self.link_fd && self.dev.shared.lock().unwrap().fd_frames {
            look::banner(ui, "The profile sends CAN FD frames, but the adapter is open for classic CAN. They go out as classic frames.", Tone::Warning);
            ui.add_space(6.0);
        }
    }

    fn load_dialog(&self, acts: &mut Vec<Act>) {
        let mut d = rfd::FileDialog::new().add_filter("Device profile", &["toml"]);
        if let Some(dir) = self.dev.path.as_ref().and_then(|p| p.parent()) {
            d = d.set_directory(dir);
        }
        if let Some(p) = d.pick_file() {
            acts.push(Act::Load(p));
        }
    }

    fn profile_menu(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        let path = self.dev.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
        let menu = look::menu(ui, "Profile", 260.0, |ui| {
            let mut close = false;
            if look::menu_item(ui, true, "Load another\u{2026}") {
                close = true;
                self.load_dialog(acts);
            }
            if look::menu_item(ui, self.dev.path.is_some(), "Read the file again") {
                close = true;
                acts.push(Act::Reload);
            }
            if look::menu_item(ui, self.dev.path.is_some(), "Unload") {
                close = true;
                acts.push(Act::Unload);
            }
            tidy_ui::rule(ui);
            if look::menu_item(ui, self.dev.edit.is_none(), "Edit the layout") {
                close = true;
                self.dev.edit = Some(Edit { before: (self.dev.layout.clone(), self.dev.widths.clone()), drag: None });
            }
            if look::menu_item(ui, true, "Forget all values") {
                close = true;
                self.dev.reset_seen();
            }
            tidy_ui::rule(ui);
            look::menu_switch(ui, "Names in the trace", &mut self.dev.decode_trace).on_hover_text("Shows on the Traffic page what frames mean");
            let mut on = self.dev.shared.lock().unwrap().fd_frames;
            if look::menu_switch(ui, "Send CAN FD frames", &mut on).on_hover_text("Commands, outputs and scripts, if the adapter is open with CAN FD").changed() {
                acts.push(Act::FdFrames(on));
            }
            close
        });
        if !path.is_empty() {
            menu.on_hover_text(path);
        }
    }

    /// What the page is for, as long as there is no profile.
    fn invitation(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        ui.add_space((ui.available_height() * 0.24).max(10.0));
        ui.horizontal(|ui| {
            ui.add_space((ui.available_width() - 520.0).max(0.0) / 2.0);
            // The card takes the layout of what it is in, and its lines are below each other.
            let column = egui::vec2(ui.available_width().min(520.0), 0.0);
            ui.allocate_ui_with_layout(column, egui::Layout::top_down(egui::Align::Min), |ui| {
                tidy_ui::card(ui, None, |ui| {
                    ui.add_space(12.0);
                    tidy_ui::title(ui, "Load a device profile");
                    tidy_ui::note(
                        ui,
                        "A profile is a .toml file that names the messages, commands and tests of your boards. This page then \
                         shows their values, plots them and controls the boards. bldc-driver.toml in the profiles folder is a \
                         complete example.",
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if tidy_ui::icon_button(ui, Glyph::Folder, "Load profile", Button::Primary).clicked() {
                            self.load_dialog(acts);
                        }
                        if tidy_ui::button(ui, "How to write one", Button::Quiet).clicked() {
                            self.browse("https://github.com/clawntl/can-bench/blob/main/profiles/README.md");
                        }
                    });
                    ui.add_space(12.0);
                });
            });
        });
    }

    fn edit_bar(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        let p = self.dev.profile.clone();
        tidy_ui::card(ui, None, |ui| {
            ui.horizontal(|ui| {
                look::strong(ui, "Editing the layout");
                look::small(ui, "Drag cards by their dots, and the bars between columns to resize them.", Tone::Dim);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let can_save = self.dev.path.is_some() && self.dev.profile.is_some();
                    if tidy_ui::button_enabled(ui, can_save, "Save to profile", Button::Primary).on_hover_text("Write this layout into the profile's [layout] section").clicked() {
                        acts.push(Act::SaveLayout);
                    }
                    if tidy_ui::button(ui, "Done", Button::Normal).on_hover_text("Keep this layout for now without saving it").clicked() {
                        self.dev.edit = None;
                    }
                    if tidy_ui::button(ui, "Reset", Button::Normal).on_hover_text("Back to the layout in the profile").clicked() {
                        self.dev.default_layout();
                    }
                    if tidy_ui::button(ui, "Cancel", Button::Normal).clicked() {
                        if let Some(e) = self.dev.edit.take() {
                            (self.dev.layout, self.dev.widths) = e.before;
                        }
                    }
                });
            });
            ui.horizontal_wrapped(|ui| {
                if tidy_ui::icon_button(ui, Glyph::Plus, "Column", Button::Normal).clicked() {
                    self.dev.layout.push(Vec::new());
                    self.dev.widths.push(1.0);
                }
                // hidden cards
                let shown: BTreeSet<String> = self.dev.layout.iter().flatten().cloned().collect();
                let mut hidden: Vec<(String, String)> = Vec::new();
                if let Some(p) = &p {
                    for c in p.cards.iter().filter(|c| !c.popup) {
                        if !shown.contains(&c.title) {
                            hidden.push((c.title.clone(), c.title.clone()));
                        }
                    }
                }
                for (id, name) in BUILTINS {
                    if !shown.contains(id) {
                        hidden.push((id.to_string(), format!("{name} (built-in)")));
                    }
                }
                for (id, name) in hidden {
                    if tidy_ui::icon_button(ui, Glyph::Plus, &name, Button::Quiet).on_hover_text("Add this card").clicked() {
                        let ci = (0..self.dev.layout.len()).min_by_key(|i| self.dev.layout[*i].len()).unwrap_or(0);
                        self.dev.layout[ci].push(id);
                    }
                }
            });
        });
    }

    fn columns_ui(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        if self.dev.profile.is_none() && self.dev.edit.is_none() {
            return self.invitation(ui, acts);
        }
        let editing = self.dev.edit.is_some();
        let full = ui.available_rect_before_wrap();
        let ncols = self.dev.layout.len().max(1);
        while self.dev.widths.len() < ncols {
            self.dev.widths.push(1.0);
        }
        let gap = if editing { 14.0 } else { 10.0 };
        let total: f32 = self.dev.widths[..ncols].iter().sum::<f32>().max(0.01);
        let usable = (full.width() - gap * (ncols as f32 - 1.0)).max(100.0);
        let mut x = full.left();
        let mut col_rects = Vec::new();
        let mut card_rects: Vec<(usize, String, egui::Rect)> = Vec::new();
        let mut removed_col: Option<usize> = None;
        for ci in 0..ncols {
            let w = usable * self.dev.widths[ci] / total;
            let rect = egui::Rect::from_min_size(egui::pos2(x, full.top()), egui::vec2(w, full.height()));
            col_rects.push(rect);
            x += w + gap;
            let cards = self.dev.layout[ci].clone();
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                // nothing in a column may draw into the next one
                ui.set_clip_rect(rect.intersect(ui.clip_rect()));
                egui::ScrollArea::vertical().id_salt(("dash_col", ci)).auto_shrink([false, false]).show(ui, |ui| {
                    // clear of the bar
                    ui.set_max_width(ui.available_width() - 8.0);
                    if editing {
                        ui.horizontal(|ui| {
                            look::small(ui, &format!("Column {}", ci + 1), Tone::Dim);
                            if ncols > 1 && look::mark(ui, look::Mark::Close, "Remove this column").clicked() {
                                let moved = std::mem::take(&mut self.dev.layout[ci]);
                                let to = if ci > 0 { ci - 1 } else { 1 };
                                self.dev.layout[to].extend(moved);
                                removed_col = Some(ci);
                            }
                        });
                    }
                    for title in &cards {
                        let r = self.card_ui(ui, title, acts);
                        card_rects.push((ci, title.clone(), r));
                    }
                    if editing && cards.is_empty() {
                        tidy_ui::note(ui, "Empty column: drop cards here.");
                    }
                });
            });
        }
        // drop columns emptied by "remove column"
        if editing && self.dev.layout.len() > 1 {
            let mut i = 0;
            while i < self.dev.layout.len() && self.dev.layout.len() > 1 {
                if self.dev.layout[i].is_empty() && self.dev.edit.as_ref().is_some_and(|e| e.drag.is_none()) && removed_col == Some(i) {
                    self.dev.layout.remove(i);
                    self.dev.widths.remove(i);
                } else {
                    i += 1;
                }
            }
        }
        if !editing {
            return;
        }
        // column resize bars
        for ci in 0..ncols.saturating_sub(1) {
            let r = col_rects[ci];
            let bar = egui::Rect::from_min_max(egui::pos2(r.right() + 2.0, r.top()), egui::pos2(r.right() + gap - 2.0, r.bottom()));
            let resp = ui.interact(bar, ui.scope_id().with(("colbar", ci)), Sense::drag());
            let t = Theme::of(ui.ctx());
            let col = if resp.hovered() || resp.dragged() { t.accent } else { t.border };
            ui.painter().rect_filled(bar, 3.0, col);
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if resp.dragged() {
                let du = resp.drag_delta().x / usable * total;
                let (a, b) = (self.dev.widths[ci] + du, self.dev.widths[ci + 1] - du);
                if a > 0.25 && b > 0.25 {
                    self.dev.widths[ci] = a;
                    self.dev.widths[ci + 1] = b;
                }
            }
        }
        // drag and drop of cards
        let Some(dragging) = self.dev.edit.as_ref().and_then(|e| e.drag.clone()) else { return };
        let Some(pos) = ui.ctx().pointer_latest_pos() else { return };
        let (ci, idx) = drop_target(&col_rects, &card_rects, &dragging, pos, gap);
        let others: Vec<&(usize, String, egui::Rect)> = card_rects.iter().filter(|(c, t, _)| *c == ci && *t != dragging).collect();
        let y = if idx == 0 { others.first().map(|o| o.2.top() - 4.0).unwrap_or(col_rects[ci].top() + 24.0) } else { others[idx - 1].2.bottom() + 4.0 };
        look::dragged(ui, &self.card_label(&dragging), pos, col_rects[ci].x_range(), y);
        if ui.input(|i| i.pointer.any_released()) {
            move_card(&mut self.dev.layout, &dragging, ci, idx);
            if let Some(e) = &mut self.dev.edit {
                e.drag = None;
            }
        }
    }

    fn card_label(&self, id: &str) -> String {
        BUILTINS.iter().find(|(i, _)| *i == id).map(|(_, n)| n.to_string()).unwrap_or_else(|| id.to_string())
    }

    /// Draws one card; returns its rectangle.
    fn card_ui(&mut self, ui: &mut egui::Ui, id: &str, acts: &mut Vec<Act>) -> egui::Rect {
        let t = Theme::of(ui.ctx());
        let p = self.dev.profile.clone();
        let card: Option<Card> = p.as_ref().and_then(|p| p.cards.iter().find(|c| c.title == id).cloned());
        let builtin = id.starts_with('@');
        if card.is_none() && !builtin {
            return look::text(ui, &format!("There is no card \"{id}\""), Tone::Error).rect;
        }
        let editing = self.dev.edit.is_some();
        let color = card.as_ref().and_then(|c| c.color.as_deref()).and_then(|c| parse_color(&t, c));
        let node = self.dev.card_node(id);
        let wc = Wc { card: id.to_string(), node, color, owner: id.to_string() };
        let collapsed = self.dev.collapsed.contains(id);
        let resp = tidy_ui::card(ui, None, |ui| {
                let mut below = false;
                ui.horizontal(|ui| {
                    ui.set_min_height(size::CONTROL);
                    if editing && look::mark(ui, look::Mark::Grip, "Drag to move").drag_started() {
                        if let Some(e) = &mut self.dev.edit {
                            e.drag = Some(id.to_string());
                        }
                    }
                    if let Some(c) = color {
                        look::dot(ui, c);
                    }
                    let title = Words { size: size::TITLE, strong: true, ..Words::new(&t) };
                    look::words(ui, &self.card_label(id), title);
                    if let (Some(c), Some(p)) = (&card, &p) {
                        if c.node_select {
                            if let Some(nd) = &p.nodes {
                                look::text(ui, &nd.label.to_lowercase(), Tone::Dim);
                                let mut n = node;
                                if look::number(ui, egui::DragValue::new(&mut n).range(nd.min..=nd.max).speed(0.1), 48.0).changed() {
                                    self.dev.card_nodes.insert(id.to_string(), n);
                                }
                            }
                        } else if c.node.is_some() && p.nodes.is_some() {
                            look::text(ui, &format!("node {node}"), Tone::Dim);
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if editing {
                            if look::mark(ui, look::Mark::Close, "Hide this card (add it back from the bar above)").clicked() {
                                for col in &mut self.dev.layout {
                                    col.retain(|t| t != id);
                                }
                            }
                            return;
                        }
                        let (arrow, name) = if collapsed { (look::Mark::Right, "Expand") } else { (look::Mark::Down, "Collapse") };
                        if look::mark(ui, arrow, name).clicked() {
                            if collapsed {
                                self.dev.collapsed.remove(id);
                            } else {
                                self.dev.collapsed.insert(id.to_string());
                            }
                        }
                        if let Some(c) = &card {
                            below = ui.available_width() < widgets::width_of(&c.header);
                            if !below {
                                widgets::from_right(self, ui, &c.header, &wc, acts);
                            }
                        }
                    });
                });
                // no room next to the title
                if let Some(c) = card.as_ref().filter(|_| below) {
                    ui.horizontal(|ui| {
                        for w in &c.header {
                            self.widget_ui(ui, w, &wc, acts);
                        }
                    });
                }
                if collapsed && !editing {
                    return;
                }
                match id {
                    "@nodes" => self.nodes_card(ui),
                    "@signals" => self.signals_card(ui),
                    "@plot" => self.ticked_plot(ui),
                    "@outputs" => self.outputs_card(ui, acts),
                    "@commands" => self.commands_card(ui, acts),
                    "@sequences" => self.sequences_card(ui, acts, &wc),
                    "@log" => self.log_widget(ui, 220.0),
                    "@bus" => self.bus_widget(ui),
                    _ => {
                        if let Some(c) = &card {
                            ui.add_space(2.0);
                            self.widgets_ui(ui, &c.widgets, &wc, acts);
                            if !c.footer.is_empty() {
                                tidy_ui::rule(ui);
                                ui.horizontal(|ui| self.foot_ui(ui, &c.footer, &wc, acts));
                            }
                        }
                    }
                }
            })
            .response;
        resp.rect
    }

    /// The argument inputs of a command or sequence. Inputs with `from` take the signal's value for
    /// `node` whenever it arrives or changes (and keep what you type until then).
    fn inputs_ui(&mut self, ui: &mut egui::Ui, p: &Profile, command: Option<&str>, sequence: Option<&str>, node: i64, labels: bool) {
        let (seq, idx, args) = if let Some(ci) = command.and_then(|c| p.commands.iter().position(|x| x.name == c)) {
            (false, ci, &p.commands[ci].args)
        } else if let Some(si) = sequence.and_then(|s| p.sequences.iter().position(|x| x.name == s)) {
            (true, si, &p.sequences[si].args)
        } else {
            return;
        };
        self.follow_device(seq, idx, args, node);
        for (ai, a) in args.iter().enumerate() {
            let v = if seq { &mut self.dev.seq_args[idx][ai] } else { &mut self.dev.args[idx][ai] };
            arg_input(ui, v, a, labels, 72.0);
        }
    }

    /// Inputs with `from` get the value of their signal when it arrives or changes.
    pub(super) fn follow_device(&mut self, seq: bool, idx: usize, args: &[Arg], node: i64) {
        for (ai, a) in args.iter().enumerate() {
            let Some(Some(x)) = a.from.as_ref().and_then(|k| self.sig_text(k, node)).map(|t| t.3) else { continue };
            let seen = (node, x.to_bits());
            if x.is_finite() && self.dev.arg_seen.get(&(seq, idx, ai)) != Some(&seen) {
                self.dev.arg_seen.insert((seq, idx, ai), seen);
                let x = if a.choices.is_empty() { x } else { a.choices.iter().map(|c| c.0).find(|c| (c - x).abs() < 1e-6).unwrap_or(x) };
                let v = if seq { &mut self.dev.seq_args[idx][ai] } else { &mut self.dev.args[idx][ai] };
                *v = x;
            }
        }
    }

    pub(super) fn widget_ui(&mut self, ui: &mut egui::Ui, w: &WidgetDef, wc: &Wc, acts: &mut Vec<Act>) {
        let p = self.dev.profile.clone().unwrap();
        let th = Theme::of(ui.ctx());
        match w {
            WidgetDef::Text { text, large, small, strong, color, stale_ms, stale_text } => {
                let (t, stale) = match self.fill(text, wc.node, *stale_ms) {
                    Some(t) => (t, false),
                    None => (stale_text.clone().unwrap_or_else(|| self.fill(text, wc.node, None).unwrap_or_default()), true),
                };
                let mut look = Words::new(&th);
                look.strong = *strong || *large;
                look.size = if *large { size::HEADING + 2.0 } else if *small { size::SMALL } else { size::BODY };
                look.ink = if stale { th.dim } else { color.as_deref().and_then(|c| parse_color(&th, c)).unwrap_or(if *small { th.dim } else { th.text }) };
                look::words(ui, &t, look);
            }
            WidgetDef::Value { signal, label, large, stale_ms } => {
                let (t, alarm, fresh) = match self.sig_text(signal, wc.node) {
                    Some((t, a, age, _)) => (t, a, stale_ms.is_none_or(|s| age.as_millis() as u64 <= s)),
                    None => ("\u{2013}".into(), false, false),
                };
                let size = if *large { size::HEADING + 4.0 } else { size::BODY };
                // on the next line of a row rather than cut off
                look::keep_together(ui, 0.62 * size * t.chars().count() as f32 + label.as_ref().map_or(0.0, |l| look::button_width(ui, l)));
                ui.horizontal(|ui| {
                    if let Some(l) = label {
                        look::text(ui, l, Tone::Dim);
                    }
                    let ink = if !fresh { th.dim } else if alarm { th.error } else { th.text };
                    if *large {
                        look::reading(ui, if fresh { &t } else { "\u{2013}" }, ink);
                        return;
                    }
                    look::words(ui, if fresh { &t } else { "\u{2013}" }, Words { size, mono: false, strong: false, ink });
                });
            }
            WidgetDef::Badge { signal, label, colors, stale_ms } => {
                ui.horizontal(|ui| {
                    if let Some(l) = label {
                        look::text(ui, l, Tone::Dim);
                    }
                    match self.sig_text(signal, wc.node) {
                        Some((t, alarm, age, _)) if stale_ms.is_none_or(|s| age.as_millis() as u64 <= s) => {
                            match colors.get(&t).and_then(|c| parse_color(&th, c)) {
                                Some(ink) => look::state(ui, &t, ink),
                                None if alarm => look::state(ui, &t, th.error),
                                None => look::chip(ui, &t, Tone::Plain),
                            };
                        }
                        _ => _ = look::chip(ui, "\u{2013}", Tone::Dim),
                    }
                });
            }
            WidgetDef::Flags { signal, stale_ms, only_set } => {
                let def = p.find_signal(signal);
                let cur = self.sig_text(signal, wc.node).filter(|(_, _, age, _)| stale_ms.is_none_or(|s| age.as_millis() as u64 <= s));
                let set: Vec<String> = cur.as_ref().map(|c| c.0.split('|').map(|s| s.to_string()).collect()).unwrap_or_default();
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().interact_size.y = 22.0;
                    // a flag that is set stands out by its box, the others are only words
                    for (name, alarm) in def.map(|d| d.flag_list()).unwrap_or_default() {
                        if set.contains(&name) {
                            look::chip(ui, &name, if alarm { Tone::Error } else { Tone::Plain });
                        } else if !only_set {
                            look::small(ui, &name, Tone::Dim);
                        }
                    }
                });
            }
            WidgetDef::Online { online, offline } => {
                let alive = self.dev.is_alive(wc.node);
                let word = if alive { online.as_deref().unwrap_or("online") } else { offline.as_deref().unwrap_or("no status") };
                tidy_ui::status(ui, if alive { Status::Good } else { Status::Error }, word);
            }
            WidgetDef::Ids { messages } => {
                let parts: Vec<String> = messages
                    .iter()
                    .filter_map(|m| p.messages.iter().find(|x| &x.name == m).map(|x| (m, x)))
                    .map(|(m, x)| match x.id_for(wc.node) {
                        Ok(id) if x.ext => format!("{m} 0x{id:08X}"),
                        Ok(id) => format!("{m} 0x{id:03X}"),
                        Err(_) => format!("{m} ?"),
                    })
                    .collect();
                look::small(ui, &parts.join(", "), Tone::Dim);
            }
            WidgetDef::Slider { output, signal, label, presets, send_toggle } => {
                let Some(oi) = p.outputs.iter().position(|o| &o.name == output) else { return };
                let m = &p.messages[p.outputs[oi].message];
                let n = if m.per_node { wc.node } else { 0 };
                let si = signal.as_ref().and_then(|s| m.signals.iter().position(|x| &x.name == s)).unwrap_or(0);
                let sdef = &m.signals[si];
                let mut vals = self.dev.values_for(oi, n);
                let mut driven = self.dev.outputs[oi].nodes.contains(&n);
                let period = p.outputs[oi].period_ms;
                let is_open = self.is_open;
                let mut body = |ui: &mut egui::Ui| {
                    let wide = ui.available_width();
                    if *send_toggle {
                        let switch = ui.add_enabled(is_open || driven, |ui: &mut egui::Ui| tidy_ui::switch(ui, "Send", &mut driven));
                        if switch.on_hover_text(format!("Send {output} to this node every {period} ms")).changed() {
                            acts.push(Act::Output(oi, n, None, Some(driven)));
                        }
                        look::text(ui, "Send", if driven { Tone::Plain } else { Tone::Dim });
                    }
                    let range = sdef.min.unwrap_or(-100.0)..=sdef.max.unwrap_or(100.0);
                    let name = label.as_deref().unwrap_or(&sdef.name);
                    let width = (wide - 270.0).clamp(110.0, 420.0);
                    if look::linear(ui, name, &mut vals[si], range, sdef.decimals().min(4), &sdef.unit, width).changed() {
                        acts.push(Act::Output(oi, n, Some(vals.clone()), None));
                    }
                    look::text(ui, name, Tone::Dim);
                    if presets.is_empty() {
                        return;
                    }
                    // the values to jump to: one groove, with a plate on the one it has now
                    let names: Vec<String> = presets.iter().map(|v| if *v == 0.0 { "0".to_string() } else { format!("{v:+}") }).collect();
                    let choices: Vec<(f64, &str)> = presets.iter().copied().zip(names.iter().map(String::as_str)).collect();
                    look::keep_together(ui, wide.min(60.0 * choices.len() as f32));
                    if tidy_ui::segments(ui, &mut vals[si], &choices) {
                        acts.push(Act::Output(oi, n, Some(vals.clone()), None));
                    }
                };
                // inside a row: add straight to it
                if ui.layout().is_horizontal() {
                    return body(ui);
                }
                // on its own: the name and Send, the slider as wide as the card, the values to jump to
                let range = sdef.min.unwrap_or(-100.0)..=sdef.max.unwrap_or(100.0);
                let name = label.as_deref().unwrap_or(output);
                ui.horizontal(|ui| {
                    look::text(ui, name, Tone::Plain);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !*send_toggle {
                            return;
                        }
                        let switch = ui.add_enabled(is_open || driven, |ui: &mut egui::Ui| tidy_ui::switch(ui, &format!("Send {name}"), &mut driven));
                        if switch.on_hover_text(format!("Send {output} to this node every {period} ms")).changed() {
                            acts.push(Act::Output(oi, n, None, Some(driven)));
                        }
                        look::text(ui, "Send", if driven { Tone::Plain } else { Tone::Dim });
                    });
                });
                ui.horizontal(|ui| {
                    let width = ui.available_width() - 78.0 - ui.spacing().item_spacing.x;
                    if look::linear(ui, name, &mut vals[si], range, sdef.decimals().min(4), &sdef.unit, width).changed() {
                        acts.push(Act::Output(oi, n, Some(vals.clone()), None));
                    }
                });
                if !presets.is_empty() {
                    let names: Vec<String> = presets.iter().map(|v| if *v == 0.0 { "0".to_string() } else { format!("{v:+}") }).collect();
                    let choices: Vec<(f64, &str)> = presets.iter().copied().zip(names.iter().map(String::as_str)).collect();
                    if tidy_ui::segments(ui, &mut vals[si], &choices) {
                        acts.push(Act::Output(oi, n, Some(vals.clone()), None));
                    }
                }
            }
            WidgetDef::Button { label, command, sequence, open, action, output, confirm, inputs, danger, primary, icon } => {
                let text = label.clone().or_else(|| command.clone()).or_else(|| sequence.clone()).or_else(|| open.clone().map(|o| format!("{o}\u{2026}"))).unwrap_or_else(|| action.clone().unwrap_or_default());
                look::keep_together(ui, look::button_width(ui, &text));
                ui.horizontal(|ui| {
                    let running_this = sequence.as_ref().is_some_and(|s| self.dev.running.as_ref().is_some_and(|r| &r.name == s));
                    let enabled = match (command, sequence, open, action) {
                        (Some(_), _, _, _) => self.is_open,
                        (_, Some(_), _, _) => self.is_open && self.dev.running.is_none(),
                        (_, _, _, Some(a)) if a == "abort" => self.dev.running.is_some(),
                        _ => true,
                    };
                    let text = if running_this { format!("Running: {text}") } else { text };
                    // a stop button is red while there is something to stop
                    let calm = action.as_deref().is_some_and(|a| a.starts_with("stop")) && !self.dev.any_output_on();
                    let kind = if *primary { Button::Primary } else { Button::Normal };
                    let mut r = match icon {
                        Some(i) => ui.add_enabled_ui(enabled, |ui| look::tool(ui, widgets::glyph(i), &text)).inner,
                        None if *danger && !calm => look::danger(ui, enabled, &text),
                        None => tidy_ui::button_enabled(ui, enabled, &text, kind),
                    };
                    let help = command.as_ref().and_then(|c| p.commands.iter().find(|x| &x.name == c)).map(|c| c.help.clone()).or_else(|| sequence.as_ref().and_then(|s| p.sequences.iter().find(|x| &x.name == s)).map(|s| s.help.clone())).unwrap_or_default();
                    if !help.is_empty() {
                        r = r.on_hover_text(help);
                    }
                    if r.clicked() {
                        let act = if let Some(c) = command {
                            let ci = p.commands.iter().position(|x| &x.name == c).unwrap();
                            if confirm.is_none() && p.commands[ci].confirm {
                                self.dev.confirm = Some(Confirm::Command(ci, wc.node));
                                None
                            } else {
                                Some(Confirm::Command(ci, wc.node))
                            }
                        } else {
                            let found = sequence.as_ref().and_then(|s| p.sequences.iter().position(|x| &x.name == s));
                            found.map(|i| Confirm::Sequence(i, wc.node, Some(wc.owner.clone())))
                        };
                        match (act, confirm) {
                            (Some(a), Some(t)) => self.dev.confirm = Some(Confirm::Text(self.fill(t, wc.node, None).unwrap_or_default(), Box::new(a))),
                            (Some(Confirm::Command(ci, n)), None) => acts.push(Act::Command(ci, n)),
                            (Some(Confirm::Sequence(si, n, c)), None) => acts.push(Act::Sequence(si, n, c.unwrap_or_default())),
                            _ => {}
                        }
                        if let Some(o) = open {
                            acts.push(Act::Open(o.clone(), wc.node, wc.owner.clone()));
                        }
                        match action.as_deref() {
                            Some("stop") => acts.push(Act::StopAll),
                            Some("abort") => acts.push(Act::Abort),
                            Some("stop_output") => {
                                if let Some(oi) = output.as_ref().and_then(|o| p.outputs.iter().position(|x| &x.name == o)) {
                                    acts.push(Act::StopOutput(oi));
                                }
                            }
                            _ => {}
                        }
                    }
                    if *inputs {
                        self.inputs_ui(ui, &p, command.as_deref(), sequence.as_deref(), wc.node, true);
                    }
                });
            }
            WidgetDef::Setting { label, hint, command, sequence, apply, text, widgets } => {
                let line = widgets::SettingLine {
                    label,
                    hint: hint.as_deref(),
                    command: command.as_deref(),
                    sequence: sequence.as_deref(),
                    apply: apply.as_deref(),
                    text: text.as_deref(),
                    widgets,
                };
                self.setting_ui(ui, line, wc, acts);
            }
            WidgetDef::Section { title, widgets } => self.section_ui(ui, title, widgets, wc, acts),
            WidgetDef::Details { title, open, widgets } => self.details_ui(ui, title, *open, widgets, wc, acts),
            WidgetDef::Tabs { tabs } => self.tabs_ui(ui, tabs, wc, acts),
            WidgetDef::Values { items } => self.values_ui(ui, items, wc),
            WidgetDef::Link { output, label } => {
                if let Some(oi) = p.outputs.iter().position(|o| &o.name == output) {
                    let mut on = self.dev.linked.contains(&oi);
                    if look::tick(ui, &mut on, label.as_deref().unwrap_or(&format!("Link {output} sliders and Send"))).on_hover_text("Moving one slider (or Send) moves them all").changed() {
                        if on {
                            self.dev.linked.insert(oi);
                        } else {
                            self.dev.linked.remove(&oi);
                        }
                    }
                }
            }
            WidgetDef::Plot { title, series, seconds, height, min_range, gap_ms } => {
                let lines = self.expand_series(&th, &p, series, wc);
                let id = format!("plot_{}_{}", wc.card, title.clone().unwrap_or_default());
                self.plot_head(ui, &id, title.as_deref().unwrap_or_default(), &lines);
                self.draw_plot(ui, &id, &lines, *seconds, *height, *min_range, *gap_ms);
            }
            WidgetDef::Log { height } => self.log_widget(ui, *height),
            WidgetDef::Rate { message, label, gap_warn_ms } => {
                let node = p.messages.iter().find(|m| &m.name == message || m.variants.iter().any(|v| &v.name == message)).is_some_and(|m| m.per_node).then_some(wc.node);
                let r = self.dev.rates.get(&(node, message.clone()));
                let mut t = match r {
                    Some(r) if r.last.is_some_and(|l| l.elapsed() < Duration::from_secs(2)) => {
                        format!("{} {}/s, longest gap {:.0} ms", label.clone().unwrap_or_else(|| message.clone()), r.times.len(), r.max_gap_ms)
                    }
                    _ => format!("{}: none", label.clone().unwrap_or_else(|| message.clone())),
                };
                let mut warn = false;
                if let (Some(g), Some(r)) = (gap_warn_ms, r) {
                    let late = r.gaps.iter().filter(|x| **x > *g as f64).count();
                    t += &format!(", gaps > {g} ms: {late}");
                    warn = late > 0;
                }
                look::small(ui, &t, if warn { Tone::Warning } else { Tone::Dim });
            }
            WidgetDef::Row { widgets } => {
                let only_words = widgets.iter().all(|w| matches!(w, WidgetDef::Text { .. } | WidgetDef::Flags { .. } | WidgetDef::Ids { .. } | WidgetDef::Rate { .. }));
                ui.horizontal_wrapped(|ui| {
                    if only_words {
                        ui.spacing_mut().interact_size.y = 22.0;
                    }
                    for w in widgets {
                        self.widget_ui(ui, w, wc, acts);
                    }
                });
            }
            WidgetDef::Grid { rows, striped } => {
                let id = ui.scope_id().with(("grid", wc.card.as_str(), rows.len(), rows.first().map(|r| r.len()).unwrap_or(0)));
                egui::Grid::new(id).striped(*striped).spacing([12.0, 6.0]).show(ui, |ui| {
                    for r in rows {
                        for w in r {
                            ui.horizontal(|ui| self.widget_ui(ui, w, wc, acts));
                        }
                        ui.end_row();
                    }
                });
            }
            WidgetDef::Inputs { command, sequence, labels } => {
                ui.horizontal(|ui| self.inputs_ui(ui, &p, command.as_deref(), sequence.as_deref(), wc.node, *labels));
            }
            WidgetDef::Progress => {
                if let Some((f, t)) = self.dev.running.as_ref().filter(|r| r.node == wc.node).and_then(|r| r.progress.clone()) {
                    progress(ui, f, &t, ui.available_width());
                }
            }
            WidgetDef::Separator => tidy_ui::rule(ui),
            WidgetDef::Bus => self.bus_widget(ui),
            WidgetDef::Nodes => self.nodes_card(ui),
            WidgetDef::Signals => self.signals_card(ui),
            WidgetDef::Outputs => self.outputs_card(ui, acts),
            WidgetDef::Commands => self.commands_card(ui, acts),
            WidgetDef::Sequences => self.sequences_card(ui, acts, wc),
            WidgetDef::PlotTicked => self.ticked_plot(ui),
        }
    }

    /// (label, node, key, colour) per plotted line.
    fn expand_series(&self, t: &Theme, p: &Profile, series: &[crate::profile::SeriesDef], wc: &Wc) -> Vec<(String, Option<i64>, String, Color32)> {
        let mut out = Vec::new();
        let short = |k: &str| k.rsplit('.').next().unwrap_or(k).to_string();
        for (si, s) in series.iter().enumerate() {
            let per_node = p.nodes.is_some();
            let base = s.label.clone().unwrap_or_else(|| short(&s.signal));
            let col = s.color.as_deref().and_then(|c| parse_color(t, c));
            match &s.node {
                Some(NodeSel::Node(n)) => out.push((format!("{base} n{n}"), Some(*n), s.signal.clone(), col.unwrap_or(auto_color(t, si)))),
                Some(NodeSel::Word(w)) if w == "cards" => {
                    for (i, c) in p.cards.iter().filter(|c| !c.popup && (c.node.is_some() || c.node_select)).enumerate() {
                        let n = self.dev.card_node(&c.title);
                        let cc = c.color.as_deref().and_then(|c| parse_color(t, c)).or(col).unwrap_or(auto_color(t, i));
                        // one line for each card: its name says enough
                        let name = if series.len() == 1 { c.title.clone() } else { format!("{base} {}", c.title) };
                        out.push((name, Some(n), s.signal.clone(), cc));
                    }
                }
                Some(NodeSel::Word(w)) if w == "all" => {
                    let mut nodes: Vec<Option<i64>> = self.dev.signals.keys().filter(|(_, k)| k == &s.signal).map(|(n, _)| *n).collect();
                    nodes.dedup();
                    for (i, n) in nodes.into_iter().enumerate() {
                        out.push((format!("{base}{}", n.map(|n| format!(" n{n}")).unwrap_or_default()), n, s.signal.clone(), col.unwrap_or(auto_color(t, si + i))));
                    }
                }
                _ => {
                    let n = if per_node { Some(wc.node) } else { None };
                    out.push((base, n, s.signal.clone(), col.or(wc.color).unwrap_or(auto_color(t, si))));
                }
            }
        }
        out
    }

    /// What a plot shows: its title, and each line with its latest value. A click on one hides it.
    fn plot_head(&mut self, ui: &mut egui::Ui, id: &str, title: &str, lines: &[(String, Option<i64>, String, Color32)]) {
        ui.horizontal_wrapped(|ui| {
            look::text(ui, title, Tone::Plain);
            ui.add_space(6.0);
            for (name, n, key, ink) in lines {
                let line = format!("{id}/{name}");
                let off = self.dev.hidden_lines.contains(&line);
                let signals = &self.dev.signals;
                let value = signals.get(&(*n, key.clone())).or_else(|| signals.get(&(None, key.clone())));
                let value = value.filter(|v| v.last.elapsed() < Duration::from_secs(2)).map_or("\u{2013}", |v| v.text.as_str());
                if look::plot_line(ui, name, value, *ink, off).clicked() && !self.dev.hidden_lines.remove(&line) {
                    self.dev.hidden_lines.insert(line);
                }
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_plot(&mut self, ui: &mut egui::Ui, id: &str, lines: &[(String, Option<i64>, String, Color32)], secs: f64, height: f32, min_range: Option<f64>, gap_ms: u64) {
        // x = seconds before now, so the grid and its labels stay still and only the data moves.
        // While the adapter is closed the time axis stands still (nothing new can arrive).
        let now = self.dev.plot_now(self.is_open);
        let gap = gap_ms as f64 / 1000.0;
        let mut plot = egui_plot::Plot::new(id.to_string())
            .height(height)
            .show_background(false)
            .show_grid([false, true])
            .allow_drag(false)
            .allow_zoom(false)
            .allow_scroll(false)
            .show_x(false)
            .y_axis_min_width(40.0)
            // a faint grid: the lines are what matters
            .grid_spacing(egui::Rangef::new(24.0, 700.0))
            .y_grid_spacer(egui_plot::log_grid_spacer(5))
            .x_axis_formatter(|m, _| if m.value.abs() < 1e-9 { "now".to_string() } else { format!("{:.0} s", m.value) });
        if let Some(r) = min_range {
            plot = plot.include_y(r).include_y(-r);
        }
        let mut any = false;
        let hidden = self.dev.hidden_lines.clone();
        // sunk, like everything that holds values
        let below = ui.painter().add(egui::Shape::Noop);
        // a pale grid: the lines are what matters
        let ink = ui.visuals().widgets.noninteractive.fg_stroke.color;
        ui.visuals_mut().widgets.noninteractive.fg_stroke.color = Theme::of(ui.ctx()).dim.gamma_multiply(0.8);
        let shown = plot.show(ui, |pui| {
            for (name, n, key, col) in lines.iter().filter(|l| !hidden.contains(&format!("{id}/{}", l.0))) {
                let Some(s) = self.dev.signals.get(&(*n, key.clone())).or_else(|| if n.is_some() { None } else { self.dev.signals.get(&(None, key.clone())) }) else {
                    // an empty line keeps the legend entry
                    pui.line(egui_plot::Line::new(name.clone(), Vec::<[f64; 2]>::new()).color(*col));
                    continue;
                };
                let start = now - secs - 0.5;
                let mut seg: Vec<[f64; 2]> = Vec::new();
                let mut first = true;
                let mut prev_t = f64::NEG_INFINITY;
                for p in s.hist.iter().filter(|p| p[0] >= start) {
                    if p[0] - prev_t > gap && !seg.is_empty() {
                        pui.line(egui_plot::Line::new(name.clone(), std::mem::take(&mut seg)).color(*col).width(2.0));
                        first = false;
                    }
                    seg.push([p[0] - now, p[1]]);
                    prev_t = p[0];
                    any = true;
                }
                // a value that stopped coming ends where it stopped
                if !seg.is_empty() || first {
                    pui.line(egui_plot::Line::new(name.clone(), seg).color(*col).width(2.0));
                }
            }
            pui.set_auto_bounds([false, true]);
            pui.set_plot_bounds_x(-secs..=0.0);
        });
        ui.visuals_mut().widgets.noninteractive.fg_stroke.color = ink;
        let place = shown.response.rect;
        ui.painter().set(below, egui::Shape::rect_filled(place, size::RADIUS, Theme::of(ui.ctx()).groove));
        if !any {
            ui.painter().text(place.center() - egui::vec2(0.0, 14.0), egui::Align2::CENTER_CENTER, "No values yet", tidy_ui::theme::regular(size::SMALL), Theme::of(ui.ctx()).dim);
        }
        // smooth scrolling: repaint every frame while time moves (adapter open)
        if self.is_open {
            ui.ctx().request_repaint();
        }
    }

    fn log_widget(&mut self, ui: &mut egui::Ui, height: f32) {
        let th = Theme::of(ui.ctx());
        ui.horizontal(|ui| {
            look::small(ui, &format!("{} lines", self.dev.log.len()), Tone::Dim);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if tidy_ui::button(ui, "Clear", Button::Quiet).clicked() {
                    self.dev.log.clear();
                }
                if tidy_ui::button(ui, "Copy", Button::Quiet).on_hover_text("Every line, with its time. Right-click a line to copy only that one.").clicked() {
                    let all: String = self.dev.log.iter().map(|l| format!("{}  {}\n", l.t, l.text)).collect();
                    ui.ctx().copy_text(all);
                }
            });
        });
        tidy_ui::groove(ui, |ui| {
            // lines of a log, not of controls
            ui.spacing_mut().item_spacing.y = 2.0;
            let row_h = ui.text_style_height(&egui::TextStyle::Monospace) + 2.0;
            ui.spacing_mut().interact_size.y = row_h;
            let n = self.dev.log.len();
            egui::ScrollArea::vertical().id_salt(ui.scope_id().with("log")).max_height(height).min_scrolled_height(height).stick_to_bottom(true).auto_shrink([false, false]).show_rows(ui, row_h, n, |ui, range| {
                for l in &self.dev.log[range] {
                    ui.horizontal(|ui| {
                        look::mono(ui, &l.t, Tone::Dim);
                        look::small_dot(ui, l.kind.dot(&th));
                        // one line per entry (fixed row height); long ones end in \u{2026} with the full text on hover
                        let r = look::log_line(ui, &l.text, l.kind.words().ink(&th));
                        let r = if r.hovered() && l.text.len() > 40 { r.on_hover_text(&l.text) } else { r };
                        // the full line, also when it's cut off
                        r.context_menu(|ui| {
                            if ui.button("Copy line").clicked() {
                                ui.ctx().copy_text(format!("{}  {}", l.t, l.text));
                                ui.close();
                            }
                        });
                    });
                }
            });
        });
    }

    fn bus_widget(&mut self, ui: &mut egui::Ui) {
        let heard: Vec<String> = self.dev.heard.keys().filter(|n| self.dev.is_alive(**n)).map(|n| n.to_string()).collect();
        // the bar at the bottom has the number of frames
        let nodes = if heard.is_empty() { "No node heard".to_string() } else { format!("Nodes heard: {}", heard.join(", ")) };
        let errors = self.dev.bus_errors;
        look::small(ui, &format!("{nodes}. Bus errors: {errors}"), if errors > 0 { Tone::Warning } else { Tone::Dim });
        let fighting: Vec<String> = self.dev.foreign.iter().filter(|(_, t)| t.elapsed() < Duration::from_secs(2)).map(|(id, _)| format!("0x{id:X}")).collect();
        if !fighting.is_empty() {
            look::banner(ui, &format!("Another node also sends {}: it fights your output.", fighting.join(", ")), Tone::Error);
        }
    }

    // ------------------------------------------------------------------ built-in cards

    fn nodes_card(&mut self, ui: &mut egui::Ui) {
        let Some(p) = self.dev.profile.clone() else { return };
        let Some(nodes) = &p.nodes else {
            tidy_ui::note(ui, "The profile has no [nodes] section.");
            return;
        };
        if self.dev.heard.is_empty() {
            tidy_ui::note(ui, if self.is_open { "No node heard yet." } else { "Open the adapter to see the nodes on the bus." });
            return;
        }
        let mut select = None;
        egui::ScrollArea::horizontal().id_salt(ui.scope_id().with("nodes_h")).show(ui, |ui| {
            egui::Grid::new(ui.scope_id().with("nodes")).striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
                look::column(ui, &nodes.label);
                look::column(ui, "Seen");
                for c in &nodes.columns {
                    look::column(ui, c.rsplit('.').next().unwrap_or(c)).on_hover_text(c);
                }
                ui.end_row();
                for (&n, &last) in &self.dev.heard {
                    let alive = self.dev.is_alive(n);
                    if ui.selectable_label(self.dev.sel_node == n, n.to_string()).on_hover_text("Select for commands").clicked() {
                        select = Some(n);
                    }
                    if alive {
                        tidy_ui::status(ui, Status::Good, "alive");
                    } else {
                        tidy_ui::status(ui, Status::Error, &format!("missing {:.1} s", last.elapsed().as_secs_f32()));
                    }
                    for c in &nodes.columns {
                        match self.dev.signals.get(&(Some(n), c.clone())) {
                            Some(s) => look::mono(ui, &s.text, if s.alarm { Tone::Error } else if alive { Tone::Plain } else { Tone::Dim }),
                            None => look::text(ui, "\u{2013}", Tone::Dim),
                        };
                    }
                    ui.end_row();
                }
            });
        });
        if let Some(n) = select {
            self.dev.sel_node = n;
        }
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }

    fn outputs_card(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        let Some(p) = self.dev.profile.clone() else { return };
        if p.outputs.is_empty() {
            tidy_ui::note(ui, "The profile has no [[output]].");
            return;
        }
        tidy_ui::note(ui, "Tick Send to transmit every period. Unticking or Esc sends each signal's stop value once.");
        let range = p.node_range();
        for (oi, o) in p.outputs.iter().enumerate() {
            let m = &p.messages[o.message];
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                look::strong(ui, &o.name);
                look::text(ui, &format!("every {} ms", o.period_ms), Tone::Dim);
                look::text(ui, &format!("sent {}", self.dev.outputs[oi].sent), Tone::Dim);
                if tidy_ui::button_enabled(ui, !self.dev.outputs[oi].nodes.is_empty(), "Stop", Button::Normal).clicked() {
                    acts.push(Act::StopOutput(oi));
                }
            });
            let show: Vec<i64> = if m.per_node {
                let mut v: BTreeSet<i64> = self.dev.heard.keys().copied().chain(self.dev.outputs[oi].nodes.iter().copied()).collect();
                v.insert(self.dev.sel_node);
                v.into_iter().filter(|n| range.contains(n)).collect()
            } else {
                vec![0]
            };
            egui::Grid::new(ui.scope_id().with(("out", oi))).spacing([10.0, 4.0]).show(ui, |ui| {
                for n in show {
                    let mut drive = self.dev.outputs[oi].nodes.contains(&n);
                    let label = if m.per_node { format!("Send node {n}") } else { "Send".to_string() };
                    if look::tick_enabled(ui, self.is_open || drive, &mut drive, &label).changed() {
                        acts.push(Act::Output(oi, n, None, Some(drive)));
                    }
                    let mut vals = self.dev.values_for(oi, n);
                    let mut changed = false;
                    for (s, v) in m.signals.iter().zip(vals.iter_mut()) {
                        let range = s.min.unwrap_or(-100.0)..=s.max.unwrap_or(100.0);
                        ui.horizontal(|ui| {
                            changed |= look::linear(ui, &s.name, v, range, s.decimals().min(4), &s.unit, 180.0).changed();
                            look::text(ui, &s.name, Tone::Dim);
                        });
                    }
                    if changed {
                        acts.push(Act::Output(oi, n, Some(vals), None));
                    }
                    ui.end_row();
                }
            });
        }
    }

    fn commands_card(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        let Some(p) = self.dev.profile.clone() else { return };
        if p.commands.is_empty() {
            tidy_ui::note(ui, "The profile has no [[command]].");
            return;
        }
        if let Some(nodes) = &p.nodes {
            ui.horizontal(|ui| {
                look::text(ui, &format!("Send to {}", nodes.label.to_lowercase()), Tone::Dim);
                let names: Vec<(i64, String)> = (nodes.min..=nodes.max).map(|n| (n, n.to_string())).collect();
                let heard = &self.dev.heard;
                let note = |n: &i64| if heard.contains_key(n) { "heard" } else { "" };
                let choices: Vec<Choice<i64>> = names.iter().map(|(n, name)| Choice { note: note(n), ..Choice::new(*n, name) }).collect();
                look::long_choice(ui, &nodes.label, &mut self.dev.sel_node, &choices, 130.0);
            });
        }
        let n = self.dev.sel_node;
        egui::Grid::new(ui.scope_id().with("commands")).spacing([10.0, 4.0]).show(ui, |ui| {
            for (ci, c) in p.commands.iter().enumerate() {
                let mut b = tidy_ui::button_enabled(ui, self.is_open, &c.name, Button::Normal);
                if !c.help.is_empty() {
                    b = b.on_hover_text(&c.help);
                }
                if b.clicked() {
                    if c.confirm {
                        self.dev.confirm = Some(Confirm::Command(ci, n));
                    } else {
                        acts.push(Act::Command(ci, n));
                    }
                }
                ui.horizontal(|ui| {
                    self.inputs_ui(ui, &p, Some(c.name.as_str()), None, n, true);
                    if c.confirm {
                        look::small(ui, "asks first", Tone::Dim);
                    }
                });
                ui.end_row();
            }
        });
    }

    fn sequences_card(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>, wc: &Wc) {
        let Some(p) = self.dev.profile.clone() else { return };
        if p.sequences.is_empty() {
            tidy_ui::note(ui, "The profile has no [[sequence]].");
            return;
        }
        let n = if wc.card.starts_with('@') { self.dev.sel_node } else { wc.node };
        tidy_ui::note(ui, &format!("Runs on node {n} (choose it under Commands)"));
        for (si, s) in p.sequences.iter().enumerate() {
            ui.horizontal(|ui| {
                let running = self.dev.running.as_ref().is_some_and(|r| r.name == s.name);
                let name = if running { format!("Running: {}", s.name) } else { s.name.clone() };
                let mut b = tidy_ui::button_enabled(ui, self.is_open && self.dev.running.is_none(), &name, Button::Normal);
                if !s.help.is_empty() {
                    b = b.on_hover_text(&s.help);
                }
                if b.clicked() {
                    acts.push(Act::Sequence(si, n, wc.owner.clone()));
                }
                self.inputs_ui(ui, &p, None, Some(s.name.as_str()), n, true);
            });
        }
        if tidy_ui::button_enabled(ui, self.dev.running.is_some(), "Abort", Button::Normal).clicked() {
            acts.push(Act::Abort);
        }
    }

    fn signals_card(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            tidy_ui::search(ui, &mut self.dev.filter, "Filter", 160.0);
            look::small(ui, "Tick a value to plot it in the Plot card.", Tone::Dim);
        });
        let filter = self.dev.filter.to_lowercase();
        let mut toggles = Vec::new();
        egui::ScrollArea::vertical().id_salt(ui.scope_id().with("sigs")).max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
            egui::Grid::new(ui.scope_id().with("sigs_grid")).striped(true).spacing([14.0, 3.0]).show(ui, |ui| {
                for h in ["", "Node", "Signal", "Value", "Age"] {
                    look::column(ui, h);
                }
                ui.end_row();
                for (key, s) in &self.dev.signals {
                    if !filter.is_empty() && !key.1.to_lowercase().contains(&filter) {
                        continue;
                    }
                    let mut on = self.dev.plot.contains(key);
                    if ui.add_enabled(s.num.is_some() || !s.hist.is_empty(), |ui: &mut egui::Ui| look::tick_only(ui, &mut on, &key.1)).changed() {
                        toggles.push((key.clone(), on));
                    }
                    ui.label(key.0.map(|n| n.to_string()).unwrap_or_else(|| "\u{2013}".into()));
                    let tone = if s.tx { Tone::Info } else { Tone::Plain };
                    look::mono(ui, &key.1, tone);
                    look::mono(ui, &s.text, if s.alarm { Tone::Error } else { tone });
                    look::small(ui, &format!("{:.1} s", s.last.elapsed().as_secs_f32()), Tone::Dim);
                    ui.end_row();
                }
            });
            if self.dev.signals.is_empty() {
                tidy_ui::note(ui, "No decoded frames yet.");
            }
        });
        for (k, on) in toggles {
            if on {
                self.dev.plot.insert(k);
            } else {
                self.dev.plot.remove(&k);
            }
        }
    }

    fn ticked_plot(&mut self, ui: &mut egui::Ui) {
        let t = Theme::of(ui.ctx());
        ui.horizontal(|ui| {
            look::tick(ui, &mut self.dev.follow, "Follow").on_hover_text("Off: drag and zoom freely");
            let window = egui::DragValue::new(&mut self.dev.plot_secs).range(1.0..=HISTORY_SECS).suffix(" s").speed(0.5);
            ui.add_enabled(self.dev.follow, |ui: &mut egui::Ui| look::number(ui, window, 70.0)).on_hover_text("Time window");
            if tidy_ui::button(ui, "Clear plot", Button::Normal).clicked() {
                self.dev.plot.clear();
            }
            if tidy_ui::button(ui, "Save CSV", Button::Normal).on_hover_text("Save the plotted signals' history").clicked() {
                self.save_csv();
            }
        });
        if self.dev.plot.is_empty() {
            tidy_ui::note(ui, "Tick values in the Signals card to plot them here.");
        }
        let lines: Vec<(String, Option<i64>, String, Color32)> = self
            .dev
            .plot
            .iter()
            .enumerate()
            .map(|(i, (n, k))| (n.map(|n| format!("{k} n{n}")).unwrap_or_else(|| k.clone()), *n, k.clone(), auto_color(&t, i)))
            .collect();
        if self.dev.follow {
            let secs = self.dev.plot_secs;
            self.plot_head(ui, "ticked_plot", "", &lines);
            self.draw_plot(ui, "ticked_plot", &lines, secs, 260.0, None, 1000);
        } else {
            egui_plot::Plot::new("ticked_plot_free").height(260.0).legend(egui_plot::Legend::default()).show(ui, |pui| {
                for (name, n, k, col) in &lines {
                    if let Some(s) = self.dev.signals.get(&(*n, k.clone())) {
                        pui.line(egui_plot::Line::new(name.clone(), s.hist.iter().copied().collect::<Vec<_>>()).color(*col));
                    }
                }
            });
        }
    }

    fn save_csv(&mut self) {
        if self.dev.plot.is_empty() {
            self.note(Kind::Warn, "Tick some signals to plot first.");
            return;
        }
        let Some(path) = rfd::FileDialog::new().set_file_name("signals.csv").save_file() else { return };
        let mut out = String::from("time_s,node,signal,value\n");
        for key in &self.dev.plot {
            if let Some(s) = self.dev.signals.get(key) {
                for p in &s.hist {
                    out += &format!("{:.6},{},{},{}\n", p[0], key.0.map(|n| n.to_string()).unwrap_or_default(), key.1, p[1]);
                }
            }
        }
        if let Err(e) = std::fs::write(&path, out) {
            self.note(Kind::Err, &format!("Cannot save: {e}"));
        }
    }

    // ------------------------------------------------------------------ popups, confirmations, actions

    fn popups_ui(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let Some(p) = self.dev.profile.clone() else { return };
        let popups = self.dev.popups.clone();
        let mut close = Vec::new();
        for (i, (title, node, owner)) in popups.iter().enumerate() {
            let Some(card) = p.cards.iter().find(|c| &c.title == title) else { continue };
            let mut open = true;
            let owner = owner.clone().unwrap_or_else(|| title.clone());
            let own = p.cards.iter().find(|c| c.title == owner).unwrap_or(card);
            let color = own.color.as_deref().or(card.color.as_deref()).and_then(|c| parse_color(&Theme::of(ctx), c));
            let whose = match (&p.nodes, own.title == *title) {
                (Some(n), true) => format!("{} {node}", n.label.to_lowercase()),
                (Some(n), false) => format!("{}, {} {node}", own.title, n.label.to_lowercase()),
                (None, true) => String::new(),
                (None, false) => own.title.clone(),
            };
            let wc = Wc { card: title.clone(), node: *node, color, owner };
            let middle = ctx.content_rect();
            // as high with every tab
            let tabs = widgets::has_tabs(&card.widgets);
            let most = middle.height() - 210.0;
            let window = egui::Window::new(title).id(egui::Id::unique(("can_bench_popup", title))).frame(look::floating(ctx)).title_bar(false).resizable([true, false]);
            window.default_width(600.0).min_width(440.0).pivot(egui::Align2::CENTER_CENTER).default_pos(middle.center()).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(size::CONTROL);
                    if let Some(c) = color {
                        look::dot(ui, c);
                    }
                    tidy_ui::title(ui, title);
                    look::text(ui, &whose, Tone::Dim);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        open = !look::mark(ui, look::Mark::Close, "Close").clicked();
                        widgets::from_right(self, ui, &card.header, &wc, acts);
                    });
                });
                ui.add_space(6.0);
                let area = egui::ScrollArea::vertical().id_salt("popup").max_height(most).auto_shrink([false, !tabs]);
                let area = if tabs { area.max_height(most.min(430.0)).min_scrolled_height(most.min(430.0)) } else { area };
                area.show(ui, |ui| {
                    // clear of the bar
                    ui.set_max_width(ui.available_width() - 8.0);
                    self.widgets_ui(ui, &card.widgets, &wc, acts);
                });
                if !card.footer.is_empty() {
                    ui.add_space(6.0);
                    tidy_ui::rule(ui);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.set_min_height(size::CONTROL);
                        self.foot_ui(ui, &card.footer, &wc, acts);
                    });
                }
            });
            if !open {
                close.push(i);
            }
        }
        for i in close.into_iter().rev() {
            self.dev.popups.remove(i);
        }
    }

    /// Words at the left, buttons at the right.
    fn foot_ui(&mut self, ui: &mut egui::Ui, foot: &[WidgetDef], wc: &Wc, acts: &mut Vec<Act>) {
        let first = foot.iter().position(|w| matches!(w, WidgetDef::Button { .. })).unwrap_or(foot.len());
        for w in &foot[..first] {
            self.widget_ui(ui, w, wc, acts);
        }
        widgets::from_right(self, ui, &foot[first..], wc, acts);
    }

    /// A popup of this node reads its values again: something may have changed them.
    pub(super) fn read_later(&mut self, node: i64) {
        if self.dev.popups.last().is_some_and(|p| p.1 == node) {
            self.dev.read_since = Some(Instant::now());
        }
    }

    /// Runs the `on_open` sequence of the open popup after the adapter was opened or its node got a command,
    /// once the node has been heard since then (it may have restarted), or after 3 s without it.
    pub(super) fn read_popup(&mut self, ctx: &egui::Context) {
        let Some(since) = self.dev.read_since else { return };
        let Some((title, node, owner)) = self.dev.popups.last().cloned().filter(|_| self.is_open) else {
            self.dev.read_since = None;
            return;
        };
        let nodes = self.dev.profile.as_ref().is_some_and(|p| p.nodes.is_some());
        let heard = self.dev.heard.get(&node).is_some_and(|t| *t > since + Duration::from_millis(150));
        let waiting = nodes && !heard && since.elapsed() < Duration::from_secs(3);
        if waiting || self.dev.running.is_some() || self.start_seq.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        }
        self.dev.read_since = None;
        self.read_again(&title, node, owner.unwrap_or_default());
    }

    /// The `on_open` sequence of a popup, if nothing else is running (it would be refused).
    fn read_again(&mut self, title: &str, node: i64, owner: String) {
        let read = self.dev.profile.as_ref().and_then(|p| {
            let s = p.cards.iter().find(|c| c.title == title)?.on_open.as_ref()?;
            p.sequences.iter().position(|x| &x.name == s)
        });
        if let Some(si) = read.filter(|_| self.is_open && self.dev.running.is_none()) {
            self.run_sequence(si, node, Some(owner));
        }
    }

    fn confirm_ui(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let Some(c) = self.dev.confirm.take() else { return };
        let p = self.dev.profile.clone();
        let (title, body) = match &c {
            Confirm::Command(ci, n) => match p.as_ref().and_then(|p| p.commands.get(*ci)) {
                Some(cmd) => (format!("Send \"{}\" to node {n}?", cmd.name), cmd.help.clone()),
                None => return,
            },
            Confirm::Sequence(si, n, _) => match p.as_ref().and_then(|p| p.sequences.get(*si)) {
                Some(s) => (format!("Run \"{}\" on node {n}?", s.name), s.help.clone()),
                None => return,
            },
            Confirm::Script(t, _) => (t.clone(), String::new()),
            Confirm::Text(t, _) => (t.clone(), String::new()),
        };
        let mut answer = None;
        egui::Window::new("Confirm").frame(look::floating(ctx)).order(egui::Order::Foreground).title_bar(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_width(420.0);
            look::strong(ui, &title);
            if !body.is_empty() {
                tidy_ui::note(ui, &body);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if tidy_ui::button(ui, "OK", Button::Primary).clicked() {
                    answer = Some(true);
                }
                if tidy_ui::button(ui, "Cancel", Button::Normal).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    answer = Some(false);
                }
            });
        });
        match answer {
            None => self.dev.confirm = Some(c),
            Some(yes) => {
                let mut c = c;
                if let Confirm::Text(_, inner) = c {
                    if !yes {
                        return;
                    }
                    c = *inner;
                    if let Confirm::Command(ci, n) = c {
                        acts.push(Act::Command(ci, n));
                        return;
                    }
                }
                match c {
                    Confirm::Command(ci, n) if yes => acts.push(Act::Command(ci, n)),
                    Confirm::Sequence(si, n, card) if yes => acts.push(Act::Sequence(si, n, card.unwrap_or_default())),
                    Confirm::Script(_, tx) => {
                        let _ = tx.send(yes);
                    }
                    _ => {}
                }
            }
        }
    }

    fn apply(&mut self, acts: Vec<Act>) {
        for a in acts {
            match a {
                Act::Load(p) => {
                    self.stop_everything();
                    self.dev.load(p);
                    self.after_load();
                }
                Act::Reload => {
                    if let Some(p) = self.dev.path.clone() {
                        self.stop_everything();
                        self.dev.load(p);
                        self.after_load();
                    }
                }
                Act::Unload => {
                    self.stop_everything();
                    self.dev.unload();
                }
                Act::Command(ci, n) => {
                    self.send_command(ci, n);
                    self.read_later(n);
                }
                Act::Sequence(si, n, card) => self.run_sequence(si, n, Some(card)),
                Act::Open(title, n, owner) => {
                    self.dev.popups.retain(|p| p.0 != title);
                    self.dev.popups.push((title.clone(), n, Some(owner.clone())));
                    self.read_again(&title, n, owner);
                }
                Act::StopAll => self.stop_everything(),
                Act::Abort => self.abort_sequence(),
                Act::StopOutput(oi) => self.stop_outputs(Some(oi)),
                Act::Output(oi, n, v, d) => self.set_output(oi, n, v, d),
                Act::FdFrames(on) => {
                    self.dev.shared.lock().unwrap().fd_frames = on;
                    self.sync_periodic();
                }
                Act::ApplyBus => {
                    if let Some(b) = self.dev.profile.as_ref().and_then(|p| p.bus.clone()) {
                        self.apply_bus(&b);
                    }
                }
                Act::SaveLayout => match self.save_layout() {
                    Ok(()) => {
                        self.dev.edit = None;
                        self.note(Kind::Note, "Layout saved to the profile.");
                    }
                    Err(e) => self.note(Kind::Err, &format!("Cannot save the layout: {e}")),
                },
            }
        }
    }

    fn after_load(&mut self) {
        match (&self.dev.profile, &self.dev.load_err) {
            (Some(p), _) => {
                let msg = format!(
                    "Profile loaded: {} ({} messages, {} commands, {} outputs, {} sequences, {} cards)",
                    p.name,
                    p.messages.len(),
                    p.commands.len(),
                    p.outputs.len(),
                    p.sequences.len(),
                    p.cards.len()
                );
                self.note(Kind::Note, &msg);
            }
            (None, Some(e)) => {
                let e = e.clone();
                self.note(Kind::Err, &format!("Profile: {e}"));
            }
            _ => {}
        }
    }

    /// Writes the current layout into the profile's [layout] table, keeping the rest of the file.
    fn save_layout(&mut self) -> Result<(), String> {
        let path = self.dev.path.clone().ok_or("no profile file")?;
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let out = layout_into_toml(&text, &self.dev.layout, &self.dev.widths)?;
        std::fs::write(&path, out).map_err(|e| e.to_string())?;
        // re-read so the in-memory profile matches the file
        let keep = (self.dev.layout.clone(), self.dev.widths.clone());
        self.dev.load(path);
        if self.dev.load_err.is_some() {
            (self.dev.layout, self.dev.widths) = keep;
        }
        Ok(())
    }
}

/// Replaces (or adds) the [layout] table of a profile, keeping everything else as written.
fn layout_into_toml(text: &str, layout: &[Vec<String>], widths: &[f32]) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    let mut cols = toml_edit::Array::new();
    for c in layout {
        let mut a = toml_edit::Array::new();
        for t in c {
            a.push(t.as_str());
        }
        cols.push(a);
    }
    let mut ws = toml_edit::Array::new();
    for i in 0..layout.len() {
        ws.push(((widths.get(i).copied().unwrap_or(1.0) as f64) * 100.0).round() / 100.0);
    }
    let mut t = toml_edit::Table::new();
    t.insert("columns", toml_edit::value(cols));
    t.insert("widths", toml_edit::value(ws));
    doc.insert("layout", toml_edit::Item::Table(t));
    Ok(doc.to_string())
}

/// Column and position a dragged card lands at, from the pointer position.
fn drop_target(cols: &[egui::Rect], cards: &[(usize, String, egui::Rect)], dragging: &str, pos: egui::Pos2, gap: f32) -> (usize, usize) {
    let n = cols.len().max(1);
    let ci = cols
        .iter()
        .position(|r| pos.x >= r.left() - gap / 2.0 && pos.x <= r.right() + gap / 2.0)
        .unwrap_or(if cols.first().is_some_and(|r| pos.x < r.left()) { 0 } else { n - 1 });
    let idx = cards.iter().filter(|(c, t, r)| *c == ci && t != dragging && r.center().y < pos.y).count();
    (ci, idx)
}

/// Moves a card to column `ci`, position `idx` (counted without the card itself).
fn move_card(layout: &mut [Vec<String>], card: &str, ci: usize, idx: usize) {
    for col in layout.iter_mut() {
        col.retain(|t| t != card);
    }
    if let Some(col) = layout.get_mut(ci) {
        let idx = idx.min(col.len());
        col.insert(idx, card.to_string());
    }
}

/// One argument, at least `least` wide: its label (unless `label` is false), then a drop-down (choices) or
/// a number box with its unit.
pub(super) fn arg_input(ui: &mut egui::Ui, v: &mut f64, a: &Arg, label: bool, least: f32) {
    if label {
        look::text(ui, &a.label, Tone::Dim);
    }
    if !a.choices.is_empty() {
        let mut choices: Vec<Choice<f64>> = a.choices.iter().map(|(x, t)| Choice::new(*x, t)).collect();
        let shown = a.value_text(*v);
        if !a.choices.iter().any(|(x, _)| x == v) {
            choices.push(Choice { enabled: false, ..Choice::new(*v, &shown) });
        }
        // as wide as its longest name needs, about
        let longest = choices.iter().map(|c| c.name.chars().count()).max().unwrap_or(0);
        look::long_choice(ui, &a.label, v, &choices, (longest as f32 * 7.5 + 44.0).clamp(least.max(90.0), 240.0));
        return;
    }
    let whole = a.decimals == Some(0) || (a.decimals.is_none() && [Some(a.default), a.min, a.max].iter().flatten().all(|x| x.fract() == 0.0));
    let mut d = egui::DragValue::new(v).speed(if whole { 0.2 } else { 0.1 });
    if whole {
        d = d.fixed_decimals(0);
    } else if let Some(n) = a.decimals {
        d = d.fixed_decimals(n);
    }
    if let (Some(lo), Some(hi)) = (a.min, a.max) {
        d = d.range(lo..=hi);
    }
    if !a.unit.is_empty() {
        d = d.suffix(format!(" {}", a.unit));
    }
    let digits = 10 + a.unit.chars().count();
    look::number(ui, d, (digits as f32 * 6.5).max(least));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
    }

    #[test]
    fn drag_and_drop_positions() {
        let cols = [rect(0.0, 0.0, 300.0, 800.0), rect(310.0, 0.0, 300.0, 800.0)];
        let cards = vec![
            (0, "A".to_string(), rect(0.0, 0.0, 300.0, 200.0)),
            (0, "B".to_string(), rect(0.0, 210.0, 300.0, 200.0)),
            (1, "C".to_string(), rect(310.0, 0.0, 300.0, 300.0)),
        ];
        // drop A below B
        assert_eq!(drop_target(&cols, &cards, "A", egui::pos2(100.0, 500.0), 10.0), (0, 1));
        // drop A into the right column, above C
        assert_eq!(drop_target(&cols, &cards, "A", egui::pos2(400.0, 50.0), 10.0), (1, 0));
        // in the gap between the columns: the nearer one; outside: the edge columns
        assert_eq!(drop_target(&cols, &cards, "A", egui::pos2(306.0, 50.0), 10.0).0, 1);
        assert_eq!(drop_target(&cols, &cards, "A", egui::pos2(-50.0, 50.0), 10.0).0, 0);
        assert_eq!(drop_target(&cols, &cards, "A", egui::pos2(900.0, 50.0), 10.0).0, 1);

        let mut layout = vec![vec!["A".to_string(), "B".to_string()], vec!["C".to_string()]];
        move_card(&mut layout, "A", 0, 1);
        assert_eq!(layout, vec![vec!["B".to_string(), "A".to_string()], vec!["C".to_string()]]);
        move_card(&mut layout, "A", 1, 0);
        assert_eq!(layout, vec![vec!["B".to_string()], vec!["A".to_string(), "C".to_string()]]);
        move_card(&mut layout, "@log", 1, 99);
        assert_eq!(layout[1].last().map(String::as_str), Some("@log"));
    }

    #[test]
    fn layout_saved_into_profile_keeps_the_rest() {
        let text = include_str!("../../../profiles/bldc-driver.toml");
        let layout = vec![vec!["Right motor".to_string(), "@log".to_string()], vec!["Left motor".to_string(), "Both".to_string()]];
        let out = layout_into_toml(text, &layout, &[1.4, 1.0]).unwrap();
        assert!(out.contains("# SAFETY: the motors WILL spin."), "comments are kept");
        assert_eq!(out.matches("[layout]").count(), 1);
        let p = crate::profile::Profile::parse(&out, "x").unwrap();
        let l = p.layout.unwrap();
        assert_eq!(l.columns, layout);
        assert_eq!(l.widths, vec![1.4, 1.0]);
        // a profile without [layout] gets one added
        let out = layout_into_toml("name = \"x\"
", &layout, &[1.0, 1.0]).unwrap();
        assert!(out.contains("[layout]"));
    }
}
