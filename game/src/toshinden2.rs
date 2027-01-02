//! Battle Arena Toshinden 2's fighters and arenas as Cross-fight draws them: bodies of stiff parts, and a square ring in
//! the middle of a sky.
use crate::{
    beast_arena::Sheet,
    native::{self, Drawn, Native},
    norm, Camera,
};
use anyhow::{Context, Result};
use glam::{Mat4, Vec3, Vec3Swizzles};
use kumite_sdk::gpu::{self, Renderer, SkinVertex, SkinnedModel, StaticVertex, Texture};
use ok_toshinden2_fight::{
    guest::Guest,
    model::{Blend, Model},
    Fighter, Manifest,
};
use std::{path::Path, sync::Arc};
use tekken_pak::Scene;

/// Where its light comes from.
const LIGHT: Vec3 = Vec3::new(-0.35, 0.84, 0.42);
/// How far from the middle the ring ends on each side: past it one falls.
pub const EDGE: f32 = 7.76;
const COSTUMES: usize = 4;

fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    kumite_fs::read(&dir.join(name)).with_context(|| name.to_owned())
}
fn catalog(dir: &Path) -> Result<Manifest> {
    Ok(serde_json::from_slice(&read(dir, "manifest.json")?)?)
}
fn png(data: &[u8]) -> Result<image::RgbaImage> {
    Ok(image::load_from_memory_with_format(data, image::ImageFormat::Png)?.into_rgba8())
}
fn fighter(c: &Manifest, name: &str) -> Option<usize> {
    c.fighters.iter().position(|f| norm(&f.name) == norm(name))
}
/// `id` counts from 1.
fn number(c: &Manifest, id: &str) -> Option<usize> {
    id.parse::<usize>().ok()?.checked_sub(1).filter(|n| *n < c.arenas.len())
}

pub struct Pack;

impl native::Pack for Pack {
    fn mark(&self) -> &'static str {
        "manifest.json"
    }
    fn roster(&self, dir: &Path) -> Result<(Vec<(String, usize)>, Vec<String>)> {
        let c = catalog(dir)?;
        Ok((c.fighters.into_iter().map(|f| (f.name, COSTUMES)).collect(), c.arenas.into_iter().map(|a| a.name).collect()))
    }
    fn player(&self, r: &Renderer, dir: &Path, choice: &str) -> Result<(Box<dyn Native>, Box<dyn Drawn>, String)> {
        let (name, outfit) = choice.split_once(':').unwrap_or((choice, "1"));
        let c = catalog(dir)?;
        let id = fighter(&c, name).context("unknown Toshinden 2 fighter")?;
        let person = &c.fighters[id];
        let cloth = outfit.parse::<usize>()?.checked_sub(1).and_then(|n| person.textures.get(n)).context("no such costume")?;
        let data = Fighter::read(&c, id, &read(dir, &person.file)?)?;
        let picture = |p: &image::RgbaImage| r.texture_smooth(p.width(), p.height(), p);
        let skins = skins(r, &data, &png(&read(dir, cloth)?)?)?;
        let puffs = person.sprites.iter().map(|s| s.as_ref().map(|s| Ok((picture(&png(&read(dir, &s.file)?)?), s.add))).transpose()).collect::<Result<_>>()?;
        let sparks = picture(&png(&read(dir, "textures/sheets/effect0.png")?)?);
        let guest = Guest::load(Arc::new(data));
        let hidden = hidden(&guest);
        Ok((Box::new(guest), Box::new(Body { hidden, skins, puffs, sparks }), person.name.clone()))
    }
    fn arena(&self, r: &Renderer, dir: &Path, id: &str) -> Result<(Scene, Box<dyn native::Stage>, String)> {
        let c = catalog(dir)?;
        let arena = &c.arenas[number(&c, id).context("unknown Toshinden 2 arena")?];
        let model = Model::read(&read(dir, &arena.file)?)?;
        let mut scene = Scene::empty(r, dir, None, Some(gpu::Shadow { toward: LIGHT, floor: 0., colour: Vec3::ZERO, alpha: Some(0.5), around: None }));
        let tiled = |p: image::RgbaImage| r.texture_smooth_tiled(p.width(), p.height(), &p);
        let (walls, sky) = (tiled(png(&read(dir, &arena.texture)?)?), tiled(png(model.sky.as_ref().context("an arena without a sky")?)?));
        let mut groups: Vec<_> = model.groups.iter().collect();
        // (what is seen through goes over the rest)
        groups.sort_by_key(|g| matches!(g.blend, Blend::Half | Blend::Add));
        for g in groups {
            let far = g.blend == Blend::Backdrop;
            let point = |p: &ok_toshinden2_fight::model::Point| {
                let [r, g, b, a] = p.colour;
                // (only the floor takes the shadows)
                let cell = if p.pos.y.abs() < 0.02 { [0.; 4] } else { native::HOLES };
                StaticVertex { pos: p.pos.into(), uv: p.uv, color: [r, g, b, a], cell, normal: [0.; 4] }
            };
            let mut points: Vec<_> = g.points.iter().map(point).collect();
            let mut faces = g.faces.clone();
            if far {
                lids(&mut points, &mut faces);
            }
            if g.blend == Blend::Half {
                points.iter_mut().for_each(|p| p.color[3] = 0.5);
            }
            let mesh = r.static_mesh(&points, &faces, if far { sky.clone() } else { walls.clone() });
            scene.statics.push(match g.blend {
                Blend::Half => mesh.blended(3),
                Blend::Add => mesh.blended(1),
                Blend::Solid | Blend::Backdrop => mesh,
            });
        }
        let low = model.groups.iter().filter(|g| g.blend != Blend::Backdrop).flat_map(|g| g.faces.as_chunks::<3>().0.iter().map(|f| [0, 1, 2].map(|i| g.points[f[i] as usize].pos)));
        let low = low.filter(|t| t.iter().all(|p| p.y < -1.)).collect();
        Ok((scene, Box::new(Stage(Arc::new(Pen(low)))), format!("Toshinden 2 · {}", arena.name)))
    }
    fn music(&self, dir: &Path, id: &str) -> Option<native::Song> {
        let c = catalog(dir).ok()?;
        // shortcut: which tune is whose is not known; they are in the disc's order
        let tune = c.music.get(number(&c, id)?)?;
        Some(native::Song { file: tune.file.clone(), gain: 0.42, loop_at: 0. })
    }
    fn portrait(&self, dir: &Path, name: &str, _: usize) -> Option<image::RgbaImage> {
        let n = fighter(&catalog(dir).ok()?, name)? as u32;
        let all = png(&read(dir, "textures/sheets/pselect.png").ok()?).ok()?;
        // (a face fills the middle of its picture, which is twice as wide as it is high)
        Some(image::imageops::crop_imm(&all, n % 2 * 64 + 16, n / 2 * 32, 32, 32).to_image())
    }
    fn arena_card(&self, dir: &Path, id: &str) -> Option<image::RgbaImage> {
        let c = catalog(dir).ok()?;
        let model = Model::read(&read(dir, &c.arenas[number(&c, id)?].file).ok()?).ok()?;
        // (its row 256 is at the height of the eyes)
        Some(image::imageops::crop_imm(&png(&model.sky?).ok()?, 0, 60, 341, 256).to_image())
    }
}

/// Closes a sky overhead and underfoot: it ends 25 degrees off the horizon.
fn lids(points: &mut Vec<StaticVertex>, faces: &mut Vec<u32>) {
    let ends = points.iter().fold([f32::MAX, f32::MIN], |[a, b], p| [a.min(p.pos[1]), b.max(p.pos[1])]);
    let mut more = vec![];
    for t in faces.as_chunks::<3>().0 {
        for (end, up) in ends.into_iter().zip([-1., 1.]) {
            let edge: Vec<_> = t.iter().copied().filter(|&i| (points[i as usize].pos[1] - end).abs() < 0.01).collect();
            if let [a, b] = edge[..] {
                let n = points.len() as u32;
                points.push(StaticVertex { pos: [0., end + up * 30., 0.], ..points[a as usize] });
                more.extend([a, b, n, b, a, n]);
            }
        }
    }
    faces.extend(more);
}

struct Body {
    /// Joints of what shows in some of their own motions only, as the Master's blades of light.
    hidden: Vec<usize>,
    /// The first casts the shadow of all.
    skins: Vec<SkinnedModel>,
    /// What they throw, eight pictures beside each other, and whether it shines.
    puffs: Vec<Option<(Arc<Texture>, bool)>>,
    sparks: Arc<Texture>,
}

fn skins(r: &Renderer, data: &Fighter, cloth: &image::RgbaImage) -> Result<Vec<SkinnedModel>> {
    let more = Some([(Vec3::new(0.2, 0.24, 0.34), Vec3::new(0.5, 0.4, -0.75)), (Vec3::ZERO, Vec3::Y)]);
    let light = gpu::StageLight { ambient: Vec3::new(0.62, 0.61, 0.64), key: Vec3::new(0.6, 0.56, 0.5), toward: LIGHT, more, fill: Vec3::ZERO, material: Vec3::ONE, pulse: None };
    // (the dye is of light, the picture as displayed)
    let dyed = |through: bool, dye: Vec3| {
        let k = dye.powf(1. / 2.2).to_array();
        let mut p = cloth.clone();
        for p in p.pixels_mut() {
            (0..3).for_each(|c| p[c] = (f32::from(p[c]) * k[c]) as u8);
            p[3] /= if through { 2 } else { 1 };
        }
        r.texture(p.width(), p.height(), &p)
    };
    // one for each colour the faces are dyed with, and what is seen through last
    let mut parts: Vec<(bool, Vec3, Vec<SkinVertex>)> = vec![];
    for g in &data.model.groups {
        let through = g.blend != Blend::Solid;
        for f in g.faces.as_chunks::<3>().0 {
            let [red, green, blue, _] = g.points[f[0] as usize].colour;
            let dye = Vec3::new(red, green, blue);
            let k = parts.iter().position(|p| (p.0, p.1) == (through, dye)).unwrap_or_else(|| {
                parts.push((through, dye, vec![]));
                parts.len() - 1
            });
            parts[k].2.extend(f.map(|i| {
                let p = &g.points[i as usize];
                let (joint, at) = data.body.local(p.node, p.pos);
                let normal = data.body.local(p.node, p.pos + p.normal).1 - at;
                SkinVertex { pos: at.into(), normal: normal.normalize_or(Vec3::Y).into(), uv: p.uv, joints: [joint as u16, 0, 0, 0], weights: [1., 0., 0., 0.], look: [0., 5., 1., 0.] }
            }));
        }
    }
    parts.sort_by_key(|p| p.0);
    let all: Vec<_> = parts.iter().filter(|p| !p.0).flat_map(|p| p.2.iter().copied()).collect();
    let mut skins: Vec<_> = parts
        .iter()
        .map(|(through, dye, points)| {
            let faces: Vec<_> = (0..points.len() as u32).collect();
            let from = if *through { 0 } else { faces.len() };
            let skin = r.skinned(points, &faces, from, [from; 2], dyed(*through, *dye));
            r.set_model_light(&skin, Some(light));
            skin
        })
        .collect();
    r.set_shadow(skins.first_mut().context("a fighter without a body")?, &all, &(0..all.len() as u32).collect::<Vec<_>>());
    Ok(skins)
}

/// The joints of what does not show as they stand.
fn hidden(guest: &Guest) -> Vec<usize> {
    guest.matrices().iter().enumerate().filter(|(_, m)| m.x_axis.length() < 0.01).map(|(j, _)| j).collect()
}

impl Drawn for Body {
    fn draw<'a>(&'a self, r: &Renderer, guest: &dyn Native, foreign: Option<&[Mat4]>, grow: Mat4, out: &mut Vec<&'a SkinnedModel>) {
        let mut pose = foreign.map_or_else(|| guest.matrices(), <[_]>::to_vec);
        if foreign.is_some() {
            for &j in &self.hidden {
                if let Some(m) = pose.get_mut(j) {
                    *m *= Mat4::from_scale(Vec3::splat(1e-4));
                }
            }
        }
        let bones: Vec<_> = pose.iter().map(|m| grow * *m).collect();
        for skin in &self.skins {
            r.update_bones(skin, &bones);
            out.push(skin);
        }
    }
    fn sheets(&self, guest: &dyn Native, eye: Vec3, target: Vec3, sheets: &mut Vec<Sheet>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        let ahead = (target - eye).normalize_or(Vec3::NEG_Z);
        let side = ahead.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = side.cross(ahead);
        // `cell`: from the left, from the top, how wide and how high, all of the whole picture
        let quad = |at: Vec3, wide: f32, [x, y, w, h]: [f32; 4]| {
            [(-1., 1.), (1., 1.), (1., -1.), (-1., 1.), (1., -1.), (-1., -1.)].map(|(a, b)| StaticVertex {
                pos: (at + (side * a + up * b) * wide / 2.).into(),
                uv: [x + w * (a + 1.) / 2., y + h * (1. - b) / 2.],
                color: [1.; 4],
                cell: [0.; 4],
                normal: [0.; 4],
            })
        };
        for p in guest.puffs() {
            let Some((picture, add)) = self.puffs.get(p.sprite).and_then(Option::as_ref) else { continue };
            let points = quad(p.at, p.size, [p.cell as f32 / 8., 0., 1. / 8., 1.]).to_vec();
            sheets.push(if *add { (picture.clone(), vec![], points, vec![]) } else { (picture.clone(), points, vec![], vec![]) });
        }
        // The sheet has each burst in 32 dots, two rows of four of which two and two follow each other, and all of them
        // again to the right in other colours.
        let mut points = vec![];
        let mut burst = |at: Vec3, wide: f32, [x, y]: [u32; 2], frame: u32| {
            let cell = [x + frame / 4 * 2 + frame % 2, y + frame / 2 % 2];
            points.extend(quad(at - ahead * 0.3, wide, [cell[0] as f32 / 32., cell[1] as f32 / 32., 1. / 32., 1. / 32.]));
        };
        if let Some(s) = guest.spark() {
            let (from, wide) = match (s.blocked, s.weight) {
                (true, _) => ([12, 2], 0.7),
                (_, 0) => ([0, 0], 0.7),
                (_, 1) => ([0, 0], 1.),
                _ => ([0, 4], 1.3),
            };
            burst(s.at, wide, from, s.age / 2);
        }
        if let Some(age) = guest.flash() {
            burst(guest.middle(), 2.4, [4, 4], age / 3);
        }
        if !points.is_empty() {
            sheets.push((self.sparks.clone(), vec![], points, vec![]));
        }
    }
}

/// The faces of an arena that lie lower than its ring.
struct Pen(Vec<[Vec3; 3]>);
impl native::Pen for Pen {
    fn below(&self, at: Vec3) -> Option<f32> {
        let under = |t: &[Vec3; 3]| {
            let [a, b, c] = t.map(|p| p.xz() - at.xz());
            let [u, v, w] = [b.perp_dot(c), c.perp_dot(a), a.perp_dot(b)];
            let all = u + v + w;
            (all.abs() > 1e-6 && [u, v, w].iter().all(|s| s * all >= 0.)).then(|| (t[0].y * u + t[1].y * v + t[2].y * w) / all)
        };
        self.0.iter().filter_map(under).filter(|&y| y < at.y + 0.05).max_by(f32::total_cmp)
    }
    fn hold(&self, at: Vec3) -> Vec3 {
        at
    }
}

struct Stage(Arc<Pen>);
impl native::Stage for Stage {
    fn pen(&self) -> Arc<dyn native::Pen> {
        self.0.clone()
    }
    fn show(&mut self, _: &Renderer, _: &mut Scene, _: &native::Look) {}
    fn camera(&self, cam: &mut Camera, _focus: Vec3) {
        // (the ring lies there in every arena)
        cam.eye.y = cam.eye.y.max(0.15);
    }
}

#[test]
fn the_ground_under_a_ring_stops_a_fall() {
    use native::Pen as _;
    let pen = Pen(vec![[Vec3::new(0., -2., 0.), Vec3::new(4., -2., 0.), Vec3::new(0., -2., 4.)]]);
    assert_eq!([Vec3::ONE, Vec3::new(3., 0., 3.), Vec3::new(1., -3., 1.)].map(|at| pen.below(at)), [Some(-2.), None, None]);
}

#[cfg(test)]
#[test]
#[ignore = "needs converted Battle Arena Toshinden 2 in OPENKUMITE_ASSETS"]
fn blades_of_light_are_hidden_in_other_games_motions() -> Result<()> {
    let root = std::path::PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let (dir, c) = (root.join("packs/toshinden2"), catalog(&root.join("packs/toshinden2"))?);
    for (id, person) in c.fighters.iter().enumerate() {
        let guest = Guest::load(Arc::new(Fighter::read(&c, id, &read(&dir, &person.file)?)?));
        let count = match &*person.name {
            "Master" => 2,
            "Chaos" => 1,
            _ => 0,
        };
        anyhow::ensure!(hidden(&guest).len() == count, "{}: {:?}", person.name, hidden(&guest));
    }
    Ok(())
}
