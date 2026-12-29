//! Ehrgeiz's fighters and arenas as Cross-fight draws them: faces of one joint each, the weapon in the hand or put
//! away, and arenas whose walls are open on the side one looks from.
use crate::{beast_arena::Sheet, norm};
use anyhow::{Context, Result};
use ehrgeiz_pak::{
    fight::{Guest, Look, Trace, FULL},
    model::Shape,
    roster::{self, Ground, ARENAS, FIGHTERS, ORDER},
    shot,
};
use glam::{Mat4, Vec2, Vec3, Vec3Swizzles};
use kumite_sdk::{
    gpu::{self, Renderer, SkinVertex, SkinnedModel, StaticVertex, Texture},
    SoundFile,
};
use std::{collections::BTreeMap, path::Path, sync::Arc};
use tekken_pak::Scene;

/// Where the pak has its sounds and music.
const ROOT: &str = "assets/packs/ehrgeiz";
/// Where its light comes from.
const LIGHT: Vec3 = Vec3::new(0.3, 0.85, 0.42);
/// The original's unit of an arena, in metres.
const UNIT: f32 = 4.096;
/// Its pictures are read smoothly, and enlarged before, or they would blur from near.
const FINE: u32 = 4;
/// How far the view turns either way before the open side of an arena shows.
const TURN: f32 = 0.45;
/// The lights its effects are made of: round and white, of fire, and blue.
const LIGHTS: [&str; 3] = ["21", "18", "14"];

fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    kumite_fs::read(&dir.join(name)).with_context(|| name.to_owned())
}
fn png(dir: &Path, name: &str) -> Result<image::RgbaImage> {
    Ok(image::load_from_memory_with_format(&read(dir, name)?, image::ImageFormat::Png)?.into_rgba8())
}

pub struct Body {
    pub skin: SkinnedModel,
    /// Joints again after the body's own, for what is seen only with the weapon in use, or only without.
    swaps: Vec<(usize, bool)>,
    lights: Vec<Arc<Texture>>,
}

pub fn player(r: &Renderer, dir: &Path, choice: &str) -> Result<(Guest, Body, &'static str)> {
    let (name, outfit) = choice.split_once(':').unwrap_or((choice, "1"));
    let id = *ORDER.iter().find(|&&id| norm(FIGHTERS[id].name) == norm(name)).context("unknown Ehrgeiz fighter")?;
    let costume = outfit.parse::<usize>()?.checked_sub(1).context("costumes begin at 1")?;
    let (guest, look) = Guest::load(&|file| read(dir, file), id, costume)?;
    let (skin, swaps) = skin(r, guest.shape(), &look)?;
    let light = |n: &&str| png(dir, &format!("images/fight_052_01-{n}.png")).map(|p| r.texture_smooth(p.width(), p.height(), &p));
    let lights = LIGHTS.iter().map(light).collect::<Result<_>>()?;
    Ok((guest, Body { skin, swaps, lights }, FIGHTERS[id].name))
}

/// A skin has a picture and no colours: each colour of the model gets what it shows of the picture, dyed.
fn skin(r: &Renderer, shape: &Shape, look: &Look) -> Result<(SkinnedModel, Vec<(usize, bool)>)> {
    let picture = look.pictures.first().context("Ehrgeiz fighter without a picture")?;
    let size = Vec2::new(picture.width() as f32, picture.height() as f32);
    let key = |c: [f32; 4]| [c[0], c[1], c[2]].map(|v| (v * 32.).round() as u32);
    let corners = || {
        let parts = shape.parts.iter().zip(&look.faces);
        parts.flat_map(|(p, faces)| faces.as_chunks::<3>().0.iter().map(move |f| (p, f.map(|i| i as usize))))
    };
    let mut areas: BTreeMap<[u32; 3], [Vec2; 2]> = BTreeMap::new();
    for (p, face) in corners() {
        // (one or two of a corner's colours differ on the hidden fighters alone)
        let [low, high] = areas.entry(key(p.points[face[0]].color)).or_insert([Vec2::MAX, Vec2::MIN]);
        for i in face {
            let at = Vec2::from(p.points[i].uv) * size;
            (*low, *high) = (low.min(at), high.max(at));
        }
    }
    let margin = FINE as f32;
    let mut width = 0;
    let cells: BTreeMap<_, _> = areas
        .into_iter()
        .map(|(color, [low, high])| {
            let low = (low - margin).max(Vec2::ZERO).floor();
            let wide = ((high + margin).min(size) - low).ceil().as_uvec2();
            width += wide.x;
            (color, (low.as_uvec2(), wide, width - wide.x))
        })
        .collect();
    let height = cells.values().map(|c| c.1.y).max().context("empty Ehrgeiz model")?;
    let mut sheet = image::RgbaImage::new(width, height);
    for (color, (from, wide, x)) in &cells {
        let mut part = image::imageops::crop_imm(picture, from.x, from.y, wide.x, wide.y).to_image();
        for pixel in part.pixels_mut() {
            for (v, c) in pixel.0.iter_mut().zip(color) {
                *v = (u32::from(*v) * c / 32).min(255) as u8;
            }
        }
        image::imageops::replace(&mut sheet, &part, i64::from(*x), 0);
    }
    let sheet_size = Vec2::new(width as f32, height as f32);
    let mut swaps = vec![];
    let mut vertices = vec![];
    for (p, face) in corners() {
        let (from, _, x) = cells[&key(p.points[face[0]].color)];
        for i in face {
            let v = p.points[i];
            let joint = match p.weapon {
                None => p.joints[i],
                Some(armed) => {
                    let swap = (p.joints[i], armed);
                    shape.bones.skin.len()
                        + swaps.iter().position(|s| *s == swap).unwrap_or_else(|| {
                            swaps.push(swap);
                            swaps.len() - 1
                        })
                }
            };
            let uv = (Vec2::from(v.uv) * size - from.as_vec2() + Vec2::X * x as f32) / sheet_size;
            let [nx, ny, nz, _] = v.normal;
            vertices.push(SkinVertex { pos: v.pos, normal: [nx, ny, nz], uv: uv.into(), joints: [joint as u16, 0, 0, 0], weights: [1., 0., 0., 0.], look: [0., 5., 1., 0.] });
        }
    }
    anyhow::ensure!(shape.bones.skin.len() + swaps.len() <= 160, "too many joints");
    let indices: Vec<_> = (0..vertices.len() as u32).collect();
    let mut skin = r.skinned(&vertices, &indices, indices.len(), [indices.len(); 2], r.texture_smooth(width, height, &sheet));
    let more = Some([(Vec3::new(0.16, 0.18, 0.24), Vec3::new(-0.6, 0.4, -0.65)), (Vec3::ZERO, Vec3::Y)]);
    let light = gpu::StageLight { ambient: Vec3::splat(0.8), key: Vec3::new(0.4, 0.38, 0.36), toward: LIGHT, more, fill: Vec3::ZERO, material: Vec3::ONE, pulse: None };
    r.set_model_light(&skin, Some(light));
    r.set_shadow(&mut skin, &vertices, &indices);
    Ok((skin, swaps))
}

impl Body {
    /// `foreign`: a pose of another game, which knows nothing of the joints between two others.
    pub fn pose(&self, r: &Renderer, guest: &Guest, foreign: Option<&[Mat4]>, grow: Mat4) {
        let pose = match foreign {
            Some(pose) => {
                let mut pose = pose.to_vec();
                guest.smooth(&mut pose);
                pose
            }
            None => guest.matrices(),
        };
        let mut bones: Vec<_> = pose.iter().zip(guest.inverse_bind()).map(|(m, rest)| grow * *m * *rest).collect();
        for &(joint, armed) in &self.swaps {
            bones.push(if armed == guest.me().armed { bones[joint] } else { Mat4::ZERO });
        }
        r.update_bones(&self.skin, &bones);
    }

    /// Flashes, dust, what flies and what gathers, towards the camera.
    pub fn sheets(&self, guest: &Guest, eye: Vec3, target: Vec3, sheets: &mut Vec<Sheet>) {
        const GLOW: usize = 0;
        const FIRE: usize = 1;
        const COLD: usize = 2;
        let ahead = (target - eye).normalize_or(Vec3::NEG_Z);
        let right = ahead.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = right.cross(ahead);
        let mut quads: [Vec<StaticVertex>; 3] = Default::default();
        // `x` and `y`: half of its sides.
        let mut light = |kind: usize, at: Vec3, x: Vec3, y: Vec3, [r, g, b]: [f32; 3]| {
            let corner = |i: f32, j: f32| StaticVertex { pos: (at + x * i + y * j).into(), uv: [0.5 + i / 2., 0.5 - j / 2.], color: [r, g, b, 1.], cell: [0.; 4], normal: [0.; 4] };
            let quad = [corner(-1., 1.), corner(1., 1.), corner(1., -1.), corner(-1., -1.)];
            quads[kind].extend([0, 1, 2, 0, 2, 3].map(|i| quad[i]));
        };
        let floor = Vec3::Y * guest.floor();
        for s in guest.sparks() {
            let (age, at) = (f32::from(s.age), floor + s.at);
            let fade = |ticks: f32| (1. - age / ticks).max(0.);
            match s.trace {
                Trace::Dust | Trace::Thump => {
                    // Puffs that spread and thin out: a few at a foot, a ring around a body.
                    let ring = s.trace == Trace::Thump;
                    let count = if ring { 12 } else { 4 };
                    for i in 0..count {
                        let way = Vec2::from_angle(i as f32 * std::f32::consts::TAU / count as f32 + s.at.x * 9.);
                        let out = way * if ring { 0.35 + age * 0.04 } else { 0.06 + age * 0.012 };
                        let half = 0.13 + age * 0.007;
                        let puff = at + Vec3::new(out.x, 0.04 + age * 0.006, out.y);
                        light(GLOW, puff, right * half, up * half, [fade(24.) * if ring { 0.2 } else { 0.18 }; 3]);
                    }
                }
                Trace::Hit | Trace::Guard => {
                    let hit = s.trace == Trace::Hit;
                    let power = (s.power as f32 / 20.).clamp(0.7, 1.3);
                    // A guarded strike only throws sparks.
                    if hit {
                        let half = (0.3 + age * 0.0225) * power;
                        light(FIRE, at, right * half, up * half, [fade(15.) * 0.9; 3]);
                    }
                    let color = if hit { [1., 0.92, 0.55] } else { [0.75, 0.84, 1.] };
                    for i in 0..if hit { 9 } else { 5 } {
                        let way = Vec2::from_angle(i as f32 * 2.4 + s.at.x * 7.);
                        let (along, across) = (right * way.x + up * way.y, up * way.x - right * way.y);
                        let long = 0.09 * power * fade(12.);
                        let far = (0.08 + age * 0.045) * power + long;
                        light(GLOW, at + along * far, along * long, across * 0.02, color.map(|c| c * fade(12.)));
                    }
                }
            }
        }
        let me = guest.me();
        for s in guest.shots() {
            let look = shot(me.id);
            let at = floor + Vec3::new(s.pos.x, 1.1, s.pos.y);
            let half = look.wide * (0.8 + 0.01 * s.power as f32) * 0.5;
            for i in 0..look.tail {
                let part = 1. - i as f32 / look.tail as f32;
                let back = Vec3::new(s.way.x, 0., s.way.y) * i as f32 * 0.16;
                let half = half * (0.4 + 0.6 * part);
                light(GLOW, at - back, right * half, up * half, look.color.map(|v| f32::from(v) / 255. * part * 0.8));
            }
            light(GLOW, at, right * half * 0.6, up * half * 0.6, [1.; 3]);
        }
        if me.charging() > 0 {
            // It gathers, and flashes blue when it is full.
            let full = me.charging() >= FULL;
            let beat = (me.charging() % 12) as f32 / 12.;
            let half = if full { 0.8 + beat * 0.5 } else { 0.6 - beat * 0.3 };
            let color = if full { [0.67; 3] } else { [0.27, 0.24, 0.16] };
            light(if full { COLD } else { GLOW }, guest.position() + Vec3::Y, right * half, up * half, color);
        }
        for (picture, quads) in self.lights.iter().zip(quads).filter(|q| !q.1.is_empty()) {
            sheets.push((picture.clone(), vec![], quads, vec![]));
        }
    }
}

/// The edge of an arena, which its walls and ledges make, in the match's metres: a round starts at the middle, and the
/// screen's right is +X.
#[derive(Clone)]
pub struct Pen(Ground);

impl Pen {
    fn from(&self, at: Vec2) -> Vec2 {
        self.0.right().rotate(at) + Vec2::from(self.0.start)
    }
    fn to(&self, at: Vec2) -> Vec2 {
        let Vec2 { x, y } = self.0.right();
        Vec2::new(x, -y).rotate(at - Vec2::from(self.0.start))
    }
    /// The screen's right for two fighters in a line along `axis`. These arenas are built to be seen from one side.
    pub fn view(&self, axis: Vec3) -> Vec3 {
        let turn = axis.z.atan2(axis.x).clamp(-TURN, TURN);
        Vec3::new(turn.cos(), 0., turn.sin())
    }
    /// The nearest place to stand at.
    pub fn hold(&self, at: Vec3) -> Vec3 {
        let p = self.to(self.0.hold(self.from(at.xz())));
        Vec3::new(p.x, at.y, p.y)
    }
}

/// An arena's parts, whose faces are seen from the front alone, and some move or change.
pub struct Stage {
    pub pen: Pen,
    shape: Shape,
    faces: Vec<Vec<u32>>,
    pictures: Vec<Arc<Texture>>,
}

impl Stage {
    /// What poses alone and throws have cameras of their own: past the limit the arena turns with them, `about` whom they show.
    pub fn show(&mut self, r: &Renderer, scene: &mut Scene, (eye, target): (Vec3, Vec3), about: Vec3, tick: u32) {
        for (id, picture) in self.shape.play(tick) {
            if let Some(texture) = self.pictures.get(id as usize) {
                r.update_texture(texture, [0, 0, picture.width(), picture.height()], &picture);
            }
        }
        let (right, middle) = ((target - eye).cross(Vec3::Y).with_y(0.).normalize_or(Vec3::X), about.xz());
        let turn = right.xz().rotate(self.pen.view(right).xz() * Vec2::new(1., -1.));
        let from = self.pen.from((turn * Vec2::new(1., -1.)).rotate(eye.xz() - middle) + middle);
        for (mesh, mut vertices) in scene.statics.iter_mut().zip(self.vertices(Vec3::new(from.x, eye.y, from.y))) {
            for v in &mut vertices {
                let at = turn.rotate(Vec2::new(v.pos[0], v.pos[2]) - middle) + middle;
                (v.pos[0], v.pos[2]) = (at.x, at.y);
            }
            r.update_mesh(mesh, &vertices);
        }
    }
    /// `eye`: in the arena's own place.
    fn vertices(&self, eye: Vec3) -> impl Iterator<Item = Vec<StaticVertex>> + '_ {
        self.shape.parts.iter().zip(&self.faces).map(move |(part, faces)| {
            let corners = |face: &[u32; 3]| {
                let front = part.faces(*face, eye);
                face.map(|i| {
                    let v = part.points[i as usize];
                    let at = self.pen.to(Vec2::new(v.pos[0], v.pos[2]));
                    let pos = if front { [at.x, v.pos[1], at.y] } else { [0.; 3] };
                    StaticVertex { pos, uv: v.uv, color: v.color, cell: [0.; 4], normal: [0.; 4] }
                })
            };
            faces.as_chunks::<3>().0.iter().flat_map(corners).collect()
        })
    }
}

/// `id` counts from 1, in the order of its own selection.
fn number(id: &str) -> Option<&'static roster::Arena> {
    ARENAS.get(id.parse::<usize>().ok()?.checked_sub(1)?)
}

pub fn arena(r: &Renderer, dir: &Path, id: &str) -> Result<(Scene, Stage, &'static str)> {
    let arena = number(id).context("unknown Ehrgeiz arena")?;
    let file = roster::arena_file(ARENAS.iter().position(|a| a.name == arena.name).unwrap_or_default(), false);
    let (shape, pictures, faces) = Shape::parse(&read(dir, &file)?, &file, UNIT, arena.level).with_context(|| file.clone())?;
    let mut scene = Scene::empty(r, dir, None, Some(gpu::Shadow { toward: LIGHT, floor: 0., colour: Vec3::ZERO, alpha: Some(0.55), around: None }));
    let white = std::iter::once(r.texture(1, 1, &[255; 4]));
    let pictures = white.chain(pictures.iter().map(|p| r.texture_smooth_tiled(p.width(), p.height(), p))).collect();
    let stage = Stage { pen: Pen(arena.ground), shape, faces, pictures };
    let start = Vec2::from(arena.ground.start);
    for (part, vertices) in stage.shape.parts.iter().zip(stage.vertices(Vec3::new(start.x, 1., start.y))) {
        let indices: Vec<_> = (0..vertices.len() as u32).collect();
        let picture = part.picture().map_or(0, |p| p + 1);
        scene.statics.push(r.dynamic_mesh(&vertices, &indices, stage.pictures[picture].clone()));
    }
    if let Some((files, round)) = arena.sky {
        scene.statics.push(sky(r, dir, files, f32::from(round), stage.pen.to(arena.ground.middle()))?);
    }
    Ok((scene, stage, arena.name))
}

/// What surrounds it: pictures side by side, going round so many times.
fn sky(r: &Renderer, dir: &Path, files: &[&str], round: f32, middle: Vec2) -> Result<gpu::StaticMesh> {
    const FAR: f32 = 30.;
    const STEPS: u32 = 96;
    let parts = files.iter().map(|f| png(dir, f)).collect::<Result<Vec<_>>>()?;
    let (wide, high) = (parts.iter().map(|p| p.width()).sum(), parts.iter().map(|p| p.height()).max().unwrap_or_default());
    let mut all = image::RgbaImage::new(wide, high);
    let mut x = 0;
    for part in &parts {
        image::imageops::replace(&mut all, part, x, 0);
        x += i64::from(part.width());
    }
    let tall = std::f32::consts::TAU * FAR / round * high as f32 / wide as f32;
    let vertex = |i: u32| {
        let part = (i / 2) as f32 / STEPS as f32;
        let at = middle + Vec2::from_angle(part * std::f32::consts::TAU) * FAR;
        let top = i % 2 == 1;
        let uv = [part * round, if top { 0.01 } else { 0.99 }];
        StaticVertex { pos: [at.x, if top { tall - 7. } else { -7. }, at.y], uv, color: [1.; 4], cell: [0.; 4], normal: [0.; 4] }
    };
    let vertices: Vec<_> = (0..STEPS * 2 + 2).map(vertex).collect();
    // Seen from inside whichever way that is round.
    let indices: Vec<_> = (0..STEPS).flat_map(|i| [0, 1, 2, 2, 1, 3, 0, 2, 1, 1, 2, 3].map(|k| i * 2 + k)).collect();
    Ok(r.static_mesh(&vertices, &indices, r.texture_smooth_tiled(wide, high, &all)))
}

pub fn music(id: &str) {
    let Some(arena) = number(id) else { return };
    let path = format!("{ROOT}/{}", arena.music);
    kumite_sdk::music_file(Some(kumite_sdk::MusicFile { path: &path, looped: true, loop_at: 0., start: 0., gain: 0.42 }));
}

/// How many of them there are to hear.
pub fn play(guest: &Guest) -> u64 {
    for (file, volume) in guest.calls() {
        kumite_sdk::sound_file(SoundFile { path: &format!("{ROOT}/sfx/{file}.wav"), volume: *volume, speed: 1., voice: None, loop_at: None });
    }
    guest.calls().len() as u64
}

/// The faces of its own selection.
pub fn portrait(dir: &Path, name: &str) -> Option<image::RgbaImage> {
    let id = ORDER.iter().find(|&&id| norm(FIGHTERS[id].name) == name)?;
    png(dir, &format!("images/portrait_{id:02}.png")).ok()
}

pub fn arena_card(dir: &Path, id: &str) -> Option<image::RgbaImage> {
    png(dir, &format!("images/{}.png", number(id)?.preview)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CrossPhase, Runtime};
    use anyhow::ensure;
    use ok_pak_common::input::Pad;

    fn root() -> Result<std::path::PathBuf> {
        Ok(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?.into())
    }
    fn match_of(p1: &str, p2: &str, stage: &str, more: &[&str]) -> Result<Runtime> {
        let args: Vec<_> = ["--player", p1, "--opponent", p2, "--stage", stage, "--mute", "--no-intros"].iter().chain(more).map(|s| s.to_string()).collect();
        Runtime::load(&root()?, &args, Renderer { size: [320., 180.] }, &Default::default())
    }

    #[test]
    fn an_arena_is_seen_from_its_open_side() {
        for a in &ARENAS {
            let pen = Pen(a.ground);
            assert!(pen.hold(Vec3::ZERO).length() < 1e-4, "{}: a round starts where nobody can stand", a.name);
            let at = Vec2::new(0.7, -0.3);
            assert!(pen.to(pen.from(at)).distance(at) < 1e-4);
            for step in 0..36 {
                let axis = Vec2::from_angle((step as f32 * 10.).to_radians());
                let right = pen.view(Vec3::new(axis.x, 0., axis.y));
                assert!(right.x >= TURN.cos() - 1e-4 && (right.length() - 1.).abs() < 1e-4);
            }
        }
    }

    #[test]
    #[ignore = "needs converted Ehrgeiz in OPENKUMITE_ASSETS"]
    fn ehrgeiz_roster_arenas_and_art() -> Result<()> {
        let (dir, r) = (root()?.join("packs/ehrgeiz"), Renderer { size: [320., 180.] });
        for f in ORDER.map(|id| &FIGHTERS[id]) {
            for costume in 1..=f.costumes {
                player(&r, &dir, &format!("{}:{costume}", f.name)).with_context(|| format!("{}:{costume}", f.name))?;
            }
            ensure!(portrait(&dir, &norm(f.name)).is_some(), "no face of {}", f.name);
        }
        ensure!(player(&r, &dir, "cloud:3").is_err() && player(&r, &dir, "cloud:0").is_err() && player(&r, &dir, "rio:1").is_err());
        for (n, a) in (1..).zip(&ARENAS) {
            let id = n.to_string();
            arena(&r, &dir, &id)?;
            ensure!(arena_card(&dir, &id).is_some(), "no card of {id}");
            ensure!(kumite_fs::exists(&dir.join(a.music)), "no song of {}", a.name);
        }
        ensure!(arena(&r, &dir, "0").is_err() && arena(&r, &dir, "12").is_err());
        Ok(())
    }

    #[test]
    #[ignore = "needs converted Ehrgeiz and Tekken 4 in OPENKUMITE_ASSETS"]
    fn ehrgeiz_fights_in_both_seats_and_rewinds() -> Result<()> {
        for (n, id) in ORDER.into_iter().enumerate() {
            let me = format!("ehrgeiz:{}", norm(FIGHTERS[id].name));
            // (theirs and their opponents', in both seats)
            let mut hits = [0; 2];
            for seat in 0..2 {
                let (p1, p2) = if seat == 0 { (&*me, "t4:Paul:1") } else { ("t4:Paul:1", &*me) };
                let stage = format!("ehrgeiz:{}", (n * 2 + seat) % ARENAS.len() + 1);
                let mut run = match_of(p1, p2, &stage, &["--ai", "1,2", "--rounds", "1"])?;
                for t in 0..3000 {
                    run.step_all(Default::default())?;
                    for h in &run.game.hits {
                        hits[h.attacker ^ seat] += 1;
                    }
                    let pen = run.game.pen.as_ref().context("no edge")?;
                    let out = run.game.views.iter().map(|v| pen.hold(v.position).distance(v.position)).fold(0., f32::max);
                    ensure!(run.game.phase != CrossPhase::Fight || out < 0.05, "{me} on {stage}: {out} m outside at {t}");
                }
                run.game.reset_round();
                run.game.phase = CrossPhase::Fight;
                let start = run.game.checkpoint();
                let ends = [0; 2].map(|_| {
                    run.game.rewind(&start);
                    for t in 0..200u32 {
                        run.game.step_pads([0, 1].map(|i| Pad { right: i == 0, left: i == 1, buttons: if t % 23 < 2 { 2 << (t / 23 % 3) } else { 0 }, ..Default::default() }));
                    }
                    run.game.checksum(7)
                });
                assert_eq!(ends[0], ends[1], "{me} in seat {seat}");
            }
            ensure!(hits[0] > 5 && hits[1] > 0, "{me}: {hits:?}");
        }
        Ok(())
    }

    #[test]
    #[ignore = "needs converted Ehrgeiz and Tekken 4 in OPENKUMITE_ASSETS"]
    fn ehrgeiz_throws_and_is_thrown() -> Result<()> {
        let mut errors = vec![];
        for id in ORDER {
            let name = FIGHTERS[id].name;
            for (thrower, buttons) in [(0, 7), (1, 10)] {
                let mut run = match_of(&format!("ehrgeiz:{}", norm(name)), "t4:Paul:1", "t4:0", &["--positions", "-0.39,0,0.39,0"])?;
                let g = &mut run.game;
                while g.phase != CrossPhase::Fight {
                    g.step_pads(Default::default());
                }
                let mut frames = 0;
                for t in 0..500 {
                    let mut pads = [Pad::default(); 2];
                    pads[thrower].buttons = if t < 3 { buttons } else { 0 };
                    pads[1 - thrower].up = t > 300 && t % 20 < 3;
                    g.step_pads(pads);
                    frames += u32::from(g.grappling() == Some(thrower));
                    ensure!((0..2).all(|i| g.drawn_pose(None, i, g.pose_override[i].as_deref()).iter().all(|m| m.is_finite())), "{name}: pose at {t}");
                }
                let seen = &g.views[1 - thrower];
                // (Koji's is a shove, which takes nothing, and the beast has none)
                if thrower == 0 && name == "DJANGO" {
                    ensure!(frames == 0, "the beast throws");
                    continue;
                }
                let hurt = seen.health < 9700 || (name == "KOJI" && thrower == 0);
                if frames <= 20 || !hurt || g.grappling().is_some() || seen.down {
                    errors.push(format!("{name}, thrower {thrower}: {frames} frames, health {}, down {}, held {:?}", seen.health, seen.down, g.grappling()));
                }
            }
        }
        ensure!(errors.is_empty(), "{}", errors.join("\n"));
        Ok(())
    }
}
