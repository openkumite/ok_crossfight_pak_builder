//! Budokai 3's fighters and arenas as Cross-fight draws them: a body for each form, energy as lit pictures, and arenas with
//! a far sky about a round place to fight.
use crate::{
    beast_arena::Sheet,
    lips::Jaw,
    native::{self, Drawn, Native},
    norm, Camera,
};
use anyhow::{ensure, Context, Result};
use budokai3_pak::{
    fight::{guest::Guest, ROOM},
    model::{Model, SCALE},
    png, view, Index,
};
use glam::{Mat4, Vec2, Vec3, Vec3Swizzles};
use kumite_sdk::{
    gpu::{self, Renderer, SkinVertex, SkinnedModel, StaticVertex, Texture},
    scene::Surface,
};
use std::{collections::HashMap, path::Path, sync::Arc};
use tekken_pak::Scene;

/// Where its light comes from.
const LIGHT: Vec3 = Vec3::new(0.3, 0.85, 0.42);
/// The songs before the arenas': the title's and the menus'.
const SONGS: usize = 2;

fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    kumite_fs::read(&dir.join(name)).with_context(|| name.to_owned())
}
fn index(dir: &Path) -> Result<Index> {
    Ok(serde_json::from_slice(&read(dir, "index.json")?)?)
}
/// `id` counts from 1.
fn number(index: &Index, id: &str) -> Option<usize> {
    id.parse::<usize>().ok()?.checked_sub(1).filter(|n| *n < index.arenas.len())
}
fn find(index: &Index, name: &str) -> Option<usize> {
    index.fighters.iter().position(|f| norm(&f.name) == norm(name))
}

pub struct Pack;

impl native::Pack for Pack {
    fn mark(&self) -> &'static str {
        "index.json"
    }
    fn roster(&self, dir: &Path) -> Result<(Vec<(String, usize)>, Vec<String>)> {
        let index = index(dir)?;
        let people = index.fighters.iter().map(|f| (f.name.clone(), f.models.len()));
        Ok((people.collect(), index.arenas.iter().map(|a| a.name.clone()).collect()))
    }
    fn player(&self, r: &Renderer, dir: &Path, choice: &str) -> Result<(Box<dyn Native>, Box<dyn Drawn>, String)> {
        let (name, outfit) = choice.split_once(':').unwrap_or((choice, "1"));
        let index = index(dir)?;
        let id = find(&index, name).context("unknown Budokai 3 fighter")?;
        let costume = outfit.parse::<usize>()?.checked_sub(1).context("costumes begin at 1")?;
        let read = |file: &str| read(dir, file);
        let guest = Guest::load(&index, id, costume, &read)?;
        let fighter = &index.fighters[id];
        let forms = fighter.models[costume].forms.iter().map(|f| Body::new(r, &f.file, &read(&f.file)?)).collect::<Result<_>>()?;
        let sheet = view::sheet(&read)?;
        let look = Look { forms, energy: r.texture_smooth_clamped(sheet.width(), sheet.height(), &sheet), color: view::energy(&fighter.name) };
        Ok((Box::new(guest), Box::new(look), fighter.name.clone()))
    }
    fn arena(&self, r: &Renderer, dir: &Path, id: &str) -> Result<(Scene, Box<dyn native::Stage>, String)> {
        let index = index(dir)?;
        let arena = &index.arenas[number(&index, id).context("unknown Budokai 3 arena")?];
        let shadow = gpu::Shadow { toward: LIGHT, floor: 0., colour: Vec3::ZERO, alpha: Some(0.5), around: None };
        let mut scene = Scene::empty(r, dir, None, Some(shadow));
        let mut model = Model::open(&arena.file, &read(dir, &arena.file)?)?;
        let world = model.world(Mat4::from_scale(Vec3::splat(SCALE)), &[])?;
        // What has one picture is one mesh, and what is seen through goes over the rest.
        let mut meshes: Vec<(_, Surface, Vec<StaticVertex>, Vec<u32>)> = vec![];
        for p in model.pieces(false)? {
            let n = meshes.iter().position(|m| m.0 == p.picture && m.1 == p.surface).unwrap_or_else(|| {
                meshes.push((p.picture, p.surface, vec![], vec![]));
                meshes.len() - 1
            });
            let (.., points, faces) = &mut meshes[n];
            faces.extend(p.indices.iter().map(|i| i + points.len() as u32));
            points.extend(p.points.iter().map(|v| {
                let pos = world[p.node].transform_point3(v.pos.into());
                let [r, g, b, a] = v.color;
                // (only the ground takes the shadows)
                let cell = if p.surface == Surface::Scenery && pos.y.abs() < 0.5 { [0.; 4] } else { native::HOLES };
                StaticVertex { pos: pos.into(), uv: v.uv, color: [r.powf(2.2), g.powf(2.2), b.powf(2.2), a], cell, normal: [0.; 4] }
            }));
        }
        meshes.sort_by_key(|m| m.1 != Surface::Scenery);
        for (picture, surface, points, faces) in meshes {
            let png = model.picture(picture)?;
            let mesh = r.static_mesh(&points, &faces, r.texture_smooth_tiled(png.width(), png.height(), &png));
            scene.statics.push(match surface {
                Surface::Additive => mesh.blended(1),
                Surface::Translucent => mesh.blended(3),
                _ => mesh,
            });
        }
        Ok((scene, Box::new(Stage), format!("Budokai 3 · {}", arena.name)))
    }
    fn music(&self, dir: &Path, id: &str) -> Option<native::Song> {
        let index = index(dir).ok()?;
        let file = index.music.get(SONGS + number(&index, id)?)?.clone();
        Some(native::Song { file, gain: 0.35, loop_at: 0. })
    }
    fn portrait(&self, dir: &Path, name: &str, _: usize) -> Option<image::RgbaImage> {
        let id = find(&index(dir).ok()?, name)?;
        png(&read(dir, &format!("pictures/bust_{id}.png")).ok()?).ok()
    }
    fn arena_card(&self, dir: &Path, id: &str) -> Option<image::RgbaImage> {
        let index = index(dir).ok()?;
        let n = number(&index, id)?;
        // (the disc has no picture of some)
        let file = read(dir, &format!("pictures/stage_{n}.png")).or_else(|_| read(dir, &index.arenas[n].thumb));
        png(&file.ok()?).ok()
    }
}

struct Look {
    forms: Vec<Body>,
    /// The pictures of energy, and which of its four colours the fighter's has.
    energy: Arc<Texture>,
    color: usize,
}

/// One form, with a model for each picture. The first casts the shadow of all.
struct Body {
    skins: Vec<SkinnedModel>,
    /// Of each joint its node and what takes a vertex to it.
    joints: Vec<(usize, Mat4)>,
    /// The nodes the middle of the body is between.
    middle: Vec<usize>,
    jaw: Jaw,
}

impl Body {
    fn new(r: &Renderer, name: &str, file: &[u8]) -> Result<Self> {
        let mut model = Model::open(name, file)?;
        let mut parts = HashMap::<_, (Vec<SkinVertex>, Vec<u32>)>::new();
        let mut keys = vec![];
        let pieces = model.pieces(true)?;
        let mut joints: Vec<(usize, Mat4)> = vec![];
        for p in pieces {
            let place = model.skins[p.skin].iter().map(|j| {
                joints.iter().position(|k| k == j).unwrap_or_else(|| {
                    joints.push(*j);
                    joints.len() - 1
                })
            });
            let place: Vec<_> = place.collect();
            // (a part has one tint, which its picture takes)
            let tint = p.points.iter().fold(Vec3::ZERO, |sum, v| sum + Vec3::from_slice(&v.color)) / p.points.len().max(1) as f32;
            let key = (p.picture, tint.to_array().map(|c| (c * 255.).round() as u32));
            if !keys.contains(&key) {
                keys.push(key);
            }
            let (points, faces) = parts.entry(key).or_default();
            faces.extend(p.indices.iter().map(|i| i + points.len() as u32));
            points.extend(p.points.iter().zip(&p.joints).map(|(v, j)| {
                let [x, y, z, _] = v.normal;
                SkinVertex { pos: v.pos, normal: [x, y, z], uv: v.uv, joints: j.map(|j| place[j.0] as u16), weights: j.map(|j| j.1), look: [0., 5., 1., 0.] }
            }));
        }
        ensure!(joints.len() <= 160 && !keys.is_empty(), "{name}: {} joints", joints.len());
        let more = Some([(Vec3::new(0.24, 0.27, 0.36), Vec3::new(-0.6, 0.4, -0.66)), (Vec3::ZERO, Vec3::Y)]);
        let light = gpu::StageLight { ambient: Vec3::new(0.66, 0.66, 0.7), key: Vec3::new(0.55, 0.51, 0.46), toward: LIGHT, more, fill: Vec3::ZERO, material: Vec3::ONE, pulse: None };
        let (mut skins, mut all, mut list) = (vec![], vec![], vec![]);
        for key in keys {
            let Some((points, faces)) = parts.remove(&key) else { continue };
            let mut picture = model.picture(key.0)?;
            picture.pixels_mut().for_each(|p| (0..3).for_each(|c| p[c] = (u32::from(p[c]) * key.1[c] / 255).min(255) as u8));
            let skin = r.skinned(&points, &faces, faces.len(), [faces.len(); 2], r.texture_smooth_clamped(picture.width(), picture.height(), &picture));
            r.set_model_light(&skin, Some(light));
            skins.push(skin);
            list.extend(faces.iter().map(|i| i + all.len() as u32));
            all.extend(points);
        }
        r.set_shadow(&mut skins[0], &all, &list);
        let middle = ["HEAD", "WAIST", "LFOOT1", "RFOOT1"].iter().filter_map(|n| model.node(n)).collect();
        let above = model.parents();
        let chin = model.node("M_JAW");
        let jaw = Jaw { joints: chin.into_iter().chain((0..above.len()).filter(|n| chin.is_some() && above[*n] == chin)).collect(), open: 0. };
        Ok(Self { skins, joints, middle, jaw })
    }
}

impl Drawn for Look {
    fn speak(&mut self, open: f32) {
        self.forms.iter_mut().for_each(|f| f.jaw.open = open);
    }
    fn draw<'a>(&'a self, r: &Renderer, guest: &dyn Native, foreign: Option<&[Mat4]>, grow: Mat4, out: &mut Vec<&'a SkinnedModel>) {
        let Some(body) = self.forms.get(guest.form()) else { return };
        let mut pose = foreign.map_or_else(|| guest.matrices(), <[_]>::to_vec);
        body.jaw.turn(&mut pose);
        let size = Mat4::from_scale(Vec3::splat(SCALE));
        let bones: Vec<_> = body.joints.iter().map(|&(node, bind)| grow * pose[node] * size * bind).collect();
        for skin in &body.skins {
            r.update_bones(skin, &bones);
            out.push(skin);
        }
    }
    fn sheets(&self, guest: &dyn Native, eye: Vec3, target: Vec3, sheets: &mut Vec<Sheet>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        let up = Vec3::Y * guest.floor();
        let mut lights = view::Lights::new(eye - up, target - up);
        if let Some(body) = self.forms.get(guest.form()) {
            let pose = guest.matrices();
            let middle = body.middle.iter().fold(Vec2::ZERO, |sum, &n| sum + pose[n].w_axis.truncate().xz()) / body.middle.len().max(1) as f32;
            view::auras(&mut lights, guest.me(), self.color, middle, guest.kit(), guest.ticks());
        }
        guest.shots().iter().for_each(|s| view::energies(&mut lights, s, self.color, guest.ticks()));
        guest.impacts().iter().for_each(|i| _ = view::impact(&mut lights, i));
        if !lights.points.is_empty() {
            let point = |v: &kumite_sdk::scene::Vertex| StaticVertex { pos: (Vec3::from(v.pos) + up).into(), uv: v.uv, color: v.color, cell: [0.; 4], normal: [0.; 4] };
            sheets.push((self.energy.clone(), vec![], lights.points.iter().map(point).collect(), vec![]));
        }
    }
}

struct Pen;
impl native::Pen for Pen {
    fn hold(&self, at: Vec3) -> Vec3 {
        let p = at.xz().clamp_length_max(ROOM);
        Vec3::new(p.x, at.y, p.y)
    }
}

struct Stage;
impl native::Stage for Stage {
    fn pen(&self) -> Arc<dyn native::Pen> {
        Arc::new(Pen)
    }
    fn show(&mut self, _: &Renderer, _: &mut Scene, _: &native::Look) {}
    fn camera(&self, cam: &mut Camera, _focus: Vec3) {
        cam.eye.y = cam.eye.y.max(0.25);
        // (the farthest sky is 1.9 km away)
        cam.clip = Some((0.1, 2500.));
        // seen in the gap between a floor and its sky
        cam.background = Some([120, 160, 170]);
    }
}
