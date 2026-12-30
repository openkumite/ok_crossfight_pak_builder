//! Bloody Roar 3's sparks of a blow: the game's own burst (0x1a200c), one spark for each point of the blow, flying out
//! ahead of it. The game draws nothing for a guarded one. The dust of a fall is among its fighters' own effect models.
use super::super::{beast_arena::Sheet, *};
use bloody_roar_pak::rules::formats::br3_ti;
use tekken::vfx::{Blend, Sprite};

/// The burst's picture is the third of the lower row, four a row.
const GRID: (u32, u32) = (4, 2);
const CELL: u32 = 6;
/// Red, green, blue and alpha, 128 being the picture's own.
const COLOR: [f32; 4] = [210., 112., 140., 128.];
/// Their width at first and at last, metres.
const WIDTH: [f32; 2] = [0.058, 0.024];

struct Spark {
    at: Vec3,
    /// metres a frame, at first
    speed: Vec3,
    life: f32,
    age: f32,
}

impl Spark {
    fn place(&self) -> Vec3 {
        self.at + self.speed * (self.age - self.age * self.age / (3.6 * self.life))
    }
}

pub(crate) struct Sparks {
    picture: Arc<gpu::Texture>,
    sparks: Vec<Spark>,
    seed: u32,
}

impl Sparks {
    pub fn load(r: &Renderer, dir: &Path) -> Result<Self> {
        let image = br3_ti::decode(&kumite_fs::read(&dir.join("game/image00/CHR/CMN/1000.TI"))?, 0).context("BR3's sparks: no picture")?;
        Ok(Self { picture: r.texture_smooth_clamped(image.width, image.height, &image.rgba), sparks: vec![], seed: 1 })
    }

    pub fn clear(&mut self) {
        self.sparks.clear();
    }

    /// `rate`: the game's frames a second.
    pub fn step<'a>(&mut self, given: impl Iterator<Item = &'a tekken_sim::HitEvent>, rate: u32) {
        self.sparks.iter_mut().for_each(|s| s.age += rate as f32 / 60.);
        self.sparks.retain(|s| s.age < s.life);
        for h in given.filter(|h| !h.blocked && h.base_damage > 0) {
            self.sparks.extend(burst(h.point / tekken::UNITS, h.strike, h.base_damage as u32, &mut self.seed));
        }
    }

    pub fn draw(&self, cam: &Camera, sheets: &mut Vec<Sheet>) {
        let sprites: Vec<_> = self
            .sparks
            .iter()
            .map(|s| {
                let gone = s.age / s.life;
                let light = COLOR.map(|c| c / 128.);
                Sprite {
                    pos: s.place(),
                    size: WIDTH[0] + (WIDTH[1] - WIDTH[0]) * gone,
                    cell: CELL,
                    color: [light[0], light[1], light[2], light[3] * (1. - gone)],
                    blend: Blend::Add,
                    mirror: false,
                    nearer: 0.1,
                    sheet: 0,
                    flat: None,
                }
            })
            .collect();
        let mut add = vec![];
        effect_quads(&sprites, 1., GRID, cam, &mut vec![], &mut add, &mut vec![]);
        sheets.push((self.picture.clone(), vec![], add, vec![]));
    }
}

fn burst(at: Vec3, strike: Vec3, points: u32, seed: &mut u32) -> Vec<Spark> {
    let mut any = || {
        *seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (*seed >> 16 & 0x7fff) as f32 / 32768.
    };
    let ahead = strike.with_y(0.).normalize_or(Vec3::X);
    let side = Vec3::Y.cross(ahead);
    // (shortcut: the game counts by the blow's stun, which is its damage in all but a few moves; pass the stun if one looks poor)
    let count = points.min(60);
    (0..count)
        .map(|_| {
            let life = (12. + any() * (2 * count + 16) as f32).floor();
            let (tilt, turn) = ((any() * 180. - 90.).to_radians(), (any() * 360. - 180.).to_radians());
            let way = side * (tilt.sin() * turn.sin()) + ahead * tilt.cos() - Vec3::Y * (tilt.sin() * turn.cos());
            Spark { at, speed: way * (3.8 + 1.6 * any()) * 0.01, life, age: 0. }
        })
        .collect()
}

#[test]
fn a_spark_for_each_point_flies_ahead() {
    let sparks = burst(Vec3::Y, Vec3::new(0., -3., 2.), 13, &mut 1);
    assert_eq!(sparks.len(), 13);
    for mut s in sparks {
        assert!((12. ..54.).contains(&s.life));
        assert!((0.0379..0.0541).contains(&s.speed.length()) && s.speed.z > -1e-6, "{}", s.speed);
        s.age = s.life;
        let gone = s.place().distance(Vec3::Y) / (s.speed.length() * s.life);
        assert!((gone - (1. - 1. / 3.6)).abs() < 1e-3, "{gone}");
    }
}
