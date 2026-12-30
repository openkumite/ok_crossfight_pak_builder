//! Ehrgeiz's fighters and arenas as Cross-fight draws them: faces of one joint each, the weapon in the hand or put
//! away, and arenas whose walls are open on the side one looks from.
use crate::{
    beast_arena::Sheet,
    native::{self, Drawn, Native, Pen as _},
    norm,
};
use anyhow::{Context, Result};
use ehrgeiz_pak::{
    fight::{Guest, Look, Trace, FULL},
    model::Shape,
    roster::{self, Ground, ARENAS, FIGHTERS, ORDER},
    shot,
};
use glam::{Mat4, Vec2, Vec3, Vec3Swizzles};
use kumite_sdk::gpu::{self, Renderer, SkinVertex, SkinnedModel, StaticVertex, Texture};
use std::{collections::BTreeMap, path::Path, sync::Arc};
use tekken_pak::Scene;

/// Where its light comes from.
const LIGHT: Vec3 = Vec3::new(0.3, 0.85, 0.42);
/// The original's unit of an arena, in metres.
const UNIT: f32 = 4.096;
/// Its pictures are read smoothly, and enlarged before, or they would blur from near.
const FINE: u32 = 4;
/// How far the view turns either way before the open side of an arena shows.
const TURN: f32 = 0.45;
/// The pictures its effects are made of: round lights (white, blue, purple, yellow, of fire), the burst of a hit and that
/// of a guarded one, stars of both, and dust.
const LIGHTS: [&str; 10] = ["21", "14", "17", "22", "24", "01", "40", "60", "57", "12"];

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

pub struct Pack;

impl native::Pack for Pack {
    fn mark(&self) -> &'static str {
        "moves/00.txt"
    }
    fn roster(&self, _: &Path) -> Result<(Vec<(String, usize)>, Vec<String>)> {
        Ok((ORDER.map(|i| (FIGHTERS[i].name.into(), FIGHTERS[i].costumes)).into(), ARENAS.map(|a| a.name.into()).into()))
    }
    fn player(&self, r: &Renderer, dir: &Path, choice: &str) -> Result<(Box<dyn Native>, Box<dyn Drawn>, String)> {
        let (name, outfit) = choice.split_once(':').unwrap_or((choice, "1"));
        let id = *ORDER.iter().find(|&&id| norm(FIGHTERS[id].name) == norm(name)).context("unknown Ehrgeiz fighter")?;
        let costume = outfit.parse::<usize>()?.checked_sub(1).context("costumes begin at 1")?;
        let (guest, look) = Guest::load(&|file| read(dir, file), id, costume)?;
        let (skin, swaps) = skin(r, guest.shape(), &look)?;
        let light = |n: &&str| png(dir, &format!("images/fight_052_01-{n}.png")).map(|p| r.texture_smooth(p.width(), p.height(), &p));
        let lights = LIGHTS.iter().map(light).collect::<Result<_>>()?;
        Ok((Box::new(guest), Box::new(Body { skin, swaps, lights }), FIGHTERS[id].name.into()))
    }
    fn arena(&self, r: &Renderer, dir: &Path, id: &str) -> Result<(Scene, Box<dyn native::Stage>, String)> {
        let (scene, stage, name) = arena(r, dir, id)?;
        Ok((scene, Box::new(stage), format!("Ehrgeiz · {name}")))
    }
    fn music(&self, _: &Path, id: &str) -> Option<native::Song> {
        Some(native::Song { file: number(id)?.music.into(), gain: 0.42, loop_at: 0. })
    }
    fn portrait(&self, dir: &Path, name: &str, _: usize) -> Option<image::RgbaImage> {
        let id = ORDER.iter().find(|&&id| norm(FIGHTERS[id].name) == name)?;
        png(dir, &format!("images/portrait_{id:02}.png")).ok()
    }
    fn arena_card(&self, dir: &Path, id: &str) -> Option<image::RgbaImage> {
        png(dir, &format!("images/{}.png", number(id)?.preview)).ok()
    }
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

impl Drawn for Body {
    /// `foreign` knows nothing of the joints between two others.
    fn draw<'a>(&'a self, r: &Renderer, guest: &dyn Native, foreign: Option<&[Mat4]>, grow: Mat4, out: &mut Vec<&'a SkinnedModel>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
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
        out.push(&self.skin);
    }

    /// Flashes, dust, what flies and what gathers.
    fn sheets(&self, guest: &dyn Native, eye: Vec3, target: Vec3, sheets: &mut Vec<Sheet>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        let [glow, blue, purple, yellow, fire, burst, block, gold, ice, dust] = std::array::from_fn(|i| i);
        let ahead = (target - eye).normalize_or(Vec3::NEG_Z);
        let right = ahead.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = right.cross(ahead);
        let mut quads: [Vec<StaticVertex>; LIGHTS.len()] = Default::default();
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
                        light(dust, puff, right * half, up * half * 0.6, [fade(24.) * if ring { 0.4 } else { 0.36 }; 3]);
                    }
                }
                Trace::Hit | Trace::Guard => {
                    let hit = s.trace == Trace::Hit;
                    let power = (s.power as f32 / 20.).clamp(0.7, 1.3);
                    let half = (0.3 + age * 0.0225) * power * if hit { 1. } else { 0.7 };
                    light(if hit { burst } else { block }, at, right * half, up * half, [fade(15.); 3]);
                    for i in 0..if hit { 9 } else { 5 } {
                        let way = Vec2::from_angle(i as f32 * 2.4 + s.at.x * 7.);
                        let half = 0.1 * power * fade(12.);
                        let far = (0.08 + age * 0.045) * power + half;
                        light(if hit { gold } else { ice }, at + (right * way.x + up * way.y) * far, right * half, up * half, [1.; 3]);
                    }
                }
            }
        }
        let me = guest.me();
        for s in guest.shots() {
            let look = shot(me.id);
            let at = floor + Vec3::new(s.pos.x, 1.1, s.pos.y);
            // (of the disc's lights the one nearest to what each throws)
            let ball = match me.id {
                1 | 7 => fire,
                2 | 17 => glow,
                8 => purple,
                9 | 11 => yellow,
                _ => blue,
            };
            let half = look.wide * (0.8 + 0.01 * s.power as f32) * 0.5;
            for i in 0..look.tail {
                let part = 1. - i as f32 / look.tail as f32;
                let back = Vec3::new(s.way.x, 0., s.way.y) * i as f32 * 0.16;
                let half = half * (0.4 + 0.6 * part);
                light(ball, at - back, right * half, up * half, [part * 0.8; 3]);
            }
            light(glow, at, right * half * 0.6, up * half * 0.6, [1.; 3]);
        }
        if me.charging() > 0 {
            // It gathers, and flashes blue when it is full.
            let full = me.charging() >= FULL;
            let beat = (me.charging() % 12) as f32 / 12.;
            let half = if full { 0.8 + beat * 0.5 } else { 0.6 - beat * 0.3 };
            let color = if full { [0.67; 3] } else { [0.27, 0.24, 0.16] };
            light(if full { blue } else { glow }, guest.position() + Vec3::Y, right * half, up * half, color);
        }
        for (picture, quads) in self.lights.iter().zip(quads).filter(|q| !q.1.is_empty()) {
            sheets.push((picture.clone(), vec![], quads, vec![]));
        }
    }
}

/// The edge of an arena, which its walls and ledges make.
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
}

impl native::Pen for Pen {
    fn view(&self, axis: Vec3) -> Option<Vec3> {
        let turn = axis.z.atan2(axis.x).clamp(-TURN, TURN);
        Some(Vec3::new(turn.cos(), 0., turn.sin()))
    }
    fn hold(&self, at: Vec3) -> Vec3 {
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

impl native::Stage for Stage {
    fn pen(&self) -> Arc<dyn native::Pen> {
        Arc::new(self.pen.clone())
    }
    /// What poses alone and throws have cameras of their own: past the limit the arena turns with them.
    fn show(&mut self, r: &Renderer, scene: &mut Scene, look: &native::Look) {
        let native::Look { eye, target, about, tick, .. } = *look;
        for (id, picture) in self.shape.play(tick) {
            if let Some(texture) = self.pictures.get(id as usize) {
                r.update_texture(texture, [0, 0, picture.width(), picture.height()], &picture);
            }
        }
        let (right, middle) = ((target - eye).cross(Vec3::Y).with_y(0.).normalize_or(Vec3::X), about.xz());
        let turn = right.xz().rotate(self.pen.view(right).unwrap_or(right).xz() * Vec2::new(1., -1.));
        let from = self.pen.from((turn * Vec2::new(1., -1.)).rotate(eye.xz() - middle) + middle);
        for (mesh, mut vertices) in scene.statics.iter_mut().zip(self.vertices(Vec3::new(from.x, eye.y, from.y))) {
            for v in &mut vertices {
                let at = turn.rotate(Vec2::new(v.pos[0], v.pos[2]) - middle) + middle;
                (v.pos[0], v.pos[2]) = (at.x, at.y);
            }
            r.update_mesh(mesh, &vertices);
        }
    }
}

impl Stage {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arena_is_seen_from_its_open_side() {
        for a in &ARENAS {
            let pen = Pen(a.ground);
            assert!(pen.hold(Vec3::ZERO).length() < 1e-4, "{}: a round starts where nobody can stand", a.name);
            let at = Vec2::new(0.7, -0.3);
            assert!(pen.to(pen.from(at)).distance(at) < 1e-4);
            for step in 0..36 {
                let axis = Vec2::from_angle((step as f32 * 10.).to_radians());
                let right = pen.view(Vec3::new(axis.x, 0., axis.y)).unwrap();
                assert!(right.x >= TURN.cos() - 1e-4 && (right.length() - 1.).abs() < 1e-4);
            }
        }
    }
}
