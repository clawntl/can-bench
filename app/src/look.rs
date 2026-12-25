//! Small controls that tidy-ui does not have, drawn with the colours and sizes of its theme alone.
//! The same file is in CAN Bench, Open Logic and OpenPeriph: change it in all three, or better, move
//! what proves useful into tidy-ui.
#![allow(dead_code)]

use std::ops::RangeInclusive;

use tidy_ui::egui::{self, Color32, Rect, Response, RichText, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use tidy_ui::{Glyph, Theme, size, theme};

/// What a word, a note or a line of a log is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Dim,
    Info,
    Good,
    Warning,
    Error,
}

impl Tone {
    pub fn ink(self, t: &Theme) -> Color32 {
        match self {
            Tone::Plain => t.text,
            Tone::Dim => t.dim,
            Tone::Info => t.accent,
            Tone::Good => t.good,
            Tone::Warning => t.warning,
            Tone::Error => t.error,
        }
    }
}


/// A line of text in the colour of its meaning.
pub fn text(ui: &mut Ui, text: &str, tone: Tone) -> Response {
    let ink = tone.ink(&Theme::of(ui.ctx()));
    ui.label(RichText::new(text).color(ink))
}

/// Small text, such as a detail under a name.
pub fn small(ui: &mut Ui, text: &str, tone: Tone) -> Response {
    let ink = tone.ink(&Theme::of(ui.ctx()));
    ui.label(RichText::new(text).font(theme::regular(size::SMALL)).color(ink))
}

/// Semibold text, such as a name before its values.
pub fn strong(ui: &mut Ui, text: &str) -> Response {
    let t = Theme::of(ui.ctx());
    ui.label(RichText::new(text).font(theme::semibold(size::BODY)).color(t.text))
}

/// Numbers and bytes, which line up below each other.
pub fn mono(ui: &mut Ui, text: &str, tone: Tone) -> Response {
    let ink = tone.ink(&Theme::of(ui.ctx()));
    ui.label(RichText::new(text).monospace().color(ink))
}

/// The heading of a column.
pub fn column(ui: &mut Ui, text: &str) -> Response {
    let t = Theme::of(ui.ctx());
    ui.label(RichText::new(text).font(theme::semibold(size::SMALL)).color(t.dim))
}

/// A choice to tick, for tables and tool rows where a switch with its own line is too much.
pub fn tick(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    tick_box(ui, on, name, true)
}

/// A [`tick`] that may be off limits for now.
pub fn tick_enabled(ui: &mut Ui, enabled: bool, on: &mut bool, name: &str) -> Response {
    ui.add_enabled(enabled, |ui: &mut Ui| tick_box(ui, on, name, true))
}

/// A [`tick`] without its name, for a table whose column says it.
pub fn tick_only(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    tick_box(ui, on, name, false)
}

fn tick_box(ui: &mut Ui, on: &mut bool, name: &str, shown: bool) -> Response {
    const SIDE: f32 = 18.0;
    let t = Theme::of(ui.ctx());
    let galley = (shown && !name.is_empty()).then(|| ui.fonts_mut(|f| f.layout_no_wrap(name.into(), theme::regular(size::BODY), t.text)));
    let width = SIDE + galley.as_ref().map_or(0.0, |g| 7.0 + g.size().x);
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, size::CONTROL), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let place = Rect::from_center_size(pos2(rect.left() + SIDE / 2.0, rect.center().y), vec2(SIDE, SIDE));
    let way = ui.ctx().animate_bool(response.id.with("on"), *on);
    let p = ui.painter();
    p.rect_filled(place, 5.0, t.groove.lerp_to_gamma(t.primary, way));
    if response.hovered() && ui.is_enabled() {
        p.rect_stroke(place, 5.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
        ui.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if *on {
        let at = |x: f32, y: f32| place.min + vec2(x, y);
        p.line(vec![at(4.5, 9.3), at(7.8, 12.6), at(13.6, 5.8)], Stroke::new(1.8, t.on_primary));
    }
    if let Some(g) = galley {
        let y = rect.center().y - g.size().y / 2.0;
        p.galley_with_override_text_color(pos2(place.right() + 7.0, y), g, t.text);
    }
    if response.has_focus() {
        p.rect_stroke(place.expand(2.0), 7.0, Stroke::new(2.0, t.accent), StrokeKind::Outside);
    }
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), *on, name));
    response
}

/// A number to drag and to type, sunk like the kit's fields. Give it a range, a unit and a speed as a
/// [`egui::DragValue`].
pub fn number(ui: &mut Ui, value: egui::DragValue, width: f32) -> Response {
    let t = Theme::of(ui.ctx());
    // No scope: it would not wrap to the next line.
    let before = ui.visuals().widgets.clone();
    let w = &mut ui.visuals_mut().widgets;
    for state in [&mut w.inactive, &mut w.hovered, &mut w.active] {
        state.weak_bg_fill = t.groove;
    }
    let response = ui.add_sized(vec2(width, size::CONTROL), value);
    ui.visuals_mut().widgets = before;
    response
}

/// A slider for a value with a unit, evenly spaced (the kit's is for factors), with the number to type
/// after it. `width` is that of the track.
pub fn linear(ui: &mut Ui, name: &str, value: &mut f64, range: RangeInclusive<f64>, decimals: usize, unit: &str, width: f32) -> Response {
    const KNOB: f32 = 8.0;
    let t = Theme::of(ui.ctx());
    let (low, high) = (*range.start(), *range.end());
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, size::CONTROL), Sense::click_and_drag());
    let line = Rect::from_center_size(rect.center(), vec2(rect.width() - 2.0 * KNOB, 6.0));
    let before = *value;
    let step = 10f64.powi(-(decimals as i32));
    if let Some(p) = response.interact_pointer_pos().filter(|_| response.dragged() || response.clicked()) {
        let part = f64::from(((p.x - line.left()) / line.width()).clamp(0.0, 1.0));
        *value = ((low + part * (high - low)) / step).round() * step;
    }
    if response.has_focus() {
        let by = ui.input(|i| i.num_presses(egui::Key::ArrowRight) as f64 - i.num_presses(egui::Key::ArrowLeft) as f64);
        *value += by * ((high - low) / 100.0).max(step);
    }
    if *value != before {
        *value = value.clamp(low.min(high), high.max(low));
    }
    let part = if high > low { ((*value - low) / (high - low)).clamp(0.0, 1.0) as f32 } else { 0.0 };
    // From zero where the range has one, so that the sign shows.
    let zero = if low < 0.0 && high > 0.0 { (-low / (high - low)) as f32 } else { 0.0 };
    let x = |part: f32| egui::lerp(line.left()..=line.right(), part);
    let long = line.expand2(vec2(KNOB, 0.0));
    let from = if zero > 0.0 { x(zero) } else { long.left() };
    let done = Rect::from_x_y_ranges(from.min(x(part))..=from.max(x(part)), line.y_range());
    let p = ui.painter();
    p.rect_filled(long, 3.0, t.groove);
    p.rect_filled(done, 3.0, t.accent);
    let at = pos2(x(part), line.center().y);
    let around = Rect::from_center_size(at, vec2(2.0 * KNOB, 2.0 * KNOB));
    if ui.is_enabled() {
        p.add(t.plate_shadow().as_shape(around, KNOB));
    }
    p.circle_filled(at, KNOB, if ui.is_enabled() { t.handle } else { t.handle.lerp_to_gamma(t.background, 0.55) });
    if response.has_focus() {
        p.circle_stroke(at, KNOB + 3.0, Stroke::new(2.0, t.accent));
    }
    if response.hovered() && ui.is_enabled() {
        ui.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let read = *value;
    response.widget_info(|| WidgetInfo::slider(ui.is_enabled(), read, name));
    let suffix = if unit.is_empty() { String::new() } else { format!(" {unit}") };
    let mut typed = *value;
    let drag = egui::DragValue::new(&mut typed).range(range).speed((high - low).abs() / 400.0).fixed_decimals(decimals).suffix(suffix);
    if number(ui, drag, 78.0).changed() {
        *value = typed;
    }
    if *value != before {
        response.mark_changed();
    }
    response
}

/// A field for hex digits, codes and other text whose places matter.
pub fn code_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let t = Theme::of(ui.ctx());
    let edit = egui::TextEdit::singleline(text)
        .font(egui::TextStyle::Monospace)
        .hint_text(RichText::new(hint).font(theme::regular(size::BODY)).color(t.dim.gamma_multiply(0.7)))
        .margin(egui::Margin::symmetric(8, 5))
        .min_size(vec2(width, size::CONTROL))
        .align(egui::Align2::LEFT_CENTER)
        .desired_width(width - 16.0);
    ui.add(edit)
}

/// Goes to the next line of a row that wraps unless there is room for `width`, so that a name stays
/// with its control.
pub fn keep_together(ui: &mut Ui, width: f32) {
    if ui.layout().main_wrap() && ui.available_size_before_wrap().x < width {
        ui.end_row();
        ui.set_row_height(size::CONTROL);
    }
}

/// How wide the kit makes a button with this text.
pub fn button_width(ui: &Ui, text: &str) -> f32 {
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(text.into(), theme::semibold(size::BODY), Color32::PLACEHOLDER));
    galley.size().x + 30.0
}

/// A picture to press, with its name under the pointer.
pub fn tool(ui: &mut Ui, icon: Glyph, name: &str) -> Response {
    tidy_ui::icon_toggle(ui, icon, name, &mut false)
}

/// Pictures this file draws, for [`mark`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Close,
    Down,
    Right,
    Up,
    /// Two columns of dots, to drag something by.
    Grip,
}

/// A small picture to press or to drag, with its name under the pointer.
pub fn mark(ui: &mut Ui, mark: Mark, name: &str) -> Response {
    let sense = if mark == Mark::Grip { Sense::drag() } else { Sense::click() };
    let (rect, response) = ui.allocate_exact_size(vec2(22.0, 22.0), sense);
    draw_mark(ui, rect, mark, &response);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    response.on_hover_text(name)
}

fn draw_mark(ui: &Ui, rect: Rect, mark: Mark, response: &Response) {
    let t = Theme::of(ui.ctx());
    let on = (response.hovered() || response.has_focus()) && ui.is_enabled();
    if on {
        ui.painter().rect_filled(rect, size::RADIUS, t.control.gamma_multiply(0.5));
        ui.set_cursor_icon(if mark == Mark::Grip { egui::CursorIcon::Grab } else { egui::CursorIcon::PointingHand });
    }
    let ink = if on { t.text } else { t.dim };
    let line = Stroke::new(1.6, ink);
    let c = rect.center();
    let p = ui.painter();
    match mark {
        Mark::Close => {
            for d in [vec2(3.8, 3.8), vec2(3.8, -3.8)] {
                p.line_segment([c - d, c + d], line);
            }
        }
        Mark::Down => _ = p.line(vec![c + vec2(-4.0, -2.0), c + vec2(0.0, 2.0), c + vec2(4.0, -2.0)], line),
        Mark::Up => _ = p.line(vec![c + vec2(-4.0, 2.0), c + vec2(0.0, -2.0), c + vec2(4.0, 2.0)], line),
        Mark::Right => _ = p.line(vec![c + vec2(-2.0, -4.0), c + vec2(2.0, 0.0), c + vec2(-2.0, 4.0)], line),
        Mark::Grip => {
            for x in [-2.5, 2.5] {
                for y in [-5.0, 0.0, 5.0] {
                    p.circle_filled(c + vec2(x, y), 1.4, ink);
                }
            }
        }
    }
}

/// A button for what cannot be taken back or moves something.
pub fn danger(ui: &mut Ui, enabled: bool, text: &str) -> Response {
    let t = Theme::of(ui.ctx());
    let ink = readable(&t, t.error);
    let text = RichText::new(text).font(theme::semibold(size::BODY)).color(ink);
    ui.add_enabled(enabled, egui::Button::new(text).fill(t.error).min_size(vec2(0.0, size::CONTROL)))
}

/// The one of the theme's inks that reads best on `fill`.
pub fn readable(t: &Theme, fill: Color32) -> Color32 {
    let inks = [t.text, t.on_primary, t.groove, Theme::DARK.groove];
    let best = |a: &Color32, b: &Color32| theme::contrast(*a, fill).total_cmp(&theme::contrast(*b, fill));
    inks.into_iter().max_by(best).unwrap_or(t.text)
}

/// A word on a coloured plate, never broken over lines.
pub fn tag(ui: &mut Ui, text: &str, fill: Color32) -> Response {
    let ink = readable(&Theme::of(ui.ctx()), fill);
    tag_in(ui, text, fill, ink)
}

fn tag_in(ui: &mut Ui, text: &str, fill: Color32, ink: Color32) -> Response {
    let margin = vec2(8.0, 2.0);
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(text.into(), theme::semibold(size::SMALL + 0.5), ink));
    let (rect, response) = ui.allocate_exact_size(galley.size() + 2.0 * margin, Sense::hover());
    ui.painter().rect_filled(rect, 5.0, fill);
    ui.painter().galley(rect.min + margin, galley, ink);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    response
}

/// A word that says how something is.
pub fn chip(ui: &mut Ui, text: &str, tone: Tone) -> Response {
    let t = Theme::of(ui.ctx());
    let (fill, ink) = tinted(&t, tone);
    tag_in(ui, text, fill, ink)
}

fn tinted(t: &Theme, tone: Tone) -> (Color32, Color32) {
    match tone {
        Tone::Plain | Tone::Dim => (t.groove, t.dim),
        Tone::Info => (t.selected, t.selected_text),
        _ => {
            let ink = tone.ink(t);
            (t.background.lerp_to_gamma(ink, if t.dark { 0.16 } else { 0.1 }), ink)
        }
    }
}

/// A note as wide as the page, about something to know or to do.
pub fn banner(ui: &mut Ui, text: &str, tone: Tone) {
    let t = Theme::of(ui.ctx());
    let (fill, ink) = tinted(&t, tone);
    egui::Frame::NONE.fill(fill).corner_radius(size::RADIUS).inner_margin(egui::Margin::symmetric(12, 7)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(text).color(ink)).wrap());
    });
}

/// A line of a table with controls or pictures in it. A click anywhere on it chooses it.
pub fn table_row<R>(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, height: f32, selected: bool, add: impl FnOnce(&mut Ui) -> R) -> (Response, R) {
    let t = Theme::of(ui.ctx());
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), height));
    let response = ui.interact(rect, ui.scope_id().with(("tidy-table-row", &id)), Sense::click());
    if selected {
        ui.painter().add(t.plate_shadow().as_shape(rect, size::RADIUS));
        ui.painter().rect_filled(rect, size::RADIUS, t.plate);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, size::RADIUS, t.plate.gamma_multiply(0.45));
        ui.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let inner = rect.shrink2(vec2(10.0, 0.0));
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("tidy-table-cells", &id)).max_rect(inner).layout(layout));
    child.shrink_clip_rect(rect);
    let out = add(&mut child);
    (response, out)
}

/// One cell of a [`table_row`], cut off at its width.
pub fn cell(ui: &mut Ui, width: f32, text: &str, tone: Tone) -> Response {
    let ink = tone.ink(&Theme::of(ui.ctx()));
    let (rect, response) = ui.allocate_exact_size(vec2(width, ui.available_height()), Sense::hover());
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), theme::regular(size::BODY), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let y = rect.center().y - galley.size().y / 2.0;
    ui.painter().galley(pos2(rect.left(), y), galley, ink);
    response
}

/// A window inside the window, which leaves the rest usable: for more than one at a time, and for
/// questions during which something may have to be stopped. Like the kit's dialogs otherwise.
pub fn floating(ctx: &egui::Context) -> egui::Frame {
    let t = Theme::of(ctx);
    // What is under it has text and numbers of its own.
    Theme { see_through: 0.0, ..t }.glass_frame().inner_margin(egui::Margin::same(16))
}

/// The title of a [`floating`] window, with its button to close it. True if that was pressed.
pub fn floating_title(ui: &mut Ui, title: &str) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        tidy_ui::title(ui, title);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| close = mark(ui, Mark::Close, "Close").clicked());
    });
    close
}

/// Everything that is left of the page, sunk: for a trace or a log.
pub fn well<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let t = Theme::of(ui.ctx());
    let margin = egui::Margin::symmetric(10, 8);
    egui::Frame::NONE
        .fill(t.groove)
        .corner_radius(size::GROOVE_RADIUS)
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            add(ui)
        })
        .inner
}

/// Like [`mono`], in a colour of the app's own meaning (made from the theme's), and semibold where it
/// is a heading in a log.
pub fn mono_in(ui: &mut Ui, text: &str, ink: Color32, heading: bool) -> Response {
    let text = RichText::new(text).monospace().color(ink);
    ui.add(egui::Label::new(if heading { text.underline() } else { text }).extend())
}

/// A choice from a list that may be long: like the kit's dropdown, and it scrolls. True if it changed.
pub fn long_choice<T: PartialEq + Clone>(ui: &mut Ui, name: &str, value: &mut T, options: &[tidy_ui::Choice<T>], width: f32) -> bool {
    let shown = options.iter().find(|o| o.value == *value).map_or("", |o| o.name);
    let mut chosen = None;
    tidy_ui::picker(ui, name, shown, None, width, |ui| {
        egui::ScrollArea::vertical().max_height(9.5 * size::ROW).show(ui, |ui| {
            for o in options {
                let selected = o.value == *value;
                let row = tidy_ui::Row { name: o.name, icon: o.icon, note: o.note, selected, ..Default::default() };
                if ui.add_enabled_ui(o.enabled, |ui| tidy_ui::list_row(ui, row)).inner.clicked() {
                    chosen = Some(o.value.clone());
                }
            }
        });
        chosen.is_some()
    });
    match chosen.filter(|c| c != value) {
        Some(new) => {
            *value = new;
            true
        }
        None => false,
    }
}

/// How [`words`] look, for text whose look the user's own files choose.
#[derive(Debug, Clone, Copy)]
pub struct Words {
    pub size: f32,
    pub strong: bool,
    pub mono: bool,
    pub ink: Color32,
}

impl Words {
    pub fn new(t: &Theme) -> Self {
        Self { size: size::BODY, strong: false, mono: false, ink: t.text }
    }
}

/// Text in a size, weight and colour of the caller's choice.
pub fn words(ui: &mut Ui, text: &str, look: Words) -> Response {
    let font = match (look.mono, look.strong) {
        (true, _) => egui::FontId::monospace(look.size),
        (false, true) => theme::semibold(look.size),
        (false, false) => theme::regular(look.size),
    };
    ui.label(RichText::new(text).font(font).color(look.ink))
}

/// A line of a log, cut off with \u{2026} where there is no more room.
pub fn log_line(ui: &mut Ui, text: &str, ink: Color32) -> Response {
    let text = RichText::new(text).monospace().color(ink);
    ui.add(egui::Label::new(text).truncate().sense(Sense::click()))
}

/// What is being dragged, next to the pointer, and the line where it would land.
pub fn dragged(ui: &Ui, name: &str, at: egui::Pos2, line: egui::Rangef, y: f32) {
    let t = Theme::of(ui.ctx());
    let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("tidy-dragged")));
    p.hline(line, y, Stroke::new(3.0, t.accent));
    let galley = p.layout_no_wrap(name.into(), theme::semibold(size::BODY), t.on_primary);
    let plate = Rect::from_min_size(at + vec2(12.0, 4.0), galley.size() + vec2(20.0, 12.0));
    p.add(t.plate_shadow().as_shape(plate, size::RADIUS));
    p.rect_filled(plate, size::RADIUS, t.primary);
    p.galley(plate.min + vec2(10.0, 6.0), galley, t.on_primary);
    ui.set_cursor_icon(egui::CursorIcon::Grabbing);
}
