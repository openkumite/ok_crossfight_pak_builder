//! Local Cross-fight for three or four players. A seat stays tied to its
//! controller even when targeting changes or a native throw takes two actors.
use super::*;
use anyhow::ensure;
use sparring::Sparring;

/// The most fighters in a match.
pub const MAX: usize = 4;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rules {
    Free,
    Teams,
}

impl Rules {
    pub fn side(self, seat: usize) -> usize {
        if self == Self::Teams {
            seat % 2
        } else {
            seat
        }
    }
    fn winner(self, health: &[i32], timeout: bool) -> Option<Option<usize>> {
        let mut totals = [0; MAX];
        for (i, &hp) in health.iter().enumerate() {
            totals[self.side(i)] += hp.max(0);
        }
        let best = *totals.iter().max()?;
        if !timeout && totals.iter().filter(|&&h| h > 0).count() > 1 {
            return None;
        }
        let mut top = totals.iter().enumerate().filter(|(_, h)| **h == best);
        let candidate = top.next()?.0;
        Some((top.next().is_none()).then_some(candidate))
    }
}

struct Guest {
    fighter: Fighter,
    reaction: Reaction,
    view: View,
    pose: Option<Vec<glam::Mat4>>,
}
struct Link {
    seats: [usize; 2],
    pair: grapple::Pair,
}
pub struct Party {
    guests: Vec<Guest>,
    links: Vec<Link>,
    drivers: [Sparring; MAX],
    pub rules: Rules,
    pub wins: [u32; MAX],
    pub winner: Option<usize>,
    pub out: [bool; MAX],
    knockout: [u8; MAX],
    /// How long each of the winners celebrates.
    celebration: [u32; MAX],
    pub targets: [usize; MAX],
    pub hits: Vec<(usize, usize, Contact)>,
}
impl Party {
    pub fn new(game: &mut Match, fighters: Vec<Fighter>, rules: Rules) -> Result<Self> {
        ensure!((1..=MAX - 2).contains(&fighters.len()), "expected three or four fighters");
        ensure!(rules == Rules::Free || fighters.len() == 2, "2v2 requires four fighters");
        let mut p = Self {
            guests: fighters.into_iter().map(|fighter| Guest { view: fighter.view(), fighter, reaction: Reaction::default(), pose: None }).collect(),
            links: vec![],
            drivers: Default::default(),
            rules,
            wins: [0; MAX],
            winner: None,
            out: [false; MAX],
            knockout: [0; MAX],
            celebration: [0; MAX],
            targets: [0; MAX],
            hits: vec![],
        };
        p.restart(game);
        Ok(p)
    }
    pub fn count(&self) -> usize {
        2 + self.guests.len()
    }
    pub fn fighter<'a>(&'a self, game: &'a Match, i: usize) -> &'a Fighter {
        if i < 2 {
            &game.fighters[i]
        } else {
            &self.guests[i - 2].fighter
        }
    }
    pub fn fighter_mut<'a>(&'a mut self, game: &'a mut Match, i: usize) -> &'a mut Fighter {
        if i < 2 {
            &mut game.fighters[i]
        } else {
            &mut self.guests[i - 2].fighter
        }
    }
    /// As [`Match::set_world`], for every seat.
    pub fn set_world(&mut self, game: &mut Match, body: Option<&tekken::t4::T4Fight>, walls: &[tekken_sim::t4::Wall]) {
        game.set_world(body, walls);
        for g in &mut self.guests {
            g.reaction = Match::reaction(&mut g.fighter, body, walls, &g.reaction);
        }
        self.reset(game);
    }
    pub(crate) fn grow(&mut self, game: &mut Match, i: usize, k: f32, flesh: flesh::Body) {
        self.seat_mut(game, i).1.grow(k, flesh);
    }
    pub(crate) fn seat<'a>(&'a self, game: &'a Match, i: usize) -> (&'a Fighter, &'a Reaction) {
        if i < 2 {
            (&game.fighters[i], &game.reactions[i])
        } else {
            (&self.guests[i - 2].fighter, &self.guests[i - 2].reaction)
        }
    }
    pub(super) fn seat_mut<'a>(&'a mut self, game: &'a mut Match, i: usize) -> (&'a mut Fighter, &'a mut Reaction) {
        if i < 2 {
            (&mut game.fighters[i], &mut game.reactions[i])
        } else {
            let g = &mut self.guests[i - 2];
            (&mut g.fighter, &mut g.reaction)
        }
    }
    fn root(&self, game: &Match, i: usize) -> Vec3 {
        let (f, r) = self.seat(game, i);
        r.position(f)
    }
    fn seen(&self, game: &Match, i: usize) -> View {
        let (f, r) = self.seat(game, i);
        r.view(f)
    }
    pub fn view<'a>(&'a self, game: &'a Match, i: usize) -> &'a View {
        if i < 2 {
            &game.views[i]
        } else {
            &self.guests[i - 2].view
        }
    }
    fn put(&mut self, game: &mut Match, i: usize, v: View) {
        if i < 2 {
            game.views[i] = v
        } else {
            self.guests[i - 2].view = v
        }
    }
    pub fn pose<'a>(&'a self, game: &'a Match, i: usize) -> Option<&'a [glam::Mat4]> {
        if i < 2 {
            game.pose_override[i].as_deref()
        } else {
            self.guests[i - 2].pose.as_deref()
        }
    }
    /// Whether seat `i` throws somebody or is thrown.
    pub fn throwing(&self, i: usize) -> bool {
        self.links.iter().any(|l| l.seats.contains(&i))
    }
    pub fn health(&self, game: &Match, i: usize) -> i32 {
        if self.out[i] || self.knockout[i] != 0 {
            0
        } else {
            self.view(game, i).health.clamp(0, 10000)
        }
    }
    /// Who is thrown into a wall this frame, and where.
    pub fn walled(&self, game: &Match) -> Vec<(usize, Vec3)> {
        let hit = |&i: &usize| {
            let (f, r) = self.seat(game, i);
            r.walled(f)
        };
        (0..self.count()).filter(hit).map(|i| (i, self.view(game, i).position)).collect()
    }
    pub fn restart(&mut self, game: &mut Match) {
        self.wins = [0; MAX];
        self.reset(game)
    }
    pub fn start_intros(&mut self, game: &mut Match) {
        self.restart(game);
        self.start_intro(game, 0);
    }
    fn start_intro(&mut self, game: &mut Match, i: usize) {
        self.together(game, [i, self.targets[i]], |g| g.start_intro(0, i));
        self.show(game);
    }
    fn step_intro(&mut self, game: &mut Match, skip: bool) {
        let i = game.state.intro_seat;
        let over = skip || self.together(game, [i, self.targets[i]], |g| g.step_intro(0));
        self.show(game);
        // (who is through with theirs says no more of it)
        if over {
            if let Fighter::Tekken4(t) = self.fighter_mut(game, i) {
                t.sounds.clear();
            }
            if i + 1 < self.count() {
                self.start_intro(game, i + 1)
            } else {
                self.reset(game)
            }
        }
    }
    fn reset(&mut self, game: &mut Match) {
        self.hits.clear();
        self.links.clear();
        self.winner = None;
        self.out.fill(false);
        self.knockout.fill(0);
        self.drivers = Default::default();
        game.wins = [0; 2];
        game.reset_arena();
        let z = game.screen_right.cross(Vec3::Y);
        let (a, b) = (game.spawn[0], game.spawn[1]);
        let mid = (a + b) * 0.5;
        let layout = if self.count() == 3 {
            [a - z * 0.55, b - z * 0.55, mid + z * 1.35, mid]
        } else {
            // (who stands in front starts further out, clear of the partner behind)
            let out = (b - a) * 0.15;
            [a - z * 0.82, b - z * 0.82, a + z * 0.82 - out, b + z * 0.82 + out]
        };
        let spawn: [Vec3; MAX] = std::array::from_fn(|i| {
            let origin = game.spawn[i % 2];
            let p = game.bound_position(origin, layout[i], false).0;
            p.with_y(game.ground_height(p, i % 2))
        });
        game.raise_walls(Some(self));
        for i in 0..self.count() {
            let j = if i == 2 && self.count() == 3 { 0 } else { i ^ 1 };
            self.targets[i] = j;
            let first = self.wins == [0; MAX];
            let (f, r) = self.seat_mut(game, i);
            f.reset(spawn[i], spawn[j], first);
            r.end();
            r.fence(f);
            let v = self.seen(game, i);
            self.put(game, i, v);
        }
        for g in &mut self.guests {
            g.pose = None;
        }
    }

    // Borrow the two native controller slots for a directed interaction. Only
    // the actor, its completed view and the authored pose move. Scores, pad
    // assignments and the arena remain in the shared round.
    fn exchange(&mut self, game: &mut Match, a: usize, b: usize) {
        if a == b {
            return;
        }
        if b < 2 {
            game.fighters.swap(a, b);
            game.reactions.swap(a, b);
            game.views.swap(a, b);
            game.pose_override.swap(a, b);
        } else {
            let guest = &mut self.guests[b - 2];
            std::mem::swap(&mut game.fighters[a], &mut guest.fighter);
            std::mem::swap(&mut game.reactions[a], &mut guest.reaction);
            std::mem::swap(&mut game.views[a], &mut guest.view);
            std::mem::swap(&mut game.pose_override[a], &mut guest.pose);
        }
    }
    fn together<T>(&mut self, game: &mut Match, [a, b]: [usize; 2], f: impl FnOnce(&mut Match) -> T) -> T {
        debug_assert_ne!(a, b);
        let other = if b == 0 { a } else { b };
        self.exchange(game, 0, a);
        self.exchange(game, 1, other);
        let value = f(game);
        self.exchange(game, 1, other);
        self.exchange(game, 0, a);
        value
    }
    fn target(&self, game: &Match, i: usize) -> Option<usize> {
        let d = |j| self.view(game, i).position.distance_squared(self.view(game, j).position);
        (0..self.count()).filter(|&j| self.rules.side(i) != self.rules.side(j) && self.health(game, j) > 0).min_by(|&a, &b| {
            let score = |j| d(j) * if j == self.targets[i] { 0.8 } else { 1. };
            score(a).total_cmp(&score(b))
        })
    }
    fn advance(&mut self, game: &mut Match, mut pads: [Pad; MAX], ai: [bool; MAX], busy: &[bool; MAX]) {
        let phase = game.phase;
        for i in 0..self.count() {
            if busy[i] || self.out[i] {
                continue;
            }
            // (with nobody left to fight the winners end their moves)
            let j = self.target(game, i).unwrap_or(self.targets[i]);
            self.targets[i] = j;
            let auto = ai[i] && phase == Phase::Fight && self.health(game, i) > 0;
            let (f, r) = self.seat_mut(game, i);
            r.cpu = auto;
            let assist = f.set_cpu(auto, phase == Phase::Fight);
            if assist {
                let mut brain = std::mem::take(&mut self.drivers[i]);
                pads[i] = self.together(game, [i, j], |g| brain.pads(g, [true, false])[0]);
                self.drivers[i] = brain;
            }
            if self.health(game, i) == 0 || phase != Phase::Fight || game.falling() {
                pads[i] = Pad::default()
            }
            self.together(game, [i, j], |g| g.advance_seat(0, pads[i]));
        }
    }

    fn place(&mut self, game: &mut Match, before: [Vec3; MAX], busy: &[bool; MAX]) {
        let mut delta = [Vec3::ZERO; MAX];
        let n = self.count();
        let bodies: Vec<_> = {
            let volumes = |i| {
                let (f, r) = self.seat(game, i);
                r.volumes(f)
            };
            (0..n).map(volumes).collect()
        };
        for i in 0..n {
            if busy[i] || self.health(game, i) == 0 {
                continue;
            }
            for j in i + 1..n {
                if busy[j] || self.health(game, j) == 0 {
                    continue;
                }
                let gap = (self.root(game, j) - self.root(game, i)).with_y(0.);
                let axis = gap.normalize_or(game.screen_right);
                let overlap = tekken_sim::crossover::body_overlap(&bodies[i], &bodies[j], axis);
                let push = axis * (0.72 - gap.length()).max((overlap * 0.5).min(0.2)).max(0.) * 0.5;
                delta[i] -= push;
                delta[j] += push;
            }
        }
        for i in 0..n {
            if busy[i] || self.out[i] {
                continue;
            }
            let old = self.root(game, i);
            if game.over_edge(i, &self.seen(game, i), before[i], old + delta[i]) || game.falling() {
                self.put(game, i, self.seen(game, i));
                continue;
            }
            self.out[i] |= game.off_ring(&self.seen(game, i), before[i], old + delta[i]);
            let to = old + delta[i];
            if self.wins.iter().any(|&w| w >= game.rounds) && self.winner != Some(self.rules.side(i)) {
                let seen = self.seen(game, i);
                game.break_wall(i, &seen, before[i], to, Some(self));
            }
            game.step_ring(i, to);
            let loose = game.phase != Phase::Fight && self.winner.is_some_and(|w| w != self.rules.side(i));
            game.smash_into(&self.seen(game, i), before[i], to);
            let (p, _) = game.bound_position(before[i], to, loose);
            let floor = game.ground_height(p, i);
            let terrain = game.floors.is_some() || game.ring.is_some();
            let (f, r) = self.seat_mut(game, i);
            r.shift(f, p - old);
            r.floor(f, floor, terrain);
            let mut v = r.view(f);
            if game.vf4_walls && !game.enclosed {
                if let Some(arena) = game.vf_mut() {
                    let offset = v.position - before[i];
                    let body: Vec<_> = v.hurt.iter().map(|b| tekken_sim::crossover::Sweep { from: b.to - offset, ..*b }).collect();
                    let (push, _) = arena.fight.crossover_external_walls(&arena.setup, &body, false);
                    if push.length_squared() > 1e-8 {
                        let (f, r) = self.seat_mut(game, i);
                        r.shift(f, push);
                        v = r.view(f)
                    }
                }
                if game.phase == Phase::Fight && game.off_vf4_ring(&v) {
                    self.out[i] = true;
                }
            }
            if game.phase == Phase::Fight && game.outside_square(v.position) {
                self.out[i] = true;
            }
            // Just as in a duel, a moving target can cross an attack between ticks.
            v.sweep_from(&self.view(game, i).hurt);
            self.put(game, i, v);
        }
    }
    fn strikes(&mut self, game: &mut Match, busy: &[bool; MAX]) {
        // Sample every collision before any damage is applied so trades survive.
        let mut pending = vec![];
        for i in 0..self.count() {
            if self.health(game, i) == 0 || busy[i] {
                continue;
            }
            for (j, &locked) in busy.iter().enumerate().take(self.count()).skip(i + 1) {
                if locked || self.health(game, j) == 0 || self.rules.side(i) == self.rules.side(j) {
                    continue;
                }
                let ((f, r), (g, s)) = (self.seat(game, i), self.seat(game, j));
                for h in reaction::contacts([self.view(game, i), self.view(game, j)], [f, g], [r, s]) {
                    let (a, b) = if h.attacker == 0 { (i, j) } else { (j, i) };
                    pending.push((a, b, h))
                }
            }
        }
        for (a, _, h) in &mut pending {
            let (f, r) = self.seat_mut(game, *a);
            r.confirm(f, h)
        }
        for (a, b, h) in &pending {
            self.together(game, [*a, *b], |g| {
                if let Fighter::Tekken4(t) = &mut g.fighters[0] {
                    t.crossover_hit(1, h)
                }
                g.receive(1, h)
            });
        }
        for i in (0..self.count()).filter(|&i| !busy[i]) {
            let victim = pending.iter().find(|h| h.0 == i).map_or(self.targets[i], |h| h.1);
            if victim != i && !busy[victim] {
                self.together(game, [i, victim], |g| g.seize(0));
            }
        }
        if !pending.is_empty() {
            for (i, &locked) in busy.iter().enumerate().take(self.count()) {
                if !locked {
                    self.put(game, i, self.seen(game, i))
                }
            }
        }
        self.hits.extend(pending)
    }
    fn link(&mut self, game: &mut Match, seats: [usize; 2], busy: &mut [bool; MAX], f: impl FnOnce(&mut Match)) {
        let (pair, hits) = self.together(game, seats, |g| {
            f(g);
            if g.state.pair.is_some() {
                g.refresh();
                g.grapple_pose();
            }
            g.state.pose_fade = None;
            (g.state.pair.take(), std::mem::take(&mut g.state.hits))
        });
        for h in hits {
            self.hits.push((seats[h.attacker], seats[1 - h.attacker], h))
        }
        if let Some(pair) = pair {
            self.links.push(Link { seats, pair });
            for i in seats {
                busy[i] = true
            }
        }
    }
    fn throws(&mut self, game: &mut Match, busy: &mut [bool; MAX]) {
        for i in 0..self.count() {
            let j = self.targets[i];
            if busy[i] || busy[j] || self.health(game, i) == 0 || self.health(game, j) == 0 {
                continue;
            }
            let drive = match self.fighter(game, i) {
                Fighter::Psx(b) if b.sim.guest_holds() => Some(b.motion()),
                Fighter::BloodyRoar(b) if b.driving() => Some(format!("br3_drive_{}", b.motion())),
                Fighter::Doa(d, _) if d.held => Some("doa2_hold".into()),
                f => f.holding(),
            };
            if let Some(name) = drive {
                self.link(game, [i, j], busy, |g| g.begin_pair(0, name, true))
            } else if !self.hits.iter().any(|(a, b, _)| [i, j].contains(a) || [i, j].contains(b)) {
                self.link(game, [i, j], busy, Match::try_grab)
            }
        }
    }
    fn next_round(&mut self, game: &mut Match) {
        if self.wins.iter().any(|&v| v >= game.rounds) {
            game.phase = Phase::Over
        } else {
            self.reset(game)
        }
    }
    fn won(&self, i: usize) -> bool {
        !self.out[i] && self.winner == Some(self.rules.side(i))
    }
    /// The winners who still stand turn to the camera, side by side.
    fn celebrate(&mut self, game: &mut Match) {
        game.phase = Phase::Result;
        game.phase_frame = 0;
        self.celebration = [0; MAX];
        let x = game.screen_right;
        let mut seats: Vec<_> = (0..self.count()).filter(|&i| self.won(i)).collect();
        seats.sort_by(|&a, &b| self.view(game, a).position.dot(x).total_cmp(&self.view(game, b).position.dot(x)));
        let mid = seats.iter().map(|&i| self.view(game, i).position).sum::<Vec3>() / seats.len().max(1) as f32;
        let mut places: Vec<_> = (0..seats.len()).map(|k| game.bound_position(mid, mid + x * (k as f32 - 0.5 * (seats.len() - 1) as f32) * 2., false).0).collect();
        // (a wall beside one sends the other further off)
        if let [a, b] = &mut places[..] {
            *a = game.bound_position(*a, *b - x * 2., false).0;
            *b = game.bound_position(*b, *a + x * 2., false).0;
        }
        for (&i, at) in seats.iter().zip(places) {
            let at = at.with_y(game.ground_height(at, i % 2));
            self.seat_mut(game, i).1.end();
            let wins = self.wins[self.rules.side(i)];
            self.celebration[i] = self.together(game, [i, self.targets[i]], |g| g.group_pose(at, wins));
        }
        self.show(game);
    }
    fn step_celebration(&mut self, game: &mut Match) {
        for i in 0..self.count() {
            if self.out[i] {
                continue;
            }
            let won = self.won(i);
            // (whose pose is over holds it, else they turn to the fight again)
            if won && game.phase_frame > self.celebration[i] {
                continue;
            }
            self.together(game, [i, self.targets[i]], |g| if won { g.step_group_pose() } else { g.advance_seat(0, Pad::default()) });
        }
        self.show(game);
    }
    fn show(&mut self, game: &mut Match) {
        for i in 0..self.count() {
            // (the bars stay as the fight left them)
            let health = self.view(game, i).health;
            self.put(game, i, View { health, ..self.seen(game, i) });
            let (f, r) = self.seat_mut(game, i);
            let pose = r.pose(f);
            if i < 2 {
                game.pose_override[i] = pose
            } else {
                self.guests[i - 2].pose = pose
            }
        }
    }
    pub fn step(&mut self, game: &mut Match, pads: [Pad; MAX], ai: [bool; MAX]) {
        if game.phase == Phase::Over {
            return;
        }
        game.frame += 1;
        game.phase_frame += 1;
        self.hits.clear();
        game.settle();
        if game.phase == Phase::Intro {
            return self.step_intro(game, pads.iter().any(|p| p.start));
        }
        if game.phase == Phase::Ko && game.phase_frame >= 120 && self.links.is_empty() && !game.falling() {
            if self.winner.is_some() {
                self.celebrate(game)
            } else {
                self.next_round(game)
            }
            return;
        }
        if game.phase == Phase::Result {
            self.step_celebration(game);
            if game.phase_frame >= self.celebration.into_iter().max().unwrap_or(0) || pads.iter().any(|p| p.start) {
                self.next_round(game)
            }
            return;
        }
        if game.phase == Phase::Ready && game.phase_frame >= game.state.ready_frames {
            game.phase = Phase::Fight;
            game.phase_frame = 0
        }
        let mut before = [Vec3::ZERO; MAX];
        for (i, p) in before.iter_mut().enumerate().take(self.count()) {
            *p = self.view(game, i).position
        }
        let mut busy = [false; MAX];
        for Link { seats, pair } in std::mem::take(&mut self.links) {
            for i in seats {
                busy[i] = true
            }
            let mut out = None;
            self.link(game, seats, &mut busy, |g| {
                g.state.pair = Some(pair);
                g.step_grapple(seats.map(|i| pads[i]));
                if g.state.pair.is_some() {
                    out = g.grapple_boundaries(seats.map(|i| before[i]))
                }
            });
            if let Some(k) = out {
                self.out[seats[k]] = true;
            }
        }
        self.advance(game, pads, ai, &busy);
        self.place(game, before, &busy);
        if game.falling() {
            game.step_fall(Some(self));
            for i in (0..self.count()).filter(|&i| !busy[i]) {
                self.put(game, i, self.seen(game, i));
            }
        }
        if game.phase == Phase::Fight && !game.falling() {
            self.strikes(game, &busy);
            self.throws(game, &mut busy);
            game.clock = game.clock.saturating_sub(1);
            let health: Vec<_> = (0..self.count()).map(|i| self.health(game, i)).collect();
            if let Some(winner) = self.rules.winner(&health, game.clock == 0) {
                self.winner = winner;
                if let Some(side) = winner {
                    self.wins[side] += 1
                }
                game.phase = Phase::Ko;
                game.phase_frame = 0;
            }
        }
        for i in (0..self.count()).filter(|&i| !busy[i]) {
            let (f, r) = self.seat_mut(game, i);
            let pose = r.pose(f);
            if i < 2 {
                game.pose_override[i] = pose
            } else {
                self.guests[i - 2].pose = pose
            }
        }
        // Native controllers can recover into a standing loop when their
        // own duel has no result sequence. Keep the impact visible briefly,
        // finishing paired moves first, then retire the actor until reset.
        for (i, &linked) in busy.iter().enumerate().take(self.count()) {
            if self.out[i] {
                continue;
            }
            if self.health(game, i) == 0 {
                if !linked || self.knockout[i] == 0 {
                    self.knockout[i] += 1;
                }
                if self.knockout[i] >= 35 {
                    self.out[i] = true;
                    continue;
                }
            }
            if let Fighter::Tekken4(g) = self.fighter_mut(game, i) {
                g.crossover_visual_step()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn team_elimination_and_timeouts() {
        assert_eq!(Rules::Teams.winner(&[0, 200, 100, 0], false), None);
        assert_eq!(Rules::Teams.winner(&[0, 0, 100, 0], false), Some(Some(0)));
        assert_eq!(Rules::Teams.winner(&[700, 200, 0, 600], true), Some(Some(1)));
        assert_eq!(Rules::Free.winner(&[0, 0, 100], false), Some(Some(2)));
        assert_eq!(Rules::Free.winner(&[0, 0, 0], false), Some(None));
        assert_eq!(Rules::Free.winner(&[900, 100, 900, 0], true), Some(None));
    }
}
