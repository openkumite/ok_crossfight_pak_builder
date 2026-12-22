//! Each game's skeleton as another's pose can be put on ([`ok_pak_common::rig`]): what its bones are, in metres.
use glam::{Mat4, Vec3};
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
pub fn tobal(b: &tobal2_pak::rules::fight::guest::Guest) -> Rig {
    use Joint::*;
    let units = tobal2_pak::rules::fight::guest::UNIT;
    let bind = b.matrices().into_iter().map(|m| m * Mat4::from_scale(Vec3::splat(1. / units))).collect::<Vec<_>>();
    let mut parent = vec![Some(1); bind.len()];
    parent[1] = None;
    let mut kind = vec![None; bind.len()];
    for (i, j) in [
        (1, Hips),
        (4, Chest),
        (46, Head),
        (6, ThighL),
        (8, KneeL),
        (10, FootL),
        (12, ToeL),
        (14, ThighR),
        (16, KneeR),
        (18, FootR),
        (20, ToeR),
        (33, CollarL),
        (34, ArmL),
        (36, ElbowL),
        (38, HandL),
        (39, CollarR),
        (40, ArmR),
        (42, ElbowR),
        (44, HandR),
    ] {
        kind[i] = Some(j);
    }
    for chain in
        [&[1, 4, 45, 46][..], &[1, 5, 6, 7, 8, 9, 10, 11, 12], &[1, 13, 14, 15, 16, 17, 18, 19, 20], &[4, 33, 34, 35, 36, 37, 38], &[4, 39, 40, 41, 42, 43, 44], &[4, 58], &[10, 63], &[18, 64]]
    {
        for pair in chain.windows(2) {
            parent[pair[1]] = Some(pair[0]);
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
