//! Deception presentation. Only assets converted from the selected disc are loaded.
use crate::{
    mkd_catalog::{FIGHTERS, STAGES},
    norm,
    rules::mkd::Guest,
};
use anyhow::{anyhow, ensure, Context, Result};
use glam::{Vec2, Vec3};
use kumite_assets::console::formats::gltf_model::{ModelData, Prim, Vertex};
use kumite_sdk::gpu::{self, Renderer, SkinVertex, SkinnedModel, StaticVertex, Texture};
use std::{path::Path, sync::Arc};
use tekken_pak::Scene;

fn decode(bytes: &[u8]) -> Result<ModelData> {
    ModelData::from_glb_with(bytes, None, &|name| !name.ends_with("_stumps")).map_err(|e| anyhow!(e))
}

fn mesh<'a>(model: &'a ModelData, p: &Prim) -> Result<(&'a [Vertex], Vec<u32>)> {
    let start = p.first_index as usize;
    let indices = model.indices.get(start..start + p.count as usize).context("bad MKD index range")?;
    let &base = indices.iter().min().context("empty MKD mesh")?;
    let &end = indices.iter().max().context("empty MKD mesh")?;
    let vertices = model.vertices.get(base as usize..=end as usize).context("bad MKD vertex range")?;
    Ok((vertices, indices.iter().map(|i| i - base).collect()))
}

fn texture(r: &Renderer, model: &ModelData, p: &Prim) -> Arc<Texture> {
    if let Some(image) = p.texture.and_then(|i| model.images.get(i)) {
        r.texture_smooth_tiled(image.width, image.height, &image.rgba)
    } else {
        r.texture(1, 1, &[255; 4])
    }
}

pub fn player(r: &Renderer, dir: &Path, choice: &str) -> Result<(Guest, Body, &'static str)> {
    let (name, outfit) = choice.split_once(':').unwrap_or((choice, "1"));
    let key = norm(name);
    let (id, _, label) = FIGHTERS.into_iter().find(|&(id, _, label)| key == id || key == norm(label)).context("unknown MKD fighter")?;
    ensure!(matches!(outfit, "1" | "2"), "choose outfit 1 or 2 for MKD");
    let suffix = if outfit == "2" { "_alt" } else { "" };
    let bytes = kumite_fs::read(&dir.join(format!("{id}{suffix}/costume.glb")))?;
    let model = decode(&bytes)?;
    let common = decode(&kumite_fs::read(&dir.join("misc_anims_list/costume.glb"))?)?;
    let mut parts = Vec::new();
    for p in model.prims.iter().filter(|p| !p.hidden && p.count > 0) {
        let (vertices, indices) = mesh(&model, p)?;
        let vertices =
            vertices.iter().map(|v| SkinVertex { pos: v.pos, normal: v.normal, uv: v.uv, joints: v.joints.map(|j| j as u16), weights: v.weights, look: [0., 5., 1., 0.] }).collect::<Vec<_>>();
        let mut part = r.skinned(&vertices, &indices, indices.len(), [indices.len(); 2], texture(r, &model, p));
        r.set_shadow(&mut part, &vertices, &indices);
        parts.push(part);
    }
    ensure!(!parts.is_empty(), "empty MKD outfit");
    let picture = |name: &str| crate::effect_atlas(r, &dir.join(format!("{id}{suffix}/{name}.png")), true);
    let body = Body { parts, flash: picture("hit_flash"), blood: picture("blood6"), impact: None };
    Ok((Guest::new(&bytes, model, &common)?, body, label))
}

pub struct Body {
    pub parts: Vec<SkinnedModel>,
    flash: Option<Arc<Texture>>,
    blood: Option<Arc<Texture>>,
    impact: Option<Impact>,
}

struct Impact {
    at: Vec3,
    age: u8,
    blocked: bool,
}

impl Body {
    pub fn advance(&mut self, reset: bool) {
        if let Some(h) = &mut self.impact {
            h.age += 1;
            if reset || h.age >= if h.blocked { 5 } else { 12 } {
                self.impact = None
            }
        }
    }
    pub fn hit(&mut self, at: Vec3, blocked: bool) {
        self.impact = Some(Impact { at, blocked, age: 0 });
    }
    pub fn active(&self) -> bool {
        self.impact.is_some()
    }

    // The disc stores six successive frames in a 3 by 2 texture. Advance at
    // 30 Hz even in a slow-motion replay (the caller skips repeated samples).
    pub fn draw(&self, cam: &gpu::Camera, sheets: &mut Vec<crate::beast_arena::Sheet>) {
        let Some(h) = &self.impact else { return };
        let (tex, width, height, cols, rows, cell) = if h.blocked { (&self.flash, 0.34, 0.34, 1., 1., 0) } else { (&self.blood, 0.49, 0.61, 3., 2., h.age / 2) };
        let Some(tex) = tex else { return };
        let ahead = (cam.target - cam.eye).normalize_or_zero();
        let right = ahead.cross(Vec3::Y).normalize_or_zero();
        let up = right.cross(ahead);
        let at = h.at - ahead * 0.23;
        let vertices = [(0., 0.), (0., 1.), (1., 0.), (1., 0.), (0., 1.), (1., 1.)]
            .map(|(u, v)| StaticVertex {
                pos: (at + right * ((u - 0.5) * width) + up * ((0.5 - v) * height)).to_array(),
                uv: [(f32::from(cell % 3) + u) / cols, (f32::from(cell / 3) + v) / rows],
                color: [1.; 4],
                cell: [0.; 4],
                normal: [0.; 4],
            })
            .to_vec();
        sheets.push((tex.clone(), vertices, vec![], vec![]))
    }
}

// Scene placement and exclusions follow the standalone MKD builder. Dynamic
// props and traps otherwise appear at the origin, in front of the fighters.
fn loose(name: &str, count: u32) -> bool {
    ["kon_z_", "dka_artifact", "yy_b_", "dka_claw", "zone_"].iter().any(|s| name.starts_with(s))
        || name.contains("_mrbl_")
        || matches!(
            name,
            "bl_lightbeam"
                | "bl_windowbeam"
                | "bl_reflection"
                | "bl_beetle"
                | "bl_hole2"
                | "bl_thoraxe"
                | "good_warning"
                | "bad_warning"
                | "dka_gem"
                | "cy_shadow"
                | "cp_bladed"
                | "yy_g_boat"
                | "st_bolt"
                | "st_lightning01"
                | "warhammer"
        )
        || (name == "lm_rock1" && count < 150)
}

fn obstructs([a, b, c]: [Vec3; 3]) -> bool {
    let min = a.min(b).min(c);
    let max = a.max(b).max(c);
    let nearest = Vec2::new(min.x.max(0.) + max.x.min(0.), min.z.max(0.) + max.z.min(0.));
    min.y < 3.1 && max.y > 0.075 && nearest.length_squared() < 5.15_f32.powi(2)
}

pub fn arena(r: &Renderer, dir: &Path, id: &str) -> Result<(Scene, &'static str)> {
    let (_, _, label, _) = STAGES.into_iter().find(|s| s.0 == id).context("unknown MKD arena")?;
    let mut scene = Scene::empty(r, dir, None, Some(gpu::Shadow { toward: gpu::DEFAULT_LIGHT, floor: 0., colour: Vec3::ZERO, alpha: Some(0.42), around: None }));
    let offset = match id {
        "beetlelair" => Vec3::new(1., 0., -8.2),
        "lostwarriors" => Vec3::new(0., -21.69, 0.),
        _ => Vec3::ZERO,
    };
    for file in ["background", "sky"] {
        let path = dir.join(format!("{id}/{file}.glb"));
        if file == "sky" && !kumite_fs::exists(&path) {
            continue;
        }
        let model = decode(&kumite_fs::read(&path)?)?;
        for p in model.prims.iter().filter(|p| !p.hidden && p.count > 0) {
            let name = p.texture.and_then(|i| model.images.get(i)).map_or("", |i| i.name.as_str());
            if loose(name, p.count) {
                continue;
            }
            let (vertices, indices) = mesh(&model, p)?;
            let vertices = vertices
                .iter()
                .map(|v| {
                    let [r, g, b, a] = v.color;
                    StaticVertex { pos: (Vec3::from(v.pos) + offset).to_array(), uv: v.uv, color: [r.sqrt(), g.sqrt(), b.sqrt(), a], cell: [0.; 4], normal: [0.; 4] }
                })
                .collect::<Vec<_>>();
            let indices = indices
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|ix| {
                    let tri = ix.map(|i| Vec3::from(vertices[i as usize].pos));
                    !obstructs(tri) && !(name == "cy_bonsai_t01" && tri.iter().any(|v| v.distance(tri[0]) > 15.))
                })
                .flatten()
                .copied()
                .collect::<Vec<_>>();
            if !indices.is_empty() {
                scene.statics.push(r.static_mesh(&vertices, &indices, texture(r, &model, p)))
            }
        }
    }
    ensure!(!scene.statics.is_empty(), "empty MKD stage");
    Ok((scene, label))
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

pub fn impact(blocked: bool, limb: u32) -> bool {
    let id = if blocked { 3280 + limb % 4 } else { 3284 + limb % 8 };
    effect(id, 0.74)
}

pub fn effect(id: u32, volume: f32) -> bool {
    let path = format!("assets/packs/mkd/sfx/{id}.wav");
    if kumite_sdk::file_size(&path).is_none() {
        return false;
    }
    kumite_sdk::sound_file(kumite_sdk::SoundFile { path: &path, volume, speed: 1., voice: None, loop_at: None });
    true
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
    fn stage_culling_preserves_the_floor_and_distant_scenery() {
        assert!(!obstructs([Vec3::X, Vec3::Z, Vec3::NEG_X]));
        assert!(obstructs([Vec3::ZERO, Vec3::X, Vec3::Y]));
        assert!(!obstructs([Vec3::X * 6., Vec3::X * 7., Vec3::X * 6. + Vec3::Y]));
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
                ensure!(body.blood.is_some() && body.flash.is_some(), "missing MKD effects for {choice}");
                for down in [false, true] {
                    g.step(Pad { buttons: 3, down, ..Default::default() }, &View { position: Vec3::X, ..Default::default() }, Vec3::X, Phase::Fight);
                    assert!(g.view().guard);
                    assert_eq!(g.view().crouch, down);
                }
                let opponent = View { position: Vec3::X, ..Default::default() };
                g.reset(Vec3::ZERO, Vec3::X);
                ensure!(g.rig().legs().is_some(), "invalid rig {choice}");
                let stance = g.motion();
                for style in 0..2 {
                    if style == 1 {
                        g.step(Pad { buttons: TAG, ..Default::default() }, &opponent, Vec3::X, Phase::Fight);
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
                        ensure!(seen, "missing strike {i} for {choice}");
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
}
