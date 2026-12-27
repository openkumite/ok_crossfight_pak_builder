//! A Bloody Roar ring: walls that hold until the blow that decides the match throws the loser through one, and the
//! ground below for him to fall to. Its few rings without walls are left as Soulcalibur II's are.
use super::*;
use fall::Sinking;
use glam::Vec2;
use party::{Party, MAX};

/// The sides, as the games number them.
const WAYS: [Vec3; 4] = [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z];
/// How far a root stays off a wall.
const REACH: f32 = 0.35;
/// A wall gives way to one who is this many frames from it.
const AHEAD: f32 = 8.;

#[derive(Clone, Debug)]
pub struct Ring {
    /// Half its size along x and z, in metres.
    half: Vec2,
    walled: [bool; 4],
    breaks: bool,
    /// How far below it the ground lies past each side.
    drop: [f32; 4],
    standing: [bool; 4],
    sunk: [Sinking; MAX],
}
impl Ring {
    pub fn new(half: Vec2, walled: [bool; 4], breaks: bool, drop: [f32; 4]) -> Self {
        Self { half, walled, breaks, drop, standing: walled, sunk: Default::default() }
    }
    pub(super) fn reset(&mut self) {
        self.standing = self.walled;
        self.sunk = Default::default();
    }
    /// Is this side's wall whole?
    pub fn stands(&self, side: usize) -> bool {
        self.standing[side]
    }
    /// The side `p` is closest to.
    pub fn nearest(&self, p: Vec3) -> usize {
        (0..4).max_by(|&a, &b| self.over(p, a).total_cmp(&self.over(p, b))).unwrap_or(0)
    }
    fn over(&self, p: Vec3, side: usize) -> f32 {
        p.dot(WAYS[side]) - if side < 2 { self.half.x } else { self.half.y }
    }
    /// Over a side without a wall.
    pub(super) fn off(&self, p: Vec3) -> bool {
        (0..4).any(|s| !self.standing[s] && self.over(p, s) > 0.)
    }
    /// `p` inside its walls, and inside its open edges unless one may go over them.
    pub(super) fn bound(&self, mut p: Vec3, free: bool) -> Vec3 {
        for (side, way) in WAYS.into_iter().enumerate() {
            if self.standing[side] || !free {
                p -= way * (self.over(p, side) + if self.standing[side] { REACH } else { 0. }).max(0.);
            }
        }
        p
    }
    /// The wall one at `p` is being thrown into, `speed` metres a frame.
    fn met(&self, p: Vec3, speed: Vec3) -> Option<usize> {
        (0..4).find(|&s| self.standing[s] && speed.dot(WAYS[s]) > 0.015 && self.over(p + speed * AHEAD, s) > -REACH)
    }
    pub(super) fn below(&self, seat: usize) -> f32 {
        self.sunk[seat].y
    }
    /// Its standing walls: from where to where, and the way inside.
    pub(super) fn walls(&self) -> Vec<([Vec2; 2], Vec2)> {
        let h = self.half;
        (0..4)
            .filter(|&s| self.standing[s])
            .map(|s| {
                let out = Vec2::new(WAYS[s].x, WAYS[s].z);
                let (mid, along) = (out * h, out.perp() * h);
                ([mid - along, mid + along], -out)
            })
            .collect()
    }
}

impl Match {
    /// Who is thrown into a wall this frame, and where.
    pub fn walled(&self) -> Vec<(usize, Vec3)> {
        (0..2).filter(|&i| self.into_wall(i)).map(|i| (i, self.views[i].position)).collect()
    }
    /// The match's last blow throws seat `i` through the wall in his way.
    pub(super) fn break_wall(&mut self, i: usize, seen: &View, from: Vec3, to: Vec3, party: Option<&mut Party>) {
        let Some(ring) = &mut self.state.ring else { return };
        if self.state.phase != Phase::Ko || !ring.breaks || !seen.air || ring.standing != ring.walled {
            return;
        }
        let Some(side) = ring.met(to, (to - from).with_y(0.)) else { return };
        ring.standing[side] = false;
        self.raise_walls(party);
        log::info!("crossover wall {side} breaks under P{}", i + 1);
    }
    /// The floor falls away from under whoever is over the edge once the round is decided.
    pub(super) fn step_ring(&mut self, seat: usize, at: Vec3) {
        if self.state.phase == Phase::Fight {
            return;
        }
        if let Some(ring) = &mut self.state.ring
            && ring.off(at)
        {
            let side = ring.nearest(at);
            ring.sunk[seat].step(-ring.drop[side]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ring() -> Ring {
        Ring::new(Vec2::new(6., 4.), [true, true, true, false], true, [10.; 4])
    }
    #[test]
    fn walls_and_open_edges_hold_whoever_stands() {
        let r = ring();
        assert_eq!(r.bound(Vec3::new(9., 1., -9.), false), Vec3::new(6. - REACH, 1., -4.));
        assert_eq!(r.bound(Vec3::new(-9., 1., -9.), true), Vec3::new(REACH - 6., 1., -9.));
        assert!(r.off(Vec3::Z * -4.1) && !r.off(Vec3::X * 7.));
    }
    #[test]
    fn a_wall_is_met_only_on_the_way_to_it() {
        let r = ring();
        assert_eq!(r.met(Vec3::X * 5.3, Vec3::X * 0.05), Some(0));
        assert_eq!(r.met(Vec3::X * 5.3, Vec3::X * -0.05), None);
        assert_eq!(r.met(Vec3::ZERO, Vec3::X * 0.05), None);
        assert_eq!(r.met(Vec3::Z * -3.9, Vec3::Z * -0.05), None, "open");
    }
    #[test]
    fn its_walls_face_inwards() {
        for ([a, b], n) in ring().walls() {
            assert!((b - a).dot(n).abs() < 1e-5 && a.midpoint(b).dot(n) < 0.);
        }
    }
    #[test]
    fn the_ground_below_ends_the_fall() {
        let mut s = Sinking::default();
        while s.step(-10.) {}
        assert!((s.y + 10.).abs() < 1e-3);
    }
}
