//! A checkpoint belongs to one loaded lineup. Restoration mutates the current
//! controllers, keeping assets, GPU handles and the host window alive.
use super::*;
use bloody_roar_pak::rules::fight::sim;
pub(super) enum Controller {
    Tekken(Box<Game>),
    Tekken4(Box<tekken::t4::T4Fight>),
    Virtua(Box<Fight>, f32),
    Doa(Box<doa2::action::crossover::Cross>),
    Beast(Box<br3::Checkpoint>),
    Soul(Box<soulcalibur2_pak::rules::guest::Guest>),
    Mkd(Box<super::mkd::Guest>),
    Tobal(Box<tobal2_pak::rules::fight::guest::Guest>),
    Bronx(Box<lastbronx_pak::fight::Guest>),
    Native(Box<dyn crate::native::Native>),
    Psx(Box<sim::Match>, psx::Place),
}
pub struct Checkpoint {
    common: RoundState,
    controllers: [Controller; 2],
    reactions: [reaction::Checkpoint; 2],
    arena: Option<Box<Fight>>,
}
impl Fighter {
    pub(super) fn checkpoint(&self) -> Controller {
        match self {
            Self::Tekken(_, g) => Controller::Tekken(g.clone()),
            Self::Tekken4(t) => Controller::Tekken4(t.clone()),
            Self::Virtua(v) => Controller::Virtua(Box::new(v.fight.clone()), v.setup.stage.floor_y),
            Self::Doa(d, _) => Controller::Doa(d.clone()),
            Self::BloodyRoar(b) => Controller::Beast(Box::new(b.checkpoint())),
            Self::Soul(p) => Controller::Soul(p.clone()),
            Self::Mkd(p) => Controller::Mkd(p.clone()),
            Self::Tobal(p) => Controller::Tobal(p.clone()),
            Self::Bronx(p) => Controller::Bronx(p.clone()),
            Self::Native(p) => Controller::Native(p.clone()),
            Self::Psx(p) => Controller::Psx(p.sim.clone(), p.place),
        }
    }
    pub(super) fn rewind(&mut self, s: &Controller) {
        match (self, s) {
            (Self::Tekken(_, g), Controller::Tekken(t)) => g.clone_from(t),
            (Self::Tekken4(g), Controller::Tekken4(t)) => g.clone_from(t),
            (Self::Virtua(g), Controller::Virtua(t, floor)) => {
                g.fight.clone_from(t);
                Arc::make_mut(&mut g.setup.stage).floor_y = *floor;
            }
            (Self::Doa(g, _), Controller::Doa(t)) => g.clone_from(t),
            (Self::BloodyRoar(g), Controller::Beast(t)) => g.rewind(t),
            (Self::Soul(g), Controller::Soul(t)) => g.clone_from(t),
            (Self::Mkd(g), Controller::Mkd(t)) => g.clone_from(t),
            (Self::Tobal(g), Controller::Tobal(t)) => g.clone_from(t),
            (Self::Bronx(g), Controller::Bronx(t)) => g.clone_from(t),
            (Self::Native(g), Controller::Native(t)) => g.clone_from(t),
            (Self::Psx(g), Controller::Psx(t, p)) => {
                g.sim.clone_from(t);
                g.place = *p;
            }
            _ => unreachable!("a checkpoint cannot change games"),
        }
    }
}
impl Match {
    pub fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            common: self.state.clone(),
            controllers: self.fighters.each_ref().map(Fighter::checkpoint),
            reactions: self.reactions.each_ref().map(Reaction::checkpoint),
            arena: self.arena_vf.as_ref().map(|v| Box::new(v.fight.clone())),
        }
    }
    pub fn rewind(&mut self, s: &Checkpoint) {
        self.state.clone_from(&s.common);
        for (f, c) in self.fighters.iter_mut().zip(&s.controllers) {
            f.rewind(c);
        }
        for (r, s) in self.reactions.iter_mut().zip(&s.reactions) {
            r.rewind(s);
        }
        if let (Some(v), Some(f)) = (&mut self.arena_vf, &s.arena) {
            v.fight.clone_from(f);
        }
    }
    /// Stable across process boundaries. Hash gameplay observations, using
    /// the ordered lineup and rules as the seed. No renderer or wall time.
    pub fn checksum(&self, seed: u64) -> u64 {
        let mut hash = seed;
        let mut add = |v: u64| hash = (hash ^ v).wrapping_mul(0x100000001b3);
        add(self.frame);
        add(self.phase as u64);
        add(self.phase_frame.into());
        add(self.clock.into());
        add(self.grappling().unwrap_or(2) as u64);
        add(self.winner.unwrap_or(2) as u64);
        for (i, v) in self.views.iter().enumerate() {
            for n in [self.wins[i], self.hit_count[i], self.blocked_count[i], self.wall_contacts[i], self.throws[i]] {
                add(n.into());
            }
            add(v.health as u64);
            for b in [v.crouch, v.guard, v.down, v.air, v.attacking, v.invulnerable] {
                add(u64::from(b));
            }
            for p in [v.position, v.forward].into_iter().chain(v.head).chain(v.hurt.iter().map(|v| v.to)) {
                for x in p.to_array() {
                    add(x.to_bits().into());
                }
            }
            for b in self.fighters[i].motion().bytes() {
                add(b.into());
            }
            match &self.fighters[i] {
                Fighter::BloodyRoar(b) => add(b.energy() as u64),
                Fighter::Soul(b) => add(b.tick as u64),
                Fighter::Mkd(b) => add(b.checksum()),
                Fighter::Tobal(b) => add(b.tick as u64),
                Fighter::Bronx(b) => add(b.checksum()),
                Fighter::Native(b) => add(b.checksum()),
                Fighter::Psx(b) => add(b.gauge() as u64),
                _ => {}
            }
        }
        if let Some(f) = &self.floors {
            add(f.stage().into());
            add(f.fallen().into());
        }
        if let Some(p) = &self.pen {
            add(p.level() as u64);
        }
        if let Some(r) = &self.ring {
            for i in 0..4 {
                add(r.stands(i).into());
                add(r.below(i).to_bits().into());
            }
        }
        add(self.broken);
        if let Some(f) = &self.fall {
            for i in 0..4 {
                add(f.floor(i).map_or(0, |y| y.to_bits().into()));
            }
        }
        if let Some(fences) = self.fences() {
            for f in fences {
                add(f.into());
            }
        }
        hash
    }
}
