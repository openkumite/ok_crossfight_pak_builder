//! Cross-fight's pak builder: fighters of different games against each other. Its logic (`game/`, built into
//! `logic/crossfight.wasm`) uses the games' own from their builders; its pak holds all it needs of the player's own discs
//! and needs no other pak.

mod mkd;
#[path = "../mkd_catalog.rs"]
mod mkd_catalog;

use anyhow::{ensure, Context, Result};
use ok_bloody_roar_pak_builder::{Discs as BloodyRoar, DISC_1, DISC_2, DISC_3};
use ok_converter_common::disc::{Disc, Iso};
use ok_converter_common::io::{Sub, Without};
use ok_pak_common::builder::{Game, Input, Job, Out, Pak, PakBuilder, Renamed, Sources, Vfs};
use ok_tekken1_converter::{exe, export_media, ps1};
use ok_tekken_pak_builder::{Discs as Tekken, ARCADE, CS, T1, T2, T3, T4, TEKKEN_3, TTT};
use std::collections::BTreeMap;

const LOGIC: &[u8] = include_bytes!("../logic/crossfight.wasm");

/// Any two games or more: none is required by itself. `bytes`: without the movies.
const fn any(input: Input, bytes: u64) -> Input {
    Input { required: false, optional: &[], bytes, ..input }
}
const GAME: Game = Game {
    id: "crossfight",
    name: "Cross-fight",
    // (the builder's: OpenKumite offers a pak its new logic only when they differ)
    version: env!("CARGO_PKG_VERSION"),
    data: 0,
    stage: Some("ALPHA"),
    inputs: &[
        any(T3, 1_450_000_000),
        any(T2, 2_400_000_000),
        any(Input { about: "PlayStation, USA (SLUS-00006). Its 11 arenas and their music join Tekken 3's. Optional.", ..T1 }, 250_000_000),
        any(CS, 100_000_000),
        any(ARCADE, 30_000_000),
        any(TTT, 660_000_000),
        any(T4, 1_300_000_000),
        any(ok_vf4_pak_builder::GAME.inputs[0], 1_440_000_000),
        any(ok_doa2_pak_builder::GAME.inputs[0], 680_000_000),
        any(ok_soulcalibur2_pak_builder::GAME.inputs[0], 950_000_000),
        any(ok_tobal2_pak_builder::GAME.inputs[0], 20_000_000),
        any(DISC_1, 240_000_000),
        any(DISC_2, 440_000_000),
        any(DISC_3, 850_000_000),
        mkd::DISC,
        any(ok_lastbronx_pak_builder::GAME.inputs[0], 380_000_000),
        any(ok_ehrgeiz_pak_builder::GAME.inputs[0], 640_000_000),
        any(ok_garouden_pak_builder::GAME.inputs[0], 1_270_000_000),
        any(ok_kofmi2_pak_builder::GAME.inputs[0], 905_000_000),
        any(ok_tekken5_pak_builder::GAME.inputs[0], 2_500_000_000),
        any(ok_rivalschools_pak_builder::GAME.inputs[0], 480_000_000),
        SFEX3,
        TOSHINDEN2,
        ZERODIVIDE,
        BUDOKAI3,
        BUSHIDOBLADE2,
        DOA3,
        TAOFENG,
    ],
};
/// (its own builder makes the whole original game, which a match has no use for)
const SFEX3: Input = Input { id: "sfex3", name: "Street Fighter EX3", about: "PlayStation 2, USA (SLUS-20130).", bytes: 460_000_000, ..mkd::DISC };
const TOSHINDEN2: Input = Input {
    id: "toshinden2",
    name: "Battle Arena Toshinden 2",
    about: "PlayStation, USA (SLUS-00220).",
    choose: "Choose the .cue with its .bin tracks beside it, a .chd, or a .zip or .7z of the disc.",
    bytes: 645_000_000,
    ..mkd::DISC
};
const ZERODIVIDE: Input = Input {
    id: "zerodivide",
    name: "Zero Divide",
    about: "PlayStation, USA (SLUS-00183).",
    choose: "Choose the .cue with its .bin beside it, a .chd, or a .zip or .7z of the disc.",
    bytes: 500_000_000,
    ..mkd::DISC
};
const BUDOKAI3: Input = Input {
    id: "budokai3",
    name: "Dragon Ball Z: Budokai 3",
    about: "PlayStation 2, Europe (SLES-52730).",
    choose: "Choose an .iso, a .chd, or a .zip or .7z of the disc.",
    bytes: 1_020_000_000,
    ..mkd::DISC
};
const BUSHIDOBLADE2: Input = Input {
    id: "bushidoblade2",
    name: "Bushido Blade 2",
    about: "PlayStation, USA (SLUS-00663).",
    choose: "Choose the .cue with its .bin beside it, a .chd, or a .zip or .7z of the disc.",
    bytes: 200_000_000,
    ..mkd::DISC
};
const DOA3: Input = Input { id: "doa3", name: "Dead or Alive 3", about: "Xbox, USA.", choose: "Choose the Xbox disc image (.iso), or a .zip or .7z of it.", bytes: 1_006_000_000, ..mkd::DISC };
const TAOFENG: Input = Input {
    id: "taofeng",
    name: "Tao Feng: Fist of the Lotus",
    about: "Xbox, Europe.",
    choose: "Choose the Xbox disc image (.iso), or a .zip or .7z of it (it needs 8 GB for a while).",
    bytes: 690_000_000,
    ..mkd::DISC
};
/// What joins Tekken 3: no game to choose fighters of by itself.
const EXTRAS: [&str; 4] = [T2.id, T1.id, CS.id, ARCADE.id];

/// What a match never plays: the movies.
const NEVER: [(&str, &str); 7] = [("t3", "endings"), ("t3", "opening"), ("t3", "movies"), ("ttt", "endings"), ("ttt", "opening"), ("ttt", "movies"), ("t4", "movies")];
const MOVIES: [&str; 6] = ["video/", "packs/br1/movies/", "packs/br2/video/", "packs/br3/movies/", "packs/sc2/movie/", "packs/vf4/assets/video/"];

pub struct Crossfight;

impl PakBuilder for Crossfight {
    fn games(&self) -> &'static [Game] {
        &[GAME]
    }
    fn logic(&self) -> &'static [u8] {
        LOGIC
    }
    fn build(&self, game: &str, from: &Sources, job: &Job, out: &mut dyn Out) -> Result<()> {
        ensure!(game == GAME.id, "no game {game}");
        let has = |id: &str| from.contains_key(id);
        ensure!(from.keys().filter(|id| !EXTRAS.contains(&id.as_str())).count() > 1, "a match between games needs at least two of them");
        ensure!(has("t3") || !EXTRAS.iter().any(|id| has(id)), "Tekken 3's extras need its disc");
        ensure!(!has("br1") || has("br2"), "Bloody Roar's fighters use Bloody Roar 2's files: its disc too");
        // (every copy is opened before anything is converted)
        let disc = |id: &str| from.contains_key(id).then(|| job.disc(from, id)).transpose();
        let (tobal2, sc2, doa2, vf4) = (disc("tobal2")?, disc("sc2")?, disc("doa2")?, disc("vf4")?);
        let (mkd, lastbronx, ehrgeiz, garouden) = (disc("mkd")?, disc("lastbronx")?, disc("ehrgeiz")?, disc("garouden")?);
        let (t5, kofmi2, sfex3, rivalschools) = (disc("t5")?, disc("kofmi2")?, disc("sfex3")?, disc("rivalschools")?);
        let (toshinden2, zerodivide, budokai3) = (disc("toshinden2")?, disc("zerodivide")?, disc("budokai3")?);
        let (bushidoblade2, doa3, taofeng) = (disc("bushidoblade2")?, disc("doa3")?, disc("taofeng")?);
        let t1 = disc("t1")?;
        let tekken = Tekken::open(from, job)?;
        let bloody_roar = BloodyRoar::open(from, job)?;

        let pak = Pak::new(&GAME, LOGIC, job, out)?;
        let files = Without { inner: &pak, left_out: &|path| MOVIES.iter().any(|m| path.starts_with(m)) };
        let folder = |id: &str| Sub { inner: &files, prefix: format!("packs/{id}") };
        // (the short ones first: what is wrong with one is told soon)
        if let Some(disc) = &tobal2 {
            let to = folder("tobal2");
            ok_tobal2_converter::play::from_disc(disc, |name, data| to.write(name, data)).context("Tobal 2")?;
        }
        bloody_roar.convert(job, &files, &|id| match id {
            "br1" => "packs/br1/",
            "br2" => "packs/br2/",
            _ => "packs/br3/",
        })?;
        if let Some(disc) = &sc2 {
            let (to, mut iso) = (folder("sc2"), Iso::open(disc.data()?)?);
            let pack = ok_soulcalibur2_converter::pack::Pack::open(&mut iso).context("Soulcalibur II")?;
            pack.extract(&mut iso, |_, name, data| to.write(name, data), job.log)?;
        }
        if let Some(disc) = &doa2 {
            ok_doa2_converter::pack::convert_disc(disc, &folder("doa2"), job.log).context("Dead or Alive 2")?;
        }
        if let Some(disc) = vf4 {
            ok_vf4_converter::pack::convert_disc(&job.ctx(&folder("vf4")), disc).context("Virtua Fighter 4")?;
        }
        if let Some(disc) = &mkd {
            mkd::convert(disc, job, &folder("mkd")).context("Mortal Kombat: Deception")?;
        }
        if let Some(disc) = &lastbronx {
            ok_lastbronx_pak_builder::convert(disc, job, &folder("lastbronx"), &|name| !name.starts_with("movies/")).context("Last Bronx")?;
        }
        if let Some(disc) = &ehrgeiz {
            // (without its menus and the arcade's own arenas; it reads its models again, which the pak cannot)
            let wanted = |name: &str| {
                !name.starts_with("images/title_") && name != ok_ehrgeiz_pak_builder::roster::MENU_MUSIC && (!name.starts_with("arenas/") || name.ends_with("b.glb") || name.ends_with("_15.glb"))
            };
            ok_ehrgeiz_pak_builder::convert(disc.data()?, job, &job.folder("others/packs/ehrgeiz"), &wanted).context("Ehrgeiz")?;
        }
        if let Some(disc) = &garouden {
            // (without its menus; it draws portraits from its fighters again, which the pak cannot read)
            let menu = |name: &str| name.starts_with("models/other/") || ["m01_", "m02_"].iter().any(|m| name.starts_with(&format!("music/{m}")));
            ok_garouden_pak_builder::convert(disc, job, &job.folder("others/packs/garouden"), &|name| !menu(name)).context("Garouden Breakblow")?;
        }
        if let Some(disc) = &t5 {
            ok_tekken5_pak_builder::convert(disc.data()?, job, &job.folder("others/packs/t5")).context("Tekken 5")?;
        }
        if let Some(disc) = &kofmi2 {
            ok_kofmi2_pak_builder::convert(disc, job, &job.folder("others/packs/kofmi2"), &[]).context("KOF: Maximum Impact 2")?;
        }
        if let Some(disc) = &sfex3 {
            // (the converter names its files as a pak of its own has them)
            let name = |name: &str| Some(name.strip_prefix("assets/").unwrap_or(name).to_string());
            let to = job.folder("others/packs/sfex3");
            ok_sfex3_converter::pack::convert(&job.ctx(&Renamed { to: &to, name: &name }), &mut Iso::open(disc.data()?)?, "", &[]).context("Street Fighter EX3")?;
        }
        if let Some(disc) = &rivalschools {
            ok_rivalschools_pak_builder::convert(disc, job, &job.folder("others/packs/rivalschools"), true).context("Rival Schools")?;
        }
        if let Some(disc) = &toshinden2 {
            // (what a match shows and plays: neither the disc's own files nor its menus, movies and endings)
            const WANTED: [&str; 9] = [
                "manifest.json",
                "models/fighters/",
                "models/arenas/",
                "textures/fighters/",
                "textures/arenas/",
                "textures/effects/",
                "textures/sheets/effect0.png",
                "textures/sheets/pselect.png",
                "music/track_",
            ];
            let sound = |name: &str| name.starts_with("sounds/comse/") || name.starts_with("sounds/") && ["_f/", "_v/"].iter().any(|b| name.contains(b));
            let name = |name: &str| (WANTED.iter().any(|w| name.starts_with(w)) || sound(name)).then(|| name.to_string());
            let to = job.folder("others/packs/toshinden2");
            ok_toshinden2_converter::pack::convert(&job.ctx(&Renamed { to: &to, name: &name }), disc).context("Toshinden 2")?;
        }
        if let Some(disc) = &zerodivide {
            // (what a match shows and plays)
            const WANTED: [&str; 11] = [
                "manifest.json",
                "arenas/",
                "fighters/",
                "images/sysall_02_",
                "images/systim_01_pal01",
                "images/systim_01_pal04",
                "music/bgm1_",
                "music/bgm2_00",
                "music/bgm2_01",
                "rules/",
                "sounds/effect_",
            ];
            let part = |name: &str| ["_translucent", "_shadow", "_parts"].iter().any(|p| name.contains(p));
            let name = |name: &str| (WANTED.iter().any(|w| name.starts_with(w)) && !part(name)).then(|| name.to_string());
            let to = job.folder("others/packs/zerodivide");
            ok_zero_divide_pak_builder::convert(disc, job, &Renamed { to: &to, name: &name }, true).context("Zero Divide")?;
        }
        if let Some(disc) = budokai3 {
            let wanted = |name: &str| match name.strip_prefix("pictures/") {
                Some(p) => ["ball", "beam", "bust_", "glow", "ring", "aura", "smoke", "spark", "stage_"].iter().any(|w| p.starts_with(w)),
                // (the songs of its title and menus)
                None => !matches!(name, "music/123.flac" | "music/124.flac"),
            };
            let name = |name: &str| wanted(name).then(|| name.to_string());
            let to = job.folder("others/packs/budokai3");
            let disc = ok_budokai3_pak_builder::Disc::open(&disc)?;
            ok_budokai3_pak_builder::convert(&disc, job, &Renamed { to: &to, name: &name }, true).context("Budokai 3")?;
        }
        if let Some(disc) = &bushidoblade2 {
            ok_bushido_blade2_pak_builder::convert(disc, job, &job.folder("others/packs/bushidoblade2"), true).context("Bushido Blade 2")?;
        }
        if let Some(disc) = &doa3 {
            // (of the pictures only the faces, the arenas' and the effects')
            let wanted = |name: &str| name.split_once("/pictures/").is_none_or(|(_, p)| ["chr", "stg", "effects"].iter().any(|w| p.starts_with(w)));
            let name = |name: &str| wanted(name).then(|| name.to_string());
            let to = job.folder("others/packs/doa3");
            ok_doa3_pak_builder::convert(disc, job, &Renamed { to: &to, name: &name }, &["movies"]).context("Dead or Alive 3")?;
        }
        if let Some(disc) = &taofeng {
            // (what a match shows and plays: neither its own game's sounds nor its title's)
            const LEFT_OUT: [&str; 5] = ["sfx/", "shouts/", "pictures/title.png", "pictures/logo.png", "music/dm_fightsongx02.flac"];
            let name = |name: &str| (!LEFT_OUT.iter().any(|l| name.starts_with(l))).then(|| name.to_string());
            let to = job.folder("others/packs/taofeng");
            ok_tao_feng_pak_builder::convert(disc, job, &Renamed { to: &to, name: &name }, true).context("Tao Feng")?;
        }
        if let Some(disc) = &t1 {
            arena_songs(disc, job, &job.folder("others/audio/music")).context("Tekken's music")?;
        }
        if has("ttt") {
            tekken.tag(job, &job.folder("others/packs/ttt"), &NEVER)?;
        }
        if has("t4") {
            tekken.tekken4(job, &job.folder("others/packs/t4"), &NEVER)?;
        }
        pak.take(&job.folder("others"))?;
        // (Tekken 3's files are the pak's own; each other game has its folder)
        if has("t3") {
            tekken.tekken3(job, &NEVER)?;
            for layer in TEKKEN_3 {
                let files = job.folder(layer);
                files.remove_all("video")?;
                pak.take(&files)?;
            }
        }
        pak.finish()
    }
}

/// The songs of the first Tekken's arenas, from the first of its two soundtracks, by the numbers its arenas have in
/// Tekken 3.
fn arena_songs(disc: &Disc, job: &Job, to: &dyn Vfs) -> Result<()> {
    let mut source = ps1::Source { data: Box::new(disc.data()?.clone()), cdda: vec![] };
    let program = exe::Exe::read(&mut source.files()?)?;
    let mut songs = BTreeMap::new();
    for track in disc.tracks.iter().filter(|t| t.audio && !t.is_empty()) {
        let plays = exe::track_name(&program, track.number)?;
        if let Some(arena) = exe::STAGES.iter().position(|s| plays == format!("{s} (set 1)")) {
            songs.insert(format!("music/track{:02}.flac", track.number), format!("t1_{}.flac", 90 + arena));
            source.cdda.push((track.number, Box::new(track.clone())));
        }
    }
    export_media::run(&job.ctx(&Renamed { to, name: &|name| songs.get(name).cloned() }), &source, "", &["music"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::bail;
    use ok_converter_common::disc::StdFolder;
    use ok_pak_common::builder::{Files, Source};

    fn refused(ids: &[&str]) -> String {
        let file = || Source { files: Files::Image { folder: Box::new(StdFolder(".".into())), name: "Cargo.toml".into() }, skip: Vec::new() };
        let from: Sources = ids.iter().map(|id| (id.to_string(), file())).collect();
        let work = ok_converter_common::io::StdFs("nowhere".into());
        let job = Job { log: &|line| panic!("{line}"), cancelled: &|| false, work: &work, scratch: &|| bail!("no archive here"), jobs: 1, written: &Default::default() };
        Crossfight.build(GAME.id, &from, &job, &mut std::io::Cursor::new(Vec::new())).unwrap_err().to_string()
    }

    #[test]
    fn a_wrong_choice_is_told_before_anything_is_converted() {
        assert!(refused(&["mkd"]).contains("at least two"));
        assert!(refused(&["lastbronx"]).contains("at least two"));
        assert!(refused(&["ehrgeiz"]).contains("at least two"));
        assert!(refused(&["garouden"]).contains("at least two"));
        assert!(refused(&["t5"]).contains("at least two"));
        assert!(refused(&["kofmi2"]).contains("at least two"));
        assert!(refused(&["sfex3"]).contains("at least two"));
        assert!(refused(&["rivalschools"]).contains("at least two"));
        assert!(refused(&["toshinden2"]).contains("at least two"));
        assert!(refused(&["budokai3"]).contains("at least two"));
        assert!(refused(&["bushidoblade2"]).contains("at least two"));
        assert!(refused(&["doa3"]).contains("at least two"));
        assert!(refused(&["taofeng"]).contains("at least two"));
        assert!(refused(&["zerodivide"]).contains("at least two"));
        assert!(refused(&["mkd", "t2"]).contains("at least two"));
        assert!(refused(&["vf4"]).contains("at least two"));
        assert!(refused(&["t3", "t2"]).contains("at least two"));
        assert!(refused(&["t3", "t1"]).contains("at least two"));
        assert!(refused(&["vf4", "doa2", "t1"]).contains("Tekken 3"));
        assert!(refused(&["vf4", "doa2", "t2"]).contains("Tekken 3"));
        assert!(refused(&["vf4", "br1"]).contains("Bloody Roar 2"));
    }
}
