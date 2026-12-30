//! The swings, cries and blows of the games whose fighters do not sound them on their own: a blow sounds as in the
//! game of the one who strikes.
use super::*;
use crate::rules::psx::Guest as Psx;
use ok_soulcalibur2_converter::{archive::sections, audio as phd};
use ok_tobal2_converter::sound::{Bank, Tables, FILE};
use std::collections::BTreeMap;
use tekken_sim::crossover::{Contact, Level};
use tobal2_pak::rules::noise::Noise;

type Clip = Arc<[f32]>;

/// A tone of a PlayStation bank as Bloody Roar's driver plays it, held for so many frames.
pub(super) fn tone(bank: Option<&(String, Vec<u8>, Vec<u16>)>, tone: usize, frames: u32) -> Clip {
    let Some((_, bytes, volumes)) = bank else { return [].into() };
    let mut mixer = bloody_roar_pak::audio::Audio::offline(48000.);
    mixer.load_bank("bank", bytes);
    mixer.play_tone("bank", tone, volumes.get(tone).copied().unwrap_or(0x1000), frames);
    let mut pcm = mixer.render_offline(3 * 48000);
    pcm.truncate(pcm.iter().rposition(|s| s.abs() > 1e-5).map_or(0, |i| (i + 2) & !1));
    pcm.into()
}

/// What a blow of Bloody Roar 2 sounds like: `set` by the attack's script, by how hard it hits (hit.rs `apply`).
fn second(set: i16, stun: i32, blocked: bool) -> Option<i16> {
    match set {
        _ if blocked => Some(0x4E),
        -1 => None,
        0 | 0x40 => Some(set + i16::from(stun >= 0x10) + i16::from(stun >= 0x15)),
        _ => Some(set),
    }
}
/// The same of the first game (its script's op 0x26, its hit's strength classes).
fn first(set: i16, damage: i32, blocked: bool) -> Option<i16> {
    let hard = [0x10, 0x16, 0x1E].iter().filter(|&&d| damage >= d).count();
    match set {
        _ if blocked => Some(0x59),
        -1 => None,
        0x40 => Some([0x40, 0x41, 0x42, 0x42][hard]),
        0x43 => Some([0x43, 0x44, 0x45, 0x45][hard]),
        0x46 => Some([0x46, 0, 1, 1][hard]),
        _ => Some(set),
    }
}

/// Soulcalibur II's clips of the blows, in the order of its `effect_index`: three blows, a hard one, two guards.
fn metal(root: &Path) -> Option<[Clip; 6]> {
    let bytes = kumite_fs::read(&root.join("olk/2-1.bin")).ok()?;
    let samples = phd::samples(sections(&bytes).first()?).ok()?;
    let clip = |set: usize, index: usize| -> Option<Clip> {
        let pcm = samples.iter().find(|s| (s.set, s.index) == (set, index))?.decode().ok()?;
        let (rate, last) = (pcm.rate as usize, pcm.samples.len().checked_sub(1)?);
        let at = |i: usize| f32::from(pcm.samples[i.min(last)]) / 40000.;
        let frame = |j: usize| at(j * rate / 48000).lerp(at(j * rate / 48000 + 1), (j * rate % 48000) as f32 / 48000.);
        (rate > 0 && pcm.channels == 1).then(|| (0..pcm.samples.len() * 48000 / rate).flat_map(|j| [frame(j); 2]).collect())
    };
    use glam::FloatExt;
    Some([clip(1, 0)?, clip(1, 1)?, clip(1, 2)?, clip(1, 12)?, clip(1, 14)?, clip(1, 15)?])
}

pub(super) enum Own {
    Tekken3 { banks: [String; 2], voices: [usize; 2], state: Box<tekken::sound::SoundState> },
    Psx { clips: BTreeMap<i16, Clip>, frame: u64 },
    Tobal { root: PathBuf, tables: Vec<u8>, clips: BTreeMap<u16, Clip>, tick: u32, build: u8 },
    Soul([Clip; 6]),
}
impl Own {
    pub(super) fn load(root: &Path, fighter: &Fighter) -> Option<Self> {
        let dir = load::assets(root, fighter.title());
        match fighter {
            Fighter::Tekken(Title::T3, g) => {
                let models = [0, 1].map(|i| g.bodies[i].model_record);
                let roster = Roster::load(&dir.join("gamedata"));
                Some(Self::Tekken3 { banks: models.map(|m| format!("m{m:03}")), voices: models.map(|m| roster.voice_of.get(&m).copied().unwrap_or(0)), state: Default::default() })
            }
            Fighter::Psx(_) => Some(Self::Psx { clips: BTreeMap::new(), frame: 0 }),
            Fighter::Tobal(_) => Some(Self::Tobal { tables: kumite_fs::read(&dir.join(FILE)).ok()?, root: dir, clips: BTreeMap::new(), tick: 0, build: 0 }),
            Fighter::Soul(_) => metal(&dir).map(Self::Soul),
            _ => None,
        }
    }

    /// What Tekken 3 lets hear of its fighter; `hits` have it as fighter 0.
    pub(super) fn tekken(&mut self, data: &tekken::sound::SoundData, g: &tekken::Game, hits: &[tekken_sim::HitEvent]) -> Vec<ok_pak_assets::sound::Sound> {
        let Self::Tekken3 { banks, voices, state } = self else { return vec![] };
        let f = &g.fight;
        data.step_actors(&[&f.fighters[0], &f.fighters[1]], &[1, 0], &[0], hits, &f.data, f.frame, state, &banks.each_ref().map(String::as_str), voices)
    }

    /// The swings and cries of this tick.
    pub(super) fn moves(&mut self, fighter: &Fighter) -> Vec<Clip> {
        match (self, fighter) {
            (own @ Self::Psx { .. }, Fighter::Psx(g)) => {
                let Self::Psx { frame, .. } = own else { return vec![] };
                if std::mem::replace(frame, g.sim.frame) == g.sim.frame {
                    return vec![];
                }
                let started = g.sim.br1.as_ref().map_or(&g.sim.sounds_started, |b| &b.sounds_started);
                // (slot 4 is the stand-in's)
                started.iter().filter(|&&id| id >> 6 != 4).map(|&id| own.psx(g, id)).collect()
            }
            (own @ Self::Tobal { .. }, Fighter::Tobal(g)) => {
                let Self::Tobal { tick, tables, build, .. } = own else { return vec![] };
                if std::mem::replace(tick, g.tick) == g.tick {
                    return vec![];
                }
                // shortcut: without footsteps and the cries that go on until a hush, add them when they are missed
                let Ok(t) = Tables::read(tables) else { return vec![] };
                let id = |h: &tobal2_pak::rules::noise::Heard| match h.noise {
                    Noise::Effect(id) => Some(id),
                    Noise::Event(e) => t.event(e, h.build.into()),
                    Noise::Voice(cry) => t.voice(cry, t.voice_of(h.slot)?),
                    _ => None,
                };
                *build = g.actor.heard.last().map_or(*build, |h| h.build);
                let ids: Vec<u16> = g.actor.heard.iter().filter_map(id).collect();
                ids.into_iter().map(|id| own.tobal(id)).collect()
            }
            _ => vec![],
        }
    }

    /// The fighter's blow as it meets the other.
    pub(super) fn blow(&mut self, fighter: &Fighter, hit: &Contact, tick: u64) -> Option<Clip> {
        match (self, fighter) {
            (own @ Self::Psx { .. }, Fighter::Psx(g)) => {
                let a = &hit.attack;
                let id = match &g.sim.br1 {
                    Some(b) => first(b.fs[1].s.impact_class, a.native_damage, hit.blocked),
                    None => second(g.sim.fighters[1].hit_sound, a.stun as i32, hit.blocked),
                };
                id.map(|id| own.psx(g, id))
            }
            (own @ Self::Tobal { .. }, _) => {
                let Self::Tobal { tables, build, .. } = own else { return None };
                // shortcut: every strike sounds as the first of the game's five kinds (events 4 to 6, 19 guarded); the
                // guest does not tell the strike's own, use it once it does
                let hard = u8::from(hit.attack.native_damage >= 20) + u8::from(hit.attack.native_damage >= 30);
                let id = Tables::read(tables).ok()?.event(if hit.blocked { 19 } else { 4 + hard }, (*build).into())?;
                Some(own.tobal(id))
            }
            (Self::Soul(clips), _) => {
                let t = tick as usize;
                Some(
                    clips[if hit.blocked {
                        4 + t % 2
                    } else if hit.attack.native_damage >= 28 {
                        3
                    } else {
                        t % 3
                    }]
                    .clone(),
                )
            }
            _ => None,
        }
        .filter(|c| !c.is_empty())
    }

    fn psx(&mut self, g: &Psx, id: i16) -> Clip {
        let Self::Psx { clips, .. } = self else { return [].into() };
        let banks = if g.sim.br1.is_some() { &g.data.br1_banks } else { &g.data.sound_banks };
        clips.entry(id).or_insert_with(|| tone(banks.get((id >> 6) as usize), (id & 63) as usize, 2)).clone()
    }
    fn tobal(&mut self, id: u16) -> Clip {
        let Self::Tobal { root, tables, clips, .. } = self else { return [].into() };
        let render = || {
            let effect = Tables::read(tables).ok()?.effect(id)?;
            let [header, body] = effect.source.records().map(|n| kumite_fs::read(&root.join(format!("raw/{n:04}.bin"))).ok());
            Some(Bank::read(&header?, &body?).ok()?.play(effect.program, effect.note, 48000).into())
        };
        clips.entry(id).or_insert_with(|| render().unwrap_or_else(|| [].into())).clone()
    }
}

/// Dead or Alive 2's sound of a blow, which its victim's reaction plays. The samples are its own; which goes with
/// which blow is chosen from what its fighters play most when they are struck so.
pub(super) fn doa2(hit: &Contact) -> u32 {
    match hit.attack.level {
        _ if hit.blocked => 0x20,
        _ if hit.attack.knockdown => 0x2F,
        Level::Low | Level::SpecialLow | Level::Ground => 3,
        _ if hit.attack.native_damage >= 20 => 5,
        _ => 0,
    }
}

#[test]
fn bloody_roars_harder_blows_sound_harder() {
    // (as two of its fighters sounded in a match of each game)
    assert_eq!([(0x40, 5), (0x40, 0x10), (0x40, 0x15), (2, 5), (-1, 5)].map(|(s, n)| second(s, n, false)), [Some(0x40), Some(0x41), Some(0x42), Some(2), None]);
    assert_eq!([(0x40, 5), (0x43, 0x1E), (0x46, 0x10), (0x4C, 9)].map(|(s, n)| first(s, n, false)), [Some(0x40), Some(0x45), Some(0), Some(0x4C)]);
    assert_eq!((second(0x40, 9, true), first(0x40, 9, true)), (Some(0x4E), Some(0x59)));
}

#[test]
#[ignore = "requires all local converted game packs"]
fn every_blow_sounds_as_its_own_game() {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").unwrap());
    let games: Vec<_> = crate::selector::menu(&root).games.iter().map(|g| (g.game, g.fighters[0].choices[0].clone())).collect();
    let first = |t| games.iter().find(|g| g.0 == t).unwrap().1.clone();
    let foes = [first(Title::T4), first(Title::Ttt)];
    let play = |(title, key): &(Title, String)| {
        let args = ["--player", key, "--opponent", &foes[usize::from(*title == Title::T4)], "--stage", "t3:0", "--ai", "1,2", "--no-intros"].map(String::from);
        let mut run = Runtime::load(&root, &args, Renderer { size: [320., 180.] }, &Default::default()).unwrap();
        run.audio = Some(Audio::capture());
        // (blows, those without a sound, those without the game's own)
        let mut told = [0; 3];
        for t in 0..2400 {
            let before = run.sound_count;
            run.step_all(Default::default()).unwrap();
            // (a replay shows its blows without their sounds)
            let hits: Vec<_> = run.game.displayed_hits().iter().filter(|h| h.attacker == 0 && run.game.phase != CrossPhase::Replay).cloned().collect();
            for h in &hits {
                told[0] += 1;
                told[1] += usize::from(run.sound_count == before);
                told[2] +=
                    usize::from(run.blows[0].as_mut().is_some_and(|b| !matches!(b, Own::Tekken3 { .. }) && b.blow(&run.game.fighters[0], h, t).is_none_or(|c| c.iter().all(|v| v.abs() < 0.02))));
            }
            if told[0] >= 12 {
                break;
            }
        }
        (*title, run.voice_count[0], told)
    };
    let all: Vec<_> = std::thread::scope(|s| {
        let hands: Vec<_> = games.chunks(games.len().div_ceil(4)).map(|some| s.spawn(|| some.iter().map(play).collect::<Vec<_>>())).collect();
        hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    all.iter().for_each(|a| println!("{a:?}"));
    // (a few scripts mean a blow without a sound)
    assert!(all.iter().all(|(_, _, [blows, mute, foreign])| *blows > 0 && mute * 4 <= *blows && foreign * 4 <= *blows));
}
