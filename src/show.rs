//! Lamps, scenes and the maths that turns them into 512 DMX values.

use crate::effect::{Effect, Kind};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub const DMX_CHANNELS: usize = 512;

/// Size of a scene button on the Live tab, in steps of its grid.
pub const BUTTON: (usize, usize) = (8, 3);
pub const NORMAL_PRIORITY: u8 = 5;

fn normal_priority() -> u8 {
    NORMAL_PRIORITY
}

/// What one DMX channel of a lamp does.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum Role {
    Dimmer,
    Red,
    Green,
    Blue,
    White,
    CoolWhite,
    WarmWhite,
    Amber,
    Uv,
    Strobe,
    Pan,
    Tilt,
    Other,
}

impl Role {
    pub const ALL: [Role; 13] = [
        Role::Dimmer,
        Role::Red,
        Role::Green,
        Role::Blue,
        Role::White,
        Role::CoolWhite,
        Role::WarmWhite,
        Role::Amber,
        Role::Uv,
        Role::Strobe,
        Role::Pan,
        Role::Tilt,
        Role::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Role::Dimmer => "Dimmer",
            Role::Red => "Red",
            Role::Green => "Green",
            Role::Blue => "Blue",
            Role::White => "White",
            Role::CoolWhite => "Cool white",
            Role::WarmWhite => "Warm white",
            Role::Amber => "Amber / yellow",
            Role::Uv => "UV",
            Role::Strobe => "Strobe",
            Role::Pan => "Pan",
            Role::Tilt => "Tilt",
            Role::Other => "Other",
        }
    }

    /// Light-emitting channels: these follow brightness when a lamp has no dimmer.
    pub fn is_light(self) -> bool {
        use Role::*;
        matches!(self, Red | Green | Blue | White | CoolWhite | WarmWhite | Amber | Uv)
    }
}

/// `brightness` is 0..=1. `values` holds one 0..=255 value per lamp channel.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct Look {
    pub brightness: f32,
    pub values: Vec<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<Effect>,
}

impl Look {
    /// The look at one moment of its effect.
    pub fn at(&self, channels: &[Role], phase: f32) -> Look {
        let mut look = Look { effect: None, ..self.clone() };
        if let Some(effect) = self.effect {
            effect.apply(&mut look, channels, phase);
        }
        look
    }
}

/// On its way from this look to the lamp's own look.
#[derive(Clone)]
struct Fade {
    from: Look,
    elapsed: f32,
    seconds: f32,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Lamp {
    pub id: u32,
    pub name: String,
    /// First DMX channel, counted from 1 like on the lamp's own display.
    pub address: usize,
    pub channels: Vec<Role>,
    pub look: Look,
    #[serde(skip)]
    fade: Option<Fade>,
    /// How far the effect of `look` has got.
    #[serde(skip)]
    phase: f32,
    /// In live mode, what the Design tab works on instead of `look`. It never reaches the lamp.
    #[serde(skip)]
    draft: Option<Look>,
    #[serde(skip)]
    draft_phase: f32,
    /// The scene it shows. `None` after a change by hand.
    #[serde(skip)]
    source: Option<u32>,
}

impl Lamp {
    pub fn last_channel(&self) -> usize {
        self.address + self.channels.len().max(1) - 1
    }

    pub fn has(&self, role: Role) -> bool {
        self.channels.contains(&role)
    }

    /// The look the Design tab works on.
    pub fn design(&self) -> &Look {
        self.draft.as_ref().unwrap_or(&self.look)
    }

    /// The same at this moment, with its effect running.
    pub fn design_now(&self) -> Look {
        match &self.draft {
            Some(draft) => draft.at(&self.channels, self.draft_phase),
            None => self.output(),
        }
    }

    pub fn value(&self, role: Role) -> Option<f32> {
        let i = self.channels.iter().position(|r| *r == role)?;
        self.design().values.get(i).copied()
    }

    /// Every change from the Design tab goes through here, so none reaches the lamp in live mode.
    fn edit(&mut self) -> (&[Role], &mut Look) {
        let look = match &mut self.draft {
            Some(draft) => draft,
            None => {
                self.fade = None;
                &mut self.look
            }
        };
        look.values.resize(self.channels.len(), 0.0);
        (&self.channels, look)
    }

    /// Sets the colour. White LEDs join in for the white part, amber and UV go off.
    /// Lamps without red, green and blue keep what they have.
    pub fn set_rgb(&mut self, [r, g, b]: [u8; 3]) {
        if !self.has(Role::Red) {
            return;
        }
        let (channels, look) = self.edit();
        // The effect would hide the picked colour.
        look.effect = look.effect.filter(|e| !e.kind.has_own_colour());
        for (role, value) in channels.iter().zip(&mut look.values) {
            *value = match role {
                Role::Red => r as f32,
                Role::Green => g as f32,
                Role::Blue => b as f32,
                Role::White => r.min(g).min(b) as f32,
                Role::Amber | Role::Uv => 0.0,
                _ => continue,
            };
        }
    }

    pub fn set_brightness(&mut self, brightness: f32) {
        self.edit().1.brightness = brightness;
    }

    /// Lights only these channels, for lamps that mix whites.
    pub fn set_only(&mut self, lit: &[Role]) {
        let (channels, look) = self.edit();
        for (role, value) in channels.iter().zip(&mut look.values) {
            if role.is_light() {
                *value = if lit.contains(role) { 255.0 } else { 0.0 };
            }
        }
    }

    pub fn set_channel(&mut self, index: usize, value: f32) {
        if let Some(v) = self.edit().1.values.get_mut(index) {
            *v = value;
        }
    }

    /// Replaces the whole look and starts its effect from the beginning.
    pub fn set_look(&mut self, look: Look) {
        *self.edit().1 = look;
        let phase = if self.draft.is_some() { &mut self.draft_phase } else { &mut self.phase };
        *phase = 0.0;
    }

    pub fn set_effect_speed(&mut self, speed: f32) {
        if let Some(effect) = &mut self.edit().1.effect {
            effect.speed = speed;
        }
    }

    fn fade_to(&mut self, mut to: Look, seconds: f32) {
        to.values.resize(self.channels.len(), 0.0);
        self.look.values.resize(self.channels.len(), 0.0);
        self.fade = Some(Fade { from: self.output(), elapsed: 0.0, seconds });
        self.look = to;
    }

    /// What the lamp shows at this moment.
    pub fn output(&self) -> Look {
        let mut look = self.look.at(&self.channels, self.phase);
        let Some(fade) = &self.fade else { return look };
        let t = if fade.seconds > 0.0 { (fade.elapsed / fade.seconds).min(1.0) } else { 1.0 };
        let mix = |a: f32, b: f32| a + (b - a) * t;
        look.brightness = mix(fade.from.brightness, look.brightness);
        for ((role, to), from) in self.channels.iter().zip(&mut look.values).zip(&fade.from.values) {
            // Program and strobe channels have steps, so sliding through them would flicker.
            if !matches!(role, Role::Strobe | Role::Other) {
                *to = mix(*from, *to);
            }
        }
        look
    }

    fn tick(&mut self, dt: f32) {
        if let Some(effect) = self.look.effect {
            self.phase = effect.advance(self.phase, dt);
        }
        if let Some(effect) = self.draft.as_ref().and_then(|d| d.effect) {
            self.draft_phase = effect.advance(self.draft_phase, dt);
        }
        if let Some(fade) = &mut self.fade {
            fade.elapsed += dt;
            if fade.elapsed >= fade.seconds {
                self.fade = None;
            }
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Scene {
    /// Never reused, so Companion buttons keep pointing at the right scene.
    pub id: u32,
    pub name: String,
    /// Only the lamps this scene controls.
    pub looks: BTreeMap<u32, Look>,
    /// Top left corner of its button on the Live tab, in grid steps.
    #[serde(default)]
    pub place: (usize, usize),
    /// Column and row in projects from before 1.1, where buttons could not touch.
    #[serde(default, rename = "cell", skip_serializing)]
    old_cell: Option<(usize, usize)>,
    /// Of the scenes that are on, a lamp shows the one with the highest number.
    #[serde(default = "normal_priority")]
    pub priority: u8,
    /// Its own fade time. `None` uses the one of the show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade_seconds: Option<f32>,
    #[serde(skip)]
    pub on: bool,
    /// Counts up with every start, so the latest scene is known.
    #[serde(skip)]
    started: u64,
}

impl Scene {
    /// Whether the buttons share a part of an edge. A corner is not enough.
    pub fn touches(&self, other: &Scene) -> bool {
        let ((x, y), (ox, oy)) = (self.place, other.place);
        let (dx, dy) = (x.abs_diff(ox), y.abs_diff(oy));
        (dx == BUTTON.0 && dy < BUTTON.1) || (dy == BUTTON.1 && dx < BUTTON.0)
    }
}

fn overlap(a: (usize, usize), b: (usize, usize)) -> bool {
    a.0.abs_diff(b.0) < BUTTON.0 && a.1.abs_diff(b.1) < BUTTON.1
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Show {
    pub lamps: Vec<Lamp>,
    pub scenes: Vec<Scene>,
    pub master: f32,
    pub fade_seconds: f32,
    /// Serial port picked by hand. `None` finds the interface automatically.
    pub port: Option<String>,
    /// Lets Companion control scenes over the network.
    pub network: bool,
    next_id: u32,
    next_scene_id: u32,
    #[serde(skip)]
    pub blackout: bool,
    #[serde(skip)]
    live_mode: bool,
}

impl Default for Show {
    fn default() -> Self {
        Show {
            lamps: Vec::new(),
            scenes: Vec::new(),
            master: 1.0,
            fade_seconds: 1.0,
            port: None,
            network: true,
            next_id: 1,
            next_scene_id: 1,
            blackout: false,
            live_mode: false,
        }
    }
}

impl Show {
    pub fn live_mode(&self) -> bool {
        self.live_mode
    }

    /// In live mode the Design tab works on a copy, so the lamps show only what is played.
    /// Leaving it drops the copy, so the lamps never jump.
    pub fn set_live_mode(&mut self, on: bool) {
        self.live_mode = on;
        for lamp in &mut self.lamps {
            lamp.draft = on.then(|| lamp.look.clone());
            lamp.draft_phase = lamp.phase;
        }
    }

    pub fn add_lamp(&mut self, name: String, address: usize, channels: Vec<Role>) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let mut lamp = Lamp {
            id,
            name,
            address,
            look: Look { values: vec![0.0; channels.len()], ..Look::default() },
            channels,
            fade: None,
            phase: 0.0,
            draft: None,
            draft_phase: 0.0,
            source: None,
        };
        // Colour is ready, so raising brightness is enough to see the lamp.
        lamp.set_only(&[Role::Red, Role::Green, Role::Blue, Role::White, Role::CoolWhite, Role::WarmWhite]);
        lamp.draft = self.live_mode.then(|| lamp.look.clone());
        self.lamps.push(lamp);
        id
    }

    pub fn change_lamp(&mut self, id: u32, name: String, address: usize, channels: Vec<Role>) {
        if let Some(lamp) = self.lamps.iter_mut().find(|l| l.id == id) {
            lamp.fade = None;
            for look in [&mut lamp.look].into_iter().chain(&mut lamp.draft) {
                look.values.resize(channels.len(), 0.0);
            }
            lamp.name = name;
            lamp.address = address;
            lamp.channels = channels;
        }
    }

    pub fn remove_lamp(&mut self, id: u32) {
        self.lamps.retain(|l| l.id != id);
        for scene in &mut self.scenes {
            scene.looks.remove(&id);
        }
    }

    pub fn next_free_address(&self) -> usize {
        self.lamps.iter().map(|l| l.last_channel() + 1).max().unwrap_or(1).min(DMX_CHANNELS)
    }

    /// Whether the lamp can sit at this address without leaving DMX or touching another lamp.
    pub fn can_move(&self, id: u32, address: usize) -> bool {
        let Some(lamp) = self.lamps.iter().find(|l| l.id == id) else { return false };
        let last = address + lamp.last_channel() - lamp.address;
        address >= 1
            && last <= DMX_CHANNELS
            && self.lamps.iter().all(|l| l.id == id || l.address > last || l.last_channel() < address)
    }

    pub fn move_lamp(&mut self, id: u32, address: usize) {
        if self.can_move(id, address)
            && let Some(lamp) = self.lamps.iter_mut().find(|l| l.id == id)
        {
            lamp.address = address;
        }
    }

    pub fn scene(&self, id: u32) -> Option<&Scene> {
        self.scenes.iter().find(|s| s.id == id)
    }

    pub fn scene_mut(&mut self, id: u32) -> Option<&mut Scene> {
        self.scenes.iter_mut().find(|s| s.id == id)
    }

    /// Saves the design of the given lamps (all lamps if none are given). Returns the scene's id.
    pub fn save_scene(&mut self, lamps: &BTreeSet<u32>) -> u32 {
        let id = self.next_scene_id;
        self.next_scene_id += 1;
        let looks = self
            .lamps
            .iter()
            .filter(|l| lamps.is_empty() || lamps.contains(&l.id))
            .map(|l| (l.id, l.design().clone()))
            .collect();
        // One step of space on every side, so a new scene never joins a group by itself.
        let place = (0..)
            .flat_map(|row| (0..5).map(move |column| (column * (BUTTON.0 + 1), row * (BUTTON.1 + 1))))
            .find(|(x, y)| {
                self.scenes.iter().all(|s| {
                    x.abs_diff(s.place.0) > BUTTON.0 || y.abs_diff(s.place.1) > BUTTON.1
                })
            })
            .expect("rows never run out");
        self.scenes.push(Scene {
            id,
            name: format!("Scene {id}"),
            looks,
            place,
            old_cell: None,
            priority: NORMAL_PRIORITY,
            fade_seconds: None,
            on: false,
            started: 0,
        });
        self.mark_designed(id);
        id
    }

    /// Stores the current design of the lamps the scene already controls.
    pub fn update_scene(&mut self, id: u32) {
        let lamps = &self.lamps;
        let Some(scene) = self.scenes.iter_mut().find(|s| s.id == id) else { return };
        for (lamp_id, look) in &mut scene.looks {
            if let Some(lamp) = lamps.iter().find(|l| l.id == *lamp_id) {
                *look = lamp.design().clone();
            }
        }
        self.mark_designed(id);
    }

    /// The scene now equals the design, which the lamps show only outside live mode.
    fn mark_designed(&mut self, id: u32) {
        if self.live_mode {
            return;
        }
        self.mark_on(id);
        for i in 0..self.lamps.len() {
            self.lamps[i].source = self.top_scene(self.lamps[i].id).map(|s| s.id);
        }
    }

    pub fn remove_scene(&mut self, id: u32) {
        self.scenes.retain(|s| s.id != id);
    }

    /// The scene a lamp shows: of those that are on, the one with the highest priority, then with
    /// the fewest lamps, then the latest.
    fn top_scene(&self, lamp: u32) -> Option<&Scene> {
        let on = self.scenes.iter().filter(|s| s.on && s.looks.contains_key(&lamp));
        on.min_by_key(|s| (Reverse(s.priority), s.looks.len(), Reverse(s.started)))
    }

    /// The scenes whose buttons are joined to this one, directly or through others.
    fn group(&self, id: u32) -> BTreeSet<u32> {
        let mut group = BTreeSet::from([id]);
        loop {
            let joined = |s: &&Scene| self.scenes.iter().any(|o| group.contains(&o.id) && o.touches(s));
            let more: Vec<u32> =
                self.scenes.iter().filter(|s| !group.contains(&s.id)).filter(joined).map(|s| s.id).collect();
            if more.is_empty() {
                return group;
            }
            group.extend(more);
        }
    }

    /// The free place closest to the wanted one, for a button that is being moved.
    pub fn free_place(&self, id: u32, (x, y): (f32, f32)) -> (usize, usize) {
        let others: Vec<_> = self.scenes.iter().filter(|s| s.id != id).map(|s| s.place).collect();
        // Past the last button everything is free, so this always finds a place.
        let end = |wanted: f32, places: &mut dyn Iterator<Item = usize>, size: usize| {
            places.max().unwrap_or(0).max(wanted.max(0.0) as usize) + size + 1
        };
        let columns = end(x, &mut others.iter().map(|p| p.0), BUTTON.0);
        let rows = end(y, &mut others.iter().map(|p| p.1), BUTTON.1);
        // Measured in buttons, so it goes to the side where the least of it is covered.
        let distance = |p: &(usize, usize)| {
            let (dx, dy) = (p.0 as f32 - x, p.1 as f32 - y);
            (dx / BUTTON.0 as f32).powi(2) + (dy / BUTTON.1 as f32).powi(2)
        };
        (0..=rows)
            .flat_map(|row| (0..=columns).map(move |column| (column, row)))
            .filter(|place| others.iter().all(|o| !overlap(*place, *o)))
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
            .expect("there is space after the last button")
    }

    /// Gives scenes of older projects a place with space around it. Neighbours for exactly the
    /// same lamps are joined, because they replaced each other before too.
    fn place_old_scenes(&mut self) {
        self.scenes.sort_by_key(|s| s.old_cell.map(|(column, row)| (row, column)));
        for i in 0..self.scenes.len() {
            let Some((column, row)) = self.scenes[i].old_cell else { continue };
            let left = i.checked_sub(1).map(|i| &self.scenes[i]).filter(|left| {
                left.old_cell.is_some_and(|(c, r)| (c + 1, r) == (column, row))
                    && left.looks.keys().eq(self.scenes[i].looks.keys())
            });
            let x = left.map_or(column * (BUTTON.0 + 1), |left| left.place.0 + BUTTON.0);
            self.scenes[i].place = (x, row * (BUTTON.1 + 1));
        }
        self.scenes.iter_mut().for_each(|s| s.old_cell = None);
        self.scenes.sort_by_key(|s| s.id);
    }

    /// Turns one scene on and the others of its group off. Returns the lamps this concerns.
    fn mark_on(&mut self, id: u32) -> BTreeSet<u32> {
        let latest = self.scenes.iter().map(|s| s.started).max().unwrap_or(0);
        let group = self.group(id);
        let mut lamps = BTreeSet::new();
        for scene in self.scenes.iter_mut().filter(|s| group.contains(&s.id)) {
            if scene.on || scene.id == id {
                lamps.extend(scene.looks.keys().copied());
            }
            scene.on = scene.id == id;
            if scene.on {
                scene.started = latest + 1;
            }
        }
        lamps
    }

    /// Fades these lamps to whatever is on top for them, now that this scene went on or off.
    fn show_top_scenes(&mut self, id: u32, lamps: &BTreeSet<u32>, restart: bool) {
        let Some(changed) = self.scene(id) else { return };
        let seconds = changed.fade_seconds.unwrap_or(self.fade_seconds);
        // Lamps that already show a scene give its phase to those joining, so effects stay in step.
        let running: BTreeMap<u32, f32> = self
            .lamps
            .iter()
            .filter_map(|l| Some((l.source?, l.phase)))
            .filter(|(source, _)| !restart || *source != id)
            .collect();
        for i in 0..self.lamps.len() {
            let lamp = &self.lamps[i];
            if !lamps.contains(&lamp.id) {
                continue;
            }
            let top = self.top_scene(lamp.id).map(|s| (s.id, s.looks[&lamp.id].clone()));
            let source = top.as_ref().map(|(id, _)| *id);
            if source == lamp.source && !(restart && source == Some(id)) {
                continue;
            }
            let lamp = &mut self.lamps[i];
            lamp.source = source;
            match top {
                Some((id, look)) => {
                    lamp.fade_to(look, seconds);
                    lamp.phase = running.get(&id).copied().unwrap_or(0.0);
                }
                None => lamp.fade_to(Look { brightness: 0.0, ..lamp.look.clone() }, seconds),
            }
        }
    }

    /// Call this after changing lamps on the Design tab.
    pub fn design_changed(&mut self, lamps: &BTreeSet<u32>) {
        if !self.live_mode {
            self.mark_edited(lamps);
        }
    }

    /// Opens a scene on the Design tab. Outside live mode that also plays it.
    pub fn design_scene(&mut self, id: u32) {
        let Some(scene) = self.scene(id) else { return };
        if !self.live_mode {
            // Nothing may sit on top, or saving the scene again would store the wrong looks.
            self.mark_edited(&scene.looks.keys().copied().collect());
            return self.play_scene(id);
        }
        let scene = scene.clone();
        for lamp in &mut self.lamps {
            if let Some(look) = scene.looks.get(&lamp.id) {
                lamp.set_look(look.clone());
            }
        }
    }

    /// Gives the colour lamps among these an effect, or takes it away.
    pub fn set_effect(&mut self, lamps: &BTreeSet<u32>, kind: Option<Kind>, speed: f32) {
        let mut chosen: Vec<_> =
            self.lamps.iter_mut().filter(|l| lamps.contains(&l.id) && l.has(Role::Red)).collect();
        let count = chosen.len() as u32;
        for (index, lamp) in (0..).zip(&mut chosen) {
            let effect = kind.map(|kind| Effect { kind, speed, index, count });
            lamp.set_look(Look { effect, ..lamp.design().clone() });
        }
    }

    /// Scenes stop counting as on once one of their lamps shows something else.
    fn mark_edited(&mut self, lamps: &BTreeSet<u32>) {
        for scene in &mut self.scenes {
            if scene.looks.keys().any(|id| lamps.contains(id)) {
                scene.on = false;
            }
        }
        for lamp in &mut self.lamps {
            if lamps.contains(&lamp.id) {
                lamp.source = None;
            }
        }
    }

    pub fn play_scene(&mut self, id: u32) {
        let lamps = self.mark_on(id);
        self.show_top_scenes(id, &lamps, true);
    }

    /// Fades its lamps to the scene below, or to dark.
    pub fn stop_scene(&mut self, id: u32) {
        let Some(scene) = self.scenes.iter_mut().find(|s| s.id == id && s.on) else { return };
        scene.on = false;
        let lamps = scene.looks.keys().copied().collect();
        self.show_top_scenes(id, &lamps, false);
    }

    /// Lamps that this changes fade to their new top scene at once.
    pub fn set_priority(&mut self, id: u32, priority: u8) {
        let Some(scene) = self.scene_mut(id).filter(|s| s.priority != priority) else { return };
        scene.priority = priority;
        let lamps = scene.looks.keys().copied().collect();
        self.show_top_scenes(id, &lamps, false);
    }

    pub fn toggle_scene(&mut self, id: u32) {
        if self.scene(id).is_some_and(|s| s.on) {
            self.stop_scene(id);
        } else {
            self.play_scene(id);
        }
    }

    pub fn tick(&mut self, dt: f32) {
        self.lamps.iter_mut().for_each(|l| l.tick(dt));
    }

    pub fn render(&self) -> [u8; DMX_CHANNELS] {
        let mut out = [0; DMX_CHANNELS];
        let master = if self.blackout { 0.0 } else { self.master };
        for lamp in &self.lamps {
            let look = lamp.output();
            let level = look.brightness * master;
            let has_dimmer = lamp.has(Role::Dimmer);
            for (i, role) in lamp.channels.iter().enumerate() {
                let value = look.values.get(i).copied().unwrap_or(0.0);
                let value = match role {
                    Role::Dimmer => 255.0 * level,
                    r if r.is_light() && !has_dimmer => value * level,
                    _ => value,
                };
                if let Some(slot) = (lamp.address + i).checked_sub(1).and_then(|c| out.get_mut(c)) {
                    *slot = value.round() as u8;
                }
            }
        }
        out
    }

    pub fn read(path: &Path) -> Result<Show, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        Show::parse(&bytes)
    }

    fn parse(json: &[u8]) -> Result<Show, String> {
        let mut show: Show = serde_json::from_slice(json).map_err(|e| e.to_string())?;
        show.place_old_scenes();
        Ok(show)
    }

    /// Returns the saved show, plus a message for the user when it could not be read.
    pub fn load(path: &Path) -> (Show, Option<String>) {
        if !path.exists() {
            return (Show::default(), None);
        }
        let error = match Show::read(path) {
            Ok(show) => return (show, None),
            Err(e) => e,
        };
        // Autosave would overwrite the unreadable file, so move it aside first.
        let backup = path.with_extension("broken.json");
        let kept = match std::fs::rename(path, &backup) {
            Ok(()) => format!("It was kept as {}", backup.display()),
            Err(e) => format!("It could not be backed up: {e}"),
        };
        (Show::default(), Some(format!("Your saved show could not be read ({error}). {kept}")))
    }

    pub fn to_json(&self) -> Vec<u8> {
        serde_json::to_vec_pretty(self).expect("show is always valid JSON")
    }
}

/// Writes to a temporary file first, so a crash never leaves half a show behind.
pub fn write_file(path: &Path, json: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Role::*;

    fn show_with(address: usize, channels: &[Role]) -> Show {
        let mut show = Show::default();
        show.add_lamp("A".into(), address, channels.to_vec());
        show
    }

    #[test]
    fn dimmer_lamp_keeps_colour_and_dims_on_its_dimmer() {
        let mut show = show_with(10, &[Dimmer, Red, Green, Blue]);
        show.lamps[0].set_rgb([255, 100, 0]);
        show.lamps[0].set_brightness(0.5);
        assert_eq!(show.render()[9..13], [128, 255, 100, 0]);
        assert_eq!(show.render()[8], 0);
    }

    #[test]
    fn lamp_without_dimmer_dims_its_colours() {
        let mut show = show_with(1, &[Red, Green, Blue, White]);
        show.lamps[0].set_brightness(1.0);
        show.master = 0.5;
        assert_eq!(show.render()[..4], [128; 4]);
    }

    #[test]
    fn blackout_kills_light_but_not_position() {
        let mut show = show_with(1, &[Dimmer, Pan]);
        show.lamps[0].set_brightness(1.0);
        show.lamps[0].set_channel(1, 77.0);
        show.blackout = true;
        assert_eq!(show.render()[..2], [0, 77]);
    }

    #[test]
    fn scene_fades_then_lands_exactly_and_strobe_jumps() {
        let mut show = show_with(1, &[Dimmer, Red, Strobe]);
        show.lamps[0].set_brightness(1.0);
        show.lamps[0].set_channel(2, 200.0);
        let scene = show.save_scene(&BTreeSet::new());
        show.lamps[0].set_brightness(0.0);
        show.lamps[0].set_channel(2, 0.0);
        show.fade_seconds = 2.0;
        show.play_scene(scene);
        show.tick(1.0);
        assert_eq!(show.render()[..3], [128, 255, 200]);
        show.tick(1.5);
        assert_eq!(show.render()[..3], [255, 255, 200]);
        assert!(show.lamps[0].fade.is_none());
    }

    #[test]
    fn live_mode_keeps_designing_away_from_the_lamps() {
        let mut show = show_with(1, &[Dimmer, Red, Green, Blue]);
        let all: BTreeSet<u32> = [show.lamps[0].id].into();
        show.fade_seconds = 0.0;
        show.lamps[0].set_rgb([255, 0, 0]);
        show.lamps[0].set_brightness(1.0);
        let red = show.save_scene(&all);
        show.set_live_mode(true);

        // Everything the Design tab can do leaves the output and the playing scene alone.
        show.lamps[0].set_rgb([0, 0, 255]);
        show.lamps[0].set_brightness(0.5);
        show.set_effect(&all, Some(Kind::Pulse), 0.5);
        show.lamps[0].set_effect_speed(1.0);
        show.set_effect(&all, None, 0.5);
        show.design_changed(&all);
        let blue = show.save_scene(&all);
        show.tick(1.0);
        assert_eq!(show.render()[..4], [255, 255, 0, 0]);
        assert!(show.scene(red).unwrap().on && !show.scene(blue).unwrap().on);
        show.design_scene(red);
        show.lamps[0].set_rgb([0, 255, 0]);
        show.update_scene(red);
        show.tick(1.0);
        assert_eq!(show.render()[..4], [255, 255, 0, 0]);

        // Scenes made that way play normally, and leaving live mode changes nothing.
        show.play_scene(blue);
        show.tick(1.0);
        assert_eq!(show.render()[..4], [128, 0, 0, 255]);
        show.set_live_mode(false);
        assert_eq!(show.render()[..4], [128, 0, 0, 255]);
        show.play_scene(red);
        show.tick(1.0);
        assert_eq!(show.render()[..4], [255, 0, 255, 0]);
    }

    #[test]
    fn scene_effects_run_stay_in_step_and_fade_in() {
        let mut show = show_with(1, &[Red, Green, Blue]);
        show.add_lamp("B".into(), 4, vec![Red, Green, Blue]);
        show.add_lamp("White".into(), 7, vec![Dimmer]);
        let all: BTreeSet<u32> = show.lamps.iter().map(|l| l.id).collect();
        show.lamps.iter_mut().for_each(|l| l.set_brightness(1.0));
        show.set_effect(&all, Some(Kind::ColourFade), 0.5);
        assert!(show.lamps[2].look.effect.is_none());
        let scene = show.save_scene(&BTreeSet::new());
        let json = show.to_json();
        show = serde_json::from_slice(&json).unwrap();
        show.lamps[0].set_rgb([0, 0, 0]);
        assert!(show.lamps[0].look.effect.is_none(), "a picked colour ends a colour effect");

        show.fade_seconds = 1.0;
        show.play_scene(scene);
        assert_eq!(show.render()[..3], [0, 0, 0]);
        show.tick(1.0);
        let first = show.render();
        assert_eq!(first[..3], first[3..6]);
        show.tick(0.7);
        assert_ne!(show.render()[..3], first[..3]);
        show.stop_scene(scene);
        show.tick(1.0);
        assert_eq!(show.render()[..7], [0; 7]);
    }

    #[test]
    fn zero_fade_is_instant_and_changed_lamps_do_not_panic() {
        let mut show = show_with(1, &[Red]);
        show.lamps[0].set_brightness(1.0);
        let scene = show.save_scene(&BTreeSet::new());
        let id = show.lamps[0].id;
        show.change_lamp(id, "A".into(), 512, vec![Red, Green, Blue]);
        show.fade_seconds = 0.0;
        show.play_scene(scene);
        show.tick(0.0);
        assert_eq!(show.render()[511], 255);
    }

    #[test]
    fn small_scenes_sit_on_top_of_big_ones() {
        let mut show = show_with(1, &[Dimmer]);
        let a = show.lamps[0].id;
        show.add_lamp("B".into(), 2, vec![Dimmer]);
        show.fade_seconds = 0.0;
        let mut save = |lamps: &[u32], level: f32| {
            show.lamps.iter_mut().for_each(|l| l.set_brightness(level));
            show.save_scene(&lamps.iter().copied().collect())
        };
        let dim = save(&[], 0.2);
        let stage = save(&[], 0.4);
        let one = save(&[a], 1.0);
        let all: BTreeSet<u32> = show.lamps.iter().map(|l| l.id).collect();
        show.design_changed(&all);
        assert!(show.scenes.iter().all(|s| !s.on));

        let play = |show: &mut Show, id| {
            show.toggle_scene(id);
            show.tick(0.0);
            let on: Vec<u32> = show.scenes.iter().filter(|s| s.on).map(|s| s.id).collect();
            (show.render()[0], show.render()[1], on)
        };
        let place = |show: &mut Show, id, place| show.scene_mut(id).unwrap().place = place;
        place(&mut show, dim, (0, 0));
        place(&mut show, stage, (8, 0));
        place(&mut show, one, (17, 0));
        // The order does not matter.
        assert_eq!(play(&mut show, stage).2, [stage]);
        assert_eq!(play(&mut show, one), (255, 102, vec![stage, one]));
        assert_eq!(play(&mut show, stage), (255, 0, vec![one]));
        assert_eq!(play(&mut show, stage), (255, 102, vec![stage, one]));
        // Joined scenes replace each other below the small one.
        assert_eq!(play(&mut show, dim), (255, 51, vec![dim, one]));
        // Turning the small one off shows the one below again.
        assert_eq!(play(&mut show, one), (51, 51, vec![dim]));
        assert_eq!(play(&mut show, dim), (0, 0, vec![]));

        // On the Design tab a scene shows alone, so it can be changed and saved.
        play(&mut show, one);
        show.design_scene(stage);
        show.tick(0.0);
        assert_eq!(show.render()[..2], [102, 102]);
        assert!(!show.scene(one).unwrap().on);

        show.remove_scene(one);
        assert_eq!(show.save_scene(&BTreeSet::new()), one + 1);
    }

    #[test]
    fn joined_scenes_take_turns_and_open_ones_run_together() {
        let mut show = show_with(1, &[Dimmer]);
        show.add_lamp("B".into(), 2, vec![Dimmer]);
        show.add_lamp("C".into(), 3, vec![Dimmer]);
        show.fade_seconds = 0.0;
        show.lamps.iter_mut().for_each(|l| l.set_brightness(1.0));
        let ids: Vec<u32> = show.lamps.iter().map(|l| l.id).collect();
        let scenes: Vec<u32> = ids.iter().map(|id| show.save_scene(&[*id].into())).collect();
        let play = |show: &mut Show, scene: usize| {
            show.play_scene(scenes[scene]);
            show.tick(0.0);
            show.render()[..3].to_vec()
        };
        // New scenes have space around them.
        play(&mut show, 0);
        play(&mut show, 1);
        assert_eq!(play(&mut show, 2), [255, 255, 255]);
        // In a chain the ends cancel each other too, and lamps only the other one used go dark.
        for (scene, place) in show.scenes.iter_mut().zip([(0, 0), (8, 0), (10, 3)]) {
            scene.place = place;
        }
        assert_eq!(play(&mut show, 0), [255, 0, 0]);
        assert_eq!(play(&mut show, 2), [0, 0, 255]);
        // Corners do not join.
        show.scenes[2].place = (16, 3);
        assert_eq!(play(&mut show, 1), [0, 255, 255]);
    }

    #[test]
    fn higher_priority_wins_and_the_other_waits_below() {
        let mut show = show_with(1, &[Dimmer]);
        show.fade_seconds = 0.0;
        show.lamps[0].set_brightness(0.2);
        let low = show.save_scene(&BTreeSet::new());
        show.lamps[0].set_brightness(1.0);
        let high = show.save_scene(&BTreeSet::new());
        show.scene_mut(high).unwrap().priority = NORMAL_PRIORITY + 1;
        show.play_scene(high);
        show.play_scene(low);
        show.tick(0.0);
        assert_eq!(show.render()[0], 255);
        assert!(show.scenes.iter().all(|s| s.on));
        show.set_priority(low, 9);
        show.tick(0.0);
        assert_eq!(show.render()[0], 51);
        show.set_priority(low, 1);
        show.tick(0.0);
        assert_eq!(show.render()[0], 255);
        show.stop_scene(high);
        show.tick(0.0);
        assert_eq!(show.render()[0], 51);
    }

    #[test]
    fn moved_buttons_never_overlap() {
        let mut show = show_with(1, &[Dimmer]);
        let a = show.save_scene(&BTreeSet::new());
        let b = show.save_scene(&BTreeSet::new());
        assert_eq!(show.scene(b).unwrap().place, (9, 0));
        // Dropped onto the right part of another button, it joins that side.
        assert_eq!(show.free_place(b, (6.0, 0.2)), (8, 0));
        assert_eq!(show.free_place(b, (1.0, 2.0)), (1, 3));
        assert_eq!(show.free_place(b, (5.0, 0.2)), (8, 0));
        assert_eq!(show.free_place(b, (30.4, 7.6)), (30, 8));
        assert_eq!(show.free_place(a, (-5.0, -5.0)), (0, 0));
    }

    #[test]
    fn old_projects_get_space_and_only_twins_are_joined() {
        let mut show = show_with(1, &[Dimmer]);
        let a = show.lamps[0].id;
        show.add_lamp("B".into(), 2, vec![Dimmer]);
        for lamps in [vec![], vec![], vec![a], vec![a]] {
            show.save_scene(&lamps.into_iter().collect());
        }
        let mut json: serde_json::Value = serde_json::from_slice(&show.to_json()).unwrap();
        let cells = [(1, 0), (0, 0), (2, 0), (2, 1)];
        for (scene, cell) in json["scenes"].as_array_mut().unwrap().iter_mut().zip(cells) {
            let scene = scene.as_object_mut().unwrap();
            scene.remove("place");
            scene.remove("priority");
            scene.insert("cell".into(), serde_json::json!(cell));
        }
        let show = Show::parse(json.to_string().as_bytes()).unwrap();
        let places: Vec<_> = show.scenes.iter().map(|s| s.place).collect();
        assert_eq!(places, [(8, 0), (0, 0), (18, 0), (18, 4)]);
        assert_eq!(show.group(1), [1, 2].into());
        assert_eq!(show.scenes[0].priority, NORMAL_PRIORITY);
        let again = Show::parse(&show.to_json()).unwrap();
        assert!(again.scenes.iter().map(|s| s.place).eq(places));
    }

    #[test]
    fn a_lamp_returning_to_an_effect_is_in_step() {
        let mut show = show_with(1, &[Red, Green, Blue]);
        let a = show.lamps[0].id;
        show.add_lamp("B".into(), 4, vec![Red, Green, Blue]);
        let all: BTreeSet<u32> = show.lamps.iter().map(|l| l.id).collect();
        show.fade_seconds = 0.0;
        show.lamps.iter_mut().for_each(|l| l.set_brightness(1.0));
        let white = show.save_scene(&[a].into());
        show.set_effect(&all, Some(Kind::ColourFade), 0.5);
        let fade = show.save_scene(&all);
        show.play_scene(fade);
        show.tick(0.3);
        show.play_scene(white);
        show.tick(0.4);
        assert_ne!(show.render()[..3], show.render()[3..6]);
        show.stop_scene(white);
        show.tick(0.5);
        assert_eq!(show.render()[..3], show.render()[3..6]);
    }

    #[test]
    fn a_scene_can_have_its_own_fade() {
        let mut show = show_with(1, &[Dimmer]);
        show.lamps[0].set_brightness(1.0);
        let scene = show.save_scene(&BTreeSet::new());
        show.fade_seconds = 0.0;
        show.scene_mut(scene).unwrap().fade_seconds = Some(4.0);
        show = serde_json::from_slice(&show.to_json()).unwrap();
        show.lamps[0].set_brightness(0.0);
        show.play_scene(scene);
        show.tick(2.0);
        assert_eq!(show.render()[0], 128);
        show.tick(2.0);
        assert_eq!(show.render()[0], 255);
        show.stop_scene(scene);
        show.tick(1.0);
        assert_eq!(show.render()[0], 191);
    }

    #[test]
    fn a_scene_keeps_the_brightness_of_each_lamp() {
        let mut show = show_with(1, &[Dimmer, Red, Green, Blue]);
        show.add_lamp("B".into(), 5, vec![Dimmer, Red, Green, Blue]);
        show.add_lamp("No dimmer".into(), 9, vec![Red, Green, Blue]);
        let all: BTreeSet<u32> = show.lamps.iter().map(|l| l.id).collect();
        for (lamp, level) in show.lamps.iter_mut().zip([0.2, 0.8, 0.4]) {
            lamp.set_rgb([255, 0, 0]);
            lamp.set_brightness(level);
        }
        let scene = show.save_scene(&all);
        show = Show::parse(&show.to_json()).unwrap();

        // Every lamp shows something else before the scene is played.
        let play = |show: &mut Show| {
            for lamp in &mut show.lamps {
                lamp.set_rgb([0, 0, 255]);
                lamp.set_brightness(0.5);
            }
            show.design_changed(&all);
            show.play_scene(scene);
            show.tick(show.fade_seconds);
            show.render()[..11].to_vec()
        };
        assert_eq!(play(&mut show), [51, 255, 0, 0, 204, 255, 0, 0, 102, 0, 0]);
        show.lamps[1].set_brightness(1.0);
        show.update_scene(scene);
        assert_eq!(play(&mut show), [51, 255, 0, 0, 255, 255, 0, 0, 102, 0, 0]);
    }

    #[test]
    fn lamps_move_only_to_free_addresses() {
        let mut show = show_with(1, &[Red, Green, Blue]);
        let a = show.lamps[0].id;
        show.add_lamp("B".into(), 10, vec![Dimmer]);
        show.move_lamp(a, 8);
        assert_eq!(show.lamps[0].address, 1);
        show.move_lamp(a, 511);
        assert_eq!(show.lamps[0].address, 1);
        show.move_lamp(a, 7);
        assert_eq!(show.lamps[0].address, 7);
    }

    #[test]
    fn example_project_loads_with_the_right_patch() {
        let mut show = Show::parse(include_bytes!("../examples/Small stage.beamy")).unwrap();
        let patch: Vec<_> = show.lamps.iter().map(|l| (l.address, l.last_channel())).collect();
        assert_eq!(
            patch,
            [
                (1, 4), (5, 8), (9, 12), (13, 16), (17, 20), (21, 24), (25, 28), (29, 32),
                (33, 41), (42, 50), (51, 59), (60, 68), (69, 77), (78, 86), (87, 95), (96, 104),
            ]
        );
        // Stage and Pink run together: warm and cool white up front, pink from the PARs.
        show.fade_seconds = 0.0;
        for name in ["Stage", "Pink"] {
            let id = show.scenes.iter().find(|s| s.name == name).unwrap().id;
            show.toggle_scene(id);
        }
        show.tick(0.0);
        assert_eq!(show.render()[..4], [255, 255, 0, 255]);
        assert_eq!(show.render()[32..41], [255, 255, 0, 140, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn show_survives_disk_and_broken_file_is_kept() {
        let dir = std::env::temp_dir().join(format!("beamy-test-{}", std::process::id()));
        let path = dir.join("show.json");
        let mut show = show_with(5, &[Red, Green, Blue]);
        show.lamps[0].set_brightness(1.0);
        show.save_scene(&BTreeSet::new());
        write_file(&path, &show.to_json()).unwrap();
        let (loaded, error) = Show::load(&path);
        assert!(error.is_none());
        assert_eq!(loaded.render(), show.render());
        assert_eq!(loaded.scenes[0].looks, show.scenes[0].looks);

        std::fs::write(&path, "{ nope").unwrap();
        let (loaded, error) = Show::load(&path);
        assert!(loaded.lamps.is_empty() && error.is_some());
        assert_eq!(std::fs::read(dir.join("show.broken.json")).unwrap(), b"{ nope");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
