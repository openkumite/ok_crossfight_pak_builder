//! Rival Schools' fighters and arenas as Cross-fight draws them: stiff parts on their bones with soft clothes between, and
//! a painting all round a floor.
use crate::{
    beast_arena::Sheet,
    native::{self, Drawn, Native},
    norm, Camera,
};
use anyhow::{anyhow, Context, Result};
use glam::{Mat4, Vec3, Vec3Swizzles};
use kumite_assets::console::formats::gltf_model::{rest_globals, ModelData};
use kumite_sdk::gpu::{self, Renderer, SkinVertex, SkinnedModel, StaticVertex, Texture};
use rivalschools_pak::{
    data::{Catalog, Kit, Pick, COUNT},
    fight::guest::Guest,
};
use std::{path::Path, sync::Arc};
use tekken_pak::Scene;

/// Where its light comes from.
const LIGHT: Vec3 = Vec3::new(0.35, 0.85, 0.4);
/// How far from the middle its fighters go.
const EDGE: f32 = 14.;

fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    kumite_fs::read(&dir.join(name)).with_context(|| name.to_owned())
}
fn catalog(dir: &Path) -> Result<Catalog> {
    Catalog::parse(&read(dir, "manifest.json")?)
}
fn fighter(c: &Catalog, name: &str) -> Option<usize> {
    c.fighters[..COUNT].iter().position(|f| norm(&f.name) == norm(name))
}
/// `id` counts from 1.
fn number(c: &Catalog, id: &str) -> Option<usize> {
    id.parse::<usize>().ok()?.checked_sub(1).filter(|n| *n < c.arenas.len())
}

pub struct Pack;

impl native::Pack for Pack {
    fn mark(&self) -> &'static str {
        "manifest.json"
    }
    fn roster(&self, dir: &Path) -> Result<(Vec<(String, usize)>, Vec<String>)> {
        let c = catalog(dir)?;
        let people = c.fighters[..COUNT].iter().enumerate().map(|(n, f)| (f.name.clone(), Catalog::costumes(n)));
        Ok((people.collect(), c.arenas.iter().map(|a| a.name.clone()).collect()))
    }
    fn player(&self, r: &Renderer, dir: &Path, choice: &str) -> Result<(Box<dyn Native>, Box<dyn Drawn>, String)> {
        let (name, outfit) = choice.split_once(':').unwrap_or((choice, "1"));
        let c = catalog(dir)?;
        let id = fighter(&c, name).context("unknown Rival Schools fighter")?;
        let costume = outfit.parse::<usize>()?.checked_sub(1).filter(|n| *n < Catalog::costumes(id)).context("no such costume")?;
        let guest = Guest::load(&c, id, costume, &|file| read(dir, file))?;
        let [me, partner] = guest.kits().map(|k| Body::new(r, k));
        let sparks = image::load_from_memory_with_format(&read(dir, "sparks.png")?, image::ImageFormat::Png)?.into_rgba8();
        let sparks = r.texture_smooth(sparks.width(), sparks.height(), &sparks);
        let name = c.fighters[id].name.clone();
        Ok((Box::new(guest), Box::new(Team { me: me?, partner: partner?, sparks }), name))
    }
    fn arena(&self, r: &Renderer, dir: &Path, id: &str) -> Result<(Scene, Box<dyn native::Stage>, String)> {
        let c = catalog(dir)?;
        let arena = &c.arenas[number(&c, id).context("unknown Rival Schools arena")?];
        let m = ModelData::from_glb(&read(dir, &arena.file)?).map_err(|e| anyhow!("{}: {e}", arena.file))?;
        // (the illusory space is only lights in the dark)
        let dark = m.prims.iter().all(|p| m.prim_node(p) == "sprites");
        let shadow = gpu::Shadow { toward: LIGHT, floor: 0., colour: Vec3::ZERO, alpha: Some(0.5), around: None };
        let mut scene = Scene::empty(r, dir, None, (!dark).then_some(shadow));
        for p in &m.prims {
            let t = p.texture.and_then(|t| m.images.get(t)).context("an arena without a texture")?;
            let texture = r.texture_smooth_tiled(t.width, t.height, &t.rgba);
            // (what stands takes no shadows)
            let cell = if m.prim_node(p) == "floor" { [0.; 4] } else { native::HOLES };
            let vertex = |v: &kumite_assets::console::formats::gltf_model::Vertex| {
                let [r, g, b, a] = v.color;
                StaticVertex { pos: v.pos, uv: v.uv, color: [r.powf(2.2), g.powf(2.2), b.powf(2.2), a], cell, normal: [0.; 4] }
            };
            let mut points: Vec<_> = m.vertices.iter().map(vertex).collect();
            let range = p.first_index as usize..(p.first_index + p.count) as usize;
            let mut corners = m.indices.get(range).context("a broken mesh")?.to_vec();
            if m.prim_node(p) == "backdrop" {
                roof(&mut points, &mut corners);
            }
            let mesh = r.static_mesh(&points, &corners, texture);
            scene.statics.push(if dark { mesh.blended(1) } else { mesh });
        }
        Ok((scene, Box::new(Stage), format!("Rival Schools · {}", arena.name)))
    }
    fn music(&self, dir: &Path, id: &str) -> Option<native::Song> {
        let c = catalog(dir).ok()?;
        // shortcut: which tune is whose is not known; the first eight are the long ones, in the disc's order
        let tune = c.music.get(number(&c, id)? % 8)?;
        Some(native::Song { file: tune.file.clone(), gain: 0.42, loop_at: 0. })
    }
    fn portrait(&self, dir: &Path, name: &str, costume: usize) -> Option<image::RgbaImage> {
        let c = catalog(dir).ok()?;
        let (entry, _) = c.model(Pick { id: fighter(&c, name)?, costume, partner: 0 });
        Some(image::load_from_memory_with_format(&read(dir, &entry.faces[0]).ok()?, image::ImageFormat::Png).ok()?.into_rgba8())
    }
    fn arena_card(&self, _: &Path, _: &str) -> Option<image::RgbaImage> {
        None
    }
}

/// Carries the upper edge of a backdrop on to a point overhead: a low camera far away sees over the edge.
fn roof(points: &mut Vec<StaticVertex>, corners: &mut Vec<u32>) {
    let top = corners.iter().map(|&i| points[i as usize].pos[1]).fold(f32::MIN, f32::max);
    let edges: Vec<_> = corners
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|t| {
            let high: Vec<_> = t.iter().copied().filter(|&i| points[i as usize].pos[1] > top - 0.01).collect();
            <[u32; 2]>::try_from(high).ok()
        })
        .collect();
    for [a, b] in edges {
        let tip = StaticVertex { pos: [0., top * 1.6, 0.], ..points[a as usize] };
        // (seen from either side)
        let n = points.len() as u32;
        points.push(tip);
        corners.extend([a, b, n, b, a, n]);
    }
}

/// A fighter's model. Each node is there twice: first for its own stiff part, then for the soft ones it pulls.
struct Body {
    skin: SkinnedModel,
    stiff: Vec<Mat4>,
    soft: Vec<Mat4>,
}

impl Body {
    fn new(r: &Renderer, kit: &Kit) -> Result<Self> {
        let m = &kit.model;
        let nodes = m.nodes.len();
        let stiff: Vec<_> = rest_globals(&m.nodes).iter().map(Mat4::inverse).collect();
        let mut soft = stiff.clone();
        for (&j, bind) in m.joints.iter().zip(&m.inverse_bind) {
            soft[j] = *bind;
        }
        let cloth = m.prims.first().and_then(|p| p.texture).and_then(|t| m.images.get(t)).context("no clothes")?;
        let corner = |v: &kumite_assets::console::formats::gltf_model::Vertex| SkinVertex {
            pos: v.pos,
            normal: v.normal,
            uv: v.uv,
            joints: v.joints.map(|j| (nodes + m.joints.get(j as usize).copied().unwrap_or(0)) as u16),
            weights: v.weights,
            look: [0., 5., 1., 0.],
        };
        let mut points: Vec<_> = m.vertices.iter().map(corner).collect();
        for p in &m.prims {
            let node = p.node as usize;
            if m.nodes.get(node).is_none_or(|n| n.name == "soft") {
                continue;
            }
            let range = p.first_index as usize..(p.first_index + p.count) as usize;
            for &i in m.indices.get(range).context("a broken mesh")? {
                (points[i as usize].joints, points[i as usize].weights) = ([node as u16, 0, 0, 0], [1., 0., 0., 0.]);
            }
        }
        let all = m.indices.len();
        let mut skin = r.skinned(&points, &m.indices, all, [all; 2], r.texture(cloth.width, cloth.height, &cloth.rgba));
        let more = Some([(Vec3::ZERO, Vec3::Y); 2]);
        let light = gpu::StageLight { ambient: Vec3::splat(0.72), key: Vec3::new(0.42, 0.4, 0.36), toward: LIGHT, more, fill: Vec3::ZERO, material: Vec3::ONE, pulse: None };
        r.set_model_light(&skin, Some(light));
        r.set_shadow(&mut skin, &points, &m.indices);
        Ok(Self { skin, stiff, soft })
    }
    fn stand<'a>(&'a self, r: &Renderer, pose: &[Mat4], hidden: &[usize], grow: Mat4, out: &mut Vec<&'a SkinnedModel>) {
        let stiff = pose.iter().zip(&self.stiff).enumerate().map(|(n, (m, bind))| {
            // (what is not worn shrinks to a point)
            let size = Mat4::from_scale(Vec3::splat(if hidden.contains(&n) { 0. } else { 1. }));
            grow * *m * size * *bind
        });
        let soft = pose.iter().zip(&self.soft).map(|(m, bind)| grow * *m * *bind);
        r.update_bones(&self.skin, &stiff.chain(soft).collect::<Vec<_>>());
        out.push(&self.skin);
    }
}

struct Team {
    me: Body,
    partner: Body,
    sparks: Arc<Texture>,
}

impl Drawn for Team {
    fn draw<'a>(&'a self, r: &Renderer, guest: &dyn Native, foreign: Option<&[Mat4]>, grow: Mat4, out: &mut Vec<&'a SkinnedModel>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        let hidden = guest.hidden();
        self.me.stand(r, &foreign.map_or_else(|| guest.matrices(), <[_]>::to_vec), &hidden[0], grow, out);
        if let Some(pose) = guest.helper() {
            self.partner.stand(r, pose, &hidden[1], grow, out);
        }
    }
    fn sheets(&self, guest: &dyn Native, eye: Vec3, target: Vec3, sheets: &mut Vec<Sheet>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        let ahead = (target - eye).normalize_or(Vec3::NEG_Z);
        let side = ahead.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = side.cross(ahead);
        let mut points = vec![];
        for l in guest.lights() {
            let [x, y, w, h] = l.cell;
            let (r, tall) = (l.wide / 2., l.wide * h / w / 2.);
            let [red, green, blue] = l.tint.map(|c| f32::from(c) / 255.);
            let color = [red, green, blue, 1.];
            for (a, b) in [(-1., 1.), (1., 1.), (1., -1.), (-1., 1.), (1., -1.), (-1., -1.)] {
                let uv = [(x + w * (a + 1.) / 2.) / 1024., (y + h * (1. - b) / 2.) / 128.];
                points.push(StaticVertex { pos: (l.at + side * r * a + up * tall * b).into(), uv, color, cell: [0.; 4], normal: [0.; 4] });
            }
        }
        if !points.is_empty() {
            sheets.push((self.sparks.clone(), vec![], points, vec![]));
        }
    }
}

struct Pen;
impl native::Pen for Pen {
    fn hold(&self, at: Vec3) -> Vec3 {
        let p = at.xz().clamp_length_max(EDGE);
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
        // (the floor lies there in every arena)
        cam.eye.y = cam.eye.y.max(0.15);
    }
}
