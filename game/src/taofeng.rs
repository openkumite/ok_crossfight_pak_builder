//! Tao Feng's fighters and arenas as Cross-fight draws them: bodies whose clothes and skin tear, the pictures of their chi
//! attacks, and arenas with things that break when somebody flies into them.
use crate::{
    beast_arena::Sheet,
    cage,
    doa3::go_round,
    garouden::{cards, effects, seed},
    kofmi2::{flat, over},
    native::{self, Drawn, Native},
    norm, Camera,
};
use anyhow::{Context, Result};
use glam::{Mat4, Vec2, Vec3, Vec3Swizzles};
use kumite_sdk::{
    gpu::{self, Renderer, SkinVertex, SkinnedModel, StaticVertex, Texture},
    scene::{self, Surface},
};
use std::{cell::Cell, collections::HashMap, f32::consts::TAU, path::Path, sync::Arc};
use tao_feng_pak::{
    fight::guest::{Guest, Looks, Shape},
    model::{Model, Part},
    Arena, Index,
};
use tekken_pak::Scene;

/// Where its light comes from.
const LIGHT: Vec3 = Vec3::new(0.3, 0.85, 0.42);
/// Between a floor and its sky.
const FAR: [u8; 3] = [120, 160, 170];
/// The middle of each face in the picture of the select screen, and how wide a face is there.
const FACES: [(&str, [u32; 2]); 13] = [
    ("df", [264, 80]),
    ("di", [190, 72]),
    ("ex", [237, 50]),
    ("fa", [187, 50]),
    ("fp", [278, 88]),
    ("ft", [256, 75]),
    ("ge", [184, 60]),
    ("im", [235, 72]),
    ("jd", [250, 40]),
    ("ms", [230, 80]),
    ("va", [232, 66]),
    ("wg", [203, 104]),
    ("zy", [162, 45]),
];
const FACE: u32 = 144;

fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    kumite_fs::read(&dir.join(name)).with_context(|| name.to_owned())
}
fn index(dir: &Path) -> Result<Index> {
    Index::parse(&read(dir, "index.json")?)
}
/// `id` counts from 1.
fn arena<'a>(all: &'a Index, id: &str) -> Option<&'a Arena> {
    all.arenas.get(id.parse::<usize>().ok()?.checked_sub(1)?)
}
fn cut(dir: &Path, file: &str, [x, y, w, h]: [u32; 4]) -> Option<image::RgbaImage> {
    let picture = image::load_from_memory_with_format(&read(dir, file).ok()?, image::ImageFormat::Png).ok()?;
    Some(picture.crop_imm(x, y, w, h).into_rgba8())
}

pub struct Pack;

impl native::Pack for Pack {
    fn mark(&self) -> &'static str {
        "index.json"
    }
    fn roster(&self, dir: &Path) -> Result<(Vec<(String, usize)>, Vec<String>)> {
        let all = index(dir)?;
        let people = all.fighters.iter().map(|f| (f.name.clone(), f.models.len()));
        Ok((people.collect(), all.arenas.iter().map(|a| a.name.clone()).collect()))
    }
    fn player(&self, r: &Renderer, dir: &Path, choice: &str) -> Result<(Box<dyn Native>, Box<dyn Drawn>, String)> {
        let (name, outfit) = choice.split_once(':').unwrap_or((choice, "1"));
        let all = index(dir)?;
        let fighter = all.fighters.iter().find(|f| norm(&f.name) == norm(name)).context("unknown Tao Feng fighter")?;
        let costume = outfit.parse::<usize>()?.checked_sub(1).context("costumes begin at 1")?;
        let (guest, looks) = Guest::load(&|file: &str| read(dir, file), fighter, costume)?;
        Ok((Box::new(guest), Box::new(Body::new(r, dir, looks)?), fighter.name.clone()))
    }
    fn arena(&self, r: &Renderer, dir: &Path, id: &str) -> Result<(Scene, Box<dyn native::Stage>, String)> {
        let all = index(dir)?;
        let arena = arena(&all, id).context("unknown Tao Feng arena")?;
        let mut scene = Scene::empty(r, dir, None, Some(gpu::Shadow { toward: LIGHT, floor: 0., colour: Vec3::ZERO, alpha: Some(0.5), around: None }));
        let mut model = Model::arena(&|file: &str| read(dir, file), &arena.file, arena.middle)?;
        let holes: Vec<_> = model.pictures.iter().map(|p| p.0.pixels().any(|c| c[3] < 100)).collect();
        let pictures: Vec<_> = std::mem::take(&mut model.pictures).iter().map(|(p, _)| r.texture_smooth_tiled(p.width(), p.height(), p)).collect();
        let shown = |p: &&Part| p.surface == Surface::Scenery && !model.hidden.contains(&p.node);
        let floors: Vec<_> = model.parts.iter().filter(shown).flat_map(faces).map(|f| f.1).filter(|f| flat(*f)).collect();
        for part in &model.parts {
            let picture = part.looks[0];
            let points = vertices(part, holes[picture], &floors);
            let mut mesh = r.dynamic_mesh(&points, &part.indices, pictures[picture].clone());
            if model.hidden.contains(&part.node) {
                native::gone(r, &mut mesh, points.len());
            }
            scene.statics.push(match part.surface {
                Surface::Additive => mesh.blended(1),
                Surface::Translucent => mesh.blended(3),
                _ => mesh,
            });
        }
        let stage = Stage { model, holes, floors, stood: vec![], pen: Arc::new(Pen(arena.walk.clone())), sight: arena.sight.clone(), turn: Cell::new(0.) };
        Ok((scene, Box::new(stage), format!("Tao Feng · {}", arena.name)))
    }
    fn music(&self, dir: &Path, id: &str) -> Option<native::Song> {
        let song = &arena(&index(dir).ok()?, id)?.song.clone();
        Some(native::Song { file: format!("music/{song}.flac"), gain: 0.4, loop_at: 0. })
    }
    fn portrait(&self, dir: &Path, name: &str, _: usize) -> Option<image::RgbaImage> {
        let id = index(dir).ok()?.fighters.into_iter().find(|f| norm(&f.name) == norm(name))?.id;
        let [x, y] = FACES.iter().find(|f| f.0 == id)?.1.map(|c| c.saturating_sub(FACE / 2));
        cut(dir, &format!("pictures/{id}_0.png"), [x, y.min(256 - FACE), FACE, FACE])
    }
    fn arena_card(&self, dir: &Path, id: &str) -> Option<image::RgbaImage> {
        // (640 of its 1024 are the picture)
        cut(dir, &arena(&index(dir).ok()?, id)?.picture, [0, 0, 640, 256])
    }
}

/// (this game's colors are of the picture as displayed)
fn linear([r, g, b, a]: [f32; 4]) -> [f32; 4] {
    let [r, g, b] = [r, g, b].map(|c| c.max(0.).powf(2.2));
    [r, g, b, a]
}

/// How many ticks the guest tells of a blow.
const TOLD: f32 = 16.;
/// What a blow gives off, of the disc's common pictures. The game's own arrangement of them is in a compiled script; the
/// numbers of the flying sparks (100 a second for 0.2 seconds, 1.5-2 metres a second, each 0.1-0.2 seconds long) are of its
/// particle file "geist_doubleblades_enemyimpact", and the rest is this pak's.
fn blow(blocked: bool, heavy: bool) -> Vec<effects::Emitter> {
    let grow = if heavy { 1.5 } else { 1. };
    let one = |texture: &str, size: [f32; 2], color: [f32; 3], life: f32| effects::Emitter {
        kind: String::new(),
        texture: texture.into(),
        flags: ["Light", "RandAngle"].map(String::from).into(),
        time: 0.,
        lasts: 1.,
        generation: 60.,
        most: 1.,
        size: size.map(|s| s * grow),
        color: [color, [0.; 3]].concat(),
        life: [life; 2],
        place: [0.; 5],
        speed: [0.; 5],
        wind: [0.; 3],
    };
    let sparks = |texture: &str| effects::Emitter { lasts: 12., generation: 100., most: 0., life: [6., 12.], speed: [0., 0., 3., 3., 3.], ..one(texture, [14., 9.], [255.; 3], 0.) };
    if blocked {
        vec![one("blue_star_corona_02", [60., 130.], [255.; 3], 10.), one("explosiona_cloud", [15., 60.], [70., 80., 95.], 14.), sparks("blue_sparks")]
    } else {
        vec![one("corona_white_02", [40., 110.], [255., 225., 170.], 10.), one("explosiona_sparks", [20., 100.], [255., 220., 160.], 14.), sparks("spark02a")]
    }
}
/// How old the guest's spark is, whether it was guarded and heavy, from how it is drawn: its light goes out evenly, a
/// guarded one is blue, and a heavy one is wider.
fn told(color: [f32; 4], wide: f32) -> (f32, bool, bool) {
    let age = (TOLD * (1. - color[3])).round();
    (age, color[2] > color[0], wide / (0.6 + age / 12.) > 0.45)
}

struct Body {
    /// With the stages of damage each is for. The first ones cast the shadow of all.
    skins: Vec<(SkinnedModel, [bool; 4])>,
    /// The node of each bone, and from the bind pose to it.
    bones: Vec<(usize, Mat4)>,
    meshes: HashMap<String, Vec<scene::Vertex>>,
    /// To cover what is behind them, and to light it.
    effects: HashMap<String, [Arc<Texture>; 2]>,
    /// Light and heavy, then the same guarded.
    blows: [Vec<effects::Emitter>; 4],
}

impl Body {
    fn new(r: &Renderer, dir: &Path, looks: Looks) -> Result<Self> {
        let more = Some([(Vec3::new(0.24, 0.27, 0.36), Vec3::new(-0.6, 0.4, -0.66)), (Vec3::ZERO, Vec3::Y)]);
        let light = gpu::StageLight { ambient: Vec3::new(0.62, 0.62, 0.66), key: Vec3::new(0.55, 0.51, 0.46), toward: LIGHT, more, fill: Vec3::ZERO, material: Vec3::ONE, pulse: None };
        // (all skins are one here: each begins with this bone)
        let first: Vec<u16> = looks.skins.iter().scan(0, |n, s| Some(std::mem::replace(n, *n + s.len() as u16))).collect();
        let pictures: Vec<_> = looks.pictures.iter().map(|p| r.texture_smooth_tiled(p.width(), p.height(), p)).collect();
        let soft = |p: &Part| looks.pictures[p.looks[0]].pixels().any(|c| c[3] < 250);
        // hair seen through goes over the head it is on
        let mut parts: Vec<_> = looks.parts.iter().map(|p| (soft(p), p)).collect();
        parts.sort_by_key(|p| (p.0, p.1.looks));
        let mesh = |parts: &[(bool, &Part)]| {
            let (mut points, mut faces) = (vec![], vec![]);
            for (_, p) in parts {
                faces.extend(p.indices.iter().map(|i| i + points.len() as u32));
                points.extend(p.points.iter().zip(&p.joints).map(|(v, joints)| {
                    let [x, y, z, _] = v.normal;
                    let bone = |j: (usize, f32)| if j.1 > 0. { j.0 as u16 + first[p.skin] } else { 0 };
                    SkinVertex { pos: v.pos, normal: [x, y, z], uv: v.uv, joints: joints.map(bone), weights: joints.map(|j| j.1), look: [0., 5., 1., 0.] }
                }));
            }
            (points, faces)
        };
        let shadow = mesh(&parts);
        let mut skins = vec![];
        for (n, group) in parts.chunk_by(|a, b| (a.0, a.1.looks) == (b.0, b.1.looks)).enumerate() {
            let (points, faces) = mesh(group);
            let solid = if group[0].0 { 0 } else { faces.len() };
            let of = group[0].1.looks;
            for stage in (0..4).filter(|&s| !of[..s].contains(&of[s])) {
                let mut model = r.skinned(&points, &faces, solid, [solid; 2], pictures[of[stage]].clone());
                r.set_model_light(&model, Some(light));
                if n == 0 {
                    r.set_shadow(&mut model, &shadow.0, &shadow.1);
                }
                skins.push((model, of.map(|l| l == of[stage])));
            }
        }
        let blows = [(false, false), (false, true), (true, false), (true, true)].map(|(blocked, heavy)| blow(blocked, heavy));
        let mut sparks = HashMap::new();
        for e in blows.iter().flatten() {
            let file = format!("sparks/{}.png", e.texture);
            let picture = image::load_from_memory_with_format(&read(dir, &file)?, image::ImageFormat::Png)?.into_rgba8();
            sparks.insert(e.texture.clone(), picture);
        }
        let effects = looks.effects.into_iter().chain(sparks);
        let effects = effects
            .map(|(name, mut p)| {
                let covers = r.texture_smooth(p.width(), p.height(), &p);
                // (added light knows no alpha)
                p.pixels_mut().for_each(|c| *c = image::Rgba([c[0], c[1], c[2], 255].map(|v| (v as u32 * c[3] as u32 / 255) as u8)));
                (name, [covers, r.texture_smooth(p.width(), p.height(), &p)])
            })
            .collect();
        Ok(Self { skins, bones: looks.skins.concat(), meshes: looks.meshes, effects, blows })
    }
}

/// Two triangles: from corner to corner twice.
fn quad([a, b, c, d]: [Vec3; 4]) -> [(Vec3, [f32; 2]); 6] {
    let [a, b, c, d] = [(a, [0., 1.]), (b, [1., 1.]), (c, [1., 0.]), (d, [0., 0.])];
    [a, b, c, a, c, d]
}

impl Drawn for Body {
    fn draw<'a>(&'a self, r: &Renderer, guest: &dyn Native, foreign: Option<&[Mat4]>, grow: Mat4, out: &mut Vec<&'a SkinnedModel>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        let pose = foreign.map_or_else(|| guest.matrices(), <[_]>::to_vec);
        let bones: Vec<_> = self.bones.iter().map(|(node, bind)| grow * pose[*node] * *bind).collect();
        for (skin, _) in self.skins.iter().filter(|s| s.1[guest.damage()]) {
            r.update_bones(skin, &bones);
            out.push(skin);
        }
    }
    fn sheets(&self, guest: &dyn Native, eye: Vec3, _: Vec3, sheets: &mut Vec<Sheet>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        for e in guest.effects() {
            if let ("", Shape::Card(at, size)) = (e.picture.as_str(), &e.shape) {
                let (age, blocked, heavy) = told(e.color, size.x);
                let out = (eye - *at).normalize_or(Vec3::Z);
                let right = Vec3::Y.cross(out).normalize_or(Vec3::X);
                let specks = effects::specks(&self.blows[usize::from(blocked) * 2 + usize::from(heavy)], age, seed(*at));
                let picture = |name: &str| self.effects.get(name).map(|e| &e[1]);
                cards(&specks, *at + out * 0.15, [right, out.cross(right)], ((TOLD - age) / 4.).min(1.), picture, sheets);
                continue;
            }
            let Some([covers, glows]) = self.effects.get(&e.picture) else { continue };
            let color = linear(e.color);
            let point = |(pos, uv): (Vec3, [f32; 2])| StaticVertex { pos: pos.into(), uv, color, cell: [0.; 4], normal: [0.; 4] };
            let points: Vec<_> = match e.shape {
                Shape::Mesh("", place) => {
                    let corners = [Vec3::new(-1., 0., -1.), Vec3::new(1., 0., -1.), Vec3::new(1., 0., 1.), Vec3::new(-1., 0., 1.)];
                    quad(corners.map(|c| place.transform_point3(c))).map(point).into()
                }
                Shape::Mesh(name, place) => self.meshes.get(name).into_iter().flatten().map(|v| point((place.transform_point3(v.pos.into()), v.uv))).collect(),
                Shape::Card(at, size) => {
                    let out = (eye - at).normalize_or(Vec3::Z);
                    let right = Vec3::Y.cross(out).normalize_or(Vec3::X) * size.x;
                    let (at, up) = (at + out * 0.15, out.cross(right).normalize_or(Vec3::Y) * size.y);
                    quad([at - right - up, at + right - up, at + right + up, at - right + up]).map(point).into()
                }
                Shape::Beam(from, to, wide) => {
                    let side = (to - from).cross(eye - (from + to) / 2.).normalize_or(Vec3::X) * wide;
                    // (some pictures are light up to their edges, where a beam has to fade)
                    let dark = |p: (Vec3, [f32; 2])| StaticVertex { color: if p.1[0] == 0.5 { color } else { [0., 0., 0., color[3]] }, ..point(p) };
                    let half = |edge: Vec3, u: f32| quad([from, from + edge, to + edge, to]).map(|(p, uv)| dark((p, [if uv[0] == 0. { 0.5 } else { u }, uv[1]])));
                    [half(side, 1.), half(-side, 0.)].concat()
                }
            };
            sheets.push(if e.solid { (covers.clone(), points, vec![], vec![]) } else { (glows.clone(), vec![], points, vec![]) });
        }
    }
}

fn faces(part: &Part) -> impl Iterator<Item = ([usize; 3], [Vec3; 3])> + '_ {
    part.indices.as_chunks::<3>().0.iter().map(|f| {
        let f = f.map(|i| i as usize);
        (f, f.map(|i| Vec3::from(part.posed[i].pos)))
    })
}
/// `floors` are the solid ones.
fn vertices(part: &Part, holes: bool, floors: &[[Vec3; 3]]) -> Vec<StaticVertex> {
    let point = |v: &scene::Vertex| StaticVertex { pos: v.pos, uv: v.uv, color: linear(v.color), cell: [0.; 4], normal: [0.; 4] };
    let mut all: Vec<_> = part.posed.iter().map(point).collect();
    let clear = part.surface != Surface::Scenery;
    if holes || clear {
        // (a floor may have a picture with holes too, or be seen through, and takes the shadows; but the floor under a stain
        // has them already)
        for (f, at) in faces(part) {
            if !flat(at) || clear && over(floors, (at[0] + at[1] + at[2]) / 3.) {
                f.iter().for_each(|i| all[*i].cell = native::HOLES);
            }
        }
    }
    all
}

/// How far it is to the edge that way: `room` has the metres all around, from +z towards +x.
fn edge(room: &[f32], way: Vec2) -> f32 {
    let at = way.x.atan2(way.y).rem_euclid(TAU) / TAU * room.len() as f32;
    let i = at as usize;
    let [a, b] = [i, i + 1].map(|i| room[i % room.len()]);
    a + (b - a) * at.fract()
}

struct Pen(Vec<f32>);
impl native::Pen for Pen {
    fn hold(&self, at: Vec3) -> Vec3 {
        let p = at.xz().clamp_length_max(edge(&self.0, at.xz()));
        Vec3::new(p.x, at.y, p.y)
    }
}

/// So near and so fast (metres a tick, more than a run) one breaks what stands there.
const NEAR: f32 = 1.8;
const FAST: f32 = 0.08;

struct Stage {
    model: Model,
    /// Which pictures have holes, and the solid floors.
    holes: Vec<bool>,
    floors: Vec<[Vec3; 3]>,
    /// Where everyone stood in the last picture, and when.
    stood: Vec<(Vec3, u32)>,
    pen: Arc<Pen>,
    sight: Vec<f32>,
    /// How far the camera went round from a wall, in degrees.
    turn: Cell<f32>,
}
impl native::Stage for Stage {
    fn pen(&self) -> Arc<dyn native::Pen> {
        self.pen.clone()
    }
    fn show(&mut self, r: &Renderer, scene: &mut Scene, look: &native::Look) {
        let before = self.model.hidden.clone();
        for (at, (old, then)) in look.fighters.iter().zip(&self.stood) {
            let ticks = look.tick.saturating_sub(*then);
            // (a new round puts them back at once)
            let far = at.distance(*old);
            if ticks > 0 && far > FAST * ticks as f32 && far < 0.5 {
                self.model.smash(at.xz(), NEAR);
            }
        }
        self.stood = look.fighters.iter().map(|at| (*at, look.tick)).collect();
        for (mesh, part) in scene.statics.iter_mut().zip(&self.model.parts) {
            match [&before, &self.model.hidden].map(|h| h.contains(&part.node)) {
                [false, true] => native::gone(r, mesh, part.posed.len()),
                [true, false] => r.update_mesh(mesh, &vertices(part, self.holes[part.looks[0]], &self.floors)),
                _ => {}
            }
        }
    }
    fn camera(&self, cam: &mut Camera, focus: Vec3) {
        let out = |p: Vec3| p.xz().length() > edge(&self.sight, p.xz());
        go_round(cam, focus, &self.turn, |p| !out(p));
        cage::within_walls(cam, focus, |p| out(p).then_some(false));
        cam.background = Some(FAR);
    }
}

#[test]
fn the_edge_goes_round_without_a_jump() {
    let room = [4., 2., 3., 3.];
    assert_eq!([Vec2::Y, Vec2::X, Vec2::NEG_Y].map(|w| (edge(&room, w) * 100.).round()), [400., 200., 300.]);
    let turns: Vec<_> = (0..=720).map(|k| edge(&room, Vec2::from_angle(k as f32 * TAU / 720.))).collect();
    assert!(turns.windows(2).all(|w| (w[0] - w[1]).abs() < 0.02));
}

#[test]
fn a_blow_is_told_from_the_light_of_the_guest() {
    // (as `Guest::effects` draws it)
    for (age, blocked, heavy) in (0..16).flat_map(|a| [(a, false, false), (a, false, true), (a, true, false), (a, true, true)]) {
        let color = if blocked { [0.35, 0.55, 1.] } else { [1., 0.8, 0.35] };
        let wide = if heavy { 0.55 } else { 0.35 } * (0.6 + age as f32 / 12.);
        assert_eq!(told([color[0], color[1], color[2], 1. - age as f32 / 16.], wide), (age as f32, blocked, heavy));
        assert_eq!(effects::specks(&blow(blocked, heavy), 0., 1).len(), 3);
    }
}
