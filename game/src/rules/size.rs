//! Every fighter as tall as its game's own profile says. The ten games draw their people by different measures (one of
//! them gives all but two of its fighters the same bones), so side by side a woman of 161 cm stood as tall as a man of
//! 180. A fighter goes on in its own game's units; the match sees and draws it grown or shrunk about its feet.
use super::*;
use glam::Mat4;
use ok_pak_common::rig::{Joint, Rig};
use tekken_sim::crossover::Sweep;

/// Head joint to crown and ankle to sole, metres: the same within 2 cm in all games whose bind meshes can be measured.
const ENDS: f32 = 0.37;

/// The published height in metres: its own game's, else another game's of the series.
pub fn official(title: Title, name: &str) -> Option<f32> {
    static ROWS: std::sync::OnceLock<Vec<(&str, String, f32)>> = std::sync::OnceLock::new();
    let rows = ROWS.get_or_init(|| {
        // (the table with the sources is the one place the figures are kept)
        include_str!("../../../docs/fighter-heights.md")
            .lines()
            .filter(|l| l.starts_with("| `"))
            .filter_map(|l| {
                let mut cells = l.trim_matches('|').split('|').map(str::trim);
                let (game, name) = (cells.next()?.trim_matches('`'), cells.next()?);
                let cm = [cells.next()?, cells.next()?].iter().find_map(|c| c.parse::<f32>().ok())?;
                Some((game, crate::norm(name), cm / 100.))
            })
            .collect()
    });
    let name = crate::norm(name);
    rows.iter().find(|r| r.0 == title.kind() && r.1 == name).map(|r| r.2)
}

/// Sole to crown as the bones stand upright, whatever the stance.
pub fn standing(rig: &Rig) -> Option<f32> {
    use Joint::*;
    let at = |j| Some(rig.bind.get(rig.slot(j)?)?.w_axis.truncate());
    let hips = at(ThighL)?.midpoint(at(ThighR)?);
    let tall = at(ThighL)?.distance(at(KneeL)?) + at(KneeL)?.distance(at(FootL)?) + hips.distance(at(Head)?) + ENDS;
    tall.is_finite().then_some(tall)
}

/// How much larger than its own game draws it a fighter is shown. One without a published height grows as the others of
/// its game do.
pub fn of(title: Title, name: &str, rig: Option<Rig>) -> f32 {
    let typical = match title {
        Title::Sc2 => 0.94,
        Title::Br1 => 0.95,
        Title::LastBronx => 0.87,
        Title::Ehrgeiz => 0.97,
        Title::Budokai3 => 0.9,
        _ => 1.,
    };
    // (Dead or Alive 2 draws half its people taller than its manual has them, in low stances: they would look small)
    let least = if title == Title::Doa2 { 1. } else { 0.6 };
    official(title, name).zip(rig.as_ref().and_then(standing)).map_or(typical, |(cm, own)| (cm / own).clamp(least, 1.5))
}

pub(super) fn about(root: Vec3, k: f32) -> Mat4 {
    Mat4::from_translation(root) * Mat4::from_scale(Vec3::splat(k)) * Mat4::from_translation(-root)
}
pub(super) fn sweeps(v: &mut [Sweep], root: Vec3, k: f32) {
    for s in v {
        (s.from, s.to, s.radius) = (root + (s.from - root) * k, root + (s.to - root) * k, s.radius * k);
    }
}
/// `v` measured `k` times as large about `root`.
pub(super) fn view(v: &mut View, root: Vec3, k: f32) {
    let at = |p: Vec3| root + (p - root) * k;
    (v.position, v.head) = (at(v.position), v.head.map(at));
    sweeps(&mut v.hurt, root, k);
    if let Some(a) = &mut v.attack {
        sweeps(&mut a.volumes, root, k);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_published_height_is_the_height_shown() {
        use Joint::*;
        assert_eq!(official(Title::Ttt, "NINA"), Some(1.61));
        assert_eq!(official(Title::T4, "Kazuya Mishima"), Some(1.81));
        assert_eq!(official(Title::Ttt, "Ogre"), None);
        let bones = [(Head, 1.4), (ThighL, 0.9), (KneeL, 0.45), (FootL, 0.1), (ThighR, 0.9)];
        let rig = Rig::new(bones.map(|(_, y)| Mat4::from_translation(Vec3::Y * y)).to_vec(), vec![None; 5], bones.map(|(j, _)| Some(j)).to_vec(), 1., None);
        let own = standing(&rig).unwrap();
        assert!((own - 1.67).abs() < 1e-5);
        assert!((of(Title::Ttt, "Nina", Some(rig.clone())) * own - 1.61).abs() < 1e-5);
        // (never smaller than Dead or Alive 2 draws her)
        assert_eq!(of(Title::Doa2, "KASUMI", Some(rig)), 1.);
    }

    #[test]
    fn growing_keeps_the_feet_and_shrinks_back() {
        let root = Vec3::new(3., 4., -2.);
        let s = Sweep { from: root + Vec3::Y, to: root + Vec3::X, radius: 0.2 };
        let mut v = View { position: root, head: Some(root + Vec3::Y * 1.6), hurt: vec![s], ..View::default() };
        view(&mut v, root, 0.9);
        assert_eq!(v.position, root);
        assert!((v.head.unwrap().y - root.y - 1.44).abs() < 1e-5 && (v.hurt[0].radius - 0.18).abs() < 1e-6);
        view(&mut v, root, 1. / 0.9);
        assert!(v.hurt[0].from.abs_diff_eq(s.from, 1e-5));
        assert!(about(root, 0.9).transform_point3(root).abs_diff_eq(root, 1e-6));
    }
}
