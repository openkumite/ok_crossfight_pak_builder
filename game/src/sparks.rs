//! The hits, guards, dust and trails of the games whose fighters do not draw them on their own: each game's pictures
//! moved by its rules.
use super::{beast_arena::Sheet, *};
use soulcalibur2_pak::effects as soul;
use tekken::t4::fx::{Effects, SQUARE};
use tekken_sim::t4::Spark;
use tobal2_pak::{hud, raster, rules::burst::Width};

mod br3;
mod doa2;
mod tobal2;
mod vf4;

/// Tobal 2's sprites of the effects ([`hud::look`]): each 16 texels wide. A white one follows them.
const LOOKS: [usize; 10] = [54, 55, 56, 57, 58, 60, 65, 67, 68, 0];

pub(super) enum Own {
    /// The shared pictures, then the fighter's own.
    Tekken4 {
        effects: Box<Effects>,
        pictures: [Option<Arc<gpu::Texture>>; 2],
    },
    Tobal {
        picture: Arc<gpu::Texture>,
        blade: tobal2_pak::frame::Model,
    },
    Virtua(vf4::Dust),
    Doa(doa2::Puffs),
    BloodyRoar(br3::Sparks),
    Soul {
        picture: Arc<gpu::Texture>,
        blows: Vec<(Vec3, Vec3, soul::Blow)>,
    },
}

impl Own {
    pub(super) fn load(r: &Renderer, root: &Path, fighter: &Fighter) -> Result<Option<Self>> {
        let dir = load::assets(root, fighter.title());
        Ok(Some(match fighter {
            Fighter::Tekken4(t) => {
                let effects = Box::new(t.effects.clone());
                let files = [effects.data.as_ref().map(|d| &d.picture), effects.attacks[0].as_ref().map(|a| &a.picture)];
                let pictures = files.map(|f| f.and_then(|f| effect_atlas(r, &dir.join(f), true)));
                Self::Tekken4 { effects, pictures }
            }
            Fighter::Tobal(_) => {
                let mut mem = raster::Vram::default();
                mem.hud(1089, &kumite_fs::read(&dir.join("raw/1089.bin"))?)?;
                let mut pixels = vec![];
                for v in 0..16 {
                    for [clut, left, top] in LOOKS.map(hud::look) {
                        for u in 0..16 {
                            let word = mem.texel(29, (clut * 64 + 55) as u16, left as u8 + u, top as u8 + v);
                            pixels.extend(if word == 0 { [0; 4] } else { raster::shade(word, [128; 3], 0) });
                        }
                    }
                    pixels.extend([255; 64]);
                }
                Self::Tobal { picture: r.texture(16 * (LOOKS.len() as u32 + 1), 16, &pixels), blade: tobal2_pak::frame::Model::blade(&dir)? }
            }
            Fighter::Virtua(v) => {
                let joints = v.setup.fighters[0].joints.iter().map(|j| &j.name);
                let Some(dust) = vf4::Dust::load(r, &dir, joints)? else { return Ok(None) };
                Self::Virtua(dust)
            }
            Fighter::Doa(..) => {
                let Some(puffs) = doa2::Puffs::load(r, &dir) else { return Ok(None) };
                Self::Doa(puffs)
            }
            Fighter::BloodyRoar(_) => Self::BloodyRoar(br3::Sparks::load(r, &dir)?),
            Fighter::Soul(_) => {
                let pixels = soul::pictures(&dir)?;
                let side = (pixels.len() / 4).isqrt() as u32;
                Self::Soul { picture: r.texture_smooth(side, side, &pixels), blows: vec![] }
            }
            _ => return Ok(None),
        }))
    }

    pub(super) fn clear(&mut self) {
        match self {
            Self::Tekken4 { effects, .. } => effects.clear(),
            Self::Tobal { .. } => {}
            Self::Virtua(dust) => dust.clear(),
            Self::Doa(puffs) => puffs.clear(),
            Self::BloodyRoar(sparks) => sparks.clear(),
            Self::Soul { blows, .. } => blows.clear(),
        }
    }

    /// One tick, with the blows this fighter gave in it; `acts`: whether they move on their own now.
    pub(super) fn step<'a>(&mut self, fighter: &Fighter, given: impl Iterator<Item = &'a tekken_sim::HitEvent>, acts: bool, (eye, target): (Vec3, Vec3)) {
        match (self, fighter) {
            (Self::Tekken4 { effects, .. }, Fighter::Tekken4(t)) => {
                let k = t.crossover_scale();
                effects.watch(eye / k, target / k);
                // (its last tick's: none of a hit test, which is the match's)
                for s in t.fight.p[0].sparks.iter().filter(|s| acts && !s.hit) {
                    let at = Vec3::from(s.at.map(|v| v as f32)) + Vec3::Y * (t.crossover_floor() / k * tekken::UNITS);
                    match s.kind {
                        Spark::DUST => effects.dust(at, t.stage),
                        Spark::WALL => effects.wall(at, s.dir[0] as u16, 1.),
                        Spark::OWN | Spark::ATTACK => effects.attack(0, at, s.dir),
                        Spark::WALL_HIT => {}
                        kind => effects.spawn(kind.into(), at, s.dir, 0.),
                    }
                }
                for h in given {
                    let (at, dir) = (h.point / k, h.strike.to_array().map(|v| v as i32));
                    let kinds: &[u8] = match h.base_damage {
                        _ if h.blocked => &[5, 6],
                        0 => &[7, 8],
                        21.. => &[0, 1, Spark::ATTACK, 2],
                        _ => &[0, 1],
                    };
                    for &kind in kinds {
                        if kind == Spark::ATTACK {
                            effects.attack(0, at, dir);
                        } else {
                            effects.spawn(kind.into(), at, dir, 0.);
                        }
                    }
                }
                effects.step();
            }
            (Self::Doa(puffs), Fighter::Doa(d, _)) => {
                let seen = d.view();
                puffs.step(given, seen.down, seen.position);
            }
            (Self::BloodyRoar(sparks), Fighter::BloodyRoar(b)) => sparks.step(given, b.tick_rate()),
            (Self::Soul { blows, .. }, _) => {
                for b in blows.iter_mut() {
                    b.2.age += 1;
                }
                blows.retain(|b| b.2.age < 15);
                blows.extend(given.map(|h| (h.point / tekken::UNITS, -h.strike.normalize_or_zero(), soul::Blow { damage: h.base_damage, guarded: h.blocked, deflected: false, age: 0 })));
            }
            _ => {}
        }
    }

    /// Where the fighter is drawn this tick.
    pub(super) fn follow(&mut self, fighter: &Fighter, pose: impl FnOnce() -> Vec<glam::Mat4>) {
        if let (Self::Virtua(dust), Fighter::Virtua(v)) = (self, fighter) {
            dust.step(&pose(), v.setup.stage.floor_y);
        }
    }

    pub(super) fn draw(&self, fighter: &Fighter, body: &Body, cam: &Camera, sheets: &mut Vec<Sheet>) -> Result<()> {
        match (self, fighter) {
            (Self::Tekken4 { effects, pictures }, Fighter::Tekken4(t)) => {
                let Some(data) = &effects.data else { return Ok(()) };
                let k = t.crossover_scale();
                let mut sprites = effects.sprites(cam.eye / k, (cam.fov_y * 0.5).tan());
                for s in &mut sprites {
                    (s.pos, s.size, s.nearer) = (s.pos * k, s.size * k, s.nearer * k);
                }
                let grids = [(data.columns, data.rows), effects.attacks[0].as_ref().map_or((1, 1), |a| (a.columns, a.rows))];
                for (sheet, (picture, grid)) in pictures.iter().zip(grids).enumerate() {
                    let Some(picture) = picture else { continue };
                    let (taken, group): (Vec<_>, Vec<_>) = sprites.iter().filter(|s| s.sheet == sheet).copied().partition(|s| s.blend == tekken::vfx::Blend::Sub);
                    let (mut alpha, mut add, mut sub) = (vec![], vec![], vec![]);
                    effect_quads(&group, SQUARE, grid, cam, &mut vec![], &mut add, &mut alpha);
                    effect_quads(&taken, SQUARE, grid, cam, &mut vec![], &mut sub, &mut vec![]);
                    sheets.push((picture.clone(), alpha, add, sub));
                }
            }
            (Self::Tobal { picture, blade }, Fighter::Tobal(g)) => {
                let ahead = (cam.target - cam.eye).normalize_or_zero();
                let mut sprites = vec![];
                let mut put = |at: Vec3, width: Width, light: u8, look: [usize; 3], blend: tekken::vfx::Blend| {
                    let pos = at * 0.001 + Vec3::Y * g.y;
                    let size = match width {
                        Width::World(w) => w * 0.001,
                        // (of the picture's 240 lines)
                        Width::Pixels(n) => n as f32 / 120. * (cam.fov_y * 0.5).tan() * (pos - cam.eye).dot(ahead),
                    };
                    let cell = LOOKS.iter().position(|&l| hud::look(l) == look).unwrap_or(LOOKS.len() - 1) as u32;
                    sprites.push(tekken::vfx::Sprite {
                        pos,
                        size,
                        cell,
                        color: [f32::from(light) / 128., f32::from(light) / 128., f32::from(light) / 128., 1.],
                        blend,
                        mirror: false,
                        nearer: 0.1,
                        sheet: 0,
                        flat: None,
                    });
                };
                for b in &g.bursts {
                    b.sparks().for_each(|s| put(s.at, s.width, s.light, hud::picture(b.kind), tekken::vfx::Blend::Add));
                }
                let mut shapes = tobal2::Shapes { up: g.y, eye: cam.eye, line: (cam.fov_y * 0.5).tan() / 120., ahead, over: vec![], add: vec![] };
                for p in g.spells() {
                    tobal2::spell(p, &mut shapes, blade, &mut put);
                }
                let (taken, group): (Vec<_>, Vec<_>) = sprites.into_iter().partition(|s| s.blend == tekken::vfx::Blend::Sub);
                let (grid, tobal2::Shapes { over, mut add, .. }, mut sub) = ((LOOKS.len() as u32 + 1, 1), shapes, vec![]);
                effect_quads(&group, 1., grid, cam, &mut vec![], &mut add, &mut vec![]);
                effect_quads(&taken, 1., grid, cam, &mut vec![], &mut sub, &mut vec![]);
                sheets.push((picture.clone(), over, add, sub));
            }
            (Self::Virtua(dust), _) => sheets.push((dust.picture.clone(), dust.cards(cam), vec![], vec![])),
            (Self::Doa(puffs), _) => puffs.draw(cam, sheets),
            (Self::BloodyRoar(sparks), _) => sparks.draw(cam, sheets),
            (Self::Soul { picture, blows }, Fighter::Soul(g)) => {
                let mut sparks = soul::Sparks::default();
                for &(at, toward, blow) in blows {
                    sparks.contact(at, toward, cam.eye, blow);
                }
                if let Body::Soul(player) = body {
                    player.flourish(&mut sparks, &g.actor, cam.eye)?;
                }
                let add = sparks.vertices.iter().map(|v| gpu::StaticVertex { pos: v.pos, uv: v.uv, color: v.color, cell: [0.; 4], normal: [0.; 4] }).collect();
                sheets.push((picture.clone(), vec![], add, vec![]));
            }
            _ => {}
        }
        Ok(())
    }
}
