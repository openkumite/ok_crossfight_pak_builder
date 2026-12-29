//! Training: no clock and no knockout, a dummy that does as it is told, and what the last blows took.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dummy {
    #[default]
    Stand,
    Crouch,
    Jump,
    Guard,
    LowGuard,
    Cpu,
    Player,
}
impl Dummy {
    pub const ALL: [(Self, &str); 7] =
        [(Self::Stand, "STAND"), (Self::Crouch, "CROUCH"), (Self::Jump, "JUMP"), (Self::Guard, "GUARD"), (Self::LowGuard, "LOW GUARD"), (Self::Cpu, "CPU"), (Self::Player, "PLAYER 2")];
    pub fn turn(&mut self, by: isize) {
        let at = Self::ALL.iter().position(|d| d.0 == *self).unwrap_or(0) as isize;
        *self = Self::ALL[(at + by).rem_euclid(Self::ALL.len() as isize) as usize].0;
    }
    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|d| d.0 == self).map_or("", |d| d.1)
    }
}

/// The blows one seat took without coming free between them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Combo {
    pub hits: u32,
    /// In ten-thousandths of a full bar.
    pub damage: i32,
    pub last: i32,
    /// He is still held by the last blow; frames of it left where his own game alone knows.
    held: bool,
    stun: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Training {
    pub dummy: Dummy,
    pub combos: [Combo; 2],
}

impl Combo {
    fn add(&mut self, damage: i32, stun: u32) {
        if !self.held {
            *self = Self::default();
        }
        self.hits += 1;
        self.damage += damage;
        (self.last, self.held, self.stun) = (damage, true, stun);
    }
}

impl Match {
    pub(super) fn training_pads(&self, mut pads: [Pad; 2]) -> [Pad; 2] {
        let Some(t) = &self.training else { return pads };
        let v = &self.state.views[1];
        pads[1] = match t.dummy {
            Dummy::Stand | Dummy::Guard => Pad::default(),
            Dummy::Crouch | Dummy::LowGuard => Pad { down: true, ..Pad::default() },
            Dummy::Jump => Pad { up: !v.air && self.state.frame % 60 < 6, ..Pad::default() },
            Dummy::Cpu | Dummy::Player => return pads,
        };
        // (nobody lies there for ever)
        pads[1].up |= v.down;
        pads[1].down &= !v.down;
        pads
    }
    /// Every game guards its own way, some without a button: the dummy guards or not as it is told.
    pub(super) fn training_guard(&mut self) {
        let Some(t) = &self.training else { return };
        let v = &mut self.state.views[1];
        match t.dummy {
            Dummy::Cpu | Dummy::Player => {}
            Dummy::Guard | Dummy::LowGuard => v.guard = !v.down && !v.air && !t.combos[1].held,
            _ => v.guard = false,
        }
    }
    /// After a frame's blows: count them, and nobody is worn down by them.
    pub(super) fn training_step(&mut self) {
        let Some(mut t) = self.training.take() else { return };
        for h in self.state.hits.iter().filter(|h| !h.blocked) {
            let damage = if h.counter { h.attack.counter_damage } else { h.attack.damage };
            t.combos[1 - h.attacker].add(damage, h.attack.stun);
        }
        for (k, c) in t.combos.iter_mut().enumerate() {
            let v = &self.state.views[k];
            c.stun = c.stun.saturating_sub(1);
            let struck = self.state.hits.iter().any(|h| h.attacker != k && !h.blocked);
            c.held &= struck || self.state.pair.is_some() || v.down || v.air || self.reactions[k].holds(&self.fighters[k]).unwrap_or(c.stun > 0);
        }
        if self.state.pair.is_none() {
            for k in 0..2 {
                self.fighters[k].heal(&self.state.views[k]);
                self.state.views[k].health = 10000;
            }
        }
        self.training = Some(t);
    }
    /// Both back on their marks, at once.
    pub fn training_reset(&mut self) {
        self.reset_round();
        self.state.phase = Phase::Fight;
        if let Some(t) = &mut self.training {
            t.combos = Default::default();
        }
    }
}

impl Fighter {
    /// A guest who keeps his health to himself is spared the damage instead ([`Match::receive`]).
    pub(super) fn keeps_health(&self) -> bool {
        matches!(self, Self::Soul(_) | Self::Mkd(_) | Self::Tobal(_) | Self::Bronx(_) | Self::Ehrgeiz(_))
    }
    fn heal(&mut self, seen: &View) {
        match self {
            Self::Tekken(_, g) => g.fight.fighters[0].health = g.fight.fighters[0].max_health,
            Self::Tekken4(t) => t.fight.p[0].health = tekken_sim::t4::HEALTH,
            Self::Virtua(v) => v.fight.f[0].hp = vf4::fight::MAX_HP,
            Self::Doa(d, _) => d.health = 10000,
            Self::Psx(b) => b.place.health = 10000,
            Self::BloodyRoar(b) => b.heal(),
            // (Tobal 2's spells cost their caster health)
            Self::Soul(_) | Self::Mkd(_) | Self::Tobal(_) | Self::Bronx(_) | Self::Ehrgeiz(_) => {
                if seen.health < 3000 && seen.attack.is_none() && !seen.air {
                    self.release(&View { health: 10000, down: false, ..seen.clone() });
                }
            }
        }
    }
}

#[test]
fn blows_add_up_until_he_is_free() {
    let mut c = Combo::default();
    c.add(800, 10);
    c.add(500, 10);
    assert_eq!((c.hits, c.damage, c.last), (2, 1300, 500));
    c.held = false;
    c.add(300, 10);
    assert_eq!((c.hits, c.damage, c.last), (1, 300, 300));
}
#[test]
fn the_dummys_orders_go_round() {
    let mut d = Dummy::default();
    d.turn(-1);
    assert_eq!(d.name(), "PLAYER 2");
    d.turn(1);
    assert_eq!(d, Dummy::Stand);
}
