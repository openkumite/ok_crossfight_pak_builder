//! Dead or Alive 2's stages: its own scenery, stage tasks, floors and light, for fighters of any game.
use super::{Camera, Match, Renderer, Vec3};
use anyhow::{Context, Result};
use doa2_pak::arena;
use doa2_pak::bout::{Sounds, Voices};
use doa2_pak::rules as doa2;
use doa2_pak::rules::{action::floors::Floors, commands::Fight, ground::Ground, light, stage, vmath};
use kumite_sdk::gpu::{Shadow, StaticMesh};
use ok_pak_assets::sound::Sound;
use std::{collections::VecDeque, path::Path, sync::Arc};

/// The stages a pack has for a match: those its own versus select offers, and the rig by night.
pub(super) fn offered(root: &Path) -> Vec<u8> {
    let index = kumite_fs::read(&root.join("stage_data/index.json")).ok().and_then(|data| serde_json::from_slice::<serde_json::Value>(&data).ok()).unwrap_or_default();
    let has = |n: u8| {
        let st = &index[format!("stage{n:02}")];
        (st["vs"] == true || n == 44)
            && kumite_fs::exists(&root.join(format!("models/stage/stage{n:02}.glb")))
            // Early conversions can include the mesh without the storm tables.
            && (!matches!(n, 38 | 44) || stage::StormTables::from_json(&st["storm"]).is_some())
    };
    (0..=44).filter(|&n| has(n)).collect()
}

/// shortcut: the pack names no stage; its number, until each has been looked at.
pub(super) fn name(n: u8) -> String {
    match n {
        0 => "SNOWFIELD".into(),
        2 => "STEEL RING".into(),
        5 => "WIND TURBINES".into(),
        8 => "ROOFTOPS".into(),
        9 => "DANGER ZONE".into(),
        10 => "OPERA HOUSE".into(),
        12 => "CHURCH".into(),
        18 => "GREAT ROOTS".into(),
        19 => "TEA HOUSE".into(),
        20 => "NEON HIGHWAY".into(),
        21 => "RED TERRACE".into(),
        24 => "WAREHOUSE".into(),
        31 => "DESERT ARCH".into(),
        34 => "DUSK GARDEN".into(),
        36 => "CAGE".into(),
        37 => "COLISEUM".into(),
        38 => "SUNSET RIG".into(),
        39 => "SEA CASTLE".into(),
        40 => "IMPERIAL PALACE".into(),
        41 => "TEMPLE COURT".into(),
        44 => "NIGHT RIG".into(),
        n => format!("STAGE {n}"),
    }
}

pub(super) struct Arena {
    own: arena::Arena,
    /// Its drawn faces that can be stood on.
    pub(super) surface: Arc<Vec<Vec3>>,
    lights: light::Tables,
    /// Dead or Alive's fight, which only the stage's own tasks and draws read.
    fight: Box<Fight>,
    sounds: Option<Sounds>,
    voices: Voices,
    pub(super) heard: Vec<Sound>,
    tick: u32,
    history: VecDeque<Box<Fight>>,
    replaying: bool,
}

fn stage_fight(number: u8) -> Box<Fight> {
    let mut fight = Box::new(Fight { e2e0: number, e4df: 1, e3d0: 60, ..Default::default() });
    if matches!(number, 38 | 44) {
        for i in 0..6 {
            fight.s38.bolts[i].1 = i32::from(fight.rand() % 90);
        }
        fight.s38.flash = (1, 0, 0, 3);
    }
    fight
}

/// shortcut: as the stage is built; what breaks or moves in the fight is still stood on, until such a piece is noticed.
fn surface(root: &Path, number: u8) -> Result<Arc<Vec<Vec3>>> {
    let stage = ok_pak_assets::Stage::load(&root.join(format!("models/stage/stage{number:02}.glb")))?;
    let faces = stage.meshes.iter().flat_map(|m| m.indices.as_chunks::<3>().0.iter().map(|t| t.map(|i| m.vertices.get(i as usize).map_or(Vec3::NAN, |v| Vec3::from(v.pos)))));
    Ok(Arc::new(faces.filter(|[a, b, c]| (*b - *a).cross(*c - *a).try_normalize().is_some_and(|n| n.y.abs() > 0.7)).flatten().collect()))
}

// Some native shots set the target just one metre from the eye. When
// clearing a slope, pivot about the fighter's depth to preserve framing.
fn clear_deck(cam: &mut Camera, focus: Vec3, min_y: f32) {
    if cam.eye.y < min_y {
        let axis = (cam.target - cam.eye).normalize();
        cam.target = cam.eye + axis * (focus - cam.eye).dot(axis).max(1.);
        cam.eye.y = min_y;
    }
}

/// Bring the eye in before the wall between it and `focus`, seeing as much as before by a wider view.
pub(super) fn within_walls(cam: &mut Camera, focus: Vec3, wall: impl Fn(Vec3) -> Option<bool>) {
    let away = (cam.eye - focus).with_y(0.);
    let far = away.length();
    let Some((at, opens)) = (1..=(far / 0.2) as u32).map(|k| k as f32 * 0.2).find_map(|d| Some((d, wall(focus + away / far * d)?))) else { return };
    // (a little out over a rail, a little short of a wall)
    let near = (if opens { at + 0.8 } else { at - 0.3 }).clamp(2.2, far.max(2.2));
    if near < far {
        // (the target too: a throw's own shot looks at a point just before the eye, which would end up behind it)
        for p in [&mut cam.eye, &mut cam.target] {
            *p = focus + (*p - focus) * (near / far);
        }
        cam.fov_y = (2. * ((cam.fov_y * 0.5).tan() * far / near).atan()).min(75f32.to_radians().max(cam.fov_y));
    }
}

impl Arena {
    pub(super) fn load(r: &Renderer, root: &Path, game: &mut Match, number: u8) -> Result<Self> {
        let mut arena = Self::preview(r, root, number)?;
        arena.sounds = Sounds::load(root);
        arena.surface = surface(root, number)?;
        game.floors = Some(Floors::new(number, Arc::from(arena.own.grounds.clone())));
        Ok(arena)
    }
    pub(super) fn preview(r: &Renderer, root: &Path, number: u8) -> Result<Self> {
        let own = arena::Arena::load(r, root, &format!("stage{number:02}"))?;
        let common: serde_json::Value = serde_json::from_slice(&kumite_fs::read(&root.join("gameplay/common.json"))?)?;
        let lights = light::Tables::from_json(&common["light"]).context("missing DOA2 lights")?;
        Ok(Self { own, surface: Default::default(), lights, fight: stage_fight(number), sounds: None, voices: Voices::default(), heard: vec![], tick: 0, history: VecDeque::new(), replaying: false })
    }

    pub(super) fn restart(&mut self) {
        self.fight = stage_fight(self.own.number);
        self.tick = 0;
        self.history.clear();
        self.replaying = false;
    }

    fn ground(&self) -> &Ground {
        self.own.ground(&self.fight)
    }

    // Run on simulation ticks even if no frame is captured. The DOA2 task
    // has its own RNG and cannot change the crossover's CPU decisions.
    pub(super) fn step(&mut self, game: &Match, feet: &crate::rules::FootPlacement) {
        use super::CrossPhase;
        self.heard.clear();
        if game.phase == CrossPhase::Over {
            return;
        }
        if let Some(age) = game.replay_age() {
            // (the frame before it is what the bolts and the clock are drawn from)
            for age in [age + 1, age] {
                if let Some(f) = self.history.iter().rev().nth(age) {
                    self.own.begin(&self.fight);
                    self.fight.clone_from(f);
                }
            }
            self.own.step(&mut self.fight);
            self.replaying = true;
            return;
        }
        if self.replaying {
            if let Some(f) = self.history.back() {
                self.fight.clone_from(f);
            }
            self.replaying = false;
        }
        self.tick = self.tick.wrapping_add(1);
        self.own.begin(&self.fight);
        let f = &mut self.fight;
        let below = (f.e2e0, f.e313, f.e32d);
        if let Some(floors) = &game.floors {
            floors.show(f);
        }
        f.heard.clear();
        // (the round, for what a stage puts back at each)
        f.e4ce = game.wins.iter().sum::<u32>() as u8;
        f.e308 = game.intro_focus().map_or(0, |s| s as u8 + 1);
        f.e4e1 = match game.phase {
            CrossPhase::Intro | CrossPhase::Ready => 0,
            CrossPhase::Fight => 1,
            CrossPhase::Ko | CrossPhase::Replay => 2,
            CrossPhase::Result | CrossPhase::Over => 4,
        };
        // A camera cut to a new solo pose must not leave spray from the outgoing fighter.
        let cut = f.e308 != f.s38.was_e308 || (f.e4e1 != f.x081d && matches!(f.e4e1, 0 | 4)) || below != (f.e2e0, f.e313, f.e32d);
        if cut {
            f.water = Default::default();
            f.s38.splash = Default::default();
        }
        let focus = game.intro_focus().or_else(|| game.result_focus());
        for (p, side) in f.sides.iter_mut().enumerate() {
            let visible = (focus.is_none_or(|s| s == p) || game.result_paired()) && !game.unseen(p);
            let cut = cut || side.b53 == 0 || f.e4e1 != f.x081d;
            side.b53 = u8::from(visible);
            side.pos = game.views[p].position.to_array();
            // Thrown into a wall that hurts: the danger zones' and the cage's own answer to it.
            side.b40 = if game.into_wall(p) { 4 } else { 0 };
            if side.b40 == 4
                && let Some(c) = &mut f.cage
            {
                c.impact[p] = u32::from(f.e3d0) * 3 / 2;
            }
            if visible {
                for (slot, joint) in [2, 1, 3, 9, 5, 11].into_iter().zip(feet.joints(game, p)) {
                    let current = joint.extend(1.).to_array();
                    side.sk.joints[slot] = current;
                    let sample = &mut side.sk.joints_was[slot];
                    *sample = [current, if cut { current } else { sample[0] }];
                }
                side.sk.joints[0] = (game.views[p].position + Vec3::Y).extend(1.).to_array();
            }
        }
        doa2::camera::stage_task(f, self.own.ground(f));
        self.own.step(f);
        if let Some(sounds) = &self.sounds {
            for h in f.heard.iter().copied() {
                self.voices.play(h, |id| sounds.of(id.into(), [0; 2], f.e2e0), &mut self.heard);
            }
        }
        if matches!(game.phase, CrossPhase::Fight | CrossPhase::Ko) {
            if self.history.len() == Match::REPLAY_CAPACITY {
                self.history.pop_front();
            }
            self.history.push_back(f.clone());
        } else {
            self.history.clear();
        }
    }

    pub(super) fn report(&self) -> serde_json::Value {
        let f = &self.fight;
        serde_json::json!({ "tick": self.tick, "stage": f.e2e0, "tier": [f.e34e, f.e313, f.e32d], "spin": f.s38.spin, "clouds": f.rig.clouds, "arm_y": f.rig.arm_y, "wheel_y": f.rig.wheel_y, "flash": f.s38.flash, "bolts": f.s38.bolts, "rings": f.water.rings.len(), "splashes": f.water.order.len() })
    }

    pub(super) fn preview_floor(&self) -> f32 {
        self.ground().height(0., 0.)
    }
    pub(super) fn camera(&mut self, cam: &mut Camera, pair: [Vec3; 2], focus: Vec3, floors: Option<&Floors>) {
        if let Some(floors) = floors {
            within_walls(cam, focus, |p| floors.meet(p, [p].into_iter()).map(|m| m.opens));
        }
        let l = light::stage(&self.lights, &self.fight);
        let mut light = doa2_pak::front::fighter_light(&l);
        if self.fight.e2e0 == 38 {
            // The sunset key comes from behind. Foreign materials need a
            // little warm fill to keep the shaded side of a move legible.
            light.ambient = light.ambient.max(Vec3::new(0.68, 0.60, 0.55));
        }
        cam.light = Some(light);
        doa2_pak::front::set_fog(cam, &self.lights, &self.fight);
        let ground = self.own.ground(&self.fight);
        let floor = |p: Vec3| ground.height(p.x, p.z);
        // What still stands before them (a column, a rail) is cut away. With the eye inside the walls that is enough:
        // cutting all that is nearer would open the wall or the rock beside it, and nothing is drawn behind those.
        cam.cutaway = Some((pair.map(|p| above_dunes(p, cam.eye, floor) + Vec3::Y * 0.5), 0.35));
        cam.cutaway_all = floors.is_none();
        // (over the lower floor's own ground while a fall leads there)
        if self.fight.e2e0 != 36 {
            clear_deck(cam, focus, floor(cam.eye) + 0.6);
        }
        cam.background = Some([0, 0, 0]);
        cam.gamma = true;
        cam.clip = Some(stage::CLIP);
        cam.strips_depth = true;
        cam.shadow = Some(Shadow {
            toward: Vec3::new(0.25, 1.0, -0.35).normalize(),
            floor: floor(pair[0].midpoint(pair[1])),
            colour: Vec3::ZERO,
            alpha: Some(0.28),
            around: Some(pair.map(|p| p.with_y(floor(p)))),
        });
        // What the stage's draws ask of the camera.
        let (d, f) = (cam.eye - cam.target, &mut self.fight);
        f.cam.e480 = cam.eye.to_array();
        f.cam.e490 = cam.target.to_array();
        f.cam.e46c = i32::from(vmath::atan2(d.x, d.z));
        f.cam.e468 = i32::from(vmath::atan2(d.y, d.with_y(0.).length()));
    }

    pub(super) fn meshes(&mut self, r: &Renderer, names: [&str; 2]) -> Vec<&StaticMesh> {
        self.own.draw(r, &self.fight, names)
    }
}

/// A fighter's place, lifted to the highest ground between it and the eye: a dune higher than the feet is no obstacle to cut.
fn above_dunes(p: Vec3, eye: Vec3, floor: impl Fn(Vec3) -> f32) -> Vec3 {
    let highest = (0..=8).map(|i| floor(p.lerp(eye, i as f32 / 8.))).filter(|&y| y < eye.y - 0.5).fold(p.y, f32::max);
    p.with_y(highest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dune_before_the_eye_is_not_cut_and_a_roof_does_not_count() {
        let (p, eye) = (Vec3::ZERO, Vec3::new(0., 2., 4.));
        assert_eq!(above_dunes(p, eye, |q| if q.z > 2. { 0.7 } else { 0. }).y, 0.7);
        assert_eq!(above_dunes(p, eye, |q| if q.z > 2. { 1.8 } else { -1. }).y, 0.);
    }

    #[test]
    fn the_eye_stays_inside_and_sees_as_much() {
        let view = || Camera::new(Vec3::new(0., 1.5, 6.), Vec3::Y, 40f32.to_radians());
        let mut cam = view();
        within_walls(&mut cam, Vec3::Y, |p| (p.z > 4.).then_some(false));
        assert!((3.5..4.).contains(&cam.eye.z) && (1.2..1.5).contains(&cam.eye.y) && cam.fov_y > view().fov_y, "{:?}", cam.eye);
        // (a throw's shot, whose target is only a metre before the eye)
        let mut cam = view();
        cam.target = Vec3::new(0., 1.4, 5.);
        let forward = (cam.target - cam.eye).normalize();
        within_walls(&mut cam, Vec3::Y, |p| (p.z > 4.).then_some(false));
        assert!((cam.target - cam.eye).normalize().dot(forward) > 0.999);
        let mut cam = view();
        within_walls(&mut cam, Vec3::Y, |_| None);
        assert_eq!((cam.eye, cam.fov_y), (view().eye, view().fov_y));
    }

    #[test]
    fn raised_deck_preserves_the_winner_shot() {
        let eye = Vec3::new(0., 2.92, -4.);
        let focus = Vec3::Y * 3.79;
        let mut cam = Camera::new(eye, eye + (focus - eye).normalize(), 32f32.to_radians());
        let hair = Vec3::Y * 4.96;
        let feet = Vec3::Y * 2.79;
        super::super::framing::frame_fighter(&mut cam, [hair, feet].into_iter(), true);
        clear_deck(&mut cam, focus, 3.25);
        let vp = cam.projection(16. / 9.) * cam.view();
        assert!(cam.eye.y >= 3.25);
        assert!(vp.project_point3(hair).y < 0.9);
        assert!(vp.project_point3(feet).y > -0.55);
    }
}
