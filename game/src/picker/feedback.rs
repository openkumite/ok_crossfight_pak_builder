//! Selection feedback belongs to the local menu, outside match time and rollback.
use super::*;
use ok_pak_assets::sound::Track;
use std::path::Path;
use tekken_pak::audio::Audio;
use tekken_pak::rules::sound::{Sound, SoundData};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Toggle {
    Music,
    Sound,
    Motion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cue {
    Move,
    Change,
    Lock,
    Back,
    Reject,
    Next,
    Launch,
}

/// Tekken 3's own sounds of its menus by what they are for, else Tekken 4's by their numbers; without either none.
fn sounds(root: &Path) -> Vec<(Cue, Sound)> {
    use Cue::{Back, Change, Launch, Lock, Move, Next, Reject};
    let json = |file: &Path| kumite_fs::read(file).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
    let tekken3 = || {
        let root = crate::load::assets(root, Title::T3);
        let roles = json(&root.join("gamedata/screens.json"))?;
        let data = SoundData::load(&ok_pak_assets::Assets { root }).ok()?;
        let of = |(cue, role): (Cue, &str)| Some((cue, data.system(roles["sounds"][role].as_u64()? as u16)?));
        [(Move, "select_cursor"), (Change, "cursor"), (Lock, "pick"), (Back, "back"), (Reject, "back"), (Next, "confirm"), (Launch, "start")].map(of).into_iter().collect::<Option<Vec<_>>>()
    };
    let tekken4 = || {
        let root = crate::load::assets(root, Title::T4);
        let all = json(&root.join("t4/sound/se.json"))?;
        let of = |(cue, n): (Cue, usize)| {
            let s = &all[n.to_string()];
            Some((cue, Sound { file: root.join(s[0].as_str()?), volume: s[1].as_f64()? as f32, speed: 1., voice: None, loop_at: None }))
        };
        [(Move, 8), (Change, 8), (Lock, 9), (Back, 11), (Reject, 11), (Next, 10), (Launch, 10)].map(of).into_iter().collect::<Option<Vec<_>>>()
    };
    tekken3().or_else(tekken4).unwrap_or_default()
}

/// `home`: the main menu's, else that of all the choosing.
fn music(root: &Path, home: bool) -> Option<Track> {
    // Cross-fight requires one arena pack. Look for the converted menu tracks
    // first. DOA2's export only provides the character themes.
    let songs = if home {
        ["vf4/assets/audio/music/ps2_top.flac", "t4/assets/t4/music/demo_1.flac", "ttt/assets/audio/music/17.flac", "doa2/assets/audio/music/le_sng.flac"]
    } else {
        ["t4/assets/t4/music/select_1p.flac", "ttt/assets/audio/music/02.flac", "vf4/assets/audio/music/vf2_selector.flac", "doa2/assets/audio/music/ks_sng.flac"]
    };
    songs.into_iter().map(|name| root.join("packs").join(name)).find(|file| kumite_fs::exists(file)).map(|file| {
        let mut track = Track::plain(&file, true);
        if file.ends_with("02.flac") {
            let meta = root.join("packs/ttt/assets/gamedata/music.json");
            if let Some(json) = kumite_fs::read(&meta).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) {
                track.loop_at = json["bgm"][0]["columns"][0]["loop_seconds"].as_f64().unwrap_or(0.);
            }
        }
        track
    })
}

#[derive(Default)]
pub(super) struct Feedback {
    audio: Option<Audio>,
    sounds: Vec<(Cue, Sound)>,
    opened: bool,
    /// On the main menu.
    home: bool,
    quiet: bool,
    no_sound: bool,
    pub still: bool,
    pub pulse: [Option<Instant>; MAX],
    pub transition: Option<Instant>,
    pub rejected: Option<Instant>,
}
impl Feedback {
    pub fn stop(&mut self) {
        if let Some(mut a) = self.audio.take() {
            a.music(None);
        }
        self.opened = false;
        self.transition = None;
        self.pulse.fill(None);
        self.rejected = None;
    }
    fn start(&mut self, root: &Path, home: bool) {
        let moved = std::mem::replace(&mut self.home, home) != home;
        if !self.opened {
            self.opened = true;
            self.transition = Some(Instant::now());
            self.audio = Some(Audio::default());
            if self.sounds.is_empty() {
                self.sounds = sounds(root);
            }
            if let Some(a) = &mut self.audio {
                a.music_volume = 0.31;
                a.sfx_volume = 0.78;
                kumite_sdk::levels(a.music_volume, a.sfx_volume, a.mono, a.pause_level);
                if !self.quiet {
                    a.music(music(root, home).as_ref());
                }
            }
        } else if moved
            && !self.quiet
            && let Some(a) = &mut self.audio
        {
            a.music(music(root, home).as_ref());
        }
    }
    fn play(&mut self, cue: Cue) {
        if let (false, Some(a), Some((_, s))) = (self.no_sound, &mut self.audio, self.sounds.iter().find(|s| s.0 == cue)) {
            a.sound(s);
        }
    }
    pub fn toggle(&mut self, t: Toggle, root: Option<&Path>) {
        match t {
            Toggle::Music => {
                self.quiet ^= true;
                if let Some(a) = &mut self.audio {
                    a.music(if self.quiet { None } else { root.and_then(|r| music(r, self.home)) }.as_ref());
                }
            }
            Toggle::Sound => self.no_sound ^= true,
            Toggle::Motion => self.still ^= true,
        }
        self.play(Cue::Change)
    }
    /// Music, sounds and motion: which are off.
    pub fn off(&self) -> [bool; 3] {
        [self.quiet, self.no_sound, self.still]
    }
    pub fn set(&mut self, off: [bool; 3]) {
        [self.quiet, self.no_sound, self.still] = off;
    }
    pub fn settings(&self) -> [(String, Op); 3] {
        [(Toggle::Music, "MUSIC", self.quiet), (Toggle::Sound, "SFX", self.no_sound), (Toggle::Motion, "VFX", self.still)]
            .map(|(t, label, off)| (format!("{label}    {}", if off { "OFF" } else { "ON" }), Op::Toggle(t)))
    }
}

impl Menu {
    pub(super) fn interact(&mut self, layout: &paint::Layout) -> Option<Action> {
        if let Some(root) = &self.picker.root {
            self.picker.fx.start(root, self.picker.phase == Phase::Home);
        }
        if self.picker.inputs.is_empty() {
            return None;
        }
        let before = self.seats;
        let (row, rules) = (self.picker.home.row, self.picker.rules);
        let (phase, stage, count, teams) = (self.picker.phase, self.stage, self.count(), self.picker.teams);
        let (ready, open, settings) = (self.picker.ready, self.picker.open, self.picker.settings);
        let action = self.dispatch(layout);
        let n = self.count();
        let p = &mut self.picker;
        let fx = &mut p.fx;
        let now = Instant::now();
        if action == Some(Action::Start) {
            // The one-shot may play during loading. Never stall launch for it.
            fx.play(Cue::Launch);
            if let Some(a) = &mut fx.audio {
                a.music(None);
            }
            fx.opened = false;
            return action;
        }
        if phase != p.phase {
            fx.transition = Some(now);
            fx.play(if p.phase == Phase::Home || phase != Phase::Home && p.phase == Phase::Fighters { Cue::Back } else { Cue::Next });
        } else if row != p.home.row {
            fx.play(Cue::Move);
        } else if settings != p.settings || rules != p.rules || count != n || teams != p.teams {
            fx.play(if settings.is_some() && p.settings.is_some() { Cue::Move } else { Cue::Change });
        } else if stage != self.stage {
            fx.transition = Some(now);
            fx.play(Cue::Change)
        } else {
            for i in 0..n {
                let cue = if ready[i] != p.ready[i] {
                    if p.ready[i] {
                        Cue::Lock
                    } else {
                        Cue::Back
                    }
                } else if before[i].cpu != self.seats[i].cpu || open[i] != p.open[i] {
                    Cue::Change
                } else if (before[i].game, before[i].fighter) != (self.seats[i].game, self.seats[i].fighter) {
                    Cue::Move
                } else if before[i].costume != self.seats[i].costume {
                    Cue::Change
                } else {
                    continue;
                };
                fx.pulse[i] = Some(now);
                fx.play(cue);
            }
        }
        if p.message.is_some() {
            fx.rejected = Some(now);
            fx.play(Cue::Reject);
        }
        if action.is_some() || p.list {
            fx.stop();
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    /// What the engine is told to play.
    fn heard() -> Rc<RefCell<Vec<String>>> {
        let all = Rc::new(RefCell::new(Vec::new()));
        let log = all.clone();
        kumite_sdk::set_handler(move |c| {
            log.borrow_mut().push(match c {
                kumite_sdk::Call::SoundFile(_) => "sound".to_owned(),
                kumite_sdk::Call::MusicFile(m) => format!("music {}", m.path),
                kumite_sdk::Call::Music { samples: [], .. } => "silence".to_owned(),
                _ => return None,
            });
            None
        });
        all
    }

    #[test]
    #[ignore = "requires a locally converted stage pack"]
    fn menu_track_starts_once_and_can_be_muted() {
        let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").unwrap());
        let log = heard();
        let mut fx = Feedback::default();
        // (the main menu has its own song)
        for home in [true, true, false, false] {
            fx.start(&root, home);
        }
        fx.toggle(Toggle::Music, Some(&root));
        fx.start(&root, true);
        let heard = log.borrow();
        assert!(heard.len() == 4 && heard[..2].iter().all(|s| s.starts_with("music ")) && heard[0] != heard[1] && heard[2..] == ["silence", "sound"], "{heard:?}");
        println!("{:?}", fx.sounds);
        assert!(fx.sounds.len() == 7 && fx.sounds.iter().all(|(_, s)| kumite_fs::exists(&s.file)), "{:?}", fx.sounds);
        fx.no_sound = true;
        let n = heard.len();
        drop(heard);
        fx.play(Cue::Lock);
        assert_eq!(log.borrow().len(), n);
    }
}
