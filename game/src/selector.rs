//! Read display names and available costumes on entering the picker. The
//! selection uses exactly the same game identifiers as command-line launches.
use super::{load::assets, *};
use crate::picker::{Character, Menu, Roster as Selection};
use serde_json::Value;

fn read(path: &Path) -> Value {
    kumite_fs::read(path).ok().and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default()
}
/// The arenas of Tekken 3 or Tekken Tag Tournament. What joins Tekken 3 (the first two games, Counter-Strike) lists its
/// own only in the rules' data.
pub(crate) fn tekken_arenas(dir: &Path, title: Title) -> Vec<Value> {
    let Value::Array(mut all) = read(&dir.join("stages/index.json")) else { return vec![] };
    if title == Title::T3 {
        let more = read(&dir.join("gamedata/stages.json"));
        let own = all.len();
        for s in more["stages"].as_array().into_iter().flatten() {
            if !all[..own].iter().any(|a| a["id"] == s["id"]) {
                all.push(s.clone());
            }
        }
    }
    all
}
/// After the names of Tekken 2's fighters.
const T2: &str = " (T2)";
/// Whom one meets only in a game's quest or story: they stand behind one icon.
fn extra(game: Title, place: usize, label: &str) -> bool {
    match game {
        // (after the cast and its two bosses, Nork and Mark)
        Title::Tobal2 => place > 13,
        Title::BushidoBlade2 => place > 19,
        Title::Garouden => label.contains("(ANOTHER") || ["ROGUE", "JIU-JITSU-KA", "YA-KU-ZA", "CHIN-PI-RA", "JUDO-KA", "BUNKERD", "KENPO-KA"].contains(&label),
        Title::T3 => label.ends_with(T2),
        _ => false,
    }
}
/// Everything in the pak: it has no other game's saves, so nothing is locked.
pub(crate) fn menu(root: &Path) -> Menu {
    let mut games = Vec::new();
    let mut stages = Vec::new();
    for title in crate::rules::registry::titles() {
        let dir = assets(root, title);
        if !load::installed(root, title) {
            continue;
        }
        let id = title.kind();
        let manifest = read(&root.join("packs").join(id).join("manifest.json"));
        let mut fighters = Vec::new();
        let mut add = |label: &str, choices: Vec<String>| {
            if !choices.is_empty() {
                fighters.push(Character { label: label.into(), choices });
            }
        };
        match title {
            Title::Sc2 => {
                use soulcalibur2_pak::rules::{data, STAGES};
                let Ok(names) = data::roster(&dir) else { continue };
                for (i, name) in names.iter().enumerate() {
                    if sc2::roster::available(i, true) {
                        add(name, (1..=sc2::costume_count(&dir, i)).map(|n| format!("{id}:{i}:{n}")).collect());
                    }
                }
                for number in STAGES {
                    if kumite_fs::exists(&dir.join(format!("olk/3-{number}.bin"))) {
                        stages.push((format!("SOULCALIBUR II · Arena {number}"), format!("{id}:{number}")));
                    }
                }
            }
            Title::Mkd => {
                for (code, _, label) in mkd_catalog::FIGHTERS {
                    let outfits = ["", "_alt"]
                        .iter()
                        .enumerate()
                        .filter(|(_, suffix)| kumite_fs::exists(&dir.join(format!("{code}{suffix}/costume.glb"))))
                        .map(|(n, _)| format!("mkd:{code}:{}", n + 1))
                        .collect();
                    add(label, outfits);
                }
                for (stage, _, label, _) in mkd_catalog::STAGES {
                    if kumite_fs::exists(&dir.join(format!("{stage}/background.glb"))) {
                        stages.push((format!("MKD · {label}"), format!("mkd:{stage}")));
                    }
                }
            }
            Title::LastBronx => {
                let Ok(catalog) = crate::lastbronx::catalog(&dir) else { continue };
                for (name, f) in lastbronx_pak::NAMES.iter().zip(&catalog.fighters) {
                    add(name, (1..=f.models.len()).map(|n| format!("{id}:{}:{n}", crate::norm(name))).collect());
                }
                for (n, a) in catalog.arenas.iter().enumerate() {
                    stages.push((format!("LAST BRONX · {}", a.name), format!("{id}:{}", n + 1)));
                }
            }
            Title::Tobal2 => {
                let Ok(roster) = tobal2_pak::rules::fight::catalog(&dir) else { continue };
                for (slot, ch) in roster.iter().enumerate() {
                    let last = if ch.models[0] == ch.models[1] { 1 } else { 2 };
                    add(&ch.name, (1..=last).map(|n| format!("{id}:{slot}:{n}")).collect());
                }
                for n in tobal2_pak::rules::quest::STAGES {
                    if kumite_fs::exists(&dir.join(format!("raw/{n:04}.bin"))) {
                        stages.push((format!("TOBAL 2 · Arena {n}"), format!("{id}:{n}")));
                    }
                }
            }
            Title::T3 | Title::Ttt => {
                if !kumite_fs::exists(&dir.join("gamedata/roster.json")) {
                    continue;
                }
                let roster = Roster::load(&dir.join("gamedata"));
                for c in &roster.characters {
                    // (Tekken 2's, who join Tekken 3: many are in both)
                    let label = if c.prefix == "t2" { format!("{}{T2}", c.name) } else { c.name.clone() };
                    if c.prefix.is_empty() || c.prefix == "t2" {
                        add(&label, (1..=c.costumes.len()).map(|n| format!("{id}:{}:{n}", c.id)).collect());
                    }
                }
                for s in tekken_arenas(&dir, title) {
                    // (Tekken 3's without a backdrop: Tekken Force's streets, no arenas)
                    if title == Title::T3 && s["backdrop"] == false {
                        continue;
                    }
                    let game = match s["source"].as_str().unwrap_or_default() {
                        _ if title == Title::Ttt => "TAG",
                        from if from.starts_with("Tekken, ") => "T1",
                        from if from.starts_with("Tekken 2 ") => "T2",
                        from if from.starts_with("Counter-Strike ") => "CS",
                        _ => "T3",
                    };
                    if let (Some(n), Some(name)) = (s["id"].as_u64(), s["name"].as_str()) {
                        stages.push((format!("{game} · {name}"), format!("{id}:{n}")));
                    }
                }
            }
            Title::T4 => {
                for f in manifest["fighters"].as_array().into_iter().flatten() {
                    if let (Some(name), Some(index)) = (f["name"].as_str(), f["id"].as_u64()) {
                        let Ok(bytes) = kumite_fs::read(&dir.join(format!("t4/fighters/{index:02}.json"))) else { continue };
                        let Ok(fields) = serde_json::from_slice::<std::collections::BTreeMap<&str, &serde_json::value::RawValue>>(&bytes) else { continue };
                        let Some(costumes) = fields.get("costumes").and_then(|v| serde_json::from_str(v.get()).ok()) else { continue };
                        let list = tekken_sim::t4::MoveList { costumes, ..Default::default() };
                        let mut seen = HashSet::new();
                        add(name, (1..=4).filter(|&n| seen.insert(tekken::t4::costume(&list, index as usize, n, None))).map(|n| format!("t4:{name}:{n}")).collect());
                    }
                }
                for (n, name) in ttt::t4_arenas(&dir) {
                    stages.push((format!("T4 · {name}"), format!("t4:{n}")));
                }
            }
            Title::Vf4 => {
                for f in manifest["fighters"].as_array().into_iter().flatten() {
                    if let Some(code) = f["dir"].as_str() {
                        add(f["name"].as_str().unwrap_or(code), (1..=f["costumes"].as_array().map_or(0, Vec::len)).map(|n| format!("vf4:{code}:{n}")).collect());
                    }
                }
                for s in manifest["stages"].as_array().into_iter().flatten() {
                    if let Some(code) = s["code"].as_str() {
                        stages.push((format!("VF4 · {}", s["name"].as_str().unwrap_or(code)), format!("vf4:{code}")));
                    }
                }
            }
            Title::Doa2 => {
                for (name, prefix, _, display) in doa2_pak::bout::ROSTER {
                    let choices = manifest["fighters"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|s| {
                            let code = s.as_str()?;
                            let n = code.strip_prefix(prefix)?.parse::<u8>().ok()?;
                            kumite_fs::exists(&dir.join(format!("models/char/{code}.glb"))).then(|| format!("doa2:{name}:{n:02}"))
                        })
                        .collect();
                    add(display, choices);
                }
                stages.extend(cage::offered(&dir).into_iter().map(|n| (format!("DOA2 · {}", cage::name(n)), format!("doa2:stage{n:02}"))));
            }
            Title::Br3 => {
                stages.extend(beast_arena::offered(&dir, title).into_iter().map(|(c, n)| (format!("BR3 · {n}"), format!("br3:{c}"))));
                for f in manifest["fighters"].as_array().into_iter().flatten() {
                    if let Some(code) = f["code"].as_str() {
                        add(f["name"].as_str().unwrap_or(code), (1..=3).map(|n| format!("br3:{code}:{n}")).collect());
                    }
                }
            }
            Title::Br1 | Title::Br2 => {
                if !kumite_fs::exists(&assets(root, Title::Br2).join("engine/tables.okt")) {
                    continue;
                }
                stages.extend(beast_arena::offered(&dir, title).into_iter().map(|(c, n)| (format!("{} · {n}", id.to_uppercase()), format!("{id}:{c}"))));
                let list = if title == Title::Br1 { "fighters" } else { "characters" };
                for f in manifest[list].as_array().into_iter().flatten() {
                    if let Some(code) = f["code"].as_str() {
                        add(f["name"].as_str().unwrap_or(code), (1..=f["costumes"].as_array().map_or(0, Vec::len)).map(|n| format!("{id}:{code}:{n}")).collect());
                    }
                }
            }
            _ => {
                let Some(Ok((names, arenas))) = native::of(title).map(|p| p.roster(&dir)) else { continue };
                for (name, costumes) in names {
                    add(&name, (1..=costumes).map(|n| format!("{id}:{}:{n}", crate::norm(&name))).collect());
                }
                let game = title.name().to_uppercase();
                stages.extend((1..).zip(arenas).map(|(n, name)| (format!("{game} · {name}"), format!("{id}:{n}"))));
            }
        }
        if !fighters.is_empty() {
            games.push(Selection { game: title, main: fighters.len(), fighters });
        }
    }
    for r in &mut games {
        let (known, extra): (Vec<_>, Vec<_>) = std::mem::take(&mut r.fighters).into_iter().enumerate().partition(|(i, f)| !extra(r.game, *i, &f.label));
        r.main = known.len();
        r.fighters = known.into_iter().chain(extra).map(|(_, f)| f).collect();
    }
    Menu::new(games, stages).with_art(root).at_home()
}

#[test]
fn tekken_2s_fighters_wait_behind_one_icon() {
    assert!(extra(Title::T3, 31, &format!("Devil{T2}")) && !extra(Title::T3, 3, "King"));
}

#[test]
fn what_joins_tekken_3_adds_its_arenas() {
    let dir = std::env::temp_dir().join(format!("crossfight_arenas_{}", std::process::id()));
    let file = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    file("stages/index.json", r#"[{"id": 0, "backdrop": true}, {"id": 15, "backdrop": false}]"#);
    file("gamedata/stages.json", r#"{"stages": [{"id": 0}, {"id": 15}, {"id": 90, "source": "Tekken, BG"}]}"#);
    let ids = |title| tekken_arenas(&dir, title).iter().filter_map(|s| s["id"].as_u64()).collect::<Vec<_>>();
    assert_eq!((ids(Title::T3), ids(Title::Ttt)), (vec![0, 15, 90], vec![0, 15]));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore = "needs converted packs in OPENKUMITE_ASSETS"]
fn crossover_picker_installed_packs() {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").unwrap());
    let menu = menu(&root);
    for r in &menu.games {
        println!("{:?} {} fighters {} costumes", r.game, r.fighters.len(), r.fighters.iter().map(|f| f.choices.len()).sum::<usize>());
        for id in r.fighters.iter().flat_map(|f| &f.choices) {
            assert_eq!(Choice::parse(id).unwrap().title, r.game);
        }
    }
    println!("{} arenas", menu.stages.len());
    assert_eq!(menu.games.len(), crate::rules::registry::titles().count());
    for game in crate::rules::registry::titles() {
        assert!(menu.stages.iter().any(|s| Choice::parse(&s.1).unwrap().title == game), "{game:?}");
    }
}
