//! Device page: the widgets that lay out others (settings, tabs, sections, details) and the strip of
//! values. What is in them comes from the profile, like everything on that page.

use super::dash::{arg_input, Act, Wc};
use super::devtab::Confirm;
use super::App;
use crate::look::{self, Tone};
use crate::profile::{Arg, Profile, TabDef, ValueDef, WidgetDef};
use eframe::egui::{self, Color32, Ui};
use std::time::Duration;
use tidy_ui::{Button, Glyph, Theme};

/// Seconds that the small curve of a value shows.
const TREND: f64 = 10.0;

/// The picture of a button, by its name in a profile (`profile::ICONS`).
pub(super) fn glyph(name: &str) -> Glyph {
    match name {
        "gear" => Glyph::Gear,
        "download" => Glyph::Download,
        "folder" => Glyph::Folder,
        "play" => Glyph::Play,
        "reset" => Glyph::Reset,
        "plus" => Glyph::Plus,
        "power" => Glyph::Power,
        "sliders" => Glyph::Sliders,
        "swap" => Glyph::Swap,
        "window" => Glyph::Window,
        _ => Glyph::Grid,
    }
}

/// The two are the same to as many places as the input shows.
fn same(a: &Arg, x: f64, y: f64) -> bool {
    let step = 10f64.powi(-(a.decimals.unwrap_or(3) as i32));
    (x - y).abs() < step * 0.51
}

/// A line of a `setting`.
pub(super) struct SettingLine<'a> {
    pub label: &'a str,
    pub hint: Option<&'a str>,
    pub command: Option<&'a str>,
    pub sequence: Option<&'a str>,
    pub apply: Option<&'a str>,
    pub text: Option<&'a str>,
    pub widgets: &'a [WidgetDef],
}

impl App {
    /// Widgets below each other, with a line between settings.
    pub(super) fn widgets_ui(&mut self, ui: &mut Ui, widgets: &[WidgetDef], wc: &Wc, acts: &mut Vec<Act>) {
        let mut after_setting = false;
        for w in widgets {
            let setting = matches!(w, WidgetDef::Setting { .. });
            if setting && after_setting {
                tidy_ui::rule(ui);
            }
            self.widget_ui(ui, w, wc, acts);
            after_setting = setting;
        }
    }

    pub(super) fn tabs_ui(&mut self, ui: &mut Ui, tabs: &[TabDef], wc: &Wc, acts: &mut Vec<Act>) {
        let key = format!("{}/{}", wc.card, tabs[0].title);
        let mut chosen = self.dev.tabs.get(&key).copied().unwrap_or(0).min(tabs.len() - 1);
        let names: Vec<(usize, &str)> = tabs.iter().enumerate().map(|(i, t)| (i, t.title.as_str())).collect();
        tidy_ui::tabs(ui, &mut chosen, &names);
        self.dev.tabs.insert(key, chosen);
        tidy_ui::appear(ui, "tab", chosen, |ui| self.widgets_ui(ui, &tabs[chosen].widgets, wc, acts));
    }

    pub(super) fn section_ui(&mut self, ui: &mut Ui, title: &str, widgets: &[WidgetDef], wc: &Wc, acts: &mut Vec<Act>) {
        ui.add_space(8.0);
        tidy_ui::title(ui, title);
        self.widgets_ui(ui, widgets, wc, acts);
    }

    pub(super) fn details_ui(&mut self, ui: &mut Ui, title: &str, open: bool, widgets: &[WidgetDef], wc: &Wc, acts: &mut Vec<Act>) {
        let key = format!("{}/{title}", wc.card);
        let shown = open != self.dev.collapsed.contains(&key);
        if look::fold(ui, title, shown).clicked() && !self.dev.collapsed.remove(&key) {
            self.dev.collapsed.insert(key);
        }
        if shown {
            tidy_ui::appear(ui, title, 0u8, |ui| self.widgets_ui(ui, widgets, wc, acts));
        }
    }

    /// The inputs of a command or sequence: which it is, and what it needs.
    fn inputs_of<'a>(p: &'a Profile, command: Option<&str>, sequence: Option<&str>) -> Option<(bool, usize, &'a [Arg])> {
        if let Some(c) = command {
            return p.commands.iter().position(|x| x.name == c).map(|i| (false, i, p.commands[i].args.as_slice()));
        }
        let i = p.sequences.iter().position(|x| Some(x.name.as_str()) == sequence)?;
        Some((true, i, p.sequences[i].args.as_slice()))
    }

    /// What the device has for an input, if that has been read.
    fn on_device(&self, a: &Arg, node: i64) -> Option<f64> {
        let x = self.sig_text(a.from.as_ref()?, node)?.3.filter(|x| x.is_finite())?;
        Some(a.choices.iter().map(|c| c.0).find(|c| (c - x).abs() < 1e-6).unwrap_or(x))
    }

    /// One setting: its button is there only when there is something to set.
    pub(super) fn setting_ui(&mut self, ui: &mut Ui, s: SettingLine, wc: &Wc, acts: &mut Vec<Act>) {
        let Some(p) = self.dev.profile.clone() else { return };
        let inputs = Self::inputs_of(&p, s.command, s.sequence);
        if let Some((seq, i, args)) = inputs {
            self.follow_device(seq, i, args, wc.node);
        }
        let mut hint = s.hint.and_then(|h| self.fill(h, wc.node, None)).unwrap_or_default();
        let args = inputs.map_or(&[][..], |i| i.2);
        let device: Vec<Option<f64>> = args.iter().map(|a| self.on_device(a, wc.node)).collect();
        let values: Vec<f64> = match inputs {
            Some((true, i, _)) => self.dev.seq_args[i].clone(),
            Some((false, i, _)) => self.dev.args[i].clone(),
            None => Vec::new(),
        };
        let changed = args.iter().zip(&device).zip(&values).any(|((a, d), v)| d.is_some_and(|d| !same(a, d, *v)));
        // nothing to compare with: it can always be sent
        let unknown = inputs.is_some() && device.iter().all(Option::is_none);
        if changed {
            let now: Vec<String> = args.iter().zip(&device).filter_map(|(a, d)| d.map(|d| with_unit(a, d))).collect();
            hint = format!("Now {}. {hint}", now.join(", "));
        }
        let mut set = false;
        tidy_ui::row(ui, s.label, hint.trim(), |ui| {
            // from the right end to the left
            for w in s.widgets.iter().rev() {
                self.widget_ui(ui, w, wc, acts);
            }
            if let Some(t) = s.text {
                let value = self.fill(t, wc.node, Some(u64::MAX));
                look::text(ui, value.as_deref().unwrap_or("\u{2013}"), if value.is_some() { Tone::Plain } else { Tone::Dim });
            }
            let Some((seq, i, args)) = inputs else { return };
            for (ai, a) in args.iter().enumerate().rev() {
                let v = if seq { &mut self.dev.seq_args[i][ai] } else { &mut self.dev.args[i][ai] };
                arg_input(ui, v, a, false, 108.0);
                if args.len() > 1 {
                    look::text(ui, &a.label, Tone::Dim);
                }
            }
            if changed || unknown {
                let kind = if changed { Button::Primary } else { Button::Normal };
                let free = !seq || self.dev.running.is_none();
                set = tidy_ui::button_enabled(ui, self.is_open && free, s.apply.unwrap_or("Set"), kind).clicked();
            }
        });
        let Some((seq, i, _)) = inputs.filter(|_| set) else { return };
        if seq {
            acts.push(Act::Sequence(i, wc.node, wc.owner.clone()));
        } else if p.commands[i].confirm {
            self.dev.confirm = Some(Confirm::Command(i, wc.node));
        } else {
            acts.push(Act::Command(i, wc.node));
        }
    }

    /// Values next to each other in one groove, each below its name.
    pub(super) fn values_ui(&mut self, ui: &mut Ui, items: &[ValueDef], wc: &Wc) {
        let t = Theme::of(ui.ctx());
        let now = self.dev.plot_now(self.is_open);
        let shown: Vec<look::Tile> = items
            .iter()
            .map(|i| {
                let stale = i.stale_ms.unwrap_or(u64::MAX);
                let (text, alarm) = match (&i.signal, &i.text) {
                    (Some(s), _) => match self.sig_text(s, wc.node) {
                        Some((t, alarm, age, _)) if age <= Duration::from_millis(stale) => (Some(t), alarm),
                        _ => (None, false),
                    },
                    (_, Some(t)) => (self.fill(t, wc.node, Some(stale)), false),
                    _ => (None, false),
                };
                let trend = i.signal.as_ref().filter(|_| i.trend).map(|s| self.recent(s, wc.node, now));
                let ink: Color32 = wc.color.unwrap_or(t.dim);
                look::Tile { name: i.label.clone(), text: text.unwrap_or_else(|| "\u{2013}".into()), alarm, trend, ink }
            })
            .collect();
        look::tiles(ui, &shown);
    }

    /// (part of the time shown, value) of the last seconds.
    fn recent(&self, key: &str, node: i64, now: f64) -> Vec<(f32, f64)> {
        let signals = &self.dev.signals;
        let Some(s) = signals.get(&(Some(node), key.to_string())).or_else(|| signals.get(&(None, key.to_string()))) else { return Vec::new() };
        s.hist.iter().filter(|p| p[0] >= now - TREND).map(|p| ((1.0 - (now - p[0]) / TREND) as f32, p[1])).collect()
    }
}

fn with_unit(a: &Arg, v: f64) -> String {
    let text = match a.decimals {
        Some(n) if a.choices.is_empty() => format!("{v:.n$}"),
        _ if a.choices.is_empty() => format!("{}", (v * 1000.0).round() / 1000.0),
        _ => a.value_text(v),
    };
    if a.unit.is_empty() {
        text
    } else {
        format!("{text} {}", a.unit)
    }
}

/// For a popup: as high as it stays while its tabs are changed.
pub(super) fn has_tabs(widgets: &[WidgetDef]) -> bool {
    widgets.iter().any(|w| matches!(w, WidgetDef::Tabs { .. }))
}

/// About how wide widgets are next to each other.
pub(super) fn width_of(widgets: &[WidgetDef]) -> f32 {
    let one = |w: &WidgetDef| match w {
        WidgetDef::Button { icon: Some(_), .. } => 30.0,
        WidgetDef::Button { label, command, sequence, open, .. } => {
            let name = label.as_ref().or(command.as_ref()).or(sequence.as_ref()).or(open.as_ref());
            30.0 + 7.5 * name.map_or(8, |n| n.chars().count()) as f32
        }
        _ => 90.0,
    };
    widgets.iter().map(|w| one(w) + 8.0).sum()
}

/// Next to each other from the right end, for the head of a card and the foot of a popup.
pub(super) fn from_right(app: &mut App, ui: &mut Ui, widgets: &[WidgetDef], wc: &Wc, acts: &mut Vec<Act>) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        for w in widgets.iter().rev() {
            app.widget_ui(ui, w, wc, acts);
        }
    });
}
