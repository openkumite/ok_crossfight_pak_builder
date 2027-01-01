//! Players own their controllers. Slot numbers are never game identifiers.
//! Only this adapter translates the common input and contact contract to native
//! calls. All controllers read the same completed frame, including on trades.
use super::*;
use tekken_sim::crossover::Sweep;

pub struct Virtua {
    pub fight: Fight,
    pub setup: Setup,
    pub enclosed: bool,
    /// The game's own computer player, and whether it plays now.
    mind: Option<vf4::cpu::Cpu>,
    auto: bool,
}

impl Virtua {
    pub fn load(root: &Path, fighter: &str, arena: Option<&str>) -> Result<Self> {
        Self::load_costume(root, fighter, arena, 0)
    }
    pub fn load_costume(root: &Path, fighter: &str, arena: Option<&str>, costume: usize) -> Result<Self> {
        let stage = arena.unwrap_or("ARE");
        let mut setup = vf4::setup_costumes(root, [fighter, fighter], stage, [costume, usize::from(costume == 0)])?;
        let enclosed = if arena.is_some() {
            let table: serde_json::Value = serde_json::from_slice(&kumite_fs::read(&root.join("gameplay/stages.json"))?)?;
            table["stages"].as_array().into_iter().flatten().any(|s| s["code"] == stage && s["ring"]["kind"] == "wall")
        } else {
            Arc::make_mut(&mut setup.stage).crossover_external_arena();
            false
        };
        let id = setup.fighters[0].char_id;
        let table: serde_json::Value = serde_json::from_slice(&kumite_fs::read(&root.join("gameplay/cpu_ai.json"))?)?;
        let mut mind = vf4::cpu::Cpu::new(&table, id, id as u32);
        if let Some(mind) = &mut mind {
            // (past the course's middle it knows all its attacks)
            mind.set_rank(26, 6, 2)?;
        }
        Ok(Self { fight: Fight::new(&setup), setup, enclosed, mind, auto: false })
    }
}

/// The native engine can keep a second, private actor for authored throws.
/// This partner is local to the adapter and never takes a match slot.
pub enum Fighter {
    Tekken(Title, Box<Game>),
    Tekken4(Box<tekken::t4::T4Fight>),
    Virtua(Box<Virtua>),
    Doa(Box<doa2::action::crossover::Cross>, Arc<ok_pak_assets::Character>),
    BloodyRoar(Box<br3::Fighter>),
    Soul(Box<soulcalibur2_pak::rules::guest::Guest>),
    Mkd(Box<super::mkd::Guest>),
    Tobal(Box<tobal2_pak::rules::fight::guest::Guest>),
    Bronx(Box<lastbronx_pak::fight::Guest>),
    Native(Box<dyn crate::native::Native>),
    Psx(Box<psx::Guest>),
}

/// Four independent attack bits survive on either seat. Three-button games
/// use guard, punch and kick in the first three bits.
pub fn action_pad(b: Buttons) -> Pad {
    Pad { left: b.left, right: b.right, up: b.up, down: b.down, buttons: u8::from(b.g) | (u8::from(b.p) << 1) | (u8::from(b.k) << 2), ..Default::default() }
}
pub fn actions(p: Pad) -> Buttons {
    Buttons { left: p.left, right: p.right, up: p.up, down: p.down, g: p.buttons & 1 != 0, p: p.buttons & 2 != 0, k: p.buttons & 4 != 0 }
}
/// The most bodies one fighter goes through.
pub(super) const FORMS: usize = 6;

/// `other` as a Dead or Alive 2 fighter's throw sees them: it reaches for the hips of its own slim fighters, and broad
/// bodies here, or those who lie, keep it further away.
pub(super) fn doa2_foe(d: &doa2::action::crossover::Cross, other: &View) -> View {
    let near = if d.f.sides[0].state == 0x10 { (other.position - d.position()).with_y(0.) } else { Vec3::ZERO };
    let position = other.position - near.clamp_length_max(if other.down { 0.6 } else { 0.2 });
    // (the guard button gets up who lies)
    View { position, guard: other.guard && !other.down, ..other.clone() }
}

impl Fighter {
    pub fn tekken(title: Title, assets: &Assets, model: usize) -> Result<Self> {
        anyhow::ensure!(matches!(title, Title::T3 | Title::Ttt), "invalid Tekken pack");
        let mut g = Game::load(assets, [model, model])?;
        g.bodies[1] = g.bodies[0].clone();
        Ok(Self::Tekken(title, Box::new(g)))
    }
    /// Another of the same fighter, at the same moment.
    pub(super) fn twin(&self) -> Self {
        match self {
            Self::Tekken(id, g) => Self::Tekken(*id, g.clone()),
            Self::Tekken4(t) => Self::Tekken4(t.clone()),
            Self::Virtua(v) => Self::Virtua(Box::new(Virtua { fight: v.fight.clone(), setup: v.setup.clone(), enclosed: v.enclosed, mind: v.mind.clone(), auto: v.auto })),
            Self::Doa(d, c) => Self::Doa(d.clone(), c.clone()),
            Self::BloodyRoar(b) => Self::BloodyRoar(Box::new(b.twin())),
            Self::Soul(b) => Self::Soul(b.clone()),
            Self::Mkd(b) => Self::Mkd(b.clone()),
            Self::Tobal(b) => Self::Tobal(b.clone()),
            Self::Bronx(b) => Self::Bronx(b.clone()),
            Self::Native(b) => Self::Native(b.clone()),
            Self::Psx(b) => Self::Psx(b.clone()),
        }
    }
    /// Does nothing hold him any more? (Tekken 4's say it by their moves: `reaction::Body`)
    pub(super) fn recovered(&self) -> bool {
        use vf4::fight::State;
        let v = self.view();
        let free = match self {
            Self::Tekken(_, g) => !g.fight.crossover_reacts(),
            Self::Tekken4(t) => t.fight.p[0].crossover_ready(&t.lists[0]),
            Self::Virtua(v) => v.fight.f[0].state.free() && !matches!(v.fight.f[0].state, State::Hitstun | State::Blockstun),
            Self::Doa(d, _) => d.f.sides[0].state <= 1,
            Self::BloodyRoar(b) => b.free() && !b.stunned(),
            Self::Soul(b) => b.free(),
            Self::Mkd(b) => b.free(),
            Self::Tobal(b) => b.free(),
            Self::Bronx(b) => b.free(),
            Self::Native(b) => b.free(),
            Self::Psx(b) => b.free(),
        };
        free && !v.down && !v.air
    }
    /// True if this adapter needs the shared sparring driver.
    pub fn set_cpu(&mut self, enabled: bool, fighting: bool) -> bool {
        match self {
            Self::Tekken4(t) => t.fight.cpu_control = enabled && fighting,
            Self::Virtua(v) if v.mind.is_some() => v.auto = enabled && fighting,
            Self::Doa(d, _) => d.f.sides[0].b0 = u8::from(!enabled || !fighting),
            Self::BloodyRoar(b) => b.set_cpu(enabled),
            Self::Psx(b) => b.set_cpu(enabled),
            Self::Bronx(b) => b.set_cpu(enabled),
            Self::Native(b) => b.set_cpu(enabled),
            _ => return enabled,
        }
        false
    }
    /// Below [`FORMS`].
    pub(crate) fn form_index(&self) -> usize {
        match self {
            Self::BloodyRoar(b) => usize::from(b.shown_beast()),
            Self::Psx(b) => b.form(),
            Self::Native(b) => b.form(),
            _ => 0,
        }
    }
    pub fn title(&self) -> Title {
        match self {
            Self::Tekken(id, _) => *id,
            Self::Tekken4(_) => Title::T4,
            Self::Virtua(_) => Title::Vf4,
            Self::Doa(..) => Title::Doa2,
            Self::Soul(_) => Title::Sc2,
            Self::Mkd(_) => Title::Mkd,
            Self::Tobal(_) => Title::Tobal2,
            Self::Bronx(_) => Title::LastBronx,
            Self::Native(b) => b.title(),
            Self::Psx(b) => b.title,
            Self::BloodyRoar(_) => Title::Br3,
        }
    }
    pub fn tekken_buttons(&self) -> bool {
        matches!(self, Self::Tekken(..) | Self::Tekken4(_) | Self::Mkd(_)) || matches!(self, Self::Native(b) if b.four_limbs())
    }
    pub(crate) fn reset(&mut self, spawn: Vec3, other: Vec3, first: bool) {
        let dir = other - spawn;
        let yaw = dir.x.atan2(dir.z);
        match self {
            Self::Tekken(_, g) => {
                g.display = None;
                g.reset_round();
                let f = &mut g.fight.fighters[0];
                f.position = spawn.with_y(0.) * tekken::UNITS;
                f.yaw = yaw;
                f.root_yaw = yaw;
                f.floor = spawn.y * tekken::UNITS;
                // The round-start alias aims at the opponent before the
                // first controller step, including at off-centre spawns.
                f.opponent.root = other * tekken::UNITS;
                f.opponent.position = f.opponent.root;
                f.opponent.yaw = (-dir.x).atan2(-dir.z);
            }
            Self::Tekken4(t) => t.crossover_reset(spawn, (yaw * 65536. / std::f32::consts::TAU) as i32 as u16),
            Self::Virtua(v) => {
                Arc::make_mut(&mut v.setup.stage).floor_y = spawn.y;
                v.fight = Fight::new(&v.setup);
                v.fight.crossover_place(&v.setup, spawn, other);
            }
            Self::Doa(d, _) if first => d.reset(spawn, other),
            Self::Doa(d, _) => d.next_round(spawn, other),
            Self::Soul(b) => b.reset(spawn, other),
            Self::Mkd(b) => b.reset(spawn, other),
            Self::Tobal(b) => b.reset(spawn, other),
            Self::Bronx(b) => b.reset(spawn, other),
            Self::Native(b) => b.reset(spawn, other),
            Self::Psx(b) => b.reset(spawn, other),
            Self::BloodyRoar(b) => {
                if first {
                    b.reset(spawn, other)
                } else {
                    b.next_round(spawn, other)
                }
            }
        }
    }
    pub(crate) fn advance(&mut self, pad: Pad, other: &View, axis: Vec3, phase: Phase) {
        let b = actions(pad);
        match self {
            Self::Tekken(_, g) => {
                g.fight.screen_right = axis;
                g.head_live = phase == Phase::Fight;
                g.crossover_step(pad, other);
            }
            Self::Tekken4(g) => g.crossover_step(pad, other, axis),
            Self::Virtua(v) => {
                let Virtua { fight, setup, mind, auto, .. } = &mut **v;
                let pad = if let (true, Some(mind)) = (*auto, mind) { fight.crossover_think(setup, mind, other, axis) } else { b };
                fight.crossover_step(setup, pad, other, axis)
            }
            Self::Doa(g, _) => {
                if other.down {
                    // the one who lies gets up at the other game's time, not at this one's
                    (g.f.sides[1].gcc8, g.f.sides[1].gcb8) = (0, 30);
                }
                g.step([b.g, b.p, b.k], [b.left, b.right, b.up, b.down], &doa2_foe(g, other), axis)
            }
            Self::Soul(g) => g.step(pad, other, axis, phase),
            Self::Mkd(g) => g.step(pad, other, axis, phase),
            Self::Tobal(g) => g.step(pad, other, axis, phase),
            Self::Bronx(g) => g.step(pad, other, axis, phase),
            Self::Native(g) => g.step(pad, other, axis, phase),
            Self::Psx(g) => g.step(pad, other, axis, phase),
            Self::BloodyRoar(g) => g.step(b, other, axis, phase),
        }
    }
    pub(super) fn view(&self) -> View {
        match self {
            Self::Tekken(_, g) => g.fight.crossover_view(&g.spheres()[0]),
            Self::Tekken4(g) => g.crossover_view(0),
            Self::Virtua(v) => v.fight.crossover_view(&v.setup),
            Self::Doa(g, _) => g.view(),
            Self::Soul(g) => g.view(),
            Self::Mkd(g) => g.view(),
            Self::Tobal(g) => g.view(),
            Self::Bronx(g) => g.view(),
            Self::Native(g) => g.view(),
            Self::Psx(g) => g.view(),
            Self::BloodyRoar(g) => g.view(),
        }
    }
    pub(super) fn body(&self) -> Vec<Sweep> {
        match self {
            Self::Tekken(_, g) => g.spheres()[0].push.iter().map(|s| Sweep { from: s.centre / tekken::UNITS, to: s.centre / tekken::UNITS, radius: s.radius / tekken::UNITS }).collect(),
            Self::Tekken4(g) => g.crossover_body(),
            Self::Virtua(v) => v.fight.crossover_body(),
            Self::Doa(g, _) => g.body(),
            Self::Soul(g) => g.body(),
            Self::Mkd(g) => g.body(),
            Self::Tobal(g) => g.body(),
            Self::Bronx(g) => g.body(),
            Self::Native(g) => g.body(),
            Self::Psx(g) => g.body(),
            Self::BloodyRoar(g) => g.body(),
        }
    }
    pub(crate) fn position(&self) -> Vec3 {
        match self {
            Self::Tekken(_, g) => g.fight.fighters[0].root() / tekken::UNITS,
            Self::Tekken4(g) => g.crossover_position(),
            Self::Virtua(v) => v.fight.f[0].pos,
            Self::Doa(g, _) => g.position(),
            Self::Soul(g) => g.position(),
            Self::Mkd(g) => g.position(),
            Self::Tobal(g) => g.position(),
            Self::Bronx(g) => g.position(),
            Self::Native(g) => g.position(),
            Self::Psx(g) => g.place.position,
            Self::BloodyRoar(g) => g.state.position,
        }
    }
    pub(crate) fn shift(&mut self, delta: Vec3) {
        match self {
            Self::Tekken(_, g) => g.fight.fighters[0].position += delta * tekken::UNITS,
            Self::Tekken4(g) => g.crossover_shift(0, delta),
            Self::Virtua(v) => v.fight.crossover_shift(delta),
            Self::Doa(g, _) => g.shift(delta),
            Self::Soul(g) => g.shift(delta),
            Self::Mkd(g) => g.shift(delta),
            Self::Tobal(g) => g.shift(delta),
            Self::Bronx(g) => g.shift(delta),
            Self::Native(g) => g.shift(delta),
            Self::Psx(g) => g.place.position += delta,
            Self::BloodyRoar(g) => g.state.position += delta,
        }
    }
    pub(super) fn floor(&mut self, height: f32, terrain: bool) {
        match self {
            Self::Tekken(_, g) => g.fight.fighters[0].floor = height * tekken::UNITS,
            Self::Tekken4(g) => {
                if terrain {
                    g.crossover_set_floor(height)
                }
            }
            Self::Virtua(v) => {
                Arc::make_mut(&mut v.setup.stage).floor_y = height;
                if !v.fight.f[0].air {
                    v.fight.crossover_shift(Vec3::Y * (height - v.fight.f[0].pos.y));
                }
            }
            Self::Doa(g, _) => g.set_floor(height),
            Self::Soul(g) => g.actor.elevation = height,
            Self::Mkd(g) => g.set_floor(height),
            Self::Tobal(g) => g.y = height,
            Self::Bronx(g) => g.set_floor(height),
            Self::Native(g) => g.set_floor(height),
            Self::Psx(g) => g.place.position.y = height,
            Self::BloodyRoar(g) => g.state.position.y = height,
        }
    }
    pub(super) fn confirm(&mut self, h: &mut Contact) {
        match self {
            Self::Tekken(_, g) => g.fight.crossover_connected(h.blocked, h.counter),
            Self::Tekken4(g) => g.fight.p[0].crossover_connected(h.blocked, h.counter),
            Self::Virtua(v) => v.fight.crossover_connected(&v.setup, h.blocked, h.counter),
            Self::Doa(g, _) => g.connected(),
            Self::Soul(g) => g.connected(h),
            Self::Mkd(g) => g.connected(h),
            Self::Tobal(g) => g.connected(h),
            Self::Bronx(g) => g.connected(h),
            Self::Native(g) => g.connected(h),
            Self::Psx(g) => g.connected(h),
            Self::BloodyRoar(g) => g.connected(h),
        }
    }
    /// [`Self::receive`] from `by`: one of the same game is struck as there.
    pub(super) fn receive_from(&mut self, h: &Contact, source: &View, by: &Fighter) {
        match (self, by) {
            (Self::Psx(g), Self::Psx(by)) if g.title == by.title => g.hit(h, Some(by)),
            (Self::BloodyRoar(g), Self::BloodyRoar(by)) => g.hit(h, Some(by)),
            (f, _) => f.receive(h, source),
        }
    }
    pub(super) fn receive(&mut self, h: &Contact, source: &View) {
        match self {
            Self::Tekken(_, g) => g.fight.crossover_hit(h, source.position),
            Self::Tekken4(g) => g.crossover_hit(0, h),
            Self::Virtua(v) => v.fight.crossover_hit(&v.setup, h, source.position),
            Self::Doa(g, _) => g.hit(h, source),
            Self::Soul(g) => g.hit(h, source),
            Self::Mkd(g) => g.hit(h, source),
            Self::Tobal(g) => g.hit(h, source),
            Self::Bronx(g) => g.hit(h, source),
            Self::Native(g) => g.hit(h, source),
            Self::Psx(g) => g.hit(h, None),
            Self::BloodyRoar(g) => g.hit(h, None),
        }
    }
    pub fn motion(&self) -> String {
        match self {
            Self::Tekken(_, g) => g.fight.fighters[0].animation(&g.fight.data).0.to_string(),
            Self::Tekken4(t) => format!("t4_{:04x}", t.lists[0].motion_of(t.fight.p[0].mv)),
            Self::Virtua(v) => v.fight.f[0].mot.name.clone(),
            Self::Doa(d, _) => format!("doa2_{:03x}", d.f.sides[0].action),
            Self::Soul(b) => b.motion(),
            Self::Mkd(b) => b.motion(),
            Self::Tobal(b) => b.motion(),
            Self::Bronx(b) => b.motion(),
            Self::Native(b) => b.motion(),
            Self::Psx(b) => b.motion(),
            Self::BloodyRoar(b) => format!("br3_{}{:03}", if b.beast() { "beast_" } else { "" }, b.motion()),
        }
    }
}

impl Match {
    /// Replacing a fighter must keep an independently selected VF4 arena alive.
    /// Signatures for paired actions and the previous replay expire at a round reset.
    pub fn replace(&mut self, seat: usize, fighter: Fighter) {
        self.state.presentation_slots[seat] = Default::default();
        if let Fighter::Virtua(v) = std::mem::replace(&mut self.fighters[seat], fighter)
            && self.state.vf4_walls
        {
            self.arena_vf = Some(v);
        }
        if matches!(self.fighters[seat], Fighter::Virtua(_)) {
            self.arena_vf = None;
        }
        self.reset_round();
    }
    pub fn seat(&self, title: Title) -> Option<usize> {
        self.fighters.iter().position(|f| f.title() == title)
    }
    pub fn beast(&self) -> Option<(usize, &br3::Fighter)> {
        self.fighters.iter().enumerate().find_map(|(i, f)| if let Fighter::BloodyRoar(b) = f { Some((i, &**b)) } else { None })
    }
    pub fn doa2_seat(&self) -> Option<usize> {
        self.seat(Title::Doa2)
    }
    pub fn vf(&self) -> Option<&Virtua> {
        self.arena_vf.as_deref().or_else(|| self.fighters.iter().find_map(|f| if let Fighter::Virtua(v) = f { Some(&**v) } else { None }))
    }
    pub fn vf_mut(&mut self) -> Option<&mut Virtua> {
        self.arena_vf.as_deref_mut().or_else(|| self.fighters.iter_mut().find_map(|f| if let Fighter::Virtua(v) = f { Some(&mut **v) } else { None }))
    }
    pub(super) fn shift(&mut self, seat: usize, delta: Vec3) {
        self.reactions[seat].shift(&mut self.fighters[seat], delta);
    }
    pub(super) fn refresh(&mut self) {
        self.state.views = [self.seen(0), self.seen(1)];
        self.pair_view();
    }
    pub(super) fn resolve(&mut self) {
        let mut hits = std::mem::take(&mut self.state.hits);
        for h in &mut hits {
            self.reactions[h.attacker].confirm(&mut self.fighters[h.attacker], h);
        }
        for h in &hits {
            if let Fighter::Tekken4(g) = &mut self.fighters[h.attacker] {
                g.crossover_hit(1, h);
            }
            self.receive(1 - h.attacker, h);
        }
        self.state.hits = hits;
        (0..2).for_each(|k| self.seize(k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::{ensure, Context as _, Result};
    use tekken_sim::crossover::{Attack, Level};

    #[test]
    #[ignore = "needs converted Tekken 4 and Tag in OPENKUMITE_ASSETS"]
    fn a_guarded_foreign_blow_fells_no_tekken_fighter() -> Result<()> {
        let root: std::path::PathBuf = std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?.into();
        for foe in ["t4:Paul:1", "t4:Jin:1", "ttt:jin"] {
            let args = ["--player", if foe.starts_with("t4") { "ttt:jin" } else { "t4:Jin:1" }, "--opponent", foe, "--stage", "t4:0", "--mute", "--no-intros"].map(String::from);
            let mut run = crate::Runtime::load(&root, &args, crate::Renderer { size: [320., 180.] }, &Default::default())?;
            let g = &mut run.game;
            while g.phase != super::super::Phase::Fight {
                g.step_pads(Default::default());
            }
            let start = g.checkpoint();
            for n in 0..240 {
                g.rewind(&start);
                let (level, damage) = ([Level::High, Level::Mid, Level::Low][n % 3], 50 + n as i32 / 6 * 75);
                let mut hit = super::super::fall::tossed(0, Vec3::ZERO, damage);
                hit.blocked = true;
                hit.attack = Attack { level, knockdown: n / 3 % 2 == 1, ..hit.attack };
                let source = g.views[0].clone();
                g.fighters[1].receive(&hit, &source);
                for t in 0..60 {
                    g.step_pads(Default::default());
                    ensure!(!g.views[1].down, "{foe} falls {t} frames after a guarded {level:?} of {damage}");
                }
            }
        }
        Ok(())
    }

    /// Their own games' computers play them: many moves each, and blows turned away on both sides.
    #[test]
    #[ignore = "needs converted Virtua Fighter 4 and Tekken 5 in OPENKUMITE_ASSETS"]
    fn computers_of_their_own_games_fight_well() -> Result<()> {
        let root: std::path::PathBuf = std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?.into();
        for pair in [["vf4:JAK:1", "t5:deviljin:1"], ["vf4:AKI:1", "t5:ninawilliams:1"], ["vf4:PAI:1", "t5:king:1"]] {
            let args = ["--player", pair[0], "--opponent", pair[1], "--stage", "t5:6", "--mute", "--no-intros"].map(String::from);
            let mut run = crate::Runtime::load(&root, &args, crate::Renderer { size: [320., 180.] }, &Default::default())?;
            let g = &mut run.game;
            g.training = Some(super::super::training::Training { dummy: super::super::training::Dummy::Player, ..Default::default() });
            let (mut moves, mut blocked, mut landed) = (<[std::collections::BTreeSet<String>; 2]>::default(), [0; 2], [0; 2]);
            for _ in 0..7200 {
                let fighting = g.phase == Phase::Fight;
                for (i, f) in g.fighters.iter_mut().enumerate() {
                    ensure!(!f.set_cpu(true, fighting), "{} has no computer of its own", pair[i]);
                }
                let free = [0, 1].map(|i| g.fighters[i].recovered() && g.reactions[i].holds(&g.fighters[i]) != Some(true) && !g.views[i].attacking && !g.views[i].down && !g.views[i].air);
                g.step_pads(Default::default());
                for i in 0..2 {
                    if g.views[i].attacking {
                        moves[i].insert(g.fighters[i].motion());
                    }
                }
                for c in g.hits.iter().filter(|c| free[1 - c.attacker]) {
                    [&mut landed, &mut blocked][usize::from(c.blocked)][1 - c.attacker] += 1;
                }
            }
            println!("{pair:?}: {:?} blows, met {landed:?}, blocked {blocked:?}", moves.each_ref().map(|m| m.len()));
            for i in 0..2 {
                ensure!(moves[i].len() >= 20 && blocked[i] * 5 >= landed[i], "{} is dull: {} blows, {} blocked of {}", pair[i], moves[i].len(), blocked[i], landed[i] + blocked[i]);
            }
        }
        Ok(())
    }
}
