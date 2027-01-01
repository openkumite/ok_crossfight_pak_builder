//! Crossover singles. One clock and contact pass for Tekken, VF4, DOA2 and BR3.
//! VF4 stages retain their native walls and ring regardless of who occupies the second seat.
use anyhow::Result;
use doa2_pak::rules as doa2;
use glam::Vec3;
use ok_pak_assets::Assets;
use std::{path::Path, sync::Arc};
use tekken_pak::rules as tekken;
use tekken_pak::rules::Game;
use tekken_sim::{
    crossover::{Contact, View},
    input::Pad,
    Floor, Walls,
};
use vf4_pak::rules as vf4;
use vf4_pak::rules::fight::{Buttons, Fight, Setup};

pub mod br3;
mod camera;
pub mod embu;
mod terrain;
pub use terrain::FootPlacement;
pub mod psx;
pub use camera::ActionCamera;
mod grapple;
mod intro;
pub use mk_deception_pak::guest as mkd;
mod participants;
mod reaction;
pub mod size;
pub mod training;
pub use reaction::Reaction;
pub mod party;
pub mod registry;
mod rollback;
pub use rollback::Checkpoint;
mod result;
mod result_contact;
pub(crate) mod retarget;
pub mod sparring;

pub use ok_pak_common::versus::Phase;

mod arena;
mod fall;
pub(crate) mod flesh;
mod replay;
pub mod ring;
mod title;
pub use participants::{action_pad, actions, Fighter, Virtua};
use replay::{Presentation, ReplayFrame};
pub use title::Title;

pub struct Match {
    pub fighters: [Fighter; 2],
    /// Who of them is struck, and moves as Tekken 4 has it.
    pub reactions: [Reaction; 2],
    pub training: Option<training::Training>,
    // A VF arena needs its own fence state when neither player is from VF4.
    arena_vf: Option<Box<Virtua>>,
    state: RoundState,
}

impl std::ops::Deref for Match {
    type Target = RoundState;
    fn deref(&self) -> &RoundState {
        &self.state
    }
}
impl std::ops::DerefMut for Match {
    fn deref_mut(&mut self) -> &mut RoundState {
        &mut self.state
    }
}

/// Mutable match state. Fighter data and arena resources have separate
/// lifetimes and stay loaded while a peer rewinds and resimulates.
#[derive(Clone)]
pub struct RoundState {
    pub views: [View; 2],
    pub phase: Phase,
    pub frame: u64,
    pub phase_frame: u32,
    intro_seat: usize,
    intro_frames: u32,
    ready_frames: u32,
    pub clock: u32,
    pub round_frames: u32,
    pub rounds: u32,
    pub wins: [u32; 2],
    pub winner: Option<usize>,
    pub hits: Vec<Contact>,
    pair: Option<grapple::Pair>,
    pub throws: [u32; 2],
    // Presentation-only bone indices, separately cached for both forms.
    presentation_slots: [[retarget::PresentationSlots; participants::FORMS]; 2],
    pub pose_override: [Option<Vec<glam::Mat4>>; 2],
    pose_fade: Option<grapple::Fade>,
    pub hit_count: [u32; 2],
    pub blocked_count: [u32; 2],
    /// Actual active strikes, including whiffs; not the AI's requested inputs.
    pub attacks_seen: [std::collections::BTreeSet<String>; 2],
    pub wall_contacts: [u32; 2],
    pub floor: Option<Arc<Floor>>,
    pub walls: Option<Arc<Walls>>,
    /// Dead or Alive 2's stage: its walls, edges and floors, one under another.
    pub floors: Option<doa2::action::floors::Floors>,
    after_floors: Option<doa2::action::floors::Floors>,
    /// The pen a round starts in, once the fight has fallen out of it.
    top: Option<Arc<dyn crate::native::Pen>>,
    fall: Option<fall::Fall>,
    /// Which of the arena's things are no more, a bit for each; which were hit how many frames ago; and the files heard of
    /// them this frame, with how loud.
    pub broken: u64,
    pub blows: Vec<(usize, u32)>,
    pub heard: Vec<(String, f32)>,
    unseen: u8,
    /// Who came down where this frame.
    pub landings: Vec<(usize, Vec3)>,
    pub sc2_ground: Option<Arc<soulcalibur2_pak::rules::arena::Arena>>,
    pub ring_half_width: Option<f32>,
    pub enclosed_radius: Option<f32>,
    pub pen: Option<Arc<dyn super::native::Pen>>,
    /// Bloody Roar's walls.
    pub ring: Option<ring::Ring>,
    pub vf4_walls: bool,
    enclosed: bool,
    /// Loser of a ring-out, independent of remaining health.
    pub ring_out: Option<usize>,
    pub ring_outs: [u32; 2],
    fence_break_window: [u32; 2],
    fence_rebound: [bool; 2],
    after_fences: Option<[bool; 24]>,
    /// Per seat: how far below the ring floor its body has dropped off the ring, and its fall speed.
    out_drop: [f32; 2],
    out_speed: [f32; 2],
    pub spawn: [Vec3; 2],
    pub screen_right: Vec3,
    replay: std::collections::VecDeque<Arc<ReplayFrame>>,
    replay_start: usize,
    ko_move_frames: u32,
    after_replay: Option<[Presentation; 2]>,
    result_frames: u32,
    result_pair: Option<(ok_pak_common::rig::Rig, ok_pak_common::rig::Rig)>,
    result_contact: Option<result_contact::ContactPose>,
    timeout_loser_frames: u32,
    loser_data: Option<Arc<tekken_sim::camera::CameraData>>,
    loser_camera: Option<tekken_sim::camera::EndCam>,
    pub result_camera: Option<tekken_sim::camera::View>,
    director: Option<vf4::camera::Camera>,
    pub fight_camera: Option<ActionCamera>,
    pub action_camera: Option<ActionCamera>,
    pub air_frames: [u64; 2],
    pub down_frames: [u64; 2],
}

impl Match {
    pub fn load(ttt: &Assets, model: usize, vf4: &Path, fighter: &str) -> Result<Self> {
        Self::load_stage(ttt, model, vf4, fighter, "ARE", false)
    }

    /// VF4 stages share their floor edges, finite-height walls and fence state.
    pub fn load_vf4_stage(ttt: &Assets, model: usize, vf4: &Path, fighter: &str, stage: &str) -> Result<Self> {
        Self::load_stage(ttt, model, vf4, fighter, stage, true)
    }

    fn load_stage(ttt: &Assets, model: usize, vf4: &Path, fighter: &str, stage: &str, vf4_walls: bool) -> Result<Self> {
        let fighters = [Fighter::tekken(Title::Ttt, ttt, model)?, Fighter::Virtua(Box::new(Virtua::load(vf4, fighter, vf4_walls.then_some(stage))?))];
        Ok(Self::new(fighters, None, vf4_walls))
    }

    pub fn new(fighters: [Fighter; 2], arena_vf: Option<Box<Virtua>>, vf4_walls: bool) -> Self {
        let vf = arena_vf.as_deref().or_else(|| fighters.iter().find_map(|f| if let Fighter::Virtua(v) = f { Some(&**v) } else { None }));
        let vf4_walls = vf4_walls && vf.is_some();
        let floor = if vf4_walls { vf.map_or(0., |v| v.setup.stage.floor_y) } else { 0. };
        let enclosed = vf4_walls && vf.is_some_and(|v| v.enclosed);
        let mut m = Self {
            fighters,
            reactions: Default::default(),
            training: None,
            arena_vf,
            state: RoundState {
                views: Default::default(),
                phase: Phase::Ready,
                frame: 0,
                phase_frame: 0,
                intro_seat: 0,
                intro_frames: 0,
                ready_frames: 100,
                clock: 3600,
                round_frames: 3600,
                rounds: 2,
                wins: [0; 2],
                winner: None,
                hits: vec![],
                pair: None,
                throws: [0; 2],
                presentation_slots: Default::default(),
                pose_override: [None, None],
                pose_fade: None,
                hit_count: [0; 2],
                blocked_count: [0; 2],
                attacks_seen: Default::default(),
                wall_contacts: [0; 2],
                floor: None,
                walls: None,
                floors: None,
                after_floors: None,
                top: None,
                fall: None,
                broken: 0,
                blows: vec![],
                heard: vec![],
                unseen: 0,
                landings: vec![],
                sc2_ground: None,
                ring_half_width: None,
                enclosed_radius: None,
                pen: None,
                ring: None,
                vf4_walls,
                enclosed,
                ring_out: None,
                ring_outs: [0; 2],
                fence_break_window: [0; 2],
                fence_rebound: [false; 2],
                after_fences: None,
                out_drop: [0.0; 2],
                out_speed: [0.0; 2],
                screen_right: Vec3::X,
                replay: Default::default(),
                replay_start: 0,
                ko_move_frames: 0,
                after_replay: None,

                result_frames: 180,
                result_pair: None,
                result_contact: None,
                timeout_loser_frames: 0,
                loser_camera: None,
                loser_data: None,
                result_camera: None,
                director: None,
                fight_camera: None,
                action_camera: None,
                air_frames: [0; 2],
                down_frames: [0; 2],
                spawn: [Vec3::new(-1.0, floor, 0.0), Vec3::new(1.0, floor, 0.0)],
            },
        };
        m.reset_round();
        m
    }

    fn reset_arena(&mut self) {
        self.state.result_pair = None;
        self.state.result_contact = None;
        self.state.replay.clear();
        self.state.timeout_loser_frames = 0;
        self.state.loser_camera = None;
        self.state.result_camera = None;
        self.state.director = None;
        self.state.fight_camera = None;
        self.state.action_camera = None;
        self.state.after_replay = None;

        self.state.pair = None;
        self.state.pose_override = [None, None];
        self.state.pose_fade = None;

        self.state.phase = Phase::Ready;
        self.state.phase_frame = 0;
        self.state.clock = self.state.round_frames;
        self.state.winner = None;
        self.state.ring_out = None;
        self.state.pair = None;
        self.state.pose_override = [None, None];
        self.state.pose_fade = None;
        self.state.fence_break_window = [0; 2];
        self.state.fence_rebound = [false; 2];
        self.state.after_fences = None;
        self.state.after_floors = None;
        (self.state.fall, self.state.unseen) = (None, 0);
        (self.state.broken, self.state.blows) = (0, vec![]);
        if let Some(f) = &mut self.state.floors {
            f.reset();
        }
        if let Some(top) = self.state.top.take() {
            self.state.pen = Some(top);
        }
        if let Some(r) = &mut self.state.ring {
            r.reset();
        }
        self.state.out_drop = [0.0; 2];
        self.state.out_speed = [0.0; 2];
        self.state.screen_right = (self.state.spawn[1] - self.state.spawn[0]).with_y(0.).normalize_or(Vec3::X);
        if let Some(v) = &mut self.arena_vf {
            v.fight = Fight::new(&v.setup);
        }
    }
    pub fn reset_round(&mut self) {
        self.reset_arena();
        self.reactions.iter_mut().for_each(Reaction::end);
        self.raise_walls(None);
        for (i, f) in self.fighters.iter_mut().enumerate() {
            f.reset(self.state.spawn[i], self.state.spawn[1 - i], self.state.wins == [0, 0]);
            self.reactions[i].fence(f);
        }
        self.refresh();
    }

    pub fn rematch(&mut self) {
        self.state.wins = [0; 2];
        self.reset_round();
    }

    /// The same result call policy used by Tekken 3's round machine.
    pub fn announcement(&self) -> tekken::bout::Announcement {
        use tekken_pak::rules::bout::Announcement as A;
        match self.state.winner {
            _ if self.state.clock == 0 => A::TimeUp,
            None => A::DoubleKo,
            Some(w) if self.state.views[w].health == 10000 => A::Perfect,
            Some(w) if self.state.views[w].health < 500 => A::Great,
            Some(_) => A::Ko,
        }
    }

    pub fn step(&mut self, pads: (Pad, Buttons)) {
        self.step_pads([pads.0, action_pad(pads.1)]);
    }
    fn impact_sounds(&mut self) {
        for (i, f) in self.fighters.iter_mut().enumerate() {
            if let Fighter::Tekken4(t) = f {
                for hit in &self.state.hits {
                    t.crossover_impacts_for(i, std::slice::from_ref(hit));
                    // (a blow sounds as in the game of the one who strikes: of one that is taken only the cry stays)
                    if hit.attacker != i {
                        t.sounds.pop();
                    }
                }
            }
        }
    }
    pub fn step_pads(&mut self, pads: [Pad; 2]) {
        self.state.frame += 1;
        self.state.phase_frame += 1;
        self.state.hits.clear();
        self.settle();
        // START is a one-frame edge carried by the existing rollback input.
        // Ignore it during preparation, gameplay, knockouts and match over.
        let skip = pads.iter().any(|p| p.start);
        if self.state.phase == Phase::Intro {
            if skip || self.step_intro(self.state.intro_seat) {
                self.finish_intro();
            }
            return;
        }
        if self.state.phase == Phase::Ready {
            self.step_preparation();
            self.step_fight_camera();
            return;
        }
        if self.state.phase == Phase::Over {
            return;
        }
        if self.state.phase == Phase::Replay {
            let index = self.replay_index();
            if skip || index + 1 >= self.state.replay.len() {
                self.begin_result();
                return;
            }
            self.display_frame(index);
            return;
        }
        if self.state.phase == Phase::Result {
            self.step_result(skip);
            return;
        }
        let active = self.state.phase == Phase::Fight;
        if let Some(t) = &self.training {
            // (a dummy gets up by itself)
            self.reactions[1].cpu = t.dummy != training::Dummy::Player;
        }
        let pads = if active && self.state.fall.is_none() { self.training_pads(pads) } else { [Pad::default(); 2] };
        let before = self.state.views.each_ref().map(|v| v.position);
        let paired = if self.state.pair.is_some() {
            self.step_grapple(pads);
            true
        } else {
            self.step_controllers(pads)
        };
        // A VF4 stage may resample the poses several times while resolving
        // walls. Keep the last completed frame for the relative sweep.
        let previous = self.fighters.each_ref().map(Fighter::tekken_buttons);
        let previous: [Vec<_>; 2] = std::array::from_fn(|i| if active && !paired && previous[i] { std::mem::take(&mut self.state.views[i].hurt) } else { Vec::new() });
        self.constrain(before);
        self.stage_boundaries(before);
        self.step_ringout_drop();
        self.step_fall(None);
        let axis = (self.root(1) - self.root(0)).with_y(0.0).normalize_or(self.state.screen_right);
        // Crossing fighters exchange screen sides; the normal camera must
        // not orbit 180 degrees just to keep the same seat on the left.
        let axis = if axis.dot(self.state.screen_right) < 0.0 { -axis } else { axis };
        let axis = self.state.pen.as_ref().and_then(|p| p.view(axis)).unwrap_or(axis);
        // The two roots can coincide during a linked attack. Tiny differences
        // between them are not camera directions.
        let linked = self.state.pair.is_some();
        if !linked {
            self.state.screen_right = self.state.screen_right.lerp(axis, 0.06).normalize_or(axis);
        }
        self.refresh();
        for i in 0..2 {
            self.state.air_frames[i] += u64::from(self.state.views[i].air);
            self.state.down_frames[i] += u64::from(self.state.views[i].down);
        }
        if active && self.state.phase == Phase::Fight {
            self.state.fence_break_window = self.state.fence_break_window.map(|v| v.saturating_sub(1));
            for (seen, view) in self.state.attacks_seen.iter_mut().zip(&self.state.views) {
                if let Some(a) = &view.attack {
                    seen.insert(a.name.clone());
                }
            }
            if !paired && self.state.fall.is_none() {
                for (view, old) in self.state.views.iter_mut().zip(previous) {
                    view.sweep_from(&old);
                }
                self.training_guard();
                self.state.hits = reaction::contacts(self.state.views.each_ref(), self.fighters.each_ref(), self.reactions.each_ref());
                if let Some(i) = self.seat(Title::Ttt)
                    && self.seat(Title::Br3).is_some()
                    && self.state.pose_fade.is_none()
                    && self.state.hits.iter().any(|h| h.attacker != i)
                {
                    self.state.pose_fade = Some(grapple::Fade { seat: i, frame: 0, pose: self.own_world_pose(i) });
                }
                self.resolve();
                for h in &self.state.hits {
                    if !h.blocked
                        && let Fighter::Virtua(v) = &self.fighters[h.attacker]
                    {
                        let breaks = v.setup.info(0, &h.attack.name).and_then(|m| m.attack).is_some_and(|a| a.flags & 0x2000_0000 != 0);
                        self.state.fence_break_window[1 - h.attacker] = if h.attack.knockdown && breaks { 20 } else { 0 };
                    }
                    if h.blocked {
                        self.state.blocked_count[h.attacker] += 1;
                    } else {
                        self.state.hit_count[h.attacker] += 1;
                    }
                    log::info!("crossover frame {} P{} {} {} {}", self.state.frame, h.attacker + 1, h.attack.name, if h.blocked { "blocked" } else { "hit" }, h.attack.damage);
                }
                self.impact_sounds();
                if !self.state.hits.is_empty() {
                    self.constrain(before);
                    self.refresh();
                }
                self.try_grab();
            }
            self.training_step();
            self.state.clock = self.state.clock.saturating_sub(u32::from(self.training.is_none() && self.state.fall.is_none()));
            if self.state.clock == 0 || self.state.views.iter().any(|v| v.health <= 0) {
                self.state.winner = match self.state.views[0].health.cmp(&self.state.views[1].health) {
                    std::cmp::Ordering::Greater => Some(0),
                    std::cmp::Ordering::Less => Some(1),
                    _ => None,
                };
                if let Some(w) = self.state.winner {
                    self.state.wins[w] += 1;
                }
                self.state.ko_move_frames = self.state.winner.map_or(0, |w| match &self.fighters[w] {
                    Fighter::Tekken(_, g) => g.fight.fighters[0].frame,
                    Fighter::Virtua(v) => v.fight.f[0].mot.f as u32,
                    Fighter::Psx(b) => b.frame(),
                    Fighter::BloodyRoar(b) => b.frame(),
                    _ => 0,
                });
                self.state.phase = Phase::Ko;
                self.state.phase_frame = 0;
                log::info!("crossover round ends: winner {:?}, score {:?}, health {:?}", self.state.winner, self.state.wins, self.state.views.each_ref().map(|v| v.health));
            }
        }
        for f in &mut self.fighters {
            if let Fighter::Tekken4(t) = f {
                t.crossover_visual_step();
            }
        }
        self.grapple_pose();
        self.reaction_pose();
        self.step_fight_camera();
        self.step_grapple_camera();
        self.record();
        // (only a ring-out ends anything in training)
        if self.training.is_some() && self.state.phase == Phase::Ko && self.state.phase_frame >= 90 {
            self.training_reset();
            return;
        }
        // Tekken 3: 90 live KO frames, a half-speed replay, then the winner pose.
        // A knockout can land early in a Beast Drive. Finish both roles
        // before starting the replay and choosing the victory form.
        if self.state.phase == Phase::Ko && self.state.phase_frame >= 90 && !linked && self.state.fall.is_none() {
            if self.state.clock == 0 || self.state.replay.len() < 2 {
                self.begin_result();
            } else {
                self.state.after_replay = Some(self.fighters.each_ref().map(Presentation::capture));
                self.state.after_fences = self.fences();
                self.state.after_floors = self.state.floors.clone();
                let frames = (self.state.ko_move_frames + 30 + self.state.phase_frame).max(150) as usize;
                self.state.replay_start = self.state.replay.len().saturating_sub(frames);
                self.state.phase = Phase::Replay;
                self.state.phase_frame = 0;
            }
        }
    }
}
