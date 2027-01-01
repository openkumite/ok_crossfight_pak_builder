//! Over the edge, as Dead or Alive 2 and 3 have it: one who is knocked past an arena's edge falls to the floor below, hurts
//! himself there (it never finishes him), and the others jump down after him. The fight goes on where he landed.
use super::*;
use doa3_pak::fight::{
    guest::{Chaser, Instant, Plunge},
    Puff,
};
use glam::{Mat4, Quat};
use party::Party;
use tekken_sim::crossover::{Attack, Level};

/// Tekken 4's gravity, a frame and a frame: the floor falls away from under him as fast as he falls himself, so his
/// body goes on tumbling till the lower floor meets it.
pub(super) const GRAVITY: f32 = 0.006_533_3;
/// Frames he lies below before the others arrive, and from how high they come.
const WAIT: u32 = 24;
const LEAP: f32 = 3.5;
const FULL: i32 = doa2::action::crossover::HEALTH;
/// He flies out this fast at least.
const OUT: f32 = 0.045;
/// The picture goes to an arena below so many frames after the window burst, or once he is so far down; and never later.
const BURST: u32 = 20;
const GONE: f32 = 5.;
const LATEST: u32 = 240;
/// One who flies at a thing this fast, a frame, breaks it; and not again for so long.
const HARD: f32 = 0.012;
const AGAIN: u32 = 30;

/// A floor under someone in the air: how high it is and how fast it sinks.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Sinking {
    pub(super) y: f32,
    speed: f32,
}
impl Sinking {
    /// False once it is as low as `floor`.
    pub(super) fn step(&mut self, floor: f32) -> bool {
        self.speed += GRAVITY;
        self.y = (self.y - self.speed).max(floor);
        self.y > floor
    }
}
/// Frames to fall `height`.
fn frames(height: f32) -> f32 {
    (2. * height.max(0.) / GRAVITY).sqrt()
}

#[derive(Clone)]
pub struct Fall {
    seat: usize,
    /// The way out he was knocked, on the floor he leaves; then what he covers in a frame.
    drift: Vec3,
    at: Vec3,
    under: Sinking,
    begun: bool,
    /// The way back from the edge, and for how many frames he has been out there.
    back: Vec3,
    out: u32,
    /// The part of the wall he goes through.
    panel: Option<usize>,
    /// How the arena's own game has it, and which tick of that it is.
    shown: Option<(Arc<Plunge>, usize)>,
    /// Frames since he hit the floor below.
    landed: Option<u32>,
    /// The others on their way down.
    after: Option<Sinking>,
    /// The others while they run after him up there, by their seats: their place in the recorded run, and the turn of it.
    runs: Vec<(usize, usize, Quat)>,
    leap: Option<Arc<Plunge>>,
    /// Where he went over.
    edge: Vec3,
    /// What it costs, of 10000.
    damage: i32,
}
impl Fall {
    pub(super) fn floor(&self, seat: usize) -> Option<f32> {
        match self.after {
            _ if !self.begun => {
                let up = |r: &(usize, usize, Quat)| self.leap.as_ref()?.run.get(r.1).map(|c| self.edge.y + c.1.y);
                if seat == self.seat {
                    Some(self.under.y)
                } else {
                    self.runs.iter().find(|r| r.0 == seat).and_then(up)
                }
            }
            Some(s) if seat != self.seat => Some(s.y),
            _ if self.landed.is_some() && seat == self.seat => None,
            _ => Some(self.under.y),
        }
    }
    fn instant(&self) -> Option<&Instant> {
        let (fall, n) = self.shown.as_ref()?;
        fall.ticks.get(*n).or(fall.ticks.last())
    }
    pub(super) fn puffs(&self) -> &[Puff] {
        self.instant().filter(|_| self.landed.is_none()).map_or(&[], |t| &t.puffs)
    }
    pub(super) fn filmed(&self) -> bool {
        self.shown.is_some()
    }
    /// Where one is who goes after him.
    fn chaser(&self, seat: usize) -> Option<Vec3> {
        let &(_, n, turn) = self.runs.iter().find(|r| r.0 == seat)?;
        if let Some((_, at)) = self.instant().and_then(|t| t.next.as_ref()) {
            return Some(self.at + turn * (*at - self.at));
        }
        Some(self.edge + turn * self.leap.as_ref()?.run.get(n)?.1)
    }
    fn hides(&self, seat: usize) -> bool {
        self.begun && seat != self.seat && self.after.is_none()
    }
}

/// A blow without an attacker, and its name.
pub(super) const NOBODY: &str = "ring_out";
pub(super) fn tossed(attacker: usize, point: Vec3, damage: i32) -> Contact {
    let attack = Attack {
        name: NOBODY.into(),
        level: Level::Mid,
        damage,
        native_damage: 0,
        impulses: None,
        turn: None,
        limb: 0,
        stun: 0,
        knockdown: true,
        counter_knockdown: true,
        rise: None,
        counter_stun: 0,
        guard_stun: 0,
        kick: None,
        counter_damage: 0,
        unblockable: true,
        volumes: vec![],
    };
    Contact { attacker, blocked: false, counter: false, point, attack }
}

fn turned<'a>(run: impl Iterator<Item = &'a Chaser>, turn: Quat) -> Vec<(Vec<Mat4>, Vec3)> {
    let by = Mat4::from_quat(turn);
    run.map(|(bones, _)| (bones.iter().map(|b| by * *b).collect(), Vec3::ZERO)).collect()
}

/// A seat of the duel or of the party.
fn seat<'a>(game: &'a mut Match, party: &'a mut Option<&mut Party>, i: usize) -> (&'a mut Fighter, &'a mut Reaction) {
    match party {
        Some(p) => p.seat_mut(game, i),
        None => (&mut game.fighters[i], &mut game.reactions[i]),
    }
}

impl Match {
    pub fn falling(&self) -> bool {
        self.state.fall.is_some()
    }
    /// Is seat `i` still up on the floor the others left?
    pub fn unseen(&self, i: usize) -> bool {
        self.state.unseen & 1 << i != 0
    }

    /// Was the duel's fighter `i` thrown into a wall this frame?
    pub fn into_wall(&self, i: usize) -> bool {
        self.reactions[i].walled(&self.fighters[i])
    }

    /// Knocked off his feet and out over an open edge on the way from `from` to `to`, seat `i` begins to fall.
    pub(super) fn over_edge(&mut self, i: usize, seen: &View, from: Vec3, to: Vec3) -> bool {
        if self.state.fall.is_some() || !matches!(self.state.phase, Phase::Fight | Phase::Ko) || !(seen.air || seen.down) {
            return false;
        }
        let back = if let Some(floors) = &self.state.floors {
            let around = [Vec3::ZERO, Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z].map(|d| to + d * 0.3);
            floors.meet(to, around.into_iter()).filter(|m| m.opens).map(|m| Vec3::new(m.out.x, 0., m.out.y))
        } else {
            self.state.pen.as_ref().and_then(|p| p.edge(from, to))
        };
        let Some(back) = back else { return false };
        let out = -back.normalize_or_zero();
        // (one who only lies by the edge stays)
        let speed = (to - from).dot(out);
        if speed < 0.01 {
            return false;
        }
        let under = Sinking { y: self.ground_height(to, i), speed: 0. };
        self.state.fall = Some(Fall {
            seat: i,
            drift: out * speed.clamp(OUT, 2. * OUT),
            at: to,
            under,
            begun: false,
            landed: None,
            after: None,
            damage: 0,
            back,
            out: 0,
            panel: None,
            shown: None,
            runs: vec![],
            leap: None,
            edge: to,
        });
        true
    }

    /// A frame of his way out of the pen he leaves, through the window if there is one. False: he is gone from there.
    fn leave_floor(&mut self, fall: &mut Fall, mut party: Option<&mut Party>) -> bool {
        let i = fall.seat;
        if fall.out == 0 {
            if let Some((k, at)) = self.state.pen.as_ref().and_then(|p| p.panel(fall.at)) {
                (fall.panel, fall.at) = (Some(k), at);
            }
            fall.edge = fall.at.with_y(fall.under.y);
            let point = fall.at + Vec3::Y;
            let (f, r) = seat(self, &mut party, i);
            let seen = r.view(f);
            if !seen.air {
                r.toss(f, &seen, &tossed(usize::from(i == 0), point, 0));
            }
            self.chase(fall, party);
        }
        fall.at += fall.drift;
        if let Some(leap) = &fall.leap {
            fall.runs.iter_mut().for_each(|r| r.1 = (r.1 + 1).min(leap.run.len() - 1));
        }
        fall.out += 1;
        fall.under.step(f32::MIN);
        let burst = fall.panel.and_then(|k| self.state.blows.iter().find(|b| b.0 == k)).map(|b| b.1);
        if let (Some(k), None) = (fall.panel, burst) {
            self.smash(k);
        }
        burst.is_none_or(|n| n < BURST) && fall.under.y > self.state.spawn[0].y - GONE && fall.out < LATEST
    }
    /// The others run to where he went over and leap after him, as the arena's own game has it.
    fn chase(&mut self, fall: &mut Fall, mut party: Option<&mut Party>) {
        let Some(below) = self.state.pen.as_ref().and_then(|p| p.next(fall.at, fall.back, 0, false)).filter(|b| !b.fall.run.is_empty()) else { return };
        for k in (0..party.as_ref().map_or(2, |p| p.count())).filter(|k| *k != fall.seat) {
            let (f, r) = seat(self, &mut party, k);
            if r.view(f).health <= 0 {
                continue;
            }
            let way = (fall.edge - r.position(f)).with_y(0.);
            let run = &below.fall.run;
            let n = run.iter().position(|c| -c.1.z <= way.length()).unwrap_or(0);
            let turn = Quat::from_rotation_arc(Vec3::Z, way.normalize_or(-fall.back.normalize_or(Vec3::Z)));
            let shown = r.seen_pose(f);
            r.burn(f, shown, &below.fall.rig, turned(run[n..].iter(), turn));
            fall.runs.push((k, n, turn));
        }
        fall.leap = Some(below.fall);
    }
    /// They go on as their own games have them.
    fn released(&mut self, fall: &mut Fall, mut party: Option<&mut Party>) {
        let phase = self.state.phase;
        for (k, ..) in std::mem::take(&mut fall.runs) {
            let (f, r) = seat(self, &mut party, k);
            r.leave(f, phase);
            r.fence(f);
        }
    }
    /// The others come down where he lies, the first as recorded and the rest beside them.
    fn arrive(&mut self, fall: &mut Fall, mut party: Option<&mut Party>) {
        let Some((plunge, n)) = fall.shown.clone() else { return };
        let Some((_, at)) = plunge.ticks.get(n).and_then(|t| t.next.as_ref()) else { return };
        fall.runs.clear();
        let others = (0..party.as_ref().map_or(2, |p| p.count())).filter(|k| *k != fall.seat);
        for (k, angle) in others.collect::<Vec<_>>().into_iter().zip([0., 0.9, -0.9]) {
            let (f, r) = seat(self, &mut party, k);
            if r.view(f).health <= 0 {
                continue;
            }
            let turn = Quat::from_rotation_y(angle);
            let shown = r.seen_pose(f);
            r.burn(f, shown, &plunge.rig, turned(plunge.ticks[n..].iter().filter_map(|t| t.next.as_ref()), turn));
            fall.runs.push((k, n, turn));
        }
        fall.after = Some(Sinking { y: at.y, speed: 0. });
        // (the fight's camera takes it up from the side this one is on)
        if let Some((eye, target, _)) = fall.instant().map(|t| t.shot) {
            let line = (*at - fall.at).with_y(0.).normalize_or(self.state.screen_right);
            self.state.screen_right = line * (target - eye).cross(Vec3::Y).dot(line).signum();
        }
    }
    /// Takes the fight to the pen below, where he comes down as the arena's own game has it.
    fn next_pen(&mut self, fall: &mut Fall, mut party: Option<&mut Party>) -> bool {
        let (f, r) = seat(self, &mut party, fall.seat);
        let (seen, shown) = (r.view(f), r.seen_pose(f));
        let behind = seen.forward.dot(fall.back) < 0.;
        let Some(below) = self.state.pen.as_ref().and_then(|p| p.next(fall.at, fall.back, self.state.frame as usize, behind)) else { return false };
        let (f, r) = seat(self, &mut party, fall.seat);
        r.burn(f, shown, &below.fall.rig, below.fall.ticks.iter().map(|t| (t.bones.clone(), Vec3::ZERO)).collect());
        let top = self.state.pen.replace(below.pen);
        self.state.top = self.state.top.take().or(top);
        self.released(fall, party);
        (fall.drift, fall.damage, fall.shown) = (Vec3::ZERO, below.damage, Some((below.fall, 0)));
        self.follow(fall);
        true
    }
    /// Where the arena's own game has him now, and what comes down with him. False: he lies there.
    fn follow(&mut self, fall: &mut Fall) -> bool {
        let Some(now) = fall.instant() else { return false };
        let (at, more) = (now.at, fall.shown.as_ref().is_some_and(|(p, n)| *n < p.lands));
        (self.state.broken, self.state.blows) = (now.broken, now.blows.clone());
        self.state.heard.extend(now.calls.iter().cloned());
        (fall.at, fall.under.y) = (at.with_y(0.), at.y);
        more
    }

    /// What was heard is, and what broke flies on.
    pub(super) fn settle(&mut self) {
        self.state.landings.clear();
        self.state.heard.clear();
        self.state.blows.iter_mut().for_each(|b| b.1 += 1);
    }
    fn smash(&mut self, k: usize) {
        let Some((breaks, calls)) = self.state.pen.as_ref().map(|p| p.crash(k)) else { return };
        self.state.broken |= u64::from(breaks) << k;
        self.state.blows.retain(|b| b.0 != k);
        self.state.blows.push((k, 0));
        self.state.heard.extend(calls);
    }
    /// What stands in the way of one who is knocked from `from` to `to` breaks, or sheds what it bears.
    // shortcut: it does not hurt him more, until a wall of any arena does here.
    pub(super) fn smash_into(&mut self, seen: &View, from: Vec3, to: Vec3) {
        if !matches!(self.state.phase, Phase::Fight | Phase::Ko) || !(seen.air || seen.down) {
            return;
        }
        let Some((k, beside)) = self.state.pen.as_ref().and_then(|p| p.post(to, self.state.broken)) else { return };
        let fresh = self.state.blows.iter().any(|b| b.0 == k && b.1 < AGAIN);
        if !fresh && (to - from).dot((to - beside).normalize_or_zero()) > HARD {
            self.smash(k);
        }
    }

    /// The fall's frame, after the fighters' own.
    pub(super) fn step_fall(&mut self, mut party: Option<&mut Party>) {
        let count = party.as_ref().map_or(2, |p| p.count());
        let Some(mut fall) = self.state.fall.clone() else { return };
        let i = fall.seat;
        let leaves = !fall.begun && self.state.floors.is_none() && self.leave_floor(&mut fall, party.as_deref_mut());
        if leaves {
            // (he is still up there)
        } else if !fall.begun {
            let foe = usize::from(i == 0);
            let mut turn = 0.;
            if self.state.floors.is_none() {
                if !self.next_pen(&mut fall, party.as_deref_mut()) {
                    self.state.fall = None;
                    return;
                }
            } else if let Some(floors) = &mut self.state.floors {
                let Some(way) = floors.fall(fall.at) else {
                    self.state.fall = None;
                    return;
                };
                fall.damage = i32::from(floors.damage()) * 10000 / FULL;
                turn = way.turn;
                fall.at = way.place(fall.at);
                fall.under.y += way.by.y;
                let ground = floors.ground();
                let time = frames(fall.under.y - ground.height(fall.at.x, fall.at.z)).max(1.);
                // He comes down clear of the walls below.
                let mut to = fall.at + way.way(fall.drift) * time;
                for _ in 0..8 {
                    let around = [Vec3::ZERO, Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z].map(|d| to + d);
                    let Some(m) = floors.meet(to, around.into_iter()) else { break };
                    to += Vec3::new(m.out.x, 0., m.out.y) * 1.01;
                }
                fall.drift = (to - fall.at).with_y(0.) / time;
                self.state.screen_right = way.way(self.state.screen_right).normalize_or(Vec3::X);
            }
            fall.begun = true;
            self.raise_walls(party.as_deref_mut());
            let point = fall.at + Vec3::Y;
            let (f, r) = seat(self, &mut party, i);
            let seen = r.view(f);
            r.turn(f, turn);
            if !seen.air && fall.shown.is_none() {
                r.toss(f, &seen, &tossed(foe, point, 0));
            }
        } else if let Some(n) = &mut fall.landed {
            *n += 1;
            if let Some((_, tick)) = &mut fall.shown {
                *tick += 1;
            }
            self.state.heard.extend(fall.instant().into_iter().flat_map(|t| t.calls.iter().cloned()));
        } else {
            fall.at += fall.drift;
            let ground = self.under(fall.at, i);
            let falls = if let Some((_, n)) = &mut fall.shown {
                *n += 1;
                self.follow(&mut fall)
            } else {
                fall.under.step(ground)
            };
            if !falls {
                fall.landed = Some(0);
                // (0x2BFEB0: a fall leaves him the last of his health)
                let (f, r) = seat(self, &mut party, i);
                let seen = r.view(f);
                let damage = fall.damage.min(seen.health - 10000 / FULL).max(0);
                match f {
                    Fighter::Tekken4(t) => t.fight.p[0].health = ((seen.health - damage) * tekken_sim::t4::HEALTH + 9999) / 10000,
                    f => f.receive(&tossed(usize::from(i == 0), fall.at, damage), &seen),
                }
                self.state.landings.push((i, fall.at));
            }
        }
        if fall.after.is_none() && fall.shown.is_some() {
            self.arrive(&mut fall, party.as_deref_mut());
        } else if let (Some(s), Some((plunge, n))) = (&mut fall.after, &fall.shown) {
            // (a tick before the lent motion ends: after its end one lies)
            let Some((_, at)) = plunge.ticks.get(*n).filter(|_| *n + 1 < plunge.ticks.len()).and_then(|t| t.next.as_ref()) else {
                self.released(&mut fall, party.as_deref_mut());
                self.state.fall = None;
                self.state.unseen = 0;
                return;
            };
            s.y = at.y;
        } else if fall.after.is_none() && fall.landed.is_some_and(|n| n >= WAIT) {
            fall.after = Some(Sinking { y: self.under(fall.at, i) + LEAP, speed: 0. });
            for (place, k) in (0..count).filter(|&k| k != i).enumerate() {
                // side by side, on the inner side of him
                let side = self.state.screen_right.cross(Vec3::Y) * (place as f32 * 1.1);
                let spot = fall.at
                    + self.state.screen_right
                        * if k % 2 == i % 2 {
                            0.9
                        } else if k > i {
                            1.6
                        } else {
                            -1.6
                        }
                    + side;
                let spot = self.bound_position(fall.at, spot, false).0;
                let high = self.under(spot, k) + LEAP;
                let (f, r) = seat(self, &mut party, k);
                if r.view(f).health > 0 {
                    let to = (fall.at - spot).with_y(0.).normalize_or(Vec3::Z);
                    r.leap(f, spot.with_y(high), to);
                }
            }
        } else if let Some(s) = &mut fall.after {
            let lowest = self.under(fall.at, i);
            if !s.step(lowest) {
                self.state.fall = None;
                self.state.unseen = 0;
                return;
            }
        }
        // The faller goes where he falls, and the unseen stay by him for the camera.
        for k in 0..count {
            let hidden = fall.hides(k);
            if k == i && fall.landed.is_none() || hidden {
                let side = if hidden { self.state.screen_right * if k > i { 1.2 } else { -1.2 } } else { Vec3::ZERO };
                let (f, r) = seat(self, &mut party, k);
                let old = r.position(f);
                r.shift(f, (fall.at + side - old).with_y(0.));
            } else if let Some(at) = fall.chaser(k) {
                let (f, r) = seat(self, &mut party, k);
                let old = r.position(f);
                r.shift(f, (at - old).with_y(0.));
            }
            let (f, r) = seat(self, &mut party, k);
            let at = r.position(f);
            let floor = fall.floor(k).unwrap_or_else(|| self.under(at, k));
            let (f, r) = seat(self, &mut party, k);
            r.floor(f, floor, true);
        }
        self.fall_camera(&fall);
        self.state.unseen = (0..count).filter(|&k| fall.hides(k)).fold(0, |m, k| m | 1 << k);
        self.state.fall = Some(fall);
    }

    /// From beside him and a little out, where no wall he was knocked over stands between.
    fn fall_camera(&mut self, fall: &Fall) {
        if !fall.begun {
            // (out of a window one is seen from where the fight was; over an edge, from above it)
            if fall.panel.is_none() {
                let edge = fall.at - fall.drift * fall.out as f32;
                let eye = edge + fall.back * 1.6 + fall.back.cross(Vec3::Y) * 0.7 + Vec3::Y * 2.4;
                let target = fall.at.with_y(fall.under.y + 0.8);
                self.state.action_camera = Some(ActionCamera { eye, target, roll: 0., fov: 42f32.to_radians(), weight: 1.2 });
            }
            return;
        }
        if let Some(now) = fall.instant() {
            let (eye, target, fov) = now.shot;
            self.state.action_camera = Some(ActionCamera { eye, target, roll: 0., fov, weight: 1.2 });
            self.state.director = None;
            return;
        }
        let side = self.state.screen_right.cross(Vec3::Y).normalize_or(Vec3::Z);
        let out = if fall.drift == Vec3::ZERO { Vec3::ZERO } else { fall.drift.normalize() };
        let target = fall.at.with_y(fall.under.y + if fall.landed.is_some() { 0.7 } else { 1.1 });
        let mut eye = target + side * 4.6 + out * 1.6 + Vec3::Y * 0.7;
        eye.y = eye.y.max(self.under(eye, fall.seat) + 0.6);
        // (more than whole: the frame's own step takes a share of it before it is drawn)
        self.state.action_camera = Some(ActionCamera { eye, target, roll: 0., fov: 42f32.to_radians(), weight: 1.2 });
        // The fight's own camera takes it up from wherever he lands.
        self.state.director = None;
    }

    /// The walls of the floor the fight is on, for whoever moves as Tekken 4 has it.
    pub(super) fn raise_walls(&mut self, mut party: Option<&mut Party>) {
        let (sides, floors) = match (&self.state.floors, &self.state.ring) {
            (Some(f), _) => (f.walls(), Some(f)),
            (_, Some(r)) => (r.walls(), None),
            _ => return,
        };
        let height = |p: glam::Vec2| floors.map_or(self.state.spawn[0].y, |f| f.ground().height(p.x, p.y));
        let walls: Vec<tekken_sim::t4::Wall> = sides
            .into_iter()
            .map(|([a, b], n)| {
                // (Tekken 4's quads run along the way their inside has on its right)
                let [a, b] = if (b - a).dot(glam::Vec2::new(-n.y, n.x)) > 0. { [a, b] } else { [b, a] };
                let at = |p: glam::Vec2, up: f32| [p.x * 1000., (height(p) + up) * 1000., p.y * 1000.];
                ([at(a, -0.5), at(b, -0.5), at(b, 4.), at(a, 4.)], [n.x, 0., n.y])
            })
            .collect();
        for k in 0..party.as_ref().map_or(2, |p| p.count()) {
            let (f, r) = seat(self, &mut party, k);
            r.set_walls(f, &walls);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_floor_sinks_as_far_as_the_one_below_in_the_time_reckoned() {
        let mut s = Sinking { y: 15.6, speed: 0. };
        let mut n = 1;
        while s.step(0.) {
            n += 1;
        }
        assert_eq!(s.y, 0.);
        assert!((n as f32 - frames(15.6)).abs() < 2., "{n} {}", frames(15.6));
    }

    /// Over every arena's edge with something below, whoever it is: he lands hurt, the other comes after, and the next
    /// round starts above again.
    #[test]
    #[ignore = "needs converted packs in OPENKUMITE_ASSETS"]
    fn an_edge_of_doa3_leads_to_the_floor_below() -> anyhow::Result<()> {
        use anyhow::{ensure, Context};
        let root = std::path::PathBuf::from(std::env::var("OPENKUMITE_ASSETS")?);
        let pairs = [
            ["br3:GAD:1", "sc2:1:1"],
            ["sc2:1:1", "br3:GAD:1"],
            ["t4:Jin:1", "doa3:hitomi:1"],
            ["vf4:JAK:1", "t3:1:1"],
            ["mkd:scorpion:1", "br3:ALI:1"],
            ["t5:marshalllaw:1", "doa3:jannlee:1"],
            ["vf4:JAK:1", "br3:GAD:1"],
        ];
        for (stage, pair) in ["doa3:1", "doa3:2", "doa3:3", "doa3:12", "doa3:22", "doa3:23", "doa3:24"].into_iter().zip(pairs) {
            let args = ["--player", pair[0], "--opponent", pair[1], "--stage", stage, "--mute", "--no-intros"].map(String::from);
            let mut run = crate::Runtime::load(&root, &args, kumite_sdk::gpu::Renderer { size: [320., 180.] }, &Default::default())?;
            let g = &mut run.game;
            while g.phase != Phase::Fight {
                g.step_pads(Default::default());
            }
            let pen = g.state.pen.clone().context("no pen")?;
            let edge = (0..64).find_map(|a| {
                let way = glam::Quat::from_rotation_y(a as f32 * std::f32::consts::TAU / 64.) * Vec3::X;
                let mut at = Vec3::ZERO;
                loop {
                    let to = at + way * 0.05;
                    if pen.edge(at, to).is_some() {
                        return Some((at, way));
                    }
                    if pen.hold(to).distance(to) > 1e-3 {
                        return None;
                    }
                    at = to;
                }
            });
            let (at, way) = edge.with_context(|| format!("{stage}: no edge can be reached"))?;
            for (k, back) in [(0, 1.3), (1, 0.1)] {
                let by = at - way * back - g.root(k);
                g.shift(k, by.with_y(0.));
            }
            g.refresh();
            let full = g.views[1].health;
            g.receive(1, &tossed(0, at + Vec3::Y, 0));
            let mut n = 0;
            while !g.falling() {
                // (as a hard blow carries him)
                g.shift(1, way * 0.03);
                g.step_pads(Default::default());
                n += 1;
                ensure!(n < 60, "{stage} {pair:?}: he is held at the edge, {:?}", g.views[1]);
            }
            let (mut burst, mut lies, mut heard, mut ran, mut high) = (0, false, 0, 0f32, 0f32);
            let stood = g.root(0);
            while g.falling() {
                g.step_pads(Default::default());
                burst = burst.max(g.broken.count_ones());
                heard += g.heard.len();
                let fall = g.state.fall.as_ref();
                if fall.is_some_and(|f| !f.begun) {
                    ran = ran.max(g.root(0).distance(stood));
                } else if fall.is_some_and(|f| f.after.is_some()) {
                    high = high.max(g.root(0).y);
                }
                if !g.landings.is_empty() {
                    // (the pose his body is left in, not one of a man on his feet)
                    let high = g.reactions[1].seen_pose(&g.fighters[1]).iter().map(|m| m.w_axis.y).fold(f32::MIN, f32::max) - g.ground_height(g.root(1), 1);
                    ensure!(high < 1., "{stage} {pair:?}: {high} m high as he lands");
                    lies = true;
                }
                n += 1;
                ensure!(n < 500 && g.views.iter().all(|v| v.position.is_finite()), "{stage}: the fall has no end");
            }
            // (Lorelei's and Azuchi's walls, and the tower's: its window, and the letters and the window seen from the street)
            let things = match stage {
                "doa3:1" | "doa3:12" => 1,
                "doa3:2" => 5,
                _ => 0,
            };
            ensure!(lies && burst == things && heard > 0, "{stage}: lies {lies}, {burst} burst, {heard} heard");
            ensure!(!g.views[0].down && g.reactions[0].view(&g.fighters[0]).health > 0, "{stage} {pair:?}: the other does not stand");
            let high = high - g.ground_height(g.root(0), 0);
            ensure!(ran > 0.5 && high > 4., "{stage} {pair:?}: the other ran {ran} m and came down from {high}");
            let level = g.state.pen.as_ref().map_or(0, |p| p.level());
            ensure!(level > 0 && g.phase == Phase::Fight && (1..full).contains(&g.views[1].health), "{stage} {pair:?}: level {level}, health {}", g.views[1].health);
            // (she gets up when she is told to, and the jumps are over)
            for t in 0..400 {
                g.step_pads([Pad::default(), Pad { up: t < 200 && t % 20 < 3, ..Pad::default() }]);
            }
            for (k, v) in g.views.iter().enumerate() {
                let floor = g.ground_height(v.position, k);
                ensure!((v.position.y - floor).abs() < 0.3 && !v.down && !v.air, "{stage} {pair:?}: seat {k} at {} over {floor}", v.position);
            }
            g.reset_round();
            ensure!(g.state.pen.as_ref().is_some_and(|p| p.level() == 0), "{stage}: the round starts below");
        }
        Ok(())
    }

    /// Who is thrown at a thing that stands in an arena breaks it, and has the way free; till then it stops everybody.
    #[test]
    #[ignore = "needs converted packs in OPENKUMITE_ASSETS"]
    fn what_stands_in_an_arena_of_doa3_breaks() -> anyhow::Result<()> {
        use anyhow::{ensure, Context};
        let root = std::path::PathBuf::from(std::env::var("OPENKUMITE_ASSETS")?);
        // (the cave's ice, the forest, the snow, the raid's statues and the falls)
        for (stage, breaks) in [("doa3:4", true), ("doa3:7", false), ("doa3:15", false), ("doa3:19", true), ("doa3:28", true)] {
            let args = ["--player", "t4:Jin:1", "--opponent", "br3:GAD:1", "--stage", stage, "--mute", "--no-intros"].map(String::from);
            let mut run = crate::Runtime::load(&root, &args, kumite_sdk::gpu::Renderer { size: [320., 180.] }, &Default::default())?;
            let g = &mut run.game;
            while g.phase != Phase::Fight {
                g.step_pads(Default::default());
            }
            let pen = g.state.pen.clone().context("no pen")?;
            let free = |at: Vec3| pen.hold(at).distance(at) < 1e-3 && pen.post(at, 0).is_none();
            let (k, from, way) = (0..80)
                .flat_map(|x| (0..80).map(move |z| Vec3::new(x as f32 - 40., 0., z as f32 - 40.) * 0.4))
                .filter(|&at| free(at))
                .find_map(|at| {
                    let way = |a: i32| glam::Quat::from_rotation_y(a as f32 * 0.4) * Vec3::X;
                    (0..16).map(way).find_map(|w| {
                        let inside = at + w * 0.5;
                        let (k, beside) = pen.post(inside, 0)?;
                        ((inside - beside).normalize_or_zero().dot(w) > 0.95 && free(at - w)).then_some((k, at, w))
                    })
                })
                .with_context(|| format!("{stage}: nothing can be reached"))?;
            for (i, at) in [(0, from - way), (1, from)] {
                let by = at - g.root(i);
                g.shift(i, by.with_y(0.));
            }
            g.refresh();
            for _ in 0..20 {
                g.shift(1, way * 0.03);
                g.step_pads(Default::default());
            }
            ensure!(g.blows.is_empty() && pen.post(g.root(1) + way * 0.05, 0).is_some(), "{stage}: it gave way to a push");
            g.receive(1, &tossed(0, from + Vec3::Y, 0));
            let mut heard = 0;
            for _ in 0..40 {
                g.shift(1, way * 0.04);
                g.step_pads(Default::default());
                heard += g.heard.len();
            }
            ensure!(g.blows.iter().any(|b| b.0 == k) && heard > 0 && g.broken >> k & 1 == u64::from(breaks), "{stage}: {k} {:?} {:b} {heard}", g.blows, g.broken);
            g.reset_round();
            ensure!(g.broken == 0 && g.blows.is_empty(), "{stage}: it is broken in the next round");
        }
        Ok(())
    }

    /// Knocked out and over the edge at once: he lies below as he fell, and the replay has all of it once more.
    #[test]
    #[ignore = "needs converted packs in OPENKUMITE_ASSETS"]
    fn a_knockout_over_the_edge_ends_lying() -> anyhow::Result<()> {
        use anyhow::ensure;
        let root = std::path::PathBuf::from(std::env::var("OPENKUMITE_ASSETS")?);
        for other in ["doa3:helena:1", "t5:deviljin:1", "t4:Jin:1", "br3:GAD:1"] {
            let args = ["--player", "vf4:JAK:1", "--opponent", other, "--stage", "doa3:2", "--mute", "--no-intros"].map(String::from);
            let mut run = crate::Runtime::load(&root, &args, kumite_sdk::gpu::Renderer { size: [320., 180.] }, &Default::default())?;
            let g = &mut run.game;
            while g.phase != Phase::Fight {
                g.step_pads(Default::default());
            }
            // (straight at the window before him)
            let way = Vec3::NEG_Z;
            let mut n = 0;
            g.receive(1, &tossed(0, g.root(1) + Vec3::Y, 10000));
            while !g.falling() {
                g.shift(1, way * 0.12);
                g.step_pads(Default::default());
                n += 1;
                ensure!(n < 80, "{other}: never over the edge");
            }
            while g.falling() {
                g.step_pads(Default::default());
            }
            let burst = g.broken;
            for _ in 0..30 {
                g.step_pads(Default::default());
            }
            let high = g.reactions[1].seen_pose(&g.fighters[1]).iter().map(|m| m.w_axis.y).fold(f32::MIN, f32::max) - g.ground_height(g.root(1), 1);
            ensure!(high < 1. && g.views[1].health == 0, "{other}: {high} m high, {:?}", g.phase);
            let (mut most, mut filmed) = (0, false);
            while g.phase != Phase::Result && g.phase != Phase::Over {
                g.step_pads(Default::default());
                if g.phase == Phase::Replay {
                    most = most.max(g.broken.count_ones());
                    filmed |= g.filmed() && !g.puffs().is_empty();
                }
            }
            ensure!(filmed && most == 5 && g.broken == burst, "{other}: {most} burst in the replay, filmed {filmed}");
        }
        Ok(())
    }
}
