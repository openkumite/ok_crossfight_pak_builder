//! Over the edge, as Dead or Alive 2 and 3 have it: one who is knocked past an arena's edge falls to the floor below, hurts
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
const FULL: i32 = doa2::action::crossover::HEALTH;
/// He flies out this fast at least.
const OUT: f32 = 0.045;
/// How far below lies a floor that is an arena of its own (the disc does not say), and how far out of its middle he starts.
const DEEP: f32 = 9.;
const ASIDE: f32 = 2.;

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
    /// What it costs, of 10000.
    damage: i32,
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
        self.state.fall = Some(Fall { seat: i, drift: out * speed.clamp(OUT, 2. * OUT), at: to, under, begun: false, landed: None, after: None, damage: 0 });
        true
    }

    /// Takes the fight to the pen below, where he comes down in the middle.
    fn next_pen(&mut self, fall: &mut Fall) -> bool {
        let Some((below, damage)) = self.state.pen.as_ref().and_then(|p| p.next(self.state.frame as usize)) else { return false };
        // (from no farther than its walls)
        fall.at = below.hold(-fall.drift.normalize_or(Vec3::X) * ASIDE);
        let top = self.state.pen.replace(below);
        self.state.top = self.state.top.take().or(top);
        fall.under.y = self.under(Vec3::ZERO, 0) + DEEP;
        fall.drift = -fall.at / frames(DEEP);
        fall.damage = damage;
        true
    }

    /// The fall's frame, after the fighters' own.
    pub(super) fn step_fall(&mut self, mut party: Option<&mut Party>) {
        let count = party.as_ref().map_or(2, |p| p.count());
        let Some(mut fall) = self.state.fall else { return };
        let i = fall.seat;
        if !fall.begun {
            let foe = usize::from(i == 0);
            let mut turn = 0.;
            if self.state.floors.is_none() {
                if !self.next_pen(&mut fall) {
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
            if !seen.air {
                r.toss(f, &seen, &tossed(foe, point, 0));
            }
        } else if let Some(n) = &mut fall.landed {
            *n += 1;
        } else {
            fall.at += fall.drift;
            let ground = self.under(fall.at, i);
            if !fall.under.step(ground) {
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
        if fall.after.is_none() && fall.landed.is_some_and(|n| n >= WAIT) {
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
            while g.falling() {
                g.step_pads(Default::default());
                n += 1;
                ensure!(n < 400 && g.views.iter().all(|v| v.position.is_finite()), "{stage}: the fall has no end");
            }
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
}
