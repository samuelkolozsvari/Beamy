//! Colours and the few controls egui does not have.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, EventFilter, FontId, Key, Pos2, Rect, Response, Sense, Shadow, Stroke,
    StrokeKind, SurrenderFocusOn, Ui, Vec2, ecolor, pos2, vec2,
};

pub const GREEN: Color32 = Color32::from_rgb(60, 176, 110);
pub const RED: Color32 = Color32::from_rgb(190, 50, 58);
pub const YELLOW: Color32 = Color32::from_rgb(220, 168, 60);
// Deep and dim, so the screen does not light up a dark room.
pub const BACKGROUND: Color32 = Color32::from_rgb(6, 11, 24);
pub const CARD: Color32 = Color32::from_rgb(12, 21, 42);
pub const FIELD: Color32 = Color32::from_rgb(17, 29, 56);
pub const CONTROL: Color32 = Color32::from_rgb(24, 40, 76);
pub const HOVER: Color32 = Color32::from_rgb(34, 55, 102);
/// Whatever is switched on or chosen.
pub const ON: Color32 = Color32::from_rgb(44, 92, 190);
pub const TEXT: Color32 = Color32::from_rgb(214, 224, 242);
pub const DIM_TEXT: Color32 = Color32::from_rgb(128, 148, 186);

const KNOB: f32 = 11.0;
/// The size of a number field.
const NUMBER: Vec2 = vec2(56.0, 22.0);

pub fn apply(ctx: &egui::Context) {
    // The system's own font. egui's font stays as the fallback.
    let system = ["/System/Library/Fonts/SFNS.ttf", "C:\\Windows\\Fonts\\segoeui.ttf"];
    if let Some(font) = system.iter().find_map(|path| std::fs::read(path).ok()) {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert("system".into(), std::sync::Arc::new(egui::FontData::from_owned(font)));
        fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "system".into());
        ctx.set_fonts(fonts);
    }
    ctx.set_theme(egui::Theme::Dark);
    // On the click itself, a number still being typed would go to the lamp that was just clicked.
    ctx.options_mut(|o| o.input_options.surrender_focus_on = SurrenderFocusOn::Presses);
    ctx.all_styles_mut(|style| {
        style.spacing.button_padding = vec2(12.0, 6.0);
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.interact_size.y = 28.0;
        style.spacing.menu_margin = egui::Margin::same(8);
        let visuals = &mut style.visuals;
        visuals.panel_fill = BACKGROUND;
        visuals.window_fill = CARD;
        visuals.window_stroke = Stroke::new(1.0, CONTROL);
        visuals.window_corner_radius = CornerRadius::same(14);
        visuals.menu_corner_radius = CornerRadius::same(10);
        let shadow = Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(90) };
        visuals.window_shadow = shadow;
        visuals.popup_shadow = shadow;
        visuals.extreme_bg_color = BACKGROUND;
        visuals.weak_text_color = Some(DIM_TEXT);
        visuals.selection.bg_fill = ON;
        visuals.selection.stroke = Stroke::new(1.0, TEXT);
        let widgets = &mut visuals.widgets;
        for (widget, fill) in [
            (&mut widgets.noninteractive, CARD),
            (&mut widgets.inactive, CONTROL),
            (&mut widgets.hovered, HOVER),
            (&mut widgets.active, HOVER),
            (&mut widgets.open, HOVER),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::NONE;
            widget.fg_stroke = Stroke::new(1.0, TEXT);
            widget.corner_radius = CornerRadius::same(8);
            widget.expansion = 0.0;
        }
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, CONTROL); // separators
        for font in style.text_styles.values_mut() {
            font.size *= 1.1;
        }
    });
}

/// The rounded area every part of a tab sits in.
pub fn card() -> egui::Frame {
    let outer = egui::Margin { left: 10, right: 0, top: 0, bottom: 10 };
    egui::Frame::new().fill(CARD).corner_radius(14).inner_margin(14).outer_margin(outer)
}

pub fn modal(name: &'static str) -> egui::Modal {
    let frame = egui::Frame::new().fill(CARD).corner_radius(14).inner_margin(20).stroke((1.0, CONTROL));
    egui::Modal::new(egui::Id::unique(name)).frame(frame)
}

/// A button for the main action of a view.
pub fn primary(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text)).fill(ON)
}

/// Choices in one pill. Returns the clicked one.
pub fn segmented<T: Copy + PartialEq>(ui: &mut Ui, rect: Rect, current: T, choices: &[(T, &str)]) -> Option<T> {
    let mut clicked = None;
    ui.painter().rect_filled(rect, rect.height() / 2.0, CARD);
    let width = rect.width() / choices.len() as f32;
    for (i, (value, name)) in choices.iter().enumerate() {
        let min = rect.min + vec2(i as f32 * width, 0.0);
        let cell = Rect::from_min_size(min, vec2(width, rect.height()));
        let response = ui.interact(cell, ui.scope_id().with(name), Sense::click());
        let on = *value == current;
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, *name));
        if on {
            ui.painter().rect_filled(cell.shrink(3.0), cell.height() / 2.0, ON);
        }
        let colour = match on {
            true => TEXT,
            false if response.hovered() || response.has_focus() => TEXT,
            false => DIM_TEXT,
        };
        ui.painter().text(cell.center(), Align2::CENTER_CENTER, name, FontId::proportional(15.0), colour);
        if response.clicked() {
            clicked = Some(*value);
        }
    }
    clicked
}

/// The screen colour that looks like a lamp at these DMX values.
/// Lamps give light in proportion to the value, screens do not.
pub fn screen(lamp: [f32; 3]) -> Color32 {
    let [r, g, b] = lamp.map(|c| ecolor::gamma_u8_from_linear_f32(c / 255.0));
    Color32::from_rgb(r, g, b)
}

/// The DMX values that make a lamp look like this hue on the screen. Strength 0 is white.
pub fn lamp_colour(hue: f32, strength: f32) -> [u8; 3] {
    ecolor::rgb_from_hsv((hue, strength, 1.0)).map(|c| (ecolor::linear_from_gamma(c) * 255.0).round() as u8)
}

/// The hue and strength that `lamp_colour` needs for these DMX values.
pub fn hue_strength(lamp: [u8; 3]) -> (f32, f32) {
    let (hue, strength, _) = ecolor::hsv_from_rgb(lamp.map(|c| ecolor::gamma_from_linear(c as f32 / 255.0)));
    (hue, strength)
}

/// Mouse and arrow keys for a control: where it is held, and the steps right and up.
fn grab(ui: &Ui, rect: Rect, label: &str) -> (Response, Option<Pos2>, Vec2) {
    let response = ui.interact(rect, ui.make_persistent_id(label), Sense::click_and_drag());
    let held = response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
    let pointer = response.interact_pointer_pos().filter(|_| held);
    let mut steps = Vec2::ZERO;
    if response.has_focus() {
        let arrows = EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, arrows));
        let pressed = |key| ui.input(|i| i.num_presses(key)) as f32;
        steps.x = pressed(Key::ArrowRight) - pressed(Key::ArrowLeft);
        steps.y = pressed(Key::ArrowUp) - pressed(Key::ArrowDown);
    }
    (response, pointer, steps)
}

/// A slider for a 0..=1 value. `position` turns a point into the value there.
fn drag(ui: &Ui, rect: Rect, label: &str, value: &mut f32, position: impl Fn(Pos2) -> f32) -> (Response, bool) {
    let (response, pointer, steps) = grab(ui, rect, label);
    let before = *value;
    if let Some(pointer) = pointer {
        *value = position(pointer).clamp(0.0, 1.0);
    }
    *value = (*value + (steps.x + steps.y) * 0.01).clamp(0.0, 1.0);
    response.widget_info(|| egui::WidgetInfo::slider(true, *value as f64, label));
    (response, *value != before)
}

/// A 0..=1 value as a whole number to drag or type. Returns true when changed, and on Enter:
/// that sets several lamps to one level even if the number shown stays the same.
fn number(ui: &mut Ui, rect: Rect, label: &str, value: &mut f32, scale: f32, suffix: &str) -> bool {
    let shown = (*value * scale).round() as f64;
    let mut entered = None;
    let layout = egui::Layout::centered_and_justified(egui::Direction::TopDown);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    ui.spacing_mut().button_padding = vec2(4.0, 2.0);
    ui.spacing_mut().interact_size.y = rect.height();
    let field = egui::DragValue::from_get_set(|new| {
        entered = new.map(f64::round).or(entered);
        entered.unwrap_or(shown)
    });
    let field = field
        .range(0.0..=scale)
        .max_decimals(0)
        .suffix(suffix)
        .min_size(rect.size())
        .clip_text(true)
        // Typing 45 must not send 4 to the lamps first.
        .update_while_editing(false)
        // egui's own parser takes "nan" as the maximum, and refuses "45 %".
        .custom_parser(|text| text.trim_end_matches([' ', '%']).trim().parse().ok().filter(|n: &f64| n.is_finite()));
    let response = ui.add(field);
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_label(label));

    let Some(new) = entered else { return false };
    if new != shown {
        *value = new as f32 / scale;
    }
    new != shown || (response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
}

/// A 0..=1 value to drag or type in percent. Returns true when changed, and on Enter.
pub fn percent(ui: &mut Ui, label: &str, value: &mut f32) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(NUMBER.x, ui.spacing().interact_size.y), Sense::hover());
    number(ui, rect, label, value, 100.0, " %")
}

/// A slider whose track shows what each position gives, and its number times `scale`.
/// Returns true when either changed, and on Enter in the number.
pub fn fader(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    scale: f32,
    suffix: &str,
    colour: impl Fn(f32) -> Color32,
) -> bool {
    let size = vec2(ui.available_width(), NUMBER.y + 2.0 + 2.0 * KNOB);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let track = rect.with_min_y(rect.bottom() - 2.0 * KNOB);
    let line = track.shrink(KNOB);
    let (response, moved) = drag(ui, track, label, value, |p| (p.x - line.left()) / line.width());
    let field = Rect::from_min_size(rect.right_top() - vec2(NUMBER.x, 0.0), NUMBER);
    let typed = number(ui, field, label, value, scale, suffix);

    let painter = ui.painter();
    let at = pos2(rect.left(), field.center().y);
    painter.text(at, Align2::LEFT_CENTER, label, FontId::proportional(13.0), DIM_TEXT);

    const HALF: f32 = 5.0;
    painter.circle_filled(line.left_center(), HALF, colour(0.0));
    painter.circle_filled(line.right_center(), HALF, colour(1.0));
    let bar = Rect::from_x_y_ranges(line.x_range(), line.center().y - HALF..=line.center().y + HALF);
    painter.add(gradient(bar, 1, |t, _| colour(t)));
    let knob = pos2(line.left() + *value * line.width(), line.center().y);
    let ring = if response.has_focus() { ON } else { BACKGROUND };
    painter.circle(knob, KNOB - 1.0, TEXT, Stroke::new(2.0, ring));
    moved || typed
}

/// A filled area with the colour of each point, both 0..=1 from the top left.
fn gradient(rect: Rect, rows: u32, colour: impl Fn(f32, f32) -> Color32) -> egui::Mesh {
    const COLUMNS: u32 = 48;
    let mut mesh = egui::Mesh::default();
    for row in 0..=rows {
        for column in 0..=COLUMNS {
            let at = vec2(column as f32 / COLUMNS as f32, row as f32 / rows as f32);
            let n = mesh.vertices.len() as u32;
            mesh.colored_vertex(rect.min + at * rect.size(), colour(at.x, at.y));
            if row > 0 && column > 0 {
                let above = n - COLUMNS - 1;
                mesh.add_triangle(above - 1, above, n - 1);
                mesh.add_triangle(above, n - 1, n);
            }
        }
    }
    mesh
}

/// Every colour in one field: hue from left to right, white at the bottom. Returns true when moved.
pub fn colour_field(ui: &mut Ui, label: &str, hue: &mut f32, strength: &mut f32) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 130.0), Sense::hover());
    let (response, pointer, steps) = grab(ui, rect, label);
    let before = (*hue, *strength);
    // The right end is red again, which would throw the knob back to the start.
    const LAST_HUE: f32 = 0.995;
    if let Some(pointer) = pointer {
        *hue = ((pointer.x - rect.left()) / rect.width()).clamp(0.0, LAST_HUE);
        *strength = ((rect.bottom() - pointer.y) / rect.height()).clamp(0.0, 1.0);
    }
    if steps != Vec2::ZERO {
        *hue = (*hue + steps.x * 0.01).clamp(0.0, LAST_HUE);
        *strength = (*strength + steps.y * 0.01).clamp(0.0, 1.0);
    }
    response.widget_info(|| egui::WidgetInfo::slider(true, *hue as f64, label));

    let colour = |hue, strength| screen(lamp_colour(hue, strength).map(f32::from));
    let painter = ui.painter();
    painter.add(gradient(rect, 8, |x, y| colour(x, 1.0 - y)));
    // A mesh has square corners. The card's colour covers them.
    painter.rect_stroke(rect, 8.0, (4.0, CARD), StrokeKind::Outside);
    if response.has_focus() {
        painter.rect_stroke(rect, 8.0, (2.0, TEXT), StrokeKind::Outside);
    }
    let knob = pos2(rect.left() + *hue * rect.width(), rect.bottom() - *strength * rect.height());
    painter.circle(knob, KNOB - 2.0, colour(*hue, *strength), Stroke::new(5.0, BACKGROUND));
    painter.circle_stroke(knob, KNOB - 2.0, Stroke::new(2.5, Color32::WHITE));
    (*hue, *strength) != before
}

/// The tall master fader: light up to its level, with the number under it.
pub fn tall_fader(ui: &mut Ui, label: &str, value: &mut f32, height: f32) {
    let (whole, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let field = whole.with_min_y(whole.bottom() - NUMBER.y);
    let rect = whole.with_max_y(field.top() - 6.0);
    let (response, _) = drag(ui, rect, label, value, |p| (rect.bottom() - p.y) / rect.height());
    number(ui, field, label, value, 100.0, " %");
    let painter = ui.painter();
    painter.rect_filled(rect, 10.0, CONTROL);
    let top = rect.bottom() - *value * rect.height();
    // Clipped instead of resized, so the corners stay round at any level.
    painter.with_clip_rect(rect.with_min_y(top)).rect_filled(rect, 10.0, ON);
    if response.has_focus() {
        painter.rect_stroke(rect, 10.0, (2.0, TEXT), StrokeKind::Outside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lamp_colours() {
        assert_eq!(lamp_colour(0.0, 1.0), [255, 0, 0]);
        assert_eq!(lamp_colour(0.3, 0.0), [255, 255, 255]);
        let (hue, strength, _) = ecolor::hsv_from_rgb([1.0, 143.0 / 255.0, 0.0]);
        let [r, g, b] = lamp_colour(hue, strength);
        assert!(r == 255 && g.abs_diff(70) <= 1 && b == 0, "{r} {g} {b}");
        assert_eq!(screen([255.0, 70.0, 0.0]), Color32::from_rgb(255, 143, 0));
        assert_eq!(screen([0.0; 3]), Color32::BLACK);
        assert_eq!(screen([255.0, 255.0, 300.0]), Color32::WHITE);
    }

    #[test]
    fn hue_and_strength_come_back() {
        assert_eq!(hue_strength([0, 0, 0]).1, 0.0);
        for h in 0..50 {
            for s in 0..=20 {
                let (hue, strength) = (h as f32 / 50.0, s as f32 / 20.0);
                let (hue2, strength2) = hue_strength(lamp_colour(hue, strength));
                assert!((strength - strength2).abs() < 0.03, "{hue} {strength} gave {strength2}");
                let off = (hue - hue2).abs();
                assert!(s < 4 || off.min(1.0 - off) < 0.01, "{hue} {strength} gave {hue2}");
            }
        }
    }
}
