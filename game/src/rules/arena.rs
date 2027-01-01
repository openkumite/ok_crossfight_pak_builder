//! Arena constraints are evaluated in world metres, independently of player order.
use super::*;
impl Match {
    pub fn ground_height(&self, p: Vec3, seat: usize) -> f32 {
        if let Some(y) = self.state.fall.as_ref().and_then(|f| f.floor(seat)) {
            return y;
        }
        self.under(p, seat)
    }
    /// The arena's own floor there, whoever may be falling.
    pub(super) fn under(&self, p: Vec3, seat: usize) -> f32 {
        if let Some(f) = &self.state.floors {
            return f.ground().height(p.x, p.z);
        }
        if let Some(r) = &self.state.ring {
            return self.state.spawn[0].y + r.below(seat);
        }
        if let Some(ground) = &self.state.sc2_ground
            && let Some(y) = ground.height(p)
        {
            return y;
        }
        if let Some(y) = self.state.pen.as_ref().and_then(|g| g.height(p)) {
            return self.state.spawn[0].y + y;
        }
        let y = self.state.spawn[seat % 2].y;
        self.state.floor.as_ref().map_or(y, |f| f.under(p * 1000., y * 1000.) / 1000.)
    }

    /// `p` off the walls and closed edges of Dead or Alive 2's stage, `reach` clear of them.
    pub fn floor_position(&self, mut p: Vec3, reach: f32) -> Vec3 {
        let Some(f) = &self.state.floors else { return p };
        for _ in 0..4 {
            let around = [Vec3::ZERO, Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z].map(|d| p + d * reach);
            let Some(m) = f.meet(p, around.into_iter()) else { break };
            p += Vec3::new(m.out.x, 0., m.out.y) * 1.001;
        }
        p
    }

    /// Soulcalibur II's ring-out: knocked past an open edge of its ring. One on his feet stops there.
    pub(super) fn off_ring(&self, seen: &View, from: Vec3, mut to: Vec3) -> bool {
        let out = self.state.ring.as_ref().is_some_and(|r| r.off(to)) || self.state.sc2_ground.as_ref().is_some_and(|g| g.constrain(from, &mut to).is_none());
        self.state.phase == Phase::Fight && (seen.air || seen.down) && out
    }

    /// Whether a wall of Soulcalibur II's ring stands between two places.
    pub fn behind_ring_wall(&self, from: Vec3, to: Vec3) -> bool {
        self.state.sc2_ground.as_ref().is_some_and(|g| {
            let mut stopped = to;
            g.constrain(from, &mut stopped);
            stopped.with_y(to.y).distance_squared(to) > 1e-4
        })
    }

    /// `loose`: he lost, and open edges hold him no more.
    pub(super) fn bound_position(&self, from: Vec3, mut to: Vec3, loose: bool) -> (Vec3, bool) {
        let mut contact = false;
        if self.state.phase != Phase::Fight && !loose {
            to = self.on_ring(to);
        }
        if let Some(radius) = self.state.enclosed_radius {
            let offset = to.with_y(0.);
            if offset.length_squared() > radius * radius {
                to = offset.clamp_length_max(radius).with_y(to.y);
                contact = true;
            }
        }
        if let Some(pen) = &self.state.pen {
            let goal = to;
            to = pen.post(to, self.state.broken).map_or(to, |p| p.1);
            to = pen.hold(to);
            contact = goal.distance_squared(to) > 1e-8;
        }
        if let Some(r) = &self.state.ring {
            let goal = to;
            to = r.bound(to, loose);
            contact = goal.distance_squared(to) > 1e-8;
        }
        if let Some(ground) = &self.state.sc2_ground {
            let goal = to;
            if ground.constrain(from, &mut to).is_none() {
                // Shared matches are decided on health. Keep the root
                // inside the walkable surface at open ring edges.
                let mut low = from;
                let mut high = to;
                for _ in 0..12 {
                    let mid = low.midpoint(high);
                    if ground.height(mid).is_some() {
                        low = mid;
                    } else {
                        high = mid;
                    }
                }
                to = low;
            }
            contact = goal.distance_squared(to) > 1e-8;
        }
        if self.state.enclosed || self.state.floors.is_some() {
            let corrected = if self.state.enclosed {
                self.vf().map_or(to, |v| v.setup.stage.crossover_wall_position(from, to, 0.35))
            } else {
                // (in steps no longer than a wall is thick)
                let steps = (from.distance(to) / 0.2).ceil().clamp(1., 64.) as u32;
                (0..steps).fold(from, |p, _| self.floor_position(p + (to - from) / steps as f32, 0.35)).with_y(to.y)
            };
            if corrected.distance_squared(to) > 1e-8 {
                contact = true;
            }
            to = corrected;
        }
        if let Some(w) = &self.state.walls {
            // Sweep the root through the walk grid so a fast lunge cannot tunnel.

            let steps = (from.distance(to) / 0.05).ceil().clamp(1.0, 512.0) as u32;
            let mut safe = from;
            for j in 1..=steps {
                let p = from.lerp(to, j as f32 / steps as f32);
                // A millimetre of clearance prevents root-offset rounding from
                // putting the corrected fighter back across a cell boundary.
                if [Vec3::ZERO, Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z].iter().any(|d| w.blocked(p * 1000.0 + *d)) {
                    contact = true;
                    break;
                }
                safe = p;
            }
            to.x = safe.x;
            to.z = safe.z;
        }
        (to, contact)
    }

    pub(super) fn constrain(&mut self, before: [Vec3; 2]) {
        if self.state.pair.is_some() || self.state.fall.is_some() {
            return;
        }
        let mut now = [self.root(0), self.root(1)];
        let d = (now[1] - now[0]).with_y(0.0);
        let dist = d.length();
        let axis = d.normalize_or(self.state.screen_right);
        let [player_body, other_body] = std::array::from_fn(|k| self.reactions[k].volumes(&self.fighters[k]));
        let overlap = tekken_sim::crossover::body_overlap(&player_body, &other_body, axis);
        // Native T4 push-out resolves half the penetration each frame. Keep a
        // root minimum too, while gradual limb separation avoids a visual snap.
        let apart = self.state.ring_out.is_some();
        let distance = if apart { 0. } else { (0.72 - dist).max((overlap * 0.5).min(0.2)).max(0.0) };
        let down: [bool; 2] = std::array::from_fn(|i| match &self.fighters[i] {
            Fighter::Virtua(v) if !self.reactions[i].active() => matches!(v.fight.f[0].state, vf4::fight::State::Down | vf4::fight::State::Landed | vf4::fight::State::Rising),
            _ => self.state.views[i].down,
        });
        let share = match down {
            [false, true] => 1.,
            [true, false] => 0.,
            _ => 0.5,
        };
        now[0] -= axis * distance * share;
        now[1] += axis * distance * (1.0 - share);
        for k in 0..2 {
            // (nothing holds him who is out)
            if self.state.ring_out == Some(k) {
                continue;
            }
            let seen = self.seen(k);
            if self.over_edge(k, &seen, before[k], now[k]) {
                return;
            }
            if self.off_ring(&seen, before[k], now[k]) {
                self.award_ringout(k);
                continue;
            }
            if self.state.winner == Some(1 - k) && self.state.wins[1 - k] >= self.state.rounds {
                self.break_wall(k, &seen, before[k], now[k], None);
            }
            self.step_ring(k, now[k]);
            let loose = self.state.phase != Phase::Fight && self.state.winner == Some(1 - k);
            self.smash_into(&seen, before[k], now[k]);
            let (p, hit) = self.bound_position(before[k], now[k], loose);
            self.state.wall_contacts[k] += u32::from(hit);
            now[k] = p;
            let old = self.root(k);
            self.shift(k, now[k] - old);
            let floor = self.ground_height(now[k], k);
            self.set_floor(k, floor, self.state.floors.is_some() || self.state.ring.is_some());
        }
    }
    /// Whoever knocked the other out of an open ring stays on it, and comes back from a step past its edge.
    fn on_ring(&self, p: Vec3) -> Vec3 {
        const STEP: f32 = 0.06;
        const IN: f32 = 0.3;
        let mut to = p;
        if let Some(r) = self.state.ring_half_width {
            to = to.clamp(Vec3::new(IN - r, f32::NEG_INFINITY, IN - r), Vec3::new(r - IN, f32::INFINITY, r - IN));
        }
        if self.state.vf4_walls
            && !self.state.enclosed
            && let Some([x0, x1, z0, z1]) = self.vf().and_then(|v| v.setup.stage.ring)
        {
            to = to.clamp(Vec3::new(x0 + IN, f32::NEG_INFINITY, z0 + IN), Vec3::new(x1 - IN, f32::INFINITY, z1 - IN));
        }
        p + (to - p).clamp_length_max(STEP)
    }
    pub(super) fn outside_square(&self, at: Vec3) -> bool {
        self.state.ring_half_width.is_some_and(|r| at.x.abs().max(at.z.abs()) > r)
    }
    /// VF4's ring-out: low past the ring's edge, and knocked there or stood there with the whole body. A foot over it
    /// is not.
    pub(super) fn off_vf4_ring(&self, seen: &View) -> bool {
        let Some(stage) = self.vf().map(|v| &v.setup.stage) else { return false };
        let p = seen.position;
        let past = stage.ring.is_some_and(|[x0, x1, z0, z1]| p.x < x0 || p.x > x1 || p.z < z0 || p.z > z1);
        (past || seen.air || seen.down) && stage.crossover_ringout(&seen.hurt)
    }
    pub(super) fn stage_boundaries(&mut self, before: [Vec3; 2]) {
        if self.state.pair.is_some() && self.state.ring_out.is_none() {
            if let Some(loser) = self.grapple_boundaries(before) {
                self.award_ringout(loser);
            }
            return;
        }
        if self.state.phase == Phase::Fight
            && self.state.ring_out.is_none()
            && let Some(i) = (0..2).find(|&k| self.outside_square(self.root(k)))
        {
            self.award_ringout(i);
            return;
        }
        if !self.state.vf4_walls || self.state.enclosed || self.state.ring_out.is_some() {
            return;
        }
        self.refresh();
        let mut out = [false; 2];
        for k in 0..2 {
            if let Fighter::Virtua(v) = &mut self.fighters[k]
                && !self.reactions[k].active()
            {
                let pos = v.fight.f[0].pos;
                v.fight.crossover_stage(&v.setup, false);
                if v.fight.f[0].pos.distance_squared(pos) > 1e-8 {
                    self.state.wall_contacts[k] += 1;
                }
                self.state.views[k] = self.seen(k);
                out[k] = self.off_vf4_ring(&self.state.views[k]);
                continue;
            }
            let delta = self.state.views[k].position - before[k];
            let body: Vec<_> = self.state.views[k].hurt.iter().map(|b| tekken_sim::crossover::Sweep { from: b.to - delta, ..*b }).collect();
            let can_break = self.state.fence_break_window[k] > 0;
            let Some(v) = self.vf_mut() else { return };
            let (push, broke) = v.fight.crossover_external_walls(&v.setup, &body, can_break);
            if push.length_squared() > 1e-8 {
                self.state.wall_contacts[k] += 1;
                self.shift(k, push);
            }
            if broke {
                self.state.fence_break_window[k] = 0;
                self.state.fence_rebound[k] = true;
                match &mut self.fighters[k] {
                    Fighter::Tekken4(t) => t.fight.p[0].crossover_rebound(),
                    Fighter::Tekken(_, g) => g.fight.crossover_rebound(),
                    _ => {}
                }
            }
            self.state.views[k] = self.seen(k);
            if self.state.fence_rebound[k] {
                if !broke && !self.state.views[k].down && !self.state.views[k].air {
                    self.state.fence_rebound[k] = false;
                } else if let Some([x0, x1, z0, z1]) = self.vf().and_then(|v| v.setup.stage.ring) {
                    let mut keep = Vec3::ZERO;
                    for b in &self.state.views[k].hurt {
                        let d = b.to.clamp(Vec3::new(x0 + 0.01, f32::NEG_INFINITY, z0 + 0.01), Vec3::new(x1 - 0.01, f32::INFINITY, z1 - 0.01)) - b.to;
                        if d.x.abs() > keep.x.abs() {
                            keep.x = d.x;
                        }
                        if d.z.abs() > keep.z.abs() {
                            keep.z = d.z;
                        }
                    }
                    self.shift(k, keep);
                }
            }
            out[k] = !self.state.fence_rebound[k] && self.off_vf4_ring(&self.state.views[k]);
        }
        self.refresh();
        if self.state.phase == Phase::Fight
            && let Some(k) = out.iter().position(|&o| o)
        {
            self.award_ringout(k);
        }
    }

    pub(super) fn award_ringout(&mut self, loser: usize) {
        self.state.ring_out = Some(loser);
        self.state.ring_outs[loser] += 1;
        self.state.winner = Some(1 - loser);
        self.state.wins[1 - loser] += u32::from(self.training.is_none());
        self.state.phase = Phase::Ko;
        self.state.phase_frame = 0;
        self.state.ko_move_frames = 0;
        // Everyone is thrown off alike, and the shared arena lowers the floor under him.
        if let (Fighter::Virtua(v), false) = (&mut self.fighters[loser], self.reactions[loser].has_body()) {
            // (without Tekken 4 he falls as his own game has it)
            v.fight.crossover_stage(&v.setup, true);
        } else {
            let hit = fall::tossed(1 - loser, self.state.views[loser].position, 0);
            self.receive(loser, &hit);
        }
        log::info!("crossover ring out P{}: winner P{}, score {:?}", loser + 1, 2 - loser, self.state.wins);
    }

    /// A foreign body off the ring floor falls to the floor outside (out_floor_y): the ring-out's loser, and after the
    /// fight's end either foreign seat whose root left the ring (VF4 judges ring-outs in the fight only, 0x11c3b0).
    pub(super) fn step_ringout_drop(&mut self) {
        if let (Some(k), true) = (self.state.ring_out, self.state.sc2_ground.is_some() || self.state.ring_half_width.is_some()) {
            // (Soulcalibur II's own: 0.018 a frame outward, and down as far as 10 m)
            let out = (self.state.views[k].position - self.state.views[1 - k].position).with_y(0.).normalize_or(self.state.screen_right);
            self.shift(k, out * 0.018);
            self.state.out_speed[k] += fall::GRAVITY;
            let base = self.state.spawn[k].y;
            let at = self.state.views[k].position.with_y(base + self.state.out_drop[k]);
            let ground = self.state.pen.as_ref().and_then(|p| p.below(at)).unwrap_or(f32::MIN);
            self.state.out_drop[k] = (self.state.out_drop[k] - self.state.out_speed[k]).max(-10.).max(ground - base);
            let floor = base + self.state.out_drop[k];
            self.set_floor(k, floor, true);
            return;
        }
        if let (Some(k), true) = (self.state.ring_out, self.state.ring.is_some()) {
            let at = self.state.views[k].position;
            let out = (at - self.state.views[1 - k].position).with_y(0.).normalize_or(self.state.screen_right);
            self.shift(k, out * 0.018);
            self.step_ring(k, at);
            let floor = self.ground_height(at, k);
            self.set_floor(k, floor, true);
            return;
        }
        if !self.state.vf4_walls {
            return;
        }
        let Some((ring, gravity, out_floor)) = self.vf().map(|v| (v.setup.stage.ring, v.setup.common.gravity, v.setup.stage.out_floor_y)) else { return };
        for k in 0..2 {
            // (a native VF4 seat falls by its own fight)
            if self.fighters[k].title() == Title::Vf4 && !self.reactions[k].active() {
                continue;
            }
            // (its root off the ring floor: a limb over a walled edge is not)
            let p = self.state.views[k].position;
            let off = ring.is_some_and(|[x0, x1, z0, z1]| p.x < x0 || p.x > x1 || p.z < z0 || p.z > z1);
            if self.state.ring_out == Some(k) && !off {
                // VF4's ring-out carries the loser over the edge before it falls (0x11c3b0: launched out by its ring-out
                // speed, 0.03 a frame): a body still over the ring floor never drops through it
                let out = if p.x.abs() > p.z.abs() { Vec3::new(p.x.signum(), 0.0, 0.0) } else { Vec3::new(0.0, 0.0, p.z.signum()) };
                self.shift(k, out * 0.03);
                continue;
            }
            if self.state.phase == Phase::Fight || !off || self.state.winner == Some(k) {
                continue;
            }
            self.state.out_speed[k] += gravity;
            self.state.out_drop[k] = (self.state.out_drop[k] - self.state.out_speed[k]).max(out_floor - self.state.spawn[k].y);
            let floor = self.state.spawn[k].y + self.state.out_drop[k];
            self.set_floor(k, floor, true);
        }
    }
}
