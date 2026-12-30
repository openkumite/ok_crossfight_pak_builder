//! The arenas of the three Bloody Roars: their own scenery with what turns, blinks and follows the camera in it, the
//! walls on the far side of the camera only, and a broken wall's pieces.
use super::{beast_show as show, Camera, Context, Path, Renderer, Result, Title, Vec3};
use crate::rules::ring::Ring;
use anyhow::{anyhow, bail, ensure};
use bloody_roar_pak::present::{backdrop, br1_props};
use bloody_roar_pak::rules::assets::{
    game_tables::{self, GameTables},
    Assets,
};
use bloody_roar_pak::rules::fight::stage::{anim, br1, Stage};
use bloody_roar_pak::rules::fight::{fight_data, version};
use bloody_roar_pak::rules::formats::br3_ti;
use bloody_roar_pak::rules::formats::gltf_model::{ModelData, Vertex, FLOOR};
use bloody_roar_pak::rules::formats::palette_model::{Blend, PaletteModel};
use glam::{Mat4, Vec2};
use kumite_sdk::gpu::{StageLight, StaticMesh, StaticVertex, Texture};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

/// The PlayStation games' rooms are built so much larger here: their fences reach their own people's chests, and beside
/// the arenas of the other games everybody looked a giant in them.
const ROOM: f32 = 1.25;
/// The PlayStation games' units to the metre, and what a unit of Bloody Roar 2's converted models has of them.
const UNITS: f32 = 256. / ROOM;
const GROW: f32 = 300. / UNITS;
/// The ways out over the walls, in the order the scenery and the rules have them.
const WAYS: [Vec3; 4] = [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z];
/// The games number the walls along z the other way round.
const NATIVE: [usize; 4] = [0, 1, 3, 2];
/// How far below their floors the ground lies past +x, -x, +z and -z, by their models.
const BR3_DROPS: [[f32; 4]; 9] = [[2.4, 5., 5., 5.], [0., 0., 2.3, 2.3], [2.; 4], [0., 0., 21., 0.], [2.2, 2.2, 42., 42.], [6.1, 6.1, 15.6, 6.1], [11.; 4], [49.9; 4], [67.; 4]];

/// Half the floor of each Bloody Roar 3 arena, in metres.
const BR3_FLOORS: [Vec2; 9] =
    [Vec2::new(6.2, 6.), Vec2::new(10.2, 2.9), Vec2::new(5., 5.), Vec2::new(6.4, 6.4), Vec2::new(10., 10.), Vec2::new(6.1, 6.1), Vec2::new(3.2, 3.2), Vec2::new(6., 6.), Vec2::new(8., 6.9)];

/// What a mesh does in a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Still,
    /// Behind everything, without depth.
    Sky,
    Wall(usize),
    /// An object the stage's own routine moves.
    Object(u8),
    Prop(usize, usize),
    Piece(usize),
    /// A wall the camera looks in over, a quarter as strong.
    Veil(usize),
    /// A model of Bloody Roar 3's that moves.
    Act(usize),
}
struct Part {
    mesh: StaticMesh,
    /// Its vertices at rest, if it ever moves.
    rest: Vec<StaticVertex>,
    joints: Vec<([u32; 4], [f32; 4])>,
    what: What,
    /// The palette its picture has, and the picture's texels.
    clut: Option<usize>,
    shown: bool,
}

/// A picture whose colours the stage changes.
struct Cycled {
    clut: u16,
    index: Vec<u8>,
    rows: HashMap<(u32, u32), Arc<Texture>>,
}
/// What the two PlayStation games' arenas go on.
struct Console {
    data: fight_data::Loaded,
    stage: Stage,
    cycled: Vec<Cycled>,
    props: Option<RefCell<br1_props::Props>>,
    /// The blocks the walls' pieces are drawn with, and the noises of a broken wall.
    sounds: [Arc<[f32]>; 4],
    imported: bool,
}
/// What Bloody Roar 3's arenas go on.
struct Show {
    number: usize,
    acts: Vec<(show::Way, PaletteModel)>,
    pictures: [Option<Arc<Texture>>; 4],
}
/// A picture and the sprites drawn with it: blended, added, half as strong.
pub(super) type Sheet = (Arc<Texture>, Vec<StaticVertex>, Vec<StaticVertex>, Vec<StaticVertex>);
pub(super) struct Arena {
    parts: Vec<Part>,
    console: Option<Console>,
    show: Option<Show>,
    frame: u64,
    stood: [bool; 4],
    white: Arc<Texture>,
    pub heard: Vec<Arc<[f32]>>,
}

fn vertex(v: &Vertex, m: Mat4) -> StaticVertex {
    StaticVertex { pos: m.transform_point3(v.pos.into()).to_array(), uv: v.uv, color: v.color, cell: [0.; 4], normal: [0.; 4] }
}
/// The triangles of `indices` with only the vertices they use.
fn cut<T>(vertices: &[Vertex], indices: &[u32], f: impl Fn(&Vertex) -> T) -> (Vec<T>, Vec<u32>) {
    let mut place = HashMap::new();
    let mut out = vec![];
    let indices = indices
        .iter()
        .map(|&i| {
            *place.entry(i).or_insert_with(|| {
                out.push(f(&vertices[i as usize]));
                out.len() as u32 - 1
            })
        })
        .collect();
    (out, indices)
}
/// Their picture's texels of full alpha, and those half through as full ones: the first are drawn, the others added.
fn halves(rgba: &[u8]) -> [Vec<u8>; 2] {
    [|a: u8| if a > 200 { 255 } else { 0 }, |a: u8| if (60..=200).contains(&a) { 255 } else { 0 }]
        .map(|keep| rgba.as_chunks().0.iter().flat_map(|&[r, g, b, a]: &[u8; 4]| [r, g, b, keep(a)]).collect())
}

/// The meshes of a Bloody Roar 3 model, by what each does (`what`, of the wall its triangles belong to), with whether
/// each is seen through. `place`: where one that never moves is.
fn draws(r: &Renderer, model: &PaletteModel, place: Option<Mat4>, glows: bool, side: &dyn Fn(Vec3) -> Option<usize>, what: &dyn Fn(Option<usize>) -> What, out: &mut Vec<(Part, bool)>) {
    let white = r.texture(1, 1, &[255; 4]);
    let textures: Vec<_> = model.images.iter().map(|i| r.texture_smooth_tiled(i.width, i.height, &i.rgba)).collect();
    let pose = model.pose(&[]);
    for d in &model.draws {
        let mut groups: BTreeMap<Option<usize>, Vec<u32>> = BTreeMap::new();
        for t in model.indices[d.first as usize..][..d.count as usize].as_chunks::<3>().0 {
            let middle = t.iter().map(|&i| Vec3::from(model.vertices[i as usize].pos)).sum::<Vec3>() / 3.;
            groups.entry(side(middle)).or_default().extend(t);
        }
        let texture = d.image.and_then(|i| textures.get(i)).unwrap_or(&white);
        let blend = match d.blend {
            _ if glows => 1,
            Blend::Opaque | Blend::Mask => 0,
            Blend::Alpha | Blend::Over => 3,
            Blend::Add => 1,
            Blend::Sub => 24,
        };
        for (k, indices) in groups {
            let what = what(k);
            let (vertices, indices) = cut(&model.vertices, &indices, |v| (vertex(v, place.map_or(Mat4::IDENTITY, |m| m * skinned(&pose, v.joints, v.weights))), (v.joints, v.weights)));
            let (vertices, joints): (Vec<_>, Vec<_>) = vertices.into_iter().unzip();
            let mut add = |what: What, vertices: Vec<StaticVertex>, blend: u8| {
                let mesh = if place.is_some() { r.static_mesh(&vertices, &indices, texture.clone()) } else { r.dynamic_mesh(&vertices, &indices, texture.clone()) };
                let mesh = if blend == 24 { mesh.blended(blend) } else { mesh.blended(blend).in_order() };
                // (after the fighters, who would else have holes where it is before them)
                let mesh = if matches!(what, What::Veil(_)) { mesh.late() } else { mesh };
                let (rest, joints) = if place.is_some() { Default::default() } else { (vertices, joints.clone()) };
                out.push((Part { mesh, rest, joints, what, clut: None, shown: true }, blend != 0));
            };
            if let (What::Wall(k), false) = (what, glows) {
                add(What::Veil(k), vertices.iter().map(|v| StaticVertex { color: [v.color[0], v.color[1], v.color[2], v.color[3] / 4.], ..*v }).collect(), 3);
            }
            add(what, vertices, blend);
        }
    }
}

/// The meshes of `m` whose polygons `keep` names, moved by `place`.
fn build(
    r: &Renderer,
    m: &ModelData,
    white: &Arc<Texture>,
    place: Mat4,
    what: What,
    keep: &dyn Fn(&bloody_roar_pak::rules::formats::gltf_model::Prim) -> bool,
    clut: &dyn Fn(usize) -> Option<usize>,
) -> Vec<Part> {
    let mut out = vec![];
    let mut textures = HashMap::new();
    for p in m.prims.iter().filter(|p| !p.hidden && p.count > 0 && keep(p)) {
        let indices = &m.indices[p.first_index as usize..][..p.count as usize];
        let moved = if matches!(what, What::Still | What::Sky) { place } else { Mat4::IDENTITY };
        // (each triangle has its own corners: `facing` takes the ones seen from behind away)
        let vertices: Vec<_> = indices.iter().map(|&i| vertex(&m.vertices[i as usize], moved)).collect();
        let indices: Vec<_> = (0..vertices.len() as u32).collect();
        let mut add = |texture: Arc<Texture>, blend: u8| {
            let mesh = if what == What::Sky { r.static_mesh(&vertices, &indices, texture) } else { r.dynamic_mesh(&vertices, &indices, texture) };
            let mesh = if what == What::Sky { mesh.first(true) } else { mesh.blended(blend).in_order() };
            let clut = p.texture.and_then(clut).filter(|_| blend == 0);
            out.push(Part { mesh, rest: if what == What::Sky { vec![] } else { vertices.clone() }, joints: vec![], what, clut, shown: true });
        };
        let Some((i, image)) = p.texture.and_then(|i| Some((i, m.images.get(i)?))) else {
            add(white.clone(), u8::from(p.semi));
            continue;
        };
        if p.semi {
            for (blend, texels) in halves(&image.rgba).iter().enumerate() {
                if texels.iter().skip(3).step_by(4).any(|&a| a != 0) {
                    add(r.texture(image.width, image.height, texels), blend as u8);
                }
            }
        } else {
            add(textures.entry(i).or_insert_with(|| r.texture(image.width, image.height, &image.rgba)).clone(), 0);
        }
    }
    out
}

/// The PlayStation draws no polygon seen from behind: a triangle that faces away from `eye` becomes a point.
fn facing(vertices: &mut [StaticVertex], eye: Vec3) {
    for t in vertices.as_chunks_mut::<3>().0 {
        let [a, b, c] = t.each_ref().map(|v| Vec3::from(v.pos));
        if (b - a).cross(c - a).dot(eye - a) <= 0. {
            (t[1].pos, t[2].pos) = (t[0].pos, t[0].pos);
        }
    }
}

/// The arenas a pack has, by the code they are chosen with, and their names.
pub(super) fn offered(dir: &Path, title: Title) -> Vec<(String, String)> {
    let has = |file: String| kumite_fs::exists(&dir.join(file));
    match title {
        Title::Br1 => {
            // (its stages are its fighters', and the two of its own modes)
            let homes = ["ALICE", "GREG", "YUGO", "MITSUKO", "GADO", "BAKURYU", "FOX", "LONG", "URIKO", "SMALL STAGE", "BIG STAGE"];
            br1::STAGES.iter().zip(homes).filter(|(s, _)| has(format!("stages/{}.glb", s.code))).map(|(s, n)| (s.code.into(), n.into())).collect()
        }
        Title::Br2 => {
            let names = ["CITY", "AQUARIUM", "TATAMI", "BEACH", "ROOM", "DOME", "LAB", "BUILDING 1", "BUILDING 2", "EXTRA STAGE 1", "EXTRA STAGE 2", "EXTRA STAGE 3", "EXTRA STAGE 4"];
            let codes = (0..13).map(|n| format!("ST{n:X}"));
            codes.zip(names).filter(|(c, _)| has(format!("stages/{c}.glb"))).map(|(c, n)| (c, n.into())).collect()
        }
        _ => {
            let names = ["DINO MUSEUM", "UNDER GROUND FALLS", "FREEZING SPACE", "SEA FORTRESS", "MIDNIGHT CITY", "SILENT TEMPLE", "SLUM STREET", "MYSTERY RELICS", "BEAST LEGACY"];
            (1..=9).zip(names).filter(|(n, _)| has(format!("models/STG/{n:03}/stage.glb"))).map(|(n, name)| (n.to_string(), name.into())).collect()
        }
    }
}

/// Whom the stories of Bloody Roar 2 meet most often in an arena; the extra ones are built from the first nine.
fn dweller(t: &GameTables, stage: usize) -> usize {
    let met = |who: usize, there: bool| {
        let fights = t.story_count.iter().zip(t.story_opponents.iter().zip(&t.story_stages));
        fights.flat_map(|(&n, (o, s))| o.iter().zip(s).take(n.into())).filter(|&(&o, &s)| usize::from(o) == who && (!there || usize::from(s) == stage % 9)).count()
    };
    (0..11).max_by_key(|&who| (met(who, true), std::cmp::Reverse(met(who, false)))).unwrap_or(0)
}

/// Its song: how fast, and the samples of both sides.
pub(super) fn song(dir: &Path, title: Title, code: &str) -> Result<(u32, Vec<i16>)> {
    use bloody_roar_pak::rules::formats::{adp, music};
    let number = |list: Vec<(String, String)>| list.iter().position(|(c, _)| c == code).context("no such arena");
    let music = match title {
        Title::Br1 => {
            let s = br1::STAGES.iter().find(|s| s.code == code).context("no such arena")?;
            music::decode(kumite_fs::read(&dir.join(br1::music_file(br1::music_track(s.g94))))?)
        }
        Title::Br2 => {
            // (the game plays its fighters' songs: that of the one whose place this is)
            let track = fight_data::music_tracks(false, dweller(game_tables::get(), number(offered(dir, title))?), 0).0;
            music::decode(kumite_fs::read(&dir.join(format!("audio/music/BR2_MC{:02}_ch{}.xa", track / 8 + 1, track % 8)))?)
        }
        // (its first song is the menus')
        _ => adp::decode(&kumite_fs::read(&dir.join(format!("audio/music/M{:02}.adp", number(offered(dir, title))? + 2)))?).ok(),
    };
    let music = music.context("the song does not decode")?;
    Ok((music.rate, music.pcm))
}

impl Arena {
    pub(super) fn load(r: &Renderer, root: &Path, title: Title, code: &str) -> Result<(Self, Ring)> {
        let dir = super::load::assets(root, title);
        ensure!(offered(&dir, title).iter().any(|(c, _)| c == code), "no {} arena {code}", title.name());
        if title == Title::Br3 {
            return Self::third(r, &dir, code.parse()?);
        }
        let imported = title == Title::Br1;
        let (base, br1) = (Assets::new(super::load::assets(root, Title::Br2)), imported.then(|| Assets::new(dir.clone())));
        let mut load = std::pin::pin!(fight_data::load_match_with(&base, br1.as_ref(), ["ALI", "YUG"], [0, 1], code, true, version::SIM_VERSION));
        let std::task::Poll::Ready(data) = std::future::Future::poll(load.as_mut(), &mut std::task::Context::from_waker(std::task::Waker::noop())) else { bail!("stage data is not mounted") };
        let mut data = data.map_err(|e| anyhow!(e))?;
        data.music.clear();
        let mut stage = match &data.br1_stage {
            Some(b) => Stage::br1(data.stage_id, b),
            None => Stage::new(&data.tables, data.stage_no, data.gates()),
        };
        stage.round_init(0, 1);
        stage.debris_count = data.debris.len();
        let hp = stage.walls.hp;
        // (the first game's walls stand a quarter of a metre outside its ring, but for Mitsuko's thick ones)
        let out = if imported && code != "MIT00" { 0.25 * ROOM } else { 0. };
        let half = Vec2::new(stage.ring.hx.into(), stage.ring.hz.into()) / UNITS + out;
        let ring = Ring::new(half, NATIVE.map(|k| hp[k] != 0), hp.iter().any(|&h| h > 0), [f32::from(stage.ring.drop) / UNITS; 4]);

        let white = r.texture(1, 1, &[255; 4]);
        let mut cycled = vec![];
        let mut parts = vec![];
        let plain = |_: usize| None;
        if imported {
            let place = Mat4::from_scale(Vec3::splat(ROOM));
            let glb = kumite_fs::read(&dir.join(format!("stages/{code}.glb")))?;
            let back = format!("{code}_background");
            let sky = ModelData::from_glb_with(&glb, None, &|n| n == back).map_err(|e| anyhow!(e))?;
            parts.extend(build(r, &sky, &white, place, What::Sky, &|_| true, &plain));
            let wall = |p: &_| data.stage.prim_node(p).strip_prefix("tmd_023_wall").and_then(|k| k.parse::<usize>().ok());
            parts.extend(build(r, &data.stage, &white, place, What::Still, &|p| wall(p).is_none(), &plain));
            for k in 0..4 {
                parts.extend(build(r, &data.stage, &white, Mat4::IDENTITY, What::Wall(k), &|p| wall(p) == Some(k), &plain));
                if let Some(m) = data.br1_walls.get(k) {
                    parts.extend(build(r, m, &white, Mat4::IDENTITY, What::Wall(k), &|_| true, &plain));
                }
            }
            for (j, m) in data.br1_props.iter().flat_map(|p| p.objects.iter().enumerate()) {
                // (as many of an object as there are slots)
                for slot in 0..8 {
                    parts.extend(build(r, m, &white, Mat4::IDENTITY, What::Prop(slot, j), &|_| true, &plain));
                }
            }
        } else {
            ensure!(data.stage_ot, "convert Bloody Roar 2 again for its arenas");
            let mut of_image = HashMap::new();
            for (i, image) in data.stage.images.iter().enumerate() {
                if let Some((clut, index)) = anim::paletted(data.stage_no, image, &data.vram) {
                    of_image.insert(i, cycled.len());
                    cycled.push(Cycled { clut, index, rows: HashMap::new() });
                }
            }
            let clut = |i: usize| of_image.get(&i).copied();
            let place = Mat4::from_scale(Vec3::splat(GROW));
            for unit in order(&data) {
                let what = match unit {
                    k @ 0..4 if data.stage_no != 4 => What::Wall(k.into()),
                    9 if data.stage_no == 2 => What::Sky,
                    8 if data.stage_no == 7 => What::Sky,
                    k if anim::objects(data.stage_no).contains(&k) => What::Object(k),
                    _ => What::Still,
                };
                parts.extend(build(r, &data.stage, &white, place, what, &|p| p.ot == Some(unit), &clut));
            }
        }
        for (k, m) in data.debris.iter().enumerate() {
            parts.extend(build(r, m, &white, Mat4::IDENTITY, What::Piece(k), &|_| true, &plain));
        }
        let props = data.br1_props.as_ref().zip(data.br1_stage.as_ref()).map(|(t, b)| RefCell::new(br1_props::Props::new(t, b)));
        // (the stage's own bank: 0x80 and on)
        let bank = if imported { data.br1_banks.get(2) } else { data.sound_banks.get(2) };
        let sounds = std::array::from_fn(|tone| crate::blows::tone(bank, tone, 60));
        let console = Console { data, stage, cycled, props, sounds, imported };
        Ok((Self { parts, console: Some(console), show: None, frame: 0, stood: NATIVE.map(|k| hp[k] > 0), white, heard: vec![] }, ring))
    }

    fn third(r: &Renderer, dir: &Path, number: usize) -> Result<(Self, Ring)> {
        let model = |file: &str| PaletteModel::from_glb(&kumite_fs::read(&dir.join(format!("models/STG/{number:03}/{file}.glb")))?).map_err(|e| anyhow!("{file}: {e}"));
        let half = BR3_FLOORS[number - 1];
        // (the last arena's floor and walls are light added to what is behind them)
        let glows = |file: &str| number == 9 && file != "0000";
        let mut parts = vec![];
        let mut acts = vec![];
        for m in show::MODELS[number - 1] {
            let shape = model(m.file)?;
            let still = shape.clip_names.is_empty() && matches!(m.way, show::Way::Stands(..));
            let what = |_: Option<usize>| if still { What::Still } else { What::Act(acts.len()) };
            draws(r, &shape, still.then(|| m.way.at(0)).flatten().map(|a| a.0), glows(m.file), &|_| None, &what, &mut parts);
            if !still {
                acts.push((m.way, shape));
            }
        }
        // (its walls are one model: a triangle belongs to the side it lies along)
        let side = |p: Vec3| {
            let p = p / Vec3::new(half.x, 1., half.y);
            (p.x.abs().max(p.z.abs()) > 0.9).then(|| (0..4).max_by(|&a, &b| p.dot(WAYS[a]).total_cmp(&p.dot(WAYS[b]))).unwrap_or(0))
        };
        draws(r, &model("0200")?, Some(Mat4::IDENTITY), glows("0200"), &side, &|k| k.map_or(What::Still, What::Wall), &mut parts);
        // (the see-through ones after everything solid)
        parts.sort_by_key(|p| p.1);
        let parts: Vec<Part> = parts.into_iter().map(|p| p.0).collect();
        ensure!(!parts.is_empty(), "empty Bloody Roar 3 arena");
        let pictures = show::PICTURES.map(|(file, image)| {
            let data = kumite_fs::read(&dir.join("game/image00").join(file)).ok()?;
            let i = br3_ti::decode(&data, image)?;
            Some(r.texture_smooth_tiled(i.width, i.height, &i.rgba))
        });
        let ring = Ring::new(half, [true; 4], true, BR3_DROPS[number - 1]);
        let show = Show { number, acts, pictures };
        Ok((Self { parts, console: None, show: Some(show), frame: 0, stood: [true; 4], white: r.texture(1, 1, &[255; 4]), heard: vec![] }, ring))
    }

    pub(super) fn camera(&self, cam: &mut Camera) {
        // (the consoles blend and shade the colours as they are shown; the third game's sky is up to 690 m away)
        cam.gamma = true;
        cam.clip = Some((0.05, 1000.));
        cam.light = self.light();
        cam.background = Some([0; 3]);
    }

    /// The light Bloody Roar 3 has on its fighters here.
    fn light(&self) -> Option<StageLight> {
        let (ambient, [key, other]) = show::LIGHTS[self.show.as_ref()?.number - 1];
        // (its fighters' own colours are about twice the picture's)
        let c = |v: [f32; 3]| Vec3::from(v) * 2.;
        Some(StageLight {
            ambient: c(ambient),
            key: c(key.0),
            toward: key.1.into(),
            material: Vec3::ONE,
            fill: Vec3::ZERO,
            pulse: None,
            more: Some([(c(other.0), other.1.into()), (Vec3::ZERO, Vec3::Y)]),
        })
    }

    /// The arena's steam, smoke and lights. `heads`: the fighters' heads and the ways they look.
    pub(super) fn sprites(&self, cam: &Camera, heads: &[(Vec3, Vec3)], sheets: &mut Vec<Sheet>) {
        let Some(s) = &self.show else { return };
        let mut all = show::sprites(s.number, self.frame as u32, heads);
        all.sort_by(|a, b| b.pos.distance_squared(cam.eye).total_cmp(&a.pos.distance_squared(cam.eye)));
        for (i, picture) in s.pictures.iter().enumerate() {
            let of = |added| all.iter().filter(|p| p.picture == i && p.added == added).flat_map(|p| p.quad(cam)).collect::<Vec<_>>();
            let (blended, added) = (of(false), of(true));
            if let Some(picture) = picture.as_ref().filter(|_| !blended.is_empty() || !added.is_empty()) {
                sheets.push((picture.clone(), blended, added, vec![]));
            }
        }
    }

    /// The scenery as this frame has it. `slam`: the walls just hit.
    pub(super) fn update(&mut self, r: &mut Renderer, cam: &Camera, frame: u64, ring: Option<&Ring>, slam: [bool; 4]) {
        let steps = frame.saturating_sub(self.frame).min(4);
        self.frame = frame;
        let stands: [bool; 4] = std::array::from_fn(|k| self.stood[k] && ring.is_none_or(|g| g.stands(k)));
        if let Some(c) = &mut self.console {
            let whole = ring.is_none_or(|g| (0..4).all(|k| g.stands(k) || !self.stood[k]));
            if whole {
                c.stage.debris.clear();
                c.stage.walls.hp.fill(if self.stood == [false; 4] { 0 } else { 180 });
            }
            for k in (0..4).filter(|&k| !stands[k] && self.stood[k]) {
                let side = NATIVE[k];
                if std::mem::take(&mut c.stage.walls.hp[side]) > 0 {
                    match &c.data.br1_stage {
                        Some(b) => c.stage.spawn_debris_br1(side, b),
                        None => c.stage.spawn_debris(side, c.data.tables.table("math.random_bytes").bytes()),
                    }
                }
            }
            for k in (0..4).filter(|&k| slam[k] && stands[k]) {
                (c.stage.walls.st[NATIVE[k]], c.stage.walls.pow[NATIVE[k]]) = (-1, 0x40);
            }
            for _ in 0..steps {
                let sounds: Vec<i16> = match &c.data.br1_stage {
                    Some(b) => c.stage.update_debris_br1(b).stage.iter().map(|&n| 0x80 + i16::from(n)).collect(),
                    None => c.stage.update_debris(c.data.stage_no).sounds,
                };
                self.heard.extend(sounds.iter().filter_map(|&n| c.sounds.get(usize::try_from(n - 0x80).ok()?)).cloned());
                c.stage.update(false);
            }
        }
        let away = (cam.eye - cam.target).with_y(0.).normalize_or_zero();
        // (a wall is drawn unless the camera looks in over it)
        let near = WAYS.map(|w| away.dot(w) > 70f32.to_radians().cos());
        let console = self.console.as_ref();
        let native = (cam.target * UNITS * Vec3::new(1., -1., -1.)).to_array().map(|v| v as i16);
        let own = Mat4::from_scale(Vec3::splat(if console.is_some_and(|c| c.imported) { ROOM / GROW } else { 1. }));
        let grow = Mat4::from_scale(Vec3::splat(GROW));
        let props = console.and_then(|c| c.props.as_ref()).map(|p| {
            let mut p = p.borrow_mut();
            p.advance(frame, 0, 0);
            let mut seen = [0; 8];
            let distance = (cam.eye.distance(cam.target) * UNITS) as i32;
            let each = p.parts(8, native.map(i32::from), distance).into_iter();
            each.map(|(j, part)| {
                seen[j] += 1;
                ((seen[j] - 1, j), grow * br1_props::model_matrix(&part, own))
            })
            .collect::<HashMap<_, _>>()
        });
        let acts: Vec<_> = self
            .show
            .iter()
            .flat_map(|s| &s.acts)
            .map(|(way, m)| {
                let (place, clip) = way.at(frame as u32)?;
                let clip = m.clip_names.get(clip).and_then(|n| m.clips.get(n));
                Some((*way, m.pose(&clip.map(|c| vec![(c, frame as f32 / 60.)]).unwrap_or_default()).into_iter().map(|j| place * j).collect::<Vec<_>>()))
            })
            .collect();
        let still = self.show.is_some();
        for p in &mut self.parts {
            let place = match p.what {
                What::Still if still => continue,
                What::Still => Some(Mat4::IDENTITY),
                What::Sky => None,
                What::Wall(k) if !stands[k] || near[k] => None,
                What::Wall(k) => {
                    let shake = console.map_or(0, |c| c.stage.walls.offset[NATIVE[k]].abs());
                    let size = console.map_or(Mat4::IDENTITY, |c| if c.imported { Mat4::from_scale(Vec3::splat(ROOM)) } else { grow });
                    Some(Mat4::from_translation(WAYS[k] * shake as f32 / UNITS) * size)
                }
                What::Object(k) => console.and_then(|c| anim::object_xf(c.data.stage_no, k, &anim::View::Frame(frame), native, &c.data.trig)).map(|m| grow * m),
                What::Prop(slot, j) => props.as_ref().and_then(|p| p.get(&(slot, j)).copied()),
                What::Piece(k) => console.and_then(|c| {
                    let d = c.stage.debris.get(k).filter(|d| d.alive != 0 && (d.alive >= 16 || d.alive & 1 != 0))?;
                    let angle = |a: i32| a as f32 * std::f32::consts::TAU / 4096.;
                    let at = Vec3::new(d.pos[0] as f32, -d.pos[1] as f32, -d.pos[2] as f32) / UNITS;
                    Some(Mat4::from_translation(at) * Mat4::from_rotation_y(angle(d.rot[1])) * Mat4::from_rotation_x(-angle(d.rot[0])) * grow * own)
                }),
                What::Veil(k) => (stands[k] && near[k]).then_some(Mat4::IDENTITY),
                What::Act(k) => {
                    p.shown = acts[k].is_some();
                    let Some((way, pose)) = &acts[k] else { continue };
                    let place = |v: &StaticVertex, j, w| {
                        let own = if *way == show::Way::Fans { show::fan(v.pos[0], frame as u32) } else { Mat4::IDENTITY };
                        (own * skinned(pose, j, w)).transform_point3(v.pos.into()).to_array()
                    };
                    let v: Vec<_> = p.rest.iter().zip(&p.joints).map(|(v, &(j, w))| StaticVertex { pos: place(v, j, w), ..*v }).collect();
                    r.update_mesh(&mut p.mesh, &v);
                    continue;
                }
            };
            if p.what == What::Sky {
                continue;
            }
            p.shown = place.is_some();
            if let Some(m) = place.filter(|_| !still) {
                let mut v: Vec<_> = p.rest.iter().map(|v| StaticVertex { pos: m.transform_point3(v.pos.into()).to_array(), ..*v }).collect();
                facing(&mut v, cam.eye);
                r.update_mesh(&mut p.mesh, &v);
            }
        }
        if let Some(c) = &mut self.console {
            for p in &mut self.parts {
                let Some(cycle) = p.clut.and_then(|i| c.cycled.get_mut(i)) else { continue };
                let Some(row) = anim::View::Frame(frame).clut_source(c.data.stage_no, cycle.clut) else { continue };
                let texture = cycle.rows.entry(row).or_insert_with(|| {
                    let colours = anim::palette(&c.data.vram);
                    let at = ((row.1 - anim::PAL_Y) * anim::PAL_W + row.0 - anim::PAL_X) as usize;
                    let texels: Vec<u8> = cycle.index.iter().flat_map(|&k| colours[(at + usize::from(k)) * 4..][..4].iter().copied()).collect();
                    r.texture(256, 256, &texels)
                });
                p.mesh.set_texture(texture.clone());
            }
            if !c.imported {
                r.set_backdrop(vec![(self.white.clone(), bands(c, cam, r.aspect()))]);
            }
        }
    }

    pub(super) fn sky(&self) -> Vec<&StaticMesh> {
        self.parts.iter().filter(|p| p.what == What::Sky).map(|p| &p.mesh).collect()
    }
    pub(super) fn meshes(&self) -> Vec<&StaticMesh> {
        self.parts.iter().filter(|p| p.what != What::Sky && p.shown).map(|p| &p.mesh).collect()
    }
}

fn skinned(pose: &[Mat4], joints: [u32; 4], weights: [f32; 4]) -> Mat4 {
    joints.iter().zip(weights).filter(|(_, w)| *w > 0.).fold(Mat4::ZERO, |m, (&j, w)| m + pose[j as usize] * w)
}

/// The stage's objects as its routine draws them, the first behind the others: what it shows on every other frame too.
fn order(data: &fight_data::Loaded) -> Vec<u8> {
    let count = data.stage.prims.iter().filter_map(|p| p.ot).filter(|&u| u != FLOOR).map(|u| u + 1).max().unwrap_or(0);
    let slots = data.tables.table("stage.object_slots");
    let empty = |k: u8| k < 23 && slots.u8(23 * data.stage_no + usize::from(k)) == 0xFF;
    let [mut all, other] = [1, 2].map(|n| {
        let mut v = anim::sorts(data.stage_no, &anim::View::Frame(n), count, &empty, [0; 3], &data.trig);
        v.reverse();
        v
    });
    for (i, o) in other.into_iter().enumerate() {
        if !all.iter().any(|a| a.1 == o.1) {
            all.insert(i.min(all.len()), o);
        }
    }
    all.sort_by_key(|u| std::cmp::Reverse(u.0));
    let mut units: Vec<u8> = all.into_iter().map(|u| u.1).collect();
    // (the far walls are its nearest)
    units.extend((0..4).filter(|_| data.stage_no != 4 && data.stage_no < 9));
    units
}

/// The two colours behind Bloody Roar 2's scenery, which meet at the horizon.
fn bands(c: &Console, cam: &Camera, aspect: f32) -> Vec<StaticVertex> {
    let ahead = cam.target - cam.eye;
    let yaw = (ahead.x.atan2(-ahead.z) * 4096. / std::f32::consts::TAU) as i16;
    let vp = cam.projection(aspect) * cam.view();
    let row = |p: [i32; 3]| {
        let q = vp * (Vec3::new(p[0] as f32, -p[1] as f32, -p[2] as f32) / UNITS).extend(1.);
        (q.w > 0.).then_some(240. - 240. * q.y / q.w)
    };
    let b = backdrop::backdrop(&c.data.tables, &c.data.trig, c.data.stage_no, yaw, 0, row);
    let y = 1. - b.rows as f32 / 240.;
    // (a backdrop's -1 to 1 is a 4:3 picture in the middle of the window)
    let wide = (aspect * 0.75).max(1.);
    let high = (4. / 3. / aspect).max(1.);
    let quad = |low: f32, top: f32, colour: [u8; 3]| {
        let [r, g, b] = colour.map(|v| f32::from(v) / 255.);
        [(-wide, top), (-wide, low), (wide, top), (wide, top), (-wide, low), (wide, low)].map(|(x, y)| StaticVertex {
            pos: [x, y * high, 0.],
            uv: [0.; 2],
            color: [r, g, b, 1.],
            cell: [0.; 4],
            normal: [0.; 4],
        })
    };
    [quad(y, 1., b.top), quad(-1., y, b.bottom)].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_triangle_is_seen_from_its_front_only() {
        let v = |pos| StaticVertex { pos, uv: [0.; 2], color: [1.; 4], cell: [0.; 4], normal: [0.; 4] };
        let shape = [v([0., 0., 0.]), v([1., 0., 0.]), v([0., 1., 0.])];
        let area = |eye: Vec3| {
            let mut t = shape;
            facing(&mut t, eye);
            let [a, b, c] = t.map(|v| Vec3::from(v.pos));
            (b - a).cross(c - a).length()
        };
        assert_eq!((area(Vec3::Z), area(-Vec3::Z)), (1., 0.));
    }
}
