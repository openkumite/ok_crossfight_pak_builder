//! Dead or Alive 3's fighters and arenas as Cross-fight draws them: clothes and hair that swing, silk and metal that mirror
//! what is around, and arenas with walls, slopes and polished floors.
use crate::{
    beast_arena::Sheet,
    cage,
    kofmi2::{flat, over},
    native::{self, Drawn, Native},
    norm, Camera,
};
use anyhow::{Context, Result};
use doa3_pak::{
    fight::guest::{self, Guest, Plunge},
    fight::Puff,
    ground::{Ground, PANEL},
    view::{self, Model, Part, Sight},
    Arena, Catalog,
};
use glam::{Mat4, Quat, Vec2, Vec3, Vec3Swizzles, Vec4};
use kumite_sdk::{
    gpu::{self, Renderer, SkinVertex, SkinnedModel, StageLight, StaticVertex, Texture},
    scene::{self, Light, Surface},
};
use std::{
    cell::{Cell, RefCell},
    path::Path,
    sync::{Arc, Weak},
};
use tekken_pak::Scene;

/// The light a fighter brings: its ambient, and towards each light and its color.
const AMBIENT: [f32; 3] = [0.62, 0.61, 0.64];
const LIGHTS: [Light; 3] =
    [Light { toward: [0.36, 0.84, 0.4], color: [0.56, 0.52, 0.47] }, Light { toward: [-0.4, 0.44, -0.8], color: [0.22, 0.27, 0.36] }, Light { toward: [0., 1., 0.], color: [0.; 3] }];
/// How much of it a surface gets, as in their own game.
fn lit(normal: Vec3) -> Vec3 {
    let sum = LIGHTS.iter().fold(Vec3::from(AMBIENT), |sum, l| sum + Vec3::from(l.color) * normal.dot(Vec3::from(l.toward).normalize_or_zero()).max(0.));
    sum.min(Vec3::splat(1.15))
}
/// Behind an arena, where it has no fog.
const FAR: [u8; 3] = [14, 16, 26];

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
fn arena<'a>(c: &'a Catalog, id: &str) -> Option<&'a Arena> {
    c.arenas.get(id.parse::<usize>().ok()?.checked_sub(1)?)
}
fn find(c: &Catalog, name: &str) -> Option<usize> {
    c.fighters.iter().position(|f| norm(&f.name) == norm(name))
}
/// A part of one of the disc's sheets.
fn cut(dir: &Path, (file, [x, y, w, h]): (&str, [u32; 4])) -> Option<image::RgbaImage> {
    Some(image::imageops::crop_imm(&png(dir, file).ok()?, x, y, w, h).to_image())
}
fn stage_light(ambient: [f32; 3], lights: &[Light; 3], turn: Mat4) -> StageLight {
    let [key, more @ ..] = lights.map(|l| (Vec3::from(l.color), turn.transform_vector3(l.toward.into()).normalize_or(Vec3::Y)));
    StageLight { ambient: ambient.into(), key: key.0, toward: key.1, more: Some(more), fill: Vec3::ZERO, material: Vec3::ONE, pulse: None }
}
/// (this game's colors are of the picture as displayed)
fn linear([r, g, b, a]: [f32; 4]) -> [f32; 4] {
    let [r, g, b] = [r, g, b].map(|c| c.max(0.).powf(2.2));
    [r, g, b, a]
}

pub struct Pack;

impl native::Pack for Pack {
    fn mark(&self) -> &'static str {
        "manifest.json"
    }
    fn roster(&self, dir: &Path) -> Result<(Vec<(String, usize)>, Vec<String>)> {
        let c = catalog(dir)?;
        let people = c.fighters.iter().map(|f| (f.name.clone(), f.costumes.len()));
        Ok((people.collect(), c.arenas.iter().map(|a| a.name.clone()).collect()))
    }
    fn player(&self, r: &Renderer, dir: &Path, choice: &str) -> Result<(Box<dyn Native>, Box<dyn Drawn>, String)> {
        let (name, outfit) = choice.split_once(':').unwrap_or((choice, "1"));
        let c = catalog(dir)?;
        let id = find(&c, name).context("unknown Dead or Alive 3 fighter")?;
        let costume = outfit.parse::<usize>()?.checked_sub(1).context("costumes begin at 1")?;
        let fighter = &c.fighters[id];
        let (shown, file) = (fighter.name.clone(), fighter.costumes.get(costume).context("no such costume")?);
        let effects = effects_of(r, dir, &c)?;
        let body = Body::new(r, Model::read(file, &read(dir, file)?, true, None)?, effects);
        let guest = Guest::load(c, id, &|file: &str| read(dir, file))?;
        Ok((Box::new(guest), Box::new(body), shown))
    }
    fn arena(&self, r: &Renderer, dir: &Path, id: &str) -> Result<(Scene, Box<dyn native::Stage>, String)> {
        let c = catalog(dir)?;
        let arena = arena(&c, id).context("unknown Dead or Alive 3 arena")?;
        let (scene, stage) = Stage::load(r, dir, arena, 0)?;
        Ok((scene, Box::new(Tower { effects: effects_of(r, dir, &c)?, floors: vec![(stage, None)], now: 0 }), format!("Dead or Alive 3 · {}", arena.name)))
    }
    fn music(&self, dir: &Path, id: &str) -> Option<native::Song> {
        let c = catalog(dir).ok()?;
        // (the disc has a song for each fighter: here they are for the stages in their order, the last for the rest)
        let name = format!("{:03}", c.stage(arena(&c, id)?).unwrap_or(15));
        let song = c.music.iter().find(|s| s.name == name)?;
        Some(native::Song { file: song.file.clone(), gain: 0.4, loop_at: song.repeat.map_or(0., |r| r[0]) })
    }
    fn portrait(&self, dir: &Path, name: &str, _: usize) -> Option<image::RgbaImage> {
        let c = catalog(dir).ok()?;
        let id = find(&c, name)?;
        // (one has only a question mark on the disc)
        let made = || {
            let face = view::face(&read(dir, c.fighters[id].costumes.first()?).ok()?).ok()?;
            image::RgbaImage::from_raw(view::FACE[0] as u32, view::FACE[1] as u32, face)
        };
        c.face(id).map_or_else(made, |at| cut(dir, at))
    }
    fn arena_card(&self, dir: &Path, id: &str) -> Option<image::RgbaImage> {
        let c = catalog(dir).ok()?;
        cut(dir, c.card(arena(&c, id)?)?)
    }
}

/// Posed here as the game itself does: some clothes have more bones than the engine takes for a model.
struct Body {
    now: RefCell<Pose>,
    /// With the part each is of. The first casts the shadow of all.
    skins: Vec<(usize, SkinnedModel)>,
    pictures: Vec<Arc<Texture>>,
    effects: Arc<Texture>,
}
struct Pose {
    model: Model,
    /// The fighter's bones, how many times they have changed, and where that puts all others.
    bones: Vec<Mat4>,
    ticks: u32,
    nodes: Vec<Mat4>,
}

/// The mesh of a part where it is now, for a model of one bone that never moves.
fn posed(part: &Part) -> impl Iterator<Item = SkinVertex> + '_ {
    part.vertices.iter().map(|v| {
        let [x, y, z, _] = v.normal;
        SkinVertex { pos: v.pos, normal: [x, y, z], uv: v.uv, joints: [0; 4], weights: [1., 0., 0., 0.], look: [0., 5., 1., 0.] }
    })
}

impl Body {
    fn new(r: &Renderer, model: Model, effects: Arc<Texture>) -> Self {
        let pictures = model.pictures.iter().map(|([w, h], rgba)| r.texture_smooth_tiled(*w, *h, rgba)).collect();
        let light = stage_light(AMBIENT, &LIGHTS, Mat4::IDENTITY);
        let (mut skins, mut all, mut faces) = (vec![], vec![], vec![]);
        for (n, p) in model.parts.iter().enumerate().filter(|p| p.1.over.is_empty()) {
            let ([w, h], mut rgba) = model.pictures[p.texture as usize].clone();
            // (what mirrors has its picture over it, and is even below)
            if p.mirrors {
                let sum = rgba.as_chunks::<4>().0.iter().fold([0u64; 3], |sum, c| [0, 1, 2].map(|k| sum[k] + u64::from(c[k])));
                let [r, g, b] = sum.map(|c| (c / u64::from(w * h).max(1)) as u8);
                rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|c| *c = [r, g, b, 255]);
            }
            // (a part has one color, which its picture takes)
            let tint = p.vertices.first().map_or([1.; 4], |v| v.color);
            for c in rgba.as_chunks_mut::<4>().0 {
                (0..3).for_each(|k| c[k] = (f32::from(c[k]) * tint[k]).min(255.) as u8);
            }
            let points: Vec<_> = posed(p).collect();
            let skin = r.skinned(&points, &p.indices, p.indices.len(), [p.indices.len(); 2], r.texture_smooth_tiled(w, h, &rgba));
            r.update_bones(&skin, &[Mat4::IDENTITY]);
            r.set_model_light(&skin, Some(light));
            skins.push((n, skin));
            faces.extend(p.indices.iter().map(|i| i + all.len() as u32));
            all.extend(points);
        }
        if let Some((_, first)) = skins.first_mut() {
            r.set_shadow(first, &all, &faces);
        }
        Self { now: RefCell::new(Pose { model, bones: vec![], ticks: 0, nodes: vec![] }), skins, pictures, effects }
    }
}

impl Drawn for Body {
    fn draw<'a>(&'a self, r: &Renderer, guest: &dyn Native, foreign: Option<&[Mat4]>, grow: Mat4, out: &mut Vec<&'a SkinnedModel>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        let Pose { model, bones, ticks, nodes } = &mut *self.now.borrow_mut();
        model.express(guest.mood());
        let pose = foreign.map_or_else(|| guest.matrices(), <[_]>::to_vec);
        // (clothes go on with the fight, however often it is drawn)
        if *bones != pose {
            (*bones, *ticks) = (pose, ticks.wrapping_add(1));
            *nodes = model.stand(bones, *ticks, guest.floor());
            nodes.iter_mut().for_each(|m| *m = grow * *m);
        }
        let palettes = model.palettes(nodes);
        // (from where it is seen matters to what mirrors only: `sheets`)
        let sight = Sight::new(Vec3::Z, Vec3::ZERO, None);
        let mut all = vec![];
        for (n, skin) in &self.skins {
            let part = &mut model.parts[*n];
            if part.pose(&model.data, nodes, &palettes, &model.faint, 0., &sight).is_err() {
                continue;
            }
            let first = all.len();
            all.extend(posed(part));
            r.update_vertices(skin, 0, &all[first..]);
            out.push(skin);
        }
        if let Some((_, first)) = self.skins.first() {
            r.update_shadow_vertices(first, 0, &all);
        }
    }
    fn sheets(&self, guest: &dyn Native, eye: Vec3, target: Vec3, sheets: &mut Vec<Sheet>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        let Pose { model, nodes, .. } = &mut *self.now.borrow_mut();
        if nodes.is_empty() {
            return;
        }
        // shortcut: silk and metal are lit as they are at home, until `sheets` is told the arena's light
        let sight = Sight::new(eye, target, Some((AMBIENT.into(), LIGHTS)));
        let palettes = model.palettes(nodes);
        for part in model.parts.iter_mut().filter(|p| p.mirrors) {
            if part.pose(&model.data, nodes, &palettes, &model.faint, 0., &sight).is_err() {
                continue;
            }
            let point = |&i: &u32| {
                let v = &part.vertices[i as usize];
                let (mut pos, mut color) = (Vec3::from(v.pos), Vec4::from(v.color));
                // (a part by itself has neither its light nor its place before what is below yet)
                if part.over.is_empty() {
                    color = (color.truncate() * lit(Vec3::from_slice(&v.normal))).extend(1.);
                    pos += (eye - pos).normalize_or_zero() * 0.003;
                }
                StaticVertex { pos: pos.into(), uv: v.uv, color: linear(color.into()), cell: [0.; 4], normal: [0.; 4] }
            };
            sheets.push((self.pictures[part.texture as usize].clone(), part.indices.iter().map(point).collect(), vec![], vec![]));
        }
        effects(&self.effects, eye, target, guest.puffs(), sheets);
    }
}
/// Dust, flashes and bursts.
fn effects(picture: &Arc<Texture>, eye: Vec3, target: Vec3, puffs: &[Puff], sheets: &mut Vec<Sheet>) {
    let lit = (Vec3::from(AMBIENT) + Vec3::from(LIGHTS[0].color) * 0.6).min(Vec3::ONE);
    let (dust, flashes, _) = view::cards(eye, target, lit, puffs);
    let point = |v: &scene::Vertex| StaticVertex { pos: v.pos, uv: v.uv, color: linear(v.color), cell: [0.; 4], normal: [0.; 4] };
    let dust = dust.as_chunks::<4>().0.iter().flat_map(|q| [0, 1, 2, 0, 2, 3].map(|k| point(&q[k])));
    let (dust, flashes): (Vec<_>, Vec<_>) = (dust.collect(), flashes.iter().map(point).collect());
    if dust.len() + flashes.len() > 0 {
        sheets.push((picture.clone(), dust, flashes, vec![]));
    }
}
fn effects_of(r: &Renderer, dir: &Path, c: &Catalog) -> Result<Arc<Texture>> {
    let effects = png(dir, &c.pictures.iter().find(|p| p.name == "effects").context("no effects")?.file)?;
    Ok(r.texture_smooth(effects.width(), effects.height(), &effects))
}

/// Where one can go from the start, in squares of this size, no farther than so many of them.
const SQUARE: f32 = 0.25;
const REACH: i32 = 80;
const ROW: i32 = 2 * REACH + 1;
/// The camera has at least this room.
const ASIDE: f32 = 2.6;
/// Turns the camera round `focus` where a wall is right behind it: `free` says whether it has room at a place. `turn`: by how
/// many degrees it is turned.
pub fn go_round(cam: &mut Camera, focus: Vec3, turn: &Cell<f32>, free: impl Fn(Vec3) -> bool) {
    let eye = (cam.eye - focus).with_y(0.).normalize_or(Vec3::Z) * ASIDE;
    turn.set(aside(turn.get(), |turn| free(focus + Quat::from_rotation_y(turn.to_radians()) * eye)));
    for p in [&mut cam.eye, &mut cam.target] {
        *p = focus + Quat::from_rotation_y(turn.get().to_radians()) * (*p - focus);
    }
}
/// The camera's next turn: to the nearest one that is `free`, back when there is room, and never at a jump.
fn aside(turn: f32, free: impl Fn(f32) -> bool) -> f32 {
    let back = turn - turn.clamp(-0.5, 0.5);
    if free(back) {
        return back;
    }
    if free(turn) {
        return turn;
    }
    let to = (1..=150).flat_map(|k| [turn + k as f32, turn - k as f32]).filter(|t| t.abs() <= 45.).find(|&t| free(t)).unwrap_or(turn);
    turn + (to - turn).clamp(-3., 3.)
}

/// So many are free around the start.
const ROOM: i32 = 8;

/// The squares so far from one.
fn ring([x, y]: [i32; 2], n: i32) -> impl Iterator<Item = [i32; 2]> {
    (-n..=n).flat_map(move |k| [[x + k, y - n], [x + k, y + n], [x - n, y + k], [x + n, y + k]])
}

/// Every thing is gone: for the walls alone.
const ALL: u64 = u64::MAX;
/// How near a thing one's middle gets.
const BESIDE: f32 = 0.3;

struct Pen {
    ground: Ground,
    inside: Vec<bool>,
    /// From the match's place to the arena's: there a round starts at `start`, along `line`, so high.
    high: f32,
    level: usize,
    /// The floors one falls to from here, and what that takes. (`Tower` has them: two may lead to each other)
    below: std::sync::OnceLock<(Vec<(Weak<Pen>, [Arc<Plunge>; 2])>, i32)>,
}
impl Pen {
    fn new(ground: Ground) -> Self {
        let mut pen = Self::about(ground);
        // (below the edges of some, who falls lands beside a wall: a round starts at the nearest place with room)
        let near = (0..REACH).flat_map(|n| ring([0, 0], n));
        let roomy = |c: &[i32; 2]| (-ROOM..=ROOM).all(|x| (-ROOM..=ROOM).all(|y| x * x + y * y > ROOM * ROOM || pen.open([c[0] + x, c[1] + y])));
        if let Some(c) = near.into_iter().find(roomy).filter(|c| *c != [0, 0]) {
            pen.ground.start = pen.middle(c);
            pen.ground.turn();
            pen = Self::about(pen.ground);
        }
        pen
    }
    fn about(ground: Ground) -> Self {
        let mut pen = Self { high: ground.height(ground.start), inside: vec![false; (ROW * ROW) as usize], ground, level: 0, below: Default::default() };
        let mut next = vec![[0, 0]];
        pen.inside[Self::square([0, 0]).unwrap_or(0)] = true;
        while let Some(at @ [x, y]) = next.pop() {
            for to in [[x + 1, y], [x - 1, y], [x, y + 1], [x, y - 1]] {
                let Some(n) = Self::square(to).filter(|&n| !pen.inside[n]) else { continue };
                let goal = pen.middle(to);
                if pen.ground.keep(pen.middle(at), goal, ALL).0.distance(goal) < 1e-3 {
                    pen.inside[n] = true;
                    next.push(to);
                }
            }
        }
        pen
    }
    fn square([x, y]: [i32; 2]) -> Option<usize> {
        (x.abs() <= REACH && y.abs() <= REACH).then_some(((y + REACH) * ROW + x + REACH) as usize)
    }
    fn middle(&self, [x, y]: [i32; 2]) -> Vec2 {
        self.ground.start + Vec2::new(x as f32, y as f32) * SQUARE
    }
    fn open(&self, at: [i32; 2]) -> bool {
        Self::square(at).is_some_and(|n| self.inside[n])
    }
    /// The middle of the nearest square one can go to.
    fn nearest(&self, p: Vec2) -> Option<Vec2> {
        let [x, y] = ((p - self.ground.start) / SQUARE).round().as_ivec2().to_array();
        let ring = |n: i32| ring([x, y], n).filter(|&c| self.open(c)).map(|c| self.middle(c));
        // (the ring with the first one in it, of which the next may have a nearer one)
        let first = (0..=2 * REACH).find(|&n| ring(n).next().is_some())?;
        ring(first).chain(ring(first + 1)).min_by(|a, b| a.distance_squared(p).total_cmp(&b.distance_squared(p)))
    }
    /// The arena's place of a match's, and back.
    fn there(&self, p: Vec3) -> Vec2 {
        self.ground.start + self.ground.line.rotate(p.xz())
    }
    /// A way of the arena's as the match has it.
    fn home(&self, way: Vec2) -> Vec2 {
        Vec2::new(self.ground.line.x, -self.ground.line.y).rotate(way)
    }
    fn back(&self) -> Mat4 {
        let (s, l) = (self.ground.start, self.ground.line);
        Mat4::from_rotation_y(l.y.atan2(l.x)) * Mat4::from_translation(-Vec3::new(s.x, self.high, s.y))
    }
}
impl native::Pen for Pen {
    fn hold(&self, at: Vec3) -> Vec3 {
        let start = self.ground.start;
        let mut p = start + (self.there(at) - start).clamp_length_max((REACH - 2) as f32 * SQUARE);
        // (one wall of a corner may push into the other: there the middle of a square is as good)
        for last in [false, false, false, false, true] {
            let Some(from) = self.nearest(p) else { break };
            let q = self.ground.keep(from, p, ALL).0;
            if q.distance_squared(p) < 1e-7 {
                break;
            }
            p = if last { from } else { q };
        }
        let to = self.home(p - start);
        Vec3::new(to.x, at.y, to.y)
    }
    fn level(&self) -> usize {
        self.level
    }
    fn edge(&self, from: Vec3, to: Vec3) -> Option<Vec3> {
        self.below.get()?;
        let stop = self.ground.keep(self.there(from), self.there(to), ALL).1.filter(|s| s.edge())?;
        let out = self.home(stop.out);
        Some(Vec3::new(out.x, 0., out.y))
    }
    fn next(&self, at: Vec3, back: Vec3, pick: usize, behind: bool) -> Option<native::Below> {
        let (to, damage) = self.below.get()?;
        // (as at home: the tower's window leads to the street and its shaft into the other; Lorelei's places lie below
        // each other)
        let way = if self.ground.things.iter().any(|t| t.kind == PANEL) {
            usize::from(native::Pen::panel(self, at).is_some())
        } else if self.ground.id.starts_with("cas") {
            let (at, back) = (self.there(at), self.ground.line.rotate(back.xz()));
            let ahead = |w: &Weak<Pen>| w.upgrade().map_or(-1., |p| (at - p.ground.start).normalize_or_zero().dot(back));
            to.iter().map(|w| ahead(&w.0)).enumerate().max_by(|a, b| a.1.total_cmp(&b.1))?.0
        } else {
            pick
        };
        let (pen, falls) = to.get(way % to.len().max(1))?;
        Some(native::Below { pen: pen.upgrade()?, damage: *damage, fall: falls[usize::from(behind)].clone() })
    }
    fn post(&self, at: Vec3, broken: u64) -> Option<(usize, Vec3)> {
        let p = self.there(at);
        let (k, t) = self.ground.things.iter().enumerate().find(|(k, t)| t.kind == 0 && broken >> k & 1 == 0 && t.at.distance(p) < t.radius + BESIDE)?;
        let to = self.home((p - t.at).normalize_or(Vec2::X) * (t.radius + BESIDE) + t.at - self.ground.start);
        Some((k, Vec3::new(to.x, at.y, to.y)))
    }
    fn panel(&self, at: Vec3) -> Option<(usize, Vec3)> {
        let p = self.there(at);
        let k = self.ground.panel(p)?;
        let t = &self.ground.things[k];
        // (not through the pillar next to it)
        let along = (t.at - self.ground.start).perp().normalize_or(Vec2::X);
        let off = (p - t.at).dot(along);
        let to = self.home(p - along * (off - off.clamp(-t.radius, t.radius)) - self.ground.start);
        Some((k, Vec3::new(to.x, at.y, to.y)))
    }
    fn crash(&self, k: usize) -> (bool, Vec<(String, f32)>) {
        let Some(t) = self.ground.things.get(k) else { return (false, vec![]) };
        (t.breaks, guest::crash(t).into_iter().map(|(name, loud)| (format!("doa3/sounds/{name}.flac"), loud)).collect())
    }
    fn height(&self, at: Vec3) -> Option<f32> {
        Some(self.ground.height(self.there(at)) - self.high)
    }
}

/// The fall from an arena into another as the match has it there.
fn plunge(dir: &Path, above: &Pen, below: &Pen, behind: bool) -> Result<Plunge> {
    let fighter = catalog(dir)?.fighters.swap_remove(0);
    fighter.open(&|file: &str| read(dir, file))?;
    let ground = |p: &Pen| Arc::new(p.ground.clone());
    let mut fall = Plunge::new(fighter, ground(above), ground(below), behind)?;
    let back = below.back();
    let turn = Mat4::from_quat(back.to_scale_rotation_translation().1);
    for t in &mut fall.ticks {
        let next = t.next.as_mut().map(|(bones, at)| (bones, at));
        let (others, at): (Option<&mut Vec<Mat4>>, _) = next.unzip();
        t.bones.iter_mut().chain(others.into_iter().flatten()).for_each(|m| *m = turn * *m);
        let puffs = t.puffs.iter_mut().map(|p| &mut p.at);
        puffs.chain(at).chain([&mut t.at, &mut t.shot.0, &mut t.shot.1]).for_each(|p| *p = back.transform_point3(*p));
        t.calls.iter_mut().for_each(|c| c.0 = format!("doa3/sounds/{}.flac", c.0));
    }
    Ok(fall)
}

/// An arena and those one falls to from it.
struct Tower {
    effects: Arc<Texture>,
    /// Each with its picture, but the one that is shown.
    floors: Vec<(Stage, Option<Scene>)>,
    now: usize,
}
impl native::Stage for Tower {
    fn pen(&self) -> Arc<dyn native::Pen> {
        self.floors[0].0.pen.clone()
    }
    fn deepen(&mut self, r: &Renderer, dir: &Path) -> Result<()> {
        let c = catalog(dir)?;
        let mut n = 0;
        while n < self.floors.len() {
            let falls = c.arenas.iter().find(|a| a.id == self.floors[n].0.id).and_then(|a| a.falls.as_ref());
            if let Some(falls) = falls {
                let mut below = vec![];
                let above = self.floors[n].0.pen.clone();
                let falling = |to: &Arc<Pen>| -> Result<_> {
                    let fall = |behind| Ok::<_, anyhow::Error>(Arc::new(plunge(dir, &above, to, behind)?));
                    Ok((Arc::downgrade(to), [fall(false)?, fall(true)?]))
                };
                for id in &falls.to {
                    if let Some((loaded, _)) = self.floors.iter().find(|f| f.0.id == *id) {
                        below.push(falling(&loaded.pen)?);
                        continue;
                    }
                    let arena = c.arenas.iter().find(|a| a.id == *id).with_context(|| format!("no arena {id}"))?;
                    let (scene, stage) = Stage::load(r, dir, arena, self.floors.len())?;
                    below.push(falling(&stage.pen)?);
                    self.floors.push((stage, Some(scene)));
                }
                _ = self.floors[n].0.pen.below.set((below, i32::from(falls.damage) * 10000 / i32::from(doa3_pak::fight::LIFE)));
            }
            n += 1;
        }
        Ok(())
    }
    fn floor(&mut self, scene: &mut Scene, level: usize) {
        if let Some(mut other) = self.floors.get_mut(level).and_then(|f| f.1.take()) {
            std::mem::swap(scene, &mut other);
            self.floors[self.now].1 = Some(other);
            self.now = level;
        }
    }
    fn show(&mut self, r: &Renderer, scene: &mut Scene, look: &native::Look) {
        self.floors[self.now].0.show(r, scene, look);
    }
    fn camera(&self, cam: &mut Camera, focus: Vec3) {
        self.floors[self.now].0.camera(cam, focus);
    }
    fn sheets(&self, look: &native::Look, sheets: &mut Vec<Sheet>) {
        effects(&self.effects, look.eye, look.target, look.puffs, sheets);
    }
    fn light(&self) -> Option<StageLight> {
        self.floors[self.now].0.light()
    }
}

struct Stage {
    id: String,
    pen: Arc<Pen>,
    model: Model,
    /// The parts that change, and which of their corners take no shadows.
    changing: Vec<(usize, Vec<bool>)>,
    /// What flies about when something breaks, from which of the scene's meshes on, and whether any of each is seen.
    pieces: Option<(Model, usize, Vec<bool>)>,
    /// The part of deep snow, if any: it gives way to who walks there.
    snow: Option<usize>,
    /// Where everyone stood in the last picture.
    stood: Vec<Vec3>,
    /// How far the camera went round from a wall, in degrees.
    turn: Cell<f32>,
    /// What the light around does to the colors.
    tint: Vec3,
    own: scene::Scene,
    back: Mat4,
}

/// How the corners of a part are drawn. `bare`: those that take no shadows.
fn vertices(part: &Part, bare: &[bool], back: Mat4, tint: Vec3, fog: bool) -> Vec<StaticVertex> {
    let point = |(v, bare): (&scene::Vertex, &bool)| {
        let [r, g, b, a] = v.color;
        let color = if part.surface == Surface::Scenery { Vec3::new(r, g, b) * tint } else { Vec3::new(r, g, b) };
        // (16: in the fog)
        let normal = [0., 0., 0., if fog { 16. } else { 0. }];
        StaticVertex { pos: back.transform_point3(v.pos.into()).into(), uv: v.uv, color: linear(color.extend(a).into()), cell: if *bare { native::HOLES } else { [0.; 4] }, normal }
    };
    part.vertices.iter().zip(bare).map(point).collect()
}
fn blended(mesh: gpu::StaticMesh, surface: Surface) -> gpu::StaticMesh {
    match surface {
        Surface::Additive => mesh.blended(1),
        Surface::Translucent => mesh.blended(3),
        _ => mesh,
    }
}
fn faces(part: &Part, back: Mat4) -> impl Iterator<Item = ([usize; 3], [Vec3; 3])> + '_ {
    part.indices.as_chunks::<3>().0.iter().map(move |f| {
        let f = f.map(|i| i as usize);
        (f, f.map(|i| back.transform_point3(part.vertices[i].pos.into())))
    })
}

/// Presses the snow down to the ground around those who stand in it. Whether any gave way.
fn tread(snow: &mut [scene::Vertex], back: Mat4, fighters: &[Vec3], ground: impl Fn(Vec3) -> f32) -> bool {
    let there = back.inverse();
    let mut any = false;
    for &at in fighters.iter().filter(|at| at.y < ground(**at) + 0.3) {
        for v in snow.iter_mut() {
            let p = back.transform_point3(v.pos.into());
            let far = p.xz().distance(at.xz());
            if far < 0.75 {
                // (whole under the feet, and a bank around)
                let low = ground(p) + 0.02 + 0.4 * ((far - 0.45) / 0.3).max(0.);
                if low < p.y - 1e-3 {
                    v.pos = there.transform_point3(p.with_y(low)).into();
                    // (what is pressed is a little darker)
                    v.color = (Vec4::from(v.color) * Vec3::splat(1. - 0.5 * (p.y - low)).extend(1.)).into();
                    any = true;
                }
            }
        }
    }
    any
}

impl Stage {
    fn load(r: &Renderer, dir: &Path, arena: &Arena, level: usize) -> Result<(Scene, Self)> {
        let polish = view::POLISHED.iter().find(|p| p.0 == arena.id).map(|p| (arena.floor.high, p.1));
        let model = Model::read(&arena.file, &read(dir, &arena.file)?, false, polish)?;
        let mut ground = Ground::open(&arena.floor, &read(dir, &arena.floor.file)?)?.with(&arena.id, &arena.things)?;
        ground.falls = arena.falls.clone();
        let pen = Pen { level, ..Pen::new(ground) };
        let (mut scene, mut this) = Self::new(r, dir, arena, model, pen);
        if let Some(file) = &arena.pieces {
            let model = Model::read(file, &read(dir, file)?, false, None)?;
            let first = scene.statics.len();
            for p in &model.parts {
                let picture = &model.pictures[p.texture as usize];
                let picture = r.texture_smooth_tiled(picture.0[0], picture.0[1], &picture.1);
                let mut mesh = r.dynamic_mesh(&vertices(p, &vec![true; p.vertices.len()], this.back, this.tint, false), &p.indices, picture);
                native::gone(r, &mut mesh, p.vertices.len());
                scene.statics.push(blended(mesh, p.surface));
            }
            let seen = vec![false; model.parts.len()];
            this.pieces = Some((model, first, seen));
        }
        Ok((scene, this))
    }
    fn new(r: &Renderer, dir: &Path, arena: &Arena, model: Model, pen: Pen) -> (Scene, Self) {
        let mut own = scene::Scene::new([0., 1.5, 4.], [0., 1., 0.], 0.6);
        let toward = view::light(&mut own, arena);
        let back = pen.back();
        let shadow = gpu::Shadow { toward: back.transform_vector3(toward.into()).normalize_or(Vec3::Y), floor: 0., colour: Vec3::ZERO, alpha: Some(0.5), around: None };
        let mut scene = Scene::empty(r, dir, None, Some(shadow));
        let ambient = Vec3::from(own.ambient);
        let tint = (Vec3::ONE + (ambient - ambient.max_element()) * 1.32).max(Vec3::ZERO);
        let mut this =
            Self { id: arena.id.clone(), pen: Arc::new(pen), model, changing: vec![], pieces: None, snow: (arena.id == "snw").then_some(0), stood: vec![], turn: Cell::new(0.), tint, own, back };
        this.go(0, Vec3::new(0., 1.5, 4.), Vec3::Y);
        let model = &this.model;
        let holes: Vec<_> = model.pictures.iter().map(|p| p.1.as_chunks::<4>().0.iter().any(|c| c[3] < 100)).collect();
        let pictures: Vec<_> = model.pictures.iter().map(|([w, h], rgba)| r.texture_smooth_tiled(*w, *h, rgba)).collect();
        // (where one can stand)
        let low = |f: &[Vec3; 3]| flat(*f) && f.iter().any(|p| native::Pen::height(&*this.pen, *p).is_some_and(|h| (p.y - h).abs() < 0.4));
        let solid = |p: &&Part| p.surface == Surface::Scenery && p.source.is_empty();
        let floors: Vec<_> = model.parts.iter().filter(solid).flat_map(|p| faces(p, back)).map(|f| f.1).filter(low).collect();
        let mut mirror = (vec![], vec![]);
        for (n, part) in model.parts.iter().enumerate() {
            let mut bare = vec![false; part.vertices.len()];
            let clear = part.surface != Surface::Scenery;
            if clear || holes[part.texture as usize] {
                // (a floor may be seen through, and takes the shadows; but what is under a stain on it has them already)
                for (f, at) in faces(part, back) {
                    if !low(&at) || clear && (!part.source.is_empty() || over(&floors, (at[0] + at[1] + at[2]) / 3.)) {
                        f.iter().for_each(|&i| bare[i] = true);
                    }
                }
            }
            let points = vertices(part, &bare, back, tint, arena.light.fog.is_some());
            let picture = pictures[part.texture as usize].clone();
            let mesh = if part.source.is_empty() && this.snow != Some(n) {
                r.static_mesh(&points, &part.indices, picture)
            } else {
                if this.snow != Some(n) {
                    this.changing.push((n, bare));
                }
                r.dynamic_mesh(&points, &part.indices, picture)
            };
            scene.statics.push(blended(mesh, part.surface));
            for (f, at) in faces(part, back).filter(|f| !clear && f.0.iter().all(|&i| part.vertices[i].material[3] > 0.) && flat(f.1)) {
                for (i, at) in f.into_iter().zip(at) {
                    // (-1: the more the flatter it is seen)
                    let shine = part.vertices[i].material[3];
                    mirror.1.push(mirror.0.len() as u32);
                    mirror.0.push(StaticVertex { pos: (at + Vec3::Y * 0.004).into(), uv: [0.; 2], color: [1., 1., 1., shine], cell: [0., 0., 0., -1.], normal: [0., 1., 0., 0.] });
                }
            }
        }
        if !mirror.1.is_empty() {
            scene.statics.push(r.static_mesh(&mirror.0, &mirror.1, r.texture(1, 1, &[255; 4])).reflecting(Vec3::Y.extend(0.)));
        }
        (scene, this)
    }
    /// Moves what moves, as seen from `eye` of the match.
    fn go(&mut self, tick: u32, eye: Vec3, target: Vec3) {
        let there = self.back.inverse();
        let [eye, target] = [eye, target].map(|p| there.transform_point3(p));
        (self.own.eye, self.own.target) = (eye.into(), target.into());
        let nodes = self.model.around(tick, eye, target);
        let palettes = self.model.palettes(&nodes);
        let sight = Sight::new(eye, target, None);
        for part in self.model.parts.iter_mut().filter(|p| !p.source.is_empty()) {
            // (it stays where it is if it is of no node: `Model::read` has seen to that)
            _ = part.pose(&self.model.data, &nodes, &palettes, &self.model.faint, tick as f32 / 60., &sight);
        }
    }
}
impl Stage {
    fn show(&mut self, r: &Renderer, scene: &mut Scene, look: &native::Look) {
        self.stood = look.fighters.to_vec();
        self.model.broken = look.broken;
        self.go(look.tick, look.eye, look.target);
        if let Some(n) = self.snow.filter(|&n| tread(&mut self.model.parts[n].vertices, self.back, look.fighters, |p| native::Pen::height(&*self.pen, p).unwrap_or(0.))) {
            let part = &self.model.parts[n];
            r.update_mesh(&mut scene.statics[n], &vertices(part, &vec![false; part.vertices.len()], self.back, self.tint, self.own.fog.is_some()));
        }
        for (n, bare) in &self.changing {
            r.update_mesh(&mut scene.statics[*n], &vertices(&self.model.parts[*n], bare, self.back, self.tint, self.own.fog.is_some()));
        }
        let Some((model, first, seen)) = &mut self.pieces else { return };
        if look.blows.is_empty() && !seen.contains(&true) {
            return;
        }
        model.strew(&self.pen.ground.things, look.blows);
        let (eye, target) = (Vec3::from(self.own.eye), Vec3::from(self.own.target));
        let nodes = model.around(look.tick, eye, target);
        let (palettes, sight) = (model.palettes(&nodes), Sight::new(eye, target, None));
        for n in 0..model.parts.len() {
            let (now, count) = (!model.away(&model.parts[n]), model.parts[n].vertices.len());
            let mesh = &mut scene.statics[*first + n];
            if now && model.parts[n].pose(&model.data, &nodes, &palettes, &model.faint, look.tick as f32 / 60., &sight).is_ok() {
                r.update_mesh(mesh, &vertices(&model.parts[n], &vec![true; count], self.back, self.tint, self.own.fog.is_some()));
            } else if seen[n] {
                native::gone(r, mesh, count);
            }
            seen[n] = now;
        }
    }
    fn camera(&self, cam: &mut Camera, focus: Vec3) {
        let ground = &self.pen.ground;
        let from = self.pen.there(focus);
        // (nobody is behind a wall, but those whom one hides from the middle already)
        let seen: Vec<_> = self.stood.iter().map(|&p| self.pen.there(p)).filter(|&p| ground.free(from, p) == 1.).chain([from]).collect();
        go_round(cam, focus, &self.turn, |p| seen.iter().all(|&s| ground.free(s, self.pen.there(p)) == 1.));
        cage::within_walls(cam, focus, |p| seen.iter().any(|&s| ground.free(s, self.pen.there(p)) < 1.).then_some(false));
        let floor = ground.height(self.pen.there(cam.eye)) - self.pen.high;
        cam.eye.y = cam.eye.y.max(floor + 0.25);
        // (mixed as the screen has it: in linear light a bright fog drowns what is dark)
        (cam.fog, cam.gamma) = (self.own.fog, self.own.fog.is_some());
        cam.background = Some(self.own.background.unwrap_or(FAR));
    }
    fn light(&self) -> Option<StageLight> {
        let mut own = self.own.clone();
        view::rim(&mut own);
        Some(stage_light(own.ambient, &own.lights, self.back))
    }
}

#[test]
fn the_camera_goes_round_smoothly() {
    let run = |mut turn: f32, free: fn(f32) -> bool| {
        for _ in 0..400 {
            let next = aside(turn, free);
            assert!((next - turn).abs() <= 3.);
            turn = next;
        }
        turn
    };
    // (to the near side, there it stays, and back when the wall is gone; nowhere to go: it waits)
    let there = run(0., |t| !(-44. ..40.).contains(&t));
    assert!((40. ..42.).contains(&there), "{there}");
    assert_eq!(run(there, |_| true), 0.);
    assert_eq!(run(10., |_| false), 10.);
}

#[test]
fn snow_gives_way_once() {
    let at = |x: f32| scene::Vertex { pos: [x, 0.25, 0.], color: [1.; 4], uv: [0.; 2], material: [0.; 4], normal: [0.; 4] };
    let mut snow = [0., 0.6, 2.].map(at);
    assert!(!tread(&mut snow, Mat4::IDENTITY, &[Vec3::Y], |_| 0.));
    assert!(tread(&mut snow, Mat4::IDENTITY, &[Vec3::ZERO], |_| 0.));
    let y = [0, 1, 2].map(|i| snow[i].pos[1]);
    assert!((y[0] - 0.02).abs() < 1e-5 && y[1] > 0.15 && y[1] < 0.25 && y[2] == 0.25, "{y:?}");
    assert!(!tread(&mut snow, Mat4::IDENTITY, &[Vec3::ZERO], |_| 0.));
}
