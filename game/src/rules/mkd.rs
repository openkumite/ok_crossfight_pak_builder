//! A Deception guest on the shared 60 Hz clock. Animations and contact
//! positions come from the disc. Damage and stun use Cross-fight units.
mod moves;
use super::{Pad, Phase};
use anyhow::{Context, Result};
use glam::{Mat4, Vec3};
use kumite_assets::console::formats::gltf_model::{self as gltf, ModelData};
use moves::{Action, Style};
use ok_pak_common::{
    input::TAG,
    rig::{Joint, Rig},
    versus::{Attack, Contact, Level, Sweep, View},
};
use std::sync::Arc;

struct Data {
    model: ModelData,
    styles: Vec<Style>,
    bind: Vec<Mat4>,
    spots: Vec<(usize, f32)>,
}

#[derive(Clone)]
pub struct Guest {
    data: Arc<Data>,
    pub(super) pos: Vec3,
    forward: Vec3,
    health: i32,
    style: usize,
    action: Action,
    frame: u32,
    stun: u32,
    buttons: u8,
    connected: bool,
    previous: Vec<Vec3>,
}

impl Guest {
    pub(crate) fn new(bytes: &[u8], mut model: ModelData, common: &ModelData) -> Result<Self> {
        let joint = |id: &str| model.joints.iter().position(|&j| model.nodes[j].name == id).with_context(|| format!("missing MKD joint {id}"));
        // Noob-Smoke has palms but no separate finger joints.
        let limbs = [
            (joint("bone_101c").or_else(|_| joint("bone_1018"))?, joint("bone_1014")?),
            (joint("bone_101d").or_else(|_| joint("bone_1019"))?, joint("bone_1015")?),
            (joint("bone_100a")?, joint("bone_1004")?),
            (joint("bone_100b")?, joint("bone_1005")?),
        ];
        let mut spots = Vec::new();
        for (name, r) in [("1010", 0.16), ("1009", 0.21), ("1006", 0.21), ("1000", 0.21), ("1004", 0.14), ("1005", 0.14), ("1007", 0.12), ("1008", 0.12), ("1014", 0.11), ("1015", 0.11)] {
            spots.push((joint(&format!("bone_{name}"))?, r));
        }
        let styles = moves::prepare(bytes, &mut model, common, limbs)?;
        let bind = model.inverse_bind.iter().map(|m| m.inverse()).collect();
        // GPU resources belong to the presentation. Rollback and replay only
        // share the immutable skeleton, clips and measured timing.
        model.vertices = vec![];
        model.images = vec![];
        model.indices = vec![];
        model.prims = vec![];
        let data = Arc::new(Data { model, styles, bind, spots });
        Ok(Self { data, pos: Vec3::ZERO, forward: Vec3::X, health: 10000, style: 0, action: Action::Stand, frame: 0, stun: 0, buttons: 0, connected: false, previous: vec![] })
    }
    pub(crate) fn rig(&self) -> Rig {
        use Joint::*;
        let model = &self.data.model;
        let parent = model.joints.iter().map(|&j| model.nodes[j].parent.and_then(|p| model.joints.iter().position(|&n| n == p))).collect();
        let kind = model
            .joints
            .iter()
            .map(|&j| {
                Some(match model.nodes[j].name.as_str() {
                    "bone_1000" => Hips,
                    "bone_1006" => Waist,
                    "bone_1009" => Chest,
                    "bone_1010" => Head,
                    "bone_100c" => CollarL,
                    "bone_100f" => ArmL,
                    "bone_1014" => ElbowL,
                    "bone_1018" => HandL,
                    "bone_100e" => CollarR,
                    "bone_1011" => ArmR,
                    "bone_1015" => ElbowR,
                    "bone_1019" => HandR,
                    "bone_1001" => ThighL,
                    "bone_1004" => KneeL,
                    "bone_1007" => FootL,
                    "bone_100a" => ToeL,
                    "bone_1002" => ThighR,
                    "bone_1005" => KneeR,
                    "bone_1008" => FootR,
                    "bone_100b" => ToeR,
                    _ => return None,
                })
            })
            .collect();
        Rig::new(self.data.bind.clone(), parent, kind, 1., None)
    }
    fn style(&self) -> &Style {
        &self.data.styles[self.style]
    }
    pub fn position(&self) -> Vec3 {
        self.pos
    }
    pub fn motion(&self) -> String {
        self.style().clip(self.action).to_owned()
    }
    pub(super) fn checksum(&self) -> u64 {
        u64::from(self.frame) | (u64::from(self.stun) << 32) | (u64::from(self.buttons) << 48) | ((self.style as u64) << 56) | (u64::from(self.connected) << 63)
    }
    fn begin(&mut self, action: Action) {
        self.action = action;
        self.frame = 0;
        self.connected = false;
    }
    pub fn pose(&mut self, at: Vec3, forward: Vec3, won: bool) {
        self.pos = at;
        self.forward = forward.with_y(0.).try_normalize().unwrap_or(Vec3::X);
        self.begin(if won { Action::Win } else { Action::Stand });
        self.previous.clear();
        self.stun = 0;
        self.buttons = 0;
    }
    pub fn reset(&mut self, at: Vec3, other: Vec3) {
        self.health = 10000;
        self.style = 0;
        self.pose(at, other - at, false);
    }
    pub fn shift(&mut self, d: Vec3) {
        self.pos += d;
    }
    // Camera, terrain, throws and the Tekken 4 reaction adapter all operate
    // on world joint frames. Apply inverse binds only at the GPU boundary.
    pub fn matrices(&self) -> Vec<Mat4> {
        let m = &self.data.model;
        let clip = &m.clips[self.style().clip(self.action)];
        let sec = self.frame as f32 / 60.;
        let duration = clip.duration.max(0.001);
        let t = match self.action {
            Action::Strike(i) => duration * self.frame as f32 / self.style().strikes[i].frames as f32,
            Action::Fall => sec.min(duration * 0.78),
            Action::Hit | Action::BodyHit => sec.min(duration),
            _ => sec % duration,
        };
        let world = Mat4::from_translation(self.pos) * Mat4::from_rotation_y(self.forward.x.atan2(self.forward.z));
        gltf::pose(m, Some(clip), t, false).into_iter().zip(&self.data.bind).map(|(p, b)| world * p * *b).collect()
    }
    pub(crate) fn inverse_bind(&self) -> &[Mat4] {
        &self.data.model.inverse_bind
    }
    fn joints(&self) -> Vec<Vec3> {
        self.matrices().into_iter().map(|p| p.w_axis.truncate()).collect()
    }
    pub fn free(&self) -> bool {
        self.health > 0 && self.stun == 0 && !matches!(self.action, Action::Strike(_))
    }
    pub fn step(&mut self, pad: Pad, other: &View, axis: Vec3, phase: Phase) {
        use Action::*;
        self.previous = self.joints();
        self.frame = self.frame.wrapping_add(1);
        if self.health == 0 || phase != Phase::Fight {
            return;
        }
        let pressed = pad.buttons & !self.buttons;
        self.buttons = pad.buttons;
        if self.stun > 0 {
            self.stun -= 1;
            if self.stun > 0 {
                return;
            }
        }
        if let Strike(i) = self.action {
            let strike = &self.style().strikes[i];
            if self.frame < strike.frames {
                if self.frame <= strike.peak && self.pos.distance(other.position) > 0.77 {
                    self.pos += self.forward * 0.012;
                }
                return;
            }
            self.begin(Stand);
        }
        self.forward = (other.position - self.pos).with_y(0.).try_normalize().unwrap_or(self.forward);
        // Use chords so the keyboard and four-button touch layout can
        // both guard and change styles. Leave Target for party lock-on.
        let change = pad.buttons & 12 == 12;
        if pressed & TAG != 0 || (change && pressed & 12 != 0) {
            self.style = (self.style + 1) % self.data.styles.len();
            self.begin(Stand);
            return;
        }
        let horizontal = f32::from(i8::from(pad.right) - i8::from(pad.left));
        let forward = axis.dot(self.forward) * horizontal;
        let block = pad.buttons & 3 == 3;
        let guard = block || forward < 0.;
        if !block && !change && pressed & 15 != 0 {
            let index = pressed.trailing_zeros() as usize + 4 * usize::from(pad.down);
            self.begin(Strike(index));
            return;
        }
        let action = if guard && pad.down {
            LowBlock
        } else if block {
            Block
        } else if pad.up || (pad.down && forward > 0.) {
            self.pos += axis.cross(Vec3::Y) * if pad.up { -0.039 } else { 0.039 };
            if pad.up {
                Left
            } else {
                Right
            }
        } else if pad.down {
            Duck
        } else if horizontal != 0. {
            self.pos += axis * horizontal * if guard { 0.032 } else { 0.049 };
            if guard {
                Retreat
            } else {
                Advance
            }
        } else {
            Stand
        };
        if action != self.action {
            self.begin(action)
        }
    }
    pub fn body(&self) -> Vec<Sweep> {
        let p = self.pos + Vec3::Y * 0.82;
        vec![Sweep { from: p, to: p, radius: 0.31 }]
    }
    pub fn view(&self) -> View {
        use Action::*;
        let now = self.joints();
        let sweep = |i: usize, radius| Sweep { from: self.previous.get(i).copied().unwrap_or(now[i]), to: now[i], radius };
        let hurt = self.data.spots.iter().map(|&(i, r)| sweep(i, r)).collect();
        let attack = if let Strike(i) = self.action
            && !self.connected
            && self.frame.abs_diff(self.style().strikes[i].peak) <= 2
        {
            let strike = &self.style().strikes[i];
            let damage = [580, 810, 890, 1150, 440, 950, 620, 820][i];
            let level = match i {
                0 | 1 => Level::High,
                6 | 7 => Level::Low,
                _ => Level::Mid,
            };
            // Sweep along the forearm or shin as well as its tip. In close
            // quarters a boot can already be beyond the other player.
            let tip = sweep(strike.limb, 0.155);
            let hinge = sweep(strike.hinge, 0.12);
            let volumes = [0., 0.3, 0.6, 0.9].map(|t| Sweep { from: tip.from.lerp(hinge.from, t), to: tip.to.lerp(hinge.to, t), radius: tip.radius + (hinge.radius - tip.radius) * t }).to_vec();
            Some(Attack {
                name: self.motion(),
                level,
                damage,
                native_damage: damage / 100,
                impulses: None,
                turn: None,
                limb: strike.limb as u32,
                kick: Some(i & 2 != 0),
                stun: 14,
                knockdown: false,
                counter_knockdown: i == 5,
                rise: None,
                counter_stun: 19,
                guard_stun: 6,
                counter_damage: damage * 5 / 4,
                unblockable: false,
                volumes,
            })
        } else {
            None
        };
        View {
            position: self.pos,
            forward: self.forward,
            health: self.health,
            guard: matches!(self.action, Block | LowBlock | Retreat),
            crouch: matches!(self.action, Duck | LowBlock | Strike(4..=7)),
            down: self.health == 0,
            attacking: matches!(self.action, Strike(_)),
            hurt,
            attack,
            head: Some(now[self.data.spots[0].0] + Vec3::Y * 0.15),
            ..Default::default()
        }
    }
    pub(crate) fn swing(&self) -> Option<bool> {
        if let Action::Strike(i) = self.action
            && self.frame + 3 == self.style().strikes[i].peak
        {
            return Some(i & 2 != 0);
        }
        None
    }
    pub fn connected(&mut self, _: &Contact) {
        self.connected = true
    }
    pub fn hit(&mut self, h: &Contact, source: &View) {
        let away = (self.pos - source.position).with_y(0.).normalize_or_zero();
        if h.blocked {
            self.shift(away * 0.075);
            self.begin(if self.action == Action::LowBlock { Action::LowBlock } else { Action::Block });
            self.stun = h.attack.guard_stun.clamp(3, 24);
            return;
        }
        self.shift(away * 0.19);
        self.health = (self.health - h.attack.damage).max(0);
        self.begin(if self.health == 0 || h.attack.knockdown {
            Action::Fall
        } else if h.attack.level == Level::High {
            Action::Hit
        } else {
            Action::BodyHit
        });
        self.stun = h.attack.stun.clamp(7, 75);
    }
    pub fn release(&mut self, v: &View) {
        self.pose(v.position, v.forward, false);
        self.health = v.health;
        self.begin(if v.health == 0 { Action::Fall } else { Action::BodyHit });
        self.stun = 12;
    }
}
