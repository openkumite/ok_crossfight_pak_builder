//! Garouden's fighters and arenas as Cross-fight draws them: a body in several parts with a picture each, and arenas
//! whose walls and things open where the camera looks from behind them.
use crate::{
    beast_arena::Sheet,
    lips::{joint, Jaw},
    native::{self, Drawn, Native},
    norm,
};
use anyhow::{ensure, Context, Result};
use effects::{Emitter, Speck};
use garouden_pak::{
    fight::{guest::Guest, keep, middle},
    model::{Model, Part},
    Index,
};
use glam::{Mat4, Vec2, Vec3, Vec3Swizzles};
use kumite_sdk::{
    gpu::{self, Renderer, SkinVertex, SkinnedModel, StaticVertex, Texture},
    scene::Surface,
};
use std::{collections::HashMap, path::Path, sync::Arc};
use tekken_pak::Scene;

pub mod effects;

/// The game's own effects of a light blow, a heavy one, and the same two guarded.
const BLOWS: [&str; 4] = ["HIT_S", "HIT_L", "GUARD_S", "GUARD_L"];

/// Where its light comes from.
const LIGHT: Vec3 = Vec3::new(0.3, 0.85, 0.42);
/// The models are in centimetres, and a normal grows and shrinks with them.
const UNIT: f32 = 0.01;

fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    kumite_fs::read(&dir.join(name)).with_context(|| name.to_owned())
}
fn index(dir: &Path) -> Result<Index> {
    Index::parse(&read(dir, "index.json")?)
}
fn png(dir: &Path, name: &str) -> Result<image::RgbaImage> {
    Ok(image::load_from_memory_with_format(&read(dir, name)?, image::ImageFormat::Png)?.into_rgba8())
}
/// `id` counts from 1.
fn arena<'a>(index: &'a Index, id: &str) -> Option<&'a garouden_pak::Arena> {
    index.arenas.get(id.parse::<usize>().ok()?.checked_sub(1)?)
}

pub struct Pack;

impl native::Pack for Pack {
    fn mark(&self) -> &'static str {
        "index.json"
    }
    fn roster(&self, dir: &Path) -> Result<(Vec<(String, usize)>, Vec<String>)> {
        let index = index(dir)?;
        let fighters = index.order().into_iter().map(|i| &index.fighters[i]).map(|f| (f.name().into(), f.costumes.len()));
        Ok((fighters.collect(), index.arenas.iter().map(|a| a.about().0.into()).collect()))
    }
    fn player(&self, r: &Renderer, dir: &Path, choice: &str) -> Result<(Box<dyn Native>, Box<dyn Drawn>, String)> {
        let (name, outfit) = choice.split_once(':').unwrap_or((choice, "1"));
        let index = index(dir)?;
        let fighter = index.fighters.iter().find(|f| norm(f.name()) == norm(name)).context("unknown Garouden fighter")?;
        let costume = outfit.parse::<usize>()?.checked_sub(1).context("costumes begin at 1")?;
        let file = read(dir, &fighter.file)?;
        let (guest, look) = Guest::load(&file, fighter, costume)?;
        let jaw = Jaw { joints: ["BF_AGO", "BF_LIP_DL"].iter().filter_map(|n| joint(&file, n)).collect(), open: 0. };
        let pictures: Vec<_> = look.pictures.iter().map(|p| r.texture_filtered(p.width(), p.height(), p)).collect();
        let skins = skins(r, &look.parts, &pictures)?;
        let tables: effects::Tables = serde_json::from_slice(&read(dir, "vfx/effects.json")?)?;
        let blows = BLOWS.iter().map(|b| tables.burst(b)).collect::<Result<Vec<_>>>()?;
        let mut pictures = HashMap::new();
        for e in blows.iter().flatten() {
            if !pictures.contains_key(&e.texture) {
                let p = png(dir, &format!("vfx/{}.png", e.texture))?;
                pictures.insert(e.texture.clone(), r.texture_smooth(p.width(), p.height(), &p));
            }
        }
        Ok((Box::new(guest), Box::new(Body { skins, jaw, blows, pictures }), fighter.name().into()))
    }
    fn arena(&self, r: &Renderer, dir: &Path, id: &str) -> Result<(Scene, Box<dyn native::Stage>, String)> {
        let index = index(dir)?;
        let arena = arena(&index, id).context("unknown Garouden arena")?;
        let (parts, pictures) = Model::parse(&read(dir, &arena.file)?, &arena.file, None)?.read(None)?;
        let mut scene = Scene::empty(r, dir, None, Some(gpu::Shadow { toward: LIGHT, floor: 0., colour: Vec3::ZERO, alpha: Some(0.55), around: None }));
        let pictures: Vec<_> = pictures.iter().map(|p| r.texture_addressed(p.width(), p.height(), p, [true; 2])).collect();
        let pen = Pen { middle: middle(&arena.walls), walls: arena.walls.clone() };
        for part in &parts {
            let vertices = vertices(part, pen.middle, part.shown.len() * 3);
            let indices: Vec<_> = (0..vertices.len() as u32).collect();
            let mesh = r.dynamic_mesh(&vertices, &indices, pictures[part.picture].clone());
            scene.statics.push(if part.surface == Surface::Translucent { mesh.blended(3) } else { mesh });
        }
        let sizes = parts.iter().map(|p| p.shown.len() * 3).collect();
        Ok((scene, Box::new(Stage { pen: Arc::new(pen), parts, sizes }), format!("Garouden · {}", arena.about().0)))
    }
    fn music(&self, dir: &Path, id: &str) -> Option<native::Song> {
        let index = index(dir).ok()?;
        let song = format!("music/m{:02}_", arena(&index, id)?.about().1);
        Some(native::Song { file: index.music.iter().find(|m| m.starts_with(&song))?.clone(), gain: 0.5, loop_at: 0. })
    }
    fn portrait(&self, dir: &Path, name: &str, costume: usize) -> Option<image::RgbaImage> {
        let index = index(dir).ok()?;
        let fighter = index.fighters.iter().find(|f| norm(f.name()) == name)?;
        png(dir, index.portrait(fighter, costume.checked_sub(1)?)?).ok()
    }
    fn arena_card(&self, dir: &Path, id: &str) -> Option<image::RgbaImage> {
        let index = index(dir).ok()?;
        let photo = format!("_ss_ring{:02}.png", arena(&index, id)?.number());
        png(dir, index.pictures.iter().find(|p| p.ends_with(&photo))?).ok()
    }
}

struct Body {
    jaw: Jaw,
    /// The first casts the shadow of all.
    skins: Vec<SkinnedModel>,
    /// Of each of [`BLOWS`].
    blows: Vec<Vec<Emitter>>,
    pictures: HashMap<String, Arc<Texture>>,
}

/// An impact is told of for so many ticks.
const TOLD: f32 = 16.;

/// The pictures of an effect in its place, towards the eye: a sheet for each of `pictures` (which covers and lights).
pub fn cards<'a>(specks: &[Speck], at: Vec3, [right, up]: [Vec3; 2], fade: f32, picture: impl Fn(&str) -> Option<&'a Arc<Texture>>, sheets: &mut Vec<Sheet>) {
    // (in their order: what covers and what lights go over each other)
    for same in specks.chunk_by(|a, b| (a.texture, a.light) == (b.texture, b.light)) {
        let Some(texture) = picture(same[0].texture) else { continue };
        let points = same.iter().flat_map(|s| {
            let (sin, cos) = s.turn.sin_cos();
            let color = (s.color.powf(2.2) * if s.light { fade } else { 1. }).extend(if s.light { 1. } else { fade });
            [(-1., 1.), (1., 1.), (1., -1.), (-1., 1.), (1., -1.), (-1., -1.)].map(|(x, y)| {
                let pos = at + s.at + (right * (x * cos - y * sin) + up * (x * sin + y * cos)) * s.wide / 2.;
                let uv = [0.5 + x / 2., (s.frame[0] + 0.5 - y / 2.) / s.frame[1]];
                StaticVertex { pos: pos.into(), uv, color: color.into(), cell: [0.; 4], normal: [0.; 4] }
            })
        });
        let points = points.collect();
        sheets.push(if same[0].light { (texture.clone(), vec![], points, vec![]) } else { (texture.clone(), points, vec![], vec![]) });
    }
}
/// A number that another place changes.
pub fn seed(at: Vec3) -> u32 {
    at.to_array().iter().fold(0, |n, c| (n ^ c.to_bits()).wrapping_mul(0x0100_0193))
}

fn skins(r: &Renderer, parts: &[Part], pictures: &[Arc<Texture>]) -> Result<Vec<SkinnedModel>> {
    let skin = parts.first().context("empty Garouden fighter")?.skin;
    ensure!(parts.iter().all(|p| p.skin == skin && p.joints.len() == p.points.len()), "a Garouden fighter on two skeletons");
    let more = Some([(Vec3::new(0.24, 0.27, 0.36), Vec3::new(-0.6, 0.4, -0.66)), (Vec3::ZERO, Vec3::Y)]);
    let light = gpu::StageLight { ambient: Vec3::new(0.66, 0.66, 0.7), key: Vec3::new(0.55, 0.51, 0.46), toward: LIGHT, more, fill: Vec3::splat(0.1), material: Vec3::ONE, pulse: None };
    let (mut skins, mut points, mut faces) = (vec![], vec![], vec![]);
    for p in parts {
        let corner = |(v, on): (&kumite_sdk::scene::Vertex, &[(usize, f32); 4])| {
            let [x, y, z, _] = v.normal;
            let normal = [x, y, z].map(|n| n / UNIT);
            SkinVertex { pos: v.pos, normal, uv: v.uv, joints: on.map(|j| j.0 as u16), weights: on.map(|j| j.1), look: [0., 5., 1., 0.] }
        };
        let vertices: Vec<_> = p.points.iter().zip(&p.joints).map(corner).collect();
        let indices = p.shown.as_flattened();
        let solid = if p.soft { 0 } else { indices.len() };
        let model = r.skinned(&vertices, indices, solid, [solid; 2], pictures[p.picture].clone());
        r.set_model_light(&model, Some(light));
        skins.push(model);
        faces.extend(indices.iter().map(|i| i + points.len() as u32));
        points.extend(vertices);
    }
    r.set_shadow(&mut skins[0], &points, &faces);
    // Hair seen through goes over the head it is on.
    let (mut solid, soft): (Vec<_>, Vec<_>) = skins.into_iter().zip(parts).enumerate().partition(|(i, (_, p))| *i == 0 || !p.soft);
    solid.extend(soft);
    Ok(solid.into_iter().map(|(_, (m, _))| m).collect())
}

impl Drawn for Body {
    fn speak(&mut self, open: f32) {
        self.jaw.open = open;
    }
    fn draw<'a>(&'a self, r: &Renderer, guest: &dyn Native, foreign: Option<&[Mat4]>, grow: Mat4, out: &mut Vec<&'a SkinnedModel>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        let mut pose = foreign.map_or_else(|| guest.matrices(), <[_]>::to_vec);
        self.jaw.turn(&mut pose);
        let bones: Vec<_> = pose.iter().zip(guest.inverse_bind()).map(|(m, rest)| grow * *m * *rest).collect();
        for skin in &self.skins {
            r.update_bones(skin, &bones);
            out.push(skin);
        }
    }
    /// What the last blow gave off.
    fn sheets(&self, guest: &dyn Native, eye: Vec3, target: Vec3, sheets: &mut Vec<Sheet>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        let Some(hit) = guest.impact() else { return };
        let ahead = (target - eye).normalize_or(Vec3::NEG_Z);
        let right = ahead.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = right.cross(ahead);
        let (at, age) = (Vec3::new(hit.at.x, guest.floor() + hit.height, hit.at.y), hit.age as f32);
        let blow = &self.blows[usize::from(hit.blocked) * 2 + usize::from(hit.heavy)];
        // shortcut: what lives longer (the sweat of a guard) goes out with the impact, until the guest tells of it longer
        let fade = ((TOLD - age) / 4.).clamp(0., 1.);
        cards(&effects::specks(blow, age, seed(at)), at - ahead * 0.35, [right, up], fade, |name| self.pictures.get(name), sheets);
    }
}

/// The corners of what is shown of it, filled up to `count`: a mesh keeps its size. A round starts at `middle`.
fn vertices(part: &Part, middle: Vec2, count: usize) -> Vec<StaticVertex> {
    let none = StaticVertex { pos: [0.; 3], uv: [0.; 2], color: [0.; 4], cell: [0.; 4], normal: [0.; 4] };
    let place = |i: u32| Vec3::from(part.posed[i as usize].pos) - Vec3::new(middle.x, 0., middle.y);
    let mut all = Vec::with_capacity(count);
    for face in &part.shown {
        let [a, b, c] = face.map(place);
        // (a floor may have a picture with holes too, and takes the shadows)
        let upright = (b - a).cross(c - a).normalize_or_zero().y.abs() < 0.5;
        let cell = if part.holes && upright { native::HOLES } else { none.cell };
        for (i, pos) in face.iter().zip([a, b, c]) {
            let v = &part.posed[*i as usize];
            all.push(StaticVertex { pos: pos.into(), uv: v.uv, color: v.color, cell, ..none });
        }
    }
    all.resize(count, none);
    all
}

struct Pen {
    middle: Vec2,
    walls: Vec<Vec<[f32; 2]>>,
}
impl native::Pen for Pen {
    fn hold(&self, at: Vec3) -> Vec3 {
        // (off one wall may be into the next, in a corner)
        let p = (0..4).fold(at.xz() + self.middle, |p, _| keep(&self.walls, p)) - self.middle;
        Vec3::new(p.x, at.y, p.y)
    }
}

struct Stage {
    pen: Arc<Pen>,
    parts: Vec<Part>,
    sizes: Vec<usize>,
}
impl native::Stage for Stage {
    fn pen(&self) -> Arc<dyn native::Pen> {
        self.pen.clone()
    }
    fn show(&mut self, r: &Renderer, scene: &mut Scene, look: &native::Look) {
        let middle = Vec3::new(self.pen.middle.x, 0., self.pen.middle.y);
        let side = (look.eye - look.target).with_y(0.).normalize_or(Vec3::Z);
        let aside = side.cross(Vec3::Y) * 0.3;
        let on = |p: Vec3| [0.5, 1.1, 1.7].map(|y| p.with_y(y) + middle);
        let around = look.fighters.iter().flat_map(|p| [*p - aside, *p, *p + aside]);
        let places: Vec<_> = std::iter::once(look.about).chain(around).flat_map(on).collect();
        let front = look.fighters.iter().map(|p| (*p + middle).dot(side)).fold(f32::MIN, f32::max) + 0.3;
        for ((part, size), mesh) in self.parts.iter_mut().zip(&self.sizes).zip(&mut scene.statics) {
            if part.cut(look.eye + middle, side, front, &places) {
                r.update_mesh(mesh, &vertices(part, self.pen.middle, *size));
            }
        }
    }
}
