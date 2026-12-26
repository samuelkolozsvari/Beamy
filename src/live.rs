use crate::show::{BUTTON, Scene, Show};
use eframe::egui::{self, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, vec2};

/// Buttons move in steps of this many points.
const STEP: f32 = 20.0;
const SIZE: Vec2 = vec2(BUTTON.0 as f32 * STEP, BUTTON.1 as f32 * STEP);

pub fn show(ui: &mut egui::Ui, show: &mut Show, arranging: &mut bool, naming: &mut Option<(u32, bool)>) {
    ui.horizontal(|ui| {
        ui.weak(if *arranging {
            "Joined scenes take turns: only one is on. Leave a gap to run them together."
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
    // The far corner of the last button, and space to drag to while arranging.
    let end = show.scenes.iter().fold(Vec2::ZERO, |end, s| end.max(corner(s) + SIZE));
    let size = if arranging { end.max(visible) + SIZE } else { end };
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let button = |place: Vec2| Rect::from_min_size(area.min + place, SIZE);
    if arranging {
        let view = area.intersect(ui.clip_rect());
        let steps = |from: f32, to: f32| (from / STEP).ceil() as usize..=(to / STEP) as usize;
        for y in steps(view.top() - area.top(), view.bottom() - area.top()) {
            for x in steps(view.left() - area.left(), view.right() - area.left()) {
                let dot = area.min + vec2(x as f32, y as f32) * STEP;
                ui.painter().rect_filled(Rect::from_center_size(dot, Vec2::splat(2.0)), 0.0, crate::CONTROL);
            }
        }
    }

    let mut clicked = None;
    let mut menus = Vec::new();
    let mut dragged = None;
    for scene in &show.scenes {
        let rect = button(corner(scene));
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
            // A thin line stays visible between joined buttons.
            _ => crate::paint_scene(ui, show, scene, rect.shrink(1.0), corners(show, scene), &response),
        }
    }

    let mut moved = None;
    if let Some((scene, response, pointer)) = dragged {
        // Only what the user can see, so a scene never lands out of sight.
        let view = area.intersect(ui.clip_rect());
        let wanted = view.clamp(pointer - SIZE / 2.0) - area.min;
        let place = show.free_place(scene.id, (wanted.x / STEP, wanted.y / STEP));
        let mut target = scene.clone();
        target.place = place;
        let joins = show.scenes.iter().any(|s| s.id != scene.id && s.touches(&target));
        let stroke = Stroke::new(3.0, if joins { crate::YELLOW } else { crate::TEXT });
        let rect = Rect::from_center_size(pointer, SIZE);
        crate::paint_scene(ui, show, scene, rect, CornerRadius::same(10), &response);
        ui.painter().rect_stroke(button(corner(&target)), 10.0, stroke, StrokeKind::Inside);
        // Escape also stops a drag, but then no mouse button is released and nothing moves.
        if response.drag_stopped() && ui.input(|i| i.pointer.any_released()) {
            moved = Some((scene.id, place));
        }
    }

    for (id, response) in menus {
        response.context_menu(|ui| crate::scene_menu(ui, show, id, naming));
    }
    if let Some(id) = clicked {
        show.toggle_scene(id);
    }
    if let Some((id, place)) = moved
        && let Some(scene) = show.scene_mut(id)
    {
        scene.place = place;
    }
}

fn corner(scene: &Scene) -> Vec2 {
    vec2(scene.place.0 as f32, scene.place.1 as f32) * STEP
}

/// Round, except where another button is joined.
fn corners(show: &Show, scene: &Scene) -> CornerRadius {
    let rect = |s: &Scene| Rect::from_min_size(Pos2::ZERO + corner(s), SIZE);
    let own = rect(scene);
    let radius = |point: Pos2| {
        let joined = show.scenes.iter().any(|s| s.touches(scene) && rect(s).contains(point));
        if joined { 0 } else { 10 }
    };
    CornerRadius {
        nw: radius(own.left_top()),
        ne: radius(own.right_top()),
        sw: radius(own.left_bottom()),
        se: radius(own.right_bottom()),
    }
}
