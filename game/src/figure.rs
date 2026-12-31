//! The chosen fighters standing on the selection page: each in his own game's stance and the chosen outfit.
use super::*;
use glam::Mat4;
use ok_pak_common::versus::View;

#[cfg(test)]
mod measure;

/// What the picture shows from top to bottom, in metres, where the figures stand: small, as Tekken 4's coats lie so
/// close to the skin that a farther camera cannot tell them apart.
const HIGH: f32 = 1.25;
const FOV: f32 = 14.;

/// The model of any body but Tekken's, in the pose `paired` or in his own as `growth` has it.
pub(super) fn show<'a>(
    r: &Renderer,
    body: &'a Body,
    f: &Fighter,
    paired: Option<&[Mat4]>,
    growth: Option<Mat4>,
    light: Option<&gpu::StageLight>,
    caster: Option<&'a soul::Caster>,
    models: &mut Vec<&'a SkinnedModel>,
    souls: &mut Vec<&'a gpu::StaticMesh>,
) -> Result<()> {
    let grow = growth.unwrap_or(Mat4::IDENTITY);
    let world = paired;
    let own = native(growth, paired);
    let paired = own.as_deref().or(paired);
    match (body, f) {
        (Body::Doa(b), Fighter::Doa(d, _)) => models.extend(b.draw(r, d, paired, light, grow)),
        (Body::Soul(b), Fighter::Soul(_)) => {
            b.meshes(souls);
            models.extend(caster.map(soul::Caster::model));
        }
        (Body::Mkd(b), Fighter::Mkd(_)) => {
            b.models(models);
            b.meshes(souls);
        }
        (Body::Tobal(m), Fighter::Tobal(f)) => {
            let pose = paired.map_or_else(|| f.matrices(), <[_]>::to_vec);
            r.update_bones(m, &pose.into_iter().map(|m| grow * m).collect::<Vec<_>>());
            models.push(&**m);
        }
        (Body::Bronx(b), Fighter::Bronx(f)) => {
            let pose = paired.map_or_else(|| f.matrices(), <[_]>::to_vec);
            r.update_bones(&b.skin, &pose.iter().zip(f.inverse_bind()).map(|(m, rest)| grow * *m * *rest).collect::<Vec<_>>());
            models.push(&b.skin);
        }
        (Body::Native(b), Fighter::Native(f)) => b.draw(r, &**f, paired, grow, models),
        (Body::Psx(b), Fighter::Psx(f)) => models.extend(b.draw(r, f, paired, grow)),
        (Body::Beast(b), Fighter::BloodyRoar(f)) => models.extend(b.draw(r, f, paired, grow)),
        (Body::Virtua(b), Fighter::Virtua(v)) => {
            let own = grown_pose(growth, world, || v.setup.pose(0, &v.fight.f[0]));
            models.extend(b.draw(r, &v.setup, &v.fight, own.as_deref().or(world))?)
        }
        _ => bail!("body does not match active controller"),
    }
    Ok(())
}
/// A Tekken fighter's own pose, where it stands, and his skeleton.
pub(super) fn tekken_pose(f: &Fighter) -> Result<(Vec<Mat4>, Mat4, &ok_pak_assets::Character)> {
    Ok(match f {
        Fighter::Tekken(_, t) => {
            let (p, m) = t.pose(0);
            (p, m, &t.bodies[0].character)
        }
        Fighter::Tekken4(t) => {
            let (p, m) = t.crossover_pose(0);
            (p, m, &*t.characters[0])
        }
        _ => bail!("missing Tekken controller"),
    })
}
/// The cloth of a Tekken 4 coat where it hangs, for the joints `skin` in the fight's own size.
pub(super) fn coat(r: &Renderer, model: &SkinnedModel, t: &tekken::t4::T4Fight, hang: Option<&tekken::t4::Hang>, skin: &[Mat4]) {
    if let Some((first, v)) = t.crossover_cloth(hang, skin) {
        let v: Vec<_> = v.iter().map(|v| SkinVertex { pos: v.pos, uv: v.uv, joints: v.joints, weights: v.weights, normal: v.normal, look: v.look }).collect();
        r.update_vertices(model, first, &v);
    }
}

struct Figure {
    fighter: Fighter,
    body: Body,
    sway: tekken::Cloth,
    frame: u64,
    /// So much larger than he is.
    size: f32,
}
impl Figure {
    fn load(r: &Renderer, root: &Path, key: &str, front: Vec3) -> Result<Self> {
        let (mut fighter, body) = load::alone(r, root, &Choice::parse(key)?)?;
        fighter.reset(Vec3::ZERO, front * 2.5, true);
        let mut one = Self { fighter, body, sway: Default::default(), frame: 0, size: 1. };
        // (the first frames may still turn to the foe)
        for _ in 0..8 {
            one.step(front);
        }
        let pose = one.fighter.pose(0);
        // (joints without a body part may be higher than his head)
        let head = one.fighter.rig(0).and_then(|rig| Some(pose.get(rig.slot(ok_pak_common::rig::Joint::Head)?)?.w_axis.y)).filter(|y| *y > 0.2);
        let top = head.unwrap_or_else(|| pose.iter().map(|m| m.w_axis.y).filter(|y| y.is_finite()).fold(0.5f32, f32::max));
        one.size = (1.85 / (top + 0.2)).min(1.25);
        Ok(one)
    }
    fn step(&mut self, front: Vec3) {
        let at = self.fighter.position();
        let foe = View { position: at + front * 2.5, forward: -front, health: 10000, ..View::default() };
        self.fighter.advance(Pad::default(), &foe, Vec3::Y.cross(front), CrossPhase::Fight);
        self.frame += 1;
    }
    /// Where he is, moved to `at`.
    fn place(&self, at: Vec3) -> Mat4 {
        Mat4::from_translation(at) * Mat4::from_scale(Vec3::splat(self.size)) * Mat4::from_translation(-self.fighter.position().with_y(0.))
    }
    fn prepare(&mut self, r: &Renderer, place: Mat4, cam: &Camera) -> Result<()> {
        let own = || self.fighter.pose(0).into_iter().map(|m| place * m).collect::<Vec<_>>();
        match (&mut self.body, &self.fighter) {
            (Body::Soul(b), Fighter::Soul(guest)) => b.prepare_guest(r, guest, Some(&guest.matrices().into_iter().map(|m| place * m).collect::<Vec<_>>()))?,
            (Body::Mkd(b), Fighter::Mkd(guest)) => b.prepare(r, guest, own(), cam.eye, (cam.eye, cam.target), gpu::DEFAULT_LIGHT),
            (Body::Tekken(model), f) => {
                let (mut pose, stand, character) = tekken_pose(f)?;
                if !character.cloth.is_empty() {
                    self.sway.apply(character, self.frame, stand, &mut pose, &[], Vec3::ZERO);
                }
                if let Fighter::Tekken4(t) = f {
                    coat(r, model, t, None, &character.skin_matrices(&pose, stand));
                }
                r.update_bones(model, &character.skin_matrices(&pose, place * stand));
            }
            _ => {}
        }
        Ok(())
    }
}

/// One player's place on the page.
#[derive(Default)]
struct Stand {
    key: String,
    since: Option<Instant>,
    figure: Option<Figure>,
}
#[derive(Default)]
pub(crate) struct Stands {
    all: [Stand; MAX],
    since: Option<Instant>,
    left: f32,
    /// What is behind them, kept while its picture is on the screen.
    behind: Option<gpu::StaticMesh>,
}
impl Stands {
    /// `who`: the choice, where he stands (his feet's middle and his height, in shares of the picture) and whether he
    /// looks to the right. `slabs`: what is behind them, corners in shares of the picture and a colour.
    pub(crate) fn show(&mut self, r: &mut Renderer, root: &Path, who: &[(String, [f32; 3], bool)], slabs: &[([[f32; 2]; 4], [u8; 3])], still: bool) -> Result<()> {
        let now = Instant::now();
        self.left += self.since.replace(now).map_or(0., |t| now.duration_since(t).as_secs_f32().min(0.1) * 60.);
        let steps = std::mem::take(&mut self.left);
        self.left = steps.fract();
        let mut cam = Camera::new(Vec3::Z * (HIGH * 0.5 / (FOV * 0.5).to_radians().tan()), Vec3::ZERO, FOV.to_radians());
        cam.background = Some([13, 14, 20]);
        cam.light = Some(gpu::StageLight { ambient: Vec3::splat(0.6), key: Vec3::splat(0.5), toward: gpu::DEFAULT_LIGHT, material: Vec3::ONE, fill: Vec3::ZERO, pulse: None, more: None });
        let mut busy = false;
        for (stand, (key, [x, y, high], right)) in self.all.iter_mut().zip(who) {
            // (he looks at the players, turned a little to the others)
            let front = Vec3::new(if *right { 0.62 } else { -0.62 }, 0., 0.78);
            if stand.key != *key {
                *stand = Stand { key: key.clone(), since: Some(now), figure: None };
            }
            // (nobody loads whom the cursor runs over, and one picture loads one)
            if !busy && stand.since.is_some_and(|t| t.elapsed().as_millis() >= 180) {
                (busy, stand.since) = (true, None);
                stand.figure = Figure::load(r, root, key, front).inspect_err(|e| log::warn!("no figure of {key}: {e:#}")).ok();
            }
            let Some(one) = &mut stand.figure else { continue };
            for _ in 0..if still { 0 } else { steps as u32 } {
                one.step(front);
            }
            let at = Vec3::new((x - 0.5) * HIGH * r.aspect(), (0.5 - y) * HIGH, 0.);
            let place = Mat4::from_translation(at) * Mat4::from_scale(Vec3::splat(high * HIGH / 2.)) * one.place(Vec3::ZERO);
            one.prepare(r, place, &cam)?;
        }
        // (so far behind that no arm reaches them)
        const BACK: f32 = 4.;
        let far = 1. + BACK / cam.eye.z;
        let behind: Vec<_> = slabs
            .iter()
            .enumerate()
            .flat_map(|(n, (corners, color))| {
                let z = BACK - n as f32 * 0.01;
                let [r8, g, b] = color.map(|v| (f32::from(v) / 255.).powf(2.2));
                let at = |k: usize| gpu::StaticVertex {
                    pos: [(corners[k][0] - 0.5) * HIGH * r.aspect() * far, (0.5 - corners[k][1]) * HIGH * far, -z],
                    uv: [0.5; 2],
                    color: [r8, g, b, 1.],
                    cell: [0.; 4],
                    normal: [0.; 4],
                };
                [0, 1, 2, 0, 2, 3].map(at)
            })
            .collect();
        self.behind = (!behind.is_empty()).then(|| r.static_mesh(&behind, &(0..behind.len() as u32).collect::<Vec<_>>(), r.texture(1, 1, &[255; 4])));
        let (mut models, mut souls) = (vec![], Vec::from_iter(&self.behind));
        for (stand, (_, [x, y, high], _)) in self.all.iter().zip(who) {
            let Some(one) = &stand.figure else { continue };
            let at = Vec3::new((x - 0.5) * HIGH * r.aspect(), (0.5 - y) * HIGH, 0.);
            let place = Mat4::from_translation(at) * Mat4::from_scale(Vec3::splat(high * HIGH / 2.)) * one.place(Vec3::ZERO);
            if let Body::Tekken(model) = &one.body {
                models.push(&**model);
            } else {
                show(r, &one.body, &one.fighter, None, Some(place), cam.light.as_ref(), None, &mut models, &mut souls)?;
            }
        }
        r.render_with(&cam, &[], &souls, &models, None, &[], None)?;
        Ok(())
    }
}

#[test]
#[ignore = "requires all local converted game packs"]
fn everybody_stands_on_the_page() {
    use ok_pak_common::rig::Joint;
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").unwrap());
    let front = Vec3::new(0.62, 0., 0.78);
    let wrong = |key: &String| {
        let mut one = match Figure::load(&Renderer { size: [320., 180.] }, &root, key, front) {
            Ok(one) => one,
            Err(e) => return Some(format!("{key}: {e:#}")),
        };
        for _ in 0..30 {
            one.step(front);
        }
        // (the head alone: some skeletons keep unused joints far away, one creature its hips)
        let slot = one.fighter.rig(0)?.slot(Joint::Head)?;
        let head = (one.place(Vec3::ZERO) * *one.fighter.pose(0).get(slot)?).w_axis.truncate();
        (!(0.05..2.6).contains(&head.y) || head.with_y(0.).length() > 1.2).then(|| format!("{key}: head {head:.2}"))
    };
    // (every third of each game, the first and the last outfit in turn: all take minutes)
    let menu = crate::selector::menu(&root);
    let all = menu.games.iter().flat_map(|g| g.fighters.iter().step_by(3)).enumerate();
    let keys: Vec<_> = all.map(|(i, f)| if i % 2 == 0 { f.choices.last() } else { f.choices.first() }.unwrap().clone()).collect();
    let wrong: Vec<_> = std::thread::scope(|s| {
        let (keys, wrong) = (&keys, &wrong);
        let hands: Vec<_> = (0..4).map(|n| s.spawn(move || keys.iter().skip(n).step_by(4).filter_map(wrong).collect::<Vec<_>>())).collect();
        hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{wrong:#?}");
}
