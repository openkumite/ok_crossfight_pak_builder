//! Paired actions use the thrower's native controller for both authored roles.
//! The other role is a pose/damage adapter, not a second simulated opponent.
use super::*;
use tekken_pak::rules as tekken;
use tekken_sim::crossover::{Attack, Level};
use vf4_pak::rules as vf4;

#[derive(Clone)]
pub(super) struct Pair {
    pub attacker: usize,
    pub camera: Option<vf4::camera::Camera>,
    pub previous_flags: [u32; 2],
    pub camera_request: Option<(usize, u32, i32, usize)>,
    pub frames: u32,
    pub connected: bool,
    pub name: String,
    pub health: i32,
    pub rigs: Option<(ok_pak_common::rig::Rig, ok_pak_common::rig::Rig)>,
}

#[derive(Clone)]
pub(super) struct Fade {
    pub seat: usize,
    pub frame: u32,
    pub pose: Vec<glam::Mat4>,
}

/// Where a wall of Bloody Roar 3 stops a blown one at the latest, in an arena without any: metres from the attacker.
const BR3_ARENA: f32 = 8.;

fn tekken_pad(p: Buttons) -> Pad {
    Pad { left: p.left, right: p.right, up: p.up, down: p.down, buttons: u8::from(p.p) | (u8::from(p.k) << 1), ..Default::default() }
}
fn virtua_pad(p: Pad) -> Buttons {
    Buttons { left: p.left, right: p.right, up: p.up, down: p.down, p: p.buttons & 3 != 0, k: p.buttons & 8 != 0, g: p.buttons & 4 != 0 }
}

impl Match {
    /// Seat `i`'s joints as drawn: `placed`, else in his own pose.
    pub(crate) fn drawn_joints(&self, placed: Option<&[glam::Mat4]>, i: usize) -> Vec<(ok_pak_common::rig::Joint, Vec3)> {
        use ok_pak_common::rig::Joint::*;
        let own;
        let pose = match placed {
            Some(p) => p,
            None => {
                own = self.reactions[i].own_pose(&self.fighters[i], 0);
                &own
            }
        };
        let Some(rig) = self.fighters[i].rig(0) else { return Default::default() };
        [Hips, Chest, Head, ArmL, ElbowL, HandL, ArmR, ElbowR, HandR, ThighL, KneeL, FootL, ThighR, KneeR, FootR]
            .into_iter()
            .filter_map(|j| Some((j, pose.get(rig.slot(j)?)?.w_axis.truncate())))
            .collect()
    }
    /// Where seat `i` grabs in this frame, in the match's metres.
    pub(crate) fn grab_volumes(&self, party: Option<&party::Party>, i: usize) -> Vec<tekken_sim::crossover::Sweep> {
        let (f, r) = party.map_or_else(|| (&self.fighters[i], &self.reactions[i]), |p| p.seat(self, i));
        if r.active() {
            return vec![];
        }
        let other = party.map_or_else(|| &self.state.views[1 - i], |p| p.view(self, p.targets[i]));
        let mut v = f.grab(&r.native(f, other)).map_or_else(Vec::new, |g| g.volumes);
        r.sized_own(f, &mut v);
        v
    }
}

impl Fighter {
    fn grab(&self, other: &View) -> Option<tekken_sim::crossover::Grab> {
        match self {
            Self::Tekken(_, g) => g.fight.crossover_grab(&g.spheres()[0]),
            Self::Tekken4(t) => t.crossover_grab(),
            Self::Virtua(v) => v.fight.crossover_grab(&v.setup),
            // (it has asked its own rules already, who say which throw is for one who crouches)
            Self::Doa(d, _) => d.grab(other).map(|g| tekken_sim::crossover::Grab { low: other.crouch, ..g }),
            Self::Soul(b) => b.grab(other),
            Self::Mkd(b) => b.grab(other),
            Self::Bronx(b) => b.grab(other),
            Self::Native(b) => b.grab(other),
            Self::Tobal(_) | Self::Psx(_) | Self::BloodyRoar(_) => None,
        }
    }
    /// The motion of one who has the other in the hands already (`Native::holds`).
    pub(super) fn holding(&self) -> Option<String> {
        match self {
            Self::Native(b) if b.holds() => Some(b.motion()),
            _ => None,
        }
    }
    pub(crate) fn release(&mut self, v: &View) {
        match self {
            Self::Tekken(_, g) => g.fight.crossover_release(v.position, v.forward, v.health, v.down),
            Self::Tekken4(t) => t.crossover_release(v.position, v.forward, v.health, v.down),
            Self::Virtua(g) => g.fight.crossover_release(&g.setup, v.position, v.forward, v.health, v.down),
            Self::Doa(d, _) => d.release(v.position, v.forward, v.health, v.down),
            // (he would stagger once more, though he is let go on his feet)
            Self::Soul(b) => {
                b.release(v);
                if !v.down {
                    b.pose(v.position, v.forward, false);
                }
            }
            Self::Mkd(b) => b.release(v),
            Self::Tobal(b) => b.release(v),
            Self::Bronx(b) => b.release(v),
            Self::Native(b) => b.release(v),
            Self::Psx(b) => b.release(v),
            Self::BloodyRoar(b) => b.release(v),
        }
    }
    fn partner(&mut self, v: &View) {
        match self {
            Self::Tekken(_, g) => {
                let f = &mut g.fight.fighters[0];
                f.health = ((i64::from(v.health) * i64::from(f.max_health) + 9999) / 10000) as i32;
                f.position = v.position.with_y(0.) * tekken::UNITS;
                f.offset = Vec3::ZERO;
                f.floor = v.position.y * tekken::UNITS;
            }
            Self::Tekken4(t) => {
                t.fight.p[0].health = (v.health * tekken_sim::t4::HEALTH + 9999) / 10000;
                t.crossover_shift(0, v.position - t.crossover_position());
            }
            Self::Virtua(g) => {
                g.fight.f[0].hp = (v.health * vf4::fight::MAX_HP + 9999) / 10000;
                g.fight.f[0].pos = v.position;
            }
            Self::Doa(d, _) => {
                d.health = v.health;
                d.shift(v.position - d.position());
            }
            Self::Soul(b) => {
                b.pose(v.position, v.forward, false);
            }
            Self::Mkd(b) => b.pose(v.position, v.forward, false),
            Self::Tobal(b) => b.pose(v.position, v.forward, false),
            Self::Bronx(b) => b.pose(v.position, v.forward),
            Self::Native(b) => b.pose(v.position, v.forward),
            Self::Psx(b) => b.partner(v),
            Self::BloodyRoar(b) => b.partner(v),
        }
    }
    pub(crate) fn rig(&self, role: usize) -> Option<ok_pak_common::rig::Rig> {
        Some(match self {
            Self::Tekken(_, g) => tekken_pak::rules::rig::rig(&g.bodies[role].character, None),
            Self::Tekken4(t) => tekken_pak::rules::rig::rig(&t.characters[role], Some(t.crossover_scale())),
            Self::Virtua(v) => retarget::vf4(&v.setup.fighters[role].joints),
            Self::Doa(_, ch) => retarget::doa2(ch),
            Self::Psx(b) if role == 1 => retarget::psx(&b.data.fighters[1].models[0], Title::Br2),
            Self::Soul(b) => retarget::soul(b),
            Self::Mkd(b) => b.rig(),
            Self::Tobal(b) => retarget::tobal(b),
            Self::Bronx(b) => b.rig(),
            Self::Native(b) if role == 1 => b.partner_rig(),
            Self::Native(b) => b.rig(),
            Self::Psx(b) => retarget::psx(b.model(), b.title),
            Self::BloodyRoar(b) if role == 1 => return b.drive_rig(),
            Self::BloodyRoar(b) => b.rig(),
        })
    }
    pub(crate) fn pose(&self, role: usize) -> Vec<glam::Mat4> {
        let (pose, place) = match self {
            Self::Tekken(_, g) => g.pose(role),
            Self::Tekken4(t) => t.crossover_pose(role),
            Self::Virtua(v) => return v.setup.pose(role, &v.fight.f[role]),
            Self::Doa(d, ch) => return doa2_pose(d, role, Some(ch)),
            Self::Soul(b) if role == 1 => return b.partner_pose(),
            Self::Soul(b) => return b.matrices(),
            Self::Mkd(b) if role == 1 => return b.partner_pose(),
            Self::Mkd(b) => return b.matrices(),
            Self::Tobal(b) => return b.matrices(),
            Self::Bronx(b) if role == 1 => return b.partner_pose(),
            Self::Native(b) if role == 1 => return b.partner_pose(),
            Self::Bronx(b) => return b.matrices(),
            Self::Native(b) => return b.matrices(),
            Self::Psx(b) => return b.role_pose(role),
            Self::BloodyRoar(b) if role == 1 => return b.drive_pose(),
            Self::BloodyRoar(b) => return b.world_pose(),
        };
        pose.into_iter().map(|m| place * m).collect()
    }
}
impl Match {
    pub(super) fn release_grapple(&mut self) {
        let Some(attacker) = self.grappling() else { return };
        let floor = self.ground_height(self.state.views[1 - attacker].position, 1 - attacker);
        let victim = &mut self.fighters[1 - attacker];
        let (form, rig) = (victim.form_index(), victim.rig(0));
        if self.training.is_some() {
            self.state.views[1 - attacker].health = 10000;
        }
        victim.release(&self.state.views[1 - attacker]);
        self.reactions[1 - attacker].fence(victim);
        // (a spent Beast is human again from here on, and lies where the throw left it)
        let changed = form != victim.form_index();
        for f in &mut self.fighters {
            if let Fighter::Doa(d, _) = f {
                d.paired = false;
            }
        }
        if let Some(pose) = self.state.pose_override[1 - attacker].take()
            && let Some(pose) = if changed { self.reactions[1 - attacker].reformed(&self.fighters[1 - attacker], rig.as_ref(), &pose, floor) } else { Some(pose) }
        {
            let seen = &self.state.views[1 - attacker];
            if seen.down {
                let mould = self.reactions[attacker].mould.clone();
                self.reactions[1 - attacker].hire(&self.fighters[attacker], mould.as_ref());
                self.reactions[1 - attacker].lie(&self.fighters[1 - attacker], seen, floor, pose.clone());
            }
            self.state.pose_fade = Some(Fade { seat: 1 - attacker, frame: 0, pose });
        }
        self.state.pair = None;
        self.refresh();
    }

    // Keep authored grip spacing when a wall moves a paired action. Separation
    // is deliberately disabled, but walls and low-body ring-out remain active.
    pub(super) fn grapple_boundaries(&mut self, before: [Vec3; 2]) -> Option<usize> {
        let attacker = self.grappling()?;
        for seat in 0..2 {
            let view = &self.state.views[seat];
            let view_gap = (view.position - self.state.views[attacker].position).with_y(0.).length();
            let mut push = self.floor_position(view.position, 0.35) - view.position;
            if seat == attacker
                && self.state.floors.is_some()
                && let Fighter::BloodyRoar(b) = &self.fighters[seat]
            {
                // The root can stay in the middle of a spin while the pelvis
                // moves metres outside it. Keep the whole path inside the rig.
                let reach = (b.effect_joints()[1] - view.position).with_y(0.).length();
                if reach > 0.35 {
                    for i in 0..16 {
                        let (x, z) = (i as f32 * std::f32::consts::TAU / 16.).sin_cos();
                        let edge = view.position + push + Vec3::new(x, 0., z) * (reach + 0.25);
                        push += self.floor_position(edge, 0.) - edge;
                    }
                }
            }
            if self.state.vf4_walls {
                if self.state.enclosed {
                    if let Some(v) = self.vf() {
                        push = v.setup.stage.crossover_wall_position(before[seat], view.position, 0.35) - view.position;
                    }
                } else {
                    let delta = view.position - before[seat];
                    let body: Vec<_> = view.hurt.iter().map(|b| tekken_sim::crossover::Sweep { from: b.to - delta, ..*b }).collect();
                    if let Some(v) = self.vf_mut() {
                        push = v.fight.crossover_external_walls(&v.setup, &body, false).0;
                    }
                }
            }
            if let Some(pen) = &self.state.pen {
                let to = self.state.views[seat].position + push;
                push += pen.hold(to) - to;
            }
            if let Some(w) = &self.state.walls {
                let from = before[seat];
                let to = self.state.views[seat].position + push;
                let steps = (from.distance(to) / 0.05).ceil().clamp(1.0, 512.0) as u32;
                let mut safe = from;
                for n in 1..=steps {
                    let at = from.lerp(to, n as f32 / steps as f32);
                    if w.blocked(at * tekken::UNITS) {
                        break;
                    }
                    safe = at;
                }
                push += (safe - to).with_y(0.0);
            }
            if seat != attacker
                && let Fighter::BloodyRoar(b) = &mut self.fighters[attacker]
                && (push.length_squared() > 1e-8 || view_gap > BR3_ARENA)
            {
                b.meet_wall();
            }
            if push.length_squared() > 1e-8 {
                self.state.wall_contacts[seat] += 1;
                match &mut self.fighters[attacker] {
                    Fighter::Doa(d, _) => d.pair_shift(push),
                    Fighter::Virtua(v) => v.fight.crossover_pair_shift(push),
                    Fighter::Tekken4(t) => {
                        for j in 0..2 {
                            t.crossover_shift(j, push);
                        }
                    }
                    Fighter::Tekken(_, g) => {
                        for f in &mut g.fight.fighters {
                            f.position += push * tekken::UNITS;
                        }
                    }
                    Fighter::BloodyRoar(b) => b.state.position += push,
                    Fighter::Soul(b) => b.shift(push),
                    Fighter::Mkd(b) => b.shift(push),
                    Fighter::Tobal(b) => b.shift(push),
                    Fighter::Bronx(b) => b.shift(push),
                    Fighter::Native(b) => b.shift(push),
                    Fighter::Psx(b) => b.place.position += push,
                }
                self.shift(1 - attacker, push);
                self.refresh();
            }
        }
        // A throw bypasses normal separation and ground sampling. Follow
        // the deck after any wall correction, retaining the lift animation.
        if let Some(g) = self.state.floors.as_ref().map(|f| f.ground()) {
            let floor = self.state.views.each_ref().map(|v| g.height(v.position.x, v.position.z));
            let height = floor[attacker];
            match &mut self.fighters[attacker] {
                Fighter::Doa(d, _) => {
                    d.pair_shift(Vec3::Y * (height - d.ground().height(0., 0.)));
                    d.set_floor(height);
                }
                Fighter::Virtua(v) => {
                    v.fight.crossover_pair_shift(Vec3::Y * (height - v.setup.stage.floor_y));
                    Arc::make_mut(&mut v.setup.stage).floor_y = height;
                }
                Fighter::Tekken4(t) => t.crossover_set_floor(height),
                Fighter::Tekken(_, g) => {
                    for (f, y) in g.fight.fighters.iter_mut().zip([height, floor[1 - attacker]]) {
                        f.floor = y * tekken::UNITS;
                    }
                }
                Fighter::BloodyRoar(b) => b.state.position.y = height,
                Fighter::Soul(b) => b.actor.elevation = height,
                Fighter::Mkd(b) => b.set_floor(height),
                Fighter::Tobal(b) => b.y = height,
                Fighter::Bronx(b) => b.set_floor(height),
                Fighter::Native(b) => b.set_floor(height),
                Fighter::Psx(b) => b.place.position.y = height,
            }
            self.refresh();
        }
        if self.state.vf4_walls
            && !self.state.enclosed
            && self.state.phase == Phase::Fight
            && let Some(loser) = (0..2).find(|&i| self.off_vf4_ring(&self.state.views[i]))
        {
            self.grapple_pose();
            self.release_grapple();
            return Some(loser);
        }
        None
    }

    pub fn grappling(&self) -> Option<usize> {
        self.state.pair.as_ref().map(|p| p.attacker)
    }

    // The Bloody Roar scripts resolve the command and start both roles
    // in the same tick. Claim them before separation or a second contact pass.
    pub(super) fn step_controllers(&mut self, pads: [Pad; 2]) -> bool {
        let first = (self.state.frame & 1) as usize;
        for i in [first, 1 - first] {
            self.advance_seat(i, pads[i]);
            if self.reactions[i].active() {
                continue;
            }
            let name = match &self.fighters[i] {
                Fighter::Psx(b) if b.sim.guest_holds() => b.motion(),
                Fighter::BloodyRoar(b) if b.driving() => format!("br3_drive_{}", b.motion()),
                _ => continue,
            };
            self.begin_pair(i, name, true);
            return true;
        }
        false
    }

    pub(super) fn try_grab(&mut self) {
        if self.state.pair.is_some() {
            return;
        }
        // The hold has already intercepted a strike during the contact pass.
        if let Some(i) = self.fighters.iter().position(|f| matches!(f,Fighter::Doa(d,_) if d.held)) {
            self.begin_pair(i, "doa2_hold".into(), true);
            return;
        }
        if let Some((i, name)) = self.fighters.iter().enumerate().find_map(|(i, f)| Some((i, f.holding()?))) {
            self.begin_pair(i, name, true);
            return;
        }
        if !self.state.hits.is_empty() || self.reactions.iter().any(Reaction::active) {
            return;
        }
        for i in if self.state.frame & 1 == 0 { [0, 1] } else { [1, 0] } {
            let other = &self.reactions[i].native(&self.fighters[i], &self.state.views[1 - i]);
            let Some(mut g) = self.fighters[i].grab(other) else { continue };
            let from = g.volumes.first().map_or(self.state.views[i].position, |v| v.from);
            if let Some(near) = other.hurt.iter().min_by(|a, b| a.to.distance_squared(from).total_cmp(&b.to.distance_squared(from))) {
                // (Tekken's are points for its own broad bodies: they went by other games' narrow ones)
                g.volumes.iter_mut().for_each(|v| v.radius = v.radius.max(0.1).max(0.24 - near.radius));
                // (and over a child, under a giant or beside whoever leans: the hands go to the nearest part of him who
                // stands, but not after one who ducks or steps out of the line between the two)
                if !other.crouch && !other.down && !other.air {
                    let aside = (other.position - self.state.views[i].position).with_y(0.).normalize_or_zero().cross(Vec3::Y);
                    let by = aside * aside.dot(near.to - other.position).clamp(-0.3, 0.3) + Vec3::Y * (near.to.y - from.y).clamp(-0.3, 0.3);
                    g.volumes.iter_mut().for_each(|v| (v.from, v.to) = (v.from + by, v.to + by));
                }
            }
            // (nor do its throws of one who lies need another's leave)
            let floored = other.down && other.health > 0 && !other.invulnerable && matches!(self.fighters[i], Fighter::Doa(..));
            if !floored && !g.touches(other) {
                continue;
            }
            let connected = match &mut self.fighters[i] {
                Fighter::Tekken(_, t) => {
                    t.fight.crossover_begin_throw(other);
                    false
                }
                Fighter::Tekken4(t) => {
                    t.crossover_begin_throw(other);
                    false
                }
                Fighter::Doa(d, _) => {
                    d.begin_throw(&super::participants::doa2_foe(d, other));
                    false
                }
                Fighter::Virtua(v) => {
                    if !v.fight.crossover_begin_throw(&v.setup, other) {
                        continue;
                    }
                    true
                }
                Fighter::Soul(b) => {
                    b.begin_grab(other);
                    true
                }
                Fighter::Mkd(b) => {
                    b.begin_grab(other);
                    true
                }
                Fighter::Bronx(b) => {
                    b.begin_grab(other);
                    true
                }
                Fighter::Native(b) => {
                    b.begin_grab(other);
                    true
                }
                Fighter::Tobal(_) | Fighter::Psx(_) | Fighter::BloodyRoar(_) => continue,
            };
            self.begin_pair(i, g.name, connected);
            break;
        }
    }
    pub(super) fn begin_pair(&mut self, i: usize, name: String, connected: bool) {
        self.state.pose_fade = None;
        self.state.pose_override = [None, None];
        self.reactions.iter_mut().for_each(Reaction::end);
        match &mut self.fighters[1 - i] {
            Fighter::Mkd(b) => b.hush(),
            Fighter::Bronx(b) => b.hush(),
            Fighter::Native(b) => b.hush(),
            _ => {}
        }
        let rigs = self.fighters[i].rig(1).zip(self.fighters[1 - i].rig(0));
        if connected {
            self.state.throws[i] += 1;
        }
        self.state.pair = Some(Pair {
            attacker: i,
            camera: self.new_grapple_camera(i),
            camera_request: None,
            previous_flags: [0; 2],
            frames: 0,
            connected,
            name: name.clone(),
            health: self.state.views[1 - i].health,
            rigs,
        });
        log::info!("crossover grab P{} {}", i + 1, name);
        self.refresh();
    }

    pub(super) fn pair_view(&mut self) {
        let Some(p) = &self.state.pair else { return };
        self.state.views[1 - p.attacker] = match &self.fighters[p.attacker] {
            Fighter::Doa(d, _) => d.view_of(1),
            Fighter::Virtua(v) => v.fight.crossover_view_at(&v.setup, 1),
            Fighter::Tekken(_, g) => g.fight.crossover_view_at(&g.spheres()[1], 1),
            Fighter::Tekken4(t) => t.crossover_partner_view(),
            Fighter::BloodyRoar(b) => match b.drive_view() {
                Some(v) => v,
                None => return,
            },
            Fighter::Soul(b) => b.victim(),
            Fighter::Mkd(b) => b.victim(),
            Fighter::Tobal(b) => b.view(),
            Fighter::Bronx(b) => b.victim(),
            Fighter::Native(b) => b.victim(),
            Fighter::Psx(b) => b.partner_view(),
        };
        if let Some(k) = self.reactions[p.attacker].grown() {
            size::view(&mut self.state.views[1 - p.attacker], self.fighters[p.attacker].position(), k);
        }
        // The paired controller is the only hit pass while these roles are bound.
        for v in &mut self.state.views {
            v.attack = None;
        }
    }

    pub(super) fn step_grapple(&mut self, pads: [Pad; 2]) {
        let Some(mut pair) = self.state.pair.take() else { return };
        pair.frames += 1;
        let i = pair.attacker;
        for f in &mut self.fighters {
            if let Fighter::Tekken4(t) = f {
                t.sounds.clear();
            }
        }
        let native = self.fighters[1 - i].tekken_buttons();
        let guest = pads[1 - i];
        let other = self.reactions[i].native(&self.fighters[i], &self.state.views[1 - i]);
        let dual = [pads[i], if native { guest } else { tekken_pad(actions(guest)) }];
        let (connected, recovered) = match &mut self.fighters[i] {
            Fighter::Doa(d, _) => {
                let b = actions(pads[i]);
                d.step([b.g, b.p, b.k], [b.left, b.right, b.up, b.down], &other, self.state.screen_right);
                (d.f.sides[1].b32 == 1, d.pair_recovered())
            }
            Fighter::Virtua(v) => {
                let mut p = [actions(pads[i]), if native { virtua_pad(guest) } else { actions(guest) }];
                for (p, f) in p.iter_mut().zip(&v.fight.f) {
                    if f.state.free() {
                        *p = Buttons::default();
                    }
                }
                pair.previous_flags = std::array::from_fn(|j| v.setup.info(j, &v.fight.f[j].mot.name).map_or(0, |m| m.flags));
                v.fight.crossover_pair_step(&v.setup, p);
                (true, v.fight.crossover_pair_recovered())
            }
            Fighter::Tekken4(t) => {
                t.crossover_pair_step(dual);
                (t.crossover_pair_connected(), t.crossover_pair_recovered())
            }
            Fighter::Tekken(_, t) => {
                t.crossover_pair_step(dual);
                (t.fight.fighters.iter().any(|f| f.locked || f.thrown), t.fight.crossover_pair_recovered())
            }
            Fighter::BloodyRoar(b) => {
                b.step(actions(pads[i]), &other, self.state.screen_right, self.state.phase);
                (true, !b.driving())
            }
            Fighter::Soul(b) => (true, b.step_grab(pads[i], dual[1])),
            Fighter::Mkd(b) => (true, b.step_grab()),
            Fighter::Bronx(b) => (true, b.step_grab()),
            Fighter::Native(b) => {
                b.steer(pads[i], self.state.screen_right);
                (true, b.step_grab(if native { guest.buttons & 3 != 0 } else { guest.buttons & 6 == 6 }))
            }
            Fighter::Tobal(_) => (false, true),
            Fighter::Psx(b) => {
                b.escape(if native { guest.buttons & 3 != 0 } else { guest.buttons & 6 == 6 });
                b.step(pads[i], &other, self.state.screen_right, self.state.phase);
                (true, !b.sim.guest_holds())
            }
        };
        if connected && !pair.connected {
            self.state.throws[pair.attacker] += 1;
            pair.connected = true;
        }
        let attacker = pair.attacker;
        let old_health = pair.health;
        self.state.pair = Some(pair);
        self.refresh();
        let victim = self.state.views[1 - attacker].clone();
        self.fighters[1 - attacker].partner(&victim);
        if victim.health < old_health {
            let amount = old_health - victim.health;
            let native = match &self.fighters[attacker] {
                Fighter::Doa(..) => amount * doa2::action::crossover::HEALTH / 10000,
                Fighter::Virtua(_) => amount * vf4::fight::MAX_HP / 10000,
                Fighter::Tekken4(_) => amount * tekken_sim::t4::HEALTH / 10000,
                Fighter::Tekken(_, g) => (i64::from(amount) * i64::from(g.fight.fighters[0].max_health) / 10000 / i64::from(tekken_sim::ONE)) as i32,
                Fighter::BloodyRoar(_) => amount / br3::HP_SCALE,
                Fighter::Soul(_) => amount * soulcalibur2_pak::rules::LIFE / 10000,
                Fighter::Mkd(_) => amount,
                Fighter::Tobal(_) => amount,
                Fighter::Bronx(_) => amount * i32::from(lastbronx_pak::fight::HEALTH) / 10000,
                Fighter::Native(b) => b.own_health(amount),
                Fighter::Psx(b) => amount * i32::from(b.sim.fighters[1].o_b0) / 10000,
            };
            self.state.hit_count[attacker] += 1;
            self.state.hits.push(Contact {
                attacker,
                blocked: false,
                counter: false,
                point: victim.head.filter(|_| matches!(self.fighters[attacker], Fighter::BloodyRoar(_))).map_or(victim.position + Vec3::Y * 0.4, |p| p - Vec3::Y * 0.2),
                attack: Attack {
                    name: self.state.pair.as_ref().map_or_else(String::new, |p| p.name.clone()),
                    level: Level::Mid,
                    damage: amount,
                    native_damage: native,
                    impulses: None,
                    turn: None,
                    limb: 0,
                    stun: 0,
                    knockdown: victim.down,
                    counter_knockdown: false,
                    rise: None,
                    counter_stun: 0,
                    guard_stun: 0,
                    kick: None,
                    counter_damage: amount,
                    unblockable: true,
                    volumes: Vec::new(),
                },
            });
            self.impact_sounds();
        }
        let Some(pair) = &mut self.state.pair else { return };
        pair.health = victim.health;
        let finish = (pair.connected && recovered) || (!pair.connected && pair.frames > 20);
        if finish {
            log::info!("crossover grapple recovered P{} after {} frames", attacker + 1, pair.frames);
            self.grapple_pose();
            self.release_grapple();
        }
    }
}

/// The height of the lowest of hips, head, hands and feet.
fn lowest(rig: &ok_pak_common::rig::Rig, pose: &[glam::Mat4]) -> Option<f32> {
    use ok_pak_common::rig::Joint::*;
    [Hips, Head, HandL, HandR, FootL, FootR].iter().filter_map(|j| Some(pose.get(rig.slot(*j)?)?.w_axis.y)).reduce(f32::min)
}

/// How far a held one moves up to be as low as the throw's own victim (`theirs`), metres over the floor: all the way
/// where that one is on the floor, not at all where it is lifted off.
fn settle(theirs: f32, own: f32) -> f32 {
    (theirs - own) * ((0.6 - theirs) / 0.3).clamp(0., 1.)
}

#[cfg(test)]
#[test]
fn the_held_stand_on_the_floor_and_the_lifted_stay_up() {
    assert!((settle(0.15, 0.45) + 0.3).abs() < 1e-6 && (settle(0.1, -0.2) - 0.3).abs() < 1e-6);
    assert_eq!(settle(0.9, 1.2), 0.);
}

impl Match {
    pub(super) fn own_world_pose(&self, seat: usize) -> Vec<glam::Mat4> {
        self.reactions[seat].own_pose(&self.fighters[seat], 0)
    }
    pub(super) fn grapple_pose(&mut self) {
        if let Some(pair) = &self.state.pair {
            if let Some((source, target)) = &pair.rigs {
                let attacker = &self.fighters[pair.attacker];
                let victim = 1 - pair.attacker;
                let pose = self.reactions[pair.attacker].own_pose(attacker, 1);
                let mut out = if matches!(attacker, Fighter::BloodyRoar(_) | Fighter::Psx(_)) { target.map_drive(source, &pose) } else { target.map_limbs(source, &pose) };
                // (his own size about the hips, which hang in the thrower's grip)
                if let Some(k) = self.reactions[victim].grown()
                    && let Some(hips) = target.slot(ok_pak_common::rig::Joint::Hips).and_then(|i| out.get(i)).map(|m| m.w_axis.truncate())
                {
                    let grow = size::about(hips, k);
                    out.iter_mut().for_each(|m| *m = grow * *m);
                }
                // (else a short one hangs over the floor the throw has its victims stand on, and a tall one is in it)
                if let Some((own, theirs)) = lowest(target, &out).zip(lowest(source, &pose)) {
                    let floor = self.ground_height(self.state.views[victim].position, victim);
                    let down = glam::Mat4::from_translation(Vec3::Y * settle(theirs - floor, own - floor));
                    out.iter_mut().for_each(|m| *m = down * *m);
                }
                self.state.pose_override[victim] = Some(out);
            }
        } else if let Some(mut fade) = self.state.pose_fade.take() {
            fade.frame += 1;
            let weight = (fade.frame as f32 / 8.0).min(1.0);
            let pose = self.own_world_pose(fade.seat);
            self.state.pose_override[fade.seat] = Some(
                pose.iter()
                    .zip(&fade.pose)
                    .map(|(to, from)| {
                        // Hidden costume parts have zero scale and no rotation to interpolate.
                        if from.x_axis == glam::Vec4::ZERO || to.x_axis == glam::Vec4::ZERO {
                            return *to;
                        }
                        let (scale, a, p) = from.to_scale_rotation_translation();
                        let (_, b, q) = to.to_scale_rotation_translation();
                        glam::Mat4::from_scale_rotation_translation(scale, a.slerp(b, weight), p.lerp(q, weight))
                    })
                    .collect(),
            );
            if fade.frame < 8 {
                self.state.pose_fade = Some(fade);
            } else {
                self.state.pose_override[fade.seat] = None;
            }
        }
        // Resolve weighted helper bones both during the hold and on release.
        for (f, pose) in self.fighters.iter().zip(&mut self.state.pose_override) {
            if let Some(pose) = pose {
                f.finish_paired_skin(pose);
            }
        }
    }
}

impl Fighter {
    pub(super) fn finish_paired_skin(&self, pose: &mut [glam::Mat4]) {
        match self {
            Self::Tekken(_, g) => tekken::finish_skin(&g.bodies[0], pose),
            Self::Tekken4(t) => t.crossover_helpers(pose),
            _ => {}
        }
    }
}

/// A DOA2 side's bones as world matrices per costume node (nodes past the 23 bones stay identity).
pub(super) fn doa2_pose(d: &doa2_pak::rules::action::crossover::Cross, side: usize, c: Option<&ok_pak_assets::Character>) -> Vec<glam::Mat4> {
    let bones = &d.f.sides[side].sk.bones;
    (0..c.map_or(bones.len(), |c| c.nodes.len())).map(|b| bones.get(b).map_or(glam::Mat4::IDENTITY, |m| glam::Mat4::from_cols_slice(&m.0.concat()))).collect()
}

#[cfg(test)]
impl Match {
    /// The hips of whoever Bloody Roar 3 holds: metres over the floor and off the attacker.
    pub(crate) fn held_by_br3(&self) -> Option<(f32, f32)> {
        let p = self.state.pair.as_ref().filter(|p| matches!(self.fighters[p.attacker], Fighter::BloodyRoar(_)))?;
        let v = 1 - p.attacker;
        let slot = p.rigs.as_ref()?.1.slot(ok_pak_common::rig::Joint::Hips)?;
        let hips = self.state.pose_override[v].as_ref()?.get(slot)?.w_axis.truncate();
        Some((hips.y - self.ground_height(hips, v), (hips - self.state.views[p.attacker].position).with_y(0.).length()))
    }
}
