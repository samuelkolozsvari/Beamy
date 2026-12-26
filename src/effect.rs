//! Moving looks for colour lamps. An effect changes a look as time passes.

use crate::show::{Look, Role};
use eframe::egui::ecolor::Hsva;
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Rainbow,
    ColourFade,
    Pulse,
    Wave,
    Chase,
    Sparkle,
    Fire,
}

impl Kind {
    pub const ALL: [(Kind, &str, &str); 7] = [
        (Kind::Rainbow, "Rainbow", "Colours travel across the lamps"),
        (Kind::ColourFade, "Colour fade", "All lamps slide through the colours together"),
        (Kind::Pulse, "Pulse", "All lamps breathe in your colour"),
        (Kind::Wave, "Wave", "Your colour swells from lamp to lamp"),
        (Kind::Chase, "Chase", "One lamp at a time in your colour"),
        (Kind::Sparkle, "Sparkle", "Lamps twinkle at random in your colour"),
        (Kind::Fire, "Fire", "Warm flicker, like a flame"),
    ];

    /// Whether it replaces the lamp's own colour.
    pub fn has_own_colour(self) -> bool {
        matches!(self, Kind::Rainbow | Kind::ColourFade | Kind::Fire)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Effect {
    pub kind: Kind,
    /// 0 is slow, 1 is fast.
    pub speed: f32,
    /// Which lamp of how many this is, for effects that travel.
    pub index: u32,
    pub count: u32,
}

/// Where the time wraps around. A whole number, so no effect jumps there.
const PERIOD: f32 = 1024.0;

impl Effect {
    /// Moves the phase on. One whole number is one round of the effect.
    pub fn advance(&self, phase: f32, seconds: f32) -> f32 {
        let rounds_per_second = 0.05 * 40_f32.powf(self.speed);
        (phase + seconds * rounds_per_second) % PERIOD
    }

    pub fn apply(&self, look: &mut Look, channels: &[Role], phase: f32) {
        let count = self.count.max(1);
        let place = self.index as f32 / count as f32;
        let swell = |p: f32| 0.55 - 0.45 * (p * TAU).cos();
        match self.kind {
            Kind::Rainbow => colour(look, channels, hue(phase - place)),
            Kind::ColourFade => colour(look, channels, hue(phase)),
            Kind::Pulse => look.brightness *= swell(phase),
            Kind::Wave => look.brightness *= swell(phase - place),
            Kind::Chase => {
                if (phase.fract() * count as f32) as u32 % count != self.index {
                    look.brightness = 0.0;
                }
            }
            Kind::Sparkle => {
                let time = phase * 4.0;
                let flash = if random(self.index, time as u32) > 0.65 { 1.0 - time.fract() } else { 0.0 };
                look.brightness *= 0.08 + 0.92 * flash;
            }
            Kind::Fire => {
                let time = phase * 16.0;
                // The last step leads back to the first one.
                let next = (time as u32 + 1) % (PERIOD as u32 * 16);
                let (a, b) = (random(self.index, time as u32), random(self.index, next));
                let heat = a + (b - a) * time.fract();
                colour(look, channels, [255, (40.0 + 80.0 * heat) as u8, 0]);
                look.brightness *= 0.45 + 0.55 * heat;
            }
        }
    }
}

fn hue(h: f32) -> [u8; 3] {
    Hsva::new(h.rem_euclid(1.0), 1.0, 1.0, 1.0).to_srgb()
}

/// Shows only this colour. White and UV would wash it out.
fn colour(look: &mut Look, channels: &[Role], [r, g, b]: [u8; 3]) {
    for (role, value) in channels.iter().zip(&mut look.values) {
        *value = match role {
            Role::Red => r as f32,
            Role::Green => g as f32,
            Role::Blue => b as f32,
            role if role.is_light() => 0.0,
            _ => continue,
        };
    }
}

/// 0..=1, always the same for the same lamp and step.
fn random(lamp: u32, step: u32) -> f32 {
    let mut x = lamp.wrapping_mul(0x9E37_79B9) ^ step.wrapping_mul(0x85EB_CA6B);
    x = (x ^ (x >> 15)).wrapping_mul(0x2C1B_3C6D);
    x = (x ^ (x >> 12)).wrapping_mul(0x297A_2D39);
    (x ^ (x >> 15)) as f32 / u32::MAX as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use Role::*;

    fn look(kind: Kind, index: u32, phase: f32) -> Look {
        let effect = Effect { kind, speed: 0.5, index, count: 4 };
        let mut look = Look { brightness: 1.0, values: vec![9.0, 8.0, 7.0, 6.0, 5.0], effect: None };
        effect.apply(&mut look, &[Red, Green, Blue, White, Strobe], phase);
        look
    }

    #[test]
    fn colour_effects_replace_the_colour_and_leave_other_channels() {
        assert_eq!(look(Kind::Rainbow, 0, 0.0).values, [255.0, 0.0, 0.0, 0.0, 5.0]);
        assert_ne!(look(Kind::Rainbow, 1, 0.0), look(Kind::Rainbow, 0, 0.0));
        assert_eq!(look(Kind::ColourFade, 1, 0.3), look(Kind::ColourFade, 0, 0.3));
        assert_eq!(look(Kind::Pulse, 0, 0.5).values, [9.0, 8.0, 7.0, 6.0, 5.0]);
    }

    #[test]
    fn chase_lights_exactly_one_lamp() {
        for step in 0..40 {
            let phase = step as f32 / 10.0 + 0.01;
            let lit = (0..4).filter(|i| look(Kind::Chase, *i, phase).brightness > 0.0).count();
            assert_eq!(lit, 1, "{phase}");
        }
    }

    #[test]
    fn effects_stay_in_range_and_do_not_jump_when_time_wraps() {
        for (kind, name, _) in Kind::ALL {
            for step in 0..5000 {
                let look = look(kind, step % 4, step as f32 * 0.21);
                assert!((0.0..=1.0001).contains(&look.brightness), "{name}");
                assert!(look.values.iter().all(|v| (0.0..=255.0).contains(v)), "{name}");
            }
            if !matches!(kind, Kind::Chase | Kind::Sparkle) {
                let (end, start) = (look(kind, 1, PERIOD - 0.001), look(kind, 1, 0.0));
                assert!((end.brightness - start.brightness).abs() < 0.03, "{name}");
            }
        }
    }
}
