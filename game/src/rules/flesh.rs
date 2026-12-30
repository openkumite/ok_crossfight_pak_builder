//! What a blow has to touch: everybody's limbs as wide as they are drawn. The games' own volumes differ too much to
//! meet: one leaves the shins out, another has spheres twice as wide as the man, a third a few in all.
use super::*;
use glam::Mat4;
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
}
/// In centimetres, as the table has it.
impl std::fmt::Display for Flesh {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let ends = self.tips.iter().flat_map(|t| [t.0.x, t.0.y, t.0.z, t.1]);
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
                *form = Some(Flesh { wide: std::array::from_fn(|_| next()), tips: std::array::from_fn(|_| (Vec3::new(next(), next(), next()), next())) });
            }
        }
        Self { forms, rigs: Default::default() }
    }
    fn flesh(&self, f: &Fighter) -> Option<&Flesh> {
        // (Budokai 3's people change their hair and their strength, not their build)
        let form = if matches!(f, Fighter::Native(_)) { 0 } else { f.form_index() };
        self.forms.get(form)?.as_ref()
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
