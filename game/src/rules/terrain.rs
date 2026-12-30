//! Render-only leg targets on the selected arena. Sample the same world pose
//! for the skin and its accessories without feeding corrections into combat.
use super::{
    participants::FORMS,
    party::{Party, MAX},
    Fighter, Match, Phase, Title,
};
use glam::{Mat4, Quat, Vec3};
use std::{
    array,
    f32::consts::{PI, TAU},
    sync::{Arc, OnceLock},
};
use tekken_pak::rules::feet;

struct Leg {
    joints: [usize; 3],
    branches: [Vec<usize>; 3],
}

impl Leg {
    fn pair(fighter: &Fighter) -> Option<[Self; 2]> {
        let rig = fighter.rig(0)?;
        Some(rig.legs()?.map(|joints| Self { joints, branches: array::from_fn(|i| rig.descendants(&joints[i..])) }))
    }

    fn solve(&self, pose: &mut [Mat4], lift: f32, tilt: Quat, forward: Vec3) {
        ok_pak_common::ik::solve_leg(pose, self.joints, Mat4::IDENTITY, lift, tilt, forward, |pose, joint, pivot, q| {
            let Some(k) = self.joints.iter().position(|&n| n == joint) else { return };
            let delta = Mat4::from_rotation_translation(q, pivot - q * pivot);
            for &i in &self.branches[k] {
                if let Some(bone) = pose.get_mut(i) {
                    *bone = delta * *bone;
                }
            }
        });
    }
}

/// The most a head turns from where its own motion has it, sideways and up or down (radians).
const TURN: [f32; 2] = [1.1, 0.9];

struct Gaze {
    head: usize,
    branch: Vec<usize>,
    /// Where the face looks in the head's own space.
    front: Vec3,
}

impl Gaze {
    fn of(fighter: &Fighter) -> Option<Self> {
        use ok_pak_common::rig::Joint::*;
        let rig = fighter.rig(0)?;
        let at = |j| Some(rig.bind.get(rig.slot(j)?)?.w_axis.truncate());
        // (Tekken Tag's joint there is the neck, whose turn it shares out between that and the head after it)
        let head = rig.slot(Head)? + usize::from(fighter.title() == Title::Ttt);
        let front = rig.bind[head].inverse().transform_vector3((at(ThighR)? - at(ThighL)?).cross(at(Head)? - at(Hips)?)).try_normalize()?;
        Some(Self { head, branch: rig.descendants(&[head]), front })
    }
    /// How far the face is from looking at `foe`, sideways and up or down; none for one with their back to them.
    fn miss(&self, pose: &[Mat4], forward: Vec3, foe: Vec3) -> Option<[f32; 2]> {
        let head = pose.get(self.head)?;
        let (face, to) = (head.transform_vector3(self.front).try_normalize()?, (foe - head.w_axis.truncate()).try_normalize()?);
        let turned = |v: Vec3| v.x.atan2(v.z);
        let side = (turned(to) - turned(face) + PI).rem_euclid(TAU) - PI;
        (side.abs() < 2.2 && forward.dot(to) > 0.2).then(|| [side, to.y.asin() - face.y.asin()])
    }
    fn turn(&self, pose: &mut [Mat4], [side, up]: [f32; 2]) {
        let at = pose[self.head].w_axis.truncate();
        let aside = Quat::from_rotation_y(side);
        let face = aside * pose[self.head].transform_vector3(self.front);
        let q = Quat::from_axis_angle(face.cross(Vec3::Y).normalize_or(Vec3::X), up) * aside;
        let turn = Mat4::from_rotation_translation(q, at - q * at);
        for &i in &self.branch {
            if let Some(bone) = pose.get_mut(i) {
                *bone = turn * *bone;
            }
        }
    }
}

/// Eases how much of `miss` a head makes up for, not the angle: that would lag behind a stance whose head sways (Tekken 3's
/// by half a radian), and the eyes would slide off whom they fight.
fn follow((turned, share): ([f32; 2], f32), miss: Option<[f32; 2]>) -> ([f32; 2], f32) {
    match miss {
        Some(miss) => {
            let share = share + (1. - share) * 0.2;
            (array::from_fn(|k| miss[k].clamp(-TURN[k], TURN[k]) * share), share)
        }
        None => (turned.map(|t| t * 0.8), share * 0.8),
    }
}

#[cfg(test)]
#[test]
fn a_look_stays_on_the_other_while_the_stance_sways() {
    let mut now = Default::default();
    for t in 0..120 {
        let sway = (t as f32 * 0.3).sin() * 0.5;
        now = follow(now, Some([sway, 0.]));
        assert!(t < 30 || (now.0[0] - sway).abs() < 0.01, "{t}");
    }
    let before = now.0[0];
    now = follow(now, None);
    assert_eq!(now.0[0], before * 0.8);
}

/// Cache per lineup, with separate joint indices for human and Beast forms.
#[derive(Default)]
pub struct FootPlacement {
    grid: feet::GroundIndex,
    legs: [[OnceLock<Option<[Leg; 2]>>; FORMS]; MAX],
    poses: [Option<Vec<Mat4>>; MAX],
    gazes: [[OnceLock<Option<Gaze>>; FORMS]; MAX],
    /// How far each head is turned now, and how much of the way to whom they fight.
    turned: [([f32; 2], f32); MAX],
}

impl FootPlacement {
    pub fn update(&mut self, game: &Match, ground: Option<&Arc<Vec<Vec3>>>) {
        self.update_all(game, None, ground)
    }
    /// `ground`: the arena's faces to stand on; in Dead or Alive 2's stages those drawn a little over or under its floor.
    pub fn update_all(&mut self, game: &Match, party: Option<&Party>, ground: Option<&Arc<Vec<Vec3>>>) {
        self.plant_all(game, party, ground);
        self.gaze(game, party);
    }

    /// Whoever stands free keeps their eyes on whom they fight, in every game.
    fn gaze(&mut self, game: &Match, party: Option<&Party>) {
        let count = party.map_or(2, Party::count);
        let seat = |i: usize| party.map_or_else(|| (&game.fighters[i], &game.views[i], game.pose_override[i].as_deref()), |p| (p.fighter(game, i), p.view(game, i), p.pose(game, i)));
        let mut poses: [Option<Vec<Mat4>>; MAX] = array::from_fn(|i| (i < count).then(|| seat(i).2.or(self.poses[i].as_deref()).map_or_else(|| game.drawn_pose(party, i, None), <[_]>::to_vec)));
        let gazes: [Option<&Gaze>; MAX] = array::from_fn(|i| (i < count).then(|| self.gazes[i][seat(i).0.form_index()].get_or_init(|| Gaze::of(seat(i).0)).as_ref()).flatten());
        let heads: [Option<Vec3>; MAX] = array::from_fn(|i| Some(poses[i].as_ref()?.get(gazes[i]?.head)?.w_axis.truncate()));
        for i in 0..count {
            let (f, v, paired) = seat(i);
            let foe = party.map_or(i ^ 1, |p| p.targets[i]);
            let free = !v.air && !v.down && v.health > 0 && paired.is_none() && matches!(game.phase, Phase::Ready | Phase::Fight | Phase::Ko);
            let miss = gazes[i].zip(poses[i].as_ref()).zip(heads[foe]).filter(|_| free).and_then(|((g, pose), foe)| g.miss(pose, v.forward, foe));
            self.turned[i] = follow(self.turned[i], miss);
            if paired.is_none()
                && self.turned[i].0.iter().any(|t| t.abs() > 0.01)
                && let (Some(g), Some(mut pose)) = (gazes[i], poses[i].take())
                && g.head < pose.len()
            {
                g.turn(&mut pose, self.turned[i].0);
                f.finish_paired_skin(&mut pose);
                self.poses[i] = Some(pose);
            }
        }
    }

    /// How far (degrees) seat `i`'s face is from looking at the other's head.
    #[cfg(test)]
    pub fn eyes(&self, game: &Match, i: usize) -> Option<f32> {
        let gazes = [0, 1].map(|k| Gaze::of(&game.fighters[k]));
        let pose = |k: usize| game.drawn_pose(None, k, self.pose(game, k));
        let foe = pose(1 - i).get(gazes[1 - i].as_ref()?.head)?.w_axis.truncate();
        let [side, up] = gazes[i].as_ref()?.miss(&pose(i), game.views[i].forward, foe)?;
        Some(side.hypot(up).to_degrees())
    }

    fn plant_all(&mut self, game: &Match, party: Option<&Party>, ground: Option<&Arc<Vec<Vec3>>>) {
        let ground = ground.filter(|g| !g.is_empty());
        self.poses = Default::default();
        if ground.is_none() && game.floors.is_none() && game.floor.is_none() && game.pen.as_ref().is_none_or(|p| p.height(Vec3::ZERO).is_none()) {
            return;
        }
        let surface = ground.map(|g| self.grid.surface(g));
        for i in 0..party.map_or(2, Party::count) {
            let (f, v, paired) = if let Some(p) = party { (p.fighter(game, i), p.view(game, i), p.pose(game, i)) } else { (&game.fighters[i], &game.views[i], game.pose_override[i].as_deref()) };
            let grow = game.growth(party, i);
            // Authored partner poses must follow the thrower's hands. A replay
            // preserves these overrides and both fighters' airborne state.
            if v.air || v.down || paired.is_some() {
                continue;
            }
            if let (Fighter::Tekken(_, t), Some(surface), None) = (f, surface.as_ref(), &game.floors) {
                // Keep the mesh-specific sole probes and twist bones for PS1 Tekken and Tag.
                let (mut pose, place) = t.pose(0);
                let place = grow.map_or(place, |g| g * place);
                let place = feet::plant_body(&t.bodies[0], &mut pose, place, *surface, t.shown_floor(0));
                self.poses[i] = Some(pose.into_iter().map(|m| place * m).collect());
                continue;
            }
            if !matches!(game.phase, Phase::Ready | Phase::Fight | Phase::Ko | Phase::Replay) {
                continue;
            }
            let Some(legs) = self.legs[i][f.form_index()].get_or_init(|| Leg::pair(f)) else { continue };
            let floor = game.ground_height(v.position, i);
            let sample = |p: Vec3| {
                if let Some(g) = game.floors.as_ref().filter(|_| !game.falling()).map(|f| f.ground()) {
                    let level = g.height(p.x, p.z);
                    // (its floor is a coarse grid: beams and sills stand out of it)
                    surface.as_ref().and_then(|s| s.under(p, level + 0.25)).filter(|s| s.0 > level - 0.25).unwrap_or_else(|| (level, Vec3::from(g.normal(p.x, p.z))))
                } else if let Some(surface) = &surface {
                    surface.under(p, floor + 0.6).unwrap_or((floor, Vec3::Y))
                } else {
                    (game.ground_height(p, i), Vec3::Y)
                }
            };
            let mut pose = f.pose(0);
            if let Some(grow) = grow {
                pose.iter_mut().for_each(|m| *m = grow * *m);
            }
            if plant(&mut pose, legs, floor, v.forward, sample) {
                f.finish_paired_skin(&mut pose);
                self.poses[i] = Some(pose);
            }
        }
    }

    /// World-space ankles and hip centre for terrain effects, including extra
    /// seats and paired moves. Airborne actors leave no marks.
    pub fn ground_contacts(&self, game: &Match, party: Option<&Party>, i: usize) -> Option<[Vec3; 3]> {
        let (f, v, paired) = if let Some(p) = party { (p.fighter(game, i), p.view(game, i), p.pose(game, i)) } else { (&game.fighters[i], &game.views[i], game.pose_override[i].as_deref()) };
        if v.air {
            return None;
        }
        let legs = self.legs[i][f.form_index()].get_or_init(|| Leg::pair(f)).as_ref()?;
        let own;
        let pose = if let Some(pose) = paired.or(self.poses[i].as_deref()) {
            pose
        } else {
            own = party.map_or(&game.reactions[i.min(1)], |p| p.seat(game, i).1).own_pose(f, 0);
            &own
        };
        let joint = |side: usize, at: usize| pose.get(legs[side].joints[at]).map(|m| m.w_axis.truncate());
        Some([joint(0, 2)?, joint(1, 2)?, (joint(0, 0)? + joint(1, 0)?) * 0.5])
    }

    pub fn joints(&self, game: &Match, seat: usize) -> [Vec3; 6] {
        game.pose_joints(seat, self.pose(game, seat))
    }

    /// Where any seat is placed, if not by its own game.
    pub fn shown<'a>(&'a self, game: &'a Match, party: Option<&'a Party>, seat: usize) -> Option<&'a [Mat4]> {
        party.and_then(|p| p.pose(game, seat)).or_else(|| self.pose(game, seat))
    }
    pub fn pose<'a>(&'a self, game: &'a Match, seat: usize) -> Option<&'a [Mat4]> {
        game.pose_override.get(seat).and_then(Option::as_deref).or(self.poses[seat].as_deref())
    }
}

/// Some skeletons place both ankle pivots almost 20 cm above the soles.
/// Use the lower ankle as a reference, then fade out over 15 cm of lift.
fn plant(pose: &mut [Mat4], legs: &[Leg; 2], floor: f32, forward: Vec3, sample: impl Fn(Vec3) -> (f32, Vec3)) -> bool {
    if legs.iter().flat_map(|leg| leg.joints).any(|i| i >= pose.len()) {
        return false;
    }
    let ankles = legs.each_ref().map(|leg| pose[leg.joints[2]].w_axis.truncate());
    if !ankles.iter().all(|p| p.is_finite()) {
        return false;
    }
    let clearance = (ankles[0].y.min(ankles[1].y) - floor + 0.025).clamp(0.15, 0.25);
    let targets = ankles.map(|ankle| {
        let w = (1. - (ankle.y - floor - clearance) / 0.15).clamp(0., 1.);
        if w <= 0. {
            return None;
        }
        let (height, normal) = sample(ankle);
        let normal = normal.normalize_or(Vec3::Y);
        if !height.is_finite() || normal.y < 0.5 || (height - floor).abs() > 0.6 {
            return None;
        }
        let q = Quat::from_rotation_arc(Vec3::Y, normal);
        let tilt = Quat::IDENTITY.slerp(q, w * (0.52 / q.angle_between(Quat::IDENTITY).max(0.52)));
        Some(((height - floor) * w, tilt))
    });
    if targets.iter().flatten().all(|&(dy, q)| dy.abs() < 1e-4 && q.xyz().length_squared() < 1e-8) {
        return false;
    }
    // Lower the pelvis with the lower foot instead of stretching the downhill leg.
    let base = targets.iter().flatten().map(|t| t.0).reduce(f32::min).unwrap_or(0.);
    for bone in pose.iter_mut() {
        bone.w_axis.y += base * bone.w_axis.w;
    }
    for (leg, target) in legs.iter().zip(targets) {
        if let Some((dy, q)) = target {
            leg.solve(pose, dy - base, q, forward);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stance() -> ([Leg; 2], Vec<Mat4>) {
        let legs = [0, 3].map(|i| Leg { joints: [i, i + 1, i + 2], branches: [vec![i, i + 1, i + 2], vec![i + 1, i + 2], vec![i + 2]] });
        let pose = [-0.24, 0.24].into_iter().flat_map(|x| [[1., 0.], [0.55, 0.12], [0.1, 0.]].map(|[y, z]| Mat4::from_translation(Vec3::new(x, y + 4., z)))).collect();
        (legs, pose)
    }

    #[test]
    fn a_turned_head_faces_the_foe() {
        let gaze = Gaze { head: 1, branch: vec![1], front: Vec3::Z };
        let mut pose = vec![Mat4::IDENTITY, Mat4::from_rotation_translation(Quat::from_rotation_y(0.5) * Quat::from_rotation_x(0.3), Vec3::Y * 1.6)];
        let foe = Vec3::new(-0.4, 2., 1.5);
        let miss = gaze.miss(&pose, Vec3::Z, foe).unwrap();
        gaze.turn(&mut pose, miss);
        let left = gaze.miss(&pose, Vec3::Z, foe).unwrap();
        assert!(left.iter().all(|t| t.abs() < 0.001), "{left:?}");
        assert!(gaze.miss(&pose, Vec3::Z, -foe).is_none());
    }

    #[test]
    fn two_heights_keep_leg_lengths_and_sole_slope() {
        let (legs, mut pose) = stance();
        let at = |m: Mat4| m.w_axis.truncate();
        let before = pose.clone();
        let normal = Vec3::new(-0.2, 1., 0.).normalize();
        assert!(plant(&mut pose, &legs, 4., Vec3::Z, |p| (if p.x < 0. { 3.94 } else { 4.12 }, normal)));
        for (i, height) in [(2, 4.04), (5, 4.22)] {
            let ankle = at(pose[i]);
            assert!((ankle.y - height).abs() < 0.001, "{ankle:?}");
            assert!(ankle.with_y(0.).distance(at(before[i]).with_y(0.)) < 0.001);
            assert!(pose[i].y_axis.truncate().distance(normal) < 0.001);
            for k in [i - 2, i - 1] {
                let length = |p: &[Mat4]| at(p[k]).distance(at(p[k + 1]));
                assert!((length(&before) - length(&pose)).abs() < 0.0001);
            }
        }
    }

    #[test]
    fn straight_leg_bends_toward_the_fighter_front() {
        let (legs, mut pose) = stance();
        pose[4].w_axis.z = 0.;
        assert!(plant(&mut pose, &legs, 4., Vec3::Z, |p| (if p.x > 0. { 4.1 } else { 4. }, Vec3::Y)));
        assert!(pose[4].w_axis.z > 0.);
        assert!((pose[5].w_axis.y - 4.2).abs() < 0.001);
        assert!(pose[5].w_axis.z.abs() < 0.001);
    }

    #[test]
    fn high_ankle_pivots_still_plant_both_feet() {
        let (legs, mut pose) = stance();
        for bone in &mut pose {
            bone.w_axis.y += 0.10;
        }
        pose[5].w_axis.y += 0.01;
        assert!(plant(&mut pose, &legs, 4., Vec3::Z, |p| (4. + 0.25 * p.x, Vec3::Y)));
        assert!((pose[2].w_axis.y - 4.14).abs() < 0.001);
        assert!((pose[5].w_axis.y - 4.27).abs() < 0.001);
    }

    #[test]
    fn level_floor_and_airborne_kick_keep_the_motion() {
        let (legs, mut pose) = stance();
        let same = pose.clone();
        assert!(!plant(&mut pose, &legs, 4., Vec3::Z, |_| (4., Vec3::Y)));
        assert_eq!(pose, same);
        pose[5].w_axis.y += 0.8;
        let kick = pose.clone();
        assert!(!plant(&mut pose, &legs, 4., Vec3::Z, |p| (if p.x > 0. { 4.2 } else { 4. }, Vec3::Y)));
        assert_eq!(pose, kick);
    }
}
