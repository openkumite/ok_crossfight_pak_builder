//! The public height table doubles as the pack regression fixture. It is test data only.
use super::*;
use std::collections::BTreeMap;

struct Profile {
    title: &'static str,
    other: &'static str,
    source: &'static str,
    low: f32,
    high: f32,
}

fn read_profiles() -> Result<BTreeMap<(&'static str, &'static str), Profile>> {
    let doc = include_str!("../../../docs/fighter-heights.md");
    let mut rows = BTreeMap::new();
    for line in doc.lines().filter(|line| line.starts_with("| `")) {
        let cells: Vec<_> = line.trim_matches('|').split('|').map(str::trim).collect();
        let [game, name, title, other, pose, ends, source] = cells[..] else { bail!("invalid height row: {line}") };
        let key = (game.trim_matches('`'), name);
        assert!(crate::rules::registry::titles().any(|g| g.kind() == key.0) && !name.is_empty(), "{line}");
        let cm = |s: &str| s.parse::<f32>().ok().filter(|x| x.is_finite() && *x > 0.).with_context(|| format!("invalid cm in {line}"));
        for value in [title, other, ends] {
            if value != "—" {
                cm(value)?;
            }
        }
        // Cite the material checked even when a publisher omits the height.
        assert!(source.contains("]["), "missing source in {line}");
        for link in source.split("][").skip(1) {
            let (id, _) = link.split_once(']').with_context(|| format!("incomplete reference in {line}"))?;
            assert!(doc.contains(&format!("\n[{id}]: https://")), "missing reference for {line}");
        }
        let (low, high) = pose.split_once('–').unwrap_or((pose, pose));
        let profile = Profile { title, other, source, low: cm(low)?, high: cm(high)? };
        assert!(profile.low <= profile.high && rows.insert(key, profile).is_none(), "invalid range or duplicate: {line}");
    }
    Ok(rows)
}

#[test]
fn height_sources_cover_every_title() -> Result<()> {
    let rows = read_profiles()?;
    for game in crate::rules::registry::titles() {
        assert!(rows.keys().any(|(id, _)| *id == game.kind()), "missing height checks for {game:?}");
    }
    Ok(())
}

#[test]
#[ignore = "needs all converted packs in OPENKUMITE_ASSETS and a GPU"]
fn crossover_roster_stature() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let renderer = Renderer { size: [320., 180.] };
    let loader = Loader { root: &root, renderer: &renderer, vf_stage: None, floor: None, floor_y: 0., br3: false, cage: false, audio: false };
    let menu = crate::selector::menu(&root);
    assert_eq!(menu.games.len(), crate::rules::registry::titles().count());
    let mut profiles = read_profiles()?;
    let mut changed = vec![];
    for game in &menu.games {
        let dummy = if game.game == Title::Ttt { "vf4:AKI" } else { "ttt:paul" };
        let mut partner = Some(loader.player(&Choice::parse(dummy)?, false)?.0);
        let mut bout: Option<Match> = None;
        for entry in &game.fighters {
            let key = (game.game.kind(), entry.label.as_str());
            let profile = profiles.remove(&key).with_context(|| format!("check official height sources for {key:?} and update docs/fighter-heights.md"))?;
            let (mut low, mut high) = (f32::INFINITY, 0.0_f32);
            for id in &entry.choices {
                let (fighter, _body, _) = loader.player(&Choice::parse(id)?, false).with_context(|| id.clone())?;
                let m = match &mut bout {
                    Some(m) => {
                        m.replace(0, fighter);
                        m
                    }
                    None => bout.insert(Match::new([fighter, partner.take().context("missing opponent")?], None, false)),
                };
                let [hip, head, right, left, ..] = m.presentation_joints(0);
                // A head/ankle span in a live stance can be short (Gon, deep
                // crouches). Check the scale and skeleton, not a profile height.
                let span = if let Fighter::Tobal(guest) = &m.fighters[0]
                    && guest.actor.pick.slot >= tobal2_pak::rules::fight::QUEST_START
                {
                    // Winged and limbless creatures have no homologous ankle/head span.
                    let (a, b) = guest.creature_extent().context("missing creature mesh")?;
                    assert!(a.is_finite() && b.is_finite() && a.cmplt(b).all(), "{id}: {a:?}..{b:?}");
                    let extent = b.y - a.y;
                    // (a wyvern with its wings up is close to nine metres)
                    assert!((0.1..9.0).contains(&extent), "{id}: {extent} m");
                    extent
                } else {
                    let span = head.y - (right.y + left.y) * 0.5;
                    // (a beast on four legs holds its head as low as its hips)
                    let beast = matches!(&m.fighters[0], Fighter::Native(b) if b.beast());
                    assert!((0.4..2.5).contains(&span) && hip.y > left.y.min(right.y) && (beast || head.y > hip.y), "{id}: {span} m");
                    span
                };
                low = low.min(span * 100.);
                high = high.max(span * 100.);
            }
            println!("{} {} | title {} cm | other {} cm | pose {low:.1}–{high:.1} cm | {}", key.0, key.1, profile.title, profile.other, profile.source);
            // The table records both endpoints to 1 mm. Compare like measurements only.
            for (actual, expected) in [(low, profile.low), (high, profile.high)] {
                if (actual - expected).abs() > 0.1 {
                    changed.push(format!("{key:?} pose span {actual:.2} cm, expected {expected} cm"));
                }
            }
        }
    }
    ensure!(changed.is_empty(), "Review the rig and profile before updating the baseline:\n{}", changed.join("\n"));
    ensure!(profiles.is_empty(), "height rows without a picker entry: {:?}", profiles.keys());
    Ok(())
}

/// Tekken 4's spheres sit on the struck one's own feet, knees, elbows, head and hips, whoever he is.
#[test]
#[ignore = "needs all converted packs in OPENKUMITE_ASSETS"]
fn struck_fighters_carry_their_volumes() -> Result<()> {
    use ok_pak_common::rig::Joint::*;
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let renderer = Renderer { size: [320., 180.] };
    let loader = Loader { root: &root, renderer: &renderer, vf_stage: None, floor: None, floor_y: 0., br3: false, cage: false, audio: false };
    let body = tekken::t4::T4Fight::load(&root.join("packs/t4/assets"), [9, 9], [1, 1], None, Arc::new(vec![]))?;
    let mut wrong = vec![];
    for id in ["sc2:15:1", "doa2:kasumi:00", "tobal2:0:1", "t3:3:1", "vf4:AKI:1", "br1:FOX:1", "br3:GAD:1"] {
        let load = |id| -> Result<_> { Ok(loader.player(&Choice::parse(id)?, false)?.0) };
        let mut m = Match::new([load(id)?, load("t4:Paul:1")?], None, false);
        m.set_world(Some(&body), &[]);
        m.phase = CrossPhase::Fight;
        let (joints, hurt) = m.tossed(0);
        for (k, j) in [(0, FootR), (1, FootL), (4, KneeR), (5, KneeL), (6, ElbowR), (7, ElbowL), (8, Head), (11, Hips)] {
            // (the hips' and the head's sit up to 12 cm over their joints)
            if let Some((_, p)) = joints.iter().find(|b| b.0 == j)
                && hurt[k].to.distance(*p) > 0.15
            {
                wrong.push(format!("{id} {j:?} {:.2} m", hurt[k].to.distance(*p)));
            }
        }
    }
    ensure!(wrong.is_empty(), "{wrong:?}");
    Ok(())
}

/// His rest pose is made up of his bones: a wrong one would show him larger or smaller than he is.
#[test]
#[ignore = "needs the converted Tobal 2 pack in OPENKUMITE_ASSETS"]
fn chujis_rest_pose_has_his_height() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let renderer = Renderer { size: [320., 180.] };
    let loader = Loader { root: &root, renderer: &renderer, vf_stage: None, floor: None, floor_y: 0., br3: false, cage: false, audio: false };
    let fighter = loader.player(&Choice::parse("tobal2:0:1")?, false)?.0;
    let k = size::of(Title::Tobal2, "CHUJI", fighter.rig(0));
    ensure!((0.97..1.05).contains(&k), "shown {k} times his own size");
    Ok(())
}

/// Every fighter's bones, joint to joint whatever the stance: legs, trunk and neck, beside the published height.
#[test]
#[ignore = "needs all converted packs in OPENKUMITE_ASSETS; OK_GAME picks one"]
fn crossover_roster_bones() -> Result<()> {
    use ok_pak_common::rig::Joint::*;
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let only = std::env::var("OK_GAME").ok();
    let renderer = Renderer { size: [320., 180.] };
    let loader = Loader { root: &root, renderer: &renderer, vf_stage: None, floor: None, floor_y: 0., br3: false, cage: false, audio: false };
    let profiles = read_profiles()?;
    for game in crate::selector::menu(&root).games.iter().filter(|g| only.as_deref().is_none_or(|o| o == g.game.kind())) {
        for entry in &game.fighters {
            let (fighter, _body, _) = loader.player(&Choice::parse(&entry.choices[0])?, false)?;
            let p = &profiles[&(game.game.kind(), entry.label.as_str())];
            let Some(rig) = fighter.rig(0) else {
                println!("BONES {} | {} | no rig", game.game.kind(), entry.label);
                continue;
            };
            let at = |j| rig.slot(j).and_then(|i| rig.bind.get(i)).map(|m| m.w_axis.truncate());
            let len = |a, b| at(a).zip(at(b)).map_or(f32::NAN, |(a, b)| a.distance(b) * 100.);
            let hip = at(ThighL).zip(at(ThighR)).map(|(a, b)| a.midpoint(b));
            // Crown over the head joint and sole under the ankle, of the bind mesh, where it is at hand.
            let mesh: Vec<Vec3> = match &fighter {
                Fighter::Tekken(_, g) => g.bodies[0].character.vertices.iter().map(|v| Vec3::from(v.pos) / tekken::UNITS).collect(),
                Fighter::Tekken4(g) => g.characters[0].vertices.iter().map(|v| Vec3::from(v.pos) / tekken::UNITS * g.crossover_scale()).collect(),
                Fighter::Doa(_, c) => c.vertices.iter().map(|v| Vec3::from(v.pos)).collect(),
                _ => vec![],
            };
            let ends = at(Head).zip(at(FootL)).filter(|_| !mesh.is_empty()).map(|(h, f)| {
                let near = |c: Vec3, r: f32| mesh.iter().filter(move |p| p.distance(c) < r && (p.x - c.x).abs() < 0.12 && (p.z - c.z).abs() < 0.12).map(|p| p.y - c.y).collect::<Vec<_>>();
                (near(h, 0.45).into_iter().fold(f32::MIN, f32::max) * 100., near(f, 0.3).into_iter().fold(f32::MAX, f32::min) * 100.)
            });
            let trunk = hip.zip(at(Head)).map_or(f32::NAN, |(a, b)| a.distance(b) * 100.);
            println!(
                "BONES {} | {} | {} | {} | {:.1} | {:.1} | {:.1} | {ends:.1?} | y {:.3}",
                game.game.kind(),
                entry.label,
                p.title,
                p.other,
                len(ThighL, KneeL),
                len(KneeL, FootL),
                trunk,
                fighter.position().y
            );
        }
    }
    Ok(())
}

/// Whoever stands before another looks them in the eye, whatever their games.
#[test]
#[ignore = "needs all converted packs in OPENKUMITE_ASSETS"]
fn everybody_looks_at_whom_they_fight() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let games = crate::selector::menu(&root).games;
    let some: Vec<_> = games.iter().flat_map(|g| g.fighters.iter().step_by((g.fighters.len() / 3).max(1)).map(|f| (g.game, &f.choices[0]))).collect();
    let look = |(game, choice): &(Title, &String)| -> Result<Option<f32>> {
        let renderer = Renderer { size: [320., 180.] };
        let loader = Loader { root: &root, renderer: &renderer, vf_stage: None, floor: None, floor_y: 0., br3: false, cage: false, audio: false };
        let load = |id: &str| -> Result<_> { Ok(loader.player(&Choice::parse(id)?, false)?.0) };
        let mut m = Match::new([load(choice)?, load(if *game == Title::T4 { "t3:3:1" } else { "t4:Paul:1" })?], None, false);
        let mut feet = crate::rules::FootPlacement::default();
        for _ in 0..150 {
            m.step(Default::default());
            feet.update(&m, None);
        }
        Ok(feet.eyes(&m, 0))
    };
    let wrong: Vec<_> = std::thread::scope(|s| {
        let (some, look) = (&some, &look);
        let hands: Vec<_> = (0..4)
            .map(|n| {
                s.spawn(move || some.iter().skip(n).step_by(4).map(|one| (one.1, look(one))).filter(|(_, miss)| !matches!(miss, Ok(Some(m)) if *m < 15.)).map(|w| format!("{w:?}")).collect::<Vec<_>>())
            })
            .collect();
        hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    ensure!(wrong.is_empty(), "{wrong:#?}");
    Ok(())
}

/// Anybody can be thrown by, and stagger as, a fighter of another game: put into the stance of another, they stand and
/// look the way that one does.
#[test]
#[ignore = "needs all converted packs in OPENKUMITE_ASSETS"]
fn everybody_takes_anothers_stance_the_right_way_round() -> Result<()> {
    use ok_pak_common::rig::{Joint::*, Rig};
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let renderer = Renderer { size: [320., 180.] };
    let loader = Loader { root: &root, renderer: &renderer, vf_stage: None, floor: None, floor_y: 0., br3: false, cage: false, audio: false };
    let load = |id: &str| -> Result<_> { Ok(loader.player(&Choice::parse(id)?, false)?.0) };
    // from one side to the other of the shoulders and of the hips, and where the head's front and crown are
    let ways = |rig: &Rig, pose: &[glam::Mat4]| -> Option<[Vec3; 4]> {
        let at = |j| Some(pose[rig.slot(j)?].w_axis.truncate());
        let rest = |j| Some(rig.bind[rig.slot(j)?].w_axis.truncate());
        let up = (rest(Head)? - rest(Hips)?).normalize();
        let front = (rest(ThighR)? - rest(ThighL)?).cross(up);
        let head = rig.slot(Head)?;
        let now = |v: Vec3| pose[head].transform_vector3(rig.bind[head].inverse().transform_vector3(v)).normalize_or_zero();
        Some([(at(ArmR)? - at(ArmL)?).normalize(), (at(ThighR)? - at(ThighL)?).normalize(), now(front), now(up)])
    };
    let mut wrong = vec![];
    for g in &crate::selector::menu(&root).games {
        for f in g.fighters.iter().step_by((g.fighters.len() / 3).max(1)) {
            let m = Match::new([load(&f.choices[0])?, load(if g.game == Title::T4 { "t3:3:1" } else { "t4:Paul:1" })?], None, false);
            let [one, by] = &m.fighters;
            let (theirs, pose) = (by.rig(0).context("no rig")?, by.pose(0));
            let Some(own) = one.rig(0) else { continue };
            let (Some(a), Some(b)) = (ways(&own, &own.map_limbs(&theirs, &pose)), ways(&theirs, &pose)) else { continue };
            let off = [0, 1, 2, 3].map(|k| a[k].angle_between(b[k]).to_degrees().round());
            // and where they really look in a stance of their own, which the rest pose has to agree with
            let stands = ways(&own, &one.pose(0)).context("no stance")?;
            let ahead = [stands[2].dot(m.views[0].forward), stands[3].y];
            println!("WAY {:26} {off:?} {ahead:.2?}", f.choices[0]);
            if off.iter().any(|o| *o > 35.) || ahead.iter().any(|a| *a < 0.4) {
                wrong.push(f.choices[0].clone());
            }
        }
    }
    ensure!(wrong.is_empty(), "{wrong:?}");
    Ok(())
}
