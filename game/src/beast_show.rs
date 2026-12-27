//! What goes on in the arenas of Bloody Roar 3, as its own program was seen to do it: which of an arena's models are
//! drawn and where, what moves by itself (trains, a jet, birds, dinosaurs, ground crew), its lights, its steam, smoke
//! and falling motes, and the light on the fighters. Metres and frames, y up. Everything is a function of the frame.
use super::{Camera, Vec3};
use glam::Mat4;
use kumite_sdk::gpu::StaticVertex;
use std::f32::consts::FRAC_PI_2;

/// How a model moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Way {
    /// It stands, playing the clip of this number if it has any.
    Stands(Vec3, f32, usize),
    /// Two fans side by side, each about its hub.
    Fans,
    /// The jet: parked, then off along the runway and up. An offset in it, for what is fixed to it.
    Jet(Vec3),
    /// A flap that turns once as the jet gets ready.
    Shield,
    /// A man of the ground crew who walks off.
    Walker,
    /// A bird: where it starts, and the frame it takes off.
    Bird(Vec3, u32),
    /// A train's car, that far behind its front.
    Train(f32),
}
pub(super) struct Model {
    pub file: &'static str,
    pub way: Way,
}
const fn still(file: &'static str) -> Model {
    Model { file, way: Way::Stands(Vec3::ZERO, 0., 0) }
}
const fn low(file: &'static str) -> Model {
    Model { file, way: Way::Stands(Vec3::new(0., -STREET, 0.), 0., 0) }
}
const fn moving(file: &'static str, way: Way) -> Model {
    Model { file, way }
}
/// The platform of the seventh arena stands this high over the street its other models are on.
const STREET: f32 = 11.;

/// The models of an arena but its walls (`0200`), in the order they are drawn.
pub(super) const MODELS: [&[Model]; 9] = [
    &[still("0000"), still("0100"), still("0500"), still("0501"), still("0502")],
    &[still("0000"), still("0100"), moving("0500", Way::Fans)],
    &[still("0000"), still("0100"), still("0500"), still("0600")],
    &[
        still("0000"),
        still("0100"),
        moving("0500", Way::Jet(Vec3::ZERO)),
        moving("0510", Way::Shield),
        moving("1000", Way::Jet(Vec3::new(-1.5, 1.64, 1.54))),
        moving("1000", Way::Jet(Vec3::new(-1.5, 1.64, -1.2))),
        moving("1003", Way::Stands(Vec3::new(-30., 0., -10.), -FRAC_PI_2, 0)),
        moving("1003", Way::Stands(Vec3::new(4., 0., -12.), std::f32::consts::PI, 0)),
        moving("1003", Way::Walker),
    ],
    &[still("0000"), still("0100"), still("0400"), still("0500")],
    &[
        still("0000"),
        still("0100"),
        moving("0500", Way::Stands(Vec3::new(-3.55, 0.8, -12.), 0., 0)),
        moving("0500", Way::Stands(Vec3::new(2.55, -0.1, -12.), 0., 0)),
        moving("0500", Way::Bird(Vec3::new(-61.6, 7.24, 12.93), 480)),
        moving("0500", Way::Bird(Vec3::new(-60.2, 7.95, 7.18), 595)),
        moving("0500", Way::Bird(Vec3::new(-61.3, 7.14, -4.29), 667)),
    ],
    &[low("0000"), low("0001"), low("0101"), low("0201"), still("0100"), moving("0500", Way::Train(0.)), moving("0500", Way::Train(91.25))],
    &[still("0000"), still("0100")],
    &[still("0000"), still("0100")],
];

/// After this long what passes by comes again.
// shortcut: the original was watched for one round; when its train and birds come back has not been measured
const AGAIN: u32 = 2400;
/// The jet's own frame 0: it starts to roll.
const ROLLS: u32 = 749;

fn jet(frame: u32) -> Option<Mat4> {
    let t = frame.saturating_sub(ROLLS) as f32;
    // (it gathers speed for 28 frames to 1.387 m a frame, and climbs from the 136th on)
    let x = -3. + if t < 28. { 1.387 * t * t / 56. } else { 1.387 * (t - 14.) };
    let (y, climb) = (0.25 * (t - 136.).max(0.), ((t - 120.) / 180.).clamp(0., 0.8));
    (x < 1200.).then(|| Mat4::from_translation(Vec3::new(x, y, -18.6 - 0.042 * t - 0.094 * (t - 151.).max(0.))) * Mat4::from_rotation_z(climb) * Mat4::from_rotation_y(FRAC_PI_2))
}

impl Way {
    /// Where it is, None while it is away; and its clip.
    pub fn at(self, frame: u32) -> Option<(Mat4, usize)> {
        let turned = |p: Vec3, a: f32| Mat4::from_translation(p) * Mat4::from_rotation_y(a);
        Some(match self {
            Way::Stands(p, a, clip) => (turned(p, a), clip),
            Way::Fans => (Mat4::IDENTITY, 0),
            Way::Jet(offset) => {
                // (the offset is in the arena's directions; the exhaust's model points the way the jet's does)
                let m = jet(frame)?;
                let back = Mat4::from_rotation_y(-FRAC_PI_2).transform_vector3(offset);
                (m * Mat4::from_translation(back), 0)
            }
            Way::Shield => {
                let hinge = Vec3::new(-15., 0., -18.7);
                let a = ((frame.saturating_sub(285)) as f32 / 90.).min(1.) * 1.21;
                (Mat4::from_translation(hinge) * Mat4::from_rotation_z(a) * Mat4::from_translation(-hinge), 0)
            }
            Way::Walker => {
                let t = frame.saturating_sub(273).min(100);
                let walks = t > 0 && t < 100;
                (turned(Vec3::new(6., 0., -20. - 0.08 * t as f32), if walks { std::f32::consts::PI } else { 0. }), usize::from(walks))
            }
            Way::Bird(p, off) => {
                let t = (frame % AGAIN).saturating_sub(off);
                (turned(p + Vec3::X * 0.1 * t as f32, FRAC_PI_2) * Mat4::from_scale(Vec3::splat(2.)), usize::from(t > 0))
            }
            Way::Train(behind) => {
                let t = (frame % AGAIN).saturating_sub(493) as f32;
                let x = 77. - 0.77 * t + behind;
                if x < -240. {
                    return None;
                }
                (turned(Vec3::new(x, 0.5, -14.5), 0.), 0)
            }
        })
    }
}
/// The fans' turn of a point at `x`, about the hub on its side.
pub(super) fn fan(x: f32, frame: u32) -> Mat4 {
    let hub = Vec3::new(2f32.copysign(x), 13., 61.);
    Mat4::from_translation(hub) * Mat4::from_rotation_z(-(frame as f32).to_radians()) * Mat4::from_translation(-hub)
}

/// The light on the fighters: from everywhere, then three lights' colours and the ways towards them.
pub(super) const LIGHTS: [([f32; 3], [([f32; 3], [f32; 3]); 2]); 9] = [
    ([0.24, 0.27, 0.31], [([0.31, 0.31, 0.31], [0., 0.71, 0.71]), ([0.; 3], [0., 0.87, 0.5])]),
    ([0.24, 0.24, 0.24], [([0.27, 0.31, 0.51], [0., 0.71, 0.71]), ([0.2, 0.28, 0.46], [0., 0.34, -0.94])]),
    ([0.27, 0.37, 0.55], [([0.16, 0.31, 0.35], [0., 1., 0.]), ([0.; 3], [0., 0.71, -0.71])]),
    ([0.24, 0.24, 0.31], [([0.98, 0.47, 0.12], [0., 0.71, -0.71]), ([0.; 3], [0., -0.5, 0.87])]),
    ([0.2, 0.24, 0.27], [([0.38, 0.54, 0.68], [0., 0.42, -0.91]), ([0.31, 0.43, 0.39], [0., 0.71, -0.71])]),
    ([0.24, 0.25, 0.24], [([0.39, 0.41, 0.43], [0.5, 0.71, 0.5]), ([0.12, 0.16, 0.2], [-0.5, 0.71, 0.5])]),
    ([0.16, 0.18, 0.16], [([0.59, 0.59, 0.59], [-0.43, 0.5, -0.75]), ([0.39, 0.39, 0.39], [0.75, 0.5, -0.43])]),
    ([0.2, 0.24, 0.2], [([0.27, 0.24, 0.27], [0.5, 0.71, 0.5]), ([0.27, 0.27, 0.27], [-0.5, 0.71, 0.5])]),
    ([0.2, 0.31, 0.31], [([0.7, 0.05, 0.05], [0., 0.77, -0.64]), ([0.31, 0.39, 0.47], [0., 0.5, -0.87])]),
];

/// The pictures the sprites are cut from: the smoke, the lights, and the eighth arena's fire (two of them).
pub(super) const PICTURES: [(&str, usize); 4] = [("CHR/CMN/1022.TI", 0), ("STG/CMN/1000.TI", 0), ("STG/008/1000.TI", 0), ("STG/008/1000.TI", 1)];
const SMOKE: usize = 0;
const LAMPS: usize = 1;
const FIRE: usize = 2;

/// One sprite: its picture, place, half its size, colour and part of the picture; `added` to what is behind it.
pub(super) struct Sprite {
    pub picture: usize,
    pub pos: Vec3,
    half: [f32; 2],
    colour: [f32; 4],
    uv: [f32; 4],
    pub added: bool,
}
impl Sprite {
    pub fn quad(&self, cam: &Camera) -> [StaticVertex; 6] {
        let ahead = (cam.target - cam.eye).normalize_or_zero();
        let right = ahead.cross(Vec3::Y).normalize_or_zero();
        let up = right.cross(ahead);
        let [u0, v0, u1, v1] = self.uv;
        let c = |x: f32, y: f32, uv| StaticVertex { pos: (self.pos + right * x * self.half[0] + up * y * self.half[1]).to_array(), uv, color: self.colour, cell: [0.; 4], normal: [0.; 4] };
        let [a, b, d, e] = [c(-1., 1., [u0, v0]), c(1., 1., [u1, v0]), c(-1., -1., [u0, v1]), c(1., -1., [u1, v1])];
        [a, d, b, b, d, e]
    }
}

/// What gives off a stream of sprites: the `k`th is born at frame `k * every`.
struct Stream {
    every: u32,
    life: u32,
    at: Vec3,
    /// How far from `at` one may start, and how much its speed may differ.
    spread: Vec3,
    speed: Vec3,
    stray: Vec3,
    size: [f32; 2],
    /// Red, green and blue, 128 is the picture's own.
    colour: [f32; 3],
    /// Its strength at the ages it changes at, 128 is full.
    fade: &'static [(f32, f32)],
    lamp: bool,
    /// Its first and last frame.
    during: [u32; 2],
}
const ALWAYS: [u32; 2] = [0, u32::MAX];

/// A number from -1 to 1 for the `n`th choice of a stream's `k`th sprite.
fn chance(seed: u32, k: u32, n: u32) -> f32 {
    let mut h = seed.wrapping_mul(0x9E37_79B1) ^ k.wrapping_mul(0x85EB_CA77) ^ n.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) & 0xFFFF) as f32 / 32767.5 - 1.
}
fn strength(fade: &[(f32, f32)], age: f32) -> f32 {
    let after = fade.partition_point(|f| f.0 <= age);
    match (after.checked_sub(1).and_then(|i| fade.get(i)), fade.get(after)) {
        (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (age - a.0) / (b.0 - a.0),
        (None, Some(b)) => b.1,
        _ => 0.,
    }
}
impl Stream {
    fn sprites(&self, seed: u32, frame: u32, out: &mut Vec<Sprite>) {
        for k in frame.saturating_sub(self.life) / self.every..=frame / self.every {
            let born = k * self.every;
            if born > frame || frame - born >= self.life || born < self.during[0] || born > self.during[1] {
                continue;
            }
            let age = (frame - born) as f32;
            let any = |n| Vec3::new(chance(seed, k, n), chance(seed, k, n + 1), chance(seed, k, n + 2));
            let pos = self.at + self.spread * any(0) + (self.speed + self.stray * any(3)) * age;
            let size = self.size[0] + (self.size[1] - self.size[0]) * age / self.life as f32;
            let [r, g, b] = self.colour.map(|c| c / 128.);
            let (picture, uv) = if self.lamp { (LAMPS, WHITE_LAMP) } else { (SMOKE, [0., 0., 1., 1.]) };
            out.push(Sprite { picture, pos, half: [size / 2.; 2], colour: [r, g, b, strength(self.fade, age) / 128.], uv, added: false });
        }
    }
}
/// Their parts of the lights' picture, which is 256 texels wide and 128 high.
const WHITE_LAMP: [f32; 4] = lamp(96., 0.);
const GREEN_LAMP: [f32; 4] = lamp(32., 32.);
const RED_LAMP: [f32; 4] = lamp(96., 32.);
const fn lamp(u: f32, v: f32) -> [f32; 4] {
    [u / 256., v / 128., (u + 32.) / 256., (v + 32.) / 128.]
}
const STEAM: &[(f32, f32)] = &[(0., 5.), (24., 128.), (50., 128.), (100., 0.)];
const VENT: &[(f32, f32)] = &[(0., 175.), (44., 0.)];
const DRIP: &[(f32, f32)] = &[(0., 224.), (50., 224.), (150., 0.)];
const BLAST: &[(f32, f32)] = &[(0., 118.), (47., 0.)];
const SOOT: &[(f32, f32)] = &[(0., 40.), (32., 40.), (37., 0.)];
const DUST: &[(f32, f32)] = &[(0., 16.), (16., 32.), (32., 0.)];
const MOTE: &[(f32, f32)] = &[(0., 224.), (20., 224.), (76., 0.)];

fn streams(arena: usize) -> Vec<Stream> {
    let base = |every, life, at, size, colour, fade| Stream { every, life, at, spread: Vec3::ZERO, speed: Vec3::ZERO, stray: Vec3::ZERO, size, colour, fade, lamp: false, during: ALWAYS };
    let v = Vec3::new;
    match arena {
        3 => {
            let mut all = vec![Stream { spread: v(4.6, 0.04, 5.), speed: v(0., 0., -0.0155), stray: v(0.001, 0., 0.002), ..base(12, 100, v(0., 0.28, 0.), [1.3, 2.24], [224.; 3], STEAM) }];
            for x in [-5.2, 5.2] {
                all.push(Stream { spread: v(0.2, 0.2, 0.2), speed: v(0., -0.06, 0.), stray: v(0.008, 0.015, 0.005), ..base(12, 44, v(x, 8.2, -16.4), [2.2, 4.], [180., 180., 224.], VENT) });
            }
            for x in [-8.7, -1.75, 1.75, 8.7] {
                all.push(Stream { spread: v(0.45, 0.3, 0.45), speed: v(0., -0.0095, 0.), stray: v(0., 0.002, 0.), lamp: true, ..base(40, 150, v(x, 6.6, -20.8), [0.08; 2], [224.; 3], DRIP) });
            }
            all
        }
        // (the jet's engines, until it is off)
        4 => vec![Stream {
            spread: v(0.15, 0.3, 0.9),
            speed: v(-0.38, 0.045, 0.),
            stray: v(0.15, 0.03, 0.09),
            during: [300, ROLLS],
            ..base(4, 47, v(2.8, 0.8, -18.), [5.1; 2], [120., 94., 78.], BLAST)
        }],
        8 => {
            let mut all: Vec<_> = FIRES
                .iter()
                .map(|&(p, _)| Stream { spread: v(0.1, 0., 0.), speed: v(0., 0.065, 0.), stray: v(0.012, 0.01, 0.), ..base(8, 37, p + v(0., -1., 0.05), [4.1; 2], [30., 24., 16.], SOOT) })
                .collect();
            all.push(Stream { spread: v(4., 0.1, 1.5), speed: v(0., 0.018, -0.09), stray: v(0.002, 0.008, 0.02), ..base(3, 32, v(0., 0.5, -3.), [0.2, 1.4], [90., 70., 50.], DUST) });
            all
        }
        9 => vec![Stream { spread: v(5., 0.4, 5.), speed: v(0., -0.045, 0.), stray: v(0., 0.004, 0.), lamp: true, ..base(16, 76, v(0., 3.6, 0.), [0.08; 2], [224.; 3], MOTE) }],
        _ => vec![],
    }
}
/// The eighth arena's fires, and how far in their 16 pictures each is ahead.
const FIRES: [(Vec3, u32); 4] = [(Vec3::new(6.32, 6.25, -38.16), 0), (Vec3::new(-6.32, 6.25, -38.16), 2), (Vec3::new(-13.77, 5.35, -40.11), 4), (Vec3::new(13.77, 5.35, -40.11), 6)];

/// Every sprite of the arena at a frame. `heads`: the fighters' heads, which breathe in the cold.
pub(super) fn sprites(arena: usize, frame: u32, heads: &[(Vec3, Vec3)]) -> Vec<Sprite> {
    let mut out = vec![];
    for (i, s) in streams(arena).iter().enumerate() {
        s.sprites((arena * 16 + i) as u32, frame, &mut out);
    }
    let mut light = |pos: Vec3, size: f32, uv, strength: f32, added| out.push(Sprite { picture: LAMPS, pos, half: [size / 2.; 2], colour: [1., 1., 1., strength / 128.], uv, added });
    // (brighter and darker between 96 and 192, by two a frame)
    let pulse = |ahead: u32| 96. + 2. * (((frame + ahead) % 96) as f32 - 48.).abs();
    match arena {
        2 => {
            for (i, (x, y)) in [(-6.53, 6.87), (-1.29, 9.74), (1.18, 9.74), (6.33, 6.77)].into_iter().enumerate() {
                if chance(40 + i as u32, frame / 12, 0) > -0.25 {
                    light(Vec3::new(x, y, -32.59), 0.79, WHITE_LAMP, 192., true);
                }
            }
        }
        3 => {
            for (i, &(head, ahead)) in heads.iter().enumerate() {
                let breath = Stream {
                    every: 18,
                    life: 60,
                    at: head,
                    spread: Vec3::splat(0.03),
                    speed: ahead * 0.01 - Vec3::Y * 0.006,
                    stray: Vec3::splat(0.003),
                    size: [0.1, 0.45],
                    colour: [180., 180., 224.],
                    fade: &[(0., 50.), (8., 116.), (14., 64.), (30., 64.), (60., 0.)],
                    lamp: false,
                    during: ALWAYS,
                };
                breath.sprites(60 + i as u32, frame + 9 * i as u32, &mut out);
            }
        }
        4 => {
            if let Some(m) = jet(frame) {
                for (x, y, z, uv) in [(-4.02, 2.04, 6.18, GREEN_LAMP), (-4.3, 2.04, -5.8, GREEN_LAMP), (-5.07, 4.89, 2.63, GREEN_LAMP), (-5.18, 4.88, -2.23, RED_LAMP)] {
                    let own = Mat4::from_rotation_y(-FRAC_PI_2).transform_vector3(Vec3::new(x, y, z));
                    light(m.transform_point3(own), 1.12, uv, pulse(0), false);
                }
            }
        }
        5 => {
            let far = [(14.42, 7.19, -42.8), (-10.57, 9.42, -45.9), (14.57, 7.25, -28.03), (10.22, 30.08, -82.48), (17.77, 15.32, -35.47), (22.3, 14.03, -35.47)];
            for (i, (x, y, z)) in far.into_iter().enumerate() {
                light(Vec3::new(x, y, z), 1.56, RED_LAMP, if i < 3 { 192. } else { pulse(30 * i as u32) }, false);
            }
        }
        8 => {
            for (pos, ahead) in FIRES {
                let n = (frame / 4 + ahead) % 16;
                let (u, w) = ((32 + 64 * (n % 4)) as f32 / 256., 32. / 256.);
                let v = if n % 8 < 4 { 0. } else { 0.5 };
                out.push(Sprite { picture: FIRE + n as usize / 8, pos, half: [0.945, 2.52], colour: [1.; 4], uv: [u, v, u + w, v + 0.5], added: false });
            }
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_arena_has_its_floor() {
        assert!(super::MODELS.iter().all(|m| m.iter().any(|m| m.file == "0100")));
    }

    use super::*;

    #[test]
    fn the_jet_leaves_and_the_train_passes_as_measured() {
        let x = |w: Way, f| w.at(f).map(|m| m.0.transform_point3(Vec3::ZERO));
        let jet = |f| x(Way::Jet(Vec3::ZERO), f);
        assert_eq!(jet(0), Some(Vec3::new(-3., 0., -18.6)));
        for (frame, x, y) in [(780, 20.63, 0.), (810, 62.24, 0.), (840, 103.85, 0.), (870, 145.47, 0.), (900, 187.03, 3.75), (1050, 394.77, 41.25)] {
            let p = jet(frame).unwrap();
            assert!((p.x - x).abs() < 0.8 && (p.y - y).abs() < 0.2, "{frame}: {p}");
        }
        assert_eq!(jet(3000), None);
        assert_eq!(x(Way::Train(0.), 100).unwrap().x, 77.);
        assert!((x(Way::Train(0.), 600).unwrap().x + 5.39).abs() < 0.5);
        assert!((x(Way::Train(91.25), 600).unwrap().x - 85.86).abs() < 0.5);
    }

    #[test]
    fn streams_are_the_same_at_the_same_frame_and_fade_out() {
        for arena in 1..=9 {
            for frame in [0, 1, 500, 100_000] {
                let [a, b] = [0, 1].map(|_| sprites(arena, frame, &[(Vec3::Y, Vec3::X)]));
                assert!(a.len() < 200 && a.iter().zip(&b).all(|(a, b)| a.pos == b.pos && a.colour == b.colour && (0. ..2.1).contains(&a.colour[3])));
            }
        }
        assert_eq!(strength(STEAM, 24.), 128.);
        assert_eq!(strength(STEAM, 100.), 0.);
    }
}
