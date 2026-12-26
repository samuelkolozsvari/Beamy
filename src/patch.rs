//! The Patch tab: all 512 DMX channels with the lamps drawn over the ones they use.

use crate::show::{DMX_CHANNELS, Role, Show};
use crate::{DIM_TEXT, FIELD, GREEN, HOVER, RED, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, StrokeKind, pos2, vec2};

const COLUMNS: usize = 24;
const ROWS: usize = DMX_CHANNELS.div_ceil(COLUMNS);
const ROW_HEIGHT: f32 = 38.0;

/// One per lamp type, clear of the red and green that show problems and drop targets.
const COLOURS: [Color32; 6] = [
    Color32::from_rgb(32, 74, 156),
    Color32::from_rgb(84, 56, 142),
    Color32::from_rgb(122, 78, 26),
    Color32::from_rgb(16, 94, 104),
    Color32::from_rgb(126, 52, 100),
    Color32::from_rgb(70, 82, 44),
];

pub enum Action {
    Edit(u32),
    AddAt(usize),
}

pub fn show(ui: &mut egui::Ui, show: &mut Show) -> Option<Action> {
    let mut action = None;
    let mut users = [0; DMX_CHANNELS + 1];
    for lamp in &show.lamps {
        for channel in lamp.address..=lamp.last_channel().min(DMX_CHANNELS) {
            users[channel] += 1;
        }
    }

    ui.horizontal(|ui| {
        if ui.add(crate::primary("+ Add lamp")).clicked() {
            action = Some(Action::AddAt(show.next_free_address()));
        }
        ui.weak("Drag a lamp to change its address. Click it to edit.");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let used = users[1..].iter().filter(|n| **n > 0).count();
            ui.weak(format!("{used} of {DMX_CHANNELS} channels used"));
        });
    });
    ui.add_space(6.0);
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| grid(ui, show, &users, &mut action));
    action
}

fn grid(ui: &mut egui::Ui, show: &mut Show, users: &[i32], action: &mut Option<Action>) {
    let size = vec2(ui.available_width(), ROWS as f32 * ROW_HEIGHT);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let cell = vec2(area.width() / COLUMNS as f32, ROW_HEIGHT);

    for channel in (1..=DMX_CHANNELS).filter(|c| users[*c] == 0) {
        let rect = segments(area, cell, channel, channel).next().unwrap().1;
        let response = ui.interact(rect, ui.scope_id().with(("channel", channel)), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Channel {channel}"))
        });
        let fill = if response.hovered() || response.has_focus() { HOVER } else { FIELD };
        ui.painter().rect_filled(rect, 6.0, fill);
        let (font, dim) = (FontId::proportional(11.0), DIM_TEXT);
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, format!("{channel:03}"), font, dim);
        if response.clicked() {
            *action = Some(Action::AddAt(channel));
        }
    }

    let mut types: Vec<&[Role]> = Vec::new();
    let mut drag = None;
    // Short lamps go on top, so an overlap with a longer one stays visible.
    let mut lamps: Vec<_> = show.lamps.iter().collect();
    lamps.sort_by_key(|l| std::cmp::Reverse(l.channels.len()));
    for lamp in lamps {
        let (first, last) = (lamp.address, lamp.last_channel());
        let kind = types.iter().position(|t| *t == lamp.channels).unwrap_or_else(|| {
            types.push(&lamp.channels);
            types.len() - 1
        });
        let overlaps = (first..=last.min(DMX_CHANNELS)).any(|c| users[c] > 1);
        let fill = if overlaps { RED.lerp_to_gamma(Color32::BLACK, 0.2) } else { COLOURS[kind % COLOURS.len()] };

        for (i, (row, rect)) in segments(area, cell, first, last).enumerate() {
            let id = ui.scope_id().with(("lamp", lamp.id, row));
            let response = ui
                .interact(rect, id, Sense::click_and_drag())
                .on_hover_cursor(egui::CursorIcon::Grab);
            response.widget_info(|| {
                let more = if i > 0 { " (continued)" } else { "" };
                let name = format!("{}, DMX {first}-{last}{more}", lamp.name);
                egui::WidgetInfo::labeled(egui::Role::Button, true, name)
            });
            block(ui, rect, fill, first, &lamp.name);
            if response.hovered() || response.has_focus() {
                ui.painter().rect_stroke(rect, 6.0, (1.5, TEXT), StrokeKind::Inside);
            }

            if response.clicked() {
                *action = Some(Action::Edit(lamp.id));
            }
            if response.drag_started()
                && let Some(pos) = ui.input(|i| i.pointer.press_origin())
            {
                let grabbed = channel_at(area, cell, pos).saturating_sub(first);
                ui.data_mut(|d| d.insert_temp(id, grabbed));
            }
            if (response.dragged() || response.drag_stopped())
                && let Some(pos) = response.interact_pointer_pos()
            {
                let pos = ui.clip_rect().clamp(pos);
                let grabbed = ui.data(|d| d.get_temp(id)).unwrap_or(0);
                let address = channel_at(area, cell, pos).saturating_sub(grabbed);
                // Escape also stops a drag, but without releasing the mouse.
                let dropped = response.drag_stopped() && ui.input(|i| i.pointer.any_released());
                drag = Some((lamp.id, lamp.name.clone(), address, address + last - first, dropped));
                // Scrolls on when the pointer reaches the top or bottom edge.
                ui.scroll_to_rect(Rect::from_center_size(pos, vec2(0.0, ROW_HEIGHT)), None);
            }
        }
    }

    if let Some((id, name, address, last, dropped)) = drag {
        let fill = if show.can_move(id, address) { GREEN } else { RED };
        for (_, rect) in segments(area, cell, address, last) {
            block(ui, rect, fill.lerp_to_gamma(Color32::BLACK, 0.35), address, &name);
            ui.painter().rect_stroke(rect, 6.0, (2.0, fill), StrokeKind::Inside);
        }
        if dropped {
            show.move_lamp(id, address);
        }
    }
}

/// The row number and rectangle of every grid row that the channels touch.
fn segments(area: Rect, cell: egui::Vec2, first: usize, last: usize) -> impl Iterator<Item = (usize, Rect)> {
    let rows = first.max(1).div_ceil(COLUMNS)..=last.min(DMX_CHANNELS).div_ceil(COLUMNS);
    rows.map(move |row| {
        let before = (row - 1) * COLUMNS;
        let left = first.max(before + 1) - before - 1;
        let right = last.min(before + COLUMNS).min(DMX_CHANNELS) - before;
        let min = area.min + vec2(left as f32, (row - 1) as f32) * cell;
        let max = area.min + vec2(right as f32, row as f32) * cell;
        (row, Rect::from_min_max(min, max).shrink(1.5))
    })
}

fn channel_at(area: Rect, cell: egui::Vec2, pos: egui::Pos2) -> usize {
    let at = (pos - area.min) / cell;
    // Casting a negative number to usize gives 0.
    let (column, row) = ((at.x as usize).min(COLUMNS - 1), (at.y as usize).min(ROWS - 1));
    (row * COLUMNS + column + 1).min(DMX_CHANNELS)
}

fn block(ui: &egui::Ui, rect: Rect, fill: Color32, address: usize, name: &str) {
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, 6.0, fill);
    let left = rect.left() + 5.0;
    let font = FontId::proportional;
    let number = format!("{address:03}");
    painter.text(pos2(left, rect.top() + 2.0), Align2::LEFT_TOP, number, font(11.0), Color32::from_gray(225));
    painter.text(pos2(left, rect.bottom() - 2.0), Align2::LEFT_BOTTOM, name, font(13.0), Color32::WHITE);
}
