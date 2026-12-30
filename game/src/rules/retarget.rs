//! Each game's skeleton as another's pose can be put on ([`ok_pak_common::rig`]): what its bones are, in metres.
use glam::{Mat3, Mat4, Vec3};
use ok_pak_assets::Character;
use ok_pak_common::rig::{Joint, Rig};

fn virtua(name: &str) -> Option<Joint> {
    use Joint::*;
    // The VF4 bind faces -Z; Tekken's faces +Z. Its named l/r sides
    // consequently exchange sides when the bind frames are aligned.
    Some(match name {
        "k_kosi" => Hips,
        "STN_MUNE" => Waist,
        "k_mune" => Chest,
        "j_kubi" => Head,
        "k_waki_r" => CollarL,
        "j_kata_r" => ArmL,
        "j_ude_r" => ElbowL,
        "k_te_r" => HandL,
        "k_waki_l" => CollarR,
        "j_kata_l" => ArmR,
        "j_ude_l" => ElbowR,
        "k_te_l" => HandR,
        "j_momo_r" => ThighL,
        "j_sune_r" => KneeL,
        "k_asi_r" => FootL,
        "k_toe_r" => ToeL,
        "j_momo_l" => ThighR,
        "j_sune_l" => KneeR,
        "k_asi_l" => FootR,
        "k_toe_l" => ToeR,
        _ => return None,
    })
}

/// Dead or Alive 2's costume nodes: `_R` is the fighter's right, as VF4's `_r` (no collars, waist or toes).
fn doa2_joint(name: &str) -> Option<Joint> {
    use Joint::*;
    Some(match name {
        "pelvis" => Hips,
        "chest" => Chest,
        "head" => Head,
        "upperarm_R" => ArmL,
        "forearm_R" => ElbowL,
        "hand_R" => HandL,
        "upperarm_L" => ArmR,
        "forearm_L" => ElbowR,
        "hand_L" => HandR,
        "thigh_R" => ThighL,
        "shin_R" => KneeL,
        "foot_R" => FootL,
        "thigh_L" => ThighR,
        "shin_L" => KneeR,
        "foot_L" => FootR,
        _ => return None,
    })
}

fn br3_joint(b: &super::br3::Bone) -> Option<Joint> {
    use Joint::*;
    Some(match b.slot? {
        1 => Hips,
        4 => Waist,
        5 => Chest,
        6 => Head,
        7 => CollarL,
        8 => ArmL,
        9 => ElbowL,
        10 => HandL,
        11 => CollarR,
        12 => ArmR,
        13 => ElbowR,
        14 => HandR,
        15 => ThighL,
        16 => KneeL,
        17 => FootL,
        18 => ThighR,
        19 => KneeR,
        20 => FootR,
        _ => return None,
    })
}

impl super::Match {
    /// Camera and water track the pelvis, head, feet and hands. Read the displayed
    /// skeleton so lifted partners, form changes and replay use the same pose.
    pub fn presentation_joints(&self, seat: usize) -> [Vec3; 6] {
        self.pose_joints(seat, self.pose_override[seat].as_deref())
    }
    pub(super) fn pose_joints(&self, seat: usize, shown: Option<&[Mat4]>) -> [Vec3; 6] {
        use Joint::*;
        let own;
        let pose = if let Some(paired) = shown {
            paired
        } else {
            own = self.own_world_pose(seat);
            &own
        };
        let player = &self.fighters[seat];
        let form = player.form_index();
        let slots = self.presentation_slots[seat][form].get_or_init(|| {
            let rig = player.rig(0);
            [Hips, Head, FootR, FootL, HandR, HandL].map(|joint| rig.as_ref().and_then(|r| r.slot(joint)))
        });
        slots.map(|i| i.and_then(|i| pose.get(i)).map_or(self.views[seat].position, |m| m.w_axis.truncate()))
    }
}

pub(super) type PresentationSlots = std::sync::OnceLock<[Option<usize>; 6]>;

pub fn doa2(c: &Character) -> Rig {
    let local: Vec<_> = c.nodes.iter().map(|n| Mat4::from_rotation_translation(n.rotation, n.translation)).collect();
    Rig::from_local(&local, c.nodes.iter().map(|n| n.parent).collect(), c.nodes.iter().map(|n| doa2_joint(&n.name)).collect(), 1.0)
}
pub fn soul(b: &soulcalibur2_pak::rules::guest::Guest) -> Rig {
    use Joint::*;
    let joints = &b.actor.style.rig;
    let parent: Vec<_> = joints.iter().map(|j| j.parent).collect();
    let bind = ok_soulcalibur2_converter::model::world(joints).unwrap_or_else(|_| b.matrices());
    let kind = [
        Some(Waist),
        Some(Chest),
        None,
        Some(Head),
        Some(CollarL),
        Some(ArmL),
        Some(ElbowL),
        Some(HandL),
        Some(CollarR),
        Some(ArmR),
        Some(ElbowR),
        Some(HandR),
        Some(Hips),
        Some(ThighL),
        Some(KneeL),
        Some(FootL),
        Some(ToeL),
        Some(ThighR),
        Some(KneeR),
        Some(FootR),
        Some(ToeR),
    ]
    .to_vec();
    Rig::new(bind, parent, kind, 1., None)
}
/// Tobal 2 has no bind pose: its parts upright, looking along +Z, arms and legs hanging. Each part's axes as Tobal's own
/// `rig::solve` lays them (a limb along +X, its bend towards +Y), so that no stance is taken for the rest.
fn tobal_rest(d: &ok_tobal2_converter::geometry::Dimensions) -> [Mat4; 65] {
    let len = |i: usize| d[i][0] as f32;
    let of = |i: usize| Vec3::from_array(d[i].map(|x| x as f32));
    let at = |p: Vec3, r: Mat3| Mat4::from_translation(p) * Mat4::from_mat3(r);
    let hang = Mat3::from_cols(Vec3::NEG_Y, Vec3::Z, Vec3::NEG_X);
    // (the chest's bone points up, the pelvis's down)
    let chest = Mat3::from_cols(Vec3::Y, Vec3::NEG_Z, Vec3::NEG_X);
    let sole = Mat3::from_cols(Vec3::Z, Vec3::Y, Vec3::NEG_X);
    let mut out = [at(Vec3::ZERO, hang); 65];
    out[45] = at(Vec3::Y * len(11), hang);
    out[46] = out[45];
    for (i, sign) in [-1., 1.].into_iter().enumerate() {
        let (leg, arm) = (2 + i * 4, 12 + i * 4);
        let hip = hang * of(leg);
        let knee = hip - Vec3::Y * len(leg + 1);
        let ankle = knee - Vec3::Y * len(leg + 2);
        let toe = ankle + sole * of(leg + 3);
        let parts = [at(hip, hang), at(hip, hang), at(knee, hang), at(knee, hang), at(ankle, hang), at(ankle, sole), at(toe, sole), at(toe, sole)];
        out[5 + i * 8..][..8].copy_from_slice(&parts);
        let shoulder = chest * of(arm) + hang.z_axis * sign * len(arm + 1);
        let elbow = shoulder - Vec3::Y * len(arm + 2);
        let wrist = elbow - Vec3::Y * len(arm + 3);
        out[33 + i * 6..][..6].copy_from_slice(&[shoulder, shoulder, elbow, elbow, wrist, wrist].map(|p| at(p, hang)));
    }
    out
}
pub fn tobal(b: &tobal2_pak::rules::fight::guest::Guest) -> Rig {
    use Joint::*;
    let units = tobal2_pak::rules::fight::guest::UNIT;
    let mut bind = tobal_rest(&b.dimensions).map(|m| Mat4::from_translation(m.w_axis.truncate() * (units - 1.)) * m).to_vec();
    let mut parent = vec![Some(1); bind.len()];
    parent[1] = None;
    let mut kind = vec![None; bind.len()];
    // (its first side is the left hand's, the L of the rigs the right hand's)
    for (i, j) in [
        (1, Hips),
        (4, Chest),
        (46, Head),
        (6, ThighR),
        (8, KneeR),
        (10, FootR),
        (12, ToeR),
        (14, ThighL),
        (16, KneeL),
        (18, FootL),
        (20, ToeL),
        (33, CollarR),
        (34, ArmR),
        (36, ElbowR),
        (38, HandR),
        (39, CollarL),
        (40, ArmL),
        (42, ElbowL),
        (44, HandL),
    ] {
        // (the totems' unused limbs are kept up to 90 m away)
        kind[i] = (bind[i].w_axis.distance(bind[1].w_axis) < 10.).then_some(j);
    }
    for chain in [&[1, 4, 45, 46][..], &[1, 5, 6, 7, 8, 9, 10, 11, 12], &[1, 13, 14, 15, 16, 17, 18, 19, 20], &[4, 33, 34, 35, 36, 37, 38], &[4, 39, 40, 41, 42, 43, 44], &[4, 58]] {
        for pair in chain.windows(2) {
            parent[pair[1]] = Some(pair[0]);
        }
    }
    // (shoulder caps, jaw, ears, tail and paws: where they are on him now)
    let now = b.matrices();
    for (part, on) in [(47..52, 46), (52..56, 4), (63..65, 46), (21..33, 1), (56..58, 1)] {
        for i in part {
            (parent[i], bind[i]) = (Some(on), bind[on] * (now[on].inverse() * now[i]));
        }
    }
    Rig::new(bind, parent, kind, units, None)
}
pub fn psx(m: &bloody_roar_pak::rules::formats::gltf_model::ModelData, title: super::Title) -> Rig {
    use Joint::*;
    let parent: Vec<_> = m.joints.iter().map(|&i| m.nodes[i].parent.and_then(|p| m.joints.iter().position(|&n| n == p))).collect();
    let slots = [
        None,
        None,
        Some(Head),
        Some(Chest),
        Some(Hips),
        Some(ThighL),
        Some(KneeL),
        Some(FootL),
        Some(ThighR),
        Some(KneeR),
        Some(FootR),
        Some(ArmL),
        Some(ElbowL),
        Some(HandL),
        Some(ArmR),
        Some(ElbowR),
        Some(HandR),
    ];
    // Only the bind offsets and local vertices need conversion. The
    // thrower's world-space hip anchor is already in arena metres.
    let units = super::psx::model_scale(title);
    let bind = m
        .inverse_bind
        .iter()
        .map(|b| {
            let mut joint = b.inverse();
            joint.w_axis = (joint.w_axis.truncate() * units).extend(1.);
            joint
        })
        .collect();
    Rig::new(bind, parent, (0..m.joints.len()).map(|i| slots.get(i).copied().flatten()).collect(), units, None)
}
pub fn br3(bones: &[super::br3::Bone]) -> Rig {
    // The arm and leg chains are adjacent slots in the original BR3 rig.
    let parent: Vec<_> = bones.iter().map(|b| b.parent).collect();
    let kind = bones.iter().map(br3_joint).collect();
    Rig::new(bones.iter().map(|b| b.inverse_bind.inverse()).collect(), parent, kind, 1., None)
}
pub fn vf4(joints: &[vf4_pak::rules::data::Joint]) -> Rig {
    let mut parent: Vec<_> = joints.iter().map(|j| j.parent).collect();
    // The exported skin hierarchy puts k_mune under the hips, but VF4's
    // procedural pose carries it through STN_MUNE and the torso-length
    // node (rig nodes 3 -> 44 -> 7). A foreign pose must retain that bend:
    // otherwise the neck follows the pelvis and the prone torso arches
    // into the other fighter's legs during paired celebrations.
    let spine = joints.iter().position(|j| j.name == "STN_MUNE");
    if let (Some(spine), Some(chest)) = (spine, joints.iter().position(|j| j.name == "k_mune")) {
        parent[chest] = Some(spine);
    }
    Rig::new(joints.iter().map(|j| Mat4::from_cols_array(&j.inv_bind).inverse()).collect(), parent, joints.iter().map(|j| virtua(&j.name)).collect(), 1.0, spine)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
#[ignore = "uses the three converted Bloody Roar packs in OPENKUMITE_ASSETS"]
fn ps1_standing_hips_share_the_arena_metre_with_br3() {
    use super::Title;
    use bloody_roar_pak::rules::formats::{gltf_model::ModelData, palette_model::PaletteModel};
    let packs = std::path::PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").unwrap()).join("packs");
    let hip = |file: &str, title| {
        let model = ModelData::from_glb(&std::fs::read(packs.join(file)).unwrap()).unwrap();
        let rig = psx(&model, title);
        rig.bind[rig.slot(Joint::Hips).unwrap()].w_axis.y
    };
    for (code, raw) in [("FOX", 271.), ("GRE", 243.), ("MIT", 271.), ("URI", 271.)] {
        let y = hip(&format!("br1/models/{code}_human.glb"), Title::Br1);
        assert!((y - raw / 256.).abs() < 1e-5, "{code} hip {y}");
    }
    for code in ["ALI", "BAK", "BUS", "GAD", "JEN", "LON", "MAR", "RON", "STU", "ULI", "YUG"] {
        let y = hip(&format!("br2/characters/{code}_1P_human.glb"), Title::Br2);
        let file = packs.join(format!("br3/models/CHR/{code}/0000.glb"));
        let model = PaletteModel::from_glb(&std::fs::read(file).unwrap()).unwrap();
        let skin = &model.skins[0];
        let index = skin.joints.iter().position(|&i| model.nodes[i].name.ends_with("_slot1")).unwrap();
        let reference = skin.inverse_bind[index].inverse().w_axis.y;
        // Stun's PS1 pelvis is three units lower than the other large rigs.
        let tolerance = if code == "STU" { 0.014 } else { 0.002 };
        assert!((y - reference).abs() < tolerance, "{code} BR2 {y}, BR3 {reference}");
    }
}

#[test]
fn paired_ps1_rigs_keep_their_native_scale_about_the_hips() {
    use super::Title;
    use bloody_roar_pak::rules::formats::gltf_model::{ModelData, Node};
    use glam::Quat;
    let mut model = ModelData::empty();
    // Real PS1 slot indices: hips 4, thigh 5, knee 6. Nonzero hip
    // coordinates catch accidentally scaling the source's world position.
    for i in 0usize..=6 {
        model.nodes.push(Node { name: format!("bone_{i:02}"), parent: i.checked_sub(1), t: Vec3::ZERO, r: Quat::IDENTITY, s: Vec3::ONE });
        model.joints.push(i);
        model.inverse_bind.push(Mat4::from_translation(Vec3::Y * i as f32 * 0.5));
    }
    let source = psx(&model, Title::Br2);
    let origin = Vec3::new(3., 5., -4.);
    let pose = [Mat4::from_rotation_translation(Quat::from_rotation_z(0.7), origin); 7];
    for (title, scale) in [(Title::Br1, 1.), (Title::Br2, 300. / 256.)] {
        let mapped = psx(&model, title).map(&source, &pose);
        assert!(mapped[4].w_axis.truncate().abs_diff_eq(origin, 0.00001));
        let leg = mapped[5].w_axis.distance(mapped[6].w_axis);
        assert!((leg - 0.5 * scale).abs() < 0.00001);
        assert!((mapped[6].x_axis.length() - scale).abs() < 0.00001);
    }
}

#[test]
fn tobals_rest_is_a_man_standing_upright() {
    let mut d = [[0; 3]; 38];
    // (hip offsets, thighs, shins and feet; the neck; shoulders, upper arms and forearms)
    for (i, side) in [(0, -1), (1, 1)] {
        let (leg, arm) = (2 + i * 4, 12 + i * 4);
        (d[leg], d[leg + 1], d[leg + 2], d[leg + 3]) = ([170, 0, side * 100], [400, 0, 0], [400, 0, 0], [120, -60, 0]);
        (d[arm], d[arm + 1], d[arm + 2], d[arm + 3]) = ([300, 0, side * 100], [140, 0, 0], [280, 0, 0], [250, 0, 0]);
    }
    d[11] = [360, 0, 0];
    let m = tobal_rest(&d);
    let at = |i: usize| m[i].w_axis.truncate();
    assert!(m.iter().all(|m| (m.determinant() - 1.).abs() < 1e-4), "no part is mirrored");
    // the soles level, the head over the hips, the hands beside them, the toes ahead
    assert_eq!((m[11].y_axis.truncate(), at(46)), (Vec3::Y, Vec3::Y * 360.));
    assert!(at(6) == Vec3::new(100., -170., 0.) && at(10).y == -970. && at(12).y == -1030. && at(12).z == 120.);
    assert!(at(38) == Vec3::new(240., -230., 0.) && at(44) == Vec3::new(-240., -230., 0.));
}
