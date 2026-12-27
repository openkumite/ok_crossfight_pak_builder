//! Shared framing for local group matches.
use super::*;

pub(super) fn camera(cam: &mut Camera, party: &Party, g: &Match, aspect: f32) {
    let x = g.screen_right;
    let z = x.cross(Vec3::Y);
    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    for i in 0..party.count() {
        if party.out[i] {
            continue;
        }
        let v = party.view(g, i);
        let at = v.position;
        let local = Vec3::new(at.dot(x), at.y, at.dot(z));
        lo = lo.min(local);
        hi = hi.max(local);
    }
    if lo.x > hi.x {
        return;
    }
    let mid = lo.lerp(hi, 0.5);
    let span = hi - lo;
    let half = (0.5 * cam.fov_y).tan();
    let focus = x * mid.x + Vec3::Y * (mid.y + 1.19) + z * mid.z;
    let dist = (1.71 + span.y * 0.5 + span.z * 0.16).max((span.x * 0.5 + 1.05) / aspect.max(0.1)) / half + span.z * 0.5;
    cam.eye = focus + (z + Vec3::Y * 0.32).normalize() * dist.max(4.7);
    cam.target = focus;
    cam.cutaway = Some(([focus - x * (0.5 * span.x), focus + x * (0.5 * span.x)], 0.6));
    cam.cutaway_all = true;
}
