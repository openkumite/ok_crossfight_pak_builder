//! The games that hand over a whole fighter of theirs, who goes on by their own rules. Each has one file here, with what
//! is asked of it below: a fighter, how they are drawn, an arena and the pictures of the picker.
use crate::{beast_arena::Sheet, budokai3, bushidoblade2, doa3, ehrgeiz, garouden, kofmi2, lips::Lips, rivalschools, rules::Title, sfex3, taofeng, tekken5, toshinden2, zerodivide, Camera};
use anyhow::Result;
use doa3_pak::fight::{guest::Plunge, Puff};
use glam::{Mat4, Vec3};
use kumite_sdk::{
    gpu::{Renderer, SkinnedModel, StageLight, StaticMesh, StaticVertex},
    SoundFile,
};
use ok_pak_common::{
    input::Pad,
    rig::Rig,
    versus::{Contact, Grab, Phase, Sweep, View},
};
use std::{any::Any, path::Path, sync::Arc};
use tekken_pak::Scene;

pub trait Pack: Sync {
    /// Found only where the pack is.
    fn mark(&self) -> &'static str;
    /// Each name with how many costumes it has, and the arenas' names. Their ids count from 1 and are in this order.
    fn roster(&self, dir: &Path) -> Result<(Vec<(String, usize)>, Vec<String>)>;
    /// `choice`: the name, and from 1 the costume. With the name to show.
    fn player(&self, r: &Renderer, dir: &Path, choice: &str) -> Result<(Box<dyn Native>, Box<dyn Drawn>, String)>;
    fn arena(&self, r: &Renderer, dir: &Path, id: &str) -> Result<(Scene, Box<dyn Stage>, String)>;
    fn music(&self, dir: &Path, id: &str) -> Option<Song>;
    fn portrait(&self, dir: &Path, name: &str, costume: usize) -> Option<image::RgbaImage>;
    fn arena_card(&self, dir: &Path, id: &str) -> Option<image::RgbaImage>;
}

pub struct Song {
    /// Of the pack.
    pub file: String,
    pub gain: f32,
    /// Where it goes on after its end, in seconds.
    pub loop_at: f64,
}

pub fn of(title: Title) -> Option<&'static dyn Pack> {
    Some(match title {
        Title::Ehrgeiz => &ehrgeiz::Pack,
        Title::Garouden => &garouden::Pack,
        Title::T5 => &tekken5::Pack,
        Title::KofMi2 => &kofmi2::Pack,
        Title::SfEx3 => &sfex3::Pack,
        Title::RivalSchools => &rivalschools::Pack,
        Title::Toshinden2 => &toshinden2::Pack,
        Title::ZeroDivide => &zerodivide::Pack,
        Title::Budokai3 => &budokai3::Pack,
        Title::BushidoBlade2 => &bushidoblade2::Pack,
        Title::Doa3 => &doa3::Pack,
        Title::TaoFeng => &taofeng::Pack,
        _ => return None,
    })
}

pub trait Drawn {
    /// How far the mouth is open from now on, 0 to 1, where no motion of theirs moves it.
    fn speak(&mut self, _open: f32) {}
    /// `foreign`: a pose of another game. `grow`: from the size of the own game to the one shown.
    fn draw<'a>(&'a self, r: &Renderer, guest: &dyn Native, foreign: Option<&[Mat4]>, grow: Mat4, out: &mut Vec<&'a SkinnedModel>);
    /// Flashes and the like, towards the camera.
    fn sheets(&self, guest: &dyn Native, eye: Vec3, target: Vec3, sheets: &mut Vec<Sheet>);
}

/// What is seen of an arena from one place.
pub struct Look<'a> {
    pub eye: Vec3,
    pub target: Vec3,
    /// Whom the picture shows.
    pub about: Vec3,
    /// Where everyone stands.
    pub fighters: &'a [Vec3],
    pub tick: u32,
    /// Which of the arena's things are no more, and which were hit how many frames ago.
    pub broken: u64,
    pub blows: &'a [(usize, u32)],
    pub puffs: &'a [Puff],
}
/// The floor below an arena's edge, what the fall takes, of 10000, and how one falls there, in that floor's metres.
pub struct Below {
    pub pen: Arc<dyn Pen>,
    pub damage: i32,
    pub fall: Arc<Plunge>,
}

/// A vertex's `cell` where the picture has holes (grass, leaves): the shadows on the floor would darken those too.
pub const HOLES: [f32; 4] = [0., 0., 1., 1.];

/// Takes an arena's (dynamic) mesh of so many vertices out of the picture: the engine hides only a sky's.
pub fn gone(r: &Renderer, mesh: &mut StaticMesh, count: usize) {
    r.update_mesh(mesh, &vec![StaticVertex { pos: [0.; 3], uv: [0.; 2], color: [0.; 4], cell: [0.; 4], normal: [0.; 4] }; count]);
}

pub trait Stage {
    fn pen(&self) -> Arc<dyn Pen>;
    /// Loads the floors below the first, for a fight.
    fn deepen(&mut self, _r: &Renderer, _dir: &Path) -> Result<()> {
        Ok(())
    }
    /// Has the picture on this one of the floors.
    fn floor(&mut self, _scene: &mut Scene, _level: usize) {}
    /// Moves what moves, and leaves out what stands before the fighters.
    fn show(&mut self, r: &Renderer, scene: &mut Scene, look: &Look);
    /// Keeps the camera, which looks at `focus`, where it can see.
    fn camera(&self, _cam: &mut Camera, _focus: Vec3) {}
    /// What flies about after a blow, as seen from `eye`.
    fn sheets(&self, _look: &Look, _sheets: &mut Vec<Sheet>) {}
    /// A colour over the whole picture, the fighters included.
    fn haze(&self) -> Option<[u8; 4]> {
        None
    }
    /// The light on whoever fights there, where it is not what they bring.
    fn light(&self) -> Option<StageLight> {
        None
    }
}

/// The edge of an arena, in the match's metres: a round starts at the middle, and the screen's right is +X.
pub trait Pen: Send + Sync {
    /// The nearest place to stand at.
    fn hold(&self, at: Vec3) -> Vec3;
    /// The screen's right for two fighters in a line along `axis`, where the arena is built to be seen from one side.
    fn view(&self, _axis: Vec3) -> Option<Vec3> {
        None
    }
    /// How far one falls who is `at` a height past the edge of an open ring.
    fn below(&self, _at: Vec3) -> Option<f32> {
        None
    }
    /// Which of the arena's floors this is, 0 the one a round starts on.
    fn level(&self) -> usize {
        0
    }
    /// Is there an edge on the way between two places, over which one who is knocked falls to a floor below? The way back.
    fn edge(&self, _from: Vec3, _to: Vec3) -> Option<Vec3> {
        None
    }
    /// The floor below the edge `at` with the way `back` from there, for one who is struck from `behind` or not. `pick`:
    /// one of them, where it is left to chance.
    fn next(&self, _at: Vec3, _back: Vec3, _pick: usize, _behind: bool) -> Option<Below> {
        None
    }
    /// The thing in whose way `at` is, unless it is `broken`, and the place beside it.
    fn post(&self, _at: Vec3, _broken: u64) -> Option<(usize, Vec3)> {
        None
    }
    /// The part of the wall that bursts as somebody falls through it there, and the middle of his way.
    fn panel(&self, _at: Vec3) -> Option<(usize, Vec3)> {
        None
    }
    /// Is thing `k` no more once it is hit, or does it only shed something? And what is heard.
    fn crash(&self, _k: usize) -> (bool, Vec<(String, f32)>) {
        (false, vec![])
    }
    /// How high the floor is there, where it is not level.
    fn height(&self, _at: Vec3) -> Option<f32> {
        None
    }
}

pub trait Native: Any + Send + Sync {
    fn title(&self) -> Title;
    fn copy(&self) -> Box<dyn Native>;
    fn reset(&mut self, at: Vec3, other: Vec3);
    fn step(&mut self, pad: Pad, other: &View, axis: Vec3, phase: Phase);
    fn view(&self) -> View;
    fn body(&self) -> Vec<Sweep>;
    fn position(&self) -> Vec3;
    fn shift(&mut self, by: Vec3);
    fn set_floor(&mut self, y: f32);
    fn connected(&mut self, h: &Contact);
    fn hit(&mut self, h: &Contact, source: &View);
    fn release(&mut self, v: &View);
    fn grab(&self, other: &View) -> Option<Grab>;
    fn begin_grab(&mut self, other: &View);
    /// `escape`: the other presses what breaks a throw. True when it is over.
    fn step_grab(&mut self, escape: bool) -> bool;
    /// The other is in the hands already, without a `grab` to look for: caught in a blow of theirs, or on the floor.
    fn holds(&self) -> bool {
        false
    }
    /// The thrower's pad and the screen's right, before `step_grab`: for a throw that goes on with more.
    fn steer(&mut self, _pad: Pad, _axis: Vec3) {}
    fn victim(&self) -> View;
    fn pose(&mut self, at: Vec3, forward: Vec3);
    fn win(&mut self, at: Vec3, forward: Vec3) -> u32;
    /// The entrance before the first round, and how long it takes: 0 of one who has none, who stands there.
    fn enter(&mut self, at: Vec3, forward: Vec3) -> u32 {
        self.pose(at, forward);
        0
    }
    /// The own game's camera of it: from where, to where, and how wide up and down.
    fn shot(&self, _seat: usize) -> Option<(Vec3, Vec3, f32)> {
        None
    }
    fn matrices(&self) -> Vec<Mat4>;
    fn partner_pose(&self) -> Vec<Mat4>;
    fn rig(&self) -> Rig;
    /// The bones of `partner_pose`.
    fn partner_rig(&self) -> Rig {
        self.rig()
    }
    fn hush(&mut self);
    /// Files of the own pack to hear now, and how loud.
    fn calls(&self) -> Vec<(String, f32)>;
    fn set_cpu(&mut self, on: bool);
    fn free(&self) -> bool;
    fn motion(&self) -> String;
    fn checksum(&self) -> u64;
    /// Health of the own game for one of the match.
    fn own_health(&self, amount: i32) -> i32;
    /// Which of their bodies they are in, from 0, where a fight changes it. Each has its own rig.
    fn form(&self) -> usize {
        0
    }
    /// Goes on four legs.
    fn beast(&self) -> bool {
        false
    }
    /// The buttons are left punch, right punch, left kick and right kick.
    fn four_limbs(&self) -> bool {
        false
    }
}

impl Clone for Box<dyn Native> {
    fn clone(&self) -> Self {
        (**self).copy()
    }
}

/// `$guest`'s own methods of these names, how much health it has, where the pack keeps its sounds, and what else is so.
macro_rules! native {
    ($guest:ty, $title:ident, $health:expr, $sounds:literal $(, $more:item)*) => {
        impl Native for $guest {
            fn title(&self) -> Title {
                Title::$title
            }
            fn copy(&self) -> Box<dyn Native> {
                Box::new(self.clone())
            }
            fn own_health(&self, amount: i32) -> i32 {
                amount * $health / 10000
            }
            fn calls(&self) -> Vec<(String, f32)> {
                <$guest>::calls(self).iter().map(|(name, volume)| (format!($sounds, name), *volume)).collect()
            }
            fn reset(&mut self, at: Vec3, other: Vec3) {
                <$guest>::reset(self, at, other)
            }
            fn step(&mut self, pad: Pad, other: &View, axis: Vec3, phase: Phase) {
                <$guest>::step(self, pad, other, axis, phase)
            }
            fn view(&self) -> View {
                <$guest>::view(self)
            }
            fn body(&self) -> Vec<Sweep> {
                <$guest>::body(self)
            }
            fn position(&self) -> Vec3 {
                <$guest>::position(self)
            }
            fn shift(&mut self, by: Vec3) {
                <$guest>::shift(self, by)
            }
            fn set_floor(&mut self, y: f32) {
                <$guest>::set_floor(self, y)
            }
            fn connected(&mut self, h: &Contact) {
                <$guest>::connected(self, h)
            }
            fn hit(&mut self, h: &Contact, source: &View) {
                <$guest>::hit(self, h, source)
            }
            fn release(&mut self, v: &View) {
                <$guest>::release(self, v)
            }
            fn grab(&self, other: &View) -> Option<Grab> {
                <$guest>::grab(self, other)
            }
            fn begin_grab(&mut self, other: &View) {
                <$guest>::begin_grab(self, other)
            }
            fn step_grab(&mut self, escape: bool) -> bool {
                <$guest>::step_grab(self, escape)
            }
            fn victim(&self) -> View {
                <$guest>::victim(self)
            }
            fn pose(&mut self, at: Vec3, forward: Vec3) {
                <$guest>::pose(self, at, forward)
            }
            fn win(&mut self, at: Vec3, forward: Vec3) -> u32 {
                <$guest>::win(self, at, forward)
            }
            fn matrices(&self) -> Vec<Mat4> {
                <$guest>::matrices(self)
            }
            fn partner_pose(&self) -> Vec<Mat4> {
                <$guest>::partner_pose(self)
            }
            fn rig(&self) -> Rig {
                <$guest>::rig(self)
            }
            fn hush(&mut self) {
                <$guest>::hush(self)
            }
            fn set_cpu(&mut self, on: bool) {
                <$guest>::set_cpu(self, on)
            }
            fn free(&self) -> bool {
                <$guest>::free(self)
            }
            fn motion(&self) -> String {
                <$guest>::motion(self)
            }
            fn checksum(&self) -> u64 {
                <$guest>::checksum(self)
            }
            $($more)*
        }
    };
}
native!(
    ehrgeiz_pak::fight::Guest,
    Ehrgeiz,
    ehrgeiz_pak::fight::HEALTH,
    "sfx/{}.wav",
    fn beast(&self) -> bool {
        self.me().beast()
    }
);
native!(
    garouden_pak::fight::guest::Guest,
    Garouden,
    garouden_pak::fight::HP,
    "sfx/effects/{}.wav",
    fn four_limbs(&self) -> bool {
        true
    },
    fn enter(&mut self, at: Vec3, forward: Vec3) -> u32 {
        self.enter(at, forward)
    }
);

native!(
    tekken5_pak::fight::guest::Guest,
    T5,
    i32::from(tekken5_pak::fight::LIFE),
    "{}.flac",
    fn four_limbs(&self) -> bool {
        true
    },
    fn enter(&mut self, at: Vec3, forward: Vec3) -> u32 {
        self.enter(at, forward)
    },
    fn shot(&self, _seat: usize) -> Option<(Vec3, Vec3, f32)> {
        self.shot()
    }
);

native!(
    kofmi2_pak::fight::guest::Guest,
    KofMi2,
    kofmi2_pak::fight::guest::LIFE,
    "{}",
    fn four_limbs(&self) -> bool {
        true
    }
);

native!(
    ok_sfex3_fight::guest::Guest,
    SfEx3,
    ok_sfex3_fight::guest::LIFE,
    "sfex3/sounds/{}.flac",
    fn four_limbs(&self) -> bool {
        true
    }
);

native!(
    rivalschools_pak::fight::guest::Guest,
    RivalSchools,
    rivalschools_pak::fight::LIFE,
    "{}",
    fn four_limbs(&self) -> bool {
        true
    }
);

native!(
    ok_toshinden2_fight::guest::Guest,
    Toshinden2,
    ok_toshinden2_fight::guest::LIFE,
    "{}",
    fn four_limbs(&self) -> bool {
        true
    }
);

native!(
    zd_pak::fight::guest::Guest,
    ZeroDivide,
    zd_pak::fight::guest::LIFE,
    "{}",
    fn beast(&self) -> bool {
        self.beast()
    },
    fn partner_rig(&self) -> Rig {
        self.partner_rig()
    }
);

native!(
    budokai3_pak::fight::guest::Guest,
    Budokai3,
    budokai3_pak::fight::guest::LIFE,
    "{}.flac",
    fn form(&self) -> usize {
        self.form()
    },
    fn partner_rig(&self) -> Rig {
        self.partner_rig()
    },
    fn enter(&mut self, at: Vec3, forward: Vec3) -> u32 {
        self.enter(at, forward)
    }
);

native!(bushido_blade2_pak::guest::Guest, BushidoBlade2, bushido_blade2_pak::guest::LIFE, "{}");

native!(
    doa3_pak::fight::guest::Guest,
    Doa3,
    i32::from(doa3_pak::fight::LIFE),
    "doa3/sounds/{}.flac",
    fn holds(&self) -> bool {
        self.holds()
    },
    fn steer(&mut self, pad: Pad, axis: Vec3) {
        self.steer(pad, axis)
    },
    fn enter(&mut self, at: Vec3, forward: Vec3) -> u32 {
        self.enter(at, forward)
    },
    fn shot(&self, seat: usize) -> Option<(Vec3, Vec3, f32)> {
        self.shot(seat)
    }
);

native!(
    tao_feng_pak::fight::guest::Guest,
    TaoFeng,
    tao_feng_pak::fight::HP,
    "cues/{}.flac",
    fn four_limbs(&self) -> bool {
        true
    },
    fn enter(&mut self, at: Vec3, forward: Vec3) -> u32 {
        self.enter(at, forward)
    }
);

/// A guest as the game it is of knows it.
pub fn own<T: 'static>(guest: &dyn Native) -> Option<&T> {
    (guest as &dyn Any).downcast_ref()
}

/// How many of them there are to hear.
pub fn play(guest: &dyn Native) -> u64 {
    heard(guest.title(), &guest.calls())
}
/// Has the mouth say what is heard now, of the games that leave it to the voice.
pub fn speech(guest: &dyn Native, lips: &mut Lips) {
    let voice = match guest.title() {
        Title::Budokai3 => "voice",
        Title::Garouden => "sfx/effects/c",
        _ => return,
    };
    let common = "sfx/effects/common";
    for (file, _) in guest.calls().iter().filter(|c| c.0.starts_with(voice) && !c.0.starts_with(common)) {
        let path = format!("assets/packs/{}/{file}", guest.title().kind());
        if let Err(e) = kumite_fs::read(Path::new(&path)).map_err(Into::into).and_then(|f| lips.read(&f)) {
            log::warn!("{file}: {e:#}");
        }
    }
}
/// Files of a game's pack, and how loud.
pub fn heard(title: Title, calls: &[(String, f32)]) -> u64 {
    for (file, volume) in calls {
        let path = format!("assets/packs/{}/{file}", title.kind());
        // (some that Maximum Impact 2's motions name are not on its disc)
        if kumite_sdk::file_size(&path).is_some() {
            kumite_sdk::sound_file(SoundFile { path: &path, volume: *volume, speed: 1., voice: None, loop_at: None });
        }
    }
    calls.len() as u64
}

pub fn music(title: Title, dir: &Path, id: &str) {
    if let Some(Song { file, gain, loop_at }) = of(title).and_then(|p| p.music(dir, id)) {
        let path = format!("assets/packs/{}/{file}", title.kind());
        kumite_sdk::music_file(Some(kumite_sdk::MusicFile { path: &path, looped: true, loop_at, start: 0., gain }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{norm, CrossPhase, Runtime};
    use anyhow::{ensure, Context};
    use std::sync::atomic::{AtomicU32, Ordering};

    /// `OPENKUMITE_ASSETS`: with Tekken 4 and the packs to test. `NATIVE`: one of them alone. Runs `check` for each
    /// fighter with their number, several at a time, and tells of all who fail.
    fn everybody(check: impl Fn(Title, usize, &str) -> Result<()> + Sync) -> Result<()> {
        let mut all = vec![];
        for title in Title::ALL {
            let Some(pack) = of(title).filter(|_| std::env::var("NATIVE").is_ok_and(|n| n == title.kind()) || std::env::var_os("NATIVE").is_none()) else { continue };
            all.extend(pack.roster(&dir(title)?)?.0.into_iter().enumerate().map(|(i, f)| (title, i, f.0)));
        }
        ensure!(!all.is_empty());
        let errors: Vec<String> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..4)
                .map(|t| {
                    let mine = all.iter().skip(t).step_by(4);
                    let check = &check;
                    scope.spawn(move || mine.filter_map(|(title, i, name)| Some(format!("{} {name}: {:#}", title.kind(), check(*title, *i, name).err()?))).collect::<Vec<_>>())
                })
                .collect();
            threads.into_iter().flat_map(|t| t.join().unwrap_or_else(|_| vec!["panicked".into()])).collect()
        });
        ensure!(errors.is_empty(), "{}", errors.join("\n"));
        Ok(())
    }
    fn root() -> Result<std::path::PathBuf> {
        Ok(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?.into())
    }
    fn dir(title: Title) -> Result<std::path::PathBuf> {
        Ok(root()?.join("packs").join(title.kind()))
    }
    fn match_of(p1: &str, p2: &str, stage: &str, more: &[&str]) -> Result<Runtime> {
        let args: Vec<_> = ["--player", p1, "--opponent", p2, "--stage", stage, "--mute", "--no-intros"].iter().chain(more).map(|s| s.to_string()).collect();
        Runtime::load(&root()?, &args, Renderer { size: [320., 180.] })
    }

    #[test]
    #[ignore = "needs converted packs in OPENKUMITE_ASSETS"]
    fn native_rosters_arenas_and_art() -> Result<()> {
        let r = Renderer { size: [320., 180.] };
        everybody(|title, i, name| {
            let (pack, dir) = (of(title).context("pack")?, dir(title)?);
            let (fighters, arenas) = pack.roster(&dir)?;
            for costume in 1..=fighters[i].1 {
                let (guest, _, label) = pack.player(&r, &dir, &format!("{name}:{costume}")).with_context(|| format!("costume {costume}"))?;
                ensure!(label.to_uppercase().bytes().all(|b| (b' '..=b'Z').contains(&b)), "{label}: letters the bars do not have");
                let tall = crate::rules::size::standing(&guest.rig()).context("no legs or head")?;
                ensure!((1.0..3.2).contains(&tall), "{tall} metres tall in costume {costume}");
                ensure!(pack.portrait(&dir, &norm(name), costume).is_some(), "no face in costume {costume}");
            }
            ensure!([0, fighters[i].1 + 1].iter().all(|n| pack.player(&r, &dir, &format!("{name}:{n}")).is_err()));
            if i == 0 {
                for n in 1..=arenas.len() {
                    let id = n.to_string();
                    let (_, stage, _) = pack.arena(&r, &dir, &id).with_context(|| format!("arena {id}"))?;
                    ensure!(stage.pen().hold(Vec3::ZERO).length() < 1e-3, "arena {id}: a round starts where nobody can stand");
                    if pack.arena_card(&dir, &id).is_none() {
                        println!("{} has no picture of {}", title.kind(), arenas[n - 1]);
                    }
                    let song = pack.music(&dir, &id).with_context(|| format!("no song of arena {id}"))?;
                    ensure!(kumite_fs::exists(&dir.join(&song.file)), "no {}", song.file);
                }
                ensure!(pack.arena(&r, &dir, "0").is_err() && pack.arena(&r, &dir, &(arenas.len() + 1).to_string()).is_err());
            }
            Ok(())
        })
    }

    #[test]
    #[ignore = "needs converted packs and Tekken 4 in OPENKUMITE_ASSETS"]
    fn native_fights_in_both_seats_and_rewinds() -> Result<()> {
        let taken = AtomicU32::new(0);
        everybody(|title, n, name| {
            let me = format!("{}:{}", title.kind(), norm(name));
            let arenas = of(title).context("pack")?.roster(&dir(title)?)?.1.len();
            // (theirs and their opponents', in both seats)
            let mut hits = [0; 2];
            // (one start may go badly for a good fighter: who hits too little has another)
            for (seat, place) in [(0, "-0.8,0,0.8,0"), (1, "-0.8,0,0.8,0"), (0, "-0.7,0,0.7,0"), (1, "-0.7,0,0.7,0")] {
                if place.starts_with("-0.7") && hits[0] > 5 {
                    break;
                }
                let (p1, p2) = if seat == 0 { (&*me, "t4:Paul:1") } else { ("t4:Paul:1", &*me) };
                let stage = format!("{}:{}", title.kind(), (n * 2 + seat) % arenas + 1);
                let mut run = match_of(p1, p2, &stage, &["--ai", "1,2", "--rounds", "1", "--positions", place])?;
                for t in 0..3000 {
                    run.step_all(Default::default())?;
                    for h in &run.game.hits {
                        hits[h.attacker ^ seat] += 1;
                    }
                    let pen = run.game.pen.as_ref().context("no edge")?;
                    let out = run.game.views.iter().map(|v| pen.hold(v.position).distance(v.position)).fold(0., f32::max);
                    // (a throw may carry them on for as long as it lasts, and who comes after one who falls waits beside them)
                    let bound = run.game.phase == CrossPhase::Fight && run.game.grappling().is_none() && !run.game.falling();
                    ensure!(!bound || out < 0.05, "{out} m outside of {stage} at {t}");
                }
                run.game.reset_round();
                run.game.phase = CrossPhase::Fight;
                let start = run.game.checkpoint();
                let ends = [0; 2].map(|_| {
                    run.game.rewind(&start);
                    for t in 0..200u32 {
                        run.game.step_pads([0, 1].map(|i| Pad { right: i == 0, left: i == 1, buttons: if t % 23 < 2 { 2 << (t / 23 % 3) } else { 0 }, ..Default::default() }));
                    }
                    run.game.checksum(7)
                });
                ensure!(ends[0] == ends[1], "rewinds to another match in seat {seat}");
            }
            taken.fetch_add(hits[1], Ordering::Relaxed);
            ensure!(hits[0] > 5, "{hits:?}");
            Ok(())
        })?;
        // (one or two may go unhurt through both matches)
        ensure!(taken.into_inner() > 60);
        Ok(())
    }

    /// What the stick calls right is what the picture shows as right, whoever goes past whom, at whatever angle and pace.
    #[test]
    #[ignore = "needs converted Battle Arena Toshinden 2 in OPENKUMITE_ASSETS"]
    fn the_sides_are_those_of_the_picture() -> Result<()> {
        let apart = |g: &crate::Match| {
            let shot = g.fight_camera?;
            Some((shot.target - shot.eye).cross(Vec3::Y).normalize_or_zero().dot(g.screen_right))
        };
        let mut lost = vec![];
        let mut run = match_of("toshinden2:eijishinjo", "toshinden2:kayinamoh", "toshinden2:1", &[])?;
        let g = &mut run.game;
        for pace in [0.02, 0.04, 0.07, 0.12, 0.2] {
            for aside in [0., 0.1, 0.3, 0.6, 1., 1.5] {
                g.reset_round();
                g.phase = CrossPhase::Fight;
                let (mut wrong, mut left) = (0, 1f32);
                for t in 0..400 {
                    g.step_pads(Default::default());
                    let at = g.views[0].position - g.views[1].position;
                    // (there and back again)
                    let way = if t < 200 { 1. } else { -1. };
                    if t > 20 && at.x * way < 1.2 {
                        g.fighters[0].shift(Vec3::new(pace * way, 0., (aside * way - at.z).clamp(-pace, pace)));
                    }
                    left = apart(g).unwrap_or(1f32);
                    wrong += i32::from(left < 0.);
                }
                if wrong > 0 {
                    lost.push(format!("pace {pace}, {aside} m aside: {wrong} of 400 ticks, {left:.2} at the end"));
                }
            }
        }
        for (seat, pair) in [["eijishinjo", "kayinamoh"], ["sofia", "sho"], ["gaia", "ellis"], ["master", "tracy"]].into_iter().enumerate() {
            let [a, b] = pair.map(|n| format!("toshinden2:{n}"));
            let mut run = match_of(&a, &b, &format!("toshinden2:{}", seat + 1), &["--ai", "1,2"])?;
            let (mut wrong, mut swaps, mut side) = (0, 0, true);
            for _ in 0..6000 {
                run.step_all(Default::default())?;
                let g = &run.game;
                if g.phase != CrossPhase::Fight || g.grappling().is_some() {
                    continue;
                }
                let now = (g.views[1].position - g.views[0].position).dot(g.screen_right) > 0.;
                swaps += i32::from(std::mem::replace(&mut side, now) != now);
                wrong += i32::from(apart(g).is_some_and(|d| d < 0.));
            }
            println!("{pair:?}: {swaps} times past each other, {wrong} ticks wrong");
            if wrong > 0 {
                lost.push(format!("{pair:?}: {wrong} ticks"));
            }
        }
        ensure!(lost.is_empty(), "{}", lost.join("\n"));
        Ok(())
    }

    /// A blow caught in a hold costs nothing, and the one who struck is hurt.
    #[test]
    #[ignore = "needs converted packs and Tekken 4 in OPENKUMITE_ASSETS"]
    fn native_holds_catch_a_blow() -> Result<()> {
        everybody(|title, _, name| {
            // (Genra has none)
            if title != Title::Doa3 || name == "Genra" {
                return Ok(());
            }
            let mut caught = [0; 2];
            // (a high punch, a middle kick, a low kick)
            for (kind, low, wait) in [(1, false, 0), (1, false, 6), (4, false, 6), (4, false, 10), (4, true, 6), (4, true, 10)] {
                let mut run = match_of(&format!("doa3:{}", norm(name)), "t4:Paul:1", "t4:0", &["--positions", "-0.45,0,0.45,0"])?;
                let g = &mut run.game;
                while g.phase != CrossPhase::Fight {
                    g.step_pads(Default::default());
                }
                let mut held = false;
                for t in 0..420 {
                    let mut pads = [Pad::default(); 2];
                    pads[1].buttons = if t < 3 { kind } else { 0 };
                    pads[1].down = low && t < 3;
                    pads[0].buttons = if (wait..wait + 3).contains(&t) { 4 } else { 0 };
                    (pads[0].left, pads[0].up, pads[0].down) = (pads[0].buttons > 0, pads[0].buttons > 0 && !low, pads[0].buttons > 0 && low);
                    g.step_pads(pads);
                    held |= g.grappling() == Some(0);
                }
                if held {
                    let [me, them] = [0, 1].map(|i| &g.views[i]);
                    ensure!(me.health == 10000 && them.health < 9700 && g.grappling().is_none(), "blow {kind} caught at {wait}: health {} and {}", me.health, them.health);
                    caught[usize::from(low)] += 1;
                }
            }
            println!("{name}: {caught:?}");
            ensure!(!caught.contains(&0), "never catches: {caught:?}");
            Ok(())
        })
    }

    #[test]
    #[ignore = "needs converted packs and Tekken 4 in OPENKUMITE_ASSETS"]
    fn native_throws_and_is_thrown() -> Result<()> {
        everybody(|title, _, name| {
            let throw = match title {
                Title::Ehrgeiz => 7,
                Title::T5 | Title::SfEx3 | Title::Budokai3 | Title::TaoFeng => 5,
                Title::KofMi2 => 2,
                Title::Doa3 => 8,
                _ => 3,
            };
            for (thrower, buttons) in [(0, throw), (1, 10)] {
                let mut run = match_of(&format!("{}:{}", title.kind(), norm(name)), "t4:Paul:1", "t4:0", &["--positions", "-0.39,0,0.39,0"])?;
                let g = &mut run.game;
                while g.phase != CrossPhase::Fight {
                    g.step_pads(Default::default());
                }
                let mut frames = 0;
                for t in 0..500 {
                    let mut pads = [Pad::default(); 2];
                    // (a stance may push the other out of reach at first: he tries again)
                    pads[thrower].buttons = if t < 3 || thrower == 1 && frames == 0 && t % 60 < 3 { buttons } else { 0 };
                    pads[thrower].right = title == Title::KofMi2 && thrower == 0 && t < 3;
                    pads[1 - thrower].up = t > 300 && t % 20 < 3;
                    g.step_pads(pads);
                    frames += u32::from(g.grappling() == Some(thrower));
                    ensure!((0..2).all(|i| g.drawn_pose(None, i, g.pose_override[i].as_deref()).iter().all(|m| m.is_finite())), "pose at {t}");
                }
                let seen = &g.views[1 - thrower];
                // (Koji's is a shove, which takes nothing, and the beast has none)
                if thrower == 0 && name == "DJANGO" {
                    ensure!(frames == 0, "the beast throws");
                    continue;
                }
                let hurt = seen.health < 9700 || (name == "KOJI" && thrower == 0);
                ensure!(frames > 20 && hurt && g.grappling().is_none() && !seen.down, "thrower {thrower}: {frames} frames, health {}, down {}, held {:?}", seen.health, seen.down, g.grappling());
            }
            Ok(())
        })
    }
}
