//! Zero Divide's robots and arenas as Cross-fight draws them: stiff plates on their bones, which darken as they break, and
//! a square ring with scenery turning about it.
use crate::{
    beast_arena::Sheet,
    native::{self, Drawn, Native},
    norm, Camera,
};
use anyhow::{Context, Result};
use glam::{Mat4, Vec3};
use kumite_sdk::gpu::{self, Renderer, SkinVertex, SkinnedModel, StaticVertex, Texture};
use std::{path::Path, sync::Arc};
use tekken_pak::Scene;
use zd_pak::{
    fight::guest::Guest,
    model::{open, pictures, pieces, Bones, Piece},
    NAMES, STAGES,
};

/// Where its light comes from.
const LIGHT: Vec3 = Vec3::new(0.32, 0.84, 0.43);
/// How far from the middle one may go: the ring ends 11.75 metres from it on each side.
const EDGE: f32 = 11.3;
/// The pictures of a fighter are this wide and high, and so many beside each other in the one made of them.
const TILE: u32 = 256;
const ROW: u32 = 5;
/// The arenas by day, where the sky ends lower than the camera sees. Around the others it is dark.
const DAY: [usize; 2] = [5, 6];
/// The flashes of a blow, `x`, `y`, width and height in the disc's sheet of them: of a strike, a heavy one and a guarded one.
const STAR: [[u16; 4]; 5] = [[0, 168, 48, 48], [48, 168, 48, 48], [96, 168, 48, 48], [144, 168, 48, 48], [192, 168, 48, 48]];
const BLAST: [[u16; 4]; 4] = [[0, 5, 72, 64], [74, 1, 78, 71], [153, 0, 79, 72], [0, 75, 80, 69]];
const RING: [[u16; 4]; 6] = [[0, 219, 32, 27], [32, 219, 32, 27], [64, 219, 32, 27], [96, 219, 32, 27], [128, 219, 32, 27], [160, 219, 32, 27]];
/// Its two balls of light.
const BALL: [[u16; 4]; 2] = [[145, 73, 45, 45], [195, 74, 29, 29]];
/// A dot of that sheet, in metres.
const DOT: f32 = 0.018;
/// How bright a broken plate still is.
const BROKEN: f32 = 0.43;

fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    kumite_fs::read(&dir.join(name)).with_context(|| name.to_owned())
}
fn png(data: &[u8]) -> Result<image::RgbaImage> {
    Ok(image::load_from_memory_with_format(data, image::ImageFormat::Png)?.into_rgba8())
}
fn fighter(name: &str) -> Option<usize> {
    NAMES.iter().position(|n| norm(n) == norm(name))
}
/// `id` counts from 1.
fn number(id: &str) -> Option<usize> {
    id.parse::<usize>().ok().filter(|n| (1..=STAGES).contains(n))
}

pub struct Pack;

impl native::Pack for Pack {
    fn mark(&self) -> &'static str {
        "manifest.json"
    }
    fn roster(&self, _: &Path) -> Result<(Vec<(String, usize)>, Vec<String>)> {
        Ok((NAMES.iter().map(|n| (n.to_string(), 2)).collect(), (1..=STAGES).map(|n| format!("Arena {n}")).collect()))
    }
    fn player(&self, r: &Renderer, dir: &Path, choice: &str) -> Result<(Box<dyn Native>, Box<dyn Drawn>, String)> {
        let (name, outfit) = choice.split_once(':').unwrap_or((choice, "1"));
        let id = fighter(name).context("unknown Zero Divide fighter")?;
        let costume = outfit.parse::<usize>()?.checked_sub(1).filter(|n| *n < 2).context("no such costume")?;
        let guest = Guest::load(id, costume, &|file| read(dir, file))?;
        let sheet = |palette: u8| png(&read(dir, &format!("images/systim_01_pal{palette:02}.png"))?);
        let body = Body::new(r, &guest, &read(dir, &Guest::file(id, costume))?, [sheet(1)?, sheet(4)?])?;
        Ok((Box::new(guest), Box::new(body), NAMES[id].to_owned()))
    }
    fn arena(&self, r: &Renderer, dir: &Path, id: &str) -> Result<(Scene, Box<dyn native::Stage>, String)> {
        let n = number(id).context("unknown Zero Divide arena")?;
        let glb = open(&read(dir, &format!("arenas/arena_{n:02}.glb"))?)?;
        let (bones, white) = (Bones::read(&glb, false)?, r.texture(1, 1, &[255; 4]));
        let images: Vec<_> = pictures(&glb)?.iter().map(|p| r.texture_smooth_tiled(p.width(), p.height(), p)).collect();
        let shadow = gpu::Shadow { toward: LIGHT, floor: 0., colour: Vec3::ZERO, alpha: Some(0.5), around: None };
        let mut scene = Scene::empty(r, dir, None, Some(shadow));
        let mut parts = pieces(&glb, false)?;
        // (what is seen through goes over the rest)
        parts.sort_by_key(|p| p.clear);
        let mut stage = Stage { bones, moving: vec![] };
        let pose = stage.pose(0)?;
        for p in parts {
            let (mut points, mut faces) = (stand(&p, &pose), p.indices.clone());
            if DAY.contains(&n) && glb.nodes().nth(p.node).and_then(|n| n.name()) == Some("sky") {
                lid(&mut points, &mut faces);
            }
            let picture = p.picture.map_or(&white, |n| &images[n]).clone();
            let mesh = if pose.2[p.node] { r.dynamic_mesh(&points, &faces, picture) } else { r.static_mesh(&points, &faces, picture) };
            let n = scene.statics.len();
            scene.statics.push(if p.clear { mesh.blended(3) } else { mesh });
            if pose.2[p.node] {
                stage.moving.push((n, p));
            }
        }
        Ok((scene, Box::new(stage), format!("Zero Divide · Arena {n}")))
    }
    fn music(&self, _: &Path, id: &str) -> Option<native::Song> {
        // (the disc keeps the tunes of the ten arenas together, in their order)
        let file = match number(id)? {
            n @ 1..=8 => format!("music/bgm1_{:02}.flac", n - 1),
            n => format!("music/bgm2_{:02}.flac", n - 9),
        };
        Some(native::Song { file, gain: 0.37, loop_at: 0. })
    }
    fn portrait(&self, dir: &Path, name: &str, _: usize) -> Option<image::RgbaImage> {
        png(&read(dir, &format!("images/sysall_02_{:02}.png", fighter(name)? + 1)).ok()?).ok()
    }
    fn arena_card(&self, _: &Path, _: &str) -> Option<image::RgbaImage> {
        None
    }
}

/// Closes a sky overhead with the colours of its upper edge.
fn lid(points: &mut Vec<StaticVertex>, faces: &mut Vec<u32>) {
    let top = points.iter().map(|p| p.pos[1]).fold(f32::MIN, f32::max);
    for t in faces.clone().as_chunks::<3>().0 {
        let (high, low): (Vec<_>, Vec<_>) = t.map(|i| points[i as usize]).into_iter().partition(|p| p.pos[1] > top - 0.01);
        let ([a, b], [c]) = (&high[..], &low[..]) else { continue };
        // (the very edge of a tiled picture has some of the other edge in it)
        let inside = |p: &StaticVertex| StaticVertex { uv: [p.uv[0], p.uv[1] + (c.uv[1] - p.uv[1]) * 0.03], ..*p };
        let n = points.len() as u32;
        points.extend([inside(a), inside(b), StaticVertex { pos: [0., top + 30., 0.], ..inside(a) }]);
        faces.extend([n, n + 1, n + 2, n + 1, n, n + 2]);
    }
}

struct Body {
    solid: SkinnedModel,
    /// Glass and light.
    clear: Option<SkinnedModel>,
    /// Of each joint its node, what takes a vertex to it, and its armour: above, in the middle or below.
    joints: Vec<(usize, Mat4, usize)>,
    /// The sheet of the flashes: golden and blue.
    flashes: [Arc<Texture>; 2],
}

impl Body {
    fn new(r: &Renderer, guest: &Guest, file: &[u8], [golden, blue]: [image::RgbaImage; 2]) -> Result<Self> {
        let glb = open(file)?;
        let (parts, images) = (pieces(&glb, true)?, pictures(&glb)?);
        let skin = &guest.bones().skin;
        let pose = guest.matrices();
        // As in the game itself, a joint's plates are of the armour at the height they have in the stance.
        let mut heights = vec![(0., 0.); skin.len()];
        let mut top = 0f32;
        for p in &parts {
            for (v, &j) in p.points.iter().zip(&p.joints) {
                let y = (pose[skin[j].0] * skin[j].1).transform_point3(v.pos.into()).y;
                top = top.max(y);
                heights[j] = (heights[j].0 + y, heights[j].1 + 1.);
            }
        }
        let zone = |(sum, n): (f32, f32)| match sum / n.max(1.) / top {
            h if h > 0.68 => 0,
            h if h > 0.33 => 1,
            _ => 2,
        };
        let joints: Vec<_> = skin.iter().zip(heights).map(|(s, h)| (s.0, s.1, zone(h))).collect();

        // All pictures in one, and again below it for the broken plates. Each vertex is there twice too, on a second set of
        // joints: the set that is not worn shrinks to a point.
        let rows = (images.len() as u32).div_ceil(ROW);
        let mut all = image::RgbaImage::new(ROW * TILE, 2 * rows * TILE);
        for (n, im) in images.iter().enumerate() {
            anyhow::ensure!(im.dimensions() == (TILE, TILE), "a picture of another size");
            let [x, y] = [n as u32 % ROW * TILE, n as u32 / ROW * TILE];
            let mut dark = im.clone();
            dark.pixels_mut().for_each(|p| (0..3).for_each(|c| p[c] = (f32::from(p[c]) * BROKEN) as u8));
            image::imageops::replace(&mut all, im, x.into(), y.into());
            image::imageops::replace(&mut all, &dark, x.into(), (y + rows * TILE).into());
        }
        let cloth = r.texture(all.width(), all.height(), &all);
        let count = joints.len();
        let mesh = |clear: bool| {
            let (mut points, mut faces) = (vec![], vec![]);
            for p in parts.iter().filter(|p| p.clear == clear) {
                let n = p.picture.context("a plate without a picture")? as u32;
                for broken in 0..2 {
                    let first = points.len() as u32;
                    faces.extend(p.indices.iter().map(|i| i + first));
                    points.extend(p.points.iter().zip(&p.joints).map(|(v, &j)| {
                        let half = 0.5 / TILE as f32;
                        let [u, w] = v.uv.map(|c| c.clamp(half, 1. - half));
                        let uv = [(u + (n % ROW) as f32) / ROW as f32, (w + (n / ROW + broken * rows) as f32) / (2 * rows) as f32];
                        let joint = (j + broken as usize * count) as u16;
                        let [x, y, z, _] = v.normal;
                        SkinVertex { pos: v.pos, normal: [x, y, z], uv, joints: [joint, 0, 0, 0], weights: [1., 0., 0., 0.], look: [0., 5., 1., 0.] }
                    }));
                }
            }
            anyhow::Ok((points, faces))
        };
        let more = Some([(Vec3::new(0.2, 0.24, 0.34), Vec3::new(-0.6, 0.45, -0.65)), (Vec3::ZERO, Vec3::Y)]);
        let light = gpu::StageLight { ambient: Vec3::new(0.66, 0.67, 0.72), key: Vec3::new(0.5, 0.46, 0.41), toward: LIGHT, more, fill: Vec3::ZERO, material: Vec3::ONE, pulse: None };
        let model = |clear: bool, points: &[SkinVertex], faces: &[u32]| {
            let from = if clear { 0 } else { faces.len() };
            let skin = r.skinned(points, faces, from, [from; 2], cloth.clone());
            r.set_model_light(&skin, Some(light));
            skin
        };
        let (points, faces) = mesh(false)?;
        let mut solid = model(false, &points, &faces);
        r.set_shadow(&mut solid, &points, &faces);
        let (points, faces) = mesh(true)?;
        let clear = (!faces.is_empty()).then(|| model(true, &points, &faces));
        let flashes = [golden, blue].map(|p| r.texture_smooth_clamped(p.width(), p.height(), &p));
        Ok(Self { solid, clear, joints, flashes })
    }
}

/// What a blow shows in each of its 15 ticks.
fn flash(blocked: bool, heavy: bool, age: u8) -> [u16; 4] {
    let frames: &[_] = match (blocked, heavy) {
        (true, _) => &RING,
        (_, true) => &BLAST,
        _ => &STAR,
    };
    frames[(usize::from(age) * frames.len() / 15).min(frames.len() - 1)]
}

#[test]
fn a_flash_goes_through_all_its_pictures_inside_the_sheet() {
    for (blocked, heavy, count) in [(true, false, 6), (false, true, 4), (false, false, 5)] {
        let mut shown: Vec<_> = (0..16).map(|age| flash(blocked, heavy, age)).collect();
        shown.dedup();
        assert_eq!(shown.len(), count);
        assert!(shown.iter().all(|[x, y, w, h]| x + w <= 256 && y + h <= 256));
    }
}

impl Drawn for Body {
    fn draw<'a>(&'a self, r: &Renderer, guest: &dyn Native, foreign: Option<&[Mat4]>, grow: Mat4, out: &mut Vec<&'a SkinnedModel>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        let pose = foreign.map_or_else(|| guest.matrices(), <[_]>::to_vec);
        let broken = guest.broken();
        let set = |worn: bool| {
            let pose = &pose;
            self.joints.iter().map(move |&(node, bind, zone)| {
                let m = grow * pose[node];
                if broken[zone] == worn {
                    m * bind
                } else {
                    m * Mat4::from_scale(Vec3::ZERO)
                }
            })
        };
        let bones: Vec<_> = set(false).chain(set(true)).collect();
        for skin in [Some(&self.solid), self.clear.as_ref()].into_iter().flatten() {
            r.update_bones(skin, &bones);
            out.push(skin);
        }
    }
    fn sheets(&self, guest: &dyn Native, eye: Vec3, target: Vec3, sheets: &mut Vec<Sheet>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        let ahead = (target - eye).normalize_or(Vec3::NEG_Z);
        let side = ahead.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = side.cross(ahead);
        let mut show = |picture: usize, at: Vec3, [x, y, w, h]: [u16; 4], size: f32, light: f32| {
            let (wide, high) = (side * f32::from(w) * DOT * size / 2., up * f32::from(h) * DOT * size / 2.);
            let corner = |(i, j): (u16, u16)| StaticVertex {
                pos: (at + wide * (f32::from(i) * 2. - 1.) - high * (f32::from(j) * 2. - 1.)).into(),
                uv: [f32::from(x + i * w) / 256., f32::from(y + j * h) / 256.],
                color: [light, light, light, 1.],
                cell: [0.; 4],
                normal: [0.; 4],
            };
            let quad = [(0, 0), (1, 0), (1, 1), (0, 0), (1, 1), (0, 1)].map(corner);
            sheets.push((self.flashes[picture].clone(), vec![], quad.into(), vec![]));
        };
        if let Some((at, _, age)) = guest.shot() {
            show(1, at, BALL[usize::from(age / 2 % 2)], 1., 1.);
        }
        if let Some(hit) = guest.impact() {
            // (the heavy one is a solid ball: at full size and light it hid both fighters)
            let (size, light) = if hit.heavy && !hit.blocked { (0.7, 0.8 * (1. - f32::from(hit.age) / 15.)) } else { (1., 1.) };
            show(usize::from(hit.blocked), hit.point - ahead * 0.3, flash(hit.blocked, hit.heavy, hit.age), size, light);
        }
    }
}

struct Pen;
impl native::Pen for Pen {
    fn hold(&self, at: Vec3) -> Vec3 {
        Vec3::new(at.x.clamp(-EDGE, EDGE), at.y, at.z.clamp(-EDGE, EDGE))
    }
}

struct Stage {
    bones: Bones,
    /// Each with its place among the scene's meshes.
    moving: Vec<(usize, Piece)>,
}

/// Where each node is, how much of its morphs is seen, and whether it ever moves.
type Pose = (Vec<Mat4>, Vec<Vec<f32>>, Vec<bool>);

impl Stage {
    fn pose(&self, tick: u32) -> Result<Pose> {
        let clip = self.bones.clips.first();
        let time = |t: f32| t % clip.map_or(1., |c| c.seconds.max(0.01));
        let at = |t: f32| anyhow::Ok(self.bones.blend(clip.map(|_| 0), time(t), None)?);
        let (now, later) = (at(tick as f32 / 60.)?, at(1.37)?);
        let world = self.bones.world(Mat4::IDENTITY, &now.0);
        let other = self.bones.world(Mat4::IDENTITY, &later.0);
        let moves = world.iter().zip(&other).zip(&now.1).map(|((a, b), w)| !a.abs_diff_eq(*b, 1e-6) || !w.is_empty()).collect();
        Ok((world, now.1, moves))
    }
}
fn stand(p: &Piece, (world, weights, _): &Pose) -> Vec<StaticVertex> {
    let vertex = |(i, v): (usize, &kumite_sdk::scene::Vertex)| {
        let pos = p.morphs.iter().zip(&weights[p.node]).fold(Vec3::from(v.pos), |pos, (m, w)| pos + m[i] * *w);
        let pos = world[p.node].transform_point3(pos);
        let [r, g, b, a] = v.color;
        // (only the ring takes the shadows)
        let cell = if pos.y.abs() < 0.02 { [0.; 4] } else { native::HOLES };
        StaticVertex { pos: pos.into(), uv: v.uv, color: [r.powf(2.2), g.powf(2.2), b.powf(2.2), a], cell, normal: [0.; 4] }
    };
    p.points.iter().enumerate().map(vertex).collect()
}

impl native::Stage for Stage {
    fn pen(&self) -> Arc<dyn native::Pen> {
        Arc::new(Pen)
    }
    fn show(&mut self, r: &Renderer, scene: &mut Scene, look: &native::Look) {
        let Ok(pose) = self.pose(look.tick) else { return };
        for (n, p) in &self.moving {
            r.update_mesh(&mut scene.statics[*n], &stand(p, &pose));
        }
    }
    fn camera(&self, cam: &mut Camera, _focus: Vec3) {
        // (the ring lies there in every arena)
        cam.eye.y = cam.eye.y.max(0.15);
    }
}
