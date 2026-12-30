//! Bushido Blade 2's fighters and arenas as Cross-fight draws them: a body, what it holds and wears at the belt, and what it
//! throws, in the still places of the disc with their own light.
use crate::{
    beast_arena::Sheet,
    native::{self, Drawn, Native},
    norm,
};
use anyhow::{Context, Result};
use bushido_blade2_pak::{
    guest::{choices, names, things, Guest, Thing},
    model::{Piece, Place, Shape, WEAPON},
    png,
    roster::{self, Air, AIRS, ARENAS, FIGHTERS, MUSIC},
};
use glam::{Mat4, Vec2, Vec3, Vec3Swizzles};
use kumite_sdk::gpu::{self, Renderer, SkinVertex, SkinnedModel, StageLight, StaticVertex, Texture};
use std::{path::Path, sync::Arc};
use tekken_pak::Scene;

fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    kumite_fs::read(&dir.join(name)).with_context(|| name.to_owned())
}
/// The disc has its names in capitals.
fn title(name: &str) -> String {
    let word = |w: &str| if w == "HQ" { w.to_owned() } else { w[..1].to_owned() + &w[1..].to_lowercase() };
    name.split(' ').map(word).collect::<Vec<_>>().join(" ")
}
fn find(name: &str) -> Option<&'static str> {
    names().into_iter().find(|n| norm(n) == norm(name))
}
/// `id` counts from 1.
fn number(id: &str) -> Option<usize> {
    id.parse::<usize>().ok()?.checked_sub(1).filter(|n| *n < ARENAS.len())
}
fn pick(name: &str, costume: usize) -> Option<(usize, usize)> {
    choices(find(name)?).get(costume.checked_sub(1)?).copied()
}

pub struct Pack;

impl native::Pack for Pack {
    fn mark(&self) -> &'static str {
        roster::WINS
    }
    fn roster(&self, _: &Path) -> Result<(Vec<(String, usize)>, Vec<String>)> {
        Ok((names().iter().map(|n| (title(n), choices(n).len())).collect(), ARENAS.iter().map(|a| title(a.name)).collect()))
    }
    fn player(&self, r: &Renderer, dir: &Path, choice: &str) -> Result<(Box<dyn Native>, Box<dyn Drawn>, String)> {
        let (name, costume) = choice.split_once(':').unwrap_or((choice, "1"));
        let (who, arm) = pick(name, costume.parse()?).context("unknown Bushido Blade 2 fighter")?;
        let guest = Guest::load(who, arm, &|file| read(dir, file))?;
        let shape = Shape::read(&read(dir, &roster::model(who))?, None)?;
        let mut body = Body { skins: skins(r, &shape), bones: shape.skin.clone(), things: vec![], spots: spots(r) };
        for (thing, file) in things(who, arm) {
            body.things.push((thing, skins(r, &Shape::read(&read(dir, &file)?, None)?)));
        }
        Ok((Box::new(guest), Box::new(body), title(FIGHTERS[who].name)))
    }
    fn arena(&self, r: &Renderer, dir: &Path, id: &str) -> Result<(Scene, Box<dyn native::Stage>, String)> {
        let n = number(id).context("unknown Bushido Blade 2 arena")?;
        let (arena, air) = (&ARENAS[n], &AIRS[n]);
        let shape = Shape::read(&read(dir, &roster::place(n))?, Some(Place { ground: arena.ground.into(), air, hued: false }))?;
        let shadow = gpu::Shadow { toward: air.toward().into(), floor: 0., colour: Vec3::ZERO, alpha: Some(0.5), around: None };
        let mut scene = Scene::empty(r, dir, None, Some(shadow));
        let images: Vec<_> = shape.pictures.iter().map(|p| r.texture(p.width(), p.height(), p)).collect();
        for p in &shape.pieces {
            let point = |v: &kumite_sdk::scene::Vertex| {
                let [r, g, b, a] = v.color;
                // (only the ground takes the shadows)
                let cell = if v.pos[1].abs() < 0.35 { [0.; 4] } else { native::HOLES };
                StaticVertex { pos: v.pos, uv: v.uv, color: [r.powf(2.2), g.powf(2.2), b.powf(2.2), a], cell, normal: [0.; 4] }
            };
            let mesh = r.static_mesh(&p.points.iter().map(point).collect::<Vec<_>>(), &p.indices, images[p.picture].clone());
            scene.statics.push(if p.see_through { mesh.blended(3) } else { mesh });
        }
        Ok((scene, Box::new(Stage(n)), format!("Bushido Blade 2 · {}", title(arena.name))))
    }
    fn music(&self, _: &Path, id: &str) -> Option<native::Song> {
        // (the disc does not say which is for which arena)
        Some(native::Song { file: MUSIC[number(id)? % MUSIC.len()].to_owned(), gain: 0.4, loop_at: 0. })
    }
    fn portrait(&self, dir: &Path, name: &str, costume: usize) -> Option<image::RgbaImage> {
        let (who, _) = pick(name, costume)?;
        match FIGHTERS[who].portrait {
            Some(n) => png(&read(dir, &roster::portrait(n)).ok()?).ok(),
            None => face(dir, who).ok(),
        }
    }
    fn arena_card(&self, _: &Path, _: &str) -> Option<image::RgbaImage> {
        None
    }
}

/// The bones up to the head are the body's, and those after it the limbs'.
const HEAD: usize = 3;
/// Those the original's selection does not show have no picture on the disc: their model's head, as large as the others'.
fn face(dir: &Path, who: usize) -> Result<image::RgbaImage> {
    const SIZE: [u32; 2] = [256, 128];
    let shape = Shape::read(&read(dir, &roster::model(who))?, None)?;
    let guest = Guest::load(who, 0, &|file| read(dir, file))?;
    let (pose, view) = (guest.matrices(), guest.view());
    let (head, ahead) = (view.head.context("no head")? - Vec3::Y * 0.01, view.forward);
    let (ahead, side) = ((ahead + ahead.cross(Vec3::Y) * 0.35).normalize(), (ahead + ahead.cross(Vec3::Y) * 0.35).cross(Vec3::NEG_Y).normalize());
    let mut image = image::RgbaImage::from_pixel(SIZE[0], SIZE[1], image::Rgba([0, 0, 0, 255]));
    let mut near = vec![f32::MIN; (SIZE[0] * SIZE[1]) as usize];
    for p in shape.pieces.iter().filter(|p| !p.see_through) {
        let picture = &shape.pictures[p.picture];
        let place = |i: u32| {
            let (v, (j, w)) = (&p.points[i as usize], p.joints[i as usize]);
            let at = |j: usize| (pose[shape.skin[j].0] * shape.skin[j].1).transform_point3(v.pos.into());
            let d = at(j[0]) * w + at(j[1]) * (1. - w) - head;
            // (0.3 metres from its top to its bottom)
            let scale = SIZE[1] as f32 / 0.3;
            (Vec3::new(SIZE[0] as f32 / 2. - d.dot(side) * scale, SIZE[1] as f32 / 2. - d.y * scale, d.dot(ahead)), Vec2::from(v.uv))
        };
        for t in p.indices.as_chunks::<3>().0 {
            // (not the arms, which many stances have before the face)
            if t.iter().any(|i| shape.skin[p.joints[*i as usize].0[0]].0 > HEAD) {
                continue;
            }
            let [(a, ua), (b, ub), (c, uc)] = t.map(place);
            let area = (b - a).xy().perp_dot((c - a).xy());
            if area.abs() < 1e-6 {
                continue;
            }
            let shade = (b - a).cross(c - a).normalize_or(Vec3::Z).z.abs() * 0.45 + 0.6;
            let (low, high) = (a.min(b).min(c).max(Vec3::ZERO), a.max(b).max(c));
            for y in low.y as u32..(high.y as u32 + 1).min(SIZE[1]) {
                for x in low.x as u32..(high.x as u32 + 1).min(SIZE[0]) {
                    let q = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let v = (q - a.xy()).perp_dot((c - a).xy()) / area;
                    let w = (b - a).xy().perp_dot(q - a.xy()) / area;
                    let depth = a.z + (b.z - a.z) * v + (c.z - a.z) * w;
                    let i = (y * SIZE[0] + x) as usize;
                    if v < 0. || w < 0. || v + w > 1. || depth <= near[i] {
                        continue;
                    }
                    let uv = (ua + (ub - ua) * v + (uc - ua) * w) * Vec2::new(picture.width() as f32, picture.height() as f32);
                    let color = picture.get_pixel((uv.x as u32).min(picture.width() - 1), (uv.y as u32).min(picture.height() - 1));
                    if color[3] > 127 {
                        near[i] = depth;
                        let [r, g, b] = [0, 1, 2].map(|k| (f32::from(color[k]) * shade).min(255.) as u8);
                        image.put_pixel(x, y, image::Rgba([r, g, b, 255]));
                    }
                }
            }
        }
    }
    Ok(image)
}

/// A model for each picture; the first casts the shadow of all.
fn skins(r: &Renderer, shape: &Shape) -> Vec<SkinnedModel> {
    let (mut all, mut list): (Vec<SkinVertex>, Vec<u32>) = (vec![], vec![]);
    let mut skins = vec![];
    for p in &shape.pieces {
        let points = points(p);
        let mut picture = shape.pictures[p.picture].clone();
        if p.see_through {
            picture.pixels_mut().for_each(|p| p[3] /= 2);
        }
        let from = if p.see_through { 0 } else { p.indices.len() };
        skins.push(r.skinned(&points, &p.indices, from, [from; 2], r.texture(picture.width(), picture.height(), &picture)));
        if !p.see_through {
            list.extend(p.indices.iter().map(|i| i + all.len() as u32));
            all.extend(points);
        }
    }
    if let Some(first) = skins.first_mut() {
        r.set_shadow(first, &all, &list);
    }
    skins
}
fn points(p: &Piece) -> Vec<SkinVertex> {
    let point = |(i, v): (usize, &kumite_sdk::scene::Vertex)| {
        let ([a, b], w) = p.joints.get(i).copied().unwrap_or(([0, 0], 1.));
        let [x, y, z, _] = v.normal;
        SkinVertex { pos: v.pos, normal: [x, y, z], uv: v.uv, joints: [a as u16, b as u16, 0, 0], weights: [w, 1. - w, 0., 0.], look: [0., 5., 1., 0.] }
    };
    p.points.iter().enumerate().map(point).collect()
}
/// A round spot which fades outwards: to lay over the picture, and to add to it.
fn spots(r: &Renderer) -> [Arc<Texture>; 2] {
    let spot = |over: bool| {
        let dot = |i: i32| {
            let far = Vec2::new((i % 32) as f32 - 15.5, (i / 32) as f32 - 15.5).length() / 15.5;
            let v = ((1. - far).clamp(0., 1.) * 255.) as u8;
            if over {
                [255, 255, 255, v]
            } else {
                [v; 4]
            }
        };
        r.texture_smooth_clamped(32, 32, &(0..32 * 32).flat_map(dot).collect::<Vec<u8>>())
    };
    [spot(true), spot(false)]
}

struct Body {
    skins: Vec<SkinnedModel>,
    /// Of each joint its bone, and what takes a vertex to it.
    bones: Vec<(usize, Mat4)>,
    things: Vec<(Thing, Vec<SkinnedModel>)>,
    spots: [Arc<Texture>; 2],
}

impl Drawn for Body {
    fn draw<'a>(&'a self, r: &Renderer, guest: &dyn Native, foreign: Option<&[Mat4]>, grow: Mat4, out: &mut Vec<&'a SkinnedModel>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        let pose = foreign.map_or_else(|| guest.matrices(), <[_]>::to_vec);
        let bones: Vec<_> = self.bones.iter().map(|&(bone, bind)| grow * pose[bone] * bind).collect();
        for skin in &self.skins {
            r.update_bones(skin, &bones);
            out.push(skin);
        }
        for (thing, skins) in &self.things {
            let place = match thing {
                Thing::Missile => guest.missiles().next(),
                // (another game's motions are for the hand, not for a scabbard)
                Thing::Weapon if foreign.is_some() => Some(pose[WEAPON]),
                Thing::Sheathed if foreign.is_some() => None,
                _ => guest.joint(*thing).map(|j| pose[j]),
            };
            let Some(place) = place else { continue };
            for skin in skins {
                r.update_bones(skin, &[grow * place]);
                out.push(skin);
            }
        }
    }
    // The disc's own sprites for blood and sparks are not converted: these looks are this project's.
    fn sheets(&self, guest: &dyn Native, eye: Vec3, target: Vec3, sheets: &mut Vec<Sheet>) {
        let Some(guest) = native::own::<Guest>(guest) else { return };
        let ahead = (target - eye).normalize_or(Vec3::NEG_Z);
        let side = ahead.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = side.cross(ahead);
        let (mut over, mut light) = (vec![], vec![]);
        // `along` and `across`: half of the length and of the width
        let quad = |to: &mut Vec<StaticVertex>, at: Vec3, along: Vec3, across: Vec3, color: [f32; 4]| {
            to.extend([(-1., 1.), (1., 1.), (1., -1.), (-1., 1.), (1., -1.), (-1., -1.)].map(|(a, b)| StaticVertex {
                pos: (at + along * a + across * b).into(),
                uv: [(a + 1.) / 2., (1. - b) / 2.],
                color,
                cell: [0.; 4],
                normal: [0.; 4],
            }));
        };
        let round = |to: &mut Vec<StaticVertex>, at: Vec3, size: f32, color: [f32; 4]| quad(to, at, side * size, up * size, color);
        // a streak from one place to another
        let streak = |to: &mut Vec<StaticVertex>, a: Vec3, b: Vec3, wide: f32, color: [f32; 4]| {
            let along = (b - a) / 2.;
            quad(to, (a + b) / 2., along, along.cross(ahead).normalize_or(up) * wide, color);
        };
        // The n-th of many ways about one.
        let about = |n: usize, way: Vec3, wide: f32| {
            let (turn, rise) = (n as f32 * 2.4, (n as f32 * 0.37).fract() * 2. - 1.);
            way + Vec3::new(turn.cos(), rise, turn.sin()) * wide
        };
        for [[a, b], [c, d]] in guest.trails() {
            let point = |p: Vec3, v: f32| StaticVertex { pos: p.into(), uv: [0.5; 2], color: [0.75 * v, 0.85 * v, v, 1.], cell: [0.; 4], normal: [0.; 4] };
            light.extend([(a, 0.), (b, 0.1), (d, 0.35), (a, 0.), (d, 0.35), (c, 0.)].map(|(p, v)| point(p, v)));
        }
        if let Some(hit) = guest.spark() {
            let (t, power) = (hit.age as f32, if hit.heavy { 1.5 } else { 1. });
            let fade = (1. - t / 24.).max(0.);
            let falls = |way: Vec3, t: f32| hit.at + way * t - Vec3::Y * 0.0022 * t * t;
            if hit.blocked {
                for n in 0..16 {
                    let way = about(n, Vec3::Y * 0.6 + hit.way * 0.5, 1.) * 0.045 * (0.5 + (n % 5) as f32 * 0.2);
                    streak(&mut light, falls(way, (t - 2.).max(0.)), falls(way, t + 0.5), 0.012, [1. * fade, 0.8 * fade, 0.4 * fade, 1.]);
                }
                let flash = (1. - t / 6.).max(0.);
                round(&mut light, hit.at, 0.16 + t * 0.03, [flash, 0.85 * flash, 0.5 * flash, 1.]);
            } else {
                for n in 0..(22. * power) as usize {
                    let way = about(n, hit.way * 0.9 + Vec3::Y * 0.5, 0.6) * 0.04 * power * (0.4 + (n % 7) as f32 * 0.14);
                    let size = 0.012 + (n % 3) as f32 * 0.008;
                    streak(&mut over, falls(way, (t - 2.5).max(0.)), falls(way, t + 0.5), size, [0.42, 0.01, 0.01, fade.sqrt()]);
                }
                let mist = (1. - t / 10.).max(0.);
                round(&mut over, hit.at + hit.way * t * 0.01, (0.1 + t * 0.025) * power, [0.5, 0.02, 0.02, 0.6 * mist]);
            }
        }
        for (at, age, wide) in guest.clouds() {
            let (t, bomb) = (age as f32 / 30., wide > 1.);
            let color = if bomb { [0.3, 0.28, 0.27] } else { [0.36, 0.27, 0.17] };
            for n in 0..14 {
                let spot = at + about(n, Vec3::Y * 0.6, 1.) * wide * (0.15 + t * 0.6) * (0.4 + (n % 4) as f32 * 0.2);
                round(&mut over, spot, wide * (0.16 + t * 0.3), [color[0], color[1], color[2], 0.55 * (1. - t).max(0.)]);
            }
            let flash = (1. - age as f32 / 9.).max(0.);
            if bomb && flash > 0. {
                round(&mut light, at + Vec3::Y * 0.2, 0.5 + age as f32 * 0.12, [flash, 0.6 * flash, 0.25 * flash, 1.]);
            }
        }
        if let Some((at, age)) = guest.flash() {
            let v = 1. - age as f32 / 7.;
            round(&mut light, at, 0.2, [v, 0.8 * v, 0.45 * v, 1.]);
            round(&mut light, at, 0.08, [v; 4]);
        }
        for [a, b] in guest.bullets() {
            streak(&mut light, a, b, 0.02, [1., 0.85, 0.5, 1.]);
        }
        if let Some((at, age)) = guest.cry() {
            // three rings, one after another
            for ring in 0..3 {
                let t = age as f32 / 14. - ring as f32 * 0.3;
                if !(0. ..1.).contains(&t) {
                    continue;
                }
                let spot = |n: usize| {
                    let way = Vec2::from_angle(n as f32 * std::f32::consts::TAU / 32.);
                    at + (side * way.x + up * way.y) * (0.2 + t * 2.)
                };
                for n in 0..32 {
                    streak(&mut light, spot(n), spot(n + 1), 0.05, [0.5 * (1. - t), 0.55 * (1. - t), 0.6 * (1. - t), 1.]);
                }
            }
        }
        if !over.is_empty() {
            sheets.push((self.spots[0].clone(), over, vec![], vec![]));
        }
        if !light.is_empty() {
            sheets.push((self.spots[1].clone(), vec![], light, vec![]));
        }
    }
}

struct Pen(f32);
impl native::Pen for Pen {
    fn hold(&self, at: Vec3) -> Vec3 {
        let p = at.xz().clamp_length_max(self.0);
        Vec3::new(p.x, at.y, p.y)
    }
}

/// Its place among the arenas.
struct Stage(usize);
impl native::Stage for Stage {
    fn pen(&self) -> Arc<dyn native::Pen> {
        // (the trunk stays clear of what stands around)
        Arc::new(Pen(ARENAS[self.0].radius - 0.3))
    }
    fn show(&mut self, _: &Renderer, _: &mut Scene, _: &native::Look) {}
    fn camera(&self, cam: &mut crate::Camera, _: Vec3) {
        cam.eye.y = cam.eye.y.max(0.2);
        let [_, r, g, b] = AIRS[self.0].sky.to_be_bytes();
        cam.background = Some([r, g, b]);
    }
    fn light(&self) -> Option<StageLight> {
        let air = &AIRS[self.0];
        let [key, ambient] = air.fighters.map(|c| Vec3::from(Air::color(c)));
        // (its own fighters are seen in its deep shade, others would be lost there)
        let more = Some([(key * 0.3, -Vec3::from(air.toward()).with_y(-0.4).normalize()), (Vec3::ZERO, Vec3::Y)]);
        Some(StageLight { ambient: ambient.max(Vec3::splat(0.45)), key: key * 0.6, toward: air.toward().into(), more, fill: Vec3::ZERO, material: Vec3::ONE, pulse: None })
    }
}
