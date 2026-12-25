//! Small controls that tidy-ui does not have, drawn with the colours and sizes of its theme alone.
//! The same file is in CAN Bench, Open Logic and OpenPeriph: change it in all three, or better, move
//! what proves useful into tidy-ui.
#![allow(dead_code)]

use std::ops::RangeInclusive;

use tidy_ui::egui::{self, pos2, vec2, Color32, Rect, Response, RichText, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo};
use tidy_ui::{size, theme, Glyph, Theme};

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
    // to be seen in a groove too
    p.rect_stroke(place, 5.0, Stroke::new(1.0, t.dim.gamma_multiply(0.55 * (1.0 - way))), StrokeKind::Inside);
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
    Plus,
    Minus,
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
        Mark::Plus | Mark::Minus => {
            p.line_segment([c - vec2(4.5, 0.0), c + vec2(4.5, 0.0)], line);
            if mark == Mark::Plus {
                p.line_segment([c - vec2(0.0, 4.5), c + vec2(0.0, 4.5)], line);
            }
        }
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
        Tone::Plain => (t.groove, t.text),
        Tone::Dim => (t.groove, t.dim),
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

/// A raised button that opens a list of things to do and to switch, for what is needed now and then.
/// `add` says true to close it.
pub fn menu(ui: &mut Ui, name: &str, width: f32, add: impl FnOnce(&mut Ui) -> bool) -> Response {
    let t = Theme::of(ui.ctx());
    // with room for the arrow that says it opens
    let button = tidy_ui::button(ui, &format!("{name}     "), tidy_ui::Button::Normal);
    let at = pos2(button.rect.right() - 18.0, button.rect.center().y + 0.5);
    let arrow = vec![at + vec2(-4.0, -2.0), at + vec2(0.0, 2.0), at + vec2(4.0, -2.0)];
    ui.painter().line(arrow, Stroke::new(1.4, t.dim));
    let popup = egui::Popup::menu(&button)
        .frame(menu_frame(ui.ctx()))
        .gap(4.0)
        .align(egui::RectAlign::BOTTOM_END)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(width);
    let close = popup.show(|ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 1.0;
        add(ui)
    });
    if close.is_some_and(|c| c.inner) {
        egui::Popup::close_id(ui.ctx(), egui::Popup::default_response_id(&button));
    }
    button
}

/// The frame of a [`menu`]: almost nothing shows through, for text over text.
pub fn menu_frame(ctx: &egui::Context) -> egui::Frame {
    let t = Theme::of(ctx);
    Theme { see_through: 0.15 * t.see_through, ..t }.glass_frame().corner_radius(size::GROOVE_RADIUS).inner_margin(egui::Margin::same(size::GROOVE_MARGIN))
}

/// One thing to do in a [`menu`].
pub fn menu_item(ui: &mut Ui, enabled: bool, name: &str) -> bool {
    let row = tidy_ui::Row { name, ..Default::default() };
    ui.add_enabled_ui(enabled, |ui| tidy_ui::list_row(ui, row)).inner.clicked()
}

/// One thing to switch in a [`menu`].
pub fn menu_switch(ui: &mut Ui, name: &str, on: &mut bool) -> Response {
    let out = ui.allocate_ui_with_layout(vec2(ui.available_width(), size::ROW), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.add_space(8.0);
        let switch = tidy_ui::switch(ui, name, on);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add_space(10.0);
            text(ui, name, Tone::Plain);
        });
        switch
    });
    out.inner
}

/// A [`banner`] with the button that puts it right. True if it was pressed.
pub fn banner_with(ui: &mut Ui, text: &str, tone: Tone, button: &str) -> bool {
    let t = Theme::of(ui.ctx());
    let (fill, ink) = tinted(&t, tone);
    let frame = egui::Frame::NONE.fill(fill).corner_radius(size::RADIUS).inner_margin(egui::Margin::symmetric(12, 5));
    let shown = frame.show(ui, |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let pressed = tidy_ui::button(ui, button, tidy_ui::Button::Normal).clicked();
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(text).color(ink)).wrap());
            });
            pressed
        })
        .inner
    });
    ui.add_space(6.0);
    shown.inner
}

/// What something is doing now: its word, with a dot in the colour that goes with it.
pub fn state(ui: &mut Ui, name: &str, ink: Color32) -> Response {
    let t = Theme::of(ui.ctx());
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(name.into(), theme::semibold(size::BODY), t.text));
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 34.0, 24.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, size::RADIUS, t.groove);
    p.circle_filled(pos2(rect.left() + 13.0, rect.center().y), 4.0, ink);
    p.galley(pos2(rect.left() + 24.0, rect.center().y - galley.size().y / 2.0), galley, t.text);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, name));
    response
}

/// Words in a colour of the user's own, for a label.
pub fn inked(text: &str, ink: Color32) -> RichText {
    RichText::new(text).color(ink)
}

/// A dot in a colour of the user's own, which ties a card to its line in a plot.
pub fn dot(ui: &mut Ui, ink: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(12.0, 22.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.0, ink);
}

/// Which way a line of a [`log_row`] went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    In,
    Out,
}

/// A line of a trace: columns that stay below each other, so that the eye can run down one of them.
#[derive(Debug, Clone, Copy)]
pub struct LogRow<'a> {
    pub time: &'a str,
    pub way: Option<Way>,
    /// It has arrived: a check mark.
    pub done: bool,
    pub id: &'a str,
    pub data: &'a str,
    /// What it means. Without an `id` it is all there is, and has the line's `tone`.
    pub words: &'a str,
    pub tone: Tone,
}

/// Paints one line of a trace. The pointer over it marks it.
pub fn log_row(ui: &mut Ui, height: f32, row: LogRow) -> Response {
    const WAY: f32 = 108.0;
    const DONE: f32 = 124.0;
    const ID: f32 = 146.0;
    const DATA: f32 = 224.0;
    const WORDS: f32 = 446.0;
    let t = Theme::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let p = ui.painter();
    if response.hovered() || response.context_menu_opened() {
        p.rect_filled(rect, 4.0, t.plate.gamma_multiply(0.55));
    }
    let mono = egui::FontId::monospace(size::BODY - 0.5);
    let y = rect.center().y;
    // Returns where it ends.
    let put = |x: f32, text: &str, font: egui::FontId, ink: Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - x - 4.0).max(0.0));
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        let end = x + galley.size().x;
        p.galley(pos2(rect.left() + x, y - galley.size().y / 2.0), galley, ink);
        end
    };
    put(4.0, row.time, mono.clone(), t.dim);
    let at = |x: f32, dy: f32| pos2(rect.left() + x, y + dy);
    if let Some(way) = row.way {
        // Down for what comes in, up for what goes out.
        let (s, ink) = if way == Way::In { (1.0, t.dim) } else { (-1.0, t.text) };
        let line = Stroke::new(1.5, ink);
        p.line_segment([at(WAY + 5.0, -4.5 * s), at(WAY + 5.0, 4.5 * s)], line);
        p.line(vec![at(WAY + 1.5, 1.0 * s), at(WAY + 5.0, 4.5 * s), at(WAY + 8.5, 1.0 * s)], line);
    }
    if row.done {
        p.line(vec![at(DONE, 0.5), at(DONE + 3.0, 3.5), at(DONE + 8.5, -3.5)], Stroke::new(1.5, t.dim));
    }
    let words = theme::regular(size::BODY);
    if row.id.is_empty() {
        if matches!(row.tone, Tone::Warning | Tone::Error) {
            p.circle_filled(at(WAY + 5.0, 0.0), 4.0, row.tone.ink(&t));
        }
        put(ID, row.words, words, row.tone.ink(&t));
    } else {
        put(ID, row.id, mono.clone(), t.text);
        // What the frame means comes first, if it is known. Without room for both it comes alone.
        if row.words.is_empty() {
            put(DATA, row.data, mono, t.text);
        } else if rect.width() < 640.0 {
            put(DATA, row.words, words, t.text);
        } else {
            let end = put(DATA, row.data, mono, t.dim);
            put(WORDS.max(end + 16.0), row.words, words, t.text);
        }
    }
    response
}

/// A thing in a [`tidy_ui::groove`] that repeats or runs: a tick to start it, its name, a line about it, and
/// a number at the right. Gives the whole line, to choose it, and whether the tick changed.
pub fn running_row(ui: &mut Ui, id: usize, on: &mut bool, name: &str, detail: &str, detail_tone: Tone, note: (&str, &str), selected: bool) -> (Response, bool) {
    table_row(ui, id, 46.0, selected, |ui| {
        let changed = tick_only(ui, on, name).changed();
        two_lines(ui, name, detail, detail_tone, note, selected);
        changed
    })
}

/// A name with a line about it below, and a word at the right of each. Fills the rest of a [`table_row`].
pub fn two_lines(ui: &mut Ui, name: &str, detail: &str, detail_tone: Tone, note: (&str, &str), selected: bool) {
    let t = Theme::of(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
    let line = |x: f32, right: bool, y: f32, text: &str, font: egui::FontId, ink: Color32, room: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
        let g = ui.fonts_mut(|f| f.layout_job(job));
        let left = if right { x - g.size().x } else { x };
        let width = g.size().x;
        ui.painter().galley(pos2(left, y - g.size().y / 2.0), g, ink);
        width
    };
    let (top, low) = (rect.center().y - 8.0, rect.center().y + 9.0);
    let (small, body) = (theme::regular(size::SMALL), theme::regular(size::BODY));
    let taken = line(rect.right(), true, top, note.0, small.clone(), t.dim, 90.0);
    line(rect.left(), false, top, name, body, if selected { t.accent } else { t.text }, rect.width() - taken - 8.0);
    let taken = line(rect.right(), true, low, note.1, small.clone(), t.dim, 90.0);
    line(rect.left(), false, low, detail, small, detail_tone.ink(&t), rect.width() - taken - 8.0);
}

/// A number to read from afar: large, with its unit small after it.
pub fn reading(ui: &mut Ui, text: &str, ink: Color32) -> Response {
    let t = Theme::of(ui.ctx());
    let (number, unit) = text.split_once(' ').unwrap_or((text, ""));
    let mut job = egui::text::LayoutJob::default();
    let format = |font, color| egui::TextFormat { font_id: font, color, valign: egui::Align::BOTTOM, ..Default::default() };
    job.append(number, 0.0, format(theme::semibold(26.0), ink));
    job.append(unit, 6.0, format(theme::regular(size::TITLE), t.dim));
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    // What follows does not move with every digit.
    let width = (galley.size().x / 28.0).ceil() * 28.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    ui.painter().galley(pos2(rect.left(), rect.center().y - galley.size().y / 2.0), galley, ink);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    response
}

/// One value of [`tiles`].
pub struct Tile {
    pub name: String,
    pub text: String,
    pub alarm: bool,
    /// A small curve: (0 to 1 across it, value).
    pub trend: Option<Vec<(f32, f64)>>,
    pub ink: Color32,
}

/// Values side by side in one groove, each below its name. As many in a line as fit.
pub fn tiles(ui: &mut Ui, tiles: &[Tile]) {
    const LEAST: f32 = 86.0;
    let t = Theme::of(ui.ctx());
    let curves = tiles.iter().any(|t| t.trend.is_some());
    let height = if curves { 74.0 } else { 50.0 };
    let room = ui.available_width();
    let fit = ((room / LEAST) as usize).clamp(1, tiles.len().max(1));
    // Lines of about the same length, not one with a single value left over.
    let columns = tiles.len().div_ceil(tiles.len().div_ceil(fit).max(1)).max(1);
    for line in tiles.chunks(columns) {
        let (rect, _) = ui.allocate_exact_size(vec2(room, height), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, size::GROOVE_RADIUS, t.groove);
        let width = rect.width() / columns as f32;
        for (i, tile) in line.iter().enumerate() {
            let place = Rect::from_min_size(rect.min + vec2(width * i as f32, 0.0), vec2(width, height));
            let inside = place.shrink2(vec2(if width < 110.0 { 8.0 } else { 11.0 }, 7.0));
            let put = |y: f32, text: &str, font: egui::FontId, ink: Color32| {
                let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, ink);
                job.wrap = egui::text::TextWrapping::truncate_at_width(inside.width());
                let galley = ui.fonts_mut(|f| f.layout_job(job));
                p.galley(pos2(inside.left(), y), galley, ink);
            };
            put(inside.top(), &tile.name, theme::regular(size::SMALL), t.dim);
            put(inside.top() + 16.0, &tile.text, theme::semibold(size::TITLE), if tile.alarm { t.error } else { t.text });
            if i > 0 {
                p.vline(place.left(), rect.shrink2(vec2(0.0, 10.0)).y_range(), Stroke::new(1.0, t.rule));
            }
            if let Some(points) = tile.trend.as_ref().filter(|p| p.len() > 1) {
                let area = Rect::from_min_max(pos2(inside.left(), inside.bottom() - 20.0), inside.max);
                let (low, high) = points.iter().fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p.1), h.max(p.1)));
                // A value that hardly changes is a calm line, not its noise.
                let span = (high - low).max(high.abs().max(low.abs()) * 0.25).max(1e-6);
                let middle = (high + low) / 2.0;
                let at = |p: &(f32, f64)| pos2(egui::lerp(area.x_range(), p.0.clamp(0.0, 1.0)), area.center().y - ((p.1 - middle) / span) as f32 * area.height());
                p.line(points.iter().map(at).collect(), Stroke::new(1.5, tile.ink));
            }
            let name = format!("{}: {}", tile.name, tile.text);
            let read = ui.interact(place, ui.scope_id().with(("tile", rect.top() as i32, i)), Sense::hover());
            read.widget_info(|| WidgetInfo::labeled(Role::Label, true, &name));
        }
    }
}

/// A title that shows or hides what follows.
pub fn fold(ui: &mut Ui, title: &str, open: bool) -> Response {
    let t = Theme::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    let ink = if response.hovered() { t.text } else { t.dim };
    let p = ui.painter();
    let at = pos2(rect.left() + 6.0, rect.center().y);
    let arrow = if open { [vec2(-4.0, -2.0), vec2(0.0, 2.0), vec2(4.0, -2.0)] } else { [vec2(-2.0, -4.0), vec2(2.0, 0.0), vec2(-2.0, 4.0)] };
    p.line(arrow.iter().map(|d| at + *d).collect(), Stroke::new(1.4, ink));
    p.text(pos2(rect.left() + 18.0, rect.center().y), egui::Align2::LEFT_CENTER, title, theme::regular(size::BODY), ink);
    if response.has_focus() {
        p.rect_stroke(rect, 6.0, Stroke::new(2.0, t.accent), StrokeKind::Inside);
    }
    if response.hovered() {
        ui.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, open, title));
    response
}

/// The name of a line in a plot, with its colour and latest value. Pale if the line is hidden.
pub fn plot_line(ui: &mut Ui, name: &str, value: &str, ink: Color32, off: bool) -> Response {
    let t = Theme::of(ui.ctx());
    let mut job = egui::text::LayoutJob::default();
    let pale = |c: Color32| if off { c.gamma_multiply(0.4) } else { c };
    job.append(name, 0.0, egui::TextFormat::simple(theme::regular(size::SMALL), pale(t.dim)));
    job.append(value, 6.0, egui::TextFormat::simple(theme::semibold(size::SMALL + 0.5), pale(t.text)));
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 24.0, 22.0), Sense::click());
    let p = ui.painter();
    p.circle_filled(pos2(rect.left() + 5.0, rect.center().y), 4.0, pale(ink));
    p.galley(pos2(rect.left() + 14.0, rect.center().y - galley.size().y / 2.0), galley, t.text);
    if response.has_focus() {
        p.rect_stroke(rect, 6.0, Stroke::new(2.0, t.accent), StrokeKind::Inside);
    }
    if response.hovered() {
        ui.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, !off, name));
    response.on_hover_text(if off { "Show this line" } else { "Hide this line" })
}

/// The dot before a line of a log. Its room stays without one.
pub fn small_dot(ui: &mut Ui, ink: Option<Color32>) {
    let (rect, _) = ui.allocate_exact_size(vec2(8.0, 14.0), Sense::hover());
    if let Some(ink) = ink {
        ui.painter().circle_filled(rect.center(), 3.5, ink);
    }
}

/// A button as wide as there is room that ends what is running, with the red square of a recorder.
pub fn wide_stop(ui: &mut Ui, text: &str) -> Response {
    let t = Theme::of(ui.ctx());
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(text.into(), theme::semibold(size::BODY), t.text));
    let button = ui.add_sized(vec2(ui.available_width(), size::CONTROL), egui::Button::new(""));
    let left = button.rect.center().x - (galley.size().x + 20.0) / 2.0;
    let y = button.rect.center().y;
    ui.painter().rect_filled(Rect::from_center_size(pos2(left + 5.0, y), vec2(10.0, 10.0)), 2.0, t.error);
    ui.painter().galley(pos2(left + 20.0, y - galley.size().y / 2.0), galley, t.text);
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    button
}

/// A number or a letter on a small plate in a colour of the app's own, such as that of a channel.
pub fn badge(ui: &mut Ui, text: &str, fill: Color32, ink: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
    ui.painter().rect_filled(rect, 5.0, fill);
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, theme::semibold(size::SMALL), ink);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    response
}

/// Many lines to write in, as high as there is room.
pub fn notes(ui: &mut Ui, text: &mut String, hint: &str) -> Response {
    let t = Theme::of(ui.ctx());
    let hint = RichText::new(hint).color(t.dim.gamma_multiply(0.7));
    let edit = egui::TextEdit::multiline(text).hint_text(hint).margin(egui::Margin::same(10)).desired_width(f32::INFINITY);
    ui.add(edit.min_size(vec2(0.0, ui.available_height())))
}

/// A short message over the lower part of the window, which goes by itself.
pub fn toast(ctx: &egui::Context, message: &str) {
    let area = egui::Area::new(egui::Id::unique("tidy-toast")).order(egui::Order::Foreground).anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -46.0));
    area.show(ctx, |ui| {
        floating(ctx).inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| text(ui, message, Tone::Plain));
    });
}

/// A key of a keyboard to pick from, raised like the one it stands for. Blue is the one there is now.
pub fn key(ui: &mut Ui, text: &str, chosen: bool) -> Response {
    let t = Theme::of(ui.ctx());
    let (fill, ink) = if chosen { (t.primary, t.on_primary) } else { (t.control, t.text) };
    let text = RichText::new(text).font(theme::regular(size::BODY)).color(ink);
    ui.add(egui::Button::new(text).fill(fill).min_size(vec2(44.0, 30.0)))
}

/// A card that fills the rest of its room.
pub fn sheet<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let t = Theme::of(ui.ctx());
    let frame = egui::Frame::NONE.fill(t.card).stroke(Stroke::new(1.0, t.border)).corner_radius(size::CARD_RADIUS).inner_margin(egui::Margin::symmetric(14, 10));
    frame
        .show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            add(ui)
        })
        .inner
}

/// The rest of the room in two parts next to each other. Each is a place of its own to fill.
pub fn halves(ui: &mut Ui, left: f32, gap: f32) -> (Ui, Ui) {
    let area = ui.available_rect_before_wrap();
    let split = area.left() + left;
    let a = ui.new_child(egui::UiBuilder::new().id_salt("left").max_rect(area.with_max_x(split)));
    let b = ui.new_child(egui::UiBuilder::new().id_salt("right").max_rect(area.with_min_x(split + gap)));
    ui.advance_cursor_after_rect(area);
    (a, b)
}

/// A page's content that scrolls when there is more than fits, clear of the bar.
pub fn scroll<R>(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::ScrollArea::vertical()
        .id_salt(egui::IdSalt::new(id))
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.set_max_width(ui.available_width() - 8.0);
            add(ui)
        })
        .inner
}

/// A sunken list that fills its room and scrolls.
pub fn well_list<R>(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut Ui) -> R) -> R {
    let height = ui.available_height() - 2.0 * f32::from(size::GROOVE_MARGIN);
    tidy_ui::groove(ui, |ui| egui::ScrollArea::vertical().id_salt(egui::IdSalt::new(id)).max_height(height).show(ui, add).inner).inner
}
