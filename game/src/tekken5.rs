//! Tekken 5's fighters and arenas as Cross-fight draws them: a body in many pictures, and arenas where what stands
//! before the fighters goes as the camera backs through a wall.
use crate::{
    beast_arena::Sheet,
    native::{self, Drawn, Native},
    norm, soul,
};
use anyhow::{Context, Result};
use glam::{Mat4, Vec2, Vec3, Vec3Swizzles};
use kumite_sdk::{
    gpu::{self, Renderer, SkinVertex, SkinnedModel, StaticMesh, StaticVertex, Texture},
    scene::{Filter, Scene as View, Surface, Vertex},
};
use std::{cell::RefCell, collections::BTreeMap, path::Path, sync::Arc};
use tekken5_pak::{
    fight::guest::{Air, Guest, Hair, Look, Ring},
    view::{burst, fire, Model, Part, Picture, Wear},
    Catalog,
};
use tekken_pak::Scene;

/// Where its light comes from.
const LIGHT: Vec3 = Vec3::new(0.36, 0.84, 0.4);
/// The models are in millimetres, and a normal shrinks with them.
const UNIT: f32 = 0.001;
/// The wilderness under the moon, whose light falls on the fighters too, and the arena with long side walls.
const MOON: usize = 5;
const COVE: usize = 6;

fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    kumite_fs::read(&dir.join(name)).with_context(|| name.to_owned())
}
fn catalog(dir: &Path) -> Result<Catalog> {
    Catalog::parse(&read(dir, "manifest.json")?)
}
fn png(dir: &Path, name: &str) -> Result<image::RgbaImage> {
    Ok(image::load_from_memory_with_format(&read(dir, name)?, image::ImageFormat::Png)?.into_rgba8())
}
/// `id` counts from 1.
fn number(id: &str) -> Option<usize> {
    id.parse::<usize>().ok()?.checked_sub(1)
}

pub struct Pack;

impl native::Pack for Pack {
    fn mark(&self) -> &'static str {
        "manifest.json"
    }
    fn roster(&self, dir: &Path) -> Result<(Vec<(String, usize)>, Vec<String>)> {
        let c = catalog(dir)?;
        let people = c.people().map(|(name, costumes)| (name.into(), costumes)).collect();
        let arenas = c.arenas().map(|a| a.0.into()).collect();
        Ok((people, arenas))
    }
    fn player(&self, r: &Renderer, dir: &Path, choice: &str) -> Result<(Box<dyn Native>, Box<dyn Drawn>, String)> {
        let (name, outfit) = choice.split_once(':').unwrap_or((choice, "1"));
        let c = catalog(dir)?;
        let (who, shown) = c.people().enumerate().find(|(_, p)| norm(p.0) == norm(name)).context("unknown Tekken 5 fighter")?;
        let costume = number(outfit).context("costumes begin at 1")?;
        let (guest, look) = Guest::load(&c, &|name| read(dir, name), who, costume)?;
        let sparks = |n| png(dir, &format!("t5/textures/0017_{n:02}.png")).map(|p| r.texture_smooth(p.width(), p.height(), &p));
        let smooth = |p: image::RgbaImage| r.texture_smooth(p.width(), p.height(), &p);
        let fire = guest.breathes_fire().then(|| fire(&|name| read(dir, name)).map(smooth)).transpose()?;
        let effects = guest.effect_sheets().into_iter().map(|(n, file, times)| Ok((n, smooth(lit(png(dir, file)?, times))))).collect::<Result<_>>()?;
        let body = Body { fire, effects, air: RefCell::default(), skins: skins(r, &look), sparks: (0..33).map(sparks).collect::<Result<_>>()?, hair: RefCell::default() };
        Ok((Box::new(guest), Box::new(body), shown.0.into()))
    }
    fn arena(&self, r: &Renderer, dir: &Path, id: &str) -> Result<(Scene, Box<dyn native::Stage>, String)> {
        let c = catalog(dir)?;
        let id = number(id).context("arenas begin at 1")?;
        let (name, _) = c.arenas().nth(id).context("unknown Tekken 5 arena")?;
        let mut scene = Scene::empty(r, dir, Some(lights(id)), Some(gpu::Shadow { toward: LIGHT, floor: 0., colour: Vec3::ZERO, alpha: Some(0.55), around: None }));
        let (ring, mut model) = c.arena(&|name| read(dir, name), id)?;
        let pen = Arc::new(Pen(ring));
        let mut pictures = BTreeMap::new();
        for mut p in std::mem::take(&mut model.pictures) {
            let holes = cut_out(&p);
            pictures.insert((p.index, false), (upload(r, &p), holes));
            // (light added to the picture knows no alpha: it is dimmed beforehand)
            if model.parts.iter().any(|part| part.image == p.index && part.surface == Surface::Additive) {
                for c in p.rgba.as_chunks_mut::<4>().0 {
                    *c = [c[0], c[1], c[2], 255].map(|v| (u16::from(v) * u16::from(c[3]) / 255) as u8);
                }
                pictures.insert((p.index, true), (upload(r, &p), holes));
            }
        }
        if id == MOON {
            // (its ground is drawn nearly a metre below the feet, where the shadows would lie apart from them)
            let [a, b] = [-30., 30.];
            scene.statics.push(soul::ground(r, &[[a, a], [a, b], [b, b], [a, a], [b, b], [b, a]].map(|[x, z]| Vec3::new(x, 0., z))));
        }
        let stage = Stage::new(r, &mut scene, pen, model, &pictures, id)?;
        Ok((scene, Box::new(stage), format!("Tekken 5 · {name}")))
    }
    fn music(&self, dir: &Path, id: &str) -> Option<native::Song> {
        let c = catalog(dir).ok()?;
        let (file, loop_at) = c.arenas().nth(number(id)?).and_then(|_| c.song(number(id)?))?;
        Some(native::Song { file: file.into(), gain: 0.45, loop_at })
    }
    fn portrait(&self, dir: &Path, name: &str, costume: usize) -> Option<image::RgbaImage> {
        let c = catalog(dir).ok()?;
        let who = c.people().position(|p| norm(p.0) == name)?;
        png(dir, c.portrait(who, costume.checked_sub(1)?)?).ok()
    }
    fn arena_card(&self, _: &Path, _: &str) -> Option<image::RgbaImage> {
        // (the game shows the arena itself)
        None
    }
}

fn upload(r: &Renderer, p: &Picture) -> Arc<Texture> {
    let [w, h] = p.size;
    match p.filter {
        Filter::Sharp => r.texture_tiled(w, h, &p.rgba),
        Filter::Gloss => r.texture_gloss(w, h, &p.rgba),
        Filter::Smooth => r.texture_smooth_tiled(w, h, &p.rgba),
    }
}
/// A picture whose light is added knows no alpha: it is dimmed by it beforehand.
fn lit(mut p: image::RgbaImage, times: u8) -> image::RgbaImage {
    for c in p.pixels_mut().filter(|_| times > 0) {
        let [r, g, b, a] = c.0.map(u32::from);
        c.0 = [r, g, b, 255].map(|v| (v * a * u32::from(times) / 255).min(255) as u8);
    }
    p
}
fn cut_out(p: &Picture) -> bool {
    p.rgba.as_chunks::<4>().0.iter().any(|c| c[3] < 100)
}
/// An arena's light on the fighters.
fn lights(arena: usize) -> gpu::StageLight {
    let [ambient, key, rim, side] =
        if arena == MOON { [[0.6, 0.69, 0.99], [0.29, 0.55, 0.94], [0.26, 0.43, 0.78], [0.22, 0.22, 0.45]] } else { [[0.66, 0.64, 0.66], [0.54, 0.49, 0.44], [0.23, 0.29, 0.38], [0.; 3]] };
    let more = Some([(rim.into(), Vec3::new(-0.4, 0.44, -0.8)), (side.into(), Vec3::new(-0.98, 0.18, 0.))]);
    gpu::StageLight { ambient: ambient.into(), key: key.into(), toward: LIGHT, more, fill: Vec3::ZERO, material: Vec3::ONE, pulse: None }
}

struct Body {
    /// The first casts the shadow of all.
    skins: Vec<SkinnedModel>,
    sparks: Vec<Arc<Texture>>,
    /// Jinpachi's fire, and the pictures of what moves and blows show.
    fire: Option<Arc<Texture>>,
    effects: BTreeMap<u32, Arc<Texture>>,
    air: RefCell<Air>,
    /// What hangs from a pose of another game.
    hair: RefCell<Option<Hair>>,
}

/// One model for each picture.
fn skins(r: &Renderer, look: &Look) -> Vec<SkinnedModel> {
    let mut by_picture: BTreeMap<usize, (Vec<SkinVertex>, Vec<u32>)> = BTreeMap::new();
    for s in &look.skins {
        let (points, faces) = by_picture.entry(s.image).or_default();
        let first = points.len() as u32;
        faces.extend(s.indices.iter().map(|i| i + first));
        points.extend(s.vertices.iter().zip(&s.joints).map(|(v, (joints, weights))| {
            let [x, y, z, _] = v.normal;
            SkinVertex { pos: v.pos, normal: [x, y, z].map(|n| n / UNIT), uv: v.uv, joints: joints.map(|j| j as u16), weights: *weights, look: [0., 5., 1., 0.] }
        }));
    }
    let (mut skins, mut points, mut faces) = (vec![], vec![], vec![]);
    for picture in &look.pictures {
        let Some((vertices, indices)) = by_picture.remove(&picture.index) else { continue };
        let n = indices.len();
        let model = r.skinned(&vertices, &indices, n, [n; 2], upload(r, picture));
        r.set_model_light(&model, Some(lights(0)));
        skins.push(model);
        faces.extend(indices.iter().map(|i| i + points.len() as u32));
        points.extend(vertices);
    }
    if let Some(first) = skins.first_mut() {
        r.set_shadow(first, &points, &faces);
    }
    skins
}

impl Drawn for Body {
    fn draw<'a>(&'a self, r: &Renderer, guest: &dyn Native, foreign: Option<&[Mat4]>, grow: Mat4, out: &mut Vec<&'a SkinnedModel>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        let mut pose = foreign.map_or_else(|| guest.matrices(), <[_]>::to_vec);
        let hair = &mut *self.hair.borrow_mut();
        if foreign.is_none() {
            *hair = None;
        } else if let Err(e) = guest.drape(hair, &mut pose) {
            log::warn!("hair: {e:#}");
        }
        let bones: Vec<_> = pose.iter().zip(guest.inverse_bind()).map(|(m, rest)| grow * *m * *rest).collect();
        for skin in &self.skins {
            r.update_bones(skin, &bones);
            out.push(skin);
        }
    }
    /// What flies out of them, and the spray of the last blow.
    fn sheets(&self, guest: &dyn Native, eye: Vec3, target: Vec3, sheets: &mut Vec<Sheet>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        if let Some((_, vertices)) = guest.flight(eye, target)
            && let Some(picture) = &self.fire
        {
            sheets.push((picture.clone(), vec![], vertices.iter().map(still).collect(), vec![]));
        }
        for (n, added, vertices) in guest.effects(&mut self.air.borrow_mut(), eye, target) {
            let Some(picture) = self.effects.get(&n) else { continue };
            let linear = |v: &Vertex| StaticVertex { color: [0, 1, 2, 3].map(|k| if k < 3 || added { v.color[k].powf(2.2) } else { v.color[k] }), ..still(v) };
            let list = vertices.iter().map(linear).collect();
            let (blended, lit) = if added { (vec![], list) } else { (list, vec![]) };
            sheets.push((picture.clone(), blended, lit, vec![]));
        }
        let Some(hit) = guest.impact() else { return };
        let (picture, vertices) = burst(eye, target, hit, false);
        let up = Vec3::Y * guest.floor();
        let corner = |v: &Vertex| StaticVertex { pos: (Vec3::from(v.pos) + up).into(), ..still(v) };
        sheets.push((self.sparks[picture as usize].clone(), vec![], vertices.iter().map(corner).collect(), vec![]));
    }
}

fn still(v: &Vertex) -> StaticVertex {
    StaticVertex { pos: v.pos, uv: v.uv, color: v.color, cell: [0.; 4], normal: [0.; 4] }
}

struct Pen(Ring);
impl Pen {
    /// From the match, whose rounds start along +X, to the arena, and back.
    fn to(&self, at: Vec2) -> Vec2 {
        self.0.ahead.rotate(at)
    }
    fn from(&self, at: Vec2) -> Vec2 {
        Vec2::new(self.0.ahead.x, -self.0.ahead.y).rotate(at)
    }
}
impl native::Pen for Pen {
    fn hold(&self, at: Vec3) -> Vec3 {
        let p = self.from(self.0.keep(self.to(at.xz())));
        Vec3::new(p.x, at.y, p.y)
    }
}

struct Stage {
    pen: Arc<Pen>,
    model: Model,
    /// The mesh in the scene of each part that moves or can be left out, whether it has holes and whether it is seen.
    parts: Vec<Option<(usize, bool, bool)>>,
    id: usize,
}
impl Stage {
    fn new(r: &Renderer, scene: &mut Scene, pen: Arc<Pen>, model: Model, pictures: &BTreeMap<(usize, bool), (Arc<Texture>, bool)>, id: usize) -> Result<Self> {
        let look = |mesh: StaticMesh, surface| match surface {
            Surface::Additive => mesh.blended(1),
            Surface::Translucent => mesh.blended(3),
            _ => mesh,
        };
        let mut this = Self { pen, model, parts: vec![], id };
        // What never changes goes in one mesh for each picture and way to draw it.
        let mut whole: Vec<(usize, Surface, Vec<StaticVertex>, Vec<u32>)> = vec![];
        for part in &this.model.parts {
            let (picture, holes) = pictures.get(&(part.image, part.surface == Surface::Additive)).context("no picture")?;
            let holes = *holes || part.surface != Surface::Scenery;
            let vertices = this.vertices(part, holes);
            if part.changes() {
                this.parts.push(Some((scene.statics.len(), holes, true)));
                scene.statics.push(look(r.dynamic_mesh(&vertices, &part.indices, picture.clone()), part.surface));
                continue;
            }
            this.parts.push(None);
            let at = whole.iter().position(|w| w.0 == part.image && w.1 == part.surface).unwrap_or_else(|| {
                whole.push((part.image, part.surface, vec![], vec![]));
                whole.len() - 1
            });
            let (_, _, points, faces) = &mut whole[at];
            faces.extend(part.indices.iter().map(|i| i + points.len() as u32));
            points.extend(vertices);
        }
        for (image, surface, points, faces) in whole {
            scene.statics.push(look(r.static_mesh(&points, &faces, pictures[&(image, surface == Surface::Additive)].0.clone()), surface));
        }
        Ok(this)
    }
    fn vertices(&self, part: &Part, holes: bool) -> Vec<StaticVertex> {
        let mut all: Vec<_> = part.vertices.iter().map(still).collect();
        // (its colours are of the picture as displayed, and under the moon what is solid is blue)
        let tint = if self.id == MOON && part.surface == Surface::Scenery { Vec3::new(0.485, 0.604, 1.) } else { Vec3::ONE };
        for v in &mut all {
            let shown = if part.surface == Surface::Additive { v.color[3] } else { 1. };
            for (c, tint) in v.color.iter_mut().zip(tint.to_array()) {
                *c = (*c * tint * shown).powf(2.2);
            }
            let at = self.pen.from(Vec2::new(v.pos[0], v.pos[2]));
            (v.pos[0], v.pos[2]) = (at.x, at.y);
        }
        if self.id == MOON {
            all.iter_mut().for_each(|v| v.cell = native::HOLES);
        } else if holes {
            // (a floor may have a picture with holes too, and takes the shadows)
            for f in part.indices.as_chunks::<3>().0 {
                let [a, b, c] = f.map(|i| Vec3::from(all[i as usize].pos));
                if (b - a).cross(c - a).normalize_or_zero().y.abs() < 0.5 {
                    f.iter().for_each(|i| all[*i as usize].cell = native::HOLES);
                }
            }
        }
        all
    }
}
impl native::Stage for Stage {
    fn pen(&self) -> Arc<dyn native::Pen> {
        self.pen.clone()
    }
    fn light(&self) -> Option<gpu::StageLight> {
        Some(lights(self.id))
    }
    fn haze(&self) -> Option<[u8; 4]> {
        (self.id == MOON).then_some([53, 65, 106, 43])
    }
    fn show(&mut self, r: &Renderer, scene: &mut Scene, look: &native::Look) {
        let (eye, mid) = (self.pen.to(look.eye.xz()), self.pen.to(look.about.xz()));
        let front = self.pen.0.front(eye, mid, self.id == COVE);
        let seen_from = View { tick: look.tick, ..View::new([eye.x, look.eye.y, eye.y], [mid.x, look.target.y, mid.y], 1.) };
        self.model.half = look.fighters.iter().map(|p| self.pen.to(p.xz()).distance(mid)).fold(1., f32::max);
        // (what the converter made was read whole already: a part that cannot move stays)
        let Ok(shown) = self.model.scenery(&seen_from, Some(front), Wear::default()) else { return };
        let mut seen = vec![false; self.parts.len()];
        shown.into_iter().for_each(|n| seen[n] = true);
        for (n, on) in seen.into_iter().enumerate() {
            let Some((mesh, holes, was)) = self.parts[n] else { continue };
            let part = &self.model.parts[n];
            if on && (part.moved || !was) {
                r.update_mesh(&mut scene.statics[mesh], &self.vertices(part, holes));
            }
            if on != was {
                if !on {
                    native::gone(r, &mut scene.statics[mesh], part.vertices.len());
                }
                self.parts[n] = Some((mesh, holes, on));
            }
        }
    }
}
