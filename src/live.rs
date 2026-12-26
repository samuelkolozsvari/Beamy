use crate::show::Show;
use eframe::egui::{self, Sense, Stroke, StrokeKind, Vec2, vec2};

/// Size of one cell. The button inside is a bit smaller, which leaves a gap.
const CELL: Vec2 = vec2(164.0, 76.0);
const GAP: f32 = 8.0;

pub fn show(ui: &mut egui::Ui, show: &mut Show, arranging: &mut bool, naming: &mut Option<(u32, bool)>) {
    ui.horizontal(|ui| {
        ui.weak(if *arranging {
            "Drag the scenes where you want them."
        } else {
            "Click a scene to turn it on or off. Right-click for more."
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let button = if *arranging { crate::primary("Done") } else { egui::Button::new("Arrange") };
            if ui.add(button).clicked() {
                *arranging = !*arranging;
            }
        });
    });
    ui.add_space(6.0);
    if show.scenes.is_empty() {
        ui.label("No scenes yet. Make scenes on the Design tab, then play them here.");
        return;
    }
    egui::ScrollArea::both()
        .auto_shrink(false)
        .show_viewport(ui, |ui, view| canvas(ui, show, *arranging, naming, view.size()));
}

fn canvas(
    ui: &mut egui::Ui,
    show: &mut Show,
    arranging: bool,
    naming: &mut Option<(u32, bool)>,
    visible: Vec2,
) {
    let mut columns = show.scenes.iter().map(|s| s.cell.0 + 1).max().unwrap_or(0);
    let mut rows = show.scenes.iter().map(|s| s.cell.1 + 1).max().unwrap_or(0);
    if arranging {
        columns = columns.max((visible.x / CELL.x).ceil() as usize) + 1;
        rows = rows.max((visible.y / CELL.y).ceil() as usize) + 1;
    }
    let (area, _) = ui.allocate_exact_size(vec2(columns as f32, rows as f32) * CELL, Sense::hover());
    let cell_rect = |(column, row): (usize, usize)| {
        let min = area.min + vec2(column as f32, row as f32) * CELL;
        egui::Rect::from_min_size(min, CELL - Vec2::splat(GAP))
    };
    if arranging {
        for cell in (0..rows).flat_map(|row| (0..columns).map(move |column| (column, row))) {
            let stroke = Stroke::new(1.0, crate::CONTROL);
            ui.painter().rect_stroke(cell_rect(cell), 10.0, stroke, StrokeKind::Inside);
        }
    }

    let mut clicked = None;
    let mut menus = Vec::new();
    let mut dragged = None;
    for scene in &show.scenes {
        let rect = cell_rect(scene.cell);
        let sense = if arranging { Sense::click_and_drag() } else { Sense::click() };
        let response = ui.interact(rect, ui.make_persistent_id(("scene", scene.id)), sense);
        menus.push((scene.id, response.clone()));
        if response.clicked() && !arranging {
            clicked = Some(scene.id);
        }
        match response.interact_pointer_pos() {
            // Drawn after the loop, so it is on top of the others.
            Some(pointer) if response.dragged() || response.drag_stopped() => {
                dragged = Some((scene, response, pointer));
            }
            _ => crate::paint_scene(ui, show, scene, rect, &response),
        }
    }

    let mut moved = None;
    if let Some((scene, response, pointer)) = dragged {
        // Only cells the user can see, so a scene never lands out of sight.
        let target = area.intersect(ui.clip_rect()).shrink(1.0).clamp(pointer) - area.min;
        let target = ((target.x / CELL.x) as usize, (target.y / CELL.y) as usize);
        let rect = egui::Rect::from_center_size(pointer, CELL - Vec2::splat(GAP));
        let stroke = Stroke::new(3.0, crate::YELLOW);
        ui.painter().rect_stroke(cell_rect(target), 10.0, stroke, StrokeKind::Outside);
        crate::paint_scene(ui, show, scene, rect, &response);
        // Escape also stops a drag, but then no mouse button is released and nothing moves.
        if response.drag_stopped() && ui.input(|i| i.pointer.any_released()) {
            moved = Some((scene.id, scene.cell, target));
        }
    }

    for (id, response) in menus {
        response.context_menu(|ui| crate::scene_menu(ui, show, id, naming));
    }
    if let Some(id) = clicked {
        show.toggle_scene(id);
    }
    if let Some((id, from, to)) = moved {
        for scene in &mut show.scenes {
            if scene.id == id {
                scene.cell = to;
            } else if scene.cell == to {
                scene.cell = from;
            }
        }
    }
}
