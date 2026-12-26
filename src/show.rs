//! Lamps, scenes and the maths that turns them into 512 DMX values.

use crate::effect::{Effect, Kind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub const DMX_CHANNELS: usize = 512;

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
    /// Column and row of its button on the Live tab.
    pub cell: (usize, usize),
    #[serde(skip)]
    pub on: bool,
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
        let cell = (0..)
            .flat_map(|row| (0..5).map(move |column| (column, row)))
            .find(|cell| self.scenes.iter().all(|s| s.cell != *cell))
            .expect("rows never run out");
        self.scenes.push(Scene { id, name: format!("Scene {id}"), looks, cell, on: false });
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
        if !self.live_mode {
            self.mark_on(id);
        }
    }

    pub fn remove_scene(&mut self, id: u32) {
        self.scenes.retain(|s| s.id != id);
    }

    /// Turns one scene on and every scene that shares a lamp with it off.
    fn mark_on(&mut self, id: u32) {
        let Some(lamps) = self.scene(id).map(|s| s.looks.keys().copied().collect()) else { return };
        self.mark_edited(&lamps);
        if let Some(scene) = self.scene_mut(id) {
            scene.on = true;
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
        if !self.live_mode {
            return self.play_scene(id);
        }
        let Some(scene) = self.scenes.iter().find(|s| s.id == id) else { return };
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
    }

    pub fn play_scene(&mut self, id: u32) {
        let seconds = self.fade_seconds;
        let Some(scene) = self.scenes.iter().find(|s| s.id == id) else { return };
        for lamp in &mut self.lamps {
            if let Some(look) = scene.looks.get(&lamp.id) {
                lamp.fade_to(look.clone(), seconds);
                // Lamps of one scene start together, so their effect stays in step.
                lamp.phase = 0.0;
            }
        }
        self.mark_on(id);
    }

    /// Fades the scene's lamps to dark.
    pub fn stop_scene(&mut self, id: u32) {
        let seconds = self.fade_seconds;
        let Some(scene) = self.scenes.iter_mut().find(|s| s.id == id && s.on) else { return };
        scene.on = false;
        for lamp in &mut self.lamps {
            if scene.looks.contains_key(&lamp.id) {
                lamp.fade_to(Look { brightness: 0.0, ..lamp.look.clone() }, seconds);
            }
        }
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
        serde_json::from_slice(&bytes).map_err(|e| e.to_string())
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
    fn scenes_on_different_lamps_combine_and_toggle_off() {
        let mut show = show_with(1, &[Dimmer]);
        let a = show.lamps[0].id;
        let b = show.add_lamp("B".into(), 2, vec![Dimmer]);
        show.fade_seconds = 0.0;
        show.lamps.iter_mut().for_each(|l| l.set_brightness(1.0));
        let on_a = show.save_scene(&[a].into());
        let on_b = show.save_scene(&[b].into());
        let both = show.save_scene(&BTreeSet::new());
        let on = |show: &Show| show.scenes.iter().map(|s| s.on).collect::<Vec<_>>();
        assert_eq!(on(&show), [false, false, true]);
        show.play_scene(on_a);
        show.play_scene(on_b);
        assert_eq!(on(&show), [true, true, false]);
        show.toggle_scene(on_a);
        show.tick(0.0);
        assert_eq!(on(&show), [false, true, false]);
        assert_eq!(show.render()[..2], [0, 255]);
        show.toggle_scene(both);
        show.tick(0.0);
        assert_eq!(on(&show), [false, false, true]);
        assert_eq!(show.render()[..2], [255, 255]);
        show.remove_scene(both);
        assert_eq!(show.save_scene(&BTreeSet::new()), both + 1);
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
        let mut show: Show = serde_json::from_str(include_str!("../examples/Small stage.beamy")).unwrap();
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
