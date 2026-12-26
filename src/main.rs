// Without this, Windows opens a console window next to the app.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod effect;
mod live;
mod network;
mod output;
mod patch;
mod show;
mod theme;

use eframe::egui::{self, Color32, Sense, Stroke, StrokeKind, vec2};
use effect::Kind;
use output::{Shared, Status};
use show::{DMX_CHANNELS, Lamp, Look, NORMAL_PRIORITY, Role, Scene, Show};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use theme::*;

/// What the lamps get. `screen` gives the colour to paint for it.
const SWATCHES: [(&str, [u8; 3]); 18] = [
    ("White", [255, 255, 255]),
    ("Warm white", [255, 150, 50]),
    ("Red", [255, 0, 0]),
    ("Orange", [255, 70, 0]),
    ("Yellow", [255, 170, 0]),
    ("Lime", [120, 255, 0]),
    ("Green", [0, 255, 0]),
    ("Turquoise", [0, 255, 150]),
    ("Light blue", [0, 200, 255]),
    ("Blue", [0, 0, 255]),
    ("Purple", [130, 0, 255]),
    ("Pink", [255, 0, 140]),
    ("Amber", [255, 110, 0]),
    ("Salmon", [255, 60, 25]),
    ("Rose", [255, 50, 90]),
    ("Magenta", [255, 0, 255]),
    ("Lavender", [140, 80, 255]),
    ("Sky", [80, 180, 255]),
];

const LAMP_TYPES: [(&str, &[Role]); 9] = {
    use Role::*;
    [
        ("RGB", &[Red, Green, Blue]),
        ("RGBW", &[Red, Green, Blue, White]),
        ("Dimmer + RGB", &[Dimmer, Red, Green, Blue]),
        ("Dimmer + RGBW", &[Dimmer, Red, Green, Blue, White]),
        ("Dimmer + RGB + Strobe", &[Dimmer, Red, Green, Blue, Strobe]),
        ("RGBWA + UV", &[Red, Green, Blue, White, Amber, Uv]),
        ("Dimmer only", &[Dimmer]),
        ("Stairville Octagon 20x6W (4CH)", &[CoolWhite, WarmWhite, Amber, Dimmer]),
        ("LSL LED PAR 200W (9CH)", &[Dimmer, Red, Green, Blue, White, Amber, Uv, Strobe, Other]),
    ]
};

/// The add/edit lamp window.
struct LampForm {
    /// `None` adds new lamps.
    id: Option<u32>,
    name: String,
    address: usize,
    count: usize,
    channels: Vec<Role>,
}

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Patch,
    Design,
    Live,
}

enum ProjectAction {
    New,
    Open,
    SaveAs,
}

struct App {
    shared: Arc<Mutex<Shared>>,
    tab: Tab,
    /// Live tab: scene buttons can be moved instead of played.
    arranging: bool,
    settings: bool,
    selected: BTreeSet<u32>,
    /// Where the colour field's knob is. Kept because white has no hue of its own, and close
    /// positions can give the lamp the same colour.
    hue: f32,
    strength: f32,
    /// Copied lamp settings, with the channels they fit.
    copied: Vec<(Vec<Role>, Look)>,
    lamp_form: Option<LampForm>,
    /// Scene being named, and whether its text field already got focus.
    naming: Option<(u32, bool)>,
}

/// A sleeping Mac would leave the stage without control in the middle of a show. macOS also
/// slows down apps that are hidden or behind the lock screen, which makes fades stutter.
#[cfg(target_os = "macos")]
fn keep_awake() {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
    let options = NSActivityOptions::UserInitiated | NSActivityOptions::LatencyCritical;
    let reason = NSString::from_str("Controlling the lamps");
    let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(options, &reason);
    // It lasts as long as this value, so it is kept until the app closes.
    std::mem::forget(activity);
}

/// A sleeping PC would leave the stage without control in the middle of a show.
#[cfg(windows)]
fn keep_awake() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetThreadExecutionState(flags: u32) -> u32;
    }
    const CONTINUOUS: u32 = 0x8000_0000;
    const SYSTEM_REQUIRED: u32 = 1;
    // SAFETY: takes and returns plain numbers. Windows undoes it when the app closes.
    unsafe { SetThreadExecutionState(CONTINUOUS | SYSTEM_REQUIRED) };
}

fn main() -> eframe::Result {
    #[cfg(any(windows, target_os = "macos"))]
    keep_awake();
    let file = std::env::args_os().nth(1).map(PathBuf::from).or_else(last_project);
    let file = file.unwrap_or_else(|| settings_dir().join("My show.beamy"));
    let (show, notice) = Show::load(&file);
    remember_project(&file);
    let shared = Shared {
        show,
        file,
        status: Status::NotFound,
        ports: Vec::new(),
        notice,
        network_error: None,
    };
    let shared = Arc::new(Mutex::new(shared));
    output::spawn(shared.clone());
    network::spawn(shared.clone());

    let icon = include_bytes!("../packaging/icon.png");
    let icon = eframe::icon_data::from_png_bytes(icon).expect("the icon is a valid PNG");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 760.0])
            .with_icon(icon)
            .with_min_inner_size([960.0, 580.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Beamy",
        options,
        Box::new(|cc| {
            Ok(Box::new(App::new(&cc.egui_ctx, shared)))
        }),
    )
}

fn settings_dir() -> PathBuf {
    let (variable, folder) =
        if cfg!(windows) { ("APPDATA", "") } else { ("HOME", "Library/Application Support") };
    let base = std::env::var_os(variable).expect("the system sets a home folder");
    PathBuf::from(base).join(folder).join("Beamy")
}

fn last_project() -> Option<PathBuf> {
    let path = std::fs::read_to_string(settings_dir().join("last-project.txt")).ok()?;
    Some(PathBuf::from(path)).filter(|p| p.exists())
}

fn remember_project(file: &Path) {
    let path = file.to_string_lossy();
    if let Err(e) = show::write_file(&settings_dir().join("last-project.txt"), path.as_bytes()) {
        eprintln!("Last project not remembered: {e}");
    }
}

impl App {
    fn new(ctx: &egui::Context, shared: Arc<Mutex<Shared>>) -> App {
        theme::apply(ctx);
        // A new project starts with its lamps, a finished one is ready to play.
        let ready = !shared.lock().unwrap().show.scenes.is_empty();
        App {
            shared,
            tab: if ready { Tab::Live } else { Tab::Patch },
            arranging: false,
            settings: false,
            selected: BTreeSet::new(),
            hue: 0.0,
            strength: 0.0,
            copied: Vec::new(),
            lamp_form: None,
            naming: None,
        }
    }

    /// Runs without the lock held, because the file dialogs wait for the user.
    fn project(&mut self, action: ProjectAction) {
        let dialog = rfd::FileDialog::new().add_filter("Beamy project", &["beamy", "easydmx", "json"]);
        let picked = match action {
            ProjectAction::Open => dialog.pick_file(),
            _ => dialog.set_file_name("My show.beamy").save_file(),
        };
        let Some(file) = picked else { return };
        let mut shared = self.shared.lock().unwrap();
        let result = match action {
            ProjectAction::Open => Show::read(&file),
            ProjectAction::New => Ok(Show::default()),
            ProjectAction::SaveAs => Ok(shared.show.clone()),
        };
        // The old project gets its last changes, the new one exists from the start.
        let result = result.and_then(|show| {
            show::write_file(&shared.file, &shared.show.to_json()).map_err(|e| e.to_string())?;
            show::write_file(&file, &show.to_json()).map_err(|e| e.to_string())?;
            Ok(show)
        });
        match result {
            Ok(show) => {
                remember_project(&file);
                shared.show = show;
                shared.file = file;
                self.selected.clear();
            }
            Err(e) => shared.notice = Some(format!("{}: {e}", file.display())),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let mut action = None;
        {
            let shared = self.shared.clone();
            let mut shared = shared.lock().unwrap();
            ui.painter().rect_filled(ui.max_rect(), 0.0, BACKGROUND);
            let bare = egui::Frame::new().inner_margin(10);
            egui::Panel::top("top")
                .frame(bare)
                .show_separator_line(false)
                .show(ui, |ui| self.top_bar(ui, &mut shared));
            let show = &mut shared.show;
            let side = |name: &'static str, width: f32| {
                egui::Panel::left(name).exact_size(width).frame(card()).show_separator_line(false)
            };
            let mut last = card();
            last.outer_margin.right = 10;
            let rest = egui::CentralPanel::default().frame(last);
            match self.tab {
                Tab::Patch => {
                    rest.show(ui, |ui| self.patch_tab(ui, show));
                }
                Tab::Design => {
                    side("levels", 104.0).show(ui, |ui| levels(ui, show, true));
                    side("lamps", 246.0).show(ui, |ui| self.lamp_list(ui, show));
                    side("colour", 304.0).show(ui, |ui| self.colour_panel(ui, show));
                    rest.show(ui, |ui| self.scene_grid(ui, show));
                }
                Tab::Live => {
                    side("levels", 104.0).show(ui, |ui| levels(ui, show, false));
                    rest.show(ui, |ui| live::show(ui, show, &mut self.arranging, &mut self.naming));
                }
            }
            self.lamp_window(ui.ctx(), show);
            self.name_window(ui.ctx(), show);
            if self.settings {
                action = self.settings_window(ui.ctx(), &mut shared);
            }
        }
        if let Some(action) = action {
            self.project(action);
        }
        // Fades, Companion and the connection change things without any mouse input.
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    }

    fn on_exit(&mut self) {
        let shared = self.shared.lock().unwrap();
        if let Err(e) = show::write_file(&shared.file, &shared.show.to_json()) {
            eprintln!("Show not saved: {e}");
        }
    }
}

impl App {
    fn top_bar(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        let part = |layout| egui::UiBuilder::new().max_rect(row).layout(layout);

        ui.scope_builder(part(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            if ui.add(egui::Button::new("Settings").min_size(vec2(0.0, 34.0))).clicked() {
                self.settings = true;
            }
            ui.weak(project_name(shared));
        });

        let tabs = [(Tab::Patch, "Patch"), (Tab::Design, "Design"), (Tab::Live, "Live")];
        let pill = egui::Rect::from_center_size(row.center(), vec2(270.0, 36.0));
        if let Some(tab) = segmented(ui, pill, self.tab, &tabs) {
            self.tab = tab;
        }

        ui.scope_builder(part(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            let show = &mut shared.show;
            let button = if show.blackout {
                egui::Button::new("Blackout").fill(RED)
            } else {
                egui::Button::new("Blackout")
            };
            let blackout = ui.add(button.min_size(vec2(100.0, 34.0)));
            if blackout.clicked() {
                show.blackout = !show.blackout;
            }
            blackout.context_menu(|ui| copy_address(ui, show, "/blackout/toggle"));
            let (colour, text) = status(shared);
            if ui.add(egui::Button::new(text).frame(false)).clicked() {
                self.settings = true;
            }
            let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 5.0, colour);
        });

        if let Some(notice) = shared.notice.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(YELLOW, notice);
                if ui.button("OK").clicked() {
                    shared.notice = None;
                }
            });
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context, shared: &mut Shared) -> Option<ProjectAction> {
        let mut action = None;
        let window = modal("settings").show(ctx, |ui| {
            ui.set_width(440.0);
            ui.heading("Settings");

            // Leaves room for the heading and "Done" in a small window.
            let height = ctx.content_rect().height() - 180.0;
            egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                ui.set_max_width(ui.available_width() - 10.0); // room for the scroll bar
                section(ui, "Project", |ui| {
                    ui.label(project_name(shared));
                    let path = shared.file.display().to_string();
                    let short = egui::RichText::new(&path).weak();
                    ui.add(egui::Label::new(short).truncate()).on_hover_text(path);
                    ui.horizontal(|ui| {
                        if ui.button("Open...").clicked() {
                            action = Some(ProjectAction::Open);
                        }
                        if ui.button("Save as...").clicked() {
                            action = Some(ProjectAction::SaveAs);
                        }
                        if ui.button("New...").clicked() {
                            action = Some(ProjectAction::New);
                        }
                    });
                    ui.weak("Changes are saved by themselves.");
                });

                section(ui, "Web control", |ui| {
                    ui.checkbox(&mut shared.show.network, "Allow control over the network");
                    if !shared.show.network {
                        return;
                    }
                    if let Some(e) = &shared.network_error {
                        ui.colored_label(RED, e);
                    }
                    egui::Grid::new("web").num_columns(2).show(ui, |ui| {
                        ui.weak("IP address");
                        ui.label(network::ip().to_string());
                        ui.end_row();
                        ui.weak("Port");
                        ui.label(network::PORT.to_string());
                        ui.end_row();
                        ui.weak("Address");
                        ui.horizontal(|ui| {
                            let address = network::address("");
                            ui.label(&address);
                            if ui.button("Copy").clicked() {
                                ui.copy_text(address);
                            }
                        });
                        ui.end_row();
                    });
                    ui.weak("Open the address on a phone to switch scenes. Anyone on this network can, there is no password. For Companion, right-click a scene.");
                });

                section(ui, "USB interface", |ui| {
                    match &shared.status {
                        Status::NotFound => _ = ui.colored_label(YELLOW, "Not found. Plug in the USB cable."),
                        Status::Failed(e) => _ = ui.colored_label(RED, e),
                        Status::Connected => _ = ui.colored_label(GREEN, "Connected"),
                    }
                    ui.radio_value(&mut shared.show.port, None, "Find automatically");
                    for port in &shared.ports {
                        ui.radio_value(&mut shared.show.port, Some(port.clone()), port);
                    }
                });
            });

            ui.add_space(10.0);
            ui.add(primary("Done")).clicked()
        });
        if window.inner || window.should_close() || action.is_some() {
            self.settings = false;
        }
        action
    }

    fn patch_tab(&mut self, ui: &mut egui::Ui, show: &mut Show) {
        match patch::show(ui, show) {
            Some(patch::Action::Edit(id)) => self.edit_lamp(show, id),
            Some(patch::Action::AddAt(address)) => self.add_lamp(show, address),
            None => {}
        }
    }

    fn add_lamp(&mut self, show: &Show, address: usize) {
        self.lamp_form = Some(LampForm {
            id: None,
            name: format!("Lamp {}", show.lamps.len() + 1),
            address,
            count: 1,
            channels: LAMP_TYPES[0].1.to_vec(),
        });
    }

    fn edit_lamp(&mut self, show: &Show, id: u32) {
        let Some(lamp) = show.lamps.iter().find(|l| l.id == id) else { return };
        self.lamp_form = Some(LampForm {
            id: Some(id),
            name: lamp.name.clone(),
            address: lamp.address,
            count: 1,
            channels: lamp.channels.clone(),
        });
    }
}

fn project_name(shared: &Shared) -> String {
    shared.file.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// One line for everything outside the app. Problems with the lamps come first.
fn status(shared: &Shared) -> (Color32, &'static str) {
    match &shared.status {
        Status::NotFound => (YELLOW, "No interface"),
        Status::Failed(_) => (RED, "Interface error"),
        Status::Connected if shared.show.network && shared.network_error.is_some() => {
            (YELLOW, "Web control error")
        }
        Status::Connected => (GREEN, "Connected"),
    }
}

fn section(ui: &mut egui::Ui, title: &str, contents: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(10.0);
    egui::Frame::new().fill(FIELD).corner_radius(10).inner_margin(14).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.strong(title);
        contents(ui);
    });
}

fn copy_address(ui: &mut egui::Ui, show: &Show, path: &str) {
    let button = ui.add_enabled(show.network, egui::Button::new("Copy Companion address"));
    if button.on_disabled_hover_text("Web control is off. Turn it on in Settings.").clicked() {
        ui.copy_text(network::address(path));
    }
}

/// What a right-click on a scene offers, on every tab.
fn scene_menu(ui: &mut egui::Ui, show: &mut Show, id: u32, naming: &mut Option<(u32, bool)>) {
    copy_address(ui, show, &format!("/scene/{id}/toggle"));
    ui.separator();
    if ui.button("Edit scene...").clicked() {
        *naming = Some((id, false));
    }
    if ui.button("Replace with current look").clicked() {
        show.update_scene(id);
    }
    ui.menu_button("Delete", |ui| {
        if ui.button("Yes, delete this scene").clicked() {
            show.remove_scene(id);
        }
    });
}

/// Live mode, master and fade time, next to the scenes they act on.
fn levels(ui: &mut egui::Ui, show: &mut Show, designing: bool) {
    ui.vertical_centered_justified(|ui| {
        let live = show.live_mode();
        ui.scope(|ui| {
            ui.spacing_mut().button_padding.x = 2.0;
            let button = egui::Button::new("Live mode").min_size(vec2(0.0, 34.0)).selected(live);
            let hint = "When on, the Design tab does not change the lamps. Save what you make as a scene, unsaved looks go away when you turn this off.";
            if ui.add(button).on_hover_text(hint).clicked() {
                show.set_live_mode(!live);
            }
        });
        ui.add_space(4.0);
        if live && designing {
            ui.disable();
        }
        ui.weak("Master");
        let height = ui.available_height() - 76.0;
        tall_fader(ui, "Master", &mut show.master, height);
        ui.add_space(4.0);
        let fade = ui.weak("Fade");
        ui.add(egui::DragValue::new(&mut show.fade_seconds).range(0.0..=10.0).speed(0.05).fixed_decimals(1).suffix(" s"))
            .labelled_by(fade.id)
            .on_hover_text("Drag, or click to type");
    });
}

/// Roughly how a lamp looks to the eye, for the previews.
fn preview(channels: &[Role], look: &Look) -> Color32 {
    let mut rgb = [0.0_f32; 3];
    if !channels.iter().any(|r| r.is_light()) {
        rgb = [255.0, 215.0, 150.0]; // plain dimmer lamps are usually warm white
    }
    for (role, value) in channels.iter().zip(&look.values) {
        let mix = match role {
            Role::Red => [1.0, 0.0, 0.0],
            Role::Green => [0.0, 1.0, 0.0],
            Role::Blue => [0.0, 0.0, 1.0],
            Role::White => [1.0, 1.0, 1.0],
            Role::CoolWhite => [0.8, 0.9, 1.0],
            Role::WarmWhite => [1.0, 0.8, 0.55],
            Role::Amber => [1.0, 0.6, 0.0],
            Role::Uv => [0.35, 0.0, 0.8],
            _ => continue,
        };
        for (total, part) in rgb.iter_mut().zip(mix) {
            *total += part * value;
        }
    }
    screen(rgb.map(|c| c.min(255.0) * look.brightness))
}

impl App {
    fn lamp_list(&mut self, ui: &mut egui::Ui, show: &mut Show) {
        ui.horizontal(|ui| {
            ui.heading("Lamps");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("None").clicked() {
                    self.selected.clear();
                }
                if ui.button("All").clicked() {
                    self.selected = show.lamps.iter().map(|l| l.id).collect();
                }
            });
        });
        if show.lamps.is_empty() {
            ui.weak("Add your lamps on the Patch tab first.");
        }
        let mut chips = Vec::new();
        // "LED PAR #1" and "LED PAR #2" form the group "LED PAR".
        let mut groups: Vec<(&str, Vec<(&str, &Lamp)>)> = Vec::new();
        for lamp in &show.lamps {
            let (group, number) = lamp.name.split_once(" #").unwrap_or((&lamp.name, "1"));
            match groups.iter_mut().find(|(name, _)| *name == group) {
                Some((_, lamps)) => lamps.push((number, lamp)),
                None => groups.push((group, vec![(number, lamp)])),
            }
        }
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for (name, lamps) in groups {
                ui.add_space(6.0);
                let header = egui::Button::new(name).frame(false);
                if ui.add(header).on_hover_text("Select this group").clicked() {
                    self.selected = lamps.iter().map(|(_, l)| l.id).collect();
                }
                ui.horizontal_wrapped(|ui| {
                    for (number, lamp) in lamps {
                        let selected = self.selected.contains(&lamp.id);
                        let chip = lamp_chip(ui, lamp, number, selected);
                        if chip.clicked() && !self.selected.remove(&lamp.id) {
                            self.selected.insert(lamp.id);
                        }
                        if chip.secondary_clicked() && !selected {
                            self.selected = [lamp.id].into();
                        }
                        chips.push(chip);
                    }
                });
            }
        });
        for chip in chips {
            chip.context_menu(|ui| self.copy_paste(ui, show));
        }
    }

    /// Copies the settings of the selected lamps, and pastes them onto lamps of the same type.
    fn copy_paste(&mut self, ui: &mut egui::Ui, show: &mut Show) {
        let selected = |l: &&mut Lamp| self.selected.contains(&l.id);
        let mut lamps: Vec<_> = show.lamps.iter_mut().filter(selected).collect();
        let copy = ui.add_enabled(!lamps.is_empty(), egui::Button::new("Copy settings"));
        if copy.clicked() {
            self.copied = lamps.iter().map(|l| (l.channels.clone(), l.design().clone())).collect();
        }
        let fits = lamps.iter().any(|l| self.copied.iter().any(|(channels, _)| *channels == l.channels));
        let paste = ui
            .add_enabled(fits, egui::Button::new("Paste settings"))
            .on_disabled_hover_text("Copy the settings of a lamp of the same type first.");
        if paste.clicked() {
            // Of several copied lamps, the first goes to the first of that type, and so on.
            let mut done: Vec<Vec<Role>> = Vec::new();
            for lamp in &mut lamps {
                let looks: Vec<_> = self.copied.iter().filter(|(c, _)| *c == lamp.channels).collect();
                let n = done.iter().filter(|c| **c == lamp.channels).count();
                if let Some((_, look)) = looks.get(n % looks.len().max(1)) {
                    lamp.set_look(look.clone());
                }
                done.push(lamp.channels.clone());
            }
            show.design_changed(&self.selected);
        }
    }

    fn colour_panel(&mut self, ui: &mut egui::Ui, show: &mut Show) {
        ui.heading("Colour");
        if show.live_mode() {
            ui.colored_label(YELLOW, "Live mode: lamps stay as they are");
        }
        if !self.selected.is_empty() {
            ui.horizontal(|ui| self.copy_paste(ui, show));
        }
        let mut lamps: Vec<&mut Lamp> =
            show.lamps.iter_mut().filter(|l| self.selected.contains(&l.id)).collect();
        if lamps.is_empty() {
            ui.weak("Click lamps on the left to control them.");
            return;
        }
        let mut changed = false;
        let mut effect = None;

        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(ui.available_width() - 10.0); // room for the scroll bar
            let shown = Look { brightness: 1.0, ..lamps[0].design().clone() };
            let full = preview(&lamps[0].channels, &shown);
            let mut brightness = lamps[0].design().brightness;
            if fader(ui, "Brightness", &mut brightness, 100.0, " %", |t| BACKGROUND.lerp_to_gamma(full, t)) {
                lamps.iter_mut().for_each(|l| l.set_brightness(brightness));
                changed = true;
            }
            if lamps.len() > 1 {
                egui::CollapsingHeader::new("Brightness of each lamp").default_open(true).show(ui, |ui| {
                    // Lamps without a number form a group of their own.
                    let parts = |l: &Lamp| match l.name.split_once(" #") {
                        Some((group, number)) => (group.to_string(), number.to_string()),
                        None => (l.name.clone(), String::new()),
                    };
                    for group in lamps.chunk_by_mut(|a, b| parts(a).0 == parts(b).0) {
                        ui.weak(parts(group[0]).0);
                        egui::Grid::new(group[0].id).spacing([10.0, 4.0]).show(ui, |ui| {
                            for (i, lamp) in group.iter_mut().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    ui.label(parts(lamp).1);
                                    let mut brightness = lamp.design().brightness;
                                    if percent(ui, &lamp.name, &mut brightness) {
                                        lamp.set_brightness(brightness);
                                        changed = true;
                                    }
                                });
                                if i % 3 == 2 {
                                    ui.end_row();
                                }
                            }
                        });
                    }
                });
            }

            let coloured = lamps.iter().find(|l| l.has(Role::Red));
            if let Some(lamp) = coloured {
                let current = [Role::Red, Role::Green, Role::Blue]
                    .map(|role| lamp.value(role).unwrap_or(0.0).round() as u8);
                let mut picked = None;
                ui.add_space(6.0);
                egui::Grid::new("swatches").min_col_width(0.0).spacing([5.0, 6.0]).show(ui, |ui| {
                    for (i, (name, rgb)) in SWATCHES.iter().enumerate() {
                        if swatch(ui, name, *rgb, *rgb == current).clicked() {
                            picked = Some(*rgb);
                        }
                        if i % 6 == 5 {
                            ui.end_row();
                        }
                    }
                });
                ui.add_space(6.0);
                if lamp_colour(self.hue, self.strength) != current {
                    let (hue, strength) = hue_strength(current);
                    self.strength = strength;
                    if strength > 0.0 {
                        self.hue = hue;
                    }
                }
                if colour_field(ui, "Colour", &mut self.hue, &mut self.strength) {
                    picked = Some(lamp_colour(self.hue, self.strength));
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let mut typed = current;
                    for (name, value) in ["Red", "Green", "Blue"].into_iter().zip(&mut typed) {
                        let label = ui.weak(name);
                        // Only the finished number, or typing 255 would flash 2 and 25 first.
                        ui.add(egui::DragValue::new(value).update_while_editing(false)).labelled_by(label.id);
                    }
                    if typed != current {
                        picked = Some(typed);
                    }
                });
                if let Some(rgb) = picked {
                    for lamp in &mut lamps {
                        lamp.set_rgb(rgb);
                        // Picking a colour on a dark lamp should show that colour.
                        if lamp.design().brightness == 0.0 {
                            lamp.set_brightness(1.0);
                        }
                    }
                    changed = true;
                }

                ui.add_space(6.0);
                ui.weak("Effect");
                let current = lamps.iter().find(|l| l.has(Role::Red)).and_then(|l| l.design().effect);
                let mut speed = current.map_or(0.4, |e| e.speed);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    ui.spacing_mut().button_padding.x = 9.0;
                    let none = egui::Button::new("No effect").selected(current.is_none());
                    if ui.add(none).clicked() {
                        effect = Some((None, speed));
                    }
                    for (kind, name, hint) in Kind::ALL {
                        let on = current.is_some_and(|e| e.kind == kind);
                        if ui.add(egui::Button::new(name).selected(on)).on_hover_text(hint).clicked() {
                            effect = Some((Some(kind), speed));
                        }
                    }
                });
                if current.is_some() && fader(ui, "Effect speed", &mut speed, 100.0, " %", |_| HOVER) {
                    lamps.iter_mut().for_each(|l| l.set_effect_speed(speed));
                    changed = true;
                }
                if effect.is_some_and(|(kind, _)| kind.is_some()) {
                    for lamp in lamps.iter_mut().filter(|l| l.has(Role::Red)) {
                        if lamp.design().brightness == 0.0 {
                            lamp.set_brightness(1.0);
                        }
                    }
                }
            }

            if lamps.iter().any(|l| l.has(Role::CoolWhite) || l.has(Role::WarmWhite)) {
                ui.add_space(6.0);
                ui.weak("White lamps");
                ui.horizontal_wrapped(|ui| {
                    use Role::*;
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.spacing_mut().button_padding.x = 9.0;
                    let whites: [(&str, &[Role]); 4] = [
                        ("Cool", &[CoolWhite]),
                        ("Warm", &[WarmWhite]),
                        ("Amber", &[Amber]),
                        ("Full", &[CoolWhite, WarmWhite, Amber]),
                    ];
                    for (name, lit) in whites {
                        if ui.button(name).clicked() {
                            for lamp in lamps.iter_mut().filter(|l| !l.has(Red)) {
                                lamp.set_only(lit);
                                if lamp.design().brightness == 0.0 {
                                    lamp.set_brightness(1.0);
                                }
                            }
                            changed = true;
                        }
                    }
                });
            }

            // Everything the colour picker does not cover, one slider per job.
            let mut extra: Vec<(Role, usize)> = Vec::new();
            for lamp in &lamps {
                for (i, role) in lamp.channels.iter().enumerate() {
                    let covered = matches!(role, Role::Dimmer | Role::Red | Role::Green | Role::Blue);
                    let known = |(r, n): &(Role, usize)| r == role && (*role != Role::Other || *n == i);
                    if !covered && !extra.iter().any(known) {
                        extra.push((*role, i));
                    }
                }
            }
            ui.add_space(6.0);
            for (role, index) in extra {
                let hits = |(i, r): (usize, &Role)| r == &role && (role != Role::Other || i == index);
                let find = |l: &Lamp| l.channels.iter().enumerate().position(hits);
                let mut value = lamps
                    .iter()
                    .find_map(|l| l.design().values.get(find(l)?).copied())
                    .unwrap_or(0.0);
                let label = match role {
                    Role::Other => format!("Channel {}", index + 1),
                    _ => role.label().to_string(),
                };
                let full = preview(&[role], &Look { brightness: 1.0, values: vec![255.0], effect: None });
                let mut level = value / 255.0;
                if fader(ui, &label, &mut level, 255.0, "", |t| BACKGROUND.lerp_to_gamma(full, t)) {
                    value = (level * 255.0).round();
                    for lamp in &mut lamps {
                        if let Some(i) = find(lamp) {
                            lamp.set_channel(i, value);
                        }
                    }
                    changed = true;
                }
            }
        });
        if let Some((kind, speed)) = effect {
            show.set_effect(&self.selected, kind, speed);
            changed = true;
        }
        if changed {
            show.design_changed(&self.selected);
        }
    }

    fn scene_grid(&mut self, ui: &mut egui::Ui, show: &mut Show) {
        ui.heading("Scenes");
        let text = match self.selected.len() {
            0 => "+ Save all lamps as scene".to_string(),
            1 => "+ Save 1 lamp as scene".to_string(),
            n => format!("+ Save {n} lamps as scene"),
        };
        if ui.add_enabled(!show.lamps.is_empty(), primary(text)).clicked() {
            self.naming = Some((show.save_scene(&self.selected), false));
        }
        ui.weak(if show.scenes.is_empty() {
            "Select lamps, make a look you like, then save it."
        } else {
            "Click a scene to load it. Right-click for more."
        });
        ui.add_space(6.0);

        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let ids: Vec<u32> = show.scenes.iter().map(|s| s.id).collect();
                for id in ids {
                    let (rect, tile) = ui.allocate_exact_size(vec2(150.0, 68.0), Sense::click());
                    if let Some(scene) = show.scene(id) {
                        paint_scene(ui, show, scene, rect, egui::CornerRadius::same(10), &tile);
                    }
                    if tile.clicked() {
                        show.design_scene(id);
                        // Selecting its lamps makes the next step, changing it, one click.
                        if let Some(scene) = show.scene(id) {
                            self.selected = scene.looks.keys().copied().collect();
                        }
                    }
                    tile.context_menu(|ui| scene_menu(ui, show, id, &mut self.naming));
                }
            });
        });
    }

    fn name_window(&mut self, ctx: &egui::Context, show: &mut Show) {
        let Some((id, focused)) = &mut self.naming else { return };
        let mut done = false;
        let show_fade = show.fade_seconds;
        let Some(scene) = show.scene_mut(*id) else { return };
        let (id, mut priority) = (*id, scene.priority);
        modal("scene name").show(ctx, |ui| {
            ui.heading("Scene");
            ui.weak("Name");
            let field = ui.text_edit_singleline(&mut scene.name);
            if !*focused {
                field.request_focus();
                *focused = true;
            }
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let mut own = scene.fade_seconds.is_some();
                if ui.checkbox(&mut own, "Own fade").changed() {
                    scene.fade_seconds = own.then_some(show_fade);
                }
                let mut seconds = scene.fade_seconds.unwrap_or(show_fade);
                let value = egui::DragValue::new(&mut seconds).range(0.0..=60.0).speed(0.05).fixed_decimals(1).suffix(" s");
                if ui.add_enabled(own, value).on_hover_text("Drag, or click to type").changed() {
                    scene.fade_seconds = Some(seconds);
                }
            });
            ui.weak(if scene.fade_seconds.is_some() {
                "Used when this scene turns on and off."
            } else {
                "Uses the Fade on the left."
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let label = ui.label("Priority");
                let value = egui::DragValue::new(&mut priority).range(1..=9).speed(0.05);
                ui.add(value).labelled_by(label.id).on_hover_text("Drag, or click to type");
                ui.weak("1 is low, 9 is high");
            });
            ui.weak("Lamps in several scenes show the highest one.");
            ui.add_space(6.0);
            done = ui.add(primary("Done")).clicked() || enter;
        });
        show.set_priority(id, priority);
        if done {
            self.naming = None;
        }
    }

    fn lamp_window(&mut self, ctx: &egui::Context, show: &mut Show) {
        let Some(form) = &mut self.lamp_form else { return };
        let mut close = false;
        modal("lamp").show(ctx, |ui| {
            ui.set_width(430.0);
            ui.heading(if form.id.is_some() { "Edit lamp" } else { "Add lamp" });
            egui::Grid::new("lamp form").num_columns(2).show(ui, |ui| {
                ui.label("Name");
                ui.text_edit_singleline(&mut form.name);
                ui.end_row();

                ui.label("DMX address");
                ui.add(egui::DragValue::new(&mut form.address).range(1..=DMX_CHANNELS))
                    .on_hover_text("The number set on the lamp itself");
                ui.end_row();

                if form.id.is_none() {
                    ui.label("How many");
                    ui.add(egui::DragValue::new(&mut form.count).range(1..=64))
                        .on_hover_text("Each lamp gets the next free address");
                    ui.end_row();
                }

                ui.label("Type");
                let known = LAMP_TYPES.iter().find(|(_, roles)| **roles == form.channels[..]);
                egui::ComboBox::from_id_salt("type")
                    .width(220.0)
                    .selected_text(known.map_or("Custom", |(name, _)| name))
                    .show_ui(ui, |ui| {
                        for (name, roles) in LAMP_TYPES {
                            if ui.selectable_label(form.channels == roles, name).clicked() {
                                form.channels = roles.to_vec();
                            }
                        }
                    });
                ui.end_row();
            });

            ui.separator();
            ui.label("Channels, in the order of the lamp's manual:");
            egui::ScrollArea::vertical().max_height(230.0).show(ui, |ui| {
                for (i, role) in form.channels.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("{:>2}", i + 1));
                        egui::ComboBox::from_id_salt(("channel", i))
                            .selected_text(role.label())
                            .show_ui(ui, |ui| {
                                for option in Role::ALL {
                                    ui.selectable_value(role, option, option.label());
                                }
                            });
                    });
                }
            });
            ui.horizontal(|ui| {
                if ui.button("+ Channel").clicked() {
                    form.channels.push(Role::Other);
                }
                if ui.add_enabled(form.channels.len() > 1, egui::Button::new("- Channel")).clicked() {
                    form.channels.pop();
                }
            });
            ui.separator();

            let last = form.address + form.count * form.channels.len() - 1;
            let fits = last <= DMX_CHANNELS;
            let shared_with = show.lamps.iter().find(|l| {
                Some(l.id) != form.id && l.address <= last && form.address <= l.last_channel()
            });
            if !fits {
                ui.colored_label(RED, format!("Needs channels up to {last}. DMX ends at 512."));
            } else if let Some(lamp) = shared_with {
                ui.colored_label(YELLOW, format!("Shares DMX channels with \"{}\".", lamp.name));
            } else {
                ui.label(format!("Uses DMX channels {} to {last}.", form.address));
            }

            ui.horizontal(|ui| {
                let text = if form.id.is_some() { "Save" } else { "Add" };
                if ui.add_enabled(fits, primary(text)).clicked() {
                    if let Some(id) = form.id {
                        show.change_lamp(id, form.name.clone(), form.address, form.channels.clone());
                    } else {
                        self.selected.clear();
                        for n in 0..form.count {
                            let name = if form.count == 1 {
                                form.name.clone()
                            } else {
                                format!("{} #{}", form.name, n + 1)
                            };
                            let address = form.address + n * form.channels.len();
                            self.selected.insert(show.add_lamp(name, address, form.channels.clone()));
                        }
                    }
                    close = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
                if let Some(id) = form.id {
                    ui.menu_button("Delete", |ui| {
                        if ui.button("Yes, delete this lamp").clicked() {
                            show.remove_lamp(id);
                            self.selected.remove(&id);
                            close = true;
                        }
                    });
                }
            });
        });
        if close {
            self.lamp_form = None;
        }
    }
}

fn swatch(ui: &mut egui::Ui, name: &str, lamp: [u8; 3], current: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
    let radius = if response.hovered() { 16.0 } else { 14.0 };
    ui.painter().circle_filled(rect.center(), radius, screen(lamp.map(f32::from)));
    if current || response.has_focus() {
        ui.painter().circle_stroke(rect.center(), 16.5, Stroke::new(2.0, TEXT));
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, current, name));
    response.on_hover_text(name)
}

fn lamp_chip(ui: &mut egui::Ui, lamp: &Lamp, number: &str, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(45.0, 52.0), Sense::click());
    let (fill, text) = match selected {
        true => (ON, TEXT),
        false if response.hovered() || response.has_focus() => (HOVER, TEXT),
        false => (CONTROL, TEXT),
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 10.0, fill);
    let light = rect.center_top() + vec2(0.0, 18.0);
    painter.circle(light, 10.0, preview(&lamp.channels, &lamp.design_now()), Stroke::new(1.5, BACKGROUND));
    let font = egui::FontId::proportional(13.0);
    painter.text(rect.center_bottom() - vec2(0.0, 5.0), egui::Align2::CENTER_BOTTOM, number, font, text);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, true, selected, &lamp.name)
    });
    response.on_hover_text(format!("{}, DMX {}-{}", lamp.name, lamp.address, lamp.last_channel()))
}

/// Draws a scene button into `rect`: name, and one colour per lamp below it. Light when on.
fn paint_scene(
    ui: &egui::Ui,
    show: &Show,
    scene: &Scene,
    rect: egui::Rect,
    corners: egui::CornerRadius,
    response: &egui::Response,
) {
    let (fill, text) = match scene.on {
        true => (ON, TEXT),
        false if response.hovered() || response.has_focus() => (HOVER, TEXT),
        false => (CONTROL, TEXT),
    };
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, corners, fill);
    if scene.on && response.has_focus() {
        painter.rect_stroke(rect, corners, (2.0, GREEN), StrokeKind::Inside);
    }
    let font = egui::FontId::proportional(15.0);
    let mut name_area = rect;
    let mut details = Vec::new();
    if scene.priority != NORMAL_PRIORITY {
        details.push(format!("P{}", scene.priority));
    }
    if let Some(seconds) = scene.fade_seconds {
        details.push(format!("{seconds:.1} s"));
    }
    if !details.is_empty() {
        let at = rect.right_top() + vec2(-12.0, 13.0);
        let small = egui::FontId::proportional(12.0);
        let shown = painter.text(at, egui::Align2::RIGHT_TOP, details.join("  "), small, text);
        name_area.max.x = shown.left() - 6.0;
    }
    painter.with_clip_rect(name_area.intersect(painter.clip_rect())).text(
        rect.min + vec2(12.0, 11.0),
        egui::Align2::LEFT_TOP,
        &scene.name,
        font,
        text,
    );

    let colours: Vec<Color32> = show
        .lamps
        .iter()
        .filter_map(|l| {
            let look = scene.looks.get(&l.id)?;
            // The colours of an effect, but not its dark moments.
            let look = Look { brightness: look.brightness, ..look.at(&l.channels, 0.0) };
            Some(preview(&l.channels, &look))
        })
        .collect();
    let bar = egui::Rect::from_min_max(rect.left_bottom() + vec2(12.0, -20.0), rect.max - vec2(12.0, 12.0));
    let width = bar.width() / colours.len().max(1) as f32;
    let last = colours.len().saturating_sub(1);
    for (i, colour) in colours.into_iter().enumerate() {
        let min = bar.min + vec2(i as f32 * width, 0.0);
        let round = |end: bool| if end { 4 } else { 0 };
        let corners = egui::CornerRadius {
            nw: round(i == 0),
            sw: round(i == 0),
            ne: round(i == last),
            se: round(i == last),
        };
        painter.rect_filled(egui::Rect::from_min_size(min, vec2(width, bar.height())), corners, colour);
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, scene.on, &scene.name)
    });
}
