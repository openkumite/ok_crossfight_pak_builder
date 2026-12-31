//! Maximum Impact 2's fighters and arenas as Cross-fight draws them: a body with a model for each picture, and arenas with
//! walls all around a round floor.
use crate::{
    beast_arena::Sheet,
    cage,
    native::{self, Drawn, Native},
    norm, Camera,
};
use anyhow::{Context, Result};
use glam::{Mat4, Vec3, Vec3Swizzles};
use kofmi2_pak::{
    fight::{
        guest::{Guest, Hair, Look},
        RADIUS,
    },
    fx, place,
    view::{Model, Part},
    Arena, Catalog, FACES,
};
use kumite_sdk::{
    gpu::{self, Renderer, SkinVertex, SkinnedModel, StaticVertex, Texture},
    scene::Surface,
};
use std::{cell::RefCell, collections::HashMap, path::Path, sync::Arc};
use tekken_pak::Scene;

/// Where its light comes from.
const LIGHT: Vec3 = Vec3::new(0.36, 0.84, 0.4);
/// The nearest wall is 7.4 m from the middle.
const WALLS: f32 = 7.3;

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

pub struct Pack;

impl native::Pack for Pack {
    fn mark(&self) -> &'static str {
        "manifest.json"
    }
    fn roster(&self, dir: &Path) -> Result<(Vec<(String, usize)>, Vec<String>)> {
        let c = catalog(dir)?;
        let people = FACES.iter().map(|&i| (c.fighters[i].name.clone(), c.fighters[i].costumes.len()));
        Ok((people.collect(), c.arenas.iter().map(|a| place(&a.id)).collect()))
    }
    fn player(&self, r: &Renderer, dir: &Path, choice: &str) -> Result<(Box<dyn Native>, Box<dyn Drawn>, String)> {
        let (name, outfit) = choice.split_once(':').unwrap_or((choice, "1"));
        let mut c = catalog(dir)?;
        let id = find(&c, name).context("unknown Maximum Impact 2 fighter")?;
        let costume = outfit.parse::<usize>()?.checked_sub(1).context("costumes begin at 1")?;
        let fighter = c.fighters.swap_remove(id);
        let shown = fighter.name.clone();
        let file = read(dir, &fighter.costumes.get(costume).context("no such costume")?.file)?;
        let (guest, look) = Guest::load(&file, fighter, id, costume)?;
        let picture = |name: &'static str| {
            let p = png(dir, &format!("kofmi2/vfx/{name}.png"))?;
            Ok((name, r.texture_smooth(p.width(), p.height(), &p)))
        };
        let effects = fx::pictures().into_iter().map(picture).collect::<Result<_>>()?;
        Ok((Box::new(guest), Box::new(Body { skins: skins(r, &look), effects, cells: c.effects.cells, hair: RefCell::default() }), shown))
    }
    fn arena(&self, r: &Renderer, dir: &Path, id: &str) -> Result<(Scene, Box<dyn native::Stage>, String)> {
        let c = catalog(dir)?;
        let arena = arena(&c, id).context("unknown Maximum Impact 2 arena")?;
        let mut scene = Scene::empty(r, dir, None, Some(gpu::Shadow { toward: LIGHT, floor: 0., colour: Vec3::ZERO, alpha: Some(0.5), around: None }));
        let mut model = Model::arena(&arena.file, read(dir, &arena.file)?, &arena.loops)?;
        let white = r.texture(1, 1, &[255; 4]);
        let holes: Vec<_> = model.pictures.iter().map(|p| p.rgba.as_chunks::<4>().0.iter().any(|c| c[3] < 100)).collect();
        let pictures: Vec<_> = std::mem::take(&mut model.pictures).iter().map(|p| r.texture_smooth_tiled(p.width, p.height, &p.rgba)).collect();
        let floors: Vec<_> = model.parts.iter().filter(|p| p.surface == Surface::Scenery && !p.moves()).flat_map(lying).collect();
        let mut moving = vec![];
        for (n, part) in model.parts.iter().enumerate() {
            let holes = part.picture.is_some_and(|p| holes[p]);
            let picture = part.picture.map_or(&white, |p| &pictures[p]).clone();
            let points = vertices(part, holes, &floors);
            let mesh = if part.moves() {
                moving.push((n, holes));
                r.dynamic_mesh(&points, &part.indices, picture)
            } else {
                r.static_mesh(&points, &part.indices, picture)
            };
            scene.statics.push(match part.surface {
                Surface::Additive => mesh.blended(1),
                Surface::Translucent => mesh.blended(3),
                _ => mesh,
            });
        }
        Ok((scene, Box::new(Stage { model, loops: arena.loops.clone(), moving, floors }), format!("Maximum Impact 2 · {}", place(&arena.id))))
    }
    fn music(&self, dir: &Path, id: &str) -> Option<native::Song> {
        let c = catalog(dir).ok()?;
        let song = c.song(arena(&c, id)?)?;
        Some(native::Song { file: song.file.clone(), gain: 0.42, loop_at: song.repeat.map_or(0., |r| r[0]) })
    }
    fn portrait(&self, dir: &Path, name: &str, _: usize) -> Option<image::RgbaImage> {
        let c = catalog(dir).ok()?;
        cut(dir, c.face(find(&c, name)?)?)
    }
    fn arena_card(&self, dir: &Path, id: &str) -> Option<image::RgbaImage> {
        let c = catalog(dir).ok()?;
        cut(dir, c.card(arena(&c, id)?)?)
    }
}

struct Body {
    /// With whether it is of a staff out of the hand, or of one in it. The first casts the shadow of all.
    skins: Vec<(SkinnedModel, Option<bool>)>,
    effects: HashMap<&'static str, Arc<Texture>>,
    cells: fx::Cells,
    /// What hangs from a pose of another game.
    hair: RefCell<Option<Hair>>,
}

fn skins(r: &Renderer, look: &Look) -> Vec<(SkinnedModel, Option<bool>)> {
    let more = Some([(Vec3::new(0.22, 0.27, 0.36), Vec3::new(-0.4, 0.44, -0.8)), (Vec3::ZERO, Vec3::Y)]);
    let light = gpu::StageLight { ambient: Vec3::new(0.62, 0.61, 0.64), key: Vec3::new(0.56, 0.52, 0.47), toward: LIGHT, more, fill: Vec3::ZERO, material: Vec3::ONE, pulse: None };
    let pictures: Vec<_> = look.pictures.iter().map(|p| r.texture_smooth_tiled(p.width(), p.height(), p)).collect();
    // Hair seen through goes over the head it is on.
    let mut parts: Vec<_> = look.parts.iter().collect();
    parts.sort_by_key(|p| (p.soft, p.loose.is_some()));
    let (mut skins, mut points, mut faces) = (vec![], vec![], vec![]);
    for p in parts {
        let corner = |c: &kofmi2_pak::body::Corner| SkinVertex { pos: c.pos, normal: c.normal, uv: c.uv, joints: c.joints, weights: c.weights, look: [0., 5., 1., 0.] };
        let vertices: Vec<_> = p.corners.iter().map(corner).collect();
        let solid = if p.soft { 0 } else { p.indices.len() };
        let model = r.skinned(&vertices, &p.indices, solid, [solid; 2], pictures[p.picture].clone());
        r.set_model_light(&model, Some(light));
        skins.push((model, p.loose));
        if p.loose.is_none() {
            faces.extend(p.indices.iter().map(|i| i + points.len() as u32));
            points.extend(vertices);
        }
    }
    if let Some((first, _)) = skins.first_mut() {
        r.set_shadow(first, &points, &faces);
    }
    skins
}

impl Drawn for Body {
    fn draw<'a>(&'a self, r: &Renderer, guest: &dyn Native, foreign: Option<&[Mat4]>, grow: Mat4, out: &mut Vec<&'a SkinnedModel>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        let loose = foreign.is_none() && guest.loose();
        let mut pose = foreign.map_or_else(|| guest.matrices(), <[_]>::to_vec);
        let hair = &mut *self.hair.borrow_mut();
        if foreign.is_some() {
            guest.drape(hair, &mut pose);
        } else {
            *hair = None;
        }
        let bones: Vec<_> = pose.iter().zip(guest.inverse_bind()).map(|(m, rest)| grow * *m * *rest).collect();
        for (skin, _) in self.skins.iter().filter(|s| s.1.is_none_or(|l| l == loose)) {
            r.update_bones(skin, &bones);
            out.push(skin);
        }
    }
    fn sheets(&self, guest: &dyn Native, eye: Vec3, target: Vec3, sheets: &mut Vec<Sheet>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        for q in guest.quads(&self.cells) {
            let Some(picture) = self.effects.get(q.picture) else { continue };
            let points = q.corners(eye, target).map(|(pos, uv)| StaticVertex { pos: pos.into(), uv, color: q.color, cell: [0.; 4], normal: [0.; 4] }).to_vec();
            let (covers, glows) = if q.glows { (vec![], points) } else { (points, vec![]) };
            sheets.push((picture.clone(), covers, glows, vec![]));
        }
    }
}

/// The faces of a part that lie.
fn lying(part: &Part) -> impl Iterator<Item = [Vec3; 3]> + '_ {
    let face = |f: &[u32; 3]| f.map(|i| Vec3::from(part.vertices[i as usize].pos));
    part.indices.as_chunks::<3>().0.iter().map(face).filter(|&f| flat(f))
}
pub fn flat([a, b, c]: [Vec3; 3]) -> bool {
    (b - a).cross(c - a).normalize_or_zero().y.abs() >= 0.5
}
/// Whether one of the faces is right under a point.
pub fn over(floors: &[[Vec3; 3]], p: Vec3) -> bool {
    floors.iter().any(|&[a, b, c]| {
        let side = |a: Vec3, b: Vec3| (b.xz() - a.xz()).perp_dot(p.xz() - a.xz());
        let s = [side(a, b), side(b, c), side(c, a)];
        (s.iter().all(|&s| s >= 0.) || s.iter().all(|&s| s <= 0.)) && {
            let n = (b - a).cross(c - a);
            (-0.02..0.3).contains(&(n.dot(p - a) / n.y))
        }
    })
}

/// `floors` are the solid ones.
fn vertices(part: &Part, holes: bool, floors: &[[Vec3; 3]]) -> Vec<StaticVertex> {
    // (its colours are of the picture as displayed)
    let still = |v: &kumite_sdk::scene::Vertex| {
        let [r, g, b, a] = v.color;
        let [r, g, b] = [r, g, b].map(|c| c.powf(2.2));
        StaticVertex { pos: v.pos, uv: v.uv, color: [r, g, b, a], cell: [0.; 4], normal: [0.; 4] }
    };
    let mut all: Vec<_> = part.vertices.iter().map(still).collect();
    let clear = part.surface != Surface::Scenery;
    if holes || clear {
        // (a floor may have a picture with holes too, or be seen through, and takes the shadows;
        // but the floor under a crack or a puddle has them already)
        for f in part.indices.as_chunks::<3>().0 {
            let at = f.map(|i| Vec3::from(all[i as usize].pos));
            if !flat(at) || clear && (part.moves() || over(floors, (at[0] + at[1] + at[2]) / 3.)) {
                f.iter().for_each(|i| all[*i as usize].cell = native::HOLES);
            }
        }
    }
    all
}

struct Pen;
impl native::Pen for Pen {
    fn hold(&self, at: Vec3) -> Vec3 {
        let p = at.xz().clamp_length_max(RADIUS);
        Vec3::new(p.x, at.y, p.y)
    }
}

struct Stage {
    model: Model,
    loops: Vec<String>,
    /// The parts that move, and whether each has holes.
    moving: Vec<(usize, bool)>,
    floors: Vec<[Vec3; 3]>,
}
impl native::Stage for Stage {
    fn pen(&self) -> Arc<dyn native::Pen> {
        Arc::new(Pen)
    }
    fn show(&mut self, r: &Renderer, scene: &mut Scene, look: &native::Look) {
        if self.moving.is_empty() {
            return;
        }
        self.model.play(&self.loops, look.tick);
        for &(n, holes) in &self.moving {
            r.update_mesh(&mut scene.statics[n], &vertices(&self.model.parts[n], holes, &self.floors));
        }
    }
    fn camera(&self, cam: &mut Camera, focus: Vec3) {
        cage::within_walls(cam, focus, |p| (p.xz().length() > WALLS).then_some(false));
    }
}

#[test]
fn a_crack_on_the_floor_leaves_the_shadow_to_the_floor() {
    let floor = [[Vec3::new(-1., 0., -1.), Vec3::new(1., 0., -1.), Vec3::new(0., 0., 1.)]];
    assert!(over(&floor, Vec3::new(0., 0.01, 0.)) && over(&floor, Vec3::ZERO));
    // beside it, below it, and a storey above
    assert!([Vec3::new(1., 0., 1.), Vec3::new(0., -0.1, 0.), Vec3::new(0., 3., 0.)].iter().all(|&p| !over(&floor, p)));
}
