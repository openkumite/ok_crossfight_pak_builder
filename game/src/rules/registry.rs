//! Pack and controller selection shared by the launcher, CLI and peers.
//! Compatibility is a property of a controller, never a table of ordered pairs.
use super::Title;
use anyhow::{ensure, Context, Result};

/// Only games with a Cross-fight controller are valid in the picker,
/// in command-line lineups or in peer selections.
pub fn titles() -> impl Iterator<Item = Title> {
    Title::ALL.into_iter()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub title: Title,
    pub name: String,
}
impl Choice {
    pub fn parse(value: &str) -> Result<Self> {
        let (kind, name) = value.split_once(':').context("expected game:fighter[:costume]")?;
        let title = Title::from_kind(kind).with_context(|| format!("unknown game {kind}"))?;
        ensure!(titles().any(|game| game == title), "{kind} is available in standalone play only");
        ensure!(!name.trim().is_empty() && !name.contains(['/', '\\']) && name.split(':').all(|s| !s.is_empty() && s != "." && s != ".."), "invalid selection {value:?}");
        Ok(Self { title, name: name.into() })
    }
}

#[derive(Clone, Debug)]
pub struct Lineup {
    pub players: Vec<Choice>,
    pub stage: Choice,
}
impl Lineup {
    pub fn new(first: &str, second: &str, stage: &str) -> Result<Self> {
        let players = vec![Choice::parse(first)?, Choice::parse(second)?];
        ensure!(players[0].title != players[1].title, "select two different games for crossover");
        let stage = Self::arena(stage)?;
        Ok(Self { players, stage })
    }
    pub fn arena(stage: &str) -> Result<Choice> {
        Choice::parse(stage)
    }
    pub fn party(players: &[Choice], stage: &str) -> Result<Self> {
        ensure!((3..=super::party::MAX).contains(&players.len()), "expected three or four fighters");
        ensure!(players.iter().any(|p| p.title != players[0].title), "select at least two different games");
        for (i, p) in players.iter().enumerate() {
            ensure!(titles().any(|game| game == p.title), "standalone game in Cross-fight lineup");
            ensure!(!players[..i].contains(p), "this fighter and outfit are already selected");
        }
        Ok(Self { players: players.to_vec(), stage: Self::arena(stage)? })
    }
    pub fn packs(&self) -> Vec<Title> {
        let mut result = Vec::new();
        for title in self.players.iter().map(|p| p.title).chain([self.stage.title]) {
            if title == Title::Br1 && !result.contains(&Title::Br2) {
                result.push(Title::Br2);
            }
            if !result.contains(&title) {
                result.push(title);
            }
        }
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mkd_in_both_seats_and_as_an_independent_stage() -> Result<()> {
        let a = Lineup::new("mkd:scorpion:1", "t4:Paul:1", "mkd:beetlelair")?;
        let b = Lineup::new("t4:Jin:1", "mkd:subzero:2", "t4:0")?;
        assert_eq!(a.packs(), [Title::Mkd, Title::T4]);
        assert_eq!(b.packs(), [Title::T4, Title::Mkd]);
        assert_eq!(Lineup::new("t4:Jin:1", "t3:Paul:1", "mkd:thepit")?.packs(), [Title::T4, Title::T3, Title::Mkd]);
        assert!(Lineup::new("mkd:subzero", "mkd:scorpion", "mkd:thepit").is_err());
        assert!(Choice::parse("mkd:../scorpion").is_err());
        Ok(())
    }
    #[test]
    fn soulcalibur_mixes_with_other_games() -> Result<()> {
        let players = ["t4:Paul", "br3:Yugo", "sc2:TAKI", "vf4:AKI"].map(Choice::parse).into_iter().collect::<Result<Vec<_>>>()?;
        let group = Lineup::party(&players, "sc2:48")?;
        assert_eq!(group.packs(), [Title::T4, Title::Br3, Title::Sc2, Title::Vf4]);
        assert_eq!(Lineup::new("sc2:TAKI", "t4:Paul", "sc2:20")?.stage.title, Title::Sc2);
        Ok(())
    }
    #[test]
    fn group_packs_include_guests_and_their_dependencies() -> Result<()> {
        let mut players = ["t4:Paul:1", "t4:Paul:2", "br1:FOX:1", "ttt:7:1"].map(Choice::parse).into_iter().collect::<Result<Vec<_>>>()?;
        let group = Lineup::party(&players, "vf4:NOH")?;
        assert_eq!(group.players, players);
        assert_eq!(group.packs(), [Title::T4, Title::Br2, Title::Br1, Title::Ttt, Title::Vf4]);
        players[3] = players[0].clone();
        assert!(Lineup::party(&players, "vf4:NOH").is_err());
        players[2] = Choice::parse("t4:Jin:1")?;
        assert!(Lineup::party(&players[..3], "vf4:NOH").is_err());
        Ok(())
    }
    #[test]
    fn every_mixed_pair_resolves_both_ways() -> Result<()> {
        assert!(Lineup::new("tobal2:Chuji", "t4:Jin", "tobal2:632").is_ok());
        for a in titles() {
            for b in titles() {
                let first = format!("{}:one", a.kind());
                let second = format!("{}:two:1", b.kind());
                let result = Lineup::new(&first, &second, "doa2:stage36");
                if a == b {
                    assert!(result.is_err());
                    continue;
                }
                let lineup = result?;
                assert_eq!(lineup.players.iter().map(|v| v.title).collect::<Vec<_>>(), [a, b]);
                let packs = lineup.packs();
                for p in Title::ALL {
                    assert_eq!(packs.contains(&p), [a, b, Title::Doa2].contains(&p) || p == Title::Br2 && [a, b].contains(&Title::Br1));
                }
            }
        }
        Ok(())
    }
}
