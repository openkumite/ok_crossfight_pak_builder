//! Dead or Alive 2's effect pictures: its puff for a blow, a smaller one for a guarded blow, and its dust under who
//! falls. The frames and how wide they are drawn are the disc's (`dat/efc`); when and how fast they show is ours: that is in
//! the game's program, not in its data.
use super::super::{beast_arena::Sheet, *};
use tekken::vfx::{Blend, Sprite};

/// The file, its frames, the metres one is wide and the ticks it stays.
type Strip = (&'static str, u32, f32, u32);
const PUFF: Strip = ("puff.png", 17, 1.5, 1);
const DUST: Strip = ("dust.png", 16, 1., 2);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cloud {
    at: Vec3,
    dust: bool,
    scale: f32,
    age: u32,
}

impl Cloud {
    fn strip(&self) -> Strip {
        if self.dust {
            DUST
        } else {
            PUFF
        }
    }
    fn frame(&self) -> Option<u32> {
        let (_, frames, _, ticks) = self.strip();
        Some(self.age / ticks).filter(|&f| f < frames)
    }
}

#[derive(Default)]
struct Clouds {
    all: Vec<Cloud>,
    /// They lay a tick ago.
    down: bool,
}

impl Clouds {
    fn step<'a>(&mut self, given: impl Iterator<Item = &'a tekken_sim::HitEvent>, down: bool, feet: Vec3) {
        self.all.iter_mut().for_each(|c| c.age += 1);
        self.all.retain(|c| c.frame().is_some());
        self.all.extend(given.filter(|h| h.blocked || h.base_damage > 0).map(|h| {
            let scale = if h.blocked { 0.5 } else { 0.7 + h.base_damage.min(60) as f32 / 120. };
            Cloud { at: h.point / tekken::UNITS, dust: false, scale, age: 0 }
        }));
        if down && !self.down {
            self.all.push(Cloud { at: feet + Vec3::Y * 0.25, dust: true, scale: 1., age: 0 });
        }
        self.down = down;
    }
}

pub(crate) struct Puffs {
    pictures: [Arc<gpu::Texture>; 2],
    clouds: Clouds,
}

impl Puffs {
    /// None: a pack without the pictures.
    pub fn load(r: &Renderer, dir: &Path) -> Option<Self> {
        let picture = |strip: Strip| effect_atlas(r, &dir.join("effects").join(strip.0), true);
        Some(Self { pictures: [picture(PUFF)?, picture(DUST)?], clouds: Clouds::default() })
    }

    pub fn clear(&mut self) {
        self.clouds = Clouds::default();
    }

    pub fn step<'a>(&mut self, given: impl Iterator<Item = &'a tekken_sim::HitEvent>, down: bool, feet: Vec3) {
        self.clouds.step(given, down, feet);
    }

    pub fn draw(&self, cam: &Camera, sheets: &mut Vec<Sheet>) {
        for (picture, dust) in self.pictures.iter().zip([false, true]) {
            let sprites: Vec<_> = self
                .clouds
                .all
                .iter()
                .filter(|c| c.dust == dust)
                .filter_map(|c| Some(Sprite { pos: c.at, size: c.strip().2 * c.scale, cell: c.frame()?, color: [1.; 4], blend: Blend::Alpha, mirror: false, nearer: 0.3, sheet: 0, flat: None }))
                .collect();
            let mut alpha = vec![];
            effect_quads(&sprites, 1., (if dust { DUST } else { PUFF }.1, 1), cam, &mut vec![], &mut vec![], &mut alpha);
            sheets.push((picture.clone(), alpha, vec![], vec![]));
        }
    }
}

#[test]
fn a_fall_raises_dust_once_and_it_settles() {
    let mut clouds = Clouds::default();
    let mut lie = |down, ticks| {
        (0..ticks).for_each(|_| clouds.step([].iter(), down, Vec3::X));
        clouds.all.iter().map(|c| (c.dust, c.age)).collect::<Vec<_>>()
    };
    assert!(lie(false, 3).is_empty());
    assert_eq!(lie(true, 1), [(true, 0)]);
    assert_eq!(lie(true, 31), [(true, 31)]);
    assert!(lie(true, 1).is_empty());
}
