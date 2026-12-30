//! A player of a game's own tables of effects: what gives off which picture, how many a second, how fast and for how long.
//! What it shows depends only on the moment, so nothing has to be kept or rolled back.
use anyhow::{ensure, Context, Result};
use glam::Vec3;
use serde::Deserialize;

/// The tables count in centimetres and ticks, 60 a second.
const UNIT: f32 = 0.01;
const TICKS: f32 = 60.;

#[derive(Clone, Deserialize)]
pub struct Emitter {
    pub kind: String,
    pub texture: String,
    pub flags: Vec<String>,
    /// When it begins, for how long it goes on, and how many it gives off in a second and at most (0: any number).
    pub time: f32,
    #[serde(rename = "timeLimit")]
    pub lasts: f32,
    pub generation: f32,
    #[serde(rename = "geneLimit")]
    pub most: f32,
    /// How wide they are, first and last.
    pub size: [f32; 2],
    /// Of 255: red, green, blue, and the same at the end if it changes.
    pub color: Vec<f32>,
    /// At least and at most.
    pub life: [f32; 2],
    /// Two angles, which only turn what has a place or a speed already, then how far each way they begin and fly.
    #[serde(rename = "posRand")]
    pub place: [f32; 5],
    #[serde(rename = "vecRand")]
    pub speed: [f32; 5],
    /// What pulls them, a second.
    pub wind: [f32; 3],
}
#[derive(Deserialize)]
struct Link {
    effect: String,
    time: f32,
}
#[derive(Deserialize)]
struct Effect {
    name: String,
    links: Vec<Link>,
    emitters: Vec<Emitter>,
}
#[derive(Deserialize)]
pub struct Tables {
    effects: Vec<Effect>,
}

/// One picture in the air.
pub struct Speck<'a> {
    pub texture: &'a str,
    /// In metres from the middle of the effect.
    pub at: Vec3,
    pub wide: f32,
    pub turn: f32,
    /// As displayed.
    pub color: Vec3,
    /// Which part of the picture from the top, of how many.
    pub frame: [f32; 2],
    /// It is added to what is behind, and does not cover it.
    pub light: bool,
}

impl Tables {
    /// All that an effect gives off, with that of the effects it calls.
    pub fn burst(&self, name: &str) -> Result<Vec<Emitter>> {
        let mut all = vec![];
        self.gather(name, 0., 0, &mut all)?;
        Ok(all)
    }
    fn gather(&self, name: &str, late: f32, deep: u32, all: &mut Vec<Emitter>) -> Result<()> {
        ensure!(deep < 8, "the effect {name} calls itself");
        let effect = self.effects.iter().find(|e| e.name == name).with_context(|| format!("no effect {name}"))?;
        // shortcut: only pictures, until an effect with streaks ("line") is played
        all.extend(effect.emitters.iter().filter(|e| e.kind == "particle").map(|e| Emitter { time: e.time + late, ..e.clone() }));
        effect.links.iter().try_for_each(|l| self.gather(&l.effect, late + l.time, deep + 1, all))
    }
}

/// From 0 to 1: always the same for the same numbers.
fn chance(seed: u32, n: u32) -> f32 {
    let mut x = seed.wrapping_add(n.wrapping_mul(0x9e37_79b9));
    x = (x ^ (x >> 16)).wrapping_mul(0x21f0_aaad);
    x = (x ^ (x >> 15)).wrapping_mul(0x735a_2d97);
    (x ^ (x >> 15)) as f32 / u32::MAX as f32
}

/// What is in the air `age` ticks after it began. Another `seed` throws it another way.
pub fn specks(burst: &[Emitter], age: f32, seed: u32) -> Vec<Speck<'_>> {
    let mut all = vec![];
    for (k, e) in burst.iter().enumerate() {
        let most = if e.most > 0. { e.most } else { f32::MAX };
        let count = (e.generation / TICKS * e.lasts).clamp(1., most) as u32;
        for n in 0..count {
            let luck = |i: u32| chance(seed, k as u32 * 65536 + n * 16 + i);
            let spread = |i: u32, by: [f32; 5]| Vec3::from_array([2, 3, 4].map(|a| (luck(i + a) * 2. - 1.) * by[a as usize]));
            let old = age - e.time - n as f32 * TICKS / e.generation;
            let life = e.life[0] + (e.life[1] - e.life[0]) * luck(0);
            if old < 0. || old >= life {
                continue;
            }
            let part = old / life;
            let first = e.color.first_chunk().map_or(Vec3::splat(255.), |c: &[f32; 3]| Vec3::from(*c));
            let last = e.color.last_chunk().map_or(first, |c: &[f32; 3]| Vec3::from(*c));
            let has = |flag: &str| e.flags.iter().any(|f| f == flag);
            let at = spread(0, e.place) + spread(3, e.speed) * old + Vec3::from(e.wind) * (old / TICKS).powi(2) / 2.;
            all.push(Speck {
                texture: &e.texture,
                at: at * UNIT,
                wide: (e.size[0] + (e.size[1] - e.size[0]) * part) * UNIT,
                turn: if has("RandAngle") { luck(1) * std::f32::consts::TAU } else { 0. },
                color: first.lerp(last, part) / 255.,
                frame: if has("Anima4") { [(part * 4.).floor(), 4.] } else { [0., 1.] },
                light: has("Light"),
            });
        }
    }
    all
}

#[test]
fn an_effect_plays_what_it_calls_when_it_calls_it() {
    let one = |name: &str, count: f32| {
        format!(
            r#"{{"name":"{name}","links":[],"emitters":[{{"kind":"particle","texture":"t","flags":["Light"],"time":0,"timeLimit":6,"generation":{count},"geneLimit":0,
            "size":[0,100],"color":[255,0,0,0,0,0],"life":[10,10],"posRand":[0,0,0,0,0],"vecRand":[30,30,5,5,5],"wind":[0,0,0]}}]}}"#
        )
    };
    let all = r#"{"name":"all","links":[{"effect":"a","time":0},{"effect":"b","time":5}],"emitters":[]}"#;
    let round = r#"{"name":"round","links":[{"effect":"round","time":0}],"emitters":[]}"#;
    let tables: Tables = serde_json::from_str(&format!(r#"{{"effects":[{},{},{all},{round}]}}"#, one("a", 30.), one("b", 100.))).unwrap();
    assert!(tables.burst("round").is_err() && tables.burst("none").is_err());
    let burst = tables.burst("all").unwrap();
    let seen = |age: f32| specks(&burst, age, 7).len();
    // (three at 0, 2 and 4; ten from 5 on)
    assert_eq!([0., 2., 4., 5., 30.].map(seen), [1, 2, 3, 4, 0]);
    let half = &specks(&burst, 5., 7)[0];
    assert!((half.wide - 0.5).abs() < 1e-5 && (half.color.x - 0.5).abs() < 1e-5 && half.at.abs().max_element() <= 0.25);
}
