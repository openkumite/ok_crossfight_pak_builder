//! One world, Tekken 4's. Whoever is hit, thrown down or knocked off his feet moves as Tekken 4 moves a struck fighter:
//! its reactions, launches, gravity, juggles, wall hits, falls and get-ups. A Tekken 4 fighter of the match's own does
//! it in the struck one's place, unseen, and his pose is put on the struck fighter's bones at his own size. The struck
//! fighter's own controller runs on beside it for what stays his: health, voice, gauges. His own attacks, guard, steps
//! and throws are never touched.
use super::*;
use glam::Mat4;
use ok_pak_common::rig::{Joint, Rig};
use tekken::t4::T4Fight;
use tekken_sim::{
    crossover::{Attack, Sweep},
    t4::{Wall, HEALTH},
};

/// Frames from the pose shown before to the reaction's (a blow snaps), and back into the fighter's own stance.
const INTO: u32 = 3;
/// The same for one who is struck while his hips are lower than `LOW` metres: a launch has him upright at once.
const UP: u32 = 8;
const LOW: f32 = 0.5;
const BACK: u32 = 10;
/// A computer's fighter lies this long before it gets up.
const LIES: u32 = 24;

/// A pose left behind, with where its fighter stood.
#[derive(Clone)]
struct Left {
    pose: Vec<Mat4>,
    root: Vec3,
    frame: u32,
    frames: u32,
}
impl Left {
    /// Its way to `to`, whose fighter stands at `root` now.
    fn blend(&mut self, to: &mut [Mat4], root: Vec3) -> bool {
        self.frame += 1;
        let t = (self.frame as f32 / self.frames as f32).min(1.);
        let moved = root - self.root;
        for (to, from) in to.iter_mut().zip(&self.pose) {
            // (a hidden part has no size, so nothing to turn)
            if from.x_axis == glam::Vec4::ZERO || to.x_axis == glam::Vec4::ZERO {
                continue;
            }
            let (_, a, p) = from.to_scale_rotation_translation();
            let (scale, b, q) = to.to_scale_rotation_translation();
            *to = Mat4::from_scale_rotation_translation(scale, a.slerp(b, t), (p + moved).lerp(q, t));
        }
        self.frame >= self.frames
    }
}

/// A blow holds him whatever he would do: for so many ticks more, and draws him so many metres nearer.
#[derive(Clone)]
struct Stuck {
    ticks: u32,
    pull: f32,
    /// In ice he stays as he was, and only comes down to the floor.
    still: Option<Left>,
    /// The motion his foe's game gives him instead: his bones about his root on the floor, and where that has gone.
    motion: Arc<[(Vec<Mat4>, Vec3)]>,
}

/// How far (radians) to bow for a hand at `hand` from the hips to come down to `height` over them.
fn stoop_angle(hand: Vec3, forward: Vec3, height: f32) -> f32 {
    let (ahead, up) = (hand.dot(forward), hand.y);
    let reach = ahead.hypot(up);
    if up <= height || reach < 0.2 {
        return 0.;
    }
    (up.atan2(ahead) - (height / reach).clamp(-1., 1.).asin()).clamp(0., 0.7)
}

#[derive(Clone, Default)]
pub struct Reaction {
    /// None: a pak without Tekken 4, where every fighter reacts by its own game.
    body: Option<Box<T4Fight>>,
    walls: Arc<[Wall]>,
    /// The body's moves of a fighter on his feet with nothing holding him: its stance and its steps back.
    free: Arc<[u32]>,
    active: bool,
    frames: u32,
    lying: u32,
    /// The struck fighter's bones by its form, and how large he is beside the body.
    rig: Option<(usize, Arc<Rig>, f32, Arc<Rig>)>,
    left: Option<Left>,
    stuck: Option<Stuck>,
    /// His volumes as he came out of a reaction, for that frame: his own game poses him only in the next.
    held: Arc<[Sweep]>,
    /// How much larger than in his own game he is shown ([`size::of`]); none: as he is.
    grown: Option<f32>,
    /// How far a giant bends forward (radians) so that his blow meets a smaller one instead of passing over him.
    lean: f32,
    /// The computer plays this seat: it gets up by itself.
    pub cpu: bool,
}

fn leg(rig: &Rig) -> Option<f32> {
    let at = |j| Some(rig.bind.get(rig.slot(j)?)?.w_axis.truncate());
    use Joint::*;
    Some(at(ThighL)?.distance(at(KneeL)?) + at(KneeL)?.distance(at(FootL)?))
}
fn hips(rig: &Rig, pose: &[Mat4]) -> Option<Vec3> {
    let at = |j| Some(pose.get(rig.slot(j)?)?.w_axis.truncate());
    Some(at(Joint::ThighL)?.midpoint(at(Joint::ThighR)?))
}
/// A `source` man's pose on the bones of `own`, `size` times as large, his hips as high over the floor as his legs are long.
fn fitted(own: &Rig, source: &Rig, world: &[Mat4], size: f32, grown: Option<f32>, floor: f32) -> Option<Vec<Mat4>> {
    let mut out = own.map_drive(source, world);
    let hips = hips(source, world)?;
    if let Some(k) = grown {
        let grow = size::about(hips, k);
        out.iter_mut().for_each(|m| *m = grow * *m);
    }
    // A launch floats him from his hips' height, legs hanging: from the floor they would go through it.
    // (his body's joints: wings and tails hang lower)
    use Joint::*;
    let body = [Head, HandL, HandR, ElbowL, ElbowR, KneeL, KneeR, FootL, FootR, ToeL, ToeR];
    let lowest = body.iter().filter_map(|&j| Some(world.get(source.slot(j)?)?.w_axis.y)).fold(hips.y, f32::min);
    let up = (hips.y - floor) * (size - 1.) + (floor - lowest).max(0.) * size;
    out.iter_mut().for_each(|m| m.w_axis.y += up);
    Some(out)
}
fn units(yaw: Vec3) -> u16 {
    (yaw.x.atan2(yaw.z) * 65536. / std::f32::consts::TAU) as i32 as u16
}
/// The four attack buttons as Tekken 4 has them.
fn tekken_pad(p: Pad, native: bool) -> Pad {
    if native {
        return p;
    }
    let b = actions(p);
    Pad { buttons: u8::from(b.p) | u8::from(b.k) << 2 | u8::from(b.g) << 1, ..p }
}

/// The pad of one who steps back from `other` on a screen whose right is `axis`.
fn back_from(t: &T4Fight, other: &View, axis: Vec3, back: bool) -> Pad {
    let right = (other.position - t.crossover_position()).dot(axis) > 0.;
    Pad { left: back && right, right: back && !right, ..Pad::default() }
}

/// The moves of a fighter on his feet with nothing holding him: his stance and his steps back.
fn free_moves(t: &T4Fight) -> Arc<[u32]> {
    let mut probe = t.clone();
    let mut free = vec![];
    for back in [false, true] {
        probe.crossover_reset(Vec3::ZERO, 0);
        let other = View { position: Vec3::Z * 3., forward: -Vec3::Z, health: 10000, ..View::default() };
        for _ in 0..40 {
            free.push(probe.fight.p[0].mv);
            probe.crossover_step(back_from(&probe, &other, Vec3::X, back), &other, Vec3::X);
        }
    }
    free.sort_unstable();
    free.dedup();
    free.into()
}

impl Reaction {
    /// `body`: a Tekken 4 fighter in the match's metres (`crossover_calibrate`). `walls`: in thousandths of them.
    pub fn new(body: Box<T4Fight>, walls: &[Wall]) -> Self {
        let free = free_moves(&body);
        Self { walls: Self::native_walls(walls, body.crossover_scale()), body: Some(body), free, ..Self::default() }
    }
    /// Tekken 4's walls stand in its own units, which its fighters are drawn a little larger or smaller than.
    pub(super) fn native_walls(walls: &[Wall], scale: f32) -> Arc<[Wall]> {
        walls.iter().map(|(q, n)| (q.map(|c| c.map(|v| v / scale)), *n)).collect()
    }
    /// Other walls from now on, for the body or for `f` who is his own.
    pub(super) fn set_walls(&mut self, f: &mut Fighter, walls: &[Wall]) {
        if let Some(t) = &mut self.body {
            self.walls = Self::native_walls(walls, t.crossover_scale());
            t.fight.set_walls(self.walls.clone());
        } else if let Fighter::Tekken4(t) = f {
            self.walls = Self::native_walls(walls, t.crossover_scale());
            self.fence(f);
        }
    }
    /// Did this frame throw him into a wall?
    pub(super) fn walled(&self, f: &Fighter) -> bool {
        match (&self.body, f) {
            (Some(t), _) if self.active => t.fight.p[0].walled,
            (_, Fighter::Tekken4(t)) => t.fight.p[0].walled,
            _ => false,
        }
    }
    /// Turned about the height with all he does.
    pub(super) fn turn(&mut self, f: &mut Fighter, turn: f32) {
        match (&mut self.body, f) {
            (Some(t), _) if self.active => t.crossover_turn(turn),
            (_, Fighter::Tekken4(t)) => t.crossover_turn(turn),
            _ => {}
        }
    }
    /// Thrown about by no one's hand.
    pub(super) fn toss(&mut self, f: &mut Fighter, seen: &View, hit: &Contact) {
        if let Fighter::Tekken4(t) = f {
            return t.crossover_hit(0, hit);
        }
        let shown = self.bones().unwrap_or_else(|| self.own_pose(f, 0));
        self.strike(f, seen, seen.position.y, || shown, hit);
    }
    /// He comes down at `at` from a jump, looking `to`wards the one below.
    pub(super) fn leap(&mut self, f: &mut Fighter, at: Vec3, to: Vec3) {
        let seen = View { position: at, forward: to, health: f.view().health, air: true, ..View::default() };
        self.end();
        f.release(&View { air: false, ..seen.clone() });
        f.floor(at.y, true);
        if let Fighter::Tekken4(t) = f {
            let other = View { position: at + to * 1.5, forward: -to, health: 10000, ..View::default() };
            for _ in 0..12 {
                t.crossover_step(Pad { up: true, right: true, ..Pad::default() }, &other, to);
            }
            let back = at - t.crossover_position();
            t.crossover_shift(0, back.with_y(0.));
            self.fence(f);
        } else {
            let shown = self.own_pose(f, 0);
            self.enter(f, &seen, at.y, shown, INTO);
        }
    }
    /// The arena's walls for a Tekken 4 fighter, who is his own body; a new round or a throw takes them from him.
    pub(super) fn fence(&self, f: &mut Fighter) {
        if let Fighter::Tekken4(t) = f {
            t.fight.set_walls(self.walls.clone());
        }
    }
    pub fn active(&self) -> bool {
        self.active || self.stuck.is_some()
    }
    /// Does a blow still hold `f`? None: only his own game knows.
    pub(super) fn holds(&self, f: &Fighter) -> Option<bool> {
        match f {
            _ if self.stuck.is_some() => Some(true),
            Fighter::Tekken4(t) => Some(!self.free.contains(&t.fight.p[0].mv)),
            _ => self.body.is_some().then_some(self.active),
        }
    }
    pub fn end(&mut self) {
        (self.active, self.left, self.stuck) = (false, None, None);
    }
    /// The body itself while it stands in.
    pub(super) fn has_body(&self) -> bool {
        self.body.is_some()
    }
    pub fn body(&self) -> Option<&T4Fight> {
        self.body.as_deref().filter(|_| self.active)
    }

    /// The body takes `f`'s place as he is seen; `shown`: the pose he was drawn in.
    fn enter(&mut self, f: &Fighter, seen: &View, floor: f32, shown: Vec<Mat4>, frames: u32) {
        self.measure(f);
        let Some(t) = &mut self.body else { return };
        t.crossover_reset(seen.position.with_y(floor), units(seen.forward));
        t.fight.set_walls(self.walls.clone());
        (self.active, self.frames, self.lying, self.lean) = (true, 0, 0, 0.);
        self.left = Some(Left { pose: shown, root: seen.position, frame: 0, frames });
        // One who crouches or jumps is struck as such: the body gets there first, unseen.
        // (up alone is Tekken 4's sidestep: he jumps forward)
        let pad = Pad { down: seen.crouch, up: seen.air, right: seen.air, ..Pad::default() };
        if seen.crouch || seen.air {
            let other = View { position: seen.position + seen.forward * 1.5, forward: -seen.forward, health: 10000, ..View::default() };
            for _ in 0..12 {
                t.crossover_step(pad, &other, seen.forward);
            }
            let back = seen.position - t.crossover_position();
            t.crossover_shift(0, back.with_y(0.));
        }
    }
    fn measure(&mut self, f: &Fighter) {
        let form = f.form_index();
        if self.rig.as_ref().is_some_and(|r| r.0 == form) {
            return;
        }
        let Some(t) = &self.body else { return };
        let source = tekken::rig::rig(&t.characters[0], Some(t.crossover_scale()));
        self.rig = f.rig(0).and_then(|own| {
            let size = leg(&own)? * self.grown.unwrap_or(1.) / leg(&source)?;
            Some((form, Arc::new(own), if size.is_finite() { size.clamp(0.4, 2.) } else { 1. }, Arc::new(source)))
        });
    }

    /// He is struck. Returns false when he reacts by his own game (no Tekken 4 in the pak, or a guarded blow).
    pub(super) fn strike(&mut self, f: &Fighter, seen: &View, floor: f32, shown: impl FnOnce() -> Vec<Mat4>, hit: &Contact) -> bool {
        if self.body.is_none() || hit.blocked || matches!(f, Fighter::Tekken4(_)) {
            return false;
        }
        if !self.active {
            self.enter(f, seen, floor, shown(), INTO);
        } else if let Some(pose) = self.bones()
            && self.rig.as_ref().and_then(|r| hips(&r.1, &pose)).is_some_and(|h| h.y - floor < LOW)
        {
            self.left = Some(Left { pose, root: self.position(f), frame: 0, frames: UP });
        }
        if let Some(t) = &mut self.body {
            t.fight.p[0].health = (seen.health * HEALTH + 9999) / 10000;
            t.crossover_hit(0, hit);
            self.frames = 0;
        }
        true
    }

    /// Thrown to the floor: he lies and gets up as after any fall.
    pub(super) fn lie(&mut self, f: &Fighter, seen: &View, floor: f32, shown: Vec<Mat4>) {
        if self.body.is_none() || matches!(f, Fighter::Tekken4(_)) {
            return;
        }
        self.enter(f, &View { crouch: false, air: false, ..seen.clone() }, floor, shown, BACK);
        if let Some(t) = &mut self.body {
            t.crossover_release(seen.position.with_y(floor), seen.forward, seen.health, true);
            t.fight.set_walls(self.walls.clone());
        }
    }

    /// One frame of the body, his own controller beside it. True: he stands again.
    pub(super) fn step(&mut self, f: &mut Fighter, pad: Pad, other: &View, axis: Vec3, phase: Phase) -> bool {
        f.set_cpu(false, false);
        f.advance(Pad::default(), other, axis, phase);
        let health = f.view().health;
        // (a beast that is struck can turn back into a man)
        self.measure(f);
        let Some(t) = &mut self.body else { return true };
        self.frames += 1;
        let p = &mut t.fight.p[0];
        p.health = (health * HEALTH + 9999) / 10000;
        let down = p.is_down();
        self.lying = if down { self.lying + 1 } else { 0 };
        // On his feet the next move is his own game's: the body hears the buttons only while he falls and lies, and
        // tries to step back as he staggers, so that the first frame Tekken 4 lets him go is seen.
        let falls = down || t.crossover_view(0).air;
        let pad = if self.cpu && falls {
            Pad { up: self.lying > LIES, ..Pad::default() }
        } else if falls {
            tekken_pad(pad, f.tekken_buttons())
        } else {
            back_from(t, other, axis, self.stuck.is_none())
        };
        t.crossover_step(pad, other, axis);
        let at = t.crossover_position();
        f.shift((at - f.position()).with_y(0.));
        self.frames > 2 && health > 0 && self.free.contains(&t.fight.p[0].mv)
    }

    /// He goes on by himself, from the pose the body left him in.
    pub(super) fn leave(&mut self, f: &mut Fighter, phase: Phase) {
        let shown = self.still(f).or_else(|| self.bones());
        let v = self.view(f);
        (self.active, self.stuck) = (false, None);
        self.held = v.hurt.clone().into();
        f.release(&View { down: false, air: false, ..v.clone() });
        if phase == Phase::Fight {
            self.left = shown.map(|pose| Left { pose, root: v.position, frame: 0, frames: BACK });
        }
    }

    /// Held where he stands, in the pose he is `shown` in or stunned as Tekken 4 has him.
    fn seize(&mut self, f: &Fighter, shown: Vec<Mat4>, hold: super::mkd::Hold) {
        let still = hold.still.then(|| Left { pose: shown, root: self.position(f), frame: 0, frames: 0 });
        self.stuck = Some(Stuck { ticks: hold.ticks, pull: hold.pull, still, motion: Arc::default() });
    }
    #[cfg(test)]
    pub(crate) fn burns(&self) -> bool {
        self.stuck.as_ref().is_some_and(|s| !s.motion.is_empty())
    }
    /// Set on fire: he moves as the foe's game has him, then lies. `poses`: a man's of that game, on `source`.
    fn burn(&mut self, f: &Fighter, shown: Vec<Mat4>, source: &Rig, poses: Vec<(Vec<Mat4>, Vec3)>) {
        let Some(own) = f.rig(0) else { return };
        let Some(size) = leg(&own).zip(leg(source)).map(|(a, b)| a * self.grown.unwrap_or(1.) / b).filter(|k| k.is_finite()) else { return };
        let fit = |(pose, root): (Vec<Mat4>, Vec3)| Some((fitted(&own, source, &pose, size, self.grown, 0.)?, root));
        let Some(motion) = poses.into_iter().map(fit).collect::<Option<Arc<[_]>>>() else { return };
        let still = Left { pose: shown, root: self.position(f), frame: 0, frames: INTO };
        self.active = false;
        self.stuck = Some(Stuck { ticks: motion.len() as u32, pull: 0., still: Some(still), motion });
    }
    /// One frame of it. His own controller runs on unseen, for its sounds and its clocks.
    fn bear(&mut self, f: &mut Fighter, other: &View, axis: Vec3, phase: Phase) {
        let at = self.position(f);
        let Some(s) = &mut self.stuck else { return };
        s.ticks = s.ticks.saturating_sub(1);
        let step = s.pull * 0.18;
        s.pull -= step;
        let (over, frozen) = (s.ticks == 0, s.still.is_some());
        let mut walked = Vec3::ZERO;
        if let Some(still) = &mut s.still {
            let went = |n: u32| s.motion.get(n as usize).map(|m| m.1);
            walked = went(still.frame + 1).zip(went(still.frame)).map_or(Vec3::ZERO, |(to, from)| to - from);
            still.frame += 1;
        }
        let falls = !s.motion.is_empty();
        if self.active && !frozen {
            self.step(f, Pad::default(), other, axis, phase);
        } else {
            f.set_cpu(false, false);
            f.advance(Pad::default(), other, axis, phase);
        }
        // (as far as the fighters of Tekken stand from each other when they touch)
        let between = (other.position - at).with_y(0.);
        let to = between.normalize_or_zero() * step.min((between.length() - 0.95).max(0.));
        let back = if frozen { (at - self.position(f)).with_y(0.) } else { Vec3::ZERO };
        self.shift(f, back + to + walked);
        if over && falls {
            let shown = self.still(f).unwrap_or_default();
            let seen = View { down: true, ..self.view(f) };
            self.stuck = None;
            f.release(&seen);
            self.lie(f, &seen, self.position(f).y, shown);
            // (Tekken's burnt fall on their faces: shortcut 8, head where they looked)
            let own = if let Fighter::Tekken4(t) = f { Some(t) } else { self.body.as_mut().filter(|_| self.active) };
            if let Some(t) = own {
                let l = t.lists[0].clone();
                t.fight.p[0].play(&l, u32::from(l.moves.aliases[8]));
            }
        } else if over && (self.active || frozen) {
            self.leave(f, phase);
            self.fence(f);
        } else if over {
            self.stuck = None;
        }
    }
    /// The pose the ice keeps, on its way down to the floor.
    fn still(&self, f: &Fighter) -> Option<Vec<Mat4>> {
        let Stuck { still, motion, .. } = self.stuck.as_ref()?;
        let s = still.as_ref()?;
        if let Some((pose, _)) = motion.get(s.frame as usize).or(motion.last()) {
            let at = self.position(f);
            let mut pose: Vec<_> = pose.iter().map(|m| Mat4::from_translation(at) * *m).collect();
            // (`blend` counts its own frames)
            Left { frame: s.frame.min(s.frames), ..s.clone() }.blend(&mut pose, at);
            return Some(pose);
        }
        let lowest = s.pose.iter().map(|m| m.w_axis.y).fold(f32::MAX, f32::min);
        let fallen = 4.9 * (s.frame as f32 / 60.).powi(2);
        let by = (self.position(f) - s.root).with_y(0.) - Vec3::Y * fallen.min((lowest - s.root.y - 0.08).max(0.));
        Some(s.pose.iter().map(|m| Mat4::from_translation(by) * *m).collect())
    }

    pub fn grow(&mut self, k: f32) {
        self.grown = ((k - 1.).abs() > 0.002).then_some(k);
    }
    pub fn grown(&self) -> Option<f32> {
        self.grown
    }
    /// From where his own game has him to where the match does: larger or smaller about his feet.
    pub(crate) fn growth(&self, f: &Fighter) -> Option<Mat4> {
        self.grown.map(|k| size::about(f.position(), k))
    }
    /// His own pose (or his private partner's), as large as the match has it.
    pub(super) fn own_pose(&self, f: &Fighter, role: usize) -> Vec<Mat4> {
        let mut pose = f.pose(role);
        if let Some(grow) = self.growth(f) {
            pose.iter_mut().for_each(|m| *m = grow * *m);
        }
        if role == 0
            && let Some((turn, upper)) = self.bow(f, &pose)
        {
            upper.iter().for_each(|&i| pose[i] = turn * pose[i]);
        }
        pose
    }
    /// The bow of [`Self::lean`]: the turn about his hips, and the bones that take it.
    fn bow(&self, f: &Fighter, pose: &[Mat4]) -> Option<(Mat4, Vec<usize>)> {
        let (_, own, ..) = self.rig.as_ref().filter(|r| self.lean != 0. && r.0 == f.form_index())?;
        let at = pose.get(own.slot(Joint::Hips)?)?.w_axis.truncate();
        let side = Vec3::Y.cross(f.view().forward).try_normalize()?;
        let turn = Mat4::from_translation(at) * Mat4::from_axis_angle(side, self.lean) * Mat4::from_translation(-at);
        Some((turn, own.descendants(&[own.slot(Joint::Chest)?])))
    }
    /// His volumes bow with the bones they are nearest to.
    fn bend(&self, f: &Fighter, v: &mut View) {
        if self.lean == 0. {
            return;
        }
        let mut upright = f.pose(0);
        if let Some(grow) = self.growth(f) {
            upright.iter_mut().for_each(|m| *m = grow * *m);
        }
        let Some((turn, upper)) = self.bow(f, &upright) else { return };
        let near = |p: Vec3| (0..upright.len()).min_by(|&a, &b| upright[a].w_axis.truncate().distance_squared(p).total_cmp(&upright[b].w_axis.truncate().distance_squared(p)));
        for s in v.hurt.iter_mut().chain(v.attack.iter_mut().flat_map(|a| &mut a.volumes)) {
            if near(s.to).is_some_and(|i| upper.contains(&i)) {
                (s.from, s.to) = (turn.transform_point3(s.from), turn.transform_point3(s.to));
            }
        }
        v.head = v.head.map(|h| turn.transform_point3(h));
    }
    /// A step towards the bow his blow needs, or out of it.
    fn aim(&mut self, f: &Fighter, other: &View) {
        let want = if self.grown.is_some_and(|k| k > 1.) { self.stoop(f, other).unwrap_or(0.) } else { 0. };
        self.lean += (want - self.lean) * if want > self.lean { 0.5 } else { 0.15 };
        if self.lean < 0.01 {
            self.lean = 0.;
        }
    }
    fn stoop(&mut self, f: &Fighter, other: &View) -> Option<f32> {
        let me = f.view();
        if !me.attacking || me.air || other.down || other.air || other.crouch {
            return None;
        }
        self.measure(f);
        let mut pose = f.pose(0);
        if let Some(grow) = self.growth(f) {
            pose.iter_mut().for_each(|m| *m = grow * *m);
        }
        let own = &self.rig.as_ref()?.1;
        // the hand in front strikes, at the middle of the other's head
        let hand = [Joint::HandL, Joint::HandR].iter().filter_map(|&j| Some(pose.get(own.slot(j)?)?.w_axis.truncate())).max_by(|a, b| a.dot(me.forward).total_cmp(&b.dot(me.forward)))?;
        let hips = pose.get(own.slot(Joint::Hips)?)?.w_axis.truncate();
        let top = other.hurt.iter().map(|s| s.to.y + s.radius).fold(f32::MIN, f32::max);
        Some(stoop_angle(hand - hips, me.forward, top - 0.35 - hips.y))
    }
    /// What `f`'s own game measured, as large as he stands in the match.
    pub(super) fn sized_own(&self, f: &Fighter, v: &mut [Sweep]) {
        if let Some(k) = self.grown {
            size::sweeps(v, f.position(), k);
        }
    }
    /// `other` by his own game's measure: a long arm's reach stays what his game made it.
    pub(super) fn native(&self, f: &Fighter, other: &View) -> View {
        let mut v = other.clone();
        if let Some(k) = self.grown {
            size::view(&mut v, f.position(), 1. / k);
        }
        v
    }
    /// His own controller's frame. His steps are as long as his legs.
    fn advance(&self, f: &mut Fighter, pad: Pad, other: &View, axis: Vec3, phase: Phase) {
        let Some(k) = self.grown else { return f.advance(pad, other, axis, phase) };
        let from = f.position();
        f.advance(pad, &self.native(f, other), axis, phase);
        f.shift((f.position() - from).with_y(0.) * (k - 1.));
    }

    fn size(&self) -> f32 {
        self.rig.as_ref().map_or(1., |r| r.2)
    }
    /// The body's volumes at his size, about the floor under him.
    fn sized(&self, v: &mut [Sweep], root: Vec3) {
        size::sweeps(v, root, self.size());
    }
    pub(super) fn view(&self, f: &Fighter) -> View {
        let mut v = self.moving(f);
        if let Some(s) = &self.stuck {
            (v.attack, v.windup, v.attacking, v.guard) = (None, None, false, false);
            v.air &= s.still.is_none();
        }
        v
    }
    fn moving(&self, f: &Fighter) -> View {
        let mut own = f.view();
        let Some(t) = self.body() else {
            if let Some(k) = self.grown {
                size::view(&mut own, f.position(), k);
            }
            self.bend(f, &mut own);
            if !self.held.is_empty() {
                own.hurt = self.held.to_vec();
            }
            return own;
        };
        let mut v = t.crossover_view(0);
        let root = v.position;
        size::view(&mut v, root, self.size());
        self.follow(&mut v.hurt, t, root);
        View { health: own.health, ..v }
    }
    /// The body is a man's: on a bear or a dwarf each volume belongs where that bone of his is drawn.
    fn follow(&self, hurt: &mut [Sweep], t: &T4Fight, root: Vec3) {
        use Joint::*;
        // (what Tekken 4's fourteen spheres sit on, else its neighbour in rigs without it)
        const AT: [[Joint; 2]; 14] = [
            [FootR, FootR],
            [FootL, FootL],
            [HandR, HandR],
            [HandL, HandL],
            [KneeR, KneeR],
            [KneeL, KneeL],
            [ElbowR, ElbowR],
            [ElbowL, ElbowL],
            [Head, Head],
            [ArmR, CollarR],
            [ArmL, CollarL],
            [Hips, Waist],
            [ThighR, ThighR],
            [ThighL, ThighL],
        ];
        let (Some((_, own, size, source)), Some(bones)) = (&self.rig, self.bones()) else { return };
        let (pose, place) = t.crossover_pose(0);
        for (s, at) in hurt.iter_mut().zip(AT) {
            let Some((j, k)) = at.iter().find_map(|&j| Some((source.slot(j)?, own.slot(j)?))) else { continue };
            let (Some(from), Some(to)) = (pose.get(j), bones.get(k)) else { continue };
            let from = root + (place.transform_point3(from.w_axis.truncate()) - root) * size;
            let by = to.w_axis.truncate() - from;
            (s.from, s.to) = (s.from + by, s.to + by);
        }
    }
    pub(super) fn position(&self, f: &Fighter) -> Vec3 {
        self.body().map_or_else(|| f.position(), T4Fight::crossover_position)
    }
    pub(super) fn volumes(&self, f: &Fighter) -> Vec<Sweep> {
        let Some(t) = self.body() else {
            let mut v = f.body();
            if let Some(k) = self.grown {
                size::sweeps(&mut v, f.position(), k);
            }
            return v;
        };
        let mut v = t.crossover_body();
        self.sized(&mut v, t.crossover_position());
        v
    }
    pub(super) fn shift(&mut self, f: &mut Fighter, delta: Vec3) {
        if self.active
            && let Some(t) = &mut self.body
        {
            t.crossover_shift(0, delta);
        }
        f.shift(delta);
    }
    pub(super) fn floor(&mut self, f: &mut Fighter, height: f32, terrain: bool) {
        if self.active
            && let Some(t) = &mut self.body
        {
            t.crossover_set_floor(height);
        }
        f.floor(height, terrain);
    }
    /// A get-up kick landed.
    pub(super) fn confirm(&mut self, f: &mut Fighter, h: &mut Contact) {
        match &mut self.body {
            Some(t) if self.active => t.fight.p[0].crossover_connected(h.blocked, h.counter),
            _ => f.confirm(h),
        }
    }

    /// His bones in the body's pose.
    fn bones(&self) -> Option<Vec<Mat4>> {
        let (t, (_, own, size, source)) = (self.body()?, self.rig.as_ref()?);
        let (pose, place) = t.crossover_pose(0);
        let world: Vec<_> = pose.into_iter().map(|m| place * m).collect();
        fitted(own, source, &world, *size, self.grown, t.crossover_floor())
    }
    /// What is drawn in the place of his own pose, if anything.
    pub(super) fn pose(&mut self, f: &Fighter) -> Option<Vec<Mat4>> {
        if let Some(mut pose) = self.still(f) {
            f.finish_paired_skin(&mut pose);
            return Some(pose);
        }
        if !self.active && self.left.is_none() && self.lean == 0. {
            return None;
        }
        let mut pose = self.bones().unwrap_or_else(|| self.own_pose(f, 0));
        let root = self.position(f);
        if self.left.as_mut().is_some_and(|l| l.blend(&mut pose, root)) {
            self.left = None;
        }
        f.finish_paired_skin(&mut pose);
        Some(pose)
    }

    /// As much of it as a rewind needs: a body that does not stand in starts anew anyway.
    pub(super) fn checkpoint(&self) -> Self {
        Self { body: self.body.clone().filter(|_| self.active), ..self.clone_without_body() }
    }
    fn clone_without_body(&self) -> Self {
        Self { body: None, walls: self.walls.clone(), free: self.free.clone(), rig: self.rig.clone(), left: self.left.clone(), stuck: self.stuck.clone(), held: self.held.clone(), ..*self }
    }
    pub(super) fn rewind(&mut self, s: &Self) {
        let body = s.body.clone().or_else(|| self.body.take());
        *self = Self { body, ..s.clone_without_body() };
    }
}

/// Tekken's bone slots where a struck fighter burns (`tekken_sim::objects::BURN_SLOTS`), and what they are.
const FLAMES: [Joint; 10] = [Joint::Chest, Joint::Head, Joint::ArmL, Joint::ArmR, Joint::ElbowL, Joint::ElbowR, Joint::ThighL, Joint::KneeL, Joint::ThighR, Joint::KneeR];
impl Fighter {
    /// The fire of Ogre, True Ogre and Gon sets `victim` burning: ten flames, and the motion that game has for him.
    fn ignite(&mut self, victim: &View) -> Option<(Rig, Vec<(Vec<Mat4>, Vec3)>)> {
        use tekken_sim::objects::{BREATH, FIRE};
        let Self::Tekken(_, g) = self else { return None };
        let gd = g.fight.data.clone();
        let blow = g.fight.fighters[0].current_move(&gd);
        let strike = blow.attack.as_ref()?;
        // (Tag's has no such byte: it strikes to the slot 0x18, `TAG_FIRE`)
        let tag = gd.tag_moves && strike.pairs.first().is_some_and(|p| p[1] == BREATH);
        if !tag && !strike.header_bytes.first().is_some_and(|b| [FIRE, BREATH].contains(b)) {
            return None;
        }
        let alias = *gd.reactions.entries.get(blow.reaction.index)?.victims.first()?;
        // The second seat is nobody's: it poses for the victim.
        let nobody = g.fight.fighters[1].clone();
        let man = &mut g.fight.fighters[1];
        let yaw = victim.forward.x.atan2(victim.forward.z);
        man.put(Vec3::ZERO, yaw, alias);
        man.floor = 0.;
        let frames = man.current_move(&gd).frames;
        let turn = glam::Quat::from_rotation_y(yaw);
        let mut first = None;
        let poses = (1..=frames).map(|n| {
            g.fight.fighters[1].frame = n;
            let (pose, place) = g.pose(1);
            let root = turn * g.anim_root(1).unwrap_or_default().with_y(0.) / tekken::UNITS;
            let from = *first.get_or_insert(root);
            (pose.into_iter().map(|m| place * m).collect(), root - from)
        });
        let poses = poses.collect();
        let rig = tekken::rig::rig(&g.bodies[1].character, None);
        g.fight.fighters[1] = nobody;
        let feet = victim.position * tekken::UNITS;
        if tag {
            g.fight.objects.tag_burn(1, 0, feet);
        } else {
            g.fight.objects.burn(1, false);
        }
        Some((rig, poses))
    }
}
impl Match {
    /// The flames seat `k` lit follow the bones they burn on.
    fn fan(&mut self, k: usize) {
        use tekken_sim::objects::{Kind, BURN_SLOTS, TAG_BURN_NODES};
        let burns = |g: &tekken::Game| g.fight.objects.list.iter().any(|o| matches!(o.kind, Kind::Burn { .. } | Kind::TagBurn { .. }));
        if !matches!(&self.fighters[k], Fighter::Tekken(_, g) if burns(g)) {
            return;
        }
        let at = self.drawn_joints(self.state.pose_override[1 - k].as_deref(), 1 - k);
        let Fighter::Tekken(_, g) = &mut self.fighters[k] else { return };
        let places = FLAMES.map(|j| at.iter().find(|a| a.0 == j).map(|a| a.1 * tekken::UNITS));
        let objects = &mut g.fight.objects;
        objects.joints.resize(2, vec![]);
        objects.joints[1].resize(18, [0; 3]);
        for ((slot, node), at) in BURN_SLOTS.into_iter().zip(TAG_BURN_NODES).zip(places) {
            let Some(at) = at else { continue };
            objects.joints[1][slot] = [at.x, -at.y, -at.z].map(|v| v.round() as i32);
            for o in &mut objects.list {
                if o.kind == (Kind::TagBurn { victim: 1, node }) {
                    o.pos = at;
                }
            }
        }
    }
}

/// `v` as a blow of `foe` meets it. Tekken 4 strikes with thin lines at spheres far wider than the limbs in them; a
/// blow of another game brings its own width, and has to touch the body.
fn met(v: &View, f: &Fighter, r: &Reaction, foe: &Fighter) -> View {
    // (feet, hands, knees, elbows, head, shoulders, hips, thighs: a man's limbs by those spheres)
    const LIMB: [f32; 14] = [0.6, 0.6, 0.8, 0.8, 0.45, 0.45, 1., 1., 0.65, 0.65, 0.65, 1., 0.5, 0.5];
    let mut v = v.clone();
    if (f.title() == Title::T4 || r.active) && foe.title() != Title::T4 && v.hurt.len() == LIMB.len() {
        v.hurt.iter_mut().zip(LIMB).for_each(|(s, k)| s.radius *= k);
    }
    v
}
/// The blows between two seats.
pub(super) fn contacts([a, b]: [&View; 2], [f, g]: [&Fighter; 2], [r, s]: [&Reaction; 2]) -> Vec<Contact> {
    tekken_sim::crossover::contacts([&met(a, f, r, g), &met(b, g, s, f)])
}

impl Match {
    /// A duellist's view with the volumes his opponent's blows meet.
    pub fn met(&self, i: usize) -> View {
        met(&self.views[i], &self.fighters[i], &self.reactions[i], &self.fighters[1 - i])
    }
    /// Every seat its body (none: a pak without Tekken 4). `walls`: the arena's, in thousandths of a metre.
    pub fn set_world(&mut self, body: Option<&T4Fight>, walls: &[Wall]) {
        for (r, f) in self.reactions.iter_mut().zip(&mut self.fighters) {
            *r = Self::reaction(f, body, walls, r.grown);
        }
    }
    pub(super) fn reaction(f: &mut Fighter, body: Option<&T4Fight>, walls: &[Wall], grown: Option<f32>) -> Reaction {
        // (a Tekken 4 fighter is his own body)
        if let Fighter::Tekken4(t) = f {
            let walls = Reaction::native_walls(walls, t.crossover_scale());
            return Reaction { walls, free: free_moves(t), grown, ..Reaction::default() };
        }
        // A beast on all fours falls as its own game has it: no one's reactions are made for its back.
        let body = body.filter(|_| !matches!(f, Fighter::Native(b) if b.beast()));
        Reaction { grown, ..body.map_or_else(Reaction::default, |t| Reaction::new(Box::new(t.clone()), walls)) }
    }
    pub(super) fn seen(&self, k: usize) -> View {
        self.reactions[k].view(&self.fighters[k])
    }
    /// [`Reaction::growth`] of any seat.
    pub fn growth(&self, party: Option<&party::Party>, i: usize) -> Option<Mat4> {
        let (f, r) = party.map_or_else(|| (&self.fighters[i], &self.reactions[i]), |p| p.seat(self, i));
        r.growth(f)
    }
    pub(super) fn root(&self, k: usize) -> Vec3 {
        self.reactions[k].position(&self.fighters[k])
    }
    pub(super) fn set_floor(&mut self, k: usize, height: f32, terrain: bool) {
        self.reactions[k].floor(&mut self.fighters[k], height, terrain);
    }
    /// Seat `k`'s frame, by his own controller or by the body in his place.
    pub(super) fn advance_seat(&mut self, k: usize, pad: Pad) {
        let (axis, phase) = (self.state.screen_right, self.state.phase);
        self.fan(k);
        let other = &self.state.views[1 - k];
        let (r, f) = (&mut self.reactions[k], &mut self.fighters[k]);
        if r.stuck.is_some() {
            r.bear(f, other, axis, phase);
        } else if !r.active {
            r.held = Arc::default();
            r.advance(f, pad, other, axis, phase);
            r.aim(f, other);
        } else if r.step(f, pad, other, axis, phase) {
            r.leave(f, phase);
        }
    }
    /// Seat `k` is launched by nobody.
    #[cfg(test)]
    pub(crate) fn launch(&mut self, k: usize) {
        self.receive(k, &fall::tossed(1 - k, self.root(k) + Vec3::Y * 0.3, 100));
    }
    pub(super) fn receive(&mut self, k: usize, hit: &Contact) {
        let floor = self.ground_height(self.state.views[k].position, k);
        // (a knockout is Tekken 4's as any other)
        let survives = self.state.views[k].health > hit.attack.damage || self.training.is_some();
        let burnt = if survives && !hit.blocked { self.fighters[1 - k].ignite(&self.state.views[k]) } else { None };
        let (r, f, seen) = (&mut self.reactions[k], &mut self.fighters[k], &self.state.views[k]);
        let shown = self.state.pose_override[k].clone().unwrap_or_else(|| r.own_pose(f, 0));
        // (whoever strikes him breaks the ice)
        r.stuck = None;
        if let Some((source, poses)) = burnt {
            r.burn(f, shown, &source, poses);
        } else {
            r.strike(f, seen, floor, || shown, hit);
        }
        let spared = self.training.is_some() && f.keeps_health();
        let own = Contact { attack: Attack { damage: if spared { 0 } else { hit.attack.damage }, ..hit.attack.clone() }, ..hit.clone() };
        f.receive(&own, &self.state.views[1 - k]);
    }
    /// Whoever fighter `k`'s game holds after this frame's blows stays held.
    pub(super) fn seize(&mut self, k: usize) {
        let v = 1 - k;
        let Fighter::Mkd(g) = &mut self.fighters[k] else { return };
        let Some(hold) = g.take_hold() else { return };
        let (r, f) = (&mut self.reactions[v], &self.fighters[v]);
        if f.view().health > 0 {
            // (the pose before the blow, which has begun a reaction already)
            let before = r.left.as_ref().filter(|l| l.frame == 0).map(|l| l.pose.clone());
            let shown = before.or_else(|| self.state.pose_override[v].clone()).unwrap_or_else(|| r.own_pose(f, 0));
            r.seize(f, shown, hold);
        }
    }
    /// Is fighter `k` held by the other's game?
    #[cfg(test)]
    pub fn held(&self, k: usize) -> bool {
        self.reactions[k].stuck.is_some()
    }
    /// Seat `i` as it is drawn: `placed`, else in his own pose.
    pub fn drawn_pose(&self, party: Option<&party::Party>, i: usize, placed: Option<&[Mat4]>) -> Vec<Mat4> {
        let (f, r) = party.map_or_else(|| (&self.fighters[i], &self.reactions[i]), |p| p.seat(self, i));
        placed.map_or_else(|| r.own_pose(f, 0), <[_]>::to_vec)
    }
    /// Knocked off his feet by nobody: his joints and his volumes a moment later.
    #[cfg(test)]
    pub(crate) fn tossed(&mut self, k: usize) -> (Vec<(Joint, Vec3)>, Vec<Sweep>) {
        self.refresh();
        self.receive(k, &super::fall::tossed(1 - k, self.state.views[k].position, 0));
        for _ in 0..12 {
            self.step(Default::default());
        }
        assert!(self.reactions[k].active());
        let pose = self.reactions[k].pose(&self.fighters[k]);
        (self.drawn_joints(pose.as_deref(), k), self.reactions[k].view(&self.fighters[k]).hurt)
    }
    pub(super) fn reaction_pose(&mut self) {
        if self.state.pair.is_some() {
            return;
        }
        for k in 0..2 {
            let pose = self.reactions[k].pose(&self.fighters[k]);
            if pose.is_some() || self.state.pose_fade.as_ref().is_none_or(|f| f.seat != k) {
                self.state.pose_override[k] = pose;
            }
        }
    }
}

#[test]
fn a_giant_bows_until_his_hand_is_as_low_as_the_others_head() {
    let hand = Vec3::new(0.9, 0.8, 0.);
    let angle = stoop_angle(hand, Vec3::X, 0.3);
    let lowered = glam::Quat::from_axis_angle(Vec3::Y.cross(Vec3::X), angle) * hand;
    assert!((lowered.y - 0.3).abs() < 1e-4, "{lowered}");
    assert_eq!(stoop_angle(hand, Vec3::X, 1.), 0.);
}
