//! The converter keeps style groups in animation order. The glTF loader indexes
//! clips by name, so recover the order before choosing the two unarmed styles.
use anyhow::{ensure, Context, Result};
use glam::Vec3;
use kumite_assets::console::formats::gltf_model::{self as gltf, ModelData, Track};
use serde::Deserialize;

#[derive(Deserialize)]
struct Index {
    animations: Vec<Animation>,
}
#[derive(Deserialize)]
struct Animation {
    name: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Stand,
    Advance,
    Retreat,
    Left,
    Right,
    Duck,
    Block,
    LowBlock,
    Strike(usize),
    Hit,
    BodyHit,
    Fall,
    Win,
}
pub(super) struct Strike {
    pub name: String,
    pub frames: u32,
    pub peak: u32,
    pub limb: usize,
    pub hinge: usize,
}
pub(super) struct Style {
    names: Vec<String>,
    pub strikes: Vec<Strike>,
}

impl Style {
    pub fn clip(&self, action: Action) -> &str {
        use Action::*;
        let prefix = match action {
            Stand => "STANCE__",
            Advance => "WALK_FORWARD__",
            Retreat => "WALK_BACKWARD__",
            Left => "WALK_LEFT__",
            Right => "WALK_RIGHT__",
            Duck => "DUCK_STANCE__",
            Block => return "BLOCK_A_LOOP",
            LowBlock => return "DUCK_BLOCK_LOOP",
            Hit => return "FACE1A",
            BodyHit => return "GUT1A",
            Fall => return "REACT1",
            Win => "VICTORY_LOOP__",
            Strike(i) => return &self.strikes[i].name,
        };
        self.names.iter().find(|s| s.starts_with(prefix)).unwrap_or(&self.names[0])
    }
}

// No contact markers in the archive. Time each attack at the first full
// extension of its striking hand or foot relative to the moving pelvis.
fn measure(model: &ModelData, name: &str, limbs: [(usize, usize); 2], root: usize) -> Strike {
    let clip = &model.clips[name];
    let frames = (clip.duration * 60.).round().clamp(22., 60.) as u32;
    let mut best = f32::NEG_INFINITY;
    let mut strike = Strike { name: name.to_string(), frames, peak: 0, limb: limbs[0].0, hinge: limbs[0].1 };
    for frame in 5..=frames * 2 / 3 {
        let t = clip.duration * frame as f32 / frames as f32;
        let pose = gltf::pose_globals(model, Some(clip), t, false);
        for (j, hinge) in limbs {
            let extension = pose[model.joints[j]].w_axis.z - pose[root].w_axis.z;
            if extension > best {
                best = extension;
                strike.peak = frame;
                strike.limb = j;
                strike.hinge = hinge;
            }
        }
    }
    strike
}

pub(super) fn prepare(bytes: &[u8], model: &mut ModelData, common: &ModelData, limbs: [(usize, usize); 4]) -> Result<Vec<Style>> {
    let len = u32::from_le_bytes(bytes.get(12..16).context("short MKD model")?.try_into()?) as usize;
    let index: Index = serde_json::from_slice(bytes.get(20..20usize.saturating_add(len)).context("missing GLB index")?)?;
    let mut groups: Vec<Vec<String>> = Vec::new();
    for a in index.animations {
        if !model.clips.contains_key(&a.name) {
            continue;
        }
        if a.name.starts_with("STANCE__") {
            if groups.len() == 2 {
                break;
            }
            groups.push(Vec::new());
        }
        if let Some(names) = groups.last_mut() {
            names.push(a.name)
        }
    }
    ensure!(!groups.is_empty(), "no MKD stance");

    // Shared reactions use a reference skeleton. Joint order differs between
    // characters and even between outfits, so remap every channel by name.
    for tag in ["BLOCK_A_LOOP", "DUCK_BLOCK_LOOP", "FACE1A", "GUT1A", "REACT1"] {
        let (_, src) = common.clips.iter().filter(|(name, _)| name.split_once("__").is_some_and(|(id, _)| id == tag)).min_by_key(|(name, _)| *name).with_context(|| format!("missing MKD {tag}"))?;
        let mut clip = src.clone();
        clip.channels.retain_mut(|ch| {
            let Some(i) = model.nodes.iter().position(|n| n.name == common.nodes[ch.node].name) else { return false };
            ch.node = i;
            true
        });
        model.clips.insert(tag.into(), clip);
    }
    let root = model.nodes.iter().position(|n| n.name == "bone_1000").context("missing MKD pelvis")?;
    model.clips.retain(|name, _| !name.contains("__") || groups.iter().any(|g| g.contains(name)));
    // Match movement owns horizontal displacement. Keep the root's vertical
    // motion and the residual sway of the original walk cycle.
    for clip in model.clips.values_mut() {
        for ch in &mut clip.channels {
            if ch.node == root
                && let Track::T(keys) = &mut ch.track
                && let Some(&start) = keys.first()
            {
                let delta = keys[keys.len() - 1] - start;
                let last = (keys.len() - 1).max(1) as f32;
                for (i, v) in keys.iter_mut().enumerate() {
                    let drift = (*v - start - delta * (i as f32 / last)).clamp(Vec3::splat(-0.3), Vec3::splat(0.3));
                    v.x = drift.x;
                    v.z = drift.z;
                }
            }
        }
    }
    let mut styles = Vec::new();
    for names in groups {
        let mut strikes = Vec::new();
        for i in 0..8 {
            let prefix = if i >= 4 { "DUCK_ATTACK" } else { "ATTACK" };
            let kick = i & 2 != 0;
            let kind = if kick { "KICK" } else { "PUNCH" };
            let mut matching = names.iter().filter(|s| s.starts_with(prefix) && s.contains(kind));
            let numbered = format!("{prefix}{}__", 1 + i % 4);
            let name = if i >= 4 { names.iter().find(|s| s.starts_with(&numbered)) } else { None }
                .or_else(|| matching.nth(i % 2))
                .or_else(|| names.iter().find(|s| s.starts_with(prefix) && s.contains(kind)))
                .or_else(|| names.iter().find(|s| s.starts_with(&numbered)))
                .or_else(|| names.iter().find(|s| s.starts_with("ATTACK")))
                .context("missing MKD strike")?;
            let pair = if kick { [limbs[2], limbs[3]] } else { [limbs[0], limbs[1]] };
            strikes.push(measure(model, name, pair, root));
        }
        styles.push(Style { names, strikes });
    }
    Ok(styles)
}
