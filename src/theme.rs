//! Colours and the few controls egui does not have.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, EventFilter, FontId, Key, Rect, Response, Sense, Shadow, Stroke, Ui,
    pos2, vec2,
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

/// Mouse and arrow keys for a 0..=1 value. `position` turns a point into the value there.
fn drag(ui: &Ui, rect: Rect, label: &str, value: &mut f32, position: impl Fn(egui::Pos2) -> f32) -> (Response, bool) {
    let response = ui.interact(rect, ui.make_persistent_id(label), Sense::click_and_drag());
    let before = *value;
    if response.is_pointer_button_down_on()
        && ui.input(|i| i.pointer.primary_down())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        *value = position(pointer).clamp(0.0, 1.0);
    }
    if response.has_focus() {
        let arrows = EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, arrows));
        let pressed = |a, b| ui.input(|i| i.num_presses(a) + i.num_presses(b)) as f32;
        let steps = pressed(Key::ArrowUp, Key::ArrowRight) - pressed(Key::ArrowDown, Key::ArrowLeft);
        *value = (*value + steps * 0.01).clamp(0.0, 1.0);
    }
    response.widget_info(|| egui::WidgetInfo::slider(true, *value as f64, label));
    (response, *value != before)
}

/// A slider whose track shows what each position gives. Returns true when moved.
pub fn fader(ui: &mut Ui, label: &str, value: &mut f32, shown: &str, colour: impl Fn(f32) -> Color32) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    let track = rect.with_min_y(rect.bottom() - 2.0 * KNOB);
    let line = track.shrink(KNOB);
    let (response, changed) = drag(ui, track, label, value, |p| (p.x - line.left()) / line.width());

    let painter = ui.painter();
    let font = FontId::proportional(13.0);
    painter.text(rect.left_top(), Align2::LEFT_TOP, label, font.clone(), DIM_TEXT);
    painter.text(rect.right_top(), Align2::RIGHT_TOP, shown, font, TEXT);

    const HALF: f32 = 5.0;
    let x = |t: f32| line.left() + t * line.width();
    painter.circle_filled(line.left_center(), HALF, colour(0.0));
    painter.circle_filled(line.right_center(), HALF, colour(1.0));
    let mut mesh = egui::Mesh::default();
    const STEPS: u32 = 48;
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        mesh.colored_vertex(pos2(x(t), line.center().y - HALF), colour(t));
        mesh.colored_vertex(pos2(x(t), line.center().y + HALF), colour(t));
        if i > 0 {
            let n = i * 2;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n, n + 1);
        }
    }
    painter.add(mesh);
    let knob = pos2(x(*value), line.center().y);
    let ring = if response.has_focus() { ON } else { BACKGROUND };
    painter.circle(knob, KNOB - 1.0, TEXT, Stroke::new(2.0, ring));
    changed
}

/// The tall master fader: light up to its level.
pub fn tall_fader(ui: &mut Ui, label: &str, value: &mut f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let (response, _) = drag(ui, rect, label, value, |p| (rect.bottom() - p.y) / rect.height());
    let painter = ui.painter();
    painter.rect_filled(rect, 10.0, CONTROL);
    let top = rect.bottom() - *value * rect.height();
    // Clipped instead of resized, so the corners stay round at any level.
    painter.with_clip_rect(rect.with_min_y(top)).rect_filled(rect, 10.0, ON);
    if response.has_focus() {
        painter.rect_stroke(rect, 10.0, (2.0, TEXT), egui::StrokeKind::Outside);
    }
    let text = if *value >= 1.0 { "Full".to_string() } else { format!("{:.0} %", *value * 100.0) };
    let at = rect.center_bottom() - vec2(0.0, 8.0);
    painter.text(at, Align2::CENTER_BOTTOM, text, FontId::proportional(14.0), TEXT);
}
