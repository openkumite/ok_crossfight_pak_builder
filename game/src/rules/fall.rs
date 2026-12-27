//! Over the edge, as Dead or Alive 2 has it: one who is knocked past an arena's edge falls to the floor below, hurts
//! himself there (it never finishes him), and the others jump down after him. The fight goes on where he landed.
use super::*;
use party::Party;
use tekken_sim::crossover::{Attack, Level};

/// Tekken 4's gravity, a frame and a frame: the floor falls away from under him as fast as he falls himself, so his
/// body goes on tumbling till the lower floor meets it.
pub(super) const GRAVITY: f32 = 0.006_533_3;
/// Frames he lies below before the others arrive, and from how high they come.
const WAIT: u32 = 24;
const LEAP: f32 = 3.5;
/// He flies out this fast at least.
const OUT: f32 = 0.045;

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

#[derive(Clone, Copy, Debug)]
pub struct Fall {
    seat: usize,
    /// The way out he was knocked, on the floor he leaves; then what he covers in a frame.
    drift: Vec3,
    at: Vec3,
    under: Sinking,
    begun: bool,
    /// Frames since he hit the floor below.
    landed: Option<u32>,
    /// The others on their way down.
    after: Option<Sinking>,
}
impl Fall {
    pub(super) fn floor(&self, seat: usize) -> Option<f32> {
        match self.after {
            _ if !self.begun => None,
            Some(s) if seat != self.seat => Some(s.y),
            _ if self.landed.is_some() && seat == self.seat => None,
            _ => Some(self.under.y),
        }
    }
    fn hides(&self, seat: usize) -> bool {
        self.begun && seat != self.seat && self.after.is_none()
    }
}

/// A blow without an attacker.
pub(super) fn tossed(attacker: usize, point: Vec3, damage: i32) -> Contact {
    let attack = Attack {
        name: "ring_out".into(),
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
        let Some(floors) = &self.state.floors else { return false };
        let around = [Vec3::ZERO, Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z].map(|d| to + d * 0.3);
        let Some(m) = floors.meet(to, around.into_iter()).filter(|m| m.opens) else { return false };
        let out = -Vec3::new(m.out.x, 0., m.out.y).normalize_or_zero();
        // (one who only lies by the edge stays)
        let speed = (to - from).dot(out);
        if speed < 0.01 {
            return false;
        }
        let under = Sinking { y: self.ground_height(to, i), speed: 0. };
        self.state.fall = Some(Fall { seat: i, drift: out * speed.clamp(OUT, 2. * OUT), at: to, under, begun: false, landed: None, after: None });
        true
    }

    /// The fall's frame, after the fighters' own.
    pub(super) fn step_fall(&mut self, mut party: Option<&mut Party>) {
        let count = party.as_ref().map_or(2, |p| p.count());
        let Some(mut fall) = self.state.fall else { return };
        let i = fall.seat;
        if !fall.begun {
            let (Some(floors), foe) = (&mut self.state.floors, usize::from(i == 0)) else { return };
            let Some(way) = floors.fall(fall.at) else {
                self.state.fall = None;
                return;
            };
            fall.begun = true;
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
            self.raise_walls(party.as_deref_mut());
            let point = fall.at + Vec3::Y;
            let (f, r) = seat(self, &mut party, i);
            let seen = r.view(f);
            r.turn(f, way.turn);
            if !seen.air {
                r.toss(f, &seen, &tossed(foe, point, 0));
            }
        } else if let Some(n) = &mut fall.landed {
            *n += 1;
        } else {
            fall.at += fall.drift;
            let floors = self.state.floors.as_ref();
            let ground = floors.map_or(0., |f| f.ground().height(fall.at.x, fall.at.z));
            if !fall.under.step(ground) {
                fall.landed = Some(0);
                // (0x2BFEB0: a fall leaves him the last of his health)
                let full = doa2::action::crossover::HEALTH;
                let damage = floors.map_or(0, |f| i32::from(f.damage())) * 10000 / full;
                let (f, r) = seat(self, &mut party, i);
                let seen = r.view(f);
                let damage = damage.min(seen.health - 10000 / full).max(0);
                match f {
                    Fighter::Tekken4(t) => t.fight.p[0].health = ((seen.health - damage) * tekken_sim::t4::HEALTH + 9999) / 10000,
                    f => f.receive(&tossed(usize::from(i == 0), fall.at, damage), &seen),
                }
                self.state.landings.push((i, fall.at));
            }
        }
        let floors = self.state.floors.clone();
        let height = |p: Vec3| floors.as_ref().map_or(p.y, |f| f.ground().height(p.x, p.z));
        if fall.after.is_none() && fall.landed.is_some_and(|n| n >= WAIT) {
            fall.after = Some(Sinking { y: height(fall.at) + LEAP, speed: 0. });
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
                let spot = self.bound_position(fall.at, spot).0;
                let (f, r) = seat(self, &mut party, k);
                if r.view(f).health > 0 {
                    let to = (fall.at - spot).with_y(0.).normalize_or(Vec3::Z);
                    r.leap(f, spot.with_y(height(spot) + LEAP), to);
                }
            }
        } else if let Some(s) = &mut fall.after {
            let lowest = height(fall.at);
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
            }
            let (f, r) = seat(self, &mut party, k);
            let floor = fall.floor(k).unwrap_or_else(|| height(r.position(f)));
            r.floor(f, floor, true);
        }
        self.fall_camera(&fall);
        self.state.unseen = (0..count).filter(|&k| fall.hides(k)).fold(0, |m, k| m | 1 << k);
        self.state.fall = Some(fall);
    }

    /// From beside him and a little out, where no wall he was knocked over stands between.
    fn fall_camera(&mut self, fall: &Fall) {
        let Some(floors) = &self.state.floors else { return };
        let side = self.state.screen_right.cross(Vec3::Y).normalize_or(Vec3::Z);
        let out = if fall.drift == Vec3::ZERO { Vec3::ZERO } else { fall.drift.normalize() };
        let target = fall.at.with_y(fall.under.y + if fall.landed.is_some() { 0.7 } else { 1.1 });
        let mut eye = target + side * 4.6 + out * 1.6 + Vec3::Y * 0.7;
        eye.y = eye.y.max(floors.ground().height(eye.x, eye.z) + 0.6);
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
}
