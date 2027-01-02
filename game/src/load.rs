//! Resolve assets for a fighter or stage once. No hidden Tag or VF controller.
use super::*;

/// The music waits for a paused match without a sound.
pub(super) const PAUSED: (f32, u32) = (0., 1);

pub(super) fn load_scene(renderer: &Renderer, title: Title, base: &Path, id: usize) -> Scene {
    let gd = base.join("gamedata");
    SceneSource { assets: &ok_pak_assets::Assets { root: base.to_owned() }, tag: title != Title::T3, arcade_stages: false, stage_lights: &stage_lights(&gd), scene_lights: &scene_lights(&gd) }
        .stage_scene(renderer, id)
}
pub(super) fn t4_spawn(root: &Path, stage: usize) -> Result<Option<[Vec3; 2]>> {
    let entry = ttt::t4_entry(root, stage).context("missing arena metadata")?;
    Ok(ttt::t4_areas(root, stage).get(entry["start"].as_u64().unwrap_or(0) as usize).map(|p| [Vec3::new(p[0], 0., p[1]) / 1000., Vec3::new(p[2], 0., p[3]) / 1000.]))
}
/// `c` to be shown `size` times as large: lit as it is by its own game, whose light does not normalise the normals.
fn lit(c: &ok_pak_assets::Character, size: f32) -> ok_pak_assets::Character {
    let mut c = c.clone();
    for v in &mut c.vertices {
        v.normal = v.normal.map(|n| n / size);
    }
    c
}
struct Loader<'a> {
    root: &'a Path,
    renderer: &'a Renderer,
    vf_stage: Option<&'a str>,
    floor: Option<Arc<tekken_sim::Floor>>,
    floor_y: f32,
    br3: bool,
    cage: bool,
    audio: bool,
}
/// A fighter of no match.
pub(super) fn alone(renderer: &Renderer, root: &Path, who: &Choice) -> Result<(Fighter, Body)> {
    let loader = Loader { root, renderer, vf_stage: None, floor: None, floor_y: 0., br3: false, cage: false, audio: false };
    loader.player(who, false).map(|(fighter, body, _)| (fighter, body))
}
impl Loader<'_> {
    fn player(&self, choice: &Choice, ai: bool) -> Result<(Fighter, Body, String)> {
        let renderer = self.renderer;
        let root = self.root;
        let title = choice.title;
        let dir = assets(root, title);
        let name = &choice.name;
        let made: Result<(Fighter, Body, String)> = match title {
            Title::Sc2 => {
                let names = soulcalibur2_pak::rules::data::roster(&dir)?;
                let (name, outfit) = name.split_once(':').unwrap_or((name, "1"));
                let id = name.parse::<usize>().ok().filter(|&i| i < names.len()).or_else(|| names.iter().position(|n| norm(n) == norm(name))).context("unknown Soulcalibur II fighter")?;
                let outfit = outfit.parse::<usize>()?;
                ensure!((1..=sc2::costume_count(&dir, id)).contains(&outfit), "unknown Soulcalibur II costume");
                let guest = soulcalibur2_pak::rules::guest::Guest::load(&dir, id)?;
                let skin = sc2::view::Player::load_guest(renderer, &dir, &guest.actor, outfit - 1)?;
                Ok((Fighter::Soul(Box::new(guest)), Body::Soul(Box::new(skin)), names[id].clone()))
            }
            Title::Mkd => {
                let (guest, body, label) = mkd::player(renderer, &dir, name)?;
                Ok((Fighter::Mkd(Box::new(guest)), Body::Mkd(Box::new(body)), label.into()))
            }
            Title::LastBronx => {
                let (guest, body, label) = super::lastbronx::player(renderer, &dir, name)?;
                Ok((Fighter::Bronx(Box::new(guest)), Body::Bronx(Box::new(body)), label.into()))
            }
            Title::Tobal2 => {
                use tobal2_pak::rules::fight::{catalog, guest::Guest, Pick};
                let (who, outfit) = name.split_once(':').unwrap_or((name, "1"));
                let roster = catalog(&dir)?;
                let slot = who.parse::<usize>().ok().or_else(|| roster.iter().position(|c| norm(&c.name) == norm(who))).context("unknown Tobal 2 fighter")?;
                let entry = roster.get(slot).context("Tobal 2 fighter outside roster")?;
                ensure!(matches!(outfit, "1" | "2") && (outfit == "1" || entry.models[0] != entry.models[1]), "missing Tobal 2 outfit");
                let guest = Guest::load(&dir, Pick { slot, alternate: outfit == "2" })?;
                let model = super::tobal2::skin(renderer, &dir, guest.actor.model)?;
                Ok((Fighter::Tobal(Box::new(guest)), Body::Tobal(Box::new(model)), entry.name.clone()))
            }
            Title::T3 | Title::Ttt => {
                let roster = Roster::load(&dir.join("gamedata"));
                let (i, c) = launch::fighter(&roster, name)?;
                let ch = roster.characters.get(i).context("fighter missing from roster")?;
                let model = *ch.costumes.get(c).context("fighter has no costume")?;
                let controller = Fighter::tekken(title, &ok_pak_assets::Assets::new(dir)?, model)?;
                let Fighter::Tekken(_, g) = &controller else { bail!("missing Tekken controller") };
                let size = size::of(title, &ch.name, controller.rig(0));
                let body = skinned_character(renderer, &lit(&g.bodies[0].character, size), model, true);
                // (Tekken Tag's costume by its own name, DEVIL and not "Devil / Angel")
                // (and Tekken 2's Angel is Devil's second)
                let own = || if (ch.name.as_str(), ch.prefix.as_str(), c) == ("Devil", "t2", 1) { "Angel".into() } else { ch.name.clone() };
                let label = roster.ttt.as_ref().and_then(|t| t.name(model)).unwrap_or_else(own);
                Ok((controller, Body::Tekken(Box::new(body)), label))
            }
            Title::T4 => {
                let m: serde_json::Value = serde_json::from_slice(&kumite_fs::read(&root.join("packs/t4/manifest.json"))?)?;
                let fighters: Vec<(usize, String)> = m["fighters"].as_array().into_iter().flatten().filter_map(|f| Some((f["id"].as_u64()? as usize, f["name"].as_str()?.to_string()))).collect();
                let (who, costume) = name.split_once(':').unwrap_or((name, "1"));
                let button: u8 = costume.parse().context("T4 costume button")?;
                ensure!((1..=4).contains(&button), "T4 costume button must be 1..4");
                let (id, full) = t4_named(&fighters, who).with_context(|| format!("no Tekken 4 fighter {who:?}"))?;
                let mut t = tekken::t4::T4Fight::load(&dir, [*id; 2], [button; 2], self.floor.clone(), Arc::new(vec![]))?;
                // Apply the same metre conversion to the controller and uploaded normals.
                t.crossover_calibrate();
                t.crossover_resize(t.crossover_scale() * size::of(title, full, Some(tekken::rig::rig(&t.characters[0], Some(t.crossover_scale())))));
                if ai {
                    t.set_cpu([true, false], tekken_sim::t4::cpu::Level { mode: 2, difficulty: 1, stage: 7 });
                }
                let body = skinned_character(renderer, &t.characters[0], usize::MAX, true);
                Ok((Fighter::Tekken4(Box::new(t)), Body::Tekken(Box::new(body)), full.clone()))
            }
            Title::Vf4 => {
                let m: serde_json::Value = serde_json::from_slice(&kumite_fs::read(&root.join("packs/vf4/manifest.json"))?)?;
                let (name, costume) = name.split_once(':').unwrap_or((name, "1"));
                let costume = costume.parse::<usize>().context("VF4 costume number")?;
                let record =
                    m["fighters"].as_array().into_iter().flatten().find(|f| ["dir", "name"].iter().any(|k| f[*k].as_str().is_some_and(|s| norm(s) == norm(name)))).context("no such VF4 fighter")?;
                let code = record["dir"].as_str().context("missing VF4 fighter code")?;
                ensure!(costume > 0 && record["costumes"].get(costume - 1).is_some(), "no VF4 costume {costume} for {code}");
                let v = Virtua::load_costume(&dir, code, self.vf_stage, costume - 1)?;
                let body = vf4front::SoloBody::load(renderer, &v.setup)?;
                Ok((Fighter::Virtua(Box::new(v)), Body::Virtua(Box::new(body)), record["name"].as_str().unwrap_or(code).into()))
            }
            Title::Br3 => {
                // VF4's arena light expects a material ambient share. Taking the full
                // ambient as a Tag model clips highlights on both BR3 forms.
                let look = if self.vf_stage.is_some() { [0., 5., AMBIENT_SHARE, 0.] } else { [0.; 4] };
                let (body, f) = br3::Body::load(renderer, &dir, name, self.cage, self.audio, look)?;
                let display = body.name.clone();
                Ok((Fighter::BloodyRoar(Box::new(f)), Body::Beast(Box::new(body)), display))
            }
            Title::Doa2 => {
                let doa2_root = dir;
                let (who, nn) = name.split_once(':').unwrap_or((name, "00"));
                let (fighter, prefix, chr, display) = *doa2_pak::bout::ROSTER.iter().find(|r| norm(r.0) == norm(who) || norm(r.3) == norm(who)).with_context(|| format!("no DOA2 fighter {who}"))?;
                let nn: u8 = nn.parse().context("DOA2 costume number")?;
                let folder = format!("{prefix}{nn:02}");
                let setup = doa2::setup(&doa2_root, [&folder, &folder], "stage05").or_else(|_| -> Result<_> {
                    // (any stage: only the costume is read)
                    let m = doa2::manifest(&doa2_root)?;
                    let st = m["stages"][0].as_str().context("DOA2 pack has no stages")?.to_string();
                    doa2::setup(&doa2_root, [&folder, &folder], &st)
                })?;
                use doa2_pak::rules::action::crossover::Cross;
                let load = if self.br3 { Cross::load_for_br3 } else { Cross::load };
                let cross = load(&doa2_root, fighter, chr, nn, self.floor_y, ai)?;
                let ch = Arc::new(ok_pak_assets::Character::load(&setup.fighters[0])?);
                let shown = lit(&ch, size::of(title, display, Some(crate::rules::retarget::doa2(&ch))));
                let mut bodies = doa2_pak::front::body(renderer, &shown);
                // her drop shadow as the VF4 fighters' (make_shadow_mesh 0x2b4d20): her opaque triangles on the floor,
                // on her first part (all her parts share one skin)
                if let (Some((_, m, _)), Some(opaque)) = (bodies.first_mut(), ch.indices.get(..ch.blend_from)) {
                    let v: Vec<_> = ch.vertices.iter().map(|v| SkinVertex { pos: v.pos, uv: v.uv, joints: v.joints, weights: v.weights, normal: v.normal, look: [0.0; 4] }).collect();
                    renderer.set_shadow(m, &v, opaque);
                }
                // her parts take the arena's ambient by VF4's share, not whole (DOA2's colour x (ambient + lights)):
                // the colour scale and highlight by the share, her own lights' colours divided by it (draw)
                // (on this game's own stages nothing is to be made up for)
                for ((_, m, _), l) in bodies.iter().zip(&ch.part_lights) {
                    if l[10] != 6.0 && !self.cage {
                        let mut l = *l;
                        // (2..5 the colour scale, 5 its alpha, 6..9 the highlight's colour)
                        for i in [2, 3, 4, 6, 7, 8] {
                            l[i] *= AMBIENT_SHARE;
                        }
                        renderer.set_model_specular(m, l);
                    }
                }
                let faces = doa2_pak::front::face_of(&setup.fighters[0], &bodies);
                let cloths = doa2_pak::front::cloths_of(&setup.fighters[0], &bodies);
                let chains = doa2_pak::front::chains_of(&setup.fighters[0]);

                let sounds = if self.audio { doa2_pak::bout::Sounds::load(&doa2_root) } else { None };
                let controller = Fighter::Doa(Box::new(cross), ch.clone());
                let body = Doa2Body { ch, at_home: self.cage, bodies, faces, cloths, chains, chains_on: false, sounds };
                Ok((controller, Body::Doa(Box::new(body)), display.into()))
            }
            Title::Br1 | Title::Br2 => {
                let (body, controller, name) = psx::Body::load(renderer, root, title, name)?;
                Ok((Fighter::Psx(Box::new(controller)), Body::Psx(Box::new(body)), name))
            }
            _ => {
                let (guest, body, label) = native::of(title).context("no fighters")?.player(renderer, &dir, name)?;
                Ok((Fighter::Native(guest), Body::Native(body), label))
            }
        };
        // (Tekken's bars have no small letters)
        made.map(|(fighter, body, name)| (fighter, body, name.to_uppercase()))
    }
}
pub(super) fn assets(root: &Path, title: Title) -> PathBuf {
    let p = root.join("packs").join(title.kind());
    if title == Title::T3 && !kumite_fs::exists(&p.join("assets/gamedata/roster.json")) && kumite_fs::exists(&root.join("gamedata/roster.json")) {
        return root.to_owned();
    }
    if matches!(title, Title::Br1 | Title::Br2 | Title::Br3 | Title::Tobal2 | Title::Sc2 | Title::LastBronx) || native::of(title).is_some() {
        p
    } else {
        p.join("assets")
    }
}
pub(super) fn installed(root: &Path, title: Title) -> bool {
    let dir = assets(root, title);
    if let Some(pack) = native::of(title) {
        return kumite_fs::exists(&dir.join(pack.mark()));
    }
    match title {
        Title::T3 | Title::Ttt => kumite_fs::exists(&dir.join("gamedata/roster.json")),
        Title::Sc2 => kumite_fs::exists(&dir.join("sc2.json")),
        _ => kumite_fs::exists(&root.join("packs").join(title.kind()).join("manifest.json")),
    }
}
/// Is this from Tekken 2?
fn second(source: &serde_json::Value) -> bool {
    source.as_str().is_some_and(|s| s.starts_with("Tekken 2 "))
}

/// Tekken 3's red splash as one of Tekken Tag's bursts: thrown along the blow, slower and slower, dimmer at the end.
fn splash(t3: &tekken::vfx::EffectsData, sheet: usize) -> tekken::vfx::BurstSet {
    let (strip, mut at, mut speed) = (&t3.spark, 0., 0.05);
    let frames = (1..=strip.life.max(1)).map(|age| {
        if age > 1 {
            speed *= 118. / 128.;
            at += speed;
        }
        let cell = strip.cells.get(age as usize - 1).or(strip.cells.last()).copied().unwrap_or(0);
        let late = (age + 10).saturating_sub(strip.life) as f32;
        [0., 0., at, 1., late * 9.6 / 128., cell as f32]
    });
    tekken::vfx::BurstSet { cell: 0, sheet, alpha: false, size: 0.754, level: 1., random: false, paths: Arc::new(vec![frames.collect()]) }
}

/// An arena's song out of Tekken 3's pack: that of the fighter whose home it is.
fn home_song(dir: &Path, id: usize) -> Result<Option<ok_pak_assets::sound::Track>> {
    let homes: serde_json::Value = serde_json::from_slice(&kumite_fs::read(&dir.join("gamedata/stages.json"))?)?;
    let place = homes["stages"].as_array().into_iter().flatten().find(|s| s["id"] == id);
    let home = place.and_then(|s| s["home_names"][0].as_str());
    let songs = tekken::sound::SoundData::load(&ok_pak_assets::Assets { root: dir.to_owned() });
    // (the first game's arenas have their own; Counter-Strike has none: a fighter's)
    let own = dir.join(format!("audio/music/t1_{id}.flac"));
    Ok(if kumite_fs::exists(&own) {
        Some(ok_pak_assets::sound::Track::plain(&own, true))
    } else if place.is_some_and(|s| second(&s["source"])) {
        // (many of its fighters have a song in Tekken 3 too)
        let list: serde_json::Value = serde_json::from_slice(&kumite_fs::read(&dir.join("gamedata/music.json"))?)?;
        let song = list["bgm"].as_array().into_iter().flatten().position(|b| second(&b["source"]) && b["characters"].as_array().is_some_and(|c| c.iter().any(|c| c.as_str() == home)));
        // (as in the arcade: the disc's own set 0 is the PlayStation's arrangement)
        songs.ok().zip(song).and_then(|(s, id)| s.music_column(id, 1).or_else(|| s.music(id)).cloned())
    } else {
        songs.ok().and_then(|s| home.map_or_else(|| s.music(7 + id % 20), |h| s.music_for(h)).cloned())
    })
}

/// How many times `Runtime::load_by_steps` waits, but for the players.
pub(super) const STEPS: usize = 6;
async fn next_picture() {
    let mut waited = false;
    std::future::poll_fn(|_| if std::mem::replace(&mut waited, true) { std::task::Poll::Ready(()) } else { std::task::Poll::Pending }).await
}

impl Runtime {
    /// At once, without a page to show meanwhile.
    pub(super) fn load(root: &Path, args: &[String], renderer: Renderer) -> Result<Self> {
        let mut task = std::pin::pin!(Self::load_by_steps(root, args, renderer));
        loop {
            if let std::task::Poll::Ready(run) = task.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) {
                return run;
            }
        }
    }
    /// Waits for the next picture after every slow part: `STEPS` times, and once more for each player.
    pub(super) async fn load_by_steps(root: &Path, args: &[String], renderer: Renderer) -> Result<Self> {
        ensure!(arg(args, "--rules").is_none_or(|s| s == "crossover-v1"), "only --rules crossover-v1 is supported");
        ensure!(!args.iter().any(|s| ["--host", "--join"].contains(&s.as_str())), "use --online CODE or --net-local PORT --net-peer ADDRESS:PORT --net-player 0|1");
        let player = arg(args, "--player").unwrap_or_else(|| "ttt:paul".into());
        let opponent = arg(args, "--opponent").unwrap_or_else(|| "vf4:AKI".into());
        let mut picks = vec![Choice::parse(&player)?, Choice::parse(&opponent)?];
        for (i, key) in [(2, "--player3"), (3, "--player4")] {
            if let Some(value) = arg(args, key) {
                ensure!(picks.len() == i, "--player4 requires --player3");
                picks.push(Choice::parse(&value)?)
            }
        }
        let group = picks.len() > 2;
        let teams = args.iter().any(|s| s == "--teams");
        ensure!(!teams || picks.len() == 4, "--teams needs four players");
        ensure!(!group || !args.iter().any(|s| s.starts_with("--net-") || matches!(s.as_str(), "--online" | "--signal" | "--host-room")), "online Cross-fight requires two fighters");
        let br3 = picks.iter().any(|p| p.title == Title::Br3);
        let doa_root = assets(root, Title::Doa2);
        let ttt_root = assets(root, Title::Ttt);
        let vf4_root = assets(root, Title::Vf4);
        let t4_root = assets(root, Title::T4);
        let doa = cage::offered(&doa_root);
        let requested = arg(args, "--stage").unwrap_or_else(|| {
            if !br3 && installed(root, Title::T4) {
                "t4:statue".into()
            } else if doa.contains(&44) {
                "doa2:stage44".into()
            } else if doa.contains(&36) {
                "doa2:stage36".into()
            } else if picks.iter().any(|p| p.title == Title::Sc2) {
                "sc2:20".into()
            } else if picks.iter().any(|p| p.title == Title::Mkd) {
                "mkd:beetlelair".into()
            } else if picks.iter().any(|p| p.title == Title::Tobal2) {
                "tobal2:632".into()
            } else if picks.iter().any(|p| p.title == Title::LastBronx) {
                "lastbronx:1".into()
            } else if let Some(p) = picks.iter().find(|p| native::of(p.title).is_some()) {
                format!("{}:1", p.title.kind())
            } else if installed(root, Title::Ttt) {
                "ttt:yoshimitsu-a".into()
            } else {
                "vf4:ARE".into()
            }
        });
        let lineup = if group { Lineup::party(&picks, &requested)? } else { Lineup::new(&player, &opponent, &requested)? };
        if group {
            // Use the pack's canonical choices. Different T4 buttons can name the same costume.
            let menu = selector::menu(root);
            for pick in &picks {
                ensure!(
                    menu.games.iter().filter(|g| g.game == pick.title).flat_map(|g| &g.fighters).flat_map(|f| &f.choices).any(|id| id.split_once(':').is_some_and(|(_, name)| name == pick.name)),
                    "choose a listed fighter and outfit for {}",
                    pick.title.name()
                );
            }
        }
        for part in lineup.packs() {
            let title = part;
            ensure!(installed(root, title), "missing {} converted pack", part.kind());
        }
        let has = |title| picks.iter().any(|p| p.title == title);
        let mut ai = [false; MAX];
        // Training: the dummy is loaded with its own game's computer, for when it is told to fight.
        let training = args.iter().any(|a| a == "--training");
        ensure!(!training || !group && arg(args, "--online").is_none(), "training is for one player and a dummy");
        ai[1] = training;
        if let Some(list) = arg(args, "--ai") {
            for s in list.split(',') {
                let n = s.parse::<usize>().context("--ai expects player numbers")?;
                ensure!((1..=picks.len()).contains(&n), "--ai needs an active player");
                ai[n - 1] = true;
            }
        }

        let title_id = lineup.stage.title;
        let stage_name = lineup.stage.name.as_str();
        let tag = ok_pak_assets::Assets { root: ttt_root.clone() };
        let sound = if has(Title::Ttt) || title_id == Title::Ttt { tekken::sound::SoundData::load(&tag).ok() } else { None };
        renderer.look(true, 1);
        let mut vf_code = None;
        let mut vf_arena = None;
        let mut spawn = None;
        let (mut t4_stage, mut t4_song) = (None, None);
        let mut cage_number = None;
        let mut soul_arena = None;
        let mut beast = None;
        let mut soul_ground = None;
        let mut weather = None;
        let mut rails = None;
        let mut stage = None;
        let (scene, mut track, title) = match title_id {
            Title::Sc2 => {
                let dir = assets(root, title_id);
                let stage = stage_name.parse::<usize>()?;
                ensure!(soulcalibur2_pak::rules::STAGES.contains(&stage), "unknown Soulcalibur II arena");
                let ground = soulcalibur2_pak::rules::arena::Arena::load(&dir, stage)?;
                soul_ground = Some(Arc::new(ground));
                soul_arena = Some(Box::new(sc2::view::Preview::load(&dir, &renderer, stage, true)?));
                (None, None, format!("Soulcalibur II · {stage}"))
            }
            Title::Mkd => {
                let (scene, sky, label) = mkd::arena(&renderer, &assets(root, title_id), stage_name)?;
                weather = Some(sky);
                (Some(scene), None, format!("MKD · {label}"))
            }
            Title::LastBronx => {
                let (scene, around, label) = super::lastbronx::arena(&renderer, &assets(root, title_id), stage_name)?;
                rails = Some(around);
                (Some(scene), None, format!("Last Bronx · {label}"))
            }
            Title::Tobal2 => {
                let scene = super::tobal2::arena(&renderer, &assets(root, title_id), stage_name.parse()?)?;
                (Some(scene), None, format!("Tobal 2 · {stage_name}"))
            }
            Title::Doa2 => {
                let number = stage_name.trim_start_matches("stage").parse().ok().filter(|n| doa.contains(n));
                let number = number.with_context(|| format!("no DOA2 arena {stage_name}: the converted pack has {doa:?}"))?;
                cage_number = Some(number);
                // (the original goes through twelve songs, a match each: here each arena keeps one of them)
                let song = doa.iter().position(|&n| n == number).unwrap_or(0) as u32;
                let track = doa2_pak::bout::Sounds::load(&doa_root).and_then(|s| Some(ok_pak_assets::sound::Track { gain: s.crossover_music()?.gain, ..s.music(song)? }));
                (None, track, format!("DOA2 Stage {number}"))
            }
            Title::Vf4 => {
                let manifest: serde_json::Value = serde_json::from_slice(&kumite_fs::read(&root.join("packs/vf4/manifest.json"))?)?;
                let name = stage_name;
                let record = manifest["stages"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|s| s["code"].as_str().is_some_and(|c| norm(c) == norm(name)) || s["name"].as_str().is_some_and(|n| norm(n) == norm(name)))
                    .context("no such VF4 arena in the converted pack")?;
                let code = record["code"].as_str().context("VF4 stage code missing")?;

                vf_code = Some(code.to_owned());
                if group || !has(Title::Vf4) {
                    let stage_actor = manifest["fighters"][0]["dir"].as_str().context("missing VF4 arena data")?;
                    vf_arena = Some(Box::new(Virtua::load(&vf4_root, stage_actor, Some(code))?));
                }
                (None, None, record["name"].as_str().unwrap_or(code).to_owned())
            }
            Title::T3 | Title::Ttt => {
                let dir = assets(root, title_id);
                let stages = crate::selector::tekken_arenas(&dir, title_id);
                let stage = stages
                    .iter()
                    .find(|s| s["name"].as_str().is_some_and(|n| norm(n) == norm(stage_name)) || s["id"].as_u64().is_some_and(|id| stage_name.parse::<u64>().ok() == Some(id)))
                    .with_context(|| format!("no such arena {stage_name} in {title_id:?}"))?;
                let id = stage["id"].as_u64().context("arena id missing")? as usize;
                let scene = load_scene(&renderer, title_id, &dir, id);
                ensure!(!scene.sky.is_empty() || !scene.statics.is_empty(), "the arena did not load");

                let track = if title_id == Title::T3 { home_song(&dir, id)? } else { sound.as_ref().and_then(|s| s.arena_music(id)).cloned() };
                (Some(scene), track, stage["name"].as_str().unwrap_or(stage_name).to_string())
            }
            Title::T4 => {
                let arenas = ttt::t4_arenas(&t4_root);
                let (stage, title) = arenas
                    .iter()
                    .find(|(id, n)| norm(n) == norm(stage_name) || stage_name.parse::<usize>().ok().is_some_and(|k| k == *id || k + 200 == *id))
                    .cloned()
                    .context("no such Tekken 4 arena in the converted pack")?;
                let scene = load_scene(&renderer, title_id, &t4_root, stage);
                ensure!(!scene.sky.is_empty() || !scene.statics.is_empty(), "Tekken 4 arena did not load");
                spawn = t4_spawn(&t4_root, stage)?;
                t4_stage = Some(stage);
                let track = ttt::t4_music(&t4_root, stage);

                (Some(scene), track, title)
            }
            Title::Br1 | Title::Br2 | Title::Br3 => {
                let (arena, ring) = beast_arena::Arena::load(&renderer, root, title_id, stage_name)?;
                beast = Some((arena, ring));
                let shadow = kumite_sdk::gpu::Shadow { toward: kumite_sdk::gpu::DEFAULT_LIGHT, floor: 0., colour: Vec3::ZERO, alpha: Some(0.42), around: None };
                (Some(Scene::empty(&renderer, &assets(root, title_id), None, Some(shadow))), None, format!("{} · {stage_name}", title_id.name()))
            }
            _ => {
                let pack = native::of(title_id).context("no arenas")?;
                let dir = assets(root, title_id);
                let (scene, mut around, label) = pack.arena(&renderer, &dir, stage_name)?;
                around.deepen(&renderer, &dir)?;
                stage = Some(around);
                (Some(scene), None, label)
            }
        };
        next_picture().await;
        let loader = Loader {
            root,
            renderer: &renderer,
            vf_stage: vf_code.as_deref(),
            floor: scene.as_ref().and_then(|s| s.floor.clone()),
            floor_y: vf_arena.as_ref().map_or(0., |v| v.setup.stage.floor_y),
            br3,
            cage: cage_number.is_some(),
            audio: !args.iter().any(|a| a == "--mute"),
        };
        let (f0, b0, n0) = loader.player(&lineup.players[0], ai[0]).context("loading player one")?;
        next_picture().await;
        let (f1, b1, n1) = loader.player(&lineup.players[1], ai[1]).context("loading player two")?;
        next_picture().await;
        let mut guests = Vec::new();
        let mut extra_fighters = Vec::new();
        for (i, pick) in picks.iter().enumerate().skip(2) {
            let (fighter, body, name) = loader.player(pick, ai[i]).with_context(|| format!("loading player {}", i + 1))?;
            guests.push((body, name));
            next_picture().await;
            extra_fighters.push(fighter);
        }
        let shown = [(&f0, &n0), (&f1, &n1)].into_iter().chain(extra_fighters.iter().zip(guests.iter().map(|g| &g.1)));
        let sizes: Vec<_> = picks.iter().zip(shown).map(|(pick, (f, name))| (size::of(pick.title, name, f.rig(0)), flesh::Body::of(pick.title, name))).collect();
        let blows = [&f0, &f1].into_iter().chain(&extra_fighters).map(|f| blows::Own::load(root, f)).collect();
        let sparks = [&f0, &f1].into_iter().chain(&extra_fighters).map(|f| sparks::Own::load(&renderer, root, f)).collect::<Result<_>>()?;
        next_picture().await;
        let names = [n0, n1];
        let bodies = [b0, b1];
        let mut game = Match::new([f0, f1], vf_arena, vf_code.is_some());
        game.floor = loader.floor;
        game.sc2_ground = soul_ground;
        let beast_stage = beast.map(|(arena, ring)| {
            game.ring = Some(ring);
            arena
        });
        if title_id == Title::Mkd {
            game.enclosed_radius = Some(4.6);
        }
        if title_id == Title::LastBronx {
            game.enclosed_radius = Some(lastbronx_pak::fight::RADIUS);
        }
        game.pen = stage.as_ref().map(|s| s.pen());
        if title_id == Title::Tobal2 {
            game.ring_half_width = Some(tobal2_pak::rules::fight::EDGE * tobal2_pak::rules::fight::guest::UNIT);
        }
        if title_id == Title::Toshinden2 {
            game.ring_half_width = Some(crate::toshinden2::EDGE);
        }
        game.walls = scene.as_ref().and_then(|s| s.walls.clone());
        if let Some(p) = spawn {
            game.spawn = p;
        }
        let doa_stage = cage_number.map(|n| cage::Arena::load(&renderer, &doa_root, &mut game, n)).transpose()?;
        let vf_stage = if let (Some(code), Some(v)) = (&vf_code, game.vf()) {
            track = vf4front::music(&vf4_root, code, v.setup.fighters[0].char_id);
            Some(vf4front::Arena::load(&renderer, &vf4_root, code, &v.setup, false)?)
        } else {
            None
        };
        game.round_frames = number(args, "--round-time", 60)?.clamp(1, 600) * 60;
        game.rounds = number(args, "--rounds", 2)?.clamp(1, 9);
        if let Some(s) = arg(args, "--positions") {
            let p = s.split(',').map(str::parse::<f32>).collect::<std::result::Result<Vec<_>, _>>()?;
            ensure!(p.len() == 4 && p.iter().all(|n| n.is_finite()), "--positions x1,z1,x2,z2 (metres)");
            game.spawn = [Vec3::new(p[0], game.spawn[0].y, p[1]), Vec3::new(p[2], game.spawn[1].y, p[3])];
        }
        let vf = game.vf().map(|v| &v.setup.stage);
        let mut positions = game.spawn;
        for p in &mut positions {
            if let Some(g) = &game.sc2_ground {
                p.y = g.height(*p).context("spawn outside Soulcalibur II arena")?;
            }
            if let Some(f) = &game.floors {
                p.y = f.ground().height(p.x, p.z);
                ensure!(p.y.is_finite(), "invalid DOA2 ground");
            }
            if let Some(f) = &game.floor {
                p.y = f.under(*p * 1000.0, 0.0) / 1000.0;
            }
            if game.vf4_walls {
                ensure!(vf.context("VF4 stage missing")?.crossover_wall_position(Vec3::Y * p.y, *p, 0.35).distance(*p) < 0.001, "spawn lies outside the VF4 walls: {p:?}");
            }
            ensure!(game.walls.as_ref().is_none_or(|w| !w.blocked(*p * 1000.0)), "spawn lies outside the T4 walk grid: {p:?}");
        }
        game.spawn = positions;
        ensure!(game.spawn.iter().all(|&p| p.distance_squared(game.floor_position(p, 0.35)) < 1e-8), "spawn lies outside the DOA2 boundary");
        // Whoever is hit moves as Tekken 4 has it, with any of its fighters for the body: the common one, Jin.
        let body = if installed(root, Title::T4) {
            tekken::t4::T4Fight::load(&assets(root, Title::T4), [9; 2], [1; 2], None, Default::default()).inspect_err(|e| log::warn!("Tekken 4's reactions unavailable: {e:#}")).ok()
        } else {
            None
        };
        let body = body.map(|mut t| {
            t.crossover_calibrate();
            t
        });
        next_picture().await;
        let walls = scene.as_ref().map_or(&[][..], |s| &s.t4_quads);
        for (r, (k, flesh)) in game.reactions.iter_mut().zip(&sizes) {
            r.grow(*k, flesh.clone());
        }
        let party = if group {
            let mut p = Party::new(&mut game, extra_fighters, if teams { Rules::Teams } else { Rules::Free })?;
            for (i, (k, flesh)) in sizes.iter().enumerate().skip(2) {
                p.grow(&mut game, i, *k, flesh.clone());
            }
            p.set_world(&mut game, body.as_ref(), walls);
            if !args.iter().any(|a| a == "--no-intros") {
                p.start_intros(&mut game);
            }
            Some(Box::new(p))
        } else {
            game.set_world(body.as_ref(), walls);
            game.training = training.then(Default::default);
            game.reset_round();
            if !training && !args.iter().any(|a| a == "--no-intros") {
                game.start_intros();
            }
            None
        };

        next_picture().await;
        // Tekken 3's sounds: of a complete pack of its own, or of the part of it that Tag brings.
        let announcer = ["packs/ttt/assets/t3", "packs/t3/assets", "t3", ""].into_iter().find_map(|dir| tekken::sound::SoundData::load(&ok_pak_assets::Assets { root: root.join(dir) }).ok());
        if let Some(music) = arg(args, "--music") {
            ensure!(music == "t3:jin", "currently supported music override: t3:jin");
            track = announcer.as_ref().and_then(|a| a.music(16)).cloned();
            ensure!(track.is_some(), "T3 Jin Arena music missing from HUD asset pack");
        }
        next_picture().await;
        let t3 = ok_pak_assets::Assets { root: assets(root, Title::T3) };
        let mut vfx = tekken::vfx::Vfx::new(&tag);
        let mut effect_root = ttt_root;
        let mut effect_sheets = HashMap::new();
        if has(Title::T3) {
            if vfx.data.is_none() {
                vfx = tekken::vfx::Vfx::new(&t3);
                effect_root = t3.root.clone();
            } else if let Some(tag) = &mut vfx.data
                && let Some(data) = tekken::vfx::EffectsData::load(&t3)
            {
                let file = "t3_atlas.png";
                let before = tag.sheets.len();
                tag.sheets.extend(data.sheets.iter().cloned());
                let atlas = tag.sheets.len() + 1;
                tag.bursts.insert("spark".into(), splash(&data, atlas));
                // (their own sparks, and Tekken 2's beams)
                for (&model, own) in &data.characters {
                    let mut own = own.clone();
                    own.sheet = if own.sheet == 0 { atlas } else { before + own.sheet };
                    own.burst.iter_mut().for_each(|b| b.sheet += before);
                    tag.characters.entry(model).or_insert(own);
                }
                if tag.objects_sheet == 0 {
                    tag.add_t3_objects(data, file);
                } else {
                    tag.sheets.push((file.to_owned(), data.cols, data.rows));
                }
                effect_sheets.insert(file.to_owned(), effect_atlas(&renderer, &t3.root.join("pictures/effects/atlas.png"), true));
            }
        }
        // (another game's arena, which has no dust of Tekken Tag's: that of its first)
        vfx.set_stage(stage_name.parse().ok().filter(|_| title_id == Title::Ttt).unwrap_or(0));
        let effect_texture = effect_atlas(&renderer, &effect_root.join("pictures/effects/atlas.png"), true).unwrap_or_else(|| renderer.texture(1, 1, &[0; 4]));
        let mut sparring = crate::rules::sparring::Sparring::default();
        if let Some(i) = game.seat(Title::Ttt)
            && ai[i]
            && br3
            && let Fighter::Tekken(_, t) = &game.fighters[i]
        {
            sparring.enable_tag_followups(tekken::ai_data(&tag)?, t.copy_seed);
        }
        let script = |i: usize| -> Result<Vec<Pad>> {
            if i >= picks.len() {
                return Ok(vec![]);
            }
            let value = arg(args, &format!("--p{}", i + 1)).unwrap_or_default();
            let fighter = if let Some(p) = &party { p.fighter(&game, i) } else { &game.fighters[i] };
            if value.is_empty() {
                return Ok(vec![]);
            }
            if fighter.tekken_buttons() {
                tekken::parse_script(&value)
            } else {
                action_script(&value, fighter.title())
            }
        };
        let scripts = [script(0)?, script(1)?, script(2)?, script(3)?];
        next_picture().await;
        let mut audio = (!args.iter().any(|a| a == "--mute")).then(Audio::default);
        if let Some(a) = &mut audio {
            if let Some(stage) = &soul_arena {
                match sc2::soundtrack::decode(&assets(root, Title::Sc2), sc2::soundtrack::battle(stage.id, None, false)) {
                    Ok(t) => {
                        // (a track already there would be taken for the music that plays)
                        a.music(None);
                        kumite_sdk::music(t.rate, t.loop_at, sc2::soundtrack::GAIN, &t.samples);
                    }
                    Err(e) => log::warn!("Soulcalibur II music unavailable: {e:#}"),
                }
            } else if beast_stage.is_some() {
                a.music(None);
                match beast_arena::song(&assets(root, title_id), title_id, stage_name) {
                    Ok((rate, samples)) => kumite_sdk::music(rate, Some(0), 1., &samples),
                    Err(e) => log::warn!("Bloody Roar music unavailable: {e:#}"),
                }
            } else if title_id == Title::Mkd {
                a.music(None);
                mkd::music(root, stage_name);
            } else if title_id == Title::LastBronx {
                a.music(None);
                super::lastbronx::music(stage_name);
            } else if native::of(title_id).is_some() {
                a.music(None);
                native::music(title_id, &assets(root, title_id), stage_name);
            } else if title_id == Title::Tobal2 {
                a.music(None);
                super::tobal2::play_song(&assets(root, title_id), stage_name.parse()?).unwrap_or_else(|e| log::warn!("Tobal 2 music unavailable: {e:#}"));
            } else {
                a.music(track.as_ref());
                if title_id == Title::T4 {
                    t4_song = track.as_ref().zip(t4_stage).and_then(|(t, stage)| tekken_pak::t4song::Song::new(&t4_root, &ttt::t4_entry(&t4_root, stage)?, t));
                }
            }
        }

        log::info!("crossover-v1: {} vs {} on {title}; spawn {:?}", names[0], names[1], game.spawn);
        let (se, sound_ids) = if !has(Title::Vf4) && vf_stage.is_none() {
            (Default::default(), Default::default())
        } else {
            let table = |name: &str| kumite_fs::read(&vf4_root.join(name)).with_context(|| format!("missing VF4 {name}, reconvert the VF4 pack"));
            (serde_json::from_slice(&table("audio/se.json")?)?, serde_json::from_slice(&table("gameplay/sounds.json")?)?)
        };
        ai[1] &= !training;
        let net = if group { None } else { network::open(args, root, &lineup, &game, [ai[0], ai[1]])? };
        Ok(Self {
            net,
            weather,
            rails,
            stage,
            scene,
            soul_ground: soul_arena.as_ref().map(|a| soul::ground(&renderer, a.ground())),
            casters: Default::default(),
            soul_arena,
            beast_stage,
            slam: [false; 4],
            tag_sound: sound,
            blows,
            sparks,
            struck: [false; MAX],
            striker: body.map(Box::new),
            effect_sheets,
            effect_roots: [effect_root, t3.root],
            game,
            bodies,
            party,
            guests,
            doa_stage,
            vf_stage,

            renderer,
            names,
            stage_name: title,
            ai,
            sparring,
            scripts,
            input_frame: 0,
            replay_start: None,
            audio,
            t4_song,
            paused: false,
            menu: None,
            quiet: ["--no-music", "--no-sfx"].map(|off| args.iter().any(|a| a == off)),
            hitboxes: crate::hitboxes::Hitboxes::new(args.iter().any(|a| a == "--hitboxes")),
            skip: false,
            sound_state: Default::default(),
            announcer,
            caller: announcer::Announcer::load(&assets(root, Title::T4)).inspect_err(|e| log::warn!("Tekken 4's announcer unavailable: {e:#}")).ok(),
            vf_root: vf4_root,
            se,
            sound_ids,
            bars: Default::default(),
            vfx,
            effect_texture,
            eye: Vec3::new(0.0, 1.5, 4.5),
            target: Vec3::Y,
            effect_frames: 0,
            feet: Default::default(),
            sway: Default::default(),
            hang: Default::default(),
            grapple_camera_frames: [0; 2],
            preparation_frames: 0,
            sound_count: 0,
            voice_count: [0; MAX],
            lips: Default::default(),
        })
    }
}

#[cfg(test)]
mod stature;

#[cfg(test)]
#[test]
#[ignore = "needs European BR3, Tag, DOA2 and HUD packs in OPENKUMITE_ASSETS"]
fn yoshimitsu_skin_follows_a_bakuryu_drive_and_replay() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let mut drives = std::collections::BTreeSet::new();
    let mut replay_frames = 0;
    // (as many fights as it takes to see one)
    for seed in 1..=12 {
        if drives.contains(&399) && replay_frames > 0 {
            break;
        }
        yoshimitsu_night(&root, seed, &mut drives, &mut replay_frames)?;
    }
    assert!(drives.contains(&399), "observed motions {drives:?}");
    assert!(replay_frames > 0);
    Ok(())
}

#[cfg(test)]
fn yoshimitsu_night(root: &Path, seed: u32, drives: &mut std::collections::BTreeSet<u16>, replay_frames: &mut usize) -> Result<()> {
    // (another start is another fight)
    let x = 0.6 + seed as f32 * 0.1;
    let args = ["--player", "br3:bakuryu", "--opponent", "ttt:yoshimitsu", "--stage", "ttt:1", "--ai", "1,2", "--rounds", "2", "--positions", &format!("-{x},0,{x},0")].map(String::from);
    let mut run = Runtime::load(root, &args, Renderer { size: [320., 180.] })?;
    for frame in 0..8000 {
        run.step_all([Pad::default(); MAX])?;
        let game = &run.game;
        if game.phase == CrossPhase::Over {
            break;
        }
        if game.grappling() == Some(0) {
            ensure!(game.pose_override[1].is_some(), "missing partner pose on frame {frame}");
            let (_, b) = game.beast().context("missing BR3 attacker")?;
            drives.insert(b.motion());
        }
        let Some(pose) = game.pose_override[1].as_deref() else { continue };
        *replay_frames += usize::from(game.phase == CrossPhase::Replay);
        let Fighter::Tekken(_, g) = &game.fighters[1] else { bail!("missing Tag fighter") };
        let body = &g.bodies[0];
        assert!(pose.iter().all(|m| m.is_finite()), "invalid pose on frame {frame}");
        // On this costume the weighted sleeves and trousers have the same
        // parents and offsets as the arm and leg slots they must follow.
        assert!(!body.twins.is_empty());
        for &(copy, joint) in &body.twins {
            assert!(pose[copy].abs_diff_eq(pose[joint], 1e-4), "{} detached on frame {frame}", body.character.nodes[copy].name);
        }
    }
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "needs T3, Tag, T4, BR1, BR2, BR3 and VF4 in OPENKUMITE_ASSETS"]
fn true_ogre_strikes_and_breath_against_other_games() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let renderer = Renderer { size: [320., 180.] };
    let mut body = tekken::t4::T4Fight::load(&root.join("packs/t4/assets"), [9; 2], [1; 2], None, Default::default())?;
    body.crossover_calibrate();
    for (ogre, chop, fire) in [("t3:True Ogre", 2153, 2307), ("ttt:True Ogre", 1666, 1785)] {
        for opponent in ["br1:fox", "br2:yugo", "br3:jenny", "br3:bakuryu", "vf4:JDK", "t4:Paul:1"] {
            let br3 = opponent.starts_with("br3");
            let loader = Loader { root: &root, renderer: &renderer, vf_stage: None, floor: None, floor_y: 0., br3, cage: false, audio: false };
            let load = |id| -> Result<_> { Ok(loader.player(&Choice::parse(id)?, false)?.0) };
            let mut m = Match::new([load(ogre)?, load(opponent)?], None, false);
            m.set_world(Some(&body), &[]);
            let mut play = |distance: f32, breath: bool, release: bool| -> Result<()> {
                let at = Vec3::X * (distance * 0.5);
                m.spawn = [-at, at];
                m.rematch();
                m.phase = CrossPhase::Fight;
                let mut contacts = vec![];
                let mut checkpoint = None;
                for t in 0..112 {
                    let mut pads = [Pad::default(); 2];
                    if t == 0 {
                        pads[0] = Pad { right: !breath, buttons: if breath { 3 } else { 2 }, ..Pad::default() };
                    }
                    if release {
                        pads[1] = Pad { left: t >= 5, buttons: u8::from(t < 5), ..Pad::default() };
                    }
                    m.step_pads(pads);
                    if t == 61 && breath {
                        let Fighter::Tekken(_, g) = &m.fighters[0] else { unreachable!() };
                        ensure!(!g.fight.objects.list.is_empty(), "{ogre} no fire");
                        checkpoint = Some(m.checkpoint());
                    }
                    contacts.extend(m.hits.iter().filter(|h| h.attacker == 0).map(|h| (h.blocked, h.attack.damage)));
                }
                let blocked = br3 && !breath && !release;
                let miss = distance > 7.;
                let expected = if miss { vec![] } else { vec![(blocked, if breath { fire } else { chop })] };
                assert_eq!(contacts, expected, "{ogre} vs {opponent}, distance {distance}, release {release}");
                let health = m.views[1].health;
                assert_eq!(health == 10000, blocked || miss);
                if let Some(snapshot) = checkpoint {
                    m.rewind(&snapshot);
                    for _ in 62..112 {
                        m.step_pads([Pad::default(); 2]);
                    }
                    assert_eq!(m.views[1].health, health, "{ogre} vs {opponent} after rollback");
                    if !miss {
                        // (he burns for the 120 frames of Tekken 3's motion, then lies and gets up)
                        assert!(m.reactions[1].burns() && !m.views[1].down, "{ogre} vs {opponent}: not on fire");
                        let gone = (0..400).position(|_| {
                            m.step_pads([Pad::default(); 2]);
                            !m.reactions[1].burns()
                        });
                        assert!(gone.is_some_and(|t| (40..120).contains(&t)), "{ogre} vs {opponent}: {gone:?}");
                        m.step_pads([Pad::default(); 2]);
                        assert!(m.views[1].down, "{ogre} vs {opponent}: on his feet");
                        assert!(
                            (0..600).any(|_| {
                                m.step_pads([Pad { up: true, ..Pad::default() }; 2]);
                                !m.reactions[1].active()
                            }),
                            "{ogre} vs {opponent}: lies for ever"
                        );
                    }
                }
                Ok(())
            };
            // (Tekken 4's guard by standing still)
            if !opponent.starts_with("t4") {
                play(0.78, false, false)?;
                play(0.78, false, true)?;
            }
            play(2.3, true, false)?;
            play(7.2, true, false)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "needs all eight converted packs in OPENKUMITE_ASSETS"]
fn all_games_throw_and_receive_in_both_seats() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let renderer = Renderer { size: [320., 180.] };
    let roster = [("t3:paul", 5), ("ttt:jin", 5), ("t4:hwoarang", 10), ("vf4:JDK", 3), ("doa2:kasumi", 3), ("br1:fox", 6), ("br2:yugo", 6), ("br3:jenny", 3)];
    let mut errors = vec![];
    for (n, &(a, pa)) in roster.iter().enumerate() {
        for &(b, pb) in &roster[n + 1..] {
            let loader = Loader { root: &root, renderer: &renderer, vf_stage: None, floor: None, floor_y: 0., br3: b.starts_with("br3"), cage: false, audio: false };
            let load = |id| -> Result<_> { Ok(loader.player(&Choice::parse(id)?, false)?.0) };
            let mut m = Match::new([load(a)?, load(b)?], None, false);
            m.spawn = [Vec3::new(-0.39, 0., 0.), Vec3::new(0.39, 0., 0.)];
            for attacker in 0..2 {
                let target = 1 - attacker;
                m.reset_round();
                m.phase = CrossPhase::Fight;
                m.throws = [0; 2];
                let mut first = None;
                let (mut frames, mut eyes, mut movement, mut turn) = (0, 0, 0f32, 0f32);
                let mut correction = None;
                for t in 0..440 {
                    let mut pads = [Pad::default(); 2];
                    if (6..9).contains(&t) {
                        pads[attacker].buttons = [pa, pb][attacker];
                    }
                    m.step_pads(pads);
                    if m.grappling() == Some(attacker) {
                        frames += 1;
                        let pose = m.pose_override[target].as_deref().context("missing partner skin")?;
                        ensure!(!pose.is_empty() && pose.iter().all(|p| p.is_finite()), "{a}/{b} corrupted pose");
                        let joints = m.presentation_joints(target);
                        if let Some(cam) = m.action_camera {
                            ensure!(cam.eye.is_finite() && cam.target.is_finite() && cam.eye.y > 0., "{a}/{b} camera");
                            let (p, eye) = *first.get_or_insert((joints, cam.eye));
                            movement = movement.max(joints[1].distance(p[1])).max(joints[2].distance(p[2]));
                            turn = turn.max(cam.eye.distance(eye));
                            eyes += 1;
                        }
                        if frames == 15 {
                            correction = Some(m.checkpoint());
                        }
                        if frames == 18
                            && let Some(s) = correction.take()
                        {
                            let expected = (m.action_camera, m.presentation_joints(target), m.views[target].health);
                            m.rewind(&s);
                            for _ in 0..3 {
                                m.step_pads([Pad::default(); 2]);
                            }
                            assert_eq!((m.action_camera, m.presentation_joints(target), m.views[target].health), expected, "rollback {a}/{b}");
                        }
                    }
                }
                let ok = m.throws[attacker] == 1
                    && m.views[target].health < 10000
                    && frames > 15
                    && eyes == frames
                    && movement > 0.1
                    && turn > 0.01
                    && m.grappling().is_none()
                    && m.action_camera.is_none()
                    && m.pose_override[target].is_none();
                if !ok {
                    errors.push(format!(
                        "{a}/{b} attacker {attacker} grabs {:?} health {} frames {frames} eyes {eyes} movement {movement} camera {turn} grip {:?}",
                        m.throws,
                        m.views[target].health,
                        m.grappling()
                    ));
                }
            }
        }
    }
    ensure!(errors.is_empty(), "{}", errors.join("\n"));
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "needs all eight converted packs in OPENKUMITE_ASSETS"]
fn all_guest_legs_follow_a_ramp_without_changing_contacts() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let renderer = Renderer { size: [320., 180.] };
    let loader = Loader { root: &root, renderer: &renderer, vf_stage: None, floor: None, floor_y: 0., br3: false, cage: false, audio: false };
    let load = |id| -> Result<_> { Ok(loader.player(&Choice::parse(id)?, false)?.0) };
    let ramp = Arc::new(vec![Vec3::new(-4., -0.4, -4.), Vec3::new(4., 0.4, -4.), Vec3::new(0., 0., 4.)]);
    for (a, b) in [("t3:paul", "ttt:jin"), ("t4:hwoarang", "vf4:JDK"), ("doa2:kasumi", "br3:jenny"), ("br1:fox", "br2:yugo")] {
        let mut game = Match::new([load(a)?, load(b)?], None, false);
        if a == "t3:paul" {
            game.spawn = [Vec3::X * 1.26, Vec3::X * 2.74];
            game.reset_round();
            game.step_pads([Pad::default(); 2]);
            ensure!(game.views[0].forward.x > 0.9 && game.views[1].forward.x < -0.9, "off-centre round start facing");
            game.spawn = [Vec3::NEG_X * 0.8, Vec3::X * 0.8];
            game.reset_round();
        }
        game.phase = CrossPhase::Fight;
        for _ in 0..20 {
            game.step_pads([Pad::default(); 2]);
        }
        let mut feet = crate::rules::FootPlacement::default();
        let before = game.checksum(0);
        feet.update(&game, Some(&ramp));
        for (i, name) in [a, b].into_iter().enumerate() {
            let old = game.presentation_joints(i);
            let corrected = feet.joints(&game, i);
            ensure!(corrected.iter().all(|p| p.is_finite()), "{name} invalid ramp pose");
            let mut checked = 0;
            for j in [2, 3] {
                if old[j].y <= 0.25 && old[j].y <= old[2].y.min(old[3].y) + 0.025 {
                    let delta = corrected[j] - old[j];
                    ensure!((delta.y - 0.1 * old[j].x).abs() < 0.035, "{name} did not plant {j} {:?} -> {:?}", old[j], corrected[j]);
                    checked += 1;
                }
            }
            ensure!(checked > 0, "{name} no grounded feet at {:?}", &old[2..4]);
        }
        assert_eq!(game.checksum(0), before);
    }
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "needs converted packs in OPENKUMITE_ASSETS"]
fn a_launch_at_any_moment_of_a_fall_leaves_nobody_in_the_floor() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let renderer = Renderer { size: [320., 180.] };
    let loader = Loader { root: &root, renderer: &renderer, vf_stage: None, floor: None, floor_y: 0., br3: false, cage: false, audio: false };
    let load = |id| -> Result<_> { Ok(loader.player(&Choice::parse(id)?, false)?.0) };
    let mut body = tekken::t4::T4Fight::load(&assets(&root, Title::T4), [9; 2], [1; 2], None, Default::default())?;
    body.crossover_calibrate();
    let mut sunk = vec![];
    for id in ["doa2:kasumi", "vf4:JDK", "br3:gado", "ttt:jin"] {
        let mut m = Match::new([load("t4:hwoarang")?, load(id)?], None, false);
        m.set_world(Some(&body), &[]);
        for wait in (30..150).step_by(8) {
            m.reset_round();
            m.phase = CrossPhase::Fight;
            m.launch(1);
            for t in 0..wait + 90 {
                if t == wait {
                    m.launch(1);
                }
                m.step_pads([Pad::default(), Pad { up: true, ..Pad::default() }]);
                let low = m.presentation_joints(1).iter().map(|p| p.y).fold(f32::MAX, f32::min);
                if low < -0.1 {
                    sunk.push(format!("{id} launched again after {wait}: {low:.2} at {t}"));
                    break;
                }
            }
        }
    }
    ensure!(sunk.is_empty(), "{sunk:#?}");
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "needs local T3, BR1, BR2, DOA2, Tag packs"]
fn group_knockouts_survive_native_recovery_until_rematch() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let args = ["--player", "t3:0:1", "--opponent", "br1:MIT:1", "--player3", "br2:YUG:1", "--player4", "doa2:kasumi:00", "--stage", "ttt:1", "--ai", "1,2,3,4", "--rounds", "1"].map(String::from);
    let mut run = Runtime::load(&root, &args, Renderer { size: [320., 180.] })?;
    let mut defeated = [false; MAX];
    let mut poses = std::collections::HashSet::new();
    for _ in 0..4800 {
        run.step_all([Pad::default(); MAX])?;
        let party = run.party.as_ref().context("missing party")?;
        if let (CrossPhase::Result, Some(w)) = (run.game.phase, party.winner) {
            poses.insert(format!("{:?}", party.view(&run.game, w).hurt));
        }
        for (i, ko) in defeated.iter_mut().enumerate() {
            let hp = party.health(&run.game, i);
            ensure!(!*ko || hp == 0, "defeated seat {} regained life", i + 1);
            *ko = hp == 0;
        }
        if run.game.phase == CrossPhase::Over {
            break;
        }
    }
    assert!(run.game.phase == CrossPhase::Over);
    assert!(defeated.contains(&true));
    assert!(poses.len() > 30, "the winner stands still: {} poses", poses.len());
    assert_eq!(run.party.as_ref().context("missing party")?.out, defeated);
    run.restart();
    let party = run.party.as_ref().context("missing party")?;
    assert_eq!(party.out, [false; MAX]);
    assert_eq!(party.wins, [0; MAX]);
    assert!((0..MAX).all(|i| party.health(&run.game, i) > 0));
    Ok(())
}

/// Of every game its first fighter against himself in the same outfit, on his own ground: both strike, somebody wins a round.
#[cfg(test)]
#[test]
#[ignore = "needs converted packs in OPENKUMITE_ASSETS"]
fn everybody_fights_himself() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let menu = crate::selector::menu(&root);
    let mut errors = vec![];
    for roster in &menu.games {
        let (id, kind) = (roster.fighters[0].choices[0].clone(), roster.game.kind());
        let stage = menu.stages.iter().find(|s| s.1.split(':').next() == Some(kind)).or(menu.stages.first()).context("no arena")?.1.clone();
        let args = ["--player", &id, "--opponent", &id, "--stage", &stage, "--ai", "1,2", "--rounds", "3", "--mute"].map(String::from);
        let fight = || -> Result<()> {
            let mut run = Runtime::load(&root, &args, Renderer { size: [320., 180.] })?;
            let (mut full, mut struck) = (None, [false; 2]);
            for _ in 0..20000 {
                run.step_all([Pad::default(); MAX])?;
                if run.game.phase == CrossPhase::Fight {
                    let full = *full.get_or_insert([0, 1].map(|i| run.game.views[i].health));
                    for (i, v) in run.game.views.iter().enumerate() {
                        ensure!(v.position.is_finite() && v.position.length() < 200., "seat {} at {}", i + 1, v.position);
                        struck[i] |= v.health < full[i];
                    }
                }
                if struck == [true; 2] && run.game.wins != [0; 2] || run.game.phase == CrossPhase::Over {
                    break;
                }
            }
            ensure!(
                struck == [true; 2] && run.game.wins != [0; 2],
                "struck {struck:?}, {:?}, wins {:?}, health {:?} of {full:?}",
                run.game.phase,
                run.game.wins,
                [0, 1].map(|i| run.game.views[i].health)
            );
            Ok(())
        };
        if let Err(e) = fight() {
            errors.push(format!("{id} on {stage}: {e:#}"));
        }
    }
    ensure!(errors.is_empty(), "{}", errors.join("\n"));
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "needs the T4 and VF4 packs in OPENKUMITE_ASSETS"]
fn tekken_4s_hair_hangs_in_a_pose_of_another_game() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let args = ["--player", "t4:Xiaoyu:1", "--opponent", "vf4:JAK:1", "--stage", "t4:0", "--mute", "--no-intros"].map(String::from);
    let run = Runtime::load(&root, &args, Renderer { size: [320., 180.] })?;
    let Fighter::Tekken4(t) = &run.game.fighters[0] else { anyhow::bail!("not of Tekken 4") };
    let (mut hair, lean) = (None, glam::Mat4::from_rotation_x(1.2));
    let stiff: Vec<_> = run.game.fighters[0].pose(0).iter().map(|m| lean * *m).collect();
    let mut pose = vec![];
    for _ in 0..90 {
        pose = stiff.clone();
        t.crossover_hang(&mut hair, &mut pose, true);
    }
    let moved = pose.iter().zip(&stiff).map(|(a, b)| a.w_axis.distance(b.w_axis)).fold(0f32, f32::max);
    ensure!(pose.iter().all(|m| m.is_finite()) && (0.01..0.8).contains(&moved), "{moved}");
    // So does her skirt, and stays on her.
    let skin = t.characters[0].skin_matrices(&stiff, glam::Mat4::IDENTITY);
    let (first, cloth) = t.crossover_cloth(hair.as_ref(), &skin).context("no cloth")?;
    let shift = |(v, was): (&ok_pak_assets::SkinVertex, &ok_pak_assets::SkinVertex)| Vec3::from(v.pos).distance(was.pos.into()) * skin[usize::from(v.joints[0])].x_axis.length();
    let moved = cloth.iter().zip(&t.characters[0].vertices[first..]).map(shift).fold(0f32, f32::max);
    ensure!((0.02..1.).contains(&moved), "the cloth moved {moved}");
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "needs local BR3 and VF4 packs"]
fn uranus_vs_dural_on_castle_has_music_and_audible_contacts() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let args = ["--player", "br3:URA:1", "--opponent", "vf4:DUR:1", "--stage", "vf4:CAS", "--ai", "1,2"].map(String::from);
    // (effects that can be heard, a track)
    let heard = std::rc::Rc::new(std::cell::Cell::new([false; 2]));
    let told = heard.clone();
    kumite_sdk::set_handler(move |c| {
        let [effects, music] = told.get();
        match c {
            kumite_sdk::Call::Sound(pcm) => told.set([effects || pcm.chunks(2).any(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() > 327), music]),
            kumite_sdk::Call::MusicFile(_) => told.set([effects, true]),
            _ => {}
        }
        None
    });
    let mut run = Runtime::load(&root, &args, Renderer { size: [320., 180.] })?;
    assert_eq!(run.names[0], "URANUS");
    let mut contacts = 0;
    let mut sounded = 0;
    for _ in 0..1400 {
        let before = run.sound_count;
        run.step_all([Pad::default(); MAX])?;
        if run.game.phase == CrossPhase::Fight && !run.game.displayed_hits().is_empty() {
            contacts += 1;
            sounded += usize::from(run.sound_count > before);
        }
    }
    ensure!(run.voice_count[0] > 0, "no BR3 fighter voice");
    ensure!(contacts > 0 && sounded == contacts, "{sounded} of {contacts} contact frames produced audio");
    ensure!(heard.take() == [true; 2], "silent effects or no music");
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "needs local BR3 and VF4 packs"]
fn skip_one_scene_without_resetting_a_live_match() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let args = ["--player", "br3:URA:1", "--opponent", "vf4:DUR:1", "--stage", "vf4:CAS", "--rounds", "2", "--ai", "1,2", "--mute"].map(String::from);
    let mut r = Runtime::load(&root, &args, Renderer { size: [320., 180.] })?;
    let pads = [Pad::default(); MAX];
    for i in 0..2 {
        assert_eq!(r.game.intro_focus(), Some(i));
        assert!(r.request_skip());
        r.step_all(pads)?;
    }
    assert!(r.game.phase == CrossPhase::Ready);
    assert!(!r.request_skip());
    let (mut active, mut results) = (0, 0);
    for _ in 0..14000 {
        match r.game.phase {
            CrossPhase::Over => break,
            CrossPhase::Fight => {
                let tick = r.input_frame;
                assert!(!r.request_skip());
                assert_eq!(r.input_frame, tick);
                active += 1;
            }
            CrossPhase::Replay => {
                assert!(r.request_skip());
                r.step_all(pads)?;
                assert!(r.game.phase == CrossPhase::Result);
                continue;
            }
            CrossPhase::Result => {
                assert!(r.request_skip());
                results += 1;
            }
            CrossPhase::Intro => bail!("match restarted"),
            _ => {}
        }
        r.step_all(pads)?;
    }
    assert!(r.game.phase == CrossPhase::Over && r.game.wins.contains(&2));
    assert!(!r.request_skip());
    assert!(active > 0 && results >= 2);
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "needs local BR3, TTT and VF4 packs"]
fn uranus_chain_and_devil_tail_on_castle() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let args = ["--player", "br3:URA:1", "--opponent", "ttt:DevilAngel:1", "--stage", "vf4:CAS", "--no-intros"].map(String::from);
    let mut run = Runtime::load(&root, &args, Renderer { size: [640., 360.] })?;
    let mut screen = Default::default();
    let (mut motion, mut fx) = (0.0f32, 0);
    let mut actions = std::collections::BTreeSet::new();
    for _ in 0..480 {
        let mut pads = [Pad::default(); MAX];
        let t = run.input_frame;
        if t == 0 || (85..218).contains(&t) && t % 8 < 3 {
            pads[0].buttons = 6;
        }
        run.step_all(pads)?;
        if run.game.phase != ok_pak_common::versus::Phase::Fight {
            continue;
        }
        run.draw(&mut screen, [640., 360.])?;
        let Fighter::Tekken(Title::Ttt, g) = &run.game.fighters[1] else { anyhow::bail!("missing Devil") };
        let ch = &g.bodies[0].character;
        assert_eq!(ch.cloth.len(), 5);
        let (mut pose, mut place) = g.pose(0);
        if let Some(world) = run.feet.pose(&run.game, 1) {
            pose = world.to_vec();
            place = glam::Mat4::IDENTITY;
        }
        let floor = run.game.ground_height(run.game.views[1].position, 1);
        ensure!(floor > 3.);
        let local = glam::Mat4::from_translation(Vec3::NEG_Y * floor) * place;
        let old = pose[102].w_axis;
        // A second draw at the same frame reads the cached chain.
        let mut held = run.sway[1].clone();
        held.apply(ch, run.game.frame, local, &mut pose, &[], Vec3::ZERO);
        motion = motion.max(old.distance(pose[102].w_axis));
        let tail = pose[102];
        held.apply(ch, run.game.frame, local, &mut pose, &[], Vec3::ZERO);
        assert!(tail.abs_diff_eq(pose[102], 1e-5));
        let Some((_, f)) = run.game.beast() else { anyhow::bail!("missing Uranus") };
        actions.insert(f.action());
        if f.attack_effects().iter().any(|e| e.id == 1041) {
            let Body::Beast(body) = &run.bodies[0] else { unreachable!() };
            let mut sheets = vec![];
            body.attacks.draw(&run.renderer, f, run.game.views[0].position, &mut sheets);
            let points: Vec<_> = sheets.iter().flat_map(|s| s.1.iter().chain(&s.2)).map(|p| Vec3::from(p.pos)).collect();
            ensure!(!points.is_empty() && points.iter().all(|p| p.is_finite() && p.distance(run.game.views[0].position) < 5.), "invalid effect vertices at frame {t}");
            fx += 1;
        }
        if t >= 246 {
            break;
        }
    }
    eprintln!("Uranus actions {actions:?}, {fx} effect frames, Devil tail displacement {motion}");
    ensure!(motion > 0.04 && fx > 0);
    Ok(())
}

/// How far (degrees) each game's face points from the other's head: sideways, and up or down.
#[cfg(test)]
#[test]
#[ignore = "needs converted packs in OPENKUMITE_ASSETS"]
fn heads_follow_the_opponent() -> Result<()> {
    use ok_pak_common::rig::Joint::*;
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let renderer = Renderer { size: [320., 180.] };
    let everybody = [
        "t3:paul",
        "ttt:jin",
        "t4:Paul",
        "vf4:JDK",
        "sc2:Mitsurugi",
        "tobal2:0",
        "br1:fox",
        "br2:yugo",
        "br3:jenny",
        "mkd:scorpion:1",
        "lastbronx:yusaku",
        "ehrgeiz:cloud",
        "garouden:bunshichitanba",
        "t5:jinkazama",
        "kofmi2:kyokusanagi",
        "sfex3:ryu",
        "rivalschools:kyosuke",
        "toshinden2:kayinamoh",
        "zerodivide:zero",
        "budokai3:goku",
        "bushidoblade2:tatsumi",
        "doa3:hitomi",
        "taofeng:divinefist",
    ];
    let mut lost = vec![];
    for id in everybody {
        let loader = Loader { root: &root, renderer: &renderer, vf_stage: None, floor: None, floor_y: 0., br3: id.starts_with("br3"), cage: false, audio: false };
        let load = |id| -> Result<_> { Ok(loader.player(&Choice::parse(id)?, false)?.0) };
        let (Ok(me), Ok(foe)) = (load(id), load(if id.starts_with("t4") { "mkd:scorpion:1" } else { "t4:Paul" })) else {
            eprintln!("{id}: not in the pack");
            continue;
        };
        let mut m = Match::new([me, foe], None, false);
        m.spawn = [Vec3::X * -0.9, Vec3::X * 0.9];
        for (what, pad) in [("stands", Pad::default()), ("crouches", Pad { down: true, ..Pad::default() }), ("jumps", Pad { up: true, ..Pad::default() }), ("circles", Pad::default())] {
            m.reset_round();
            m.phase = CrossPhase::Fight;
            let (mut side, mut up, mut n) = (0f32, 0f32, 0);
            let mut front = None;
            let mut worst = 0f32;
            for t in 0..150 {
                m.step_pads([Pad::default(), if t > 30 { pad } else { Pad::default() }]);
                if what == "circles" && t > 30 {
                    m.fighters[1].shift(Vec3::Z * 0.02);
                }
                let rig = m.fighters[0].rig(0).context("no rig")?;
                let slot = |j| rig.slot(j).context("no joint");
                let head = slot(Head)?;
                let pose = m.drawn_pose(None, 0, m.pose_override[0].as_deref());
                let turn = |i: usize| (pose[i] * rig.bind[i].inverse()).to_scale_rotation_translation().1;
                let foe = m.fighters[1].rig(0).context("no rig")?;
                let theirs = m.drawn_pose(None, 1, m.pose_override[1].as_deref())[foe.slot(Head).context("no head")?].w_axis.truncate();
                let to = (theirs - pose[head].w_axis.truncate()).normalize();
                if t < 30 {
                    front = Some(turn(head).inverse() * to);
                }
                let face = turn(head) * front.context("no face")?;
                if t > 60 {
                    let flat = |v: Vec3| v.with_y(0.).normalize();
                    // (no neck turns further)
                    let around = flat(to).angle_between(m.views[0].forward).to_degrees();
                    if around > 50. {
                        continue;
                    }
                    worst = worst.max(around);
                    side += flat(face).angle_between(flat(to)).to_degrees();
                    up += (face.y.asin() - to.y.asin()).to_degrees();
                    n += 1;
                }
            }
            let (side, up) = (side / n as f32, up / n as f32);
            eprintln!("{id:16} {what:9} off {side:5.1}  up {up:6.1}  over {n:3} ticks, foe up to {worst:3.0} aside of the body");
            // (a head still on its way tells nothing; Virtua Fighter 4's necks stop at 79 degrees from the chest)
            if n > 20 && (side > 20. || up.abs() > 15.) {
                lost.push(format!("{id} {what}: {side:.0} aside, {up:.0} up"));
            }
        }
    }
    ensure!(lost.is_empty(), "{}", lost.join("\n"));
    Ok(())
}

/// The soles of a fighter of Deception are on the ground, whoever it is and in either style.
#[cfg(test)]
#[test]
#[ignore = "needs converted packs in OPENKUMITE_ASSETS"]
fn deceptions_fighters_stand_on_the_ground() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let renderer = Renderer { size: [320., 180.] };
    let loader = Loader { root: &root, renderer: &renderer, vf_stage: None, floor: None, floor_y: 0., br3: false, cage: false, audio: false };
    let load = |id: &str| -> Result<_> { loader.player(&Choice::parse(id)?, false) };
    let mut off = vec![];
    for (id, ..) in crate::mkd_catalog::FIGHTERS {
        for style in 0..3 {
            let (me, Body::Mkd(body), _) = load(&format!("mkd:{id}:1"))? else { bail!("not of Deception") };
            let mut m = Match::new([me, load("t4:Paul:1")?.0], None, false);
            m.spawn = [Vec3::X * -1.2, Vec3::X * 1.2];
            m.reset_round();
            m.phase = CrossPhase::Fight;
            let change = |t: i32| t >= 5 && t < 5 + 20 * style && (t - 5) % 20 < 2;
            let mut low = (f32::MAX, f32::MIN);
            for t in 0..200 {
                m.step_pads([Pad { buttons: if change(t) { 12 } else { 0 }, ..Pad::default() }, Pad::default()]);
                if t > 110 {
                    let pose = m.drawn_pose(None, 0, m.pose_override[0].as_deref());
                    let Fighter::Mkd(g) = &m.fighters[0] else { unreachable!() };
                    let y = body.sole(g, &pose) - m.ground_height(m.views[0].position, 0);
                    low = (low.0.min(y), low.1.max(y));
                }
            }
            eprintln!("{id:12} style {style}: soles {:.3}..{:.3}", low.0, low.1);
            // (Bo' Rai Cho sways on his feet, drunk)
            if low.0 < -0.02 || low.1 > 0.06 {
                off.push(format!("{id} {style}: {low:.3?}"));
            }
        }
    }
    ensure!(off.is_empty(), "{}", off.join("\n"));
    Ok(())
}

/// One fighter of every game.
#[cfg(test)]
const EACH: [&str; 24] = [
    "t3:Paul:1",
    "ttt:Yoshimitsu:1",
    "t4:Paul:1",
    "t5:jinkazama",
    "vf4:JDK",
    "doa2:Kasumi",
    "doa3:Hayate",
    "br1:fox",
    "br2:yugo",
    "br3:jenny",
    "sc2:Mitsurugi",
    "mkd:baraka:1",
    "tobal2:Chuji",
    "lastbronx:Joe",
    "ehrgeiz:Sephiroth",
    "garouden:bunshichitanba",
    "kofmi2:kyokusanagi",
    "bushidoblade2:Matsumushi",
    "taofeng:divinefist",
    "sfex3:Ryu",
    "rivalschools:Batsu",
    "budokai3:Goku",
    "toshinden2:kayinamoh",
    "zerodivide:Zero",
];
#[cfg(test)]
#[test]
#[ignore = "needs every pack in OPENKUMITE_ASSETS"]
fn every_game_lends_its_reactions() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let (root, only) = (&*root, std::env::var("ONLY").unwrap_or_default());
    let failed: Vec<_> = std::thread::scope(|scope| {
        let runs: Vec<_> = EACH
            .into_iter()
            .filter(|w| w.starts_with(&only))
            .map(|who| {
                (
                    who,
                    scope.spawn(move || -> Result<()> {
                        let renderer = Renderer { size: [320., 180.] };
                        let loader = Loader { root, renderer: &renderer, vf_stage: None, floor: None, floor_y: 0., br3: who.starts_with("br3"), cage: false, audio: false };
                        let load = |id: &str| -> Result<_> { Ok(loader.player(&Choice::parse(id)?, false)?.0) };
                        let victim = if who.starts_with("t3") { "ttt:Paul:1" } else { "t3:Paul:1" };
                        let mut m = Match::new([load(who)?, load(victim)?], None, false);
                        let start = std::time::Instant::now();
                        m.set_world(None, &[]);
                        println!("{who}: {:?}, {} ms", m.reactions[1].lent(), start.elapsed().as_millis());
                        ensure!(m.reactions[1].lent().is_some_and(|k| k.all()), "{who} lends too little");
                        Ok(())
                    }),
                )
            })
            .collect();
        runs.into_iter().filter_map(|(who, r)| r.join().map_or_else(|_| Some(format!("{who}: panicked")), |r| r.err().map(|e| format!("{who}: {e:#}")))).collect()
    });
    ensure!(failed.is_empty(), "{failed:#?}");
    Ok(())
}

/// Whoever is struck moves as in the game of the one who strikes: `by` fights somebody who only stands there.
#[cfg(test)]
fn struck_by(root: &Path, by: &str, victim: &str) -> Result<String> {
    let args = ["--player", by, "--opponent", victim, "--stage", "t4:0", "--mute", "--no-intros", "--ai", "1", "--rounds", "9", "--positions", "-0.8,0,0.8,0"].map(str::to_owned);
    let mut run = Runtime::load(root, &args, Renderer { size: [320., 180.] })?;
    let (mut seen, mut last) = (std::collections::BTreeMap::<String, Vec<String>>::new(), None::<String>);
    let (mut blows, mut own, mut longest, mut deepest) = (0, 0, 0, f32::INFINITY);
    let title = run.game.fighters[0].title();
    for _ in 0..2400 {
        run.step_all(Default::default())?;
        if run.game.phase != ok_pak_common::versus::Phase::Fight {
            last = None;
            continue;
        }
        let hit = run.game.hits.iter().rfind(|h| h.attacker == 0 && !h.blocked).map(|h| h.attack.name.clone());
        let held = run.game.grappling().is_some();
        let stand = run.game.reactions[1].stands_in();
        if let Some(name) = hit.filter(|_| !held) {
            blows += 1;
            own += usize::from(stand.as_ref().is_none_or(|s| s.0 != title));
            last = Some(name);
        }
        let Some((_, motion, frames, hips)) = stand else { continue };
        (longest, deepest) = (longest.max(frames), deepest.min(hips));
        if let Some(name) = &last {
            let all = seen.entry(name.clone()).or_default();
            if all.last() != Some(&motion) && all.len() < 12 {
                all.push(motion);
            }
        }
    }
    let list: Vec<_> = seen.iter().map(|(k, v)| format!("    {k}: {}", v.join(" "))).collect();
    let told = format!("{by} on {victim}: {blows} blows, {own} not lent, held {longest} at most, hips {deepest:.2} at least\n{}", list.join("\n"));
    // (in Tekken whoever is down lies until he presses for it)
    let lies = matches!(title, Title::T3 | Title::Ttt | Title::T4);
    ensure!(own == 0 && (lies || longest < 599) && deepest > 0.05, "{told}");
    Ok(told)
}
#[cfg(test)]
#[test]
#[ignore = "needs every pack in OPENKUMITE_ASSETS"]
fn the_struck_react_as_in_the_strikers_game() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let (root, only) = (&*root, std::env::var("ONLY").unwrap_or_default());
    let pairs: Vec<_> = EACH
        .into_iter()
        .flat_map(|by| ["t3:Paul:1", "br2:yugo", "t4:Paul:1", "mkd:scorpion:1"].into_iter().filter(move |v| v[..3] != by[..3]).map(move |v| (by, v)))
        .filter(|(by, _)| by.starts_with(&only))
        .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let all: Vec<_> = std::thread::scope(|s| {
        let work = || {
            std::iter::from_fn(|| pairs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)))
                .map(|(by, v)| struck_by(root, by, v).unwrap_or_else(|e| format!("BAD {by} on {v}: {e:#}")))
                .collect::<Vec<_>>()
        };
        let hands: Vec<_> = (0..6).map(|_| s.spawn(work)).collect();
        hands.into_iter().flat_map(|h| h.join().unwrap_or_else(|_| vec!["BAD: panicked".into()])).collect()
    });
    all.iter().for_each(|l| println!("{l}"));
    let bad = all.iter().filter(|l| l.starts_with("BAD")).count();
    for by in EACH.into_iter().filter(|by| by.starts_with(&only)) {
        ensure!(all.iter().any(|l| l.starts_with(by) && !l.contains(": 0 blows")), "{by} strikes nobody");
    }
    ensure!(bad == 0, "{bad} of {} are not lent every reaction", all.len());
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "needs every pack in OPENKUMITE_ASSETS"]
fn the_bar_is_full_when_the_match_is_loaded() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let args = "--player t3:Paul:1 --opponent br2:yugo --stage t4:0 --mute --no-intros".split(' ').map(str::to_owned).collect::<Vec<_>>();
    let mut task = std::pin::pin!(Runtime::load_by_steps(&root, &args, Renderer { size: [320., 180.] }));
    let mut waits = 0;
    let run = loop {
        match task.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) {
            std::task::Poll::Ready(run) => break run,
            std::task::Poll::Pending => waits += 1,
        }
    };
    run?;
    ensure!(waits == STEPS + 2, "{waits} waits");
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "needs Tekken 3's pack in OPENKUMITE_ASSETS"]
fn tekken_2_arenas_play_the_arcades_songs() -> Result<()> {
    let dir = assets(&PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?), Title::T3);
    let songs = tekken::sound::SoundData::load(&ok_pak_assets::Assets { root: dir.clone() })?;
    let homes: serde_json::Value = serde_json::from_slice(&kumite_fs::read(&dir.join("gamedata/stages.json"))?)?;
    let arenas: Vec<_> = homes["stages"].as_array().context("stages")?.iter().filter(|s| second(&s["source"])).collect();
    ensure!(!arenas.is_empty());
    for s in arenas {
        let id = s["id"].as_u64().context("id")? as usize;
        let path = home_song(&dir, id)?.with_context(|| format!("no song in {}", s["name"]))?.file;
        println!("{id} {} {}", s["name"], path.display());
        ensure!(kumite_fs::exists(&path), "{} is missing", path.display());
        ensure!((0..99).all(|n| songs.music_column(n, 0).is_none_or(|t| t.file != path)), "{}: arranged", s["name"]);
    }
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "needs converted packs in OPENKUMITE_ASSETS"]
fn doa2_throws_who_crouches_or_lies() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let renderer = Renderer { size: [320., 180.] };
    let loader = Loader { root: &root, renderer: &renderer, vf_stage: None, floor: None, floor_y: 0., br3: false, cage: false, audio: false };
    let load = |id| -> Result<_> { Ok(loader.player(&Choice::parse(id)?, false)?.0) };
    let mut missed = vec![];
    for (who, lies) in [("doa2:kasumi", false), ("doa2:tina", false), ("doa2:bayman", false), ("doa2:bayman", true)] {
        for other in ["t4:Paul:1", "vf4:JDK", "doa3:hitomi", "ttt:jin", "lastbronx:yoko", "mkd:scorpion"] {
            let mut m = Match::new([load(who)?, load(other)?], None, false);
            // (they get up, or duck away, each at their own time)
            let mut lands = |gap: f32, when: u32, back: bool| {
                m.spawn = [Vec3::X * -gap / 2., Vec3::X * gap / 2.];
                m.reset_round();
                m.phase = CrossPhase::Fight;
                m.throws = [0; 2];
                if lies {
                    m.fighters[1].release(&tekken_sim::crossover::View { down: true, position: Vec3::X * gap / 2., forward: Vec3::NEG_X, health: 10000, ..Default::default() });
                    (m.views[1].down, m.views[1].guard) = (true, false);
                }
                let mut floored = false;
                for t in 0..500 {
                    // (down and the throw's two buttons, against one who ducks)
                    let throw = Pad { down: t < when + 3, left: back && t < when + 3, buttons: if (when..when + 3).contains(&t) { 3 } else { 0 }, ..Pad::default() };
                    let before = m.views[1].clone();
                    m.step_pads([throw, Pad { down: !lies, right: !lies && when == 10, ..Pad::default() }]);
                    if m.grappling() == Some(0) && m.throws[0] == 0 {
                        floored = if lies { before.down } else { before.crouch };
                    }
                }
                floored && m.throws[0] == 1 && m.views[1].health < 10000 && m.grappling().is_none()
            };
            if ![0.6, 0.9, 1.2, 1.5].into_iter().any(|gap| [4, 10, 20].into_iter().any(|when| [false, true].into_iter().any(|back| lands(gap, when, back)))) {
                missed.push(format!("{who} {other} lies {lies}"));
            }
        }
    }
    ensure!(missed.is_empty(), "{}", missed.join("\n"));
    Ok(())
}

/// Whoever moves as another has him is drawn with all his bones.
#[test]
#[ignore = "needs converted packs in OPENKUMITE_ASSETS"]
fn a_lent_pose_has_all_the_bones() -> Result<()> {
    let root = PathBuf::from(std::env::var("OPENKUMITE_ASSETS")?);
    let args = [
        "--teams",
        "--player",
        "t5:king:1",
        "--opponent",
        "doa3:ryuhayabusa:1",
        "--player3",
        "vf4:AKI:1",
        "--player4",
        "br3:YUG:1",
        "--stage",
        "vf4:HBR",
        "--ai",
        "1,2,3,4",
        "--rounds",
        "1",
        "--mute",
    ]
    .map(String::from);
    let mut run = Runtime::load(&root, &args, Renderer { size: [320., 180.] })?;
    for n in 0..6000 {
        run.step_all(Default::default())?;
        let party = run.party.as_ref().context("no party")?;
        for i in 0..4 {
            let (f, own) = (party.fighter(&run.game, i), party.fighter(&run.game, i).pose(0).len());
            if let Some(pose) = party.pose(&run.game, i) {
                let all: Vec<_> = (0..4).map(|k| party.fighter(&run.game, k).motion()).collect();
                ensure!(pose.len() == own, "{n}: seat {i}, {}, has {} bones of {own}: {all:?}, throwing {}", f.motion(), pose.len(), party.throwing(i));
            }
        }
    }
    Ok(())
}

/// A Beast whose last strength a throw takes lies as a human where it left him, and gets up over the floor.
#[test]
#[ignore = "needs converted packs in OPENKUMITE_ASSETS"]
fn a_spent_beast_gets_up_as_a_human() -> Result<()> {
    let root = PathBuf::from(std::env::var("OPENKUMITE_ASSETS")?);
    let mut errors = vec![];
    for code in ["ALI", "BAK", "BUS", "GAD", "JEN", "LON", "MAR", "RON", "SHU", "STU", "ULI", "YUG"] {
        for (by, throw) in [("doa3:hitomi:1", 8), ("vf4:JDK:1", 3)] {
            let args = ["--player", by, "--opponent", &format!("br3:{code}:1"), "--stage", "t4:arena", "--mute"].map(String::from);
            let mut run = Runtime::load(&root, &args, Renderer { size: [320., 180.] })?;
            let m = &mut run.game;
            m.spawn = [Vec3::new(-0.39, 0., 0.), Vec3::new(0.39, 0., 0.)];
            m.reset_round();
            m.phase = CrossPhase::Fight;
            let along = |m: &Match| -> Option<(Vec3, f32, f32)> {
                use ok_pak_common::rig::Joint::*;
                let rig = m.fighters[1].rig(0)?;
                let pose = m.drawn_pose(None, 1, m.pose_override[1].as_deref());
                let at = |j| Some(pose.get(rig.slot(j)?)?.w_axis.truncate());
                let (head, hips) = (at(Head)?, at(ThighL)?.midpoint(at(ThighR)?));
                Some(((head - hips).with_y(0.).normalize_or_zero(), hips.y, [at(FootL)?.y, at(FootR)?.y, head.y].into_iter().fold(hips.y, f32::min)))
            };
            let Fighter::BloodyRoar(b) = &mut m.fighters[1] else { anyhow::bail!("{code}") };
            b.turned(100);
            let [human, _] = b.rises();
            if human[0] > 0.05 || human[1] < 0.5 {
                errors.push(format!("{code} rises {human:?}"));
            }
            let (mut before, mut held, mut lies, mut low, mut turn) = (None, false, false, 0f32, 1f32);
            for t in 0..400 {
                let mut pads = [Pad::default(); 2];
                if !held {
                    (pads[0].right, pads[0].buttons) = (t % 50 > 20, if t % 50 < 3 { throw } else { 0 });
                }
                m.step_pads(pads);
                let now = along(m).context("no rig")?;
                if m.grappling() == Some(0) {
                    held = true;
                    before = Some(now);
                } else if held {
                    if let Some(was) = before.take() {
                        turn = was.0.dot(now.0);
                        lies = m.views[1].down && m.reactions[1].active();
                    }
                    low = low.min(now.2);
                }
            }
            let Fighter::BloodyRoar(b) = &m.fighters[1] else { unreachable!() };
            if !held || !lies || b.shown_beast() || turn < 0.5 || low < -0.15 {
                errors.push(format!("{by} {code}: held {held} lies {lies} beast {} turn {turn} low {low}", b.shown_beast()));
            }
        }
    }
    ensure!(errors.is_empty(), "{}", errors.join("\n"));
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "needs Bloody Roar 3's, Tekken 3's and Tekken Tag's packs in OPENKUMITE_ASSETS"]
fn whoever_br3_holds_stays_over_the_floor_and_gets_free() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").context("OPENKUMITE_ASSETS")?);
    let match_of = |by: &str, victim: &str, apart: f32| -> Result<u32> {
        let places = format!("-{apart},0,{apart},0");
        let args = ["--player", by, "--opponent", victim, "--stage", "t4:0", "--mute", "--no-intros", "--ai", "1,2", "--rounds", "9", "--positions", &places].map(str::to_owned);
        let mut run = Runtime::load(&root, &args, Renderer { size: [320., 180.] })?;
        let (mut holds, mut frames) = (0, 0);
        for t in 0..8000 {
            run.step_all(Default::default())?;
            let Some((up, gap)) = run.game.held_by_br3() else {
                frames = 0;
                continue;
            };
            holds += u32::from(frames == 0);
            frames += 1;
            ensure!(up > -0.5 && gap < 20. && frames < 600, "{by} on {victim} at {t}: {up} m up, {gap} m off, held {frames} frames");
        }
        Ok(holds)
    };
    let all: Vec<_> = std::thread::scope(|s| {
        let runs: Vec<_> = [("br3:long", "t3:Paul:1"), ("br3:jenny", "t3:Paul:1"), ("br3:shenlong", "ttt:Hwoarang:1")]
            .into_iter()
            .flat_map(|(by, v)| [0.63, 0.76, 0.89].map(|apart| (by, v, apart)))
            .map(|(by, v, apart)| s.spawn(move || match_of(by, v, apart)))
            .collect();
        runs.into_iter().map(|r| r.join().unwrap_or_else(|_| bail!("panicked"))).collect::<Result<_>>()
    })?;
    ensure!(all.iter().sum::<u32>() > 10, "hardly anybody was held: {all:?}");
    Ok(())
}
