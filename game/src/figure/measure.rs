//! How thick everybody's limbs are drawn: `docs/fighter-bodies.txt`, which the rules strike at.
use super::*;
use crate::rules::flesh::{slot, Flesh, HANDS, LIMBS, TIPS};
use kumite_sdk::{
    gpu::{Op, SkinVertex, StaticVertex},
    Call,
};
use ok_pak_common::rig::{Joint, Rig};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

/// A mesh the engine was sent, and where its corners were drawn last.
#[derive(Default)]
struct Mesh {
    skin: Vec<SkinVertex>,
    faces: Vec<u32>,
    drawn: Vec<Vec3>,
}
fn listen() -> Rc<RefCell<BTreeMap<u32, Mesh>>> {
    let seen = Rc::new(RefCell::new(BTreeMap::<u32, Mesh>::new()));
    let to = seen.clone();
    let corners = |v: &[u8]| bytemuck::pod_collect_to_vec::<u8, StaticVertex>(v).iter().map(|v| Vec3::from(v.pos)).collect();
    kumite_sdk::set_handler(move |call| {
        let mut all = to.borrow_mut();
        match call {
            Call::Gpu(Op::Model { id, vertices, indices, .. }) => {
                all.insert(id, Mesh { skin: bytemuck::pod_collect_to_vec(vertices), faces: bytemuck::pod_collect_to_vec(indices), drawn: vec![] });
            }
            Call::Gpu(Op::ModelBones { id, bones }) => {
                let bones: Vec<Mat4> = bytemuck::pod_collect_to_vec(bones);
                let m = all.entry(id).or_default();
                let at = |v: &SkinVertex| v.joints.iter().zip(v.weights).filter(|j| j.1 > 0.).map(|(&j, w)| bones.get(j as usize).map_or(Vec3::NAN, |b| b.transform_point3(v.pos.into()) * w)).sum();
                m.drawn = m.skin.iter().map(at).collect();
            }
            // (these are posed already)
            Call::Gpu(Op::ModelVertices { id, shadow: false, vertices, .. }) => {
                all.entry(id).or_default().drawn = bytemuck::pod_collect_to_vec::<u8, SkinVertex>(vertices).iter().map(|v| Vec3::from(v.pos)).collect();
            }
            Call::Gpu(Op::Mesh { id, vertices, indices, .. }) => {
                all.insert(id, Mesh { faces: bytemuck::pod_collect_to_vec(indices), drawn: corners(vertices), ..Mesh::default() });
            }
            Call::Gpu(Op::MeshVertices { id, vertices }) => all.entry(id).or_default().drawn = corners(vertices),
            _ => {}
        }
        None
    });
    seen
}
/// Points all over the triangles, how much of the skin each stands for (a face has more corners than a back), and the
/// joint it hangs on.
fn skin(m: &Mesh) -> impl Iterator<Item = (Vec3, f32, Option<u16>)> + '_ {
    m.faces.as_chunks::<3>().0.iter().map(|t| ([0, 1, 2].map(|i| m.drawn.get(t[i] as usize).copied()), m.skin.get(t[0] as usize).map(|v| v.joints[0]))).flat_map(|(t, joint)| {
        let [a, b, c] = t.map(|p| p.unwrap_or(Vec3::NAN));
        let area = (b - a).cross(c - a).length();
        let n = if area > 1e-7 { (a.distance(b).max(b.distance(c)).max(c.distance(a)) / 0.06).ceil().clamp(1., 8.) as u32 } else { 0 };
        (0..n).flat_map(move |i| (0..n - i).map(move |j| (i, j))).map(move |(i, j)| {
            let [u, v] = [i, j].map(|k| (k as f32 + 1. / 3.) / n as f32);
            (a + (b - a) * u + (c - a) * v, area / (n * (n + 1) / 2) as f32, joint)
        })
    })
}

impl Figure {
    fn draw(&mut self, r: &Renderer, seen: &RefCell<BTreeMap<u32, Mesh>>) -> Result<()> {
        seen.borrow_mut().values_mut().for_each(|m| m.drawn.clear());
        self.prepare(r, Mat4::IDENTITY, &Camera::new(Vec3::Z * 5., Vec3::Y, 0.5))?;
        if !matches!(self.body, Body::Tekken(_)) {
            show(r, &self.body, &self.fighter, None, Some(Mat4::IDENTITY), None, None, &mut vec![], &mut vec![])?;
        }
        Ok(())
    }
}

/// The value below which so large a share of the weight lies.
fn at(v: &mut [(f32, f32)], share: f32) -> Option<f32> {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut left = v.iter().map(|p| p.1).sum::<f32>() * share;
    v.iter()
        .find(|p| {
            left -= p.1;
            left <= 0.
        })
        .map(|p| p.0)
}

/// His limbs in this picture, each as wide as its middle is off the bone: skirts, wings and hair lie farther out.
/// `slots`: the skin's joints are the pose's.
fn limbs(rig: &Rig, pose: &[Mat4], points: impl Iterator<Item = (Vec3, f32, Option<u16>)>, slots: bool) -> ([Option<f32>; LIMBS.len()], [Option<(Vec3, f32)>; TIPS.len()]) {
    let place = |j: Joint| pose.get(slot(rig, j)?).map(|m| m.w_axis.truncate());
    let ends = LIMBS.map(|(a, b)| place(a).zip(place(b)));
    let (mut off, mut tips) = (LIMBS.map(|_| vec![]), TIPS.map(|_| vec![]));
    let head = rig.slot(Joint::Head).filter(|_| slots).map_or(vec![], |i| rig.descendants(&[i]));
    for (p, area, joint) in points {
        // (True Ogre's is as far ahead of his neck as his shoulders are aside)
        if joint.is_some_and(|j| head.contains(&j.into())) {
            tips[0].push((p, area));
            continue;
        }
        let gap = |i: usize| {
            let (a, b) = ends[i]?;
            let t = (p - a).dot(b - a) / (b - a).length_squared().max(1e-6);
            Some((i, t, p.distance(a.lerp(b, t.clamp(0., 1.)))))
        };
        let Some((i, t, d)) = (0..LIMBS.len()).filter_map(gap).min_by(|a, b| a.2.total_cmp(&b.2)) else { continue };
        match TIPS.iter().position(|tip| tip.0 == LIMBS[i].1) {
            Some(k) if t > 1. => tips[k].push((p, area)),
            _ => off[i].push((d, area)),
        }
    }
    let wide = off.map(|mut v| at(&mut v, 0.4));
    // (True Ogre's head is as large as a man's chest)
    let giant = wide[0].map_or(1., |w| (w / 0.15).clamp(1., 2.));
    let mut k = 0;
    let tips = tips.map(|v| {
        let (joint, reach) = TIPS[k];
        k += 1;
        let (joint, own) = (place(joint)?, rig.slot(joint)?);
        // (weapons and horns go on where the hand and the head end)
        let near: Vec<_> = v.into_iter().filter(|p| p.0.distance(joint) < reach * giant).collect();
        let axis = |f: fn(Vec3) -> f32| at(&mut near.iter().map(|p| (f(p.0), p.1)).collect::<Vec<_>>(), 0.5);
        let middle = Vec3::new(axis(|p| p.x)?, axis(|p| p.y)?, axis(|p| p.z)?);
        let r = at(&mut near.iter().map(|p| (p.0.distance(middle), p.1)).collect::<Vec<_>>(), 0.6)?;
        let turn = pose[own].to_scale_rotation_translation().1;
        Some((turn.inverse() * (middle - joint), r))
    });
    (wide, tips)
}

/// Where every corner beyond a hand has been, by that hand's own axes.
#[derive(Default)]
struct Held([BTreeMap<(u32, usize), Vec<Vec3>>; HANDS.len()]);
impl Held {
    /// `clear`: only what is nearer to that arm than to the rest of him.
    fn see(&mut self, rig: &Rig, pose: &[Mat4], drawn: &BTreeMap<u32, Mesh>, clear: bool) {
        let place = |j: Joint| pose.get(slot(rig, j)?).map(|m| m.w_axis.truncate());
        let limbs: Vec<_> = LIMBS.iter().filter(|l| !HANDS.contains(l)).filter_map(|&(a, b)| place(a).zip(place(b))).collect();
        let off = |p: Vec3, (a, b): (Vec3, Vec3)| {
            let t = (p - a).dot(b - a) / (b - a).length_squared().max(1e-6);
            (t, p.distance(a.lerp(b, t.clamp(0., 1.))))
        };
        for ((elbow, hand), all) in HANDS.into_iter().zip(&mut self.0) {
            let (Some(elbow), Some(m)) = (place(elbow), rig.slot(hand).and_then(|i| pose.get(i))) else { continue };
            let (wrist, turn) = (m.w_axis.truncate(), m.to_scale_rotation_translation().1.inverse());
            for (id, m) in drawn {
                for (n, &p) in m.drawn.iter().enumerate().filter(|p| p.1.is_finite()) {
                    // (a stiff wrist takes the sleeve along)
                    let (t, d) = off(p, (elbow, wrist));
                    if (t > 1. || d > 0.2) && (!clear || limbs.iter().all(|l| off(p, *l).1 > d)) {
                        all.entry((*id, n)).or_default().push(turn * (p - wrist));
                    }
                }
            }
        }
    }
    /// The farthest corner that keeps its place in the hand for that many pictures, if it is a weapon's.
    fn ends(&self, times: usize) -> [Vec3; HANDS.len()] {
        let still = |v: &Vec<Vec3>| {
            let middle = Vec3::from([0, 1, 2].map(|k| at(&mut v.iter().map(|p| (p[k], 1.)).collect::<Vec<_>>(), 0.5).unwrap_or(0.)));
            (v.iter().filter(|p| p.distance(middle) < 0.05).count() >= times && middle.length() > 0.35).then_some(middle)
        };
        self.0.each_ref().map(|all| all.values().filter_map(still).max_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).unwrap_or_default())
    }
}
/// What he holds in his stance: some games' weapons change hands in every other move.
fn stance(root: &Path, key: &str) -> Result<[Vec3; HANDS.len()]> {
    let seen = listen();
    let r = Renderer { size: [320., 180.] };
    let mut one = Figure::load(&r, root, key, Vec3::X)?;
    let (mut held, mut hands) = (Held::default(), None);
    for _ in 0..12 {
        (0..5).for_each(|_| one.step(Vec3::X));
        let Some(rig) = one.fighter.rig(0) else { break };
        one.draw(&r, &seen)?;
        let pose = one.fighter.pose(0);
        held.see(&rig, &pose, &seen.borrow(), true);
        hands = Some(HANDS.map(|h| {
            rig.slot(h.1).and_then(|i| pose.get(i)).map_or(Mat4::IDENTITY, |m| {
                let (_, turn, at) = m.to_scale_rotation_translation();
                Mat4::from_rotation_translation(turn, at)
            })
        }));
    }
    let mut ends = held.ends(8);
    // (a pole goes through the other hand too, and either may be the one it hangs on)
    if let Some(hands) = hands {
        for (k, other) in [(0, 1), (1, 0)] {
            let way = hands[other].transform_vector3(ends[other]);
            let from = hands[other].w_axis.truncate();
            let to = hands[k].w_axis.truncate();
            if ends[k] == Vec3::ZERO && way != Vec3::ZERO && (to - from).reject_from(way).length() < 0.15 {
                ends[k] = hands[k].inverse().transform_point3(from + way);
            }
        }
    }
    Ok(ends)
}

/// The games of people with weapons.
const ARMED: [&str; 5] = ["sc2:", "bushidoblade2:", "toshinden2:", "lastbronx:", "ehrgeiz:"];

/// Every form of one fighter in a few poses. An arm across the chest takes some of it for its own: the least counts.
fn body(root: &Path, key: &str) -> Result<BTreeMap<usize, Flesh>> {
    let seen = listen();
    let r = Renderer { size: [320., 180.] };
    let mut one = Figure::load(&r, root, key, Vec3::X)?;
    let mut forms: BTreeMap<usize, Vec<_>> = BTreeMap::new();
    let mut held = Held::default();
    for frame in 0..600u32 {
        // (each button in turn, which is how the beasts come out too)
        let pad = Pad { buttons: if frame % 40 >= 34 { 15 - (frame / 40 % 15) as u8 } else { 0 }, ..Pad::default() };
        let at = one.fighter.position();
        let foe = View { position: at + Vec3::X * 2.5, forward: Vec3::NEG_X, health: 10000, ..View::default() };
        one.fighter.advance(pad, &foe, Vec3::X, CrossPhase::Fight);
        if frame % 20 != 0 {
            continue;
        }
        one.draw(&r, &seen)?;
        let Some(rig) = one.fighter.rig(0) else { return Ok(BTreeMap::new()) };
        if one.fighter.form_index() == 0 {
            held.see(&rig, &one.fighter.pose(0), &seen.borrow(), false);
        }
        forms.entry(one.fighter.form_index()).or_default().push(limbs(
            &rig,
            &one.fighter.pose(0),
            seen.borrow().values().flat_map(skin).filter(|p| p.0.is_finite()),
            matches!(one.body, Body::Tekken(_)),
        ));
    }
    let mut grips = held.ends(22);
    if ARMED.iter().any(|g| key.starts_with(g)) {
        for (grip, own) in grips.iter_mut().zip(stance(root, key)?) {
            *grip = if own.length() > grip.length() { own } else { *grip };
        }
    }
    let quarter = |v: Vec<f32>| at(&mut v.into_iter().map(|v| (v, 1.)).collect::<Vec<_>>(), 0.25);
    Ok(forms
        .into_iter()
        .map(|(form, all)| {
            let mut wide: [f32; LIMBS.len()] = std::array::from_fn(|i| quarter(all.iter().filter_map(|p| p.0[i]).collect()).unwrap_or(0.));
            // (wide on one side only, or below the knee, is a sleeve, a wing or a skirt)
            for (l, r) in [(2, 5), (3, 6), (4, 7), (8, 10), (9, 11)] {
                if wide[l].min(wide[r]) > 0. {
                    (wide[l], wide[r]) = (wide[l].min(wide[r]), wide[l].min(wide[r]));
                }
            }
            // (a tail is no belly)
            if wide[3] > 0. {
                (wide[0], wide[1]) = (wide[0].min((wide[3] * 2.5).max(0.25)), wide[1].min((wide[3] * 2.5).max(0.25)));
            }
            for (thigh, shin) in [(8, 9), (10, 11)] {
                wide[shin] = wide[shin].min(wide[thigh] * 0.9);
            }
            let tips = std::array::from_fn(|i| {
                let mut of: Vec<_> = all.iter().filter_map(|p| p.1[i]).collect();
                of.sort_by(|a, b| a.1.total_cmp(&b.1));
                of.get(of.len() / 4).copied().unwrap_or_default()
            });
            (form, Flesh { wide, tips, grips: if form == 0 { grips } else { Default::default() } })
        })
        .collect())
}

#[test]
#[ignore = "requires all local converted game packs"]
fn everybodys_body_is_in_the_table() {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").unwrap());
    let only = std::env::var("ONLY").unwrap_or_default();
    let menu = crate::selector::menu(&root);
    let all: Vec<_> = menu.games.iter().flat_map(|g| g.fighters.iter().map(|f| (g.game, f.label.clone(), f.choices[0].clone()))).filter(|k| k.2.starts_with(&only)).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut rows: Vec<String> = std::thread::scope(|s| {
        let work = || {
            let mut out = vec![];
            while let Some((game, label, key)) = all.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                match body(&root, key) {
                    Ok(forms) if !forms.is_empty() => out.extend(forms.iter().map(|(form, f)| format!("{} {} {form} {f}", game.kind(), norm(label)))),
                    e => out.push(format!("! {key} {label}: {:?}", e.err())),
                }
            }
            out
        };
        let hands: Vec<_> = (0..6).map(|_| s.spawn(work)).collect();
        hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    rows.sort();
    let new = rows.join("\n") + "\n";
    if let Some(to) = std::env::var_os("WRITE_BODIES") {
        std::fs::write(to, new).unwrap();
        return;
    }
    let old: std::collections::BTreeSet<_> = include_str!("../../../docs/fighter-bodies.txt").lines().collect();
    let wrong: Vec<_> = rows.iter().filter(|r| !old.contains(r.as_str())).collect();
    assert!(wrong.is_empty(), "not as in the table (WRITE_BODIES=docs/fighter-bodies.txt writes it): {wrong:#?}");
}
