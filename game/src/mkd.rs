//! Deception's fighters and arenas as Cross-fight draws them. Its own game says what is where.
use crate::{
    beast_arena::Sheet,
    mkd_catalog::{FIGHTERS, STAGES},
    mkd_sway::Sway,
    norm,
};
use anyhow::{anyhow, ensure, Context, Result};
use glam::{Mat4, Vec3};
use kumite_assets::console::formats::gltf_model::{self, ModelData, Prim, Vertex};
use kumite_sdk::{
    gpu::{self, Camera, Renderer, SkinVertex, SkinnedModel, StaticMesh, StaticVertex, Surface, Texture},
    scene,
};
use mk_deception_pak::{
    fx::{self, Fx},
    guest::{Guest, Things},
    shelf::{self, Kit, Shelf},
    sound,
    stage::{self, Storm},
};
use std::{collections::BTreeSet, path::Path, sync::Arc};
use tekken_pak::Scene;

/// Where the pak has its sounds and music.
pub const ROOT: &str = "assets/packs/mkd";
/// Up and down, as its own fights are seen.
pub const LENS: f32 = 0.8;

/// The bones of a weapon, at most.
const HELD: usize = 26;

type Read<'a> = &'a dyn Fn(&str) -> Result<Vec<u8>>;

fn mesh<'a>(model: &'a ModelData, p: &Prim) -> Result<(&'a [Vertex], Vec<u32>)> {
    let start = p.first_index as usize;
    let indices = model.indices.get(start..start + p.count as usize).context("bad MKD index range")?;
    let &base = indices.iter().min().context("empty MKD mesh")?;
    let &end = indices.iter().max().context("empty MKD mesh")?;
    let vertices = model.vertices.get(base as usize..=end as usize).context("bad MKD vertex range")?;
    Ok((vertices, indices.iter().map(|i| i - base).collect()))
}

/// Each picture of a model, and whether it is seen through.
fn pictures(r: &Renderer, model: &ModelData) -> Vec<(Arc<Texture>, bool)> {
    let soft = |rgba: &[u8]| rgba.as_chunks::<4>().0.iter().filter(|p| (17..240).contains(&p[3])).count() > rgba.len() / 40;
    model.images.iter().map(|i| (r.texture_smooth_tiled(i.width, i.height, &i.rgba), soft(&i.rgba))).collect()
}

fn name<'a>(model: &'a ModelData, p: &Prim) -> &'a str {
    p.texture.and_then(|i| model.images.get(i)).map_or("", |i| i.name.as_str())
}

/// What bones move: a body, or a thing of one. With the style whose body it is, where a model has two.
type Skins = Vec<(SkinnedModel, Option<usize>)>;

fn skins(r: &Renderer, model: &ModelData) -> Result<Skins> {
    let pictures = pictures(r, model);
    let mut out = vec![];
    for p in model.prims.iter().filter(|p| p.count > 0 && !model.prim_node(p).ends_with("_stumps")) {
        let (vertices, indices) = mesh(model, p)?;
        let tex = name(model, p);
        let twin = shelf::twin(model, tex);
        // (a thing without bones hangs on its one place)
        let weights = |v: &Vertex| if model.joints.is_empty() { [1., 0., 0., 0.] } else { v.weights };
        let vertices: Vec<_> =
            vertices.iter().map(|v| SkinVertex { pos: v.pos, normal: v.normal, uv: v.uv, joints: v.joints.map(|j| j as u16), weights: weights(v), look: [0., 5., 1., 0.] }).collect();
        let white = || r.texture(1, 1, &[255; 4]);
        let picture = p.texture.and_then(|i| pictures.get(i)).map_or_else(white, |t| t.0.clone());
        // (what [`Shine`] shows is not drawn here, but it has the bones and the shadow)
        let indices = if shines(twin, tex) { vec![0; 3] } else { indices };
        out.push((r.skinned(&vertices, &indices, indices.len(), [indices.len(); 2], picture), twin));
    }
    ensure!(!out.is_empty(), "empty MKD model");
    Ok(out)
}

/// Noob is all black: only what shines shows him, and a fighter's own drawing has no highlight.
fn shines(twin: Option<usize>, picture: &str) -> bool {
    twin.is_some() && picture.starts_with("nb_")
}

/// The parts that shine, their corners placed by the program and not by bones, each with its [`sheen`].
#[derive(Default)]
struct Shine(Vec<([StaticMesh; 2], Vec<Vertex>)>);

/// Deception's light goes along with the camera, and an arena of another game may light them from behind alone: what
/// shines on them then, as much as the arena's own light `toward` misses.
fn sheen(corner: StaticVertex, eye: Vec3, toward: Vec3) -> StaticVertex {
    let [x, y, z, _] = corner.normal;
    let (at, n) = (Vec3::from(corner.pos), Vec3::new(x, y, z));
    let view = (eye - at).normalize_or(Vec3::Z);
    let front = view.with_y(0.).normalize_or(Vec3::Z);
    let light = (front * 0.6 + Vec3::Y.cross(front) * 0.48 + Vec3::Y * 0.64).normalize();
    let missed = (0.4 - toward.with_y(0.).normalize_or(front).dot(front)).clamp(0., 1.);
    let bright = 0.6 * missed * n.dot((light + view).normalize_or(view)).max(0.).powi(10) * (n.dot(light) / 0.35).clamp(0., 1.);
    // (a little nearer than what it lies on)
    StaticVertex { pos: (at + view * 0.004).into(), color: [0.68 * bright, 0.62 * bright, 0.51 * bright, 1.], cell: [1.; 4], ..corner }
}

impl Shine {
    fn new(r: &Renderer, model: &ModelData) -> Result<Self> {
        let pictures = pictures(r, model);
        let mut out = vec![];
        for p in model.prims.iter().filter(|p| p.count > 0 && !model.prim_node(p).ends_with("_stumps")) {
            let tex = name(model, p);
            let Some((picture, _)) = p.texture.and_then(|i| pictures.get(i)).filter(|_| shines(shelf::twin(model, tex), tex)) else { continue };
            let (vertices, indices) = mesh(model, p)?;
            let there: Vec<_> = vertices.iter().map(|v| Self::corner(v, &[Mat4::IDENTITY])).collect();
            let own = r.dynamic_mesh(&there, &indices, picture.clone()).lit_surface(Surface::Actor);
            let sheen = r.dynamic_mesh(&there, &indices, r.texture(1, 1, &[255; 4])).lit_surface(Surface::Additive);
            out.push(([own, sheen], vertices.to_vec()));
        }
        Ok(Self(out))
    }
    fn corner(v: &Vertex, bones: &[Mat4]) -> StaticVertex {
        let at = v.joints.iter().zip(v.weights).filter(|w| w.1 > 0.).fold(Mat4::ZERO, |m, (&j, w)| m + bones[(j as usize).min(bones.len() - 1)] * w);
        let [x, y, z] = at.transform_vector3(v.normal.into()).normalize_or_zero().into();
        StaticVertex { pos: at.transform_point3(v.pos.into()).into(), uv: v.uv, color: still(v).color, cell: [0.6, 10., 0., 1.], normal: [x, y, z, 0.] }
    }
    fn place(&mut self, r: &Renderer, bones: &[Mat4], eye: Vec3, toward: Vec3) {
        for ([mesh, glint], own) in &mut self.0 {
            let there: Vec<_> = own.iter().map(|v| Self::corner(v, bones)).collect();
            r.update_mesh(mesh, &there);
            r.update_mesh(glint, &there.into_iter().map(|v| sheen(v, eye, toward)).collect::<Vec<_>>());
        }
    }
}

/// The one shadow of a body, on its first part: the engine has four in all, and gives each to a whole model. What is
/// in the hands is part of it, on the bones after the body's own.
/// shortcut: Noob and Smoke cast two while both are seen, so the last of four seats may lose its own, until the engine
/// has more than four.
fn shadow(r: &Renderer, skins: &mut Skins, kit: &Kit) {
    let model = &kit.model;
    let styles: BTreeSet<_> = skins.iter().map(|s| s.1).collect();
    for style in styles {
        let (mut vertices, mut indices) = (vec![], vec![]);
        let mut cast = |model: &ModelData, first: usize, count: usize, style: Option<Option<usize>>| {
            let base = vertices.len() as u32;
            let joint = |j: u32| (first + (j as usize).min(count - 1)) as u16;
            let weights = |v: &Vertex| if model.joints.is_empty() { [1., 0., 0., 0.] } else { v.weights };
            vertices.extend(model.vertices.iter().map(|v| SkinVertex { pos: v.pos, normal: v.normal, uv: v.uv, joints: v.joints.map(joint), weights: weights(v), look: [0.; 4] }));
            for p in model.prims.iter().filter(|p| !model.prim_node(p).ends_with("_stumps")) {
                if style.is_none_or(|s| s == shelf::twin(model, name(model, p))) {
                    indices.extend(model.indices[p.first_index as usize..][..p.count as usize].iter().map(|i| base + i));
                }
            }
        };
        cast(model, 0, model.joints.len(), Some(style));
        let mut first = model.joints.len();
        for (_, w) in kit.weapons.iter().filter(|w| !w.0.slides) {
            cast(w, first, HELD, None);
            first += HELD;
        }
        if let Some((part, _)) = skins.iter_mut().find(|s| s.1 == style) {
            r.set_shadow(part, &vertices, &indices);
        }
    }
}

/// What shines or is seen through: ice, and most of what is thrown.
struct Glow(Vec<(StaticMesh, Vec<StaticVertex>)>);

impl Glow {
    fn new(r: &Renderer, model: &ModelData) -> Result<Self> {
        let pictures = pictures(r, model);
        let mut out = vec![];
        for p in model.prims.iter().filter(|p| p.count > 0) {
            let (vertices, indices) = mesh(model, p)?;
            let vertices: Vec<_> = vertices.iter().map(still).collect();
            let Some((picture, soft)) = p.texture.and_then(|i| pictures.get(i)) else { continue };
            let seen_through = *soft || vertices.iter().any(|v| v.color[3] < 0.98);
            let mesh = r.dynamic_mesh(&vertices, &indices, picture.clone()).blended(if seen_through { 3 } else { 0 });
            out.push((mesh, vertices));
        }
        Ok(Self(out))
    }
    fn place(&mut self, r: &Renderer, at: Mat4) {
        for (mesh, own) in &mut self.0 {
            let there: Vec<_> = own.iter().map(|v| StaticVertex { pos: at.transform_point3(v.pos.into()).into(), ..*v }).collect();
            r.update_mesh(mesh, &there);
        }
    }
}

fn still(v: &Vertex) -> StaticVertex {
    let [r, g, b, a] = v.color;
    StaticVertex { pos: v.pos, uv: v.uv, color: [r.sqrt(), g.sqrt(), b.sqrt(), a], cell: [0.; 4], normal: [0.; 4] }
}
fn vertex(v: &scene::Vertex) -> StaticVertex {
    StaticVertex { pos: v.pos, uv: v.uv, color: v.color, cell: [0.; 4], normal: [0.; 4] }
}

/// Its effects, and their pictures by the number it has given them.
#[derive(Default)]
struct Effects {
    fx: Fx,
    pictures: Vec<Arc<Texture>>,
}

impl Effects {
    fn load(r: &Renderer, files: &fx::Files, owners: &[(usize, &str)], read: Read) -> Result<Self> {
        let mut pictures = vec![];
        let fx = Fx::load(files, owners, read, &mut |image, _| {
            pictures.push(r.texture_smooth(image.width(), image.height(), image));
            Ok(pictures.len() as u32 - 1)
        })?;
        Ok(Self { fx, pictures })
    }
    /// `low`: how high the floor is that they count from.
    fn draw(&self, low: f32, sheets: &mut Vec<Sheet>) {
        for (picture, add, quads) in self.fx.sheets() {
            let corner = |v: &scene::Vertex| StaticVertex { pos: (Vec3::from(v.pos) + Vec3::Y * low).into(), ..vertex(v) };
            let quads = quads.as_chunks::<4>().0.iter().flat_map(|q| [0, 1, 2, 0, 2, 3].map(|i| corner(&q[i]))).collect();
            let (alpha, add) = if add { (vec![], quads) } else { (quads, vec![]) };
            sheets.push((self.pictures[picture as usize].clone(), alpha, add, vec![]));
        }
    }
}

pub fn player(r: &Renderer, dir: &Path, choice: &str) -> Result<(Guest, Body, &'static str)> {
    let (name, outfit) = choice.split_once(':').unwrap_or((choice, "1"));
    let key = norm(name);
    let (id, _, label) = FIGHTERS.into_iter().find(|&(id, _, label)| key == id || key == norm(label)).context("unknown MKD fighter")?;
    ensure!(matches!(outfit, "1" | "2"), "choose outfit 1 or 2 for MKD");
    let archive = if outfit == "2" { format!("{id}_alt") } else { id.to_owned() };
    let read = |file: &str| kumite_fs::read(&dir.join(file)).with_context(|| file.to_owned());
    let shelf = Shelf::open(&read)?;
    let mut kit = shelf.fighter(&archive)?;
    let guest = Guest::new(&archive, &mut kit)?;
    let mut parts = skins(r, &kit.model)?;
    shadow(r, &mut parts, &kit);
    let two = parts.iter().any(|p| p.1.is_some());
    let mut other = if two { skins(r, &kit.model)? } else { vec![] };
    shadow(r, &mut other, &kit);
    let thing = |model: &Option<ModelData>| model.as_ref().map(|m| Glow::new(r, m)).transpose();
    let body = Body {
        parts,
        other,
        shine: if two { Shine::new(r, &kit.model)? } else { Shine::default() },
        shown: false,
        weapons: kit.weapons.iter().map(|w| if w.0.slides { Ok(vec![]) } else { skins(r, &w.1) }).collect::<Result<_>>()?,
        drink: kit.drink.as_ref().map(|d| skins(r, &d.0)).transpose()?.unwrap_or_default(),
        projectile: thing(&kit.projectile)?,
        freeze: thing(&kit.freeze)?,
        // (the other bleeds as this game's own do)
        effects: Effects::load(r, &shelf.files, &[(0, id), (1, id)], &read)?,
        things: Things::default(),
        low: 0.,
        sway: Sway::new(&kit.model, &guest.rig(), guest.inverse_bind()),
        due: None,
        kit,
    };
    Ok((guest, body, label))
}

pub struct Body {
    parts: Skins,
    /// Smoke while Noob fights, or Noob: both are there when they win.
    other: Skins,
    shine: Shine,
    /// Noob, the first of the two styles, is there.
    shown: bool,
    weapons: Vec<Skins>,
    drink: Skins,
    projectile: Option<Glow>,
    freeze: Option<Glow>,
    effects: Effects,
    things: Things,
    low: f32,
    kit: Kit,
    sway: Sway,
    /// The ticks since the last picture; none in a menu, where a picture is one.
    due: Option<u32>,
}

/// `at`, then further bones, and `at` again for what a model has besides.
fn bones_of(at: Mat4, rest: &[Mat4], count: usize) -> Vec<Mat4> {
    std::iter::once(at).chain(rest.iter().copied()).chain(std::iter::repeat(at)).take(count).collect()
}
fn hang(r: &Renderer, skins: &Skins, at: Mat4, rest: &[Mat4]) {
    let bones = bones_of(at, rest, 64);
    skins.iter().for_each(|s| r.update_bones(&s.0, &bones));
}

impl Body {
    /// One tick of the effects. `pose` is the fighter's as it is drawn, `foe` finds the joints of whom they face.
    pub fn step(&mut self, g: &Guest, mut pose: Vec<Mat4>, foe: &dyn Fn(u32) -> Mat4, camera: (Vec3, Vec3), reset: bool) {
        self.due = Some(self.due.map_or(1, |n| (n + 1).min(4)));
        if reset {
            self.effects.fx.step(None, &[], &|_, _| Mat4::IDENTITY, camera.0, Vec3::NEG_Z);
        }
        let things = g.things(&mut pose, &self.kit, foe(0).w_axis.truncate(), camera);
        g.follow(&mut self.effects.fx, &things, &|who, n| if who == 0 { g.joint(&pose, n) } else { foe(n) }, camera);
    }
    pub fn active(&self) -> bool {
        self.effects.fx.sheets().next().is_some()
    }

    /// Puts everything where this picture has it, in an arena lit from `toward`.
    pub fn prepare(&mut self, r: &Renderer, g: &Guest, mut pose: Vec<Mat4>, foe: Vec3, camera: (Vec3, Vec3), toward: Vec3) {
        self.things = g.things(&mut pose, &self.kit, foe, camera);
        self.sway.hang(&mut pose, self.due.as_mut().map_or(1, std::mem::take));
        let skin = |pose: &[Mat4]| pose.iter().zip(g.inverse_bind()).map(|(m, ib)| *m * *ib).collect::<Vec<_>>();
        let mut bones = skin(&pose);
        for ((grip, _), held) in self.kit.weapons.iter().zip(&self.things.weapons) {
            if !grip.slides {
                // (one that is away casts nothing)
                bones.extend(held.as_ref().map_or_else(|| vec![Mat4::ZERO; HELD], |(at, rest)| bones_of(*at, rest, HELD)));
            }
        }
        self.parts.iter().for_each(|p| r.update_bones(&p.0, &bones));
        let mut noob = self.things.twin.as_ref().is_none_or(|t| t.0 == 0).then(|| bones.clone());
        if let Some((_, Some(other))) = &self.things.twin {
            let mut bones = skin(other);
            bones.resize(self.kit.weapons.len() * HELD + bones.len(), Mat4::ZERO);
            self.other.iter().for_each(|p| r.update_bones(&p.0, &bones));
            noob = noob.or(Some(bones));
        }
        self.shown = noob.is_some() && !self.things.hidden;
        if let Some(bones) = noob {
            self.shine.place(r, &bones, camera.0, toward);
        }
        for (skins, held) in self.weapons.iter().zip(&self.things.weapons) {
            if let Some((at, rest)) = held {
                hang(r, skins, *at, rest);
            }
        }
        if let Some(at) = self.things.drink {
            hang(r, &self.drink, at, &[]);
        }
        for (glow, at) in [(&mut self.projectile, self.things.projectile), (&mut self.freeze, self.things.freeze)] {
            if let (Some(glow), Some(at)) = (glow, at) {
                glow.place(r, at);
            }
        }
        self.low = g.position().y;
        let low = Vec3::Y * self.low;
        self.effects.fx.lay(camera.0 - low, camera.1 - low);
    }
    pub fn models<'a>(&'a self, out: &mut Vec<&'a SkinnedModel>) {
        let t = &self.things;
        if t.hidden {
            return;
        }
        let own = |style: Option<usize>| style.is_none_or(|s| t.twin.as_ref().is_none_or(|w| w.0 == s));
        out.extend(self.parts.iter().filter(|p| own(p.1)).map(|p| &p.0));
        if t.twin.as_ref().is_some_and(|w| w.1.is_some()) {
            out.extend(self.other.iter().filter(|p| !own(p.1)).map(|p| &p.0));
        }
        let held = self.weapons.iter().zip(&t.weapons).filter(|w| w.1.is_some()).flat_map(|w| w.0);
        out.extend(held.chain(self.drink.iter().filter(|_| t.drink.is_some())).map(|p| &p.0));
    }
    /// How high the soles are of the one who fights.
    #[cfg(test)]
    pub fn sole(&self, g: &Guest, pose: &[Mat4]) -> f32 {
        let bones: Vec<_> = pose.iter().zip(g.inverse_bind()).map(|(m, ib)| *m * *ib).collect();
        let model = &self.kit.model;
        let seen = model.prims.iter().filter(|p| !model.prim_node(p).ends_with("_stumps") && shelf::twin(model, name(model, p)).is_none_or(|t| (t == 1) == g.motion().ends_with('1')));
        let corners = seen.flat_map(|p| &model.indices[p.first_index as usize..][..p.count as usize]);
        use ok_pak_common::rig::Joint::{FootL, FootR, ToeL, ToeR};
        let (rig, main) = (g.rig(), |v: &Vertex| (0..4).max_by(|&a, &b| v.weights[a].total_cmp(&v.weights[b])).map(|k| v.joints[k] as usize));
        let feet = [FootL, FootR, ToeL, ToeR].map(|j| rig.slot(j));
        let corners = corners.filter(|&&i| feet.contains(&main(&model.vertices[i as usize])));
        corners.map(|&i| Shine::corner(&model.vertices[i as usize], &bones).pos[1]).fold(f32::MAX, f32::min)
    }
    /// It needs a light to be seen.
    pub fn shines(&self) -> bool {
        !self.shine.0.is_empty()
    }
    pub fn meshes<'a>(&'a self, out: &mut Vec<&'a StaticMesh>) {
        out.extend(self.shine.0.iter().filter(|_| self.shown).flat_map(|m| &m.0));
        for (glow, at) in [(&self.projectile, self.things.projectile), (&self.freeze, self.things.freeze)] {
            out.extend(glow.iter().filter(|_| at.is_some()).flat_map(|g| &g.0).map(|m| &m.0));
        }
    }
    pub fn sheets(&self, sheets: &mut Vec<Sheet>) {
        self.effects.draw(self.low, sheets);
    }
}

/// Rain, snow, and the Sky Temple's storm.
pub struct Weather {
    effects: Effects,
    storm: Option<Storm>,
    tick: u32,
}

impl Weather {
    pub fn step(&mut self, eye: Vec3, target: Vec3) {
        self.tick += 1;
        self.effects.fx.step(None, &[], &|_, _| Mat4::IDENTITY, eye, (target - eye).normalize_or(Vec3::NEG_Z));
    }
    /// True when it thunders.
    pub fn show(&mut self, r: &Renderer, scene: &mut Scene, eye: Vec3, target: Vec3, sheets: &mut Vec<Sheet>) -> bool {
        self.effects.fx.lay(eye, target);
        self.effects.draw(0., sheets);
        let Some(storm) = &mut self.storm else { return false };
        let seen = storm.show(self.effects.fx.storm, self.tick, eye, target, &mut |id, points| {
            r.update_mesh(&mut scene.statics[id as usize], &points.iter().map(vertex).collect::<Vec<_>>());
        });
        for (id, points) in storm.bolts.iter().filter(|_| !seen.bolt) {
            crate::native::gone(r, &mut scene.statics[*id as usize], points.len());
        }
        seen.strikes
    }
    pub fn thunder(&self) {
        sound::thunder(self.tick).play_from(ROOT);
    }
}

pub fn arena(r: &Renderer, dir: &Path, id: &str) -> Result<(Scene, Weather, &'static str)> {
    let (_, _, label, _) = STAGES.into_iter().find(|s| s.0 == id).context("unknown MKD arena")?;
    let read = |file: &str| kumite_fs::read(&dir.join(file)).with_context(|| file.to_owned());
    let mut scene = Scene::empty(r, dir, None, Some(gpu::Shadow { toward: gpu::DEFAULT_LIGHT, floor: 0., colour: Vec3::ZERO, alpha: Some(0.42), around: None }));
    let mut models = vec![];
    for file in ["background", "sky"].map(|f| format!("{id}/{f}.glb")) {
        if kumite_fs::exists(&dir.join(&file)) {
            models.push(ModelData::from_glb_with(&read(&file)?, None, &|name| !name.ends_with("_stumps")).map_err(|e| anyhow!(e))?);
        }
    }
    let floor = stage::tidy(id, &mut models);
    let mut storm = (id == "skytemple").then(Storm::default);
    for model in &mut models {
        if !model.joints.is_empty() {
            let bones = gltf_model::pose(model, None, 0., false);
            for v in &mut model.vertices {
                let parts = v.joints.iter().zip(v.weights).filter(|(_, w)| *w > 0.);
                v.pos = parts.map(|(j, w)| bones[*j as usize].transform_point3(v.pos.into()) * w).sum::<Vec3>().into();
            }
        }
        let pictures = pictures(r, model);
        for p in model.prims.iter().filter(|p| p.count > 0) {
            let (vertices, indices) = mesh(model, p)?;
            let vertices: Vec<_> = vertices.iter().map(still).collect();
            let white = || (r.texture(1, 1, &[255; 4]), false);
            let (picture, soft) = p.texture.and_then(|i| pictures.get(i)).cloned().unwrap_or_else(white);
            let blend = if soft || vertices.iter().any(|v| v.color[3] < 0.98) { 3 } else { 0 };
            let number = scene.statics.len() as u32;
            let mesh = if let Some(list) = storm.as_mut().and_then(|s| s.of(name(model, p))) {
                list.push((number, vertices.iter().map(|v| scene::Vertex { pos: v.pos, uv: v.uv, color: v.color, ..Default::default() }).collect()));
                r.dynamic_mesh(&vertices, &indices, picture)
            } else {
                r.static_mesh(&vertices, &indices, picture)
            };
            scene.statics.push(mesh.blended(blend));
        }
    }
    ensure!(!scene.statics.is_empty(), "empty MKD stage");
    let files = read("effects.json").ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut effects = Effects::load(r, &files, &[(fx::STAGE, id)], &read)?;
    effects.fx.floor = floor;
    Ok((scene, Weather { effects, storm, tick: 0 }, label))
}

pub fn music(root: &Path, stage: &str) {
    let Some((_, _, _, song)) = STAGES.into_iter().find(|s| s.0 == stage) else { return };
    let path = root.join(format!("packs/mkd/music/{song}.wav"));
    let loops = kumite_fs::read(&root.join("packs/mkd/music/loops.json")).ok().and_then(|bytes| serde_json::from_slice::<std::collections::BTreeMap<String, u32>>(&bytes).ok());
    if let Some(frame) = loops.and_then(|l| l.get(song).copied())
        && kumite_fs::exists(&path)
    {
        kumite_sdk::music_file(Some(kumite_sdk::MusicFile { path: &path.to_string_lossy(), looped: true, loop_at: f64::from(frame) / 32000., start: 0., gain: 0.32 }));
    }
}

/// How many of them there are to hear.
pub fn play(calls: impl IntoIterator<Item = sound::Call>) -> u64 {
    calls.into_iter().map(|c| c.play_from(ROOT)).count() as u64
}

/// Where the camera of their entrance and their victory is before the disc's shots move it.
pub fn camera(g: &Guest, at: Vec3, forward: Vec3) -> Camera {
    let middle = at + Vec3::Y * 1.1;
    let from = (middle + forward * 4.4 + Vec3::Y * 0.4, middle);
    let (eye, target) = g.victory(from).unwrap_or(from);
    Camera::new(eye, target, LENS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        rules::{Phase, Title},
        selector, Runtime,
    };
    use ok_pak_common::{
        input::{Pad, TAG},
        versus::View,
    };
    use std::path::PathBuf;

    fn root() -> Result<PathBuf> {
        Ok(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?.into())
    }

    #[test]
    #[ignore = "needs the MKD USA pack in OPENKUMITE_ASSETS"]
    fn mkd_roster_and_arenas() -> Result<()> {
        let root = root()?;
        let menu = selector::menu(&root);
        let roster = menu.games.iter().find(|g| g.game == Title::Mkd).context("MKD missing")?;
        let dir = root.join("packs/mkd/assets");
        let renderer = Renderer { size: [320., 180.] };
        assert_eq!(roster.fighters.len(), 24);
        for f in &roster.fighters {
            assert_eq!(f.choices.len(), 2, "{}", f.label);
            for choice in &f.choices {
                let (mut g, body, label) = player(&renderer, &dir, &choice[4..]).with_context(|| choice.clone())?;
                assert_eq!(f.label, label);
                ensure!(!body.effects.pictures.is_empty(), "missing MKD effects for {choice}");
                for down in [false, true] {
                    g.step(Pad { buttons: 3, down, ..Default::default() }, &View { position: Vec3::X, ..Default::default() }, Vec3::X, Phase::Fight);
                    assert!(g.view().guard);
                    assert_eq!(g.view().crouch, down);
                }
                let opponent = View { position: Vec3::X, ..Default::default() };
                g.reset(Vec3::ZERO, Vec3::X);
                ensure!(g.rig().legs().is_some(), "invalid rig {choice}");
                for style in 0..3 {
                    if style > 0 {
                        let stance = g.motion();
                        g.step(Pad { buttons: TAG, ..Default::default() }, &opponent, Vec3::X, Phase::Fight);
                        for _ in 0..40 {
                            g.step(Pad::default(), &opponent, Vec3::X, Phase::Fight);
                        }
                        assert_ne!(stance, g.motion(), "{choice}");
                    }
                    for i in 0..8 {
                        let mut seen = false;
                        for frame in 0..64 {
                            let pad = Pad { buttons: if frame == 0 { 1 << (i % 4) } else { 0 }, down: i >= 4, ..Default::default() };
                            g.step(pad, &opponent, Vec3::X, Phase::Fight);
                            if let Some(a) = g.view().attack {
                                ensure!(a.volumes.iter().all(|s| s.to.is_finite()), "bad contact {choice}");
                                seen = true;
                            }
                        }
                        ensure!(seen, "missing strike {i} of style {style} for {choice}");
                    }
                }
            }
        }
        assert_eq!(menu.stages.iter().filter(|(_, k)| k.starts_with("mkd:")).count(), 22);
        for (id, _, _, song) in STAGES {
            arena(&renderer, &dir, id).with_context(|| id)?;
            ensure!(root.join(format!("packs/mkd/music/{song}.wav")).exists(), "no music for {id}");
        }
        Ok(())
    }

    #[test]
    #[ignore = "needs the MKD USA pack in OPENKUMITE_ASSETS"]
    fn hair_and_skirts_hang_whichever_way_they_lie() -> Result<()> {
        let (root, renderer) = (root()?, Renderer { size: [320., 180.] });
        let mut hung = 0;
        for (id, ..) in FIGHTERS {
            let (g, mut body, _) = player(&renderer, &root.join("packs/mkd/assets"), id)?;
            let bind: Vec<_> = g.inverse_bind().iter().map(glam::Mat4::inverse).collect();
            for lean in [0., 1.3, -1.3] {
                let mut pose: Vec<_> = bind.iter().map(|m| glam::Mat4::from_translation(Vec3::X * 9. * (1. + lean)) * glam::Mat4::from_rotation_x(lean) * *m).collect();
                body.sway.hang(&mut pose, 1);
                // (lying, some of it rests on the body)
                for (first, tip, long) in body.sway.ends(&pose) {
                    ensure!(tip.is_finite() && first.distance(tip) < long * 1.01, "{id} torn at {lean}");
                    ensure!(first.y - tip.y > if lean == 0. { long * 0.25 } else { 0. }, "{id} stands up at {lean}: {first} {tip} of {long}");
                    hung += 1;
                }
            }
        }
        ensure!(hung > 200, "{hung}");
        Ok(())
    }

    #[test]
    #[ignore = "needs MKD USA and Tekken 4 Europe packs in OPENKUMITE_ASSETS"]
    fn mkd_mixed_seats_and_rewind() -> Result<()> {
        for seat in 0..2 {
            let (p1, p2, stage) = if seat == 0 { ("mkd:scorpion:1", "t4:Paul:1", "mkd:beetlelair") } else { ("t4:Jin:1", "mkd:subzero:2", "t4:0") };
            let args = ["--player", p1, "--opponent", p2, "--stage", stage, "--mute", "--positions", "-0.42,0,0.42,0", "--no-intros"].map(String::from);
            let mut run = Runtime::load(&root()?, &args, Renderer { size: [320., 180.] }, &Default::default())?;
            let g = &mut run.game;
            for _ in 0..300 {
                if g.phase == Phase::Fight {
                    break;
                }
                g.step_pads(Default::default());
            }
            assert_eq!(g.phase, Phase::Fight);
            let start = g.checkpoint();
            // A stationary Tekken 4 fighter guards a jab. A guarded hit
            // must not apply damage or connect twice during the active window.
            if seat == 0 {
                let mut pads = [Pad::default(); 2];
                pads[seat].buttons = 1;
                g.step_pads(pads);
                for _ in 0..62 {
                    g.step_pads(Default::default());
                }
                assert_eq!(g.blocked_count[seat], 1);
                assert_eq!(g.views[1 - seat].health, 10000);
            }
            let mut hashes = vec![];
            for _ in 0..2 {
                g.rewind(&start);
                let mut pads = [Pad::default(); 2];
                // Tekken 4 automatically guards high attacks at neutral.
                // Use a low kick to test actual damage without disabling guard.
                pads[seat] = Pad { down: true, buttons: 8, ..Pad::default() };
                g.step_pads(pads);
                for _ in 0..62 {
                    g.step_pads(Default::default());
                }
                assert!(g.views[1 - seat].health < 10000, "MKD missed in seat {seat}, hits {:?}, blocks {:?}", g.hit_count, g.blocked_count);
                assert_eq!(g.hit_count[seat], 1);
                hashes.push(g.checksum(42));
            }
            assert_eq!(hashes[0], hashes[1]);
            g.rewind(&start);
            let mut pads = [Pad::default(); 2];
            pads[1 - seat].buttons = 1;
            g.step_pads(pads);
            for _ in 0..62 {
                g.step_pads(Default::default());
            }
            assert!(g.views[seat].health < 10000, "T4 missed in seat {seat}");
        }
        Ok(())
    }

    /// A throw of theirs lays a Tekken fighter down, a spear and ice hold one, and it all happens again after a rewind.
    #[test]
    #[ignore = "needs MKD USA and Tekken 4 Europe packs in OPENKUMITE_ASSETS"]
    fn mkd_throws_and_holds() -> Result<()> {
        let special = 10;
        for (p1, buttons, gap) in [("scorpion", 5, 0.8), ("sindel", 5, 0.8), ("scorpion", special, 2.6), ("subzero", special, 2.6)] {
            let (player, sides) = (format!("mkd:{p1}:1"), format!("{},0,{},0", -gap / 2., gap / 2.));
            let args = ["--player", &player, "--opponent", "t4:Paul:1", "--stage", "t4:0", "--mute", "--positions", &sides, "--no-intros"].map(String::from);
            let mut run = Runtime::load(&root()?, &args, Renderer { size: [320., 180.] }, &Default::default())?;
            let g = &mut run.game;
            while g.phase != Phase::Fight {
                g.step_pads(Default::default());
            }
            let start = g.checkpoint();
            let mut ends = vec![];
            for _ in 0..2 {
                g.rewind(&start);
                let (mut thrown, mut held, mut still) = (0, 0, 0);
                let mut last: Vec<glam::Mat4> = vec![];
                let mut nearest = f32::MAX;
                for t in 0..420 {
                    let pad = Pad { buttons: if t < 3 { buttons } else { 0 }, ..Default::default() };
                    // (Tekken's guard unless they come on, and lie until they are told to rise)
                    let foe = Pad { left: t < 60 && gap > 1., up: t > 250 && t % 20 < 3, ..Default::default() };
                    g.step_pads([pad, foe]);
                    thrown += u32::from(g.grappling() == Some(0));
                    let pose = g.drawn_pose(None, 1, g.pose_override[1].as_deref());
                    ensure!(pose.iter().all(|m| m.is_finite()), "{p1} pose at {t}");
                    if g.held(1) {
                        held += 1;
                        still += u32::from(pose.iter().zip(&last).all(|(a, b)| (a.w_axis - b.w_axis).with_w(0.).with_y(0.).length() < 0.02));
                        nearest = nearest.min(g.views[0].position.distance(g.views[1].position));
                        ensure!(g.views[1].attack.is_none() && !g.views[1].guard, "{p1}: acts while held");
                    }
                    last = pose;
                }
                let health = g.views[1].health;
                if buttons == 5 {
                    ensure!(thrown > 50 && health < 9500, "{p1} threw for {thrown} frames, health {health}");
                } else {
                    ensure!(held > 40, "{p1} held for {held} frames, blocked {:?}, health {health}", g.blocked_count);
                }
                if p1 == "subzero" {
                    ensure!(still + 2 >= held, "moves in the ice: {still} of {held}");
                } else if buttons != 5 {
                    ensure!(nearest < 1.6, "the spear left them {nearest} m away");
                }
                ensure!(!g.held(1) && !g.views[1].down, "{p1}: never free again");
                ends.push(g.checksum(7));
            }
            assert_eq!(ends[0], ends[1], "{p1}");
        }
        Ok(())
    }
}

#[test]
fn who_is_lit_from_behind_shines_to_the_camera() {
    let eye = Vec3::Z * 3.;
    let light = |n: Vec3, toward: Vec3| sheen(StaticVertex { pos: [0.; 3], uv: [0.; 2], color: [0.; 4], cell: [0.; 4], normal: n.extend(0.).into() }, eye, toward).color[0];
    let facing = Vec3::new(0.24, 0.32, 0.8).normalize();
    assert!(light(facing, Vec3::NEG_Z) > 0.3);
    assert_eq!(light(facing, Vec3::Z), 0., "the arena's light does it");
    assert_eq!(light(Vec3::NEG_Z, Vec3::NEG_Z), 0.);
}
