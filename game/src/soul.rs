//! The shadows of Soulcalibur II: its fighters' in the other games' arenas, and the others' in its own.
use glam::{Mat4, Vec3};
use kumite_sdk::gpu::{Renderer, SkinVertex, SkinnedModel, StaticMesh, StaticVertex};
use soulcalibur2_pak::view::Player;

/// A model that shows nothing but casts a fighter's shadow: its body's corners are placed by the program, not by bones.
pub(super) struct Caster {
    model: SkinnedModel,
    points: usize,
}

fn vertices(points: &[Vec3]) -> Vec<SkinVertex> {
    points.iter().map(|p| SkinVertex { pos: p.to_array(), uv: [0.; 2], joints: [0; 4], weights: [1., 0., 0., 0.], normal: [0.; 3], look: [0.; 4] }).collect()
}

impl Caster {
    /// Bring a fighter's shadow to its present pose (the first time, or with another weapon: make it).
    pub(super) fn follow(caster: &mut Option<Self>, r: &Renderer, body: &Player<Renderer>) {
        let (points, triangles) = body.shape();
        match caster {
            Some(c) if c.points == points.len() => r.update_shadow_vertices(&c.model, 0, &vertices(&points)),
            _ => {
                let mut model = r.skinned(&vertices(&[Vec3::ZERO; 3]), &[0, 1, 2], 3, [3; 2], r.texture(1, 1, &[0; 4]));
                r.update_bones(&model, &[Mat4::IDENTITY]);
                r.set_shadow(&mut model, &vertices(&points), &triangles);
                *caster = Some(Self { model, points: points.len() });
            }
        }
    }
    pub(super) fn model(&self) -> &SkinnedModel {
        &self.model
    }
}

/// The ground of an arena once more, adding nothing to the picture: the other games' shadows fall only on such a mesh.
pub(super) fn ground(r: &Renderer, corners: &[Vec3]) -> StaticMesh {
    let vertices: Vec<_> = corners.iter().map(|p| StaticVertex { pos: p.to_array(), uv: [0.; 2], color: [0.; 4], cell: [0.; 4], normal: [0.; 4] }).collect();
    let indices: Vec<_> = (0..vertices.len() as u32).collect();
    r.static_mesh(&vertices, &indices, r.texture(1, 1, &[0, 0, 0, 255])).blended(1)
}
