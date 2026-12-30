//! Hair, tassels and skirts of Deception's fighters: chains of bones that no clip moves, so they hang by themselves
//! here, held off the body.
use glam::{Mat4, Quat, Vec3};
use kumite_assets::console::formats::gltf_model::ModelData;
use ok_pak_common::rig::{
    Joint::{self, *},
    Rig,
};

/// Metres a tick each tick, at 60 of them: twice the world's, or a skirt flies at every step.
const GRAVITY: f32 = 2. * 9.8 / 3600.;
/// How much of the way back to its place in the clips a long chain goes a tick.
const LOOSE: f32 = 0.006;
/// What is left of its speed.
const DRAG: f32 = 0.88;
/// A shorter chain is a lock that keeps its shape, or a part of the body.
const SHORTEST: f32 = 0.15;
/// What a chain cannot go through: limbs from one joint to the next, and how thick they are.
const BODY: [(Joint, Joint, f32); 8] =
    [(Hips, Chest, 0.13), (Chest, Head, 0.12), (Head, Head, 0.12), (ThighL, KneeL, 0.09), (ThighR, KneeR, 0.09), (KneeL, FootL, 0.07), (KneeR, FootR, 0.07), (Hips, Hips, 0.14)];

struct Link {
    bone: usize,
    parent: usize,
    /// In its parent's space.
    local: Mat4,
    /// Where its far end is, in its own space.
    end: Vec3,
    /// How much of the way back to its place in the clips it goes a tick.
    hold: f32,
    /// How near each part of the body lets it come: no thicker than the model leaves room for at rest.
    room: [f32; BODY.len()],
    /// The far end and where it was a tick ago.
    at: Vec3,
    was: Vec3,
    /// ... and where it would be without swinging.
    rest: Vec3,
}

pub struct Sway {
    /// Parents first.
    links: Vec<Link>,
    limbs: [Option<[usize; 2]>; BODY.len()],
    settled: Option<Vec3>,
}

fn limb([a, b]: [usize; 2], pose: &[Mat4]) -> Option<[Vec3; 2]> {
    let up = |m: &Mat4| m.w_axis.truncate();
    let (from, to) = (up(pose.get(a)?), up(pose.get(b)?));
    // (a head goes on above its joint)
    Some(if a == b { [from, from + Vec3::Y * 0.1] } else { [from, to] })
}

fn nearest([a, b]: [Vec3; 2], p: Vec3) -> Vec3 {
    let d = b - a;
    a + d * ((p - a).dot(d) / d.length_squared().max(1e-6)).clamp(0., 1.)
}

impl Sway {
    pub fn new(model: &ModelData, rig: &Rig, inverse_bind: &[Mat4]) -> Self {
        let bind: Vec<_> = inverse_bind.iter().map(Mat4::inverse).collect();
        let place = |i: usize| bind[i].w_axis.truncate();
        let bone_of = |node: usize| model.joints.iter().position(|&n| n == node);
        let parent = |i: usize| model.nodes[model.joints[i]].parent.and_then(bone_of);
        let swings = |i: usize| model.nodes[model.joints[i]].name.starts_with("bone_20");
        let after = |i: usize| (0..bind.len()).filter(move |&k| swings(k) && parent(k) == Some(i));
        let next = |i: usize| after(i).next();
        let limbs = BODY.map(|(a, b, _)| Some([rig.slot(a)?, rig.slot(b)?]));
        let mut links = vec![];
        // (a fork's other branches are chains of their own)
        for first in (0..bind.len()).filter(|&i| swings(i) && parent(i).is_some_and(|p| !swings(p) || next(p) != Some(i))) {
            let branch = parent(first).is_some_and(swings);
            let mut chain = vec![first];
            while let Some(i) = chain.last().and_then(|&i| next(i)).filter(|i| !chain.contains(i)) {
                chain.push(i);
            }
            let long: f32 = chain.windows(2).map(|w| place(w[0]).distance(place(w[1]))).sum();
            if !branch && (long < SHORTEST || place(chain[chain.len() - 1]).y > place(first).y) {
                continue;
            }
            for (k, &bone) in chain.iter().enumerate() {
                let Some(above) = parent(bone) else { continue };
                let local = bind[above].inverse() * bind[bone];
                let end = chain.get(k + 1).map_or_else(|| inverse_bind[bone].transform_vector3(place(bone) - place(above)), |&n| inverse_bind[bone].transform_point3(place(n)));
                let tip = bind[bone].transform_point3(end);
                // (what forks right at the body, a hat or a head of hair, does not swing itself)
                let stiff = k == 0 && !branch && after(bone).count() > 1;
                let room = std::array::from_fn(|c| limbs[c].filter(|_| !stiff).and_then(|l| limb(l, &bind)).map_or(0., |l| BODY[c].2.min(nearest(l, tip).distance(tip) * 0.95)));
                let hold = if stiff {
                    1.
                } else if long < 0.3 {
                    2.5 * GRAVITY / long.max(0.05)
                } else {
                    LOOSE
                };
                links.push(Link { bone, parent: above, local, end, hold, room, at: Vec3::ZERO, was: Vec3::ZERO, rest: Vec3::ZERO });
            }
        }
        Self { links, limbs, settled: None }
    }

    fn tick(&mut self, pose: &[Mat4]) {
        let limbs = self.limbs.map(|l| l.and_then(|l| limb(l, pose)));
        let mut clip = pose.to_vec();
        for i in 0..self.links.len() {
            let moved = self.links[..i].iter().rfind(|l| l.bone == self.links[i].parent).map_or(Vec3::ZERO, |l| l.at - l.rest);
            let l = &mut self.links[i];
            clip[l.bone] = clip[l.parent] * l.local;
            let (root, rest) = (clip[l.bone].w_axis.truncate(), clip[l.bone].transform_point3(l.end));
            let (from, long) = (root + moved, root.distance(rest));
            l.rest = rest;
            let speed = (l.at - l.was) * DRAG;
            l.was = l.at;
            l.at += speed + Vec3::NEG_Y * GRAVITY;
            l.at += (rest - l.at) * l.hold;
            for (body, room) in limbs.iter().zip(l.room) {
                if let Some(body) = body {
                    let on = nearest(*body, l.at);
                    let off = l.at - on;
                    if off.length_squared() < room * room {
                        l.at = on + off.normalize_or(Vec3::X) * room;
                    }
                }
            }
            l.at = from + (l.at - from).normalize_or(Vec3::NEG_Y) * long;
        }
    }

    /// Hangs everything on `pose`, `ticks` later than the last time.
    pub fn hang(&mut self, pose: &mut [Mat4], ticks: u32) {
        let Some(root) = pose.first().map(|m| m.w_axis.truncate()).filter(|p| p.is_finite() && !self.links.is_empty()) else { return };
        let mut ticks = ticks;
        if self.settled.is_none_or(|last| last.distance(root) > 1.) {
            let mut clip = pose.to_vec();
            for l in &mut self.links {
                clip[l.bone] = clip[l.parent] * l.local;
                l.at = clip[l.bone].transform_point3(l.end);
                l.was = l.at;
            }
            ticks = 90;
        }
        self.settled = Some(root);
        for _ in 0..ticks {
            self.tick(pose);
        }
        for l in &self.links {
            let m = pose[l.parent] * l.local;
            let from = m.w_axis.truncate();
            let turn = Quat::from_rotation_arc((m.transform_point3(l.end) - from).normalize_or(Vec3::NEG_Y), (l.at - from).normalize_or(Vec3::NEG_Y));
            pose[l.bone] = Mat4::from_translation(from) * Mat4::from_quat(turn) * Mat4::from_translation(-from) * m;
        }
    }

    /// Where each free chain begins and ends, and how long it is.
    #[cfg(test)]
    pub fn ends(&self, pose: &[Mat4]) -> Vec<(Vec3, Vec3, f32)> {
        let chains = self.links.chunk_by(|a, b| b.parent == a.bone).filter(|c| c[0].hold == LOOSE);
        chains.map(|c| (pose[c[0].bone].w_axis.truncate(), pose[c[c.len() - 1].bone].transform_point3(c[c.len() - 1].end), c.iter().map(|l| l.end.length()).sum())).collect()
    }
}
