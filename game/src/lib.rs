//! Cross-fight as a game pak: fighters of different games against each other. The rules are `crate::rules`;
//! the pak's `assets` hold what each game's converter made (`packs/<game>`).
#![cfg_attr(not(target_os = "wasi"), allow(dead_code))]
use doa2_pak::rules as doa2;
use tekken_pak::rules as tekken;
mod announcer;
mod beast_arena;
mod beast_fx;
mod beast_show;
mod blows;
mod br3;
mod budokai3;
mod bushidoblade2;
mod cage;
mod calls;
mod doa3;
mod ehrgeiz;
mod embu_show;
mod figure;
mod framing;
mod garouden;
mod hitboxes;
mod hud;
mod kofmi2;
mod lastbronx;
mod lips;
mod load;
mod mkd;
#[path = "../../mkd_catalog.rs"]
mod mkd_catalog;
mod mkd_sway;
mod native;
mod network;
mod party;
mod picker;
mod preview;
mod psx;
mod rivalschools;
pub mod rules;
mod selector;
mod sfex3;
mod shell;
mod soul;
mod sparks;
mod taofeng;
mod tekken5;
mod tobal2;
mod toshinden2;
mod training;
mod zerodivide;
use crate::rules::party::{Party, Rules, MAX};
use crate::rules::{
    action_pad,
    registry::{Choice, Lineup},
    Fighter, Title, Virtua,
};
use crate::rules::{flesh, size, Match, Phase as CrossPhase};
use anyhow::{bail, ensure, Context, Result};
use glam::Vec3;
use kumite_sdk::gpu::{self, Camera, Renderer, SkinVertex, SkinnedModel};
use std::time::Instant;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};
use tekken_pak::audio::Audio;
use tekken_pak::{effect_atlas, effect_quads, launch, menu::Roster, ribbon_quads, scene_lighting, scene_lights, skinned_character, stage_lights, stage_view, ttt, Scene, SceneSource};
use tekken_sim::input::Pad;
use vf4_pak::front as vf4front;
use vf4_pak::rules::fight::Buttons;

fn arg(args: &[String], n: &str) -> Option<String> {
    args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).cloned()
}
fn number(args: &[String], n: &str, default: u32) -> Result<u32> {
    arg(args, n).map(|s| s.parse().with_context(|| format!("{n}: expected a nonnegative integer"))).unwrap_or(Ok(default))
}
fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The Tekken 4 fighter (id, name) `name` names: his whole name, else its first or last word ("law": Marshall Law).
fn t4_named<'a>(fighters: &'a [(usize, String)], name: &str) -> Option<&'a (usize, String)> {
    let want = norm(name);
    let end = |f: &&(usize, String)| [f.1.split_whitespace().next(), f.1.split_whitespace().last()].into_iter().flatten().any(|w| norm(w) == want);
    fighters.iter().find(|f| norm(&f.1) == want).or_else(|| fighters.iter().find(end))
}

/// Ambient share for guest materials on VF4 stages and DOA2 parts on guest stages.
const AMBIENT_SHARE: f32 = 0.5;

/// The second seat's Dead or Alive 2 costume as drawn (doa2play's Bout parts): its chains, cloths and face.
struct Doa2Body {
    ch: Arc<ok_pak_assets::Character>,
    /// On one of its own game's stages, whose lights are its own.
    at_home: bool,
    bodies: Vec<(bool, SkinnedModel, Vec<u32>)>,
    faces: (doa2::face::Targets, Vec<usize>),
    cloths: (doa2::cloth::Cloths, Vec<usize>),
    chains: doa2::chains::Chains,
    chains_on: bool,
    sounds: Option<doa2_pak::bout::Sounds>,
}

/// A pose of the match as the fighter's own game would hold it: its hair, cloth and faces go on in their own units.
fn native(growth: Option<glam::Mat4>, world: Option<&[glam::Mat4]>) -> Option<Vec<glam::Mat4>> {
    let back = growth?.inverse();
    Some(world?.iter().map(|m| back * *m).collect())
}
/// His own pose at the match's size, where nothing else is shown in its place.
fn grown_pose(growth: Option<glam::Mat4>, world: Option<&[glam::Mat4]>, own: impl FnOnce() -> Vec<glam::Mat4>) -> Option<Vec<glam::Mat4>> {
    let grow = growth.filter(|_| world.is_none())?;
    Some(own().into_iter().map(|m| grow * m).collect())
}

impl Doa2Body {
    /// Paired poses replace the fighter's world bones. Hair, ribbons and cloth must
    /// be attached to those same bones during throws and their replay.
    fn bones(x: &doa2::action::crossover::Cross, pose: Option<&[glam::Mat4]>) -> [doa2::vmath::Mat; 23] {
        let mut bones = x.f.sides[0].sk.bones;
        if let Some(pose) = pose {
            for (bone, node) in bones.iter_mut().zip(pose) {
                *bone = doa2::vmath::Mat(node.to_cols_array_2d());
            }
        }
        bones
    }

    fn step(&mut self, x: &doa2::action::crossover::Cross, pose: Option<&[glam::Mat4]>, cut: bool) {
        let bones = Self::bones(x, pose);
        let inv = std::array::from_fn::<_, 15, _>(|i| bones[i].rigid_inverse());
        let reset = cut || !self.chains_on;
        if reset {
            self.chains.reset(&bones, &inv, x.ground());
        } else {
            self.chains.step(&bones, &inv, x.ground());
        }
        let body = doa2::cloth::Body { bones: &bones, inv: &inv, held: self.cloths.0.held(&bones) };
        self.cloths.0.frame(reset, &body, x.ground(), &x.f.sides[0]);
        self.chains_on = true;
    }

    /// The way side 0's hips face: across its thighs (`_L` the fighter's left; +x left, +z front at rest).
    fn facing(&self, x: &doa2::action::crossover::Cross) -> Option<Vec3> {
        let at = |name: &str| self.ch.nodes.iter().position(|n| n.name == name).and_then(|i| x.f.sides[0].sk.bones.get(i)).map(|m| Vec3::from_slice(&m.0[3][..3]));
        let left = (at("thigh_L")? - at("thigh_R")?).with_y(0.0);
        left.cross(Vec3::Y).try_normalize()
    }

    /// Its parts posed by side 0's bones (or the match's world pose for a paired action), face and cloths placed.
    fn draw(&self, r: &Renderer, x: &doa2::action::crossover::Cross, pose: Option<&[glam::Mat4]>, light: Option<&gpu::StageLight>, grow: glam::Mat4) -> Vec<&SkinnedModel> {
        let bones = Self::bones(x, pose);
        let inv = std::array::from_fn::<_, 15, _>(|i| bones[i].rigid_inverse());
        let mut nodes: Vec<_> =
            (0..self.ch.nodes.len()).map(|i| bones.get(i).map(|m| glam::Mat4::from_cols_array_2d(&m.0)).or_else(|| pose?.get(i).copied()).unwrap_or(glam::Mat4::IDENTITY)).collect();
        for (j, m) in self.chains.joints(&bones, &inv) {
            if let Some(n) = nodes.get_mut(j) {
                *n = glam::Mat4::from_cols_array_2d(&m.0);
            }
        }
        let skin = self.ch.skin_matrices(&nodes, glam::Mat4::IDENTITY);
        // the arena's key and first other light as the fighter's own lights 0 and 1 (the arena is not a DOA2 stage)
        let own = light.filter(|_| !self.at_home).map(|l| [(l.toward, l.key / AMBIENT_SHARE), l.more.map_or((l.toward, Vec3::ZERO), |m| (m[0].1, m[0].0 / AMBIENT_SHARE))]);
        let shown: Vec<_> = skin.iter().map(|m| grow * *m).collect();
        for (_, m, _) in &self.bodies {
            r.update_bones(m, &shown);
            r.set_model_two_lights(m, own);
        }
        let hands = x.f.hands[0].map(|h| h.shown());
        let placed = doa2_pak::front::cloth_places(&self.cloths.0, &self.ch, &skin);
        doa2_pak::front::face(r, &self.ch, &self.bodies, &self.faces, &x.f.faces[0], &hands, x.f.chests[0].out, (&placed, &self.cloths.1));
        // opaque parts first
        let mut parts: Vec<&(bool, SkinnedModel, Vec<u32>)> = self.bodies.iter().collect();
        parts.sort_by_key(|m| m.0);
        parts.into_iter().map(|m| &m.1).collect()
    }
}

use soulcalibur2_pak as sc2;
fn soul_light(cam: &mut Camera, stage: &sc2::view::Preview<Renderer>, tick: usize) {
    let mut scene = kumite_sdk::scene::Scene::new([0.; 3], [0.; 3], 1.);
    scene.clip = [0.1, 10000.];
    stage.lighting(&mut scene, tick);
    scene.light(cam);
}
enum Body {
    Soul(Box<sc2::view::Player<Renderer>>),
    Tobal(Box<SkinnedModel>),
    Mkd(Box<mkd::Body>),
    Bronx(Box<lastbronx::Body>),
    Native(Box<dyn native::Drawn>),
    Tekken(Box<SkinnedModel>),
    Virtua(Box<vf4front::SoloBody>),
    Doa(Box<Doa2Body>),
    Beast(Box<br3::Body>),
    Psx(Box<psx::Body>),
}

struct Runtime {
    net: Option<network::Network>,
    scene: Option<Scene>,
    soul_arena: Option<Box<sc2::view::Preview<Renderer>>>,
    /// ... and its ground, for the other games' shadows.
    soul_ground: Option<gpu::StaticMesh>,
    /// The Soulcalibur fighters' shadows in the other games' arenas.
    casters: [Option<soul::Caster>; MAX],
    beast_stage: Option<beast_arena::Arena>,
    /// The ring's walls hit since the last picture.
    slam: [bool; 4],
    tag_sound: Option<tekken::sound::SoundData>,
    blows: Vec<Option<blows::Own>>,
    sparks: Vec<Option<sparks::Own>>,
    /// Who was struck in the tick before.
    struck: [bool; MAX],
    /// Tekken 4's own hit sounds, for the blows neither fighter's game has one for.
    striker: Option<Box<tekken::t4::T4Fight>>,
    effect_sheets: HashMap<String, Option<Arc<gpu::Texture>>>,
    /// Tekken Tag's effects, and Tekken 3's beside them.
    effect_roots: [PathBuf; 2],
    game: Match,
    feet: crate::rules::FootPlacement,
    sway: [tekken::Cloth; MAX],
    /// ... and Tekken 4's hair and sashes in a pose of another game.
    hang: [Option<tekken::t4::Hang>; MAX],
    bodies: [Body; 2],
    party: Option<Box<Party>>,
    guests: Vec<(Body, String)>,
    doa_stage: Option<cage::Arena>,
    vf_stage: Option<vf4front::Arena>,

    renderer: Renderer,
    names: [String; 2],
    stage_name: String,
    ai: [bool; MAX],
    sparring: crate::rules::sparring::Sparring,
    scripts: [Vec<Pad>; MAX],
    input_frame: usize,
    replay_start: Option<u64>,
    audio: Option<Audio>,
    /// A Tekken 4 arena's song, which a K.O. ends and the next FIGHT! takes up again.
    t4_song: Option<tekken_pak::t4song::Song>,
    paused: bool,
    /// The menu over the match.
    menu: Option<crate::picker::Pause>,
    /// Music and sound: which are off.
    quiet: [bool; 2],
    hitboxes: hitboxes::Hitboxes,
    skip: bool,
    sound_state: tekken::sound::SoundState,
    /// Tekken 3's table of sounds, if its screen art is there.
    announcer: Option<tekken::sound::SoundData>,
    /// Who calls the rounds; none without Tekken 4: then the one of Tekken 3 or Tag does.
    caller: Option<announcer::Announcer>,
    vf_root: PathBuf,
    se: serde_json::Value,
    sound_ids: serde_json::Value,
    bars: hud::Bars,
    vfx: tekken::vfx::Vfx,
    effect_texture: Arc<gpu::Texture>,
    eye: Vec3,
    /// ... and what it looks at.
    target: Vec3,
    weather: Option<mkd::Weather>,
    rails: Option<lastbronx::Rails>,
    stage: Option<Box<dyn native::Stage>>,
    effect_frames: u64,
    grapple_camera_frames: [u64; 2],
    preparation_frames: u64,
    sound_count: u64,
    voice_count: [u64; MAX],
    lips: [lips::Lips; MAX],
}

/// What the bars show of the match.
fn board<'a>(game: &'a Match, party: Option<&'a Party>, names: &'a [String], guests: &'a [(Body, String)]) -> hud::Board<'a> {
    hud::Board { game, party, names: names.iter().chain(guests.iter().map(|g| &g.1)).map(String::as_str).collect() }
}

impl Runtime {
    fn restart(&mut self) {
        self.sway = Default::default();
        if let Some(p) = self.party.as_mut() {
            p.start_intros(&mut self.game)
        } else {
            self.game.rematch();
            self.game.start_intros()
        }
    }
    fn request_skip(&mut self) -> bool {
        let scene = !self.paused && matches!(self.game.phase, CrossPhase::Intro | CrossPhase::Replay | CrossPhase::Result);
        self.skip |= scene;
        scene
    }
    /// The match from its beginning.
    fn start_over(&mut self) {
        self.restart();
        if let Some(stage) = &mut self.doa_stage {
            stage.restart();
        }
        self.input_frame = 0;
    }
    fn set_levels(&self) {
        if let Some(a) = &self.audio {
            let [music, sfx] = self.quiet;
            kumite_sdk::levels(if music { 0. } else { a.music_volume }, if sfx { 0. } else { a.sfx_volume }, a.mono, load::PAUSED);
        }
    }
    fn pause(&mut self, paused: bool) {
        if self.net.is_some() {
            return;
        }
        self.skip = false;
        self.paused = paused;
        if let Some(a) = &mut self.audio {
            a.duck(paused);
        }
    }

    fn step_all(&mut self, mut pads: [Pad; MAX]) -> Result<bool> {
        if self.paused {
            return Ok(false);
        }
        let frame = self.input_frame;
        let active = self.game.phase == CrossPhase::Fight;

        let title = |i: usize| self.party.as_ref().map_or_else(|| self.game.fighters[i].title(), |p| p.fighter(&self.game, i).title());
        // two computers of one game draw the same lots: the later seat starts a little later, or they mirror each other for ever
        let late = |i: usize| active && self.game.phase_frame < 13 * i as u32 && (0..i).any(|j| self.ai[j] && title(j) == title(i));
        let auto: [bool; MAX] = std::array::from_fn(|i| self.ai[i] && self.scripts[i].get(frame).is_none() && !late(i));
        if self.party.is_none() {
            let assisted = std::array::from_fn(|i| self.game.fighters[i].set_cpu(auto[i], active));
            for (r, &cpu) in self.game.reactions.iter_mut().zip(&auto) {
                r.cpu = cpu;
            }
            let automated = self.sparring.pads(&self.game, assisted);
            for i in 0..2 {
                if self.ai[i] {
                    pads[i] = automated[i]
                }
            }
        }
        for (i, pad) in pads.iter_mut().enumerate() {
            if let Some(p) = self.scripts[i].get(frame).or_else(|| if self.ai[i] { None } else { self.scripts[i].last() }) {
                *pad = *p;
            }
        }
        if std::mem::take(&mut self.skip) {
            let seat = self.net.as_ref().map_or(0, network::Network::local);
            pads[seat].start = true;
        }
        let before: [Option<(String, f32)>; MAX] = std::array::from_fn(|i| {
            if i >= 2 + self.guests.len() {
                return None;
            }
            let Fighter::Virtua(v) = self.party.as_ref().map_or_else(|| &self.game.fighters[i], |p| p.fighter(&self.game, i)) else { return None };
            let m = &v.fight.f[0].mot;
            Some((m.name.clone(), m.f))
        });
        let phase = self.game.phase;

        let vf_was: [_; 2] = std::array::from_fn(|i| (self.game.fighters[i].title() == Title::Vf4).then(|| (self.game.views[i].air, self.game.views[i].down)));
        let gauge = std::array::from_fn(|i| {
            if i >= 2 + self.guests.len() {
                return None;
            }
            let Fighter::BloodyRoar(b) = self.party.as_ref().map_or_else(|| &self.game.fighters[i], |p| p.fighter(&self.game, i)) else { return None };
            Some((b.energy(), b.change_frame()))
        });
        if let Some(p) = &mut self.party {
            p.step(&mut self.game, pads, auto);
        } else if let Some(net) = &mut self.net {
            if !net.step(&mut self.game, [pads[0], pads[1]])? {
                return Ok(false);
            }
        } else {
            self.game.step_pads([pads[0], pads[1]]);
        }
        self.input_frame += usize::from(active);
        self.preparation_frames += u64::from(phase == CrossPhase::Ready);
        if phase != CrossPhase::Replay && self.game.phase == CrossPhase::Replay {
            self.replay_start = Some(self.game.frame);
        }
        if phase != self.game.phase && matches!(self.game.phase, CrossPhase::Ready | CrossPhase::Replay | CrossPhase::Result) {
            self.sway = Default::default();
        }
        self.feet.update_all(&self.game, self.party.as_deref(), self.scene.as_ref().map(|s| &s.ground).or(self.doa_stage.as_ref().map(|s| &s.surface)));
        for (i, body) in self.bodies.iter_mut().chain(self.guests.iter_mut().map(|g| &mut g.0)).enumerate() {
            let f = self.party.as_ref().map_or_else(|| &self.game.fighters[i], |p| p.fighter(&self.game, i));
            let pose = self.party.as_ref().and_then(|p| p.pose(&self.game, i)).or_else(|| self.feet.pose(&self.game, i));
            let own = native(self.game.growth(self.party.as_deref(), i), pose);
            let pose = own.as_deref().or(pose);
            let said = self.lips[i].step();
            match &mut *body {
                Body::Native(b) => b.speak(said),
                Body::Soul(b) => b.speak(said),
                _ => {}
            }
            match (body, f) {
                (Body::Doa(b), Fighter::Doa(d, _)) => b.step(d, pose, phase != self.game.phase && matches!(self.game.phase, CrossPhase::Ready | CrossPhase::Replay | CrossPhase::Result)),
                (Body::Virtua(b), Fighter::Virtua(v)) => b.step(&v.setup, &v.fight, pose),
                (_, Fighter::Tekken4(t)) => match pose {
                    Some(pose) => t.crossover_hang(&mut self.hang[i], &mut pose.to_vec(), true),
                    None => self.hang[i] = None,
                },
                _ => {}
            }
        }
        let landed = std::array::from_fn(|i| vf_was[i].is_some_and(|(air, down)| (air && !self.game.views[i].air) || (!down && self.game.views[i].down)));
        self.bars.step(&board(&self.game, self.party.as_deref(), &self.names, &self.guests));
        self.effects(landed);
        self.sounds(phase, before, gauge);
        let g = &self.game;
        let (winner, wins) = self.party.as_ref().map_or((g.winner, &g.wins[..]), |p| (p.winner, &p.wins[..]));
        let cue = song_cue(g.phase, winner.is_some() && g.clock > 0 && g.training.is_none(), wins.iter().sum());
        if let (Some(song), Some(audio)) = (&mut self.t4_song, &mut self.audio)
            && let Some(track) = song.step(cue)
        {
            audio.music(Some(&track));
        }
        if let (Some(stage), Some(v)) = (&mut self.vf_stage, self.game.vf()) {
            // A guest stage may have no VF4 fighter. Supply the real life
            // difference to its effects in VF4 units, independent of the host.
            use vf4_pak::rules::fight::{Phase, MAX_HP};
            let hp = self.game.views.each_ref().map(|v| (v.health.clamp(0, 10000) * MAX_HP + 9999) / 10000);
            let phase = match self.game.phase {
                CrossPhase::Intro | CrossPhase::Ready => Phase::Ready,
                CrossPhase::Fight => Phase::Fight,
                _ => Phase::Ko,
            };
            stage.step(&v.setup, &v.fight, hp, phase);
            let party = self.party.as_deref();
            stage.snow_contacts(
                (0..party.map_or(2, Party::count)).filter(|&i| party.is_none_or(|p| !p.out[i])).filter_map(|i| self.feet.ground_contacts(&self.game, party, i).map(|points| (i, points))),
            );
            for i in (0..party.map_or(2, Party::count)).filter(|&i| party.is_none_or(|p| !p.out[i])) {
                let v = party.map_or(&self.game.views[i.min(1)], |p| p.view(&self.game, i));
                stage.breathe(i, v.head.unwrap_or(v.position + Vec3::Y * 1.6) + v.forward * 0.12, v.health as f32 / 10000.);
            }
        } else if let Some(stage) = &mut self.doa_stage {
            stage.step(&self.game, &self.feet);
            if let Some(audio) = &mut self.audio {
                stage.heard.iter().for_each(|s| audio.sound(s));
            }
        } else if let (Some(stage), Some(ring)) = (&mut self.beast_stage, &self.game.ring) {
            for (k, at) in self.party.as_ref().map_or_else(|| self.game.walled(), |p| p.walled(&self.game)) {
                log::debug!("crossover P{} into the ring's wall", k + 1);
                self.slam[ring.nearest(at)] = true;
            }
            for pcm in stage.heard.drain(..) {
                if let Some(audio) = &mut self.audio {
                    audio.pcm(&pcm);
                    self.sound_count += 1;
                }
            }
        } else if let Some(scene) = &mut self.scene {
            if let Some(weather) = &mut self.weather {
                weather.step(self.eye, self.target);
            }
            scene.frame += 1;
            let positions = self.game.views.each_ref().map(|v| v.position);
            scene.step_actors(true, &positions, &[]);
        }
        Ok(true)
    }

    fn sounds(&mut self, phase: CrossPhase, before: [Option<(String, f32)>; MAX], gauge: [Option<(i32, Option<u32>)>; MAX]) {
        let Some(audio) = &mut self.audio else {
            return;
        };
        if let Some(c) = &mut audio.capture {
            c.step = self.game.frame.saturating_sub(1);
        }
        if self.game.phase == CrossPhase::Replay {
            return;
        }
        // Drain once per simulated frame. A held pose or a skipped PAL tick
        // must never retrigger the last cry or swing.
        for i in 0..2 + self.guests.len() {
            let actor = if let Some(p) = &mut self.party { p.fighter_mut(&mut self.game, i) } else { &mut self.game.fighters[i] };
            let model = if i < 2 { &self.bodies[i] } else { &self.guests[i - 2].0 };
            let (Fighter::BloodyRoar(b), Body::Beast(body)) = (actor, model) else { continue };
            let Some(sounds) = &body.sounds else { continue };
            for (voice, id) in b.take_move_sounds() {
                if phase != CrossPhase::Fight {
                    continue;
                }
                let pcm = if voice { sounds.voices.get(&id) } else { sounds.effects.get(id as usize) };
                if let Some(samples) = pcm.filter(|s| !s.is_empty()) {
                    audio.pcm(samples);
                    self.voice_count[i] += u64::from(voice);
                    self.sound_count += 1;
                }
            }
        }
        let g = &self.game;
        let actor = |i: usize| self.party.as_ref().map_or_else(|| &g.fighters[i], |p| p.fighter(g, i));
        let model = |i: usize| if i < 2 { &self.bodies[i] } else { &self.guests[i - 2].0 };
        let n = self.guests.len() + 2;
        for (seat, &last) in gauge.iter().enumerate().take(n) {
            let (Fighter::BloodyRoar(b), Body::Beast(body)) = (actor(seat), model(seat)) else { continue };
            if matches!(g.phase, CrossPhase::Intro | CrossPhase::Result)
                && let (Some(b), Some(sounds)) = (b.presenting().then_some(b), body.sounds.as_ref())
            {
                if let Some(line) = b.voice().and_then(|entry| sounds.voices.get(&entry)).filter(|line| !line.is_empty()) {
                    audio.pcm(line);
                    self.voice_count[seat] += 1;
                    self.sound_count += 1;
                }
                if b.change_frame() == Some(0) {
                    audio.pcm(&sounds.release);
                    self.sound_count += 1;
                }
            }
            if phase == CrossPhase::Fight
                && g.phase == CrossPhase::Fight
                && let (Some((previous, change)), Some(b), Some(sounds)) = (last, Some(b), body.sounds.as_ref())
            {
                use crate::rules::br3::{FULL, READY};
                if b.change_frame() == Some(0) && change != Some(0) {
                    audio.pcm(if b.changing() { &sounds.change } else { &sounds.revert });
                    self.sound_count += 1;
                }
                if [READY, FULL].iter().any(|&mark| previous < mark && b.energy() >= mark) {
                    audio.pcm(&sounds.ready);
                    self.sound_count += 1;
                }
            }
        }
        self.sound_count += native::heard(Title::Doa3, &g.heard);
        for &(seat, _) in &g.landings {
            if actor(seat).title() == Title::Mkd {
                self.sound_count += mkd::play(mk_deception_pak::sound::Cue::Slam.calls());
            }
        }
        let mut wanted: Vec<(String, i64, i64)> = vec![];
        let mut struck = [false; MAX];
        if g.phase != CrossPhase::Over {
            let events = Self::hit_events(g, self.party.as_deref());
            // (one fighter's own, in which it is fighter 0)
            let own_hits = |i: usize, other: usize| {
                let mine = events.iter().filter(|h| h.attacker == i || h.victim == i).cloned();
                mine.map(|mut h| {
                    (h.attacker, h.victim) = if h.attacker == i { (0, 1) } else { (other, 0) };
                    h
                })
                .collect::<Vec<_>>()
            };
            for i in 0..n {
                for clip in self.blows[i].as_mut().map_or_else(Vec::new, |b| b.moves(actor(i))) {
                    audio.pcm(&clip);
                    self.sound_count += 1;
                }
                match actor(i) {
                    Fighter::Tekken(Title::T3, t) => {
                        if let (Some(data), Some(b)) = (self.announcer.as_ref(), self.blows[i].as_mut()) {
                            // (out of range: nobody whose blow it could sound)
                            for sound in b.tekken(data, t, &own_hits(i, MAX)) {
                                audio.sound(&sound);
                                self.sound_count += 1;
                            }
                        }
                    }
                    Fighter::Tekken4(t) => {
                        for sound in &t.sounds {
                            audio.sound(sound);
                            self.voice_count[i] += u64::from(sound.voice == Some(41));
                            self.sound_count += 1;
                        }
                    }
                    Fighter::Tekken(Title::Ttt, t) => {
                        if let Some(data) = self.tag_sound.as_ref() {
                            for sound in data.crossover(t, &own_hits(i, 1), &mut self.sound_state) {
                                audio.sound(&sound);
                                self.sound_count += 1;
                            }
                        }
                    }
                    _ => {}
                }
            }
            // The Tekkens have sounded their own blows.
            // A mixed BR3 pair can resolve hits directly from GAME10 even
            // with no Tekken HUD or Tag sound pack installed.
            for (index, h) in events.iter().enumerate() {
                struck[h.victim] = true;
                // (these say so themselves)
                if matches!(actor(h.attacker), Fighter::Tekken(..) | Fighter::Mkd(_) | Fighter::Bronx(_) | Fighter::Native(_)) || (self.party.is_none() && actor(h.attacker).title() == Title::T4) {
                    continue;
                }
                let c = self.party.as_ref().map_or_else(|| &g.displayed_hits()[index], |p| &p.hits[index].2);
                if let Some(clip) = self.blows[h.attacker].as_mut().and_then(|b| b.blow(actor(h.attacker), c, g.frame)) {
                    audio.pcm(&clip);
                    self.sound_count += 1;
                    continue;
                }
                if let (Fighter::Doa(x, _), Body::Doa(body)) = (actor(h.attacker), model(h.attacker))
                    && let Some(s) = &body.sounds
                {
                    for sound in s.of(blows::doa2(c), [x.f.sides[0].chr; 2], x.f.e2e0) {
                        audio.sound(&sound);
                        self.sound_count += 1;
                    }
                    continue;
                }
                if let Fighter::Virtua(v) = actor(h.attacker)
                    && let Some(motion) = v.setup.info(0, &v.fight.f[0].mot.name)
                {
                    use vf4_pak::rules::sound::{contact_cues, Contact, ContactKind, Source};
                    let who = v.setup.fighters[0].char_id;
                    let crouch = self.party.as_ref().map_or(&g.views[h.victim.min(1)], |p| p.view(g, h.victim)).crouch;
                    let kind = if c.blocked { ContactKind::Guard { crouch } } else { ContactKind::Hit { counter: c.counter } };
                    let mut cues = contact_cues(&Contact { actor: 0, motion: String::new(), kind }, motion, [who; 2], &self.sound_ids);
                    // (its cry comes with the motion's own)
                    cues.retain(|c| matches!(c.source, Source::Shared | Source::Character(_)));
                    let ids = &self.sound_ids;
                    let own = || {
                        let file = ids["sound_file"][ids["characters"][who]["se_bank"].as_u64()? as usize][0].as_str()?;
                        Some(Path::new(file).file_stem()?.to_str()?.to_uppercase())
                    };
                    let before = wanted.len();
                    wanted.extend(cues.iter().filter_map(|c| {
                        let (set, seq) = vf_sound(ids, c.id)?;
                        Some((if c.source == Source::Shared { "SE_FD".into() } else { own()? }, set, seq))
                    }));
                    if wanted.len() > before {
                        continue;
                    }
                }
                let impact = Some(h.attacker).and_then(|i| {
                    let Body::Beast(body) = model(i) else { return None };
                    use tekken_sim::crossover::Level;
                    // BR3's motion opcode 0x17, ordinary and heavy hit classes.
                    let level = match c.attack.level {
                        Level::Low | Level::Ground => 0,
                        Level::High => 2,
                        _ => 1,
                    };
                    let effect = if h.blocked {
                        3
                    } else if h.counter || c.attack.knockdown {
                        11 + level
                    } else {
                        level
                    };
                    body.sounds.as_ref()?.effects.get(effect).filter(|pcm| !pcm.is_empty())
                });
                if let Some(samples) = impact {
                    audio.pcm(samples);
                    self.sound_count += 1;
                } else if let Some(t) = &mut self.striker {
                    t.sounds.clear();
                    t.se_id(strike_sound(c.attack.damage, c.attack.kick.unwrap_or(false), c.blocked));
                    for sound in &t.sounds {
                        audio.sound(sound);
                        self.sound_count += 1;
                    }
                } else if let Some(sound) = self.tag_sound.as_ref().or(self.announcer.as_ref()).and_then(|data| data.crossover_impact(h, c.attack.kick.unwrap_or(false), self.sound_state.arena)) {
                    audio.sound(&sound);
                    self.sound_count += 1;
                }
            }
        }
        // Tag has its own announcer table at the root of its pack.
        // Reuse it for calls only, never for a Tekken 3 music override.
        let calls = self.announcer.as_ref().or(self.tag_sound.as_ref()).filter(|_| self.caller.is_none());
        if let Some(sound) = self.caller.as_ref().and_then(|c| c.says(&board(g, self.party.as_deref(), &self.names, &self.guests), phase)) {
            audio.sound(&sound);
            self.sound_count += 1;
        }
        if phase != CrossPhase::Result
            && g.phase == CrossPhase::Result
            && self.party.is_none()
            && g.winner.is_none()
            && let Some(announcer) = calls
            && let Some(sound) = announcer.announce(tekken::bout::Announcement::Draw, [true; 2])
        {
            audio.sound(&sound);
            self.sound_count += 1;
        }

        if phase == CrossPhase::Ready
            && g.phase == CrossPhase::Fight
            && let Some(announcer) = calls
            && let Some(sound) = announcer.announce(tekken::bout::Announcement::Fight, [true; 2])
        {
            audio.sound(&sound);
            self.sound_count += 1;
        }
        if phase == CrossPhase::Fight && g.phase == CrossPhase::Ko && g.ring_out.is_some() {
            wanted.push(("SE_SYSTEM".into(), 1, 17));
        }
        if phase == CrossPhase::Fight
            && g.phase == CrossPhase::Ko
            && g.ring_out.is_none()
            && let Some(announcer) = calls
            && let Some(sound) = announcer.announce(if self.party.is_some() && g.clock > 0 { tekken::bout::Announcement::Ko } else { g.announcement() }, [true; 2])
        {
            audio.sound(&sound);
            self.sound_count += 1;
        }
        let focus = g.intro_focus().or_else(|| g.result_focus());
        for i in 0..n {
            if focus.is_some_and(|f| f != i) {
                continue;
            }
            if let Fighter::Mkd(guest) = actor(i)
                && self.party.as_ref().is_none_or(|p| !p.out[i])
            {
                self.voice_count[i] += guest.calls().iter().filter(|c| c.voice.is_some()).count() as u64;
                self.sound_count += mkd::play(guest.calls().iter().cloned());
                if phase != CrossPhase::Result && g.phase == CrossPhase::Result && self.party.as_ref().map_or(g.winner == Some(i), |p| p.winner == Some(p.rules.side(i))) {
                    self.sound_count += mkd::play(mk_deception_pak::sound::winner(guest.name()));
                }
            }
            if self.party.as_ref().is_none_or(|p| !p.out[i]) {
                self.sound_count += match actor(i) {
                    Fighter::Bronx(guest) => lastbronx::play(guest),
                    Fighter::Native(guest) => {
                        native::speech(&**guest, &mut self.lips[i]);
                        native::play(&**guest)
                    }
                    _ => 0,
                };
            }
            if let (Fighter::Soul(guest), Body::Soul(skin)) = (actor(i), model(i))
                && let Some(line) = skin.guest_voice(guest, g.phase)
            {
                audio.pcm(&line);
                self.lips[i].say(line.iter().copied(), 96000);
                self.voice_count[i] += 1;
                self.sound_count += 1;
            }
            let (Fighter::Doa(x, _), Body::Doa(body)) = (actor(i), model(i)) else { continue };
            let Some(s) = &body.sounds else { continue };
            // the sounds the DOA2 side's move scripts asked for this frame (0x29CA40, at most 4)
            let d = &x.f.sides[0];
            // (what its reaction to a blow lets hear besides its cry is the blow's, which sounded as the other game's)
            let heard = d.sc.sounds.iter().take(d.sc.sn as usize).filter(|&&id| !self.struck[i] || id >= 0x37);
            for sound in heard.flat_map(|&id| s.of(id, [d.chr; 2], x.f.e2e0)) {
                audio.sound(&sound);
                self.voice_count[i] += 1;
                self.sound_count += 1;
            }
        }
        for (seat, prev) in before.iter().enumerate().take(n) {
            let (Fighter::Virtua(v), Some(before)) = (actor(seat), prev) else { continue };
            let m = &v.fight.f[0].mot;
            let from = if m.name == before.0 { before.1 } else { -1.0 };
            if let Some(info) = v.setup.info(0, &m.name) {
                for e in info.timeline.iter().filter(|e| e.kind == "sound2" && e.frame as f32 > from && e.frame as f32 <= m.f) {
                    if let Some(voice) = vf4front::character_voice(&self.vf_root, &self.sound_ids, &self.se, v.setup.fighters[0].char_id, seat % 2, e.id) {
                        audio.sound(&voice);
                        self.voice_count[seat] += 1;
                        self.sound_count += 1;
                    }
                }
                for e in info.timeline.iter().filter(|e| e.kind == "sound" && e.id >= 0 && e.frame as f32 > from && e.frame as f32 <= m.f) {
                    wanted.extend(vf_sound(&self.sound_ids, e.id).map(|(set, seq)| ("SE_FD".into(), set, seq)));
                }
            }
        }
        self.struck = struck;
        for (bank, set, seq) in wanted {
            if let Some(path) = self.se["banks"][&bank]["sequences"][format!("{set}_{seq}")].as_str() {
                audio.sfx(&self.vf_root.join(path), 1.0, 1.0);
                self.sound_count += 1;
            }
        }
    }

    fn hit_events(g: &Match, party: Option<&Party>) -> Vec<tekken_sim::HitEvent> {
        let build = |attacker: usize, victim: usize, h: &tekken_sim::crossover::Contact| {
            let view = |i: usize| party.map_or_else(|| &g.views[i], |p| p.view(g, i));
            let delta = h.attack.volumes.iter().map(|s| s.to - s.from).max_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).unwrap_or(Vec3::ZERO);
            let strike = if delta.length_squared() > 0.000001 { delta } else { view(attacker).forward * 0.1 };
            tekken_sim::HitEvent {
                attacker,
                victim,
                anim: h.attack.name.clone(),
                zone: 0,
                damage: if h.counter { h.attack.native_damage * 120 / 100 } else { h.attack.native_damage },
                base_damage: h.attack.native_damage,
                mask: 0,
                blocked: h.blocked,
                counter: h.counter,
                clean: false,
                strike: strike * 1000.0,
                limb: h.attack.limb,
                ki: false,
                point: h.point * 1000.0,
                health: view(victim).health,
                finishing: view(victim).health <= 0,
                throw: false,
            }
        };
        if let Some(p) = party {
            p.hits.iter().map(|(a, b, h)| build(*a, *b, h)).collect()
        } else {
            g.displayed_hits().iter().map(|h| build(h.attacker, 1 - h.attacker, h)).collect()
        }
    }
    fn effects(&mut self, vf_landed: [bool; 2]) {
        let g = &self.game;
        self.hitboxes.step(g, self.party.as_deref(), &self.feet);
        let reset = (g.phase == CrossPhase::Ready && g.phase_frame <= 1) || (matches!(g.phase, CrossPhase::Intro | CrossPhase::Replay | CrossPhase::Result) && g.phase_frame == 0);
        if reset {
            self.vfx.clear();
            self.sparks.iter_mut().flatten().for_each(sparks::Own::clear);
        }
        // The KO replay displays two ticks per recorded sample. Keep the
        // burst on the in-between frame without spawning or advancing it twice.
        if g.phase == CrossPhase::Replay && g.phase_frame > 1 && g.phase_frame % 2 == 1 {
            return;
        }
        let mut events = Self::hit_events(g, self.party.as_deref());
        let mut mkd_active = false;
        let party = self.party.as_deref();
        let drawn = |i| g.drawn_pose(party, i, self.feet.shown(g, party, i));
        for (i, model) in self.bodies.iter_mut().chain(self.guests.iter_mut().map(|g| &mut g.0)).enumerate() {
            let fighter = |i| party.map_or_else(|| &g.fighters[i], |p| p.fighter(g, i));
            // (Virtua Fighter 4's disc has dust only, and Bloody Roar 3 shows no guarded blow: they keep the shared flash)
            let own = self.sparks[i].is_some() && !matches!(fighter(i), Fighter::Virtua(_) | Fighter::BloodyRoar(_));
            if let Some(sparks) = &mut self.sparks[i] {
                sparks.step(fighter(i), events.iter().filter(|h| h.attacker == i), matches!(g.phase, CrossPhase::Fight | CrossPhase::Ko), (self.eye, self.target));
                sparks.follow(fighter(i), || drawn(i));
            }
            // (they show their guarded blows and empty throws themselves; Tekken 3's red splash is everybody's)
            if own || matches!(fighter(i), Fighter::Bronx(_) | Fighter::Native(_) | Fighter::Mkd(_) | Fighter::Psx(_)) {
                events.retain(|hit| hit.attacker != i || !hit.blocked && hit.base_damage > 0);
            }
            if let (Body::Mkd(body), Fighter::Mkd(guest)) = (model, fighter(i)) {
                let foe = party.map_or(i ^ 1, |p| p.targets[i]);
                let (pose, rig) = (drawn(foe), fighter(foe).rig(0));
                let middle = party.map_or(&g.views[foe.min(1)], |p| p.view(g, foe)).position + Vec3::Y;
                let joint = |n| {
                    let slot = rig.as_ref().zip(crate::rules::mkd::joint(n)).and_then(|(r, j)| pose.get(r.slot(j)?));
                    glam::Mat4::from_translation(slot.map_or(middle, |m| m.w_axis.truncate()))
                };
                body.step(guest, drawn(i), &joint, (self.eye, self.target), reset);
                mkd_active |= body.active();
            }
        }
        let fighters: [Option<&Fighter>; MAX] = std::array::from_fn(|i| {
            if i >= self.guests.len() + 2 {
                return None;
            }
            Some(self.party.as_ref().map_or_else(|| &g.fighters[i], |p| p.fighter(g, i)))
        });
        let actors: Vec<_> = fighters
            .iter()
            .enumerate()
            .filter_map(|(i, f)| match f {
                Some(Fighter::Tekken(_, t)) if matches!(g.phase, CrossPhase::Fight | CrossPhase::Ko) => Some((&t.fight.fighters[0], i, self.party.as_ref().map_or(i ^ 1, |p| p.targets[i]))),
                _ => None,
            })
            .collect();
        let poses = fighters.map(|f| if let Some(Fighter::Tekken(_, t)) = f { Some(t.pose(0)) } else { None });
        let models = fighters.map(|f| if let Some(Fighter::Tekken(_, t)) = f { t.bodies[0].model_record } else { usize::MAX });
        self.vfx.step_actors(
            &events,
            &models,
            &actors,
            self.eye,
            &|i, n| poses.get(i)?.as_ref().and_then(|(pose, place)| pose.get(n).map(|p| place.transform_point3(p.w_axis.truncate()))),
            &|i, name| if let Fighter::Tekken(_, g) = (*fighters.get(i)?)? { g.bodies[0].character.nodes.iter().position(|n| n.name == name) } else { None },
            false,
        );
        // (a win pose has its beam too: Devil's)
        let tekken = || {
            fighters.iter().enumerate().filter_map(|(i, f)| match f {
                Some(Fighter::Tekken(_, t)) => Some((i, &**t, 0)),
                _ => None,
            })
        };
        self.vfx.beams(tekken());
        self.vfx.auras(tekken());
        self.vfx.crossover_objects(fighters.iter().flatten().filter_map(|f| match f {
            Fighter::Tekken(_, t) if matches!(g.phase, CrossPhase::Fight | CrossPhase::Ko | CrossPhase::Replay) => Some((&t.fight.objects, t.bodies[0].model_record)),
            _ => None,
        }));
        for &(_, at) in &g.landings {
            self.vfx.burst_at(3, at, None, false, 0.0);
        }
        // (its own dust, when the pack has it, is the game's: `sparks::Own::follow`)
        for i in (0..2).filter(|&i| vf_landed[i] && self.sparks[i].is_none()) {
            self.vfx.burst_at(3, g.views[i].position, None, false, 0.0);
        }
        if mkd_active || !self.vfx.sprites().is_empty() || g.beast().is_some_and(|(_, b)| b.change_frame().is_some() || !b.attack_effects().is_empty()) {
            self.effect_frames += 1;
        }
    }

    fn draw(&mut self, screen: &mut kumite_sdk::egui::Screen, size: [f32; 2]) -> Result<()> {
        self.renderer.size = size;
        if let Some(seat) = self.game.grappling().filter(|_| self.game.action_camera.is_some() && self.game.phase == CrossPhase::Fight) {
            self.grapple_camera_frames[seat] += 1;
        }
        let r = &mut self.renderer;
        let game = &self.game;
        let mut scene = self.scene.as_mut();
        if let (Some(stage), Some(scene)) = (&mut self.stage, scene.as_deref_mut()) {
            stage.floor(scene, game.pen.as_ref().map_or(0, |p| p.level()));
        }
        // (who falls ten metres off a ring drops out of the picture, which stays with the ring)
        let lowest = if self.soul_arena.is_some() || self.beast_stage.is_some() || game.ring_half_width.is_some() { game.spawn[0].y - 1.2 } else { f32::MIN };
        let pair = game.views.each_ref().map(|v| v.position.with_y(v.position.y.max(lowest)));
        let mid = (pair[0] + pair[1]) * 0.5;
        let distance = pair[0].distance(pair[1]);
        let target = mid + Vec3::Y * 0.9;
        let mut cam = if let Some(shot) = game.fight_camera {
            Camera::new(shot.eye, shot.target, shot.fov)
        } else {
            Camera::new(target + Vec3::Y * 0.65 + game.screen_right.cross(Vec3::Y) * (4.2 + (distance - 1.6).max(0.0) * 0.85).min(12.0), target, 40f32.to_radians())
        };
        if let Some(scene) = scene.as_deref_mut() {
            stage_view(&mut cam, scene, pair, false);
            // The mixed controller can circle into views outside T4's native camera
            // paths. Keep foreground architecture out of both fighters' sightlines;
            // the renderer retains the floor and scenery behind the fighters.
            // (from the knees up: an arena's raised floor between them and the camera stays)
            cam.cutaway = Some((pair.map(|p| p + Vec3::Y * 0.5), 0.35));
            cam.cutaway_all = true;
            scene_lighting(&mut cam, scene);
        } else if let (Some(stage), Some(v)) = (&self.vf_stage, game.vf()) {
            stage.camera(&mut cam, pair, v.setup.stage.floor_y);
        } else if let Some(stage) = &self.soul_arena {
            soul_light(&mut cam, stage, game.frame as usize);
            let (toward, alpha) = stage.shadow();
            let ground = pair.map(|p| p.with_y(game.ground_height(p, 0)));
            cam.shadow = Some(gpu::Shadow { toward, floor: ground[0].y.min(ground[1].y), colour: Vec3::ZERO, alpha: Some(alpha), around: Some(ground) });
        }
        if let Some(stage) = &self.beast_stage {
            stage.camera(&mut cam);
        }
        // (without a light Soulcalibur's bodies and Noob are black, and round bodies look cut from flat faces: as bright as
        // the others are where the arena has none)
        if cam.light.is_none() && self.bodies.iter().chain(self.guests.iter().map(|g| &g.0)).any(|b| matches!(b, Body::Soul(_) | Body::Native(_)) || matches!(b, Body::Mkd(b) if b.shines())) {
            let toward = cam.shadow.as_ref().map_or(gpu::DEFAULT_LIGHT, |s| s.toward);
            cam.light = Some(gpu::StageLight { ambient: Vec3::splat(0.6), key: Vec3::splat(0.5), toward, material: Vec3::ONE, fill: Vec3::ZERO, pulse: None, more: None });
        }
        if let Some(shot) = &game.action_camera {
            let shot = shot.blend_from(cam.eye, cam.target, cam.fov_y);
            cam.eye = shot.eye;
            cam.target = shot.target;
            cam.roll = shot.roll;
            cam.fov_y = shot.fov;
        }
        let intro = game.intro_focus();
        let celebrating = intro.or_else(|| game.result_focus());
        let party = self.party.as_deref();
        let seat = celebrating.unwrap_or(0);
        let (star, seen) = party.map_or_else(|| (&game.fighters[seat], &game.views[seat]), |p| (p.fighter(game, seat), p.view(game, seat)));
        let at = seen.position.with_y(seen.position.y.max(lowest));
        if let Some(view) = &game.result_camera {
            let (eye, forward, fov) = tekken::view_camera(view);
            cam.eye = eye;
            cam.target = eye + forward;
            cam.fov_y = fov;
        } else if let Some(winner) = celebrating {
            if let (Fighter::Doa(x, _), Body::Doa(body)) = (star, self.bodies.get(winner).unwrap_or_else(|| &self.guests[winner - 2].0)) {
                if intro.is_some() {
                    let at = at + Vec3::Y * 0.9;
                    let front = body.facing(x).unwrap_or(seen.forward);
                    cam.eye = at + front * 3.3 + Vec3::Y * 0.2 + front.cross(Vec3::Y) * 0.5;
                    cam.target = at;
                } else {
                    (cam.eye, cam.target, cam.fov_y) = x.camera();
                }
            } else if let Fighter::Mkd(g) = star {
                let shot = mkd::camera(g, at, seen.forward);
                (cam.eye, cam.target, cam.fov_y) = (shot.eye, shot.target, shot.fov_y);
            } else if let Fighter::Bronx(_) | Fighter::Native(_) = star {
                let own = if let (Fighter::Native(n), Some(seat)) = (star, intro) { n.shot(seat) } else { None };
                let shot = lastbronx::camera(at, seen.forward);
                (cam.eye, cam.target, cam.fov_y) = own.unwrap_or((shot.eye, shot.target, shot.fov_y));
            } else if let Fighter::Tekken4(t4) = star {
                let (eye, target, fov) = t4.crossover_shot_view().map_or_else(|| t4.crossover_camera(), |(e, t, f)| (e, t, Some(f)));
                cam.eye = eye;
                cam.target = target;
                if let Some(f) = fov {
                    cam.fov_y = f;
                }
            } else if matches!(star, Fighter::Tekken(..)) && intro.is_some() && game.floors.is_some() {
                // The Tag team shot looks back at the fighter. In the cage
                // orbit on the facing side and leave room for the landing.
                let u = (game.phase_frame as f32 / 90.).clamp(0., 1.);
                let t = u * u * (3. - 2. * u);
                let (x, z) = (1.18 - t).sin_cos();
                let base = game.solo_origin();
                cam.target = base + Vec3::Y * (0.96 + 0.56 * (1. - u * 3.).max(0.));
                cam.eye = cam.target + Vec3::new(x, 0., z) * (5.5 - 2.15 * t) + Vec3::Y * 0.18;
            } else if let Fighter::Tekken(_, t) = star {
                let (eye, forward, fov) = tekken::view_camera(&t.camera.view);
                cam.eye = eye;
                cam.target = eye + forward;
                cam.fov_y = fov;
            } else if let (Fighter::BloodyRoar(f), Body::Beast(body)) = (star, self.bodies.get(winner).unwrap_or_else(|| &self.guests[winner - 2].0)) {
                body.shots.frame(&mut cam, f, at, seen.forward, r.aspect());
            } else if let Fighter::Virtua(v) = star {
                let f = &v.fight.f[0];
                if let Some((eye, target, roll, fov)) = v.setup.info(0, &f.mot.name).and_then(|m| {
                    let cameras = &v.setup.cameras;
                    let args = (v.setup.fighters[0].char_id, m.id, (f.mot.f - 1.0).max(0.0), v.setup.model_transform(0, f), f.mot.mirror);
                    if intro.is_some() {
                        cameras.intro(args.0, 0, args.2, args.3, args.4, &v.setup.stage)
                    } else {
                        cameras.winner(args.0, args.1, args.2, args.3, args.4, &v.setup.stage)
                    }
                }) {
                    cam.eye = eye;
                    cam.target = target;
                    cam.roll = roll;
                    cam.fov_y = fov.to_radians();
                }
            }
        }
        if let Some(winner) = celebrating {
            // The source director assumes its own floor. Raised foreign arenas
            // must not put a Tekken winner shot below the platform.
            let floor = game.floors.as_ref().map_or(game.spawn[winner % 2].y, |f| f.ground().height(at.x, at.z));
            if cam.eye.y < floor + 0.25 {
                cam.eye.y = floor + 0.6;
                cam.target = at + Vec3::Y;
            }
        }
        let pitch = self.vfx.shake_pitch() as f32 * std::f32::consts::TAU / 4096.0;
        cam.target = cam.eye + glam::Quat::from_axis_angle(game.screen_right, pitch) * (cam.target - cam.eye);
        cam.hit_light = self.vfx.hit_light().map(|(c, k, p)| (c.map(|v| v * k), p));
        if game.filmed() {
            // (the shot is the arena's own game's)
        } else if let (Some(p), None) = (&self.party, intro) {
            party::camera(&mut cam, p, game, r.aspect());
        } else if celebrating.is_none() && game.result_camera.is_none() {
            let points = std::array::from_fn(|i| {
                // (a special move that sinks into the ground does not take the picture along)
                let lowest = if matches!(game.fighters[i], Fighter::Native(_)) { lowest.max(game.ground_height(pair[i], i)) } else { lowest };
                let mut joints = self.feet.joints(game, i).map(|p| p.with_y(p.y.max(lowest)));
                // Allow for hair, horns and ears above the head joint.
                joints[1].y += 0.12;
                let top = match &self.bodies[i] {
                    Body::Tobal(_) if game.pose_override[i].is_none() => match &game.fighters[i] {
                        Fighter::Tobal(g) => g.creature_extent().map(|(_, high)| pair[i].with_y(high.y)),
                        _ => None,
                    },
                    Body::Beast(b) if b.height > 0. && game.pose_override[i].is_none() => Some(pair[i] + Vec3::Y * b.height * game.reactions[i].grown().unwrap_or(1.)),
                    _ => None,
                };
                (joints, top)
            });
            if game.action_camera.is_some() {
                let floor = game.ground_height(mid, 0);
                framing::frame_action(&mut cam, r.aspect(), points.map(|p| p.0), floor);
            } else {
                framing::frame_bodies(&mut cam, r.aspect(), pair, points);
            }
        }
        for (i, body) in self.bodies.iter_mut().chain(self.guests.iter_mut().map(|v| &mut v.0)).enumerate() {
            if let Body::Soul(b) = body {
                let fighter = self.party.as_ref().map_or_else(|| &game.fighters[i], |p| p.fighter(game, i));
                if let Fighter::Soul(guest) = fighter {
                    let paired = self.party.as_ref().and_then(|p| p.pose(game, i)).or_else(|| (i < 2).then(|| self.feet.pose(game, i)).flatten());
                    let own = grown_pose(game.growth(self.party.as_deref(), i), paired, || guest.matrices());
                    let paired = own.as_deref().or(paired);
                    b.prepare_guest(r, guest, paired)?;
                    // (its own arenas' ground takes its shadow without one)
                    if self.soul_arena.is_none() {
                        soul::Caster::follow(&mut self.casters[i], r, b);
                    }
                }
            }
        }
        for (i, body) in self.bodies.iter_mut().chain(self.guests.iter_mut().map(|v| &mut v.0)).enumerate() {
            let party = self.party.as_deref();
            if let (Body::Mkd(b), Fighter::Mkd(guest)) = (body, party.map_or_else(|| &game.fighters[i], |p| p.fighter(game, i))) {
                let foe = party.map_or(i ^ 1, |p| p.targets[i]);
                let foe = party.map_or(&game.views[foe.min(1)], |p| p.view(game, foe)).position + Vec3::Y;
                b.prepare(r, guest, game.drawn_pose(party, i, self.feet.shown(game, party, i)), foe, (cam.eye, cam.target), cam.light.map_or(gpu::DEFAULT_LIGHT, |l| l.toward));
            }
        }
        let mut souls = Vec::new();
        let mut models = vec![];
        for (i, body) in self.bodies.iter().chain(self.guests.iter().map(|g| &g.0)).enumerate() {
            if self.party.as_ref().is_some_and(|p| p.out[i]) || game.unseen(i) {
                continue;
            }
            let f = self.party.as_ref().map_or_else(|| &game.fighters[i], |p| p.fighter(game, i));
            if celebrating.is_some_and(|seat| seat != i) && !game.result_paired() {
                continue;
            }
            let paired = self.party.as_ref().and_then(|p| p.pose(game, i)).or_else(|| self.feet.pose(game, i));
            let growth = game.growth(self.party.as_deref(), i);
            let grow = growth.unwrap_or(glam::Mat4::IDENTITY);
            let (world, own) = (paired, native(growth, paired));
            let paired = own.as_deref().or(paired);
            let at = self.party.as_ref().map_or_else(|| game.views[i].position, |p| p.view(game, i).position) + Vec3::Y;
            let search = self.vf_stage.as_ref().and_then(|s| s.searchlight(&cam, i, (at, 0)));
            let first = models.len();
            match (body, f) {
                (Body::Tekken(model), f) => {
                    let (mut pose, mut place, character) = figure::tekken_pose(f)?;
                    if let Some(world) = paired {
                        pose = world.to_vec();
                        place = glam::Mat4::IDENTITY;
                    }
                    if matches!(f, Fighter::Tekken(Title::Ttt, _)) && !character.cloth.is_empty() {
                        let pos = self.party.as_ref().map_or_else(|| game.views[i].position, |p| p.view(game, i).position);
                        // Tag solves the chain against y = 0. Only the simulation
                        // transform is floor-relative, including paired world poses.
                        let local = glam::Mat4::from_translation(Vec3::NEG_Y * game.ground_height(pos, i % 2)) * place;
                        let walls = game.walls.as_ref().map_or(&[][..], |w| &w.segments[..]);
                        self.sway[i].apply(character, game.frame, local, &mut pose, walls, Vec3::ZERO);
                    }
                    if let (Fighter::Tekken4(t), Some(_), hair @ Some(_)) = (f, paired, &mut self.hang[i]) {
                        t.crossover_hang(hair, &mut pose, false);
                    }
                    if let Fighter::Tekken4(t) = f {
                        figure::coat(r, model, t, self.hang[i].as_ref(), &character.skin_matrices(&pose, place));
                    }
                    let place = grow * place;
                    let skin = character.skin_matrices(&pose, place);
                    r.update_bones(model, &skin);
                    if self.party.is_none() && self.doa_stage.is_some() && game.beast().is_some() && intro.is_none() && game.pose_override[1 - i].is_none() {
                        if celebrating == Some(i) {
                            let points =
                                character.vertices.iter().map(|v| v.joints.iter().zip(v.weights).filter(|(_, w)| *w > 0.).map(|(&j, w)| skin[usize::from(j)].transform_point3(v.pos.into()) * w).sum());
                            framing::frame_fighter(&mut cam, points, true);
                        } else {
                            framing::frame_fighter(&mut cam, pose.iter().map(|m| place.transform_point3(m.w_axis.truncate())), false);
                        }
                    }
                    models.push(&**model);
                }
                _ => figure::show(r, body, f, world, growth, search.map(|l| l.0).or(cam.light).as_ref(), self.casters[i].as_ref(), &mut models, &mut souls)?,
            }
            if let Some((light, shadow)) = search {
                for model in &models[first..] {
                    if !matches!(body, Body::Doa(_)) {
                        r.set_model_light(model, Some(light));
                    }
                    r.set_model_shadow(model, Some(shadow));
                }
            } else if let Some(light) = self.stage.as_ref().and_then(|s| s.light()).filter(|_| !matches!(body, Body::Doa(_))) {
                for model in &models[first..] {
                    r.set_model_light(model, Some(light));
                }
            }
        }
        if let Some(arena) = &mut self.doa_stage {
            arena.camera(&mut cam, pair, celebrating.map_or(mid, |_| at) + Vec3::Y, game.floors.as_ref());
        } else if self.soul_arena.is_some() {
            // (some of its rings are cages)
            let focus = celebrating.map_or(mid, |_| at) + Vec3::Y;
            cage::within_walls(&mut cam, focus, |p| game.behind_ring_wall(focus, p).then_some(false));
            // (with a fighter at the wall there is no room before it: look through it, be it a rim to the knee)
            cam.cutaway = game.behind_ring_wall(focus, cam.eye).then(|| (pair.map(|p| p + Vec3::Y * 0.05), 0.35));
            cam.cutaway_all = false;
        } else if let Some(stage) = &self.stage {
            let focus = if self.party.is_some() { cam.target } else { celebrating.map_or(mid, |_| at) + Vec3::Y };
            let shot = (cam.eye, cam.target);
            stage.camera(&mut cam, focus);
            if game.filmed() {
                (cam.eye, cam.target) = shot;
            }
        }
        // (all this has moved the camera since the backdrop was placed around it)
        if let Some(scene) = scene.as_deref().filter(|s| s.camera_drum || s.strip.is_some() || s.wall_z.is_some()) {
            let mut last = Camera::new(cam.eye, cam.target, cam.fov_y);
            last.roll = cam.roll;
            stage_view(&mut last, scene, pair, true);
            (cam.sky, cam.floor_clip) = (last.sky, last.floor_clip);
        }
        let seats = self.party.as_ref().map_or(2, |p| p.count());
        let stood = (0..seats).filter(|&i| self.party.as_ref().is_none_or(|p| !p.out[i])).map(|i| self.party.as_ref().map_or_else(|| game.views[i].position, |p| p.view(game, i).position));
        if let Some(shadow) = cam.shadow.as_mut().filter(|s| s.alpha.is_some() && s.around.is_none()) {
            shadow.around = shadow_reach(stood);
        }
        (self.eye, self.target) = (cam.eye, cam.target);
        if let Some(stage) = &mut self.beast_stage {
            stage.update(r, &cam, game.frame, game.ring.as_ref(), std::mem::take(&mut self.slam));
        }
        let (mut alpha, mut add, mut soft, mut sheets) = (vec![], vec![], vec![], vec![]);
        if let (Some(weather), Some(scene)) = (&mut self.weather, scene.as_deref_mut())
            && weather.show(r, scene, cam.eye, cam.target, &mut sheets)
            && self.audio.is_some()
        {
            weather.thunder();
        }
        if let (Some(rails), Some(scene)) = (&self.rails, scene.as_deref_mut()) {
            rails.show(r, scene, cam.eye);
        }
        if let (Some(stage), Some(scene)) = (&mut self.stage, scene.as_deref_mut()) {
            let about = if self.party.is_some() { cam.target } else { celebrating.map_or(mid, |_| at) };
            let fighters: Vec<_> = self.party.as_ref().map_or_else(|| pair.to_vec(), |p| (0..p.count()).filter(|&i| !p.out[i]).map(|i| p.view(game, i).position).collect());
            let look = native::Look { eye: cam.eye, target: cam.target, about, fighters: &fighters, tick: game.frame as u32, broken: game.broken, blows: &game.blows, puffs: game.puffs() };
            stage.show(r, scene, &look);
            stage.sheets(&look, &mut sheets);
            // (some of their skies are kilometres away)
            cam.clip = Some((0.1, 20000.));
            // (`native::HOLES` count only where there is grass: a lawn that never moves)
            cam.grass = Some(gpu::Grass { first: [0.; 2], cell: [1.; 2], row: 2, rows: 2, size: 1., moves: [[0.; 4]; gpu::GRASS] });
        }
        if let Some(scene) = scene.as_deref_mut() {
            scene.eye = cam.eye;
            scene.view_proj = cam.projection(r.aspect()) * cam.view();
            scene.fighters = if let Some(p) = &self.party { (0..p.count()).map(|i| p.view(game, i).position + Vec3::Y).collect() } else { pair.map(|p| p + Vec3::Y).to_vec() };
            scene.update_ghosts(&pair);
            scene.place_people(r, Vec3::ZERO, None, None, &tekken_pak::floorcells::Crowd::new(&cam, None, r.aspect()));
            scene.animate(r);
        }
        if let Some(scene) = &scene {
            models.extend(scene.people.iter().filter(|p| p.walker.now().is_some() && !p.hidden.get()).filter_map(|p| p.body().map(|b| &b.2)));
        }
        let haze = self.stage.as_ref().and_then(|s| s.haze());
        screen.run(size, |ctx| {
            if let Some([r, g, b, a]) = haze {
                ctx.layer_painter(egui::LayerId::background()).rect_filled(ctx.viewport_rect(), 0., egui::Color32::from_rgba_unmultiplied(r, g, b, a));
            }
            self.bars.draw(ctx, &board(game, self.party.as_deref(), &self.names, &self.guests), self.menu.is_some());
            if self.party.is_none() {
                training::draw(ctx, game);
            }
            self.hitboxes.labels(ctx, game, self.party.as_deref());
            if let Some(net) = &self.net {
                network::draw(net, ctx);
            }
            if let Some(m) = &mut self.menu {
                m.draw(ctx, &self.names, game.training.as_ref().map(|t| t.dummy.name()), self.hitboxes.on, self.quiet);
            }
        });
        for (i, body) in self.bodies.iter().chain(self.guests.iter().map(|g| &g.0)).enumerate() {
            if let Body::Mkd(m) = body {
                m.sheets(&mut sheets);
            }
            let party = self.party.as_deref();
            if let Some(sparks) = &self.sparks[i] {
                sparks.draw(party.map_or_else(|| &game.fighters[i.min(1)], |p| p.fighter(game, i)), body, &cam, &mut sheets)?;
            }
            let shown = party.map_or(i > 1 || game.pose_override[i].is_none(), |p| !p.out[i] && p.pose(game, i).is_none()) && celebrating.is_none_or(|seat| seat == i);
            let there = celebrating.is_none_or(|seat| seat == i) && party.is_none_or(|p| !p.out[i]);
            match (body, self.party.as_ref().map_or_else(|| &game.fighters[i], |p| p.fighter(game, i))) {
                _ if !there => {}
                (Body::Bronx(b), Fighter::Bronx(guest)) => b.sheets(guest, cam.eye, cam.target, &mut sheets),
                (Body::Native(b), Fighter::Native(guest)) => b.sheets(&**guest, cam.eye, cam.target, &mut sheets),
                (Body::Psx(b), Fighter::Psx(guest)) if shown => b.effects.borrow_mut().draw(r, guest, &cam, &mut sheets),
                _ => {}
            }
        }
        let sprites = self.vfx.sprites();
        let atlas = sprites.iter().filter(|s| s.sheet == 0).copied().collect::<Vec<_>>();
        effect_quads(&atlas, 1.0, self.vfx.atlas(), &cam, &mut alpha, &mut add, &mut soft);
        ribbon_quads(self.vfx.ribbons.iter().filter(|b| b.sheet == 0), self.vfx.atlas(), &cam, &mut add);
        if let Some(data) = &self.vfx.data {
            let (effect_sheets, effect_roots) = (&mut self.effect_sheets, &self.effect_roots);
            for (i, (file, cols, rows)) in data.sheets.iter().enumerate() {
                let group = sprites.iter().filter(|s| s.sheet == i + 1).copied().collect::<Vec<_>>();
                let mut ribbons = self.vfx.ribbons.iter().filter(|b| b.sheet == i + 1).peekable();
                if group.is_empty() && ribbons.peek().is_none() {
                    continue;
                }
                let texture = effect_sheets.entry(file.clone()).or_insert_with(|| {
                    let files = effect_roots.each_ref().map(|root| root.join("pictures/effects").join(file));
                    files.iter().find(|f| kumite_fs::exists(f)).and_then(|f| effect_atlas(r, f, true))
                });
                if let Some(texture) = texture {
                    let (mut a, mut b, mut half) = (vec![], vec![], vec![]);
                    effect_quads(&group, 1.0, (*cols, *rows), &cam, &mut half, &mut b, &mut a);
                    ribbon_quads(ribbons, (*cols, *rows), &cam, &mut b);
                    a.extend(half);
                    sheets.push((texture.clone(), a, b, vec![]));
                }
            }
        }
        if self.party.is_none() {
            for (i, pair) in self.bodies.iter().zip(&game.fighters).enumerate() {
                if let (Body::Beast(body), Fighter::BloodyRoar(f)) = pair
                    && game.pose_override[i].is_none()
                    && (matches!(game.phase, CrossPhase::Fight | CrossPhase::Ko | CrossPhase::Replay) || game.result_focus() == Some(i))
                {
                    body.attacks.draw(r, f, game.views[i].position, &mut sheets);
                    body.change.draw(f, game.views[i].position, &mut cam, &mut sheets);
                }
            }
        }
        if let Some(p) = &self.party {
            for (i, body) in self.bodies.iter().chain(self.guests.iter().map(|g| &g.0)).enumerate() {
                if let (Body::Beast(b), Fighter::BloodyRoar(f)) = (body, p.fighter(game, i))
                    && !p.out[i]
                    && p.pose(game, i).is_none()
                {
                    b.attacks.draw(r, f, p.view(game, i).position, &mut sheets);
                    b.change.draw(f, p.view(game, i).position, &mut cam, &mut sheets)
                }
            }
        }
        if let Some(stage) = &self.beast_stage {
            // shortcut: a game that does not say where the head is has it at the height of a standing one
            let heads: Vec<_> = (0..self.party.as_ref().map_or(2, |p| p.count()))
                .map(|i| self.party.as_ref().map_or(&game.views[i.min(1)], |p| p.view(game, i)))
                .map(|v| (v.head.unwrap_or(v.position + Vec3::Y * 1.6) + v.forward * 0.12, v.forward))
                .collect();
            stage.sprites(&cam, &heads, &mut sheets);
        }
        let particles = gpu::Particles { texture: &self.effect_texture, alpha: &alpha, additive: &add, flat_alpha: &[], flat_add: &[], soft_alpha: &soft, soft_add: &[], sheets: &sheets, under: &[] };
        let (sky, mut statics) = if let Some(stage) = &self.soul_arena {
            (vec![], stage.meshes().into_iter().chain(&self.soul_ground).collect())
        } else if let Some(stage) = &self.beast_stage {
            (stage.sky(), stage.meshes())
        } else if let Some(stage) = &mut self.doa_stage {
            (vec![], stage.meshes(r, self.names.each_ref().map(String::as_str)))
        } else if let Some(stage) = &mut self.vf_stage {
            {
                let v = game.vf().context("VF4 arena missing")?;
                (vec![], stage.meshes(r, &v.setup, &v.fight, cam.eye))
            }
        } else {
            let scene = scene.as_ref().context("crossover stage missing")?;
            (scene.sky.iter().collect::<Vec<_>>(), scene.statics.iter().collect::<Vec<_>>())
        };
        statics.extend(souls);
        r.render_with(&cam, &sky, &statics, &models, Some(&particles), &self.hitboxes.lines(game, self.party.as_deref()), None)?;
        Ok(())
    }

    /// How the match stands, for the log.
    fn report(&self) -> serde_json::Value {
        let g = &self.game;
        let mut decisions = self.sparring.decisions();
        if let Some((i, b)) = g.beast() {
            decisions[i] = b.decisions();
        }
        let mut report = serde_json::json!({
            "rules":"crossover-v1",
            "games":g.fighters.each_ref().map(|f|f.title().kind()),
            "psx_scene_scale":g.fighters.each_ref().map(|f|matches!(f, Fighter::Psx(_)).then_some(crate::rules::psx::SCENE_SCALE)),
            "t4_body_scale":g.fighters.iter().find_map(|f|if let Fighter::Tekken4(t)=f{Some(t.crossover_scale())}else{None}),
            "cpu_decisions":decisions,"fighters":self.names,"stage":self.stage_name,
            "frame":g.frame,"phase":format!("{:?}",g.phase),"health":g.views.each_ref().map(|v|v.health),
            "wins":g.wins,"hits":g.hit_count,"attacks_observed":g.attacks_seen,
            "air_frames":g.air_frames,"down_frames":g.down_frames,"blocks":g.blocked_count,
            "walls":g.wall_contacts,"sounds":self.sound_count,"voice_events":&self.voice_count[..2+self.guests.len()],
            "ring_outs":g.ring_outs,"throws":g.throws,"effect_frames":self.effect_frames,
            "grapple_camera_frames":self.grapple_camera_frames,"preparation_frames":self.preparation_frames,
            "camera_eye":self.eye.to_array(),
            "positions":g.views.each_ref().map(|v|v.position.to_array()),
            "motions":g.fighters.each_ref().map(Fighter::motion)
        });
        self.hitboxes.report();
        if let Some(net) = &self.net {
            report["network"] = net.report(g);
        }
        if let Some(i) = g.doa2_seat() {
            report["doa2"] = serde_json::json!({"seat":i+1,"native_cpu":self.ai[i]});
        }
        if let Some(stage) = &self.doa_stage {
            report["doa2_stage"] = stage.report();
        }
        if let Some(frame) = self.replay_start {
            report["replay_start"] = serde_json::json!(frame);
        }
        if let Some((i, b)) = g.beast() {
            report["br3"] = serde_json::json!({
                "seat":i+1,"native_cpu": self.ai[i], "tick_rate": b.tick_rate(), "action":b.action(), "motion_frame": b.motion_frame(), "energy": b.energy(), "ready": b.can_transform(),
                "beast": b.beast(), "hyper": b.hyper(), "spent": b.spent()
            });
        }
        if let Some(p) = &self.party {
            report["rules"] = serde_json::json!(format!("{:?}", p.rules));
            report["wins"] = serde_json::json!(p.wins);
            report["winner"] = serde_json::json!(p.winner);
            report["players"] = serde_json::Value::Array(
                (0..p.count())
                    .map(|i| serde_json::json!({"game":p.fighter(g,i).title().kind(),"hp":p.health(g,i),"position":p.view(g,i).position.to_array(),"target":p.targets[i]+1,"out":p.out[i]}))
                    .collect(),
            );
        }
        report
    }
}

/// What a Tekken 4 arena's song hears of round `round` (from 1): a draw and a time up leave it alone.
fn song_cue(phase: CrossPhase, knocked_out: bool, round: u32) -> tekken_pak::t4song::Cue {
    use tekken_pak::t4song::Cue;
    match phase {
        CrossPhase::Ko if knocked_out => Cue::Over(round),
        CrossPhase::Fight => Cue::Fight,
        _ => Cue::None,
    }
}

#[test]
fn a_knockout_ends_the_song_and_the_next_fight_takes_it_up() {
    use tekken_pak::{rules::sound::Track, t4song::Song};
    let track = Track { looped: true, ..Track::plain(std::path::Path::new("/x/a.flac"), false) };
    let entry = serde_json::json!({"music": "a.flac", "seconds": 40.0, "parts": [0.0, 10.0, 20.0], "rounds": true, "ending": {"file": "ko.flac", "seconds": 9.0}});
    let mut song = Song::new(std::path::Path::new("/x"), &entry, &track).unwrap();
    let mut hear = |phase, ko| song.step(song_cue(phase, ko, 1)).map(|t| (t.file.file_name().unwrap().to_owned(), t.start));
    assert_eq!(hear(CrossPhase::Fight, false), None);
    assert_eq!(hear(CrossPhase::Ko, false), None, "a time up");
    assert_eq!(hear(CrossPhase::Ko, true), Some(("ko.flac".into(), 0.)));
    assert_eq!([CrossPhase::Ko, CrossPhase::Result, CrossPhase::Ready].map(|p| hear(p, true)), [None, None, None]);
    assert_eq!(hear(CrossPhase::Fight, true), Some(("a.flac".into(), 10.)));
}

/// Tekken 4's hit sound by what struck and how hard, as its own fight picks it.
fn strike_sound(damage: i32, kick: bool, blocked: bool) -> u16 {
    if blocked {
        return 0x16;
    }
    let band = [13, 23, 33].iter().filter(|&&d| damage * tekken_sim::t4::HEALTH / 10000 >= d).count();
    if kick {
        [0xF, 0x12, 0x11, 0x13][band]
    } else {
        [0xC, 0xD, 0xE, 0x10][band]
    }
}

/// The set and sequence of one of Virtua Fighter 4's sounds.
fn vf_sound(ids: &serde_json::Value, id: i32) -> Option<(i64, i64)> {
    let id = usize::try_from(id).ok()?;
    let entry = if id < 3201 { &ids["ids"][id] } else { &ids["added"][id - 3201] };
    let (set, seq) = (entry[0].as_i64()?, entry[1].as_i64()?);
    (0..0x7ffd).contains(&set).then_some((set, seq))
}

#[test]
fn a_harder_blow_sounds_harder() {
    let heard = [(500, false, false), (1500, false, false), (3000, false, false), (500, true, false), (3000, true, false), (3000, true, true)].map(|(d, k, b)| strike_sound(d, k, b));
    assert_eq!(heard, [0xC, 0xE, 0x10, 0xF, 0x13, 0x16]);
}

fn action_script(s: &str, game: Title) -> Result<Vec<Pad>> {
    let mut out = vec![];
    for token in s.split(',').filter(|s| !s.is_empty()) {
        let (keys, n) = token.split_once('*').unwrap_or((token, "1"));
        let n = n.parse::<usize>()?;
        ensure!(n <= 36000 && out.len() + n <= 216000, "fighter script too long");
        let mut p = Buttons::default();
        let mut beast = 0;
        for key in keys.split('+') {
            match key {
                "n" => {}
                "l" => p.left = true,
                "r" => p.right = true,
                "u" => p.up = true,
                "d" => p.down = true,
                "g" => p.g = true,
                "p" => p.p = true,
                "k" => p.k = true,
                "b" if matches!(game, Title::Br1 | Title::Br2 | Title::Ehrgeiz | Title::Budokai3 | Title::BushidoBlade2 | Title::Doa3 | Title::Tobal2) => beast = 8,
                "b" if game == Title::Br3 => beast = 6,
                _ => bail!("unknown fighter script input {key}"),
            }
        }
        let mut pad = action_pad(p);
        pad.buttons |= beast;
        out.extend(std::iter::repeat_n(pad, n));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    /// #594: a Tekken 4 fighter by his whole name, first or last word; the whole name first; none for another game's.
    #[test]
    fn action_scripts_keep_native_beast_bindings() {
        use super::{action_script, Title};
        for title in [Title::Br1, Title::Br2] {
            let pads = action_script("r+b*2,p+k", title).unwrap();
            assert!(pads[0].right);
            assert_eq!(pads.iter().map(|p| p.buttons).collect::<Vec<_>>(), [8, 8, 6]);
        }
        assert_eq!(action_script("b", Title::Br3).unwrap()[0].buttons, 6);
        assert!(action_script("b", Title::Vf4).is_err());
    }

    #[test]
    fn t4_fighters_by_name() {
        let fighters: Vec<(usize, String)> =
            ["Paul Phoenix", "Marshall Law", "Heihachi Mishima", "Kazuya Mishima", "Craig Marduk", "Combot"].iter().enumerate().map(|(i, n)| (i, n.to_string())).collect();
        let id = |name| super::t4_named(&fighters, name).map(|f| f.0);
        assert_eq!([id("law"), id("Marshall"), id("marshall law"), id("marduk"), id("craig"), id("combot"), id("mishima")], [Some(1), Some(1), Some(1), Some(4), Some(4), Some(5), Some(2)]);
        assert_eq!([id("akira"), id(""), id("ph")], [None, None, None]);
    }
}

/// What the picture of the shadows is laid around, so that nobody's is cut off: the engine reaches 2.9 m past it, and
/// 1.5 m of that are for a shadow.
fn shadow_reach(stood: impl Iterator<Item = Vec3>) -> Option<[Vec3; 2]> {
    let (low, high) = stood.map(|p| (p, p)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
    let half = (high - low) * 0.5;
    let past = half.with_y(0.).normalize_or_zero() * (half.with_y(0.).length() - 1.4).max(0.);
    let mid = (low + high) * 0.5;
    Some([mid - past, mid + past])
}

#[test]
fn a_shadow_far_from_the_camera_is_in_the_picture() {
    let near = shadow_reach([Vec3::X * -0.8, Vec3::X * 0.8].into_iter()).unwrap();
    assert_eq!(near[0], near[1], "close fighters keep the sharp picture");
    let all = [Vec3::new(-4., 0., 1.), Vec3::new(5., 0., 0.), Vec3::new(0., 0., -3.)];
    let [a, b] = shadow_reach(all.into_iter()).unwrap();
    let (mid, half) = ((a + b) * 0.5, 2.9 + (a - b).length() * 0.5);
    assert!(all.iter().all(|p| (*p - mid).abs().max_element() + 1.4 <= half));
    assert!(shadow_reach([].into_iter()).is_none());
}
