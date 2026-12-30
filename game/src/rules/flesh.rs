//! What a blow has to touch: everybody's limbs as wide as they are drawn. The games' own volumes differ too much to
//! meet: one leaves the shins out, another has spheres twice as wide as the man, a third a few in all.
use super::*;
use glam::{Mat4, Quat};
use ok_pak_common::rig::{
    Joint::{self, *},
    Rig,
};
use tekken_sim::crossover::Sweep;

pub(crate) const LIMBS: [(Joint, Joint); 13] = [
    (Hips, Chest),
    (Chest, Head),
    (Chest, ArmL),
    (ArmL, ElbowL),
    (ElbowL, HandL),
    (Chest, ArmR),
    (ArmR, ElbowR),
    (ElbowR, HandR),
    (ThighL, KneeL),
    (KneeL, FootL),
    (ThighR, KneeR),
    (KneeR, FootR),
    (ThighL, ThighR),
];
/// The ends beyond the last joints, and how far they may reach.
pub(crate) const TIPS: [(Joint, f32); 5] = [(Head, 0.35), (HandL, 0.25), (HandR, 0.25), (FootL, 0.3), (FootR, 0.3)];
pub(crate) const HANDS: [(Joint, Joint); 2] = [(ElbowL, HandL), (ElbowR, HandR)];

/// Where a joint is in the pose. (XTAL's head sits on the hips)
pub(crate) fn slot(rig: &Rig, j: Joint) -> Option<usize> {
    rig.slot(j).or_else(|| (j == Chest).then(|| rig.slot(Hips)).flatten())
}

/// One form of a fighter, in metres of his own game.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Flesh {
    /// Half the width of each limb.
    pub wide: [f32; LIMBS.len()],
    /// Middle, by the joint's own axes, and size of each end.
    pub tips: [(Vec3, f32); TIPS.len()],
    /// The far end of the weapon in each hand, by the hand's own axes.
    pub grips: [Vec3; HANDS.len()],
}
/// In centimetres, as the table has it.
impl std::fmt::Display for Flesh {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let ends = self.tips.iter().flat_map(|t| [t.0.x, t.0.y, t.0.z, t.1]).chain(self.grips.iter().flat_map(|g| g.to_array()));
        let all: Vec<_> = self.wide.into_iter().chain(ends).map(|v| format!("{:.0}", v * 100. + 0.)).collect();
        f.write_str(&all.join(" "))
    }
}

/// One fighter's body, in each of the forms a fight may change it to, and the bones it goes by.
#[derive(Clone, Default)]
pub(crate) struct Body {
    forms: [Option<Flesh>; 2],
    rigs: [std::sync::OnceLock<Option<Rig>>; participants::FORMS],
}
impl Body {
    /// `name`: as the game shows it.
    pub fn of(title: Title, name: &str) -> Self {
        let name = crate::norm(name);
        let mut forms = [None; 2];
        for l in include_str!("../../../docs/fighter-bodies.txt").lines() {
            let mut cells = l.split(' ');
            if (cells.next(), cells.next()) != (Some(title.kind()), Some(&name)) {
                continue;
            }
            if let Some(form) = cells.next().and_then(|n| forms.get_mut(n.parse::<usize>().ok()?)) {
                let mut cm = cells.map(|v| v.parse::<f32>().unwrap_or(0.) / 100.);
                let mut next = || cm.next().unwrap_or(0.);
                *form = Some(Flesh {
                    wide: std::array::from_fn(|_| next()),
                    tips: std::array::from_fn(|_| (Vec3::new(next(), next(), next()), next())),
                    grips: std::array::from_fn(|_| Vec3::new(next(), next(), next())),
                });
            }
        }
        Self { forms, rigs: Default::default() }
    }
    fn flesh(&self, f: &Fighter) -> Option<&Flesh> {
        // (Budokai 3's people change their hair and their strength, not their build)
        let form = if matches!(f, Fighter::Native(_)) { 0 } else { f.form_index() };
        self.forms.get(form)?.as_ref()
    }
    /// Turns the hands of one who lies in another game's motion, so that no weapon stands on end or goes into the
    /// `floor`: the other game's hands are empty.
    pub fn lay(&self, form: usize, rig: &Rig, pose: &mut [Mat4], floor: f32) {
        // (the hips' height at which a weapon lies level, and at which it is as free as the hand)
        const LOW: f32 = 0.3;
        const HIGH: f32 = 0.7;
        const LEVEL: f32 = 0.06;
        let Some(flesh) = self.forms.get(form).or(self.forms.first()).and_then(Option::as_ref) else { return };
        let at = |pose: &[Mat4], j| Some(pose.get(rig.slot(j)?)?.w_axis.truncate());
        let (Some(hips), Some(head)) = (at(pose, Hips), at(pose, Head)) else { return };
        let steep = LEVEL + (1. - LEVEL) * ((hips.y - floor - LOW) / (HIGH - LOW)).clamp(0., 1.);
        for ((_, hand), grip) in HANDS.into_iter().zip(flesh.grips) {
            let Some(slot) = rig.slot(hand).filter(|i| *i < pose.len()) else { continue };
            let below: Vec<_> = rig.descendants(&[slot]).into_iter().filter(|i| *i < pose.len()).collect();
            let at = pose[slot].w_axis.truncate();
            // shortcut: a third section keeps its angle to the second, level each by its own length if it shows
            // (the far section of a staff or of a pair of sticks on a chain)
            let far = |pose: &[Mat4]| below.iter().map(|&i| pose[i].w_axis.truncate() - at).max_by(|a, b| a.length().total_cmp(&b.length())).filter(|v| v.length() > 0.25);
            let turn = |pose: &mut [Mat4], by: Quat| {
                let turn = Mat4::from_translation(at) * Mat4::from_quat(by) * Mat4::from_translation(-at);
                below.iter().for_each(|&i| pose[i] = turn * pose[i]);
            };
            let Some(way) = grip.try_normalize().map(|g| pose[slot].to_scale_rotation_translation().1 * g).or_else(|| far(pose)?.try_normalize()) else { continue };
            if way.y.abs() > steep {
                // (one that stands straight up falls away from the head)
                let flat = (way.with_y(0.) + (at - head).with_y(0.).normalize_or(Vec3::X) * 0.3).normalize_or(Vec3::X);
                turn(pose, Quat::from_rotation_arc(way, flat * (1. - steep * steep).sqrt() + Vec3::Y * steep * way.y.signum()));
            }
            let way = pose[slot].to_scale_rotation_translation().1 * grip.normalize_or_zero();
            if let Some(aside) = far(pose).map(|v| v.reject_from_normalized(way)).filter(|v| way != Vec3::ZERO && v.length() > 0.1).map(Vec3::normalize)
                && aside.y.abs() > steep
            {
                let flat = way.cross(Vec3::Y).normalize_or(aside);
                turn(pose, Quat::from_rotation_arc(aside, flat * flat.dot(aside).signum()));
            }
        }
    }
    /// Half as wide as a fist is long: some games strike with lines.
    pub fn fist(&self, f: &Fighter) -> Option<f32> {
        let [_, l, r, ..] = self.flesh(f)?.tips;
        Some(l.1.max(r.1).clamp(0.06, 0.16))
    }
    /// His limbs where `pose` has them, `k` times as large as in his own game.
    pub fn volumes(&self, f: &Fighter, pose: &[Mat4], k: f32) -> Option<Vec<Sweep>> {
        let flesh = self.flesh(f)?;
        let rig = self.rigs[f.form_index()].get_or_init(|| f.rig(0)).as_ref()?;
        let at = |j| pose.get(slot(rig, j)?).map(|m| (*m, m.w_axis.truncate()));
        let ball = |p: Vec3, r: f32| Sweep { from: p, to: p, radius: r * k };
        let mut out = vec![];
        for (&(a, b), &wide) in LIMBS.iter().zip(&flesh.wide).filter(|l| *l.1 > 0.) {
            let (Some((_, a)), Some((_, b))) = (at(a), at(b)) else { continue };
            // (as far apart as they are wide: no blow gets between them)
            let n = (a.distance(b) / (wide * k)).ceil().clamp(1., 8.) as u32;
            out.extend((0..=n).map(|i| ball(a.lerp(b, i as f32 / n as f32), wide)));
        }
        for ((j, _), &(off, r)) in TIPS.iter().zip(&flesh.tips).filter(|t| t.1 .1 > 0.) {
            let Some((m, p)) = at(*j) else { continue };
            out.push(ball(p + m.to_scale_rotation_translation().1 * off * k, r));
        }
        (!out.is_empty()).then_some(out)
    }
}

#[test]
fn a_weapon_lies_down_with_its_owner() {
    let bind = [Vec3::Y, Vec3::Y * 1.6, Vec3::new(0.3, 1.2, 0.), Vec3::new(0.6, 1.2, 0.)].map(Mat4::from_translation);
    let rig = Rig::new(bind.to_vec(), vec![None, Some(0), Some(0), Some(2)], vec![Some(Hips), Some(Head), Some(ElbowL), Some(HandL)], 1., None);
    let body = Body { forms: [Some(Flesh { grips: [Vec3::Y, Vec3::ZERO], ..Flesh::default() }), None], ..Body::default() };
    // standing it is held as it was; lying it is level, whether it stood on end or stuck in the floor
    let tip = |fall: f32, held: f32| {
        let mut pose = bind.map(|m| Mat4::from_translation(Vec3::Y * -fall) * m).to_vec();
        pose[3] *= Mat4::from_rotation_x(held);
        body.lay(0, &rig, &mut pose, 0.);
        pose[3].transform_vector3(Vec3::Y)
    };
    assert!(tip(0., 0.).distance(Vec3::Y) < 1e-5);
    for held in [0., 0.4, 2.5, std::f32::consts::PI] {
        let to = tip(0.9, held);
        assert!(to.y.abs() < 0.061 && (to.length() - 1.).abs() < 1e-4, "{to}");
    }
    // the second section of a staff, at a right angle to the first, is rolled down too
    let staff = Rig::new(
        [bind.as_slice(), &[bind[3] * Mat4::from_translation(Vec3::new(0., 0.5, 0.5))]].concat(),
        vec![None, Some(0), Some(0), Some(2), Some(3)],
        vec![Some(Hips), Some(Head), Some(ElbowL), Some(HandL), None],
        1.,
        None,
    );
    for held in [0., 0.8, 2.] {
        let mut pose: Vec<_> = staff.bind.iter().map(|m| Mat4::from_translation(Vec3::Y * -0.9) * *m).collect();
        (pose[3], pose[4]) = (pose[3] * Mat4::from_rotation_z(held), pose[3] * Mat4::from_rotation_z(held) * Mat4::from_translation(Vec3::new(0., 0.5, 0.5)));
        body.lay(0, &staff, &mut pose, 0.);
        assert!((pose[4].w_axis.y - pose[3].w_axis.y).abs() < 0.07 && (pose[4].w_axis.distance(pose[3].w_axis) - 0.5f32.sqrt()).abs() < 1e-4);
    }
}
