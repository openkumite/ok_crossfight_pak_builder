//! The ring announcer: Tekken 4's, whoever fights.
use crate::hud::Board;
use crate::rules::{Phase, Title};
use anyhow::{Context, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use tekken_pak::rules::bout::Announcement;
use tekken_pak::rules::sound::Sound;

/// Of all he says: a line cuts the one before.
const VOICE: u8 = 40;
/// The winner is named as the celebration starts (Tekken 4's `result_text`).
const NAMED: u32 = 10;

pub struct Announcer {
    root: PathBuf,
    ui: Value,
}

impl Announcer {
    /// `root`: Tekken 4's assets.
    pub fn load(root: &Path) -> Result<Self> {
        let ui = serde_json::from_slice::<Value>(&kumite_fs::read(&root.join("t4/ui/hud.json"))?)?["banners"].take();
        ui["voices"]["iop"].as_array().context("Tekken 4's announcer")?;
        Ok(Self { root: root.into(), ui })
    }

    fn sound(&self, file: &Value, volume: f32) -> Option<Sound> {
        Some(Sound { file: self.root.join(file.as_str()?), volume, speed: 1., voice: Some(VOICE), loop_at: None })
    }
    fn line(&self, n: &Value) -> Option<Sound> {
        self.sound(&self.ui["voices"]["iop"][n.as_u64()? as usize], 1.)
    }
    fn effect(&self, id: &str) -> Option<Sound> {
        let e = &self.ui["voices"]["se"][id];
        self.sound(&e["file"], e["volume"].as_f64().unwrap_or(1.) as f32)
    }

    /// What he says on this frame, if anything; `was`: the phase of the last one.
    pub fn says(&self, board: &Board, was: Phase) -> Option<Sound> {
        let game = board.game;
        if game.training.is_some() {
            return None;
        }
        let entered = was != game.phase;
        match game.phase {
            Phase::Ready if game.phase_frame == self.ui["timeline"]["round_voice"].as_u64()? as u32 => match board.round() {
                None => self.line(&self.ui["voices"]["final_round"]),
                Some(n) => self.line(&(self.ui["voices"]["round_base"].as_u64()? + u64::from(n) - 1).into()),
            },
            Phase::Fight if was == Phase::Ready => self.effect("0xca"),
            // (he has no words for a ring out: that call is another game's)
            Phase::Ko if entered && game.ring_out.is_none() => {
                let row = match board.announcement() {
                    Announcement::TimeUp => 1,
                    Announcement::DoubleKo => 2,
                    Announcement::Perfect => 3,
                    Announcement::Great => 4,
                    _ => 0,
                };
                self.line(&self.ui["ko_table"][row]["voice"])
            }
            Phase::Result if entered && board.winner().is_none() => self.effect("0xd2"),
            Phase::Result if board.party.is_none() => {
                let w = game.winner?;
                let row = self.row(game.fighters[w].title(), board.names[w])?;
                match game.phase_frame.checked_sub(NAMED)? {
                    0 => self.line(&row["voice"]),
                    n if u64::from(n) == row["wins_delay"].as_u64()? => self.effect("0xc8"),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The row of a fighter whose name he knows from Tekken 4, in any of the Tekken games.
    fn row(&self, title: Title, name: &str) -> Option<&Value> {
        let known = matches!(title, Title::T3 | Title::Ttt | Title::T4 | Title::T5) && !name.to_uppercase().starts_with("DEVIL");
        self.ui["roster"].as_array()?.iter().find(|r| known && r["short"].as_str().is_some_and(|short| name.split_whitespace().any(|word| word.eq_ignore_ascii_case(short))))
    }
}

#[cfg(test)]
#[test]
fn he_names_the_fighters_of_tekken_4_in_every_tekken() {
    let ui = serde_json::json!({"roster": [{"short": "JIN", "voice": 36}, {"short": "LAW", "voice": 44}]});
    let a = Announcer { root: "".into(), ui };
    let voice = |title, name| a.row(title, name).map(|r| r["voice"].as_u64().unwrap_or(0));
    assert_eq!(voice(Title::T5, "Marshall Law"), Some(44));
    assert_eq!(voice(Title::T3, "JIN"), Some(36));
    assert_eq!(voice(Title::T5, "Devil Jin"), None);
    assert_eq!(voice(Title::Doa3, "Law"), None);
}

#[cfg(test)]
#[test]
#[ignore = "needs converted packs in OPENKUMITE_ASSETS"]
fn he_has_a_line_for_every_call() -> Result<()> {
    let a = Announcer::load(&Path::new(&std::env::var("OPENKUMITE_ASSETS")?).join("packs/t4/assets"))?;
    let base = a.ui["voices"]["round_base"].as_u64().context("rounds")?;
    let last = a.ui["voices"]["final_round"].as_u64().context("final round")?;
    let calls = (base..=last).map(Value::from).chain((0..5).map(|k| a.ui["ko_table"][k]["voice"].clone()));
    let all = calls.map(|n| a.line(&n)).chain(["0xca", "0xc8", "0xd2"].map(|id| a.effect(id)));
    for (i, sound) in all.enumerate() {
        anyhow::ensure!(sound.is_some_and(|s| s.file.exists()), "no line for call {i}");
    }
    Ok(())
}
