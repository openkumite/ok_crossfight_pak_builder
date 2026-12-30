//! Street Fighter EX3's fighters and arenas as Cross-fight draws them: bodies of stiff parts on their bones, with weapons
//! that are in the hand only at times, and arenas built to be seen from one side.
use crate::{
    beast_arena::Sheet,
    native::{self, Drawn, Native},
    norm,
};
use anyhow::{Context, Result};
use glam::{Mat4, Vec2, Vec3, Vec3Swizzles};
use kumite_sdk::gpu::{self, Renderer, SkinVertex, SkinnedModel, StaticVertex, Texture};
use ok_sfex3_fight::{
    fx::{self, Picture},
    guest::Guest,
    model::{Group, Model},
    Fighter,
};
use serde::Deserialize;
use std::{collections::HashMap, path::Path, sync::Arc};
use tekken_pak::Scene;

/// Where its light comes from.
const LIGHT: Vec3 = Vec3::new(-0.35, 0.84, 0.42);
/// How far the view turns either way before the open side of an arena shows.
const TURN: f32 = 0.07;
/// How far from the middle the camera goes with the fighters, for the same.
const SLIDE: f32 = 1.7;
/// How much wider than on the disc the far end of an arena is: its painting ends where the disc's own narrower view did.
const WIDER: f32 = 0.3;
/// Their names here, as the game gives them none, in the disc's order, and how far one may go from the middle: to the
/// sides, back and ahead. Past that a rock is in the way, or there is nothing to see behind.
const ARENAS: [(&str, [f32; 3]); 13] = [
    ("Waterfall", [1.9, 1., 1.8]),
    ("Forest", [2.8, 2., 1.5]),
    ("Temple", [2.8, 2., 2.5]),
    ("Ruins", [2.8, 2.5, 1.5]),
    ("Dragon Gate", [2.8, 2., 2.5]),
    ("Palace", [2.8, 2.5, 1.]),
    ("Shipwreck", [2.8, 2., 1.]),
    ("Autumn Forest", [2.8, 2., 1.5]),
    ("Temple in Snow", [2.8, 2., 2.5]),
    ("Overgrown Ruins", [2.8, 2.5, 1.5]),
    ("Stone Terrace", [2.8, 2.5, 2.5]),
    ("Palace at Night", [2.8, 2.5, 1.]),
    ("Vaults", [2.8, 2.5, 1.5]),
];

#[derive(Deserialize)]
struct Person {
    name: String,
    id: String,
    costumes: usize,
    effects: Vec<String>,
}
#[derive(Deserialize)]
struct Catalog {
    fighters: Vec<Person>,
    arenas: Vec<String>,
}

fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    kumite_fs::read(&dir.join(name)).with_context(|| name.to_owned())
}
fn catalog(dir: &Path) -> Result<Catalog> {
    Ok(serde_json::from_slice(&read(dir, "manifest.json")?)?)
}
fn png(data: &[u8]) -> Result<image::RgbaImage> {
    Ok(image::load_from_memory_with_format(data, image::ImageFormat::Png)?.into_rgba8())
}
/// `id` counts from 1.
fn number(id: &str) -> Option<usize> {
    id.parse::<usize>().ok()?.checked_sub(1).filter(|n| *n < ARENAS.len())
}

pub struct Pack;

impl native::Pack for Pack {
    fn mark(&self) -> &'static str {
        "manifest.json"
    }
    fn roster(&self, dir: &Path) -> Result<(Vec<(String, usize)>, Vec<String>)> {
        let people = catalog(dir)?.fighters.into_iter().map(|f| (f.name, f.costumes));
        Ok((people.collect(), ARENAS.map(|a| a.0.into()).into()))
    }
    fn player(&self, r: &Renderer, dir: &Path, choice: &str) -> Result<(Box<dyn Native>, Box<dyn Drawn>, String)> {
        let (name, outfit) = choice.split_once(':').unwrap_or((choice, "1"));
        let person = catalog(dir)?.fighters.into_iter().find(|f| norm(&f.name) == norm(name)).context("unknown Street Fighter EX3 fighter")?;
        let costume = outfit.parse::<usize>()?.checked_sub(1).filter(|c| *c < person.costumes).context("no such costume")?;
        let id = &person.id;
        let file = |end: &str| read(dir, &format!("sfex3/fighters/{id}{end}"));
        let guest = Guest::load(Arc::new(Fighter::read(&file(".json")?, &file(".poses")?)?));
        let model = Model::read(&file(&format!("_{costume}.model"))?, true)?;
        let picture = |file: &str| Ok::<_, anyhow::Error>(texture(r, &png(&read(dir, &format!("sfex3/effects/{file}.png"))?)?));
        let effects = fx::files(id).into_iter().map(|n| Ok((n, picture(n)?))).collect::<Result<_>>()?;
        let ball = person.effects.first().map(|n| Model::read(&read(dir, &format!("sfex3/effects/{id}_{n}.model"))?, true)).transpose()?;
        let own = ball.iter().flat_map(|b| &b.pictures).map(|p| Ok(texture(r, &png(p)?))).collect::<Result<_>>()?;
        Ok((Box::new(guest), Box::new(Body { skins: skins(r, &model)?, ball, own, effects }), person.name))
    }
    fn arena(&self, r: &Renderer, dir: &Path, id: &str) -> Result<(Scene, Box<dyn native::Stage>, String)> {
        let n = number(id).context("unknown Street Fighter EX3 arena")?;
        let file = catalog(dir)?.arenas.get(n).context("no such arena")?.clone();
        let model = Model::read(&read(dir, &format!("sfex3/arenas/{file}.model"))?, false)?;
        let mut scene = Scene::empty(r, dir, None, Some(gpu::Shadow { toward: LIGHT, floor: 0., colour: Vec3::ZERO, alpha: Some(0.5), around: None }));
        let pictures = textures(r, &model)?;
        let mut parts: Vec<Part> = vec![];
        // (the smoke about the dragon is there once for the game to place, and stands in the middle)
        for g in model.groups.iter().filter(|g| file != "04" || g.part < 5000) {
            let cover = pictures[g.picture].1;
            let k = parts.iter().position(|p| (p.picture, p.cover) == (g.picture, cover)).unwrap_or_else(|| {
                parts.push(Part { picture: g.picture, cover, points: vec![], faces: vec![] });
                parts.len() - 1
            });
            let part = &mut parts[k];
            let base = part.points.len() as u32;
            part.points.extend(vertices(g).map(|mut v| {
                v.pos[0] *= 1. + WIDER * ((-v.pos[2] - 4.) / 8.).clamp(0., 1.);
                v
            }));
            part.faces.extend(g.faces.iter().map(|i| i + base));
        }
        // What is seen through goes over the rest.
        parts.sort_by_key(|p| p.cover);
        for p in &parts {
            let mesh = r.dynamic_mesh(&p.points, &p.faces, pictures[p.picture].0.clone());
            scene.statics.push(if p.cover == Cover::Soft { mesh.blended(3) } else { mesh });
        }
        let parts = parts.into_iter().map(|p| p.points).collect();
        Ok((scene, Box::new(Stage { pen: Pen(ARENAS[n].1), parts, turned: (Vec2::X, Vec2::ZERO) }), format!("Street Fighter EX3 · {}", ARENAS[n].0)))
    }
    fn music(&self, _: &Path, id: &str) -> Option<native::Song> {
        Some(native::Song { file: format!("sfex3/music/{}.flac", number(id)?), gain: 0.42, loop_at: 0. })
    }
    fn portrait(&self, dir: &Path, name: &str, _: usize) -> Option<image::RgbaImage> {
        let person = catalog(dir).ok()?.fighters.into_iter().find(|f| norm(&f.name) == norm(name))?;
        // (the disc keeps its pictures bottom row first, and so does the pack)
        png(&read(dir, &format!("sfex3/faces/{}.png", person.id)).ok()?).ok().map(|p| image::imageops::flip_vertical(&p))
    }
    fn arena_card(&self, _: &Path, _: &str) -> Option<image::RgbaImage> {
        None
    }
}

fn texture(r: &Renderer, p: &image::RgbaImage) -> Arc<Texture> {
    r.texture_smooth_tiled(p.width(), p.height(), p)
}
/// How a picture covers what is behind.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Cover {
    /// Or with holes.
    Solid,
    Soft,
}
/// A model's pictures, and how they cover, told from how much of each is quite solid, or not at all: one with nothing
/// solid says how much it shines instead, unless `clear` it is seen through.
fn textures(r: &Renderer, model: &Model) -> Result<Vec<(Arc<Texture>, Cover)>> {
    let clear = |n: usize| model.groups.iter().any(|g| g.picture == n && g.clear[1] == 2);
    let one = |(n, p): (usize, &Vec<u8>)| {
        let mut p = png(p)?;
        let solid = p.pixels().filter(|c| c[3] >= 200).count() as f32 / p.pixels().len().max(1) as f32;
        let cover = if clear(n) || solid > 0. && solid < 0.06 { Cover::Soft } else { Cover::Solid };
        if cover == Cover::Solid && solid == 0. {
            p.pixels_mut().for_each(|c| c[3] = 255);
        }
        Ok((texture(r, &p), cover))
    };
    model.pictures.iter().enumerate().map(one).collect()
}

struct Body {
    /// With the disc's number of what is only at times in the hand. The first casts the shadow of all.
    skins: Vec<(SkinnedModel, usize)>,
    /// What they throw, with its pictures.
    ball: Option<Model>,
    own: Vec<Arc<Texture>>,
    effects: HashMap<&'static str, Arc<Texture>>,
}

fn skins(r: &Renderer, model: &Model) -> Result<Vec<(SkinnedModel, usize)>> {
    let more = Some([(Vec3::new(0.2, 0.24, 0.34), Vec3::new(0.5, 0.4, -0.75)), (Vec3::ZERO, Vec3::Y)]);
    let light = gpu::StageLight { ambient: Vec3::new(0.62, 0.61, 0.64), key: Vec3::new(0.6, 0.56, 0.5), toward: LIGHT, more, fill: Vec3::ZERO, material: Vec3::ONE, pulse: None };
    let pictures = textures(r, model)?;
    // What is seen through goes over what is behind.
    let mut groups: Vec<_> = model.groups.iter().collect();
    groups.sort_by_key(|g| g.clear[1] == 3);
    let (mut skins, mut points, mut faces) = (vec![], vec![], vec![]);
    for g in groups {
        let corner = |p: &ok_sfex3_fight::model::Point| SkinVertex {
            pos: p.pos.into(),
            normal: p.normal.into(),
            uv: p.uv,
            joints: [p.joint as u16, 0, 0, 0],
            weights: [1., 0., 0., 0.],
            look: [0., 5., 1., 0.],
        };
        let vertices: Vec<_> = g.points.iter().map(corner).collect();
        let solid = if g.clear[1] == 3 { 0 } else { g.faces.len() };
        let skin = r.skinned(&vertices, &g.faces, solid, [solid; 2], pictures[g.picture].0.clone());
        r.set_model_light(&skin, Some(light));
        skins.push((skin, g.part));
        if g.part < 100 {
            faces.extend(g.faces.iter().map(|i| i + points.len() as u32));
            points.extend(vertices);
        }
    }
    r.set_shadow(&mut skins.first_mut().context("a fighter without a body")?.0, &points, &faces);
    Ok(skins)
}

impl Drawn for Body {
    fn draw<'a>(&'a self, r: &Renderer, guest: &dyn Native, foreign: Option<&[Mat4]>, grow: Mat4, out: &mut Vec<&'a SkinnedModel>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        let pose = foreign.map_or_else(|| guest.matrices(), <[_]>::to_vec);
        let bones: Vec<_> = pose.iter().map(|m| grow * *m).collect();
        for (skin, _) in self.skins.iter().filter(|s| guest.holds(s.1)) {
            r.update_bones(skin, &bones);
            out.push(skin);
        }
    }
    fn sheets(&self, guest: &dyn Native, eye: Vec3, target: Vec3, sheets: &mut Vec<Sheet>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        for g in fx::glows(guest, self.ball.as_ref(), eye, target) {
            let picture = match g.picture {
                Picture::Own(n) => self.own.get(n),
                Picture::File(name) => self.effects.get(name),
            };
            let Some(picture) = picture else { continue };
            let corner = |(pos, uv, [r, g, b]): (Vec3, _, [f32; 3])| StaticVertex { pos: pos.into(), uv, color: [r, g, b, 1.], cell: [0.; 4], normal: [0.; 4] };
            sheets.push((picture.clone(), vec![], g.corners.into_iter().map(corner).collect(), vec![]));
        }
    }
}

struct Part {
    picture: usize,
    cover: Cover,
    points: Vec<StaticVertex>,
    faces: Vec<u32>,
}

fn vertices(g: &Group) -> impl Iterator<Item = StaticVertex> + '_ {
    g.points.iter().map(move |p| {
        // (its colours are of the picture as displayed)
        let [r, g, b, a] = p.colour;
        let [r, g, b] = [r, g, b].map(|c| c.powf(2.2));
        // (what lies takes the shadows, and nothing with holes would)
        let cell = if p.normal.y.abs() < 0.5 { native::HOLES } else { [0.; 4] };
        StaticVertex { pos: p.pos.into(), uv: p.uv, color: [r, g, b, a], cell, normal: [0.; 4] }
    })
}

#[derive(Clone)]
struct Pen([f32; 3]);
impl native::Pen for Pen {
    fn view(&self, axis: Vec3) -> Option<Vec3> {
        let turn = axis.z.atan2(axis.x).clamp(-TURN, TURN);
        Some(Vec3::new(turn.cos(), 0., turn.sin()))
    }
    fn hold(&self, at: Vec3) -> Vec3 {
        let [side, back, front] = self.0;
        Vec3::new(at.x.clamp(-side, side), at.y, at.z.clamp(-back, front))
    }
}

struct Stage {
    pen: Pen,
    parts: Vec<Vec<StaticVertex>>,
    /// How it is turned now, and about where.
    turned: (Vec2, Vec2),
}
impl native::Stage for Stage {
    fn camera(&self, cam: &mut crate::Camera, _focus: Vec3) {
        // (one that poses or throws has the camera about them, wherever they are)
        if self.turned.1 == Vec2::ZERO {
            let back = cam.eye.x.clamp(-SLIDE, SLIDE) - cam.eye.x;
            (cam.eye.x, cam.target.x) = (cam.eye.x + back, cam.target.x + back);
        }
    }
    fn pen(&self) -> Arc<dyn native::Pen> {
        Arc::new(self.pen.clone())
    }
    /// What poses alone and throws have cameras of their own: past the limit the arena turns with them.
    fn show(&mut self, r: &Renderer, scene: &mut Scene, look: &native::Look) {
        let (right, middle) = ((look.target - look.eye).cross(Vec3::Y).with_y(0.).normalize_or(Vec3::X), look.about.xz());
        let turn = right.xz().rotate(native::Pen::view(&self.pen, right).unwrap_or(right).xz() * Vec2::new(1., -1.));
        let turned = if turn.x > 0.9999 { (Vec2::X, Vec2::ZERO) } else { (turn, middle) };
        if turned == self.turned {
            return;
        }
        self.turned = turned;
        let (turn, middle) = turned;
        for (mesh, points) in scene.statics.iter_mut().zip(&self.parts) {
            let mut points = points.clone();
            for v in &mut points {
                let at = turn.rotate(Vec2::new(v.pos[0], v.pos[2]) - middle) + middle;
                (v.pos[0], v.pos[2]) = (at.x, at.y);
            }
            r.update_mesh(mesh, &points);
        }
    }
}
