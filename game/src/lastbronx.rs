//! Last Bronx's fighters and arenas as Cross-fight draws them. The converter's models are its own triangles, each corner
//! on one joint, and its arenas already have their pictures around the ring.
use crate::{beast_arena::Sheet, norm};
use anyhow::{anyhow, Context, Result};
use glam::{Mat3, Vec3};
use kumite_assets::console::formats::gltf_model::ModelData;
use kumite_sdk::{
    gpu::{self, Camera, Renderer, SkinVertex, SkinnedModel, StaticVertex, Texture},
    SoundFile,
};
use lastbronx_pak::{
    fight::{Guest, RADIUS},
    Catalog, Pick, GRID, NAMES, SONGS,
};
use std::{path::Path, sync::Arc};
use tekken_pak::Scene;

/// Where the pak has its sounds and music.
const ROOT: &str = "assets/packs/lastbronx";
/// Where its light comes from.
const LIGHT: Vec3 = Vec3::new(0.36, 0.84, 0.4);
/// The rails stand this far from the middle, and as high.
const EDGE: f32 = RADIUS + 0.5;
const HIGH: f32 = 0.74;

/// A file as its own pak names it.
fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    kumite_fs::read(&dir.join(name.trim_start_matches("assets/"))).with_context(|| name.to_owned())
}
pub fn catalog(dir: &Path) -> Result<Catalog> {
    Catalog::parse(&read(dir, "manifest.json")?)
}
fn png(dir: &Path, name: &str) -> Result<image::RgbaImage> {
    Ok(image::load_from_memory_with_format(&read(dir, name)?, image::ImageFormat::Png)?.into_rgba8())
}

pub struct Body {
    pub skin: SkinnedModel,
    /// Six pictures of a guarded blow, then six of one that hit.
    bursts: Vec<Arc<Texture>>,
}

pub fn player(r: &Renderer, dir: &Path, choice: &str) -> Result<(Guest, Body, &'static str)> {
    let (name, outfit) = choice.split_once(':').unwrap_or((choice, "1"));
    let id = NAMES.iter().position(|n| norm(n) == norm(name)).context("unknown Last Bronx fighter")?;
    let costume = outfit.parse::<usize>()?.checked_sub(1).context("costumes begin at 1")?;
    let (guest, model) = Guest::load(&|file| read(dir, file), Pick { id, costume })?;
    let bursts = (30..42).map(|n| png(dir, &format!("vfx/{n}.png")).map(|p| r.texture_smooth(p.width(), p.height(), &p))).collect::<Result<_>>()?;
    Ok((guest.clone(), Body { skin: skin(r, &guest, &model)?, bursts }, NAMES[id]))
}

fn skin(r: &Renderer, guest: &Guest, model: &ModelData) -> Result<SkinnedModel> {
    let picture = model.images.first().context("Last Bronx fighter without a picture")?;
    let texture = r.texture(picture.width, picture.height, &picture.rgba);
    // Flat faces, as on the disc. They are as the fighter stands upright: the disc has the limbs along one line.
    let rest: Vec<_> = guest.rig().bind.iter().zip(guest.inverse_bind()).map(|(m, b)| *m * *b).collect();
    let mut vertices = Vec::with_capacity(model.indices.len());
    for face in model.indices.as_chunks::<3>().0 {
        let corners = face.map(|i| model.vertices[i as usize]);
        let [a, b, c] = corners.map(|v| rest[v.joints[0] as usize].transform_point3(v.pos.into()));
        let normal = (b - a).cross(c - a).normalize_or(Vec3::Y);
        vertices.extend(corners.map(|v| {
            let turn = Mat3::from_mat4(rest[v.joints[0] as usize]).transpose();
            let normal = (turn * normal).normalize_or(Vec3::Y).to_array();
            SkinVertex { pos: v.pos, normal, uv: v.uv, joints: [v.joints[0] as u16, 0, 0, 0], weights: [1., 0., 0., 0.], look: [0., 5., 1., 0.] }
        }));
    }
    let indices: Vec<_> = (0..vertices.len() as u32).collect();
    let mut skin = r.skinned(&vertices, &indices, indices.len(), [indices.len(); 2], texture);
    let light = gpu::StageLight { ambient: Vec3::splat(0.78), key: Vec3::new(0.35, 0.33, 0.3), toward: LIGHT, more: None, fill: Vec3::ZERO, material: Vec3::ONE, pulse: None };
    r.set_model_light(&skin, Some(light));
    r.set_shadow(&mut skin, &vertices, &indices);
    Ok(skin)
}

impl Body {
    /// The flash of the last blow, towards the camera.
    pub fn sheets(&self, guest: &Guest, eye: Vec3, target: Vec3, sheets: &mut Vec<Sheet>) {
        let Some(hit) = guest.impact() else { return };
        let Some(picture) = self.bursts.get((hit.age / 2) as usize + if hit.blocked { 0 } else { 6 }) else { return };
        let ahead = (target - eye).normalize_or(Vec3::NEG_Z);
        let right = ahead.cross(Vec3::Y).normalize_or(Vec3::X) * 0.39;
        let up = right.cross(ahead);
        let color = if hit.blocked { [0.35, 0.39, 1., 1.] } else { [1., 0.94, 0.47, 1.] };
        let corner = |x: f32, y: f32| StaticVertex { pos: (hit.point + right * x + up * y).into(), uv: [0.5 + x / 2., 0.5 - y / 2.], color, cell: [0.; 4], normal: [0.; 4] };
        let quad = [corner(-1., 1.), corner(1., 1.), corner(1., -1.), corner(-1., -1.)];
        // Twice, so that the middle burns out to white.
        let twice = [0, 1, 2, 0, 2, 3, 0, 1, 2, 0, 2, 3].map(|i| quad[i]).to_vec();
        sheets.push((picture.clone(), vec![], twice, vec![]));
    }
}

fn still(pos: Vec3, uv: [f32; 2]) -> StaticVertex {
    StaticVertex { pos: pos.into(), uv, color: [1.; 4], cell: [0.; 4], normal: [0.; 4] }
}

/// The four rails around the ring. The one the camera looks over is not drawn.
pub struct Rails(Vec<(usize, Vec3, [StaticVertex; 4])>);

impl Rails {
    pub fn show(&self, r: &Renderer, scene: &mut Scene, eye: Vec3) {
        for (mesh, out, corners) in &self.0 {
            let seen = eye.dot(*out) < EDGE - 0.2;
            r.update_mesh(&mut scene.statics[*mesh], &corners.map(|c| if seen { c } else { still(Vec3::ZERO, [0.; 2]) }));
        }
    }
}

/// `id` counts from 1, as on the disc.
pub fn arena(r: &Renderer, dir: &Path, id: &str) -> Result<(Scene, Rails, String)> {
    let catalog = catalog(dir)?;
    let arena = id.parse::<usize>().ok().and_then(|n| catalog.arenas.get(n.checked_sub(1)?)).context("unknown Last Bronx arena")?;
    let model = ModelData::from_glb(&read(dir, &arena.file)?).map_err(|e| anyhow!("{}: {e}", arena.file))?;
    let mut scene = Scene::empty(r, dir, None, Some(gpu::Shadow { toward: LIGHT, floor: 0., colour: Vec3::ZERO, alpha: Some(0.52), around: None }));
    let pictures: Vec<_> = model.images.iter().map(|i| r.texture_tiled(i.width, i.height, &i.rgba)).collect();
    let vertices: Vec<_> = model.vertices.iter().map(|v| still(Vec3::new(v.pos[2], v.pos[1], -v.pos[0]), v.uv)).collect();
    for p in &model.prims {
        let indices = model.indices.get(p.first_index as usize..).and_then(|i| i.get(..p.count as usize)).context("bad Last Bronx arena")?;
        let picture = p.texture.and_then(|t| pictures.get(t)).context("Last Bronx arena without a picture")?;
        scene.statics.push(r.static_mesh(&vertices, indices, picture.clone()));
    }
    let rail = png(dir, &arena.rail)?;
    let rail = r.texture_tiled(rail.width(), rail.height(), &rail);
    let mut rails = vec![];
    for out in [Vec3::Z, Vec3::X, Vec3::NEG_Z, Vec3::NEG_X] {
        let (edge, side, top) = (out * EDGE, out.cross(Vec3::Y) * EDGE, Vec3::Y * HIGH);
        // (a tiled picture's last row would meet its first at the very edge)
        let corners = [still(edge - side, [0., 0.99]), still(edge + side, [4., 0.99]), still(edge + side + top, [4., 0.01]), still(edge - side + top, [0., 0.01])];
        rails.push((scene.statics.len(), out, corners));
        scene.statics.push(r.dynamic_mesh(&corners, &[0, 1, 2, 0, 2, 3], rail.clone()));
    }
    Ok((scene, Rails(rails), arena.name.clone()))
}

pub fn music(id: &str) {
    let Some(track) = id.parse::<usize>().ok().and_then(|n| SONGS.get(n.checked_sub(1)?)) else { return };
    let path = format!("{ROOT}/music/track_{track:02}.flac");
    kumite_sdk::music_file(Some(kumite_sdk::MusicFile { path: &path, looped: true, loop_at: 0., start: 0., gain: 0.42 }));
}

/// How many of them there are to hear.
pub fn play(guest: &Guest) -> u64 {
    for (file, volume) in guest.calls() {
        kumite_sdk::sound_file(SoundFile { path: &format!("{ROOT}/{file}.wav"), volume: *volume, speed: 1., voice: None, loop_at: None });
    }
    guest.calls().len() as u64
}

/// How an entrance and a victory are seen.
pub fn camera(at: Vec3, forward: Vec3) -> Camera {
    let middle = at + Vec3::Y * 1.05;
    Camera::new(middle + forward * 4. + forward.cross(Vec3::Y) * 0.7 + Vec3::Y * 0.25, middle, 0.63)
}

/// The faces of its own selection. Red Eye's is a picture of its own.
pub fn portrait(dir: &Path, name: &str) -> Option<image::RgbaImage> {
    let id = NAMES.iter().position(|n| norm(n) == name)?;
    let atlas = png(dir, "screens.png").ok()?;
    let [x, y] = match GRID.iter().position(|&g| g == id) {
        Some(n) => {
            let [x, y, ..] = *catalog(dir).ok()?.sprites.get("select/0")?;
            [x + 272 + n as u32 % 2 * 80, y + 32 + n as u32 / 2 * 96]
        }
        None => {
            let [x, y, ..] = *catalog(dir).ok()?.sprites.get("select/21")?;
            [x, y]
        }
    };
    // Their white is a hole over the white plate of its selection.
    let mut face = image::RgbaImage::from_pixel(80, 96, image::Rgba([255; 4]));
    image::imageops::overlay(&mut face, &*image::imageops::crop_imm(&atlas, x, y, 80, 96), 0, 0);
    Some(face)
}

/// Its pictures one before the other, over the floor's colour.
pub fn arena_card(dir: &Path, id: &str) -> Option<image::RgbaImage> {
    let mut card = image::RgbaImage::from_pixel(512, 384, image::Rgba([20, 24, 39, 255]));
    for n in (1..=3).rev() {
        if let Ok(layer) = png(dir, &format!("arenas/ST{id}_backdrop_{n}.png")) {
            image::imageops::overlay(&mut card, &layer, -128, 0);
        }
    }
    Some(image::imageops::resize(&card, 256, 192, image::imageops::FilterType::Triangle))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CrossPhase;
    use crate::Runtime;
    use anyhow::ensure;
    use ok_pak_common::input::Pad;

    fn root() -> Result<std::path::PathBuf> {
        Ok(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?.into())
    }
    fn match_of(p1: &str, p2: &str, stage: &str, more: &[&str]) -> Result<Runtime> {
        let args: Vec<_> = ["--player", p1, "--opponent", p2, "--stage", stage, "--mute", "--no-intros"].iter().chain(more).map(|s| s.to_string()).collect();
        Runtime::load(&root()?, &args, Renderer { size: [320., 180.] }, &Default::default())
    }

    #[test]
    #[ignore = "needs converted Last Bronx in OPENKUMITE_ASSETS"]
    fn lastbronx_roster_arenas_and_art() -> Result<()> {
        let (dir, r) = (root()?.join("packs/lastbronx"), Renderer { size: [320., 180.] });
        for name in NAMES {
            for outfit in 1..=3 {
                player(&r, &dir, &format!("{name}:{outfit}")).with_context(|| format!("{name}:{outfit}"))?;
            }
            ensure!(portrait(&dir, &norm(name)).is_some(), "no face of {name}");
        }
        ensure!(player(&r, &dir, "yoko:4").is_err() && player(&r, &dir, "yoko:0").is_err());
        for (n, song) in (1..).zip(SONGS) {
            let id = n.to_string();
            arena(&r, &dir, &id)?;
            ensure!(arena_card(&dir, &id).is_some(), "no card of {id}");
            ensure!(kumite_fs::exists(&dir.join(format!("music/track_{song:02}.flac"))), "no song {song}");
        }
        ensure!(arena(&r, &dir, "0").is_err() && arena(&r, &dir, "10").is_err());
        Ok(())
    }

    #[test]
    #[ignore = "needs converted Last Bronx and Tekken 4 in OPENKUMITE_ASSETS"]
    fn lastbronx_fights_in_both_seats_and_rewinds() -> Result<()> {
        for name in NAMES {
            let me = format!("lastbronx:{}", norm(name));
            // (his and the other's, in both seats)
            let mut hits = [0; 2];
            for seat in 0..2 {
                let (p1, p2) = if seat == 0 { (&*me, "t4:Paul:1") } else { ("t4:Paul:1", &*me) };
                let mut run = match_of(p1, p2, "lastbronx:1", &["--ai", "1,2", "--rounds", "1"])?;
                for _ in 0..3000 {
                    run.step_all(Default::default())?;
                    for h in &run.game.hits {
                        hits[h.attacker ^ seat] += 1;
                    }
                    // (a throw may carry them over the rails for as long as it lasts)
                    let bound = run.game.phase == CrossPhase::Fight && run.game.grappling().is_none();
                    ensure!(!bound || run.game.views.iter().all(|v| v.position.with_y(0.).length() < RADIUS + 0.01), "{me} left the ring");
                }
                run.game.reset_round();
                run.game.phase = CrossPhase::Fight;
                let start = run.game.checkpoint();
                let ends = [0; 2].map(|_| {
                    run.game.rewind(&start);
                    for t in 0..200u32 {
                        run.game.step_pads([0, 1].map(|i| Pad { right: i == 0, left: i == 1, buttons: if t % 23 < 2 { 2 << (t / 23 % 2) } else { 0 }, ..Default::default() }));
                    }
                    run.game.checksum(7)
                });
                assert_eq!(ends[0], ends[1], "{me} in seat {seat}");
            }
            ensure!(hits[0] > 5 && hits[1] > 0, "{me}: {hits:?}");
        }
        Ok(())
    }

    #[test]
    #[ignore = "needs converted Last Bronx and Tekken 4 in OPENKUMITE_ASSETS"]
    fn lastbronx_throws_and_is_thrown() -> Result<()> {
        for name in NAMES {
            for (thrower, buttons) in [(0, 3), (1, 10)] {
                let mut run = match_of(&format!("lastbronx:{}", norm(name)), "t4:Paul:1", "t4:0", &["--positions", "-0.39,0,0.39,0"])?;
                let g = &mut run.game;
                while g.phase != CrossPhase::Fight {
                    g.step_pads(Default::default());
                }
                let mut frames = 0;
                for t in 0..500 {
                    let mut pads = [Pad::default(); 2];
                    pads[thrower].buttons = if t < 3 { buttons } else { 0 };
                    pads[1 - thrower].up = t > 300 && t % 20 < 3;
                    g.step_pads(pads);
                    frames += u32::from(g.grappling() == Some(thrower));
                    ensure!((0..2).all(|i| g.drawn_pose(None, i, g.pose_override[i].as_deref()).iter().all(|m| m.is_finite())), "{name}: pose at {t}");
                }
                let seen = &g.views[1 - thrower];
                ensure!(frames > 20 && seen.health < 9500, "{name}, thrower {thrower}: {frames} frames, health {}", seen.health);
                ensure!(g.grappling().is_none() && !seen.down, "{name}, thrower {thrower}: never free again");
            }
        }
        Ok(())
    }
}
