//! Tobal 2's spells beyond their lights: the spikes of a wave, a beam, lightning and the blade that flies, as its own
//! game paints them (`hud::spell`), with the white cell after the sprites.
use super::{gpu, LOOKS};
use glam::{Vec3, Vec4};
use tekken_pak::rules::vfx::Blend;
use tobal2_pak::{frame::Model, hud, raster, rules::burst::Width, rules::fight::missile::Projectile};

/// How far the feet of a spike are from its middle, of its height.
const SPIKE: f32 = 409. / 1536.;

pub(super) struct Shapes {
    /// The floor.
    pub up: f32,
    pub eye: Vec3,
    pub ahead: Vec3,
    /// One of the picture's 240 lines, a metre away.
    pub line: f32,
    pub over: Vec<gpu::StaticVertex>,
    pub add: Vec<gpu::StaticVertex>,
}
fn vertex(at: Vec3, color: Vec4) -> gpu::StaticVertex {
    let [r, g, b, a] = color.to_array();
    let uv = [(LOOKS.len() as f32 + 0.5) / (LOOKS.len() as f32 + 1.), 0.5];
    gpu::StaticVertex { pos: at.into(), uv, color: [r.powf(2.2), g.powf(2.2), b.powf(2.2), a], cell: [0.; 4], normal: [0.; 4] }
}
impl Shapes {
    fn at(&self, p: Vec3) -> Vec3 {
        p * 0.001 + Vec3::Y * self.up
    }
    fn lines(&self, at: Vec3, n: f32) -> f32 {
        n * self.line * (at - self.eye).dot(self.ahead).max(0.1)
    }
    /// A strip towards the camera, `half` a side: its colours along the middle at both ends, and along its edges.
    fn strip(&self, [a, b]: [Vec3; 2], half: f32, middle: [Vec4; 2], edge: Vec4) -> Vec<gpu::StaticVertex> {
        let side = (b - a).cross(self.eye - a).normalize_or_zero() * half;
        let half = |side: Vec3| [(a, middle[0]), (a + side, edge), (b, middle[1]), (b, middle[1]), (a + side, edge), (b + side, edge)].map(|(at, c)| vertex(at, c));
        [half(side), half(-side)].concat()
    }
}
pub(super) fn spell(p: &Projectile, s: &mut Shapes, blade: &Model, put: &mut impl FnMut(Vec3, Width, u8, [usize; 3], Blend)) {
    let look = hud::look(p.look);
    p.puffs().for_each(|(at, wide)| put(at, Width::World(wide), 128, look, Blend::Add));
    for spike in p.spikes() {
        // (four sides without a floor)
        let top = s.at(spike.at + Vec3::Y * spike.height);
        let feet = [-Vec3::Z, -Vec3::X, Vec3::Z, Vec3::X].map(|way| s.at(spike.at + way * spike.height * SPIKE));
        for i in 0..4 {
            let side = [top, feet[i], feet[(i + 1) % 4]];
            let front = (side[1] - top).cross(side[2] - top).dot(s.eye - top) > 0.;
            let light = if front { 1. } else { 0.5 };
            s.over.extend(side.map(|at| vertex(at, Vec4::new(0., light, light, 0.5))));
        }
        spike.sparks().for_each(|k| put(k.at, k.width, k.light, raster::GLOW, Blend::Add));
    }
    if let Some((wide, seed)) = p.ball() {
        // (it flickers, and is dark around its light)
        let size = wide * (0.75 + seed as f32 / 512.);
        put(p.pos, Width::World(size), 128, hud::look(57), Blend::Sub);
        put(p.pos, Width::World(size / 2.), 64, raster::EMBER, Blend::Add);
        for ends in p.arcs() {
            let ends = ends.map(|p| s.at(p));
            let half = s.lines(ends[0], 0.5);
            let strip = s.strip(ends, half, [Vec4::ONE; 2], Vec4::ONE);
            s.over.extend(strip);
        }
    }
    if let Some(beam) = p.beam() {
        put(beam.from, Width::World(beam.glow), 128, look, Blend::Add);
        if beam.half > 0. {
            let yellow = Vec4::new(1., 1., 0., 1.);
            let strip = s.strip([beam.from, beam.to].map(|p| s.at(p)), beam.half * 0.001, [yellow; 2], Vec4::W);
            s.add.extend(strip);
        }
    }
    for branch in p.bolt() {
        // (blue, and white along the middle)
        let ends = branch.ends.map(|p| s.at(p));
        let half = s.lines(ends[0], 3.);
        let middle = branch.light.map(|l| Vec4::new(f32::from(l) / 255., f32::from(l) / 255., 1., 1.));
        let strip = s.strip(ends, half, middle, Vec4::new(0., 0., 1., 1.));
        s.over.extend(strip);
    }
    for (at, turn) in p.blades() {
        for f in &blade.faces {
            let points = f.corners.iter().map(|c| s.at(at + turn * blade.vertices[c.index].1 * 1.25)).collect::<Vec<_>>();
            let away = (points[1] - points[0]).cross(points[2] - points[0]).normalize_or_zero();
            let light = 0.55 + 0.45 * away.dot(Vec3::new(0.4, 0.8, 0.4)).abs();
            let corner = |i: usize| vertex(points[i], (f.corners[i].color / 255. * light).extend(1.));
            s.over.extend((1..points.len() - 1).flat_map(|i| [0, i, i + 1]).map(corner));
        }
    }
}
