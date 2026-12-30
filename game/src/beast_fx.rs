//! What the first two Bloody Roars draw around their fighters: the change into the beast, the moves' lights and the
//! hits. Their rules lay flat quads on the picture's glass, as the PlayStation did; here each goes back into the arena
//! at the depth it is sorted by.
use super::{psx, Camera, Renderer};
use crate::{beast_arena::Sheet, rules::psx::Guest};
use bloody_roar_pak::{
    present::br1_fx::{Br1Fx, Tables},
    render::PsxQuad,
    rules::fight::fx::{hit_effects::Gte, move_effects, native_tasks},
};
use glam::{Mat4, Vec3, Vec4};
use kumite_sdk::gpu::{StaticVertex, Texture};
use std::{collections::HashMap, sync::Arc};

/// How far before the eye the quads are that lie over everybody.
const FRONT: f32 = 0.3;

#[derive(Default)]
pub(super) struct Effects {
    /// By page, palette and whether they are the texels that let the picture through.
    pictures: HashMap<(u16, u16, bool), Arc<Texture>>,
    white: Option<Arc<Texture>>,
    first: Option<(Tables, Br1Fx)>,
}

/// The guest's own space (y down, z ahead of the eye) seen by `cam`.
fn glass(cam: &Camera, world: Mat4) -> Gte {
    let k = psx::NATIVE_PER_METRE;
    let view = Mat4::from_scale(Vec3::new(k, -k, -k)) * cam.view() * world;
    // (the depth a quad comes back with is 4 over its own, 0 in front of everything)
    let depth = Mat4::from_cols(Vec4::ZERO, Vec4::ZERO, Vec4::W, Vec4::new(0., 0., 4., 0.));
    let ahead = (cam.target - cam.eye).normalize_or(Vec3::NEG_Z);
    Gte::new(view, depth, [1.; 2], (-ahead.y.asin() / std::f32::consts::TAU * 4096.) as i32)
}

/// Where a corner on the glass is in the arena.
fn unproject(eye: &Mat4, [x, y, z, _]: [f32; 4]) -> Vec3 {
    let depth = if z > 0. { (4. / z / psx::NATIVE_PER_METRE).max(FRONT) } else { FRONT };
    // (240 lines to each side of the middle, 720 from the eye)
    eye.transform_point3(Vec3::new(x / 3., y / 3., -1.) * depth)
}

impl Effects {
    /// A page of the picture memory in a palette's colours, its solid texels or those seen through.
    fn picture(&mut self, r: &Renderer, words: &[u16], (page, clut, through): (u16, u16, bool)) -> Arc<Texture> {
        let paint = || {
            let word = |x: usize, y: usize| words.get((y & 511) * 1024 + (x & 1023)).copied().unwrap_or(0);
            let (left, top) = (usize::from(page & 15) * 64, usize::from(page >> 4 & 1) * 256);
            let (cx, cy) = (usize::from(clut & 63) * 16, usize::from(clut >> 6));
            let mut rgba = Vec::with_capacity(256 * 256 * 4);
            for y in 0..256 {
                for x in 0..256 {
                    let w = match page >> 7 & 3 {
                        0 => word(cx + usize::from(word(left + x / 4, top + y) >> (4 * (x % 4)) & 15), cy),
                        1 => word(cx + usize::from(word(left + x / 2, top + y) >> (8 * (x % 2)) & 255), cy),
                        _ => word(left + x, top + y),
                    };
                    let on = w != 0 && (w >> 15 != 0) == through;
                    let c = |s: u16| ((w >> s & 31) * 255 / 31) as u8;
                    rgba.extend(if on { [c(0), c(5), c(10), 255] } else { [0; 4] });
                }
            }
            r.texture(256, 256, &rgba)
        };
        self.pictures.entry((page & 0x19f, clut, through)).or_insert_with(paint).clone()
    }

    fn quads(&mut self, g: &Guest, gte: &Gte) -> Vec<PsxQuad> {
        let s = &g.sim;
        let mut models = s.vm.model_prims(&|p| gte.rtps(p).map(|q| (q.sx, q.sy, q.otz)));
        models.extend(native_tasks::prims(&s.fxn, gte));
        models.extend(move_effects::prims(&s.fxn.mv, gte, s.vm.buf));
        let mut quads = s.fx.quads(gte, &s.vm.draws, &models);
        if let (Some(b), Some(res)) = (&s.br1, g.data.br1_res(0)) {
            let (tables, fx) = self.first.get_or_insert_with(|| (Tables::of(&res.tables), Br1Fx::default()));
            let ahead = gte.view.row(2);
            fx.advance(tables, &b.view(), s.frame, gte, (ahead.x.atan2(ahead.z) / std::f32::consts::TAU * 4096.) as i32);
            quads.extend(fx.quads(tables, gte));
        }
        quads
    }

    pub(super) fn draw(&mut self, r: &Renderer, g: &Guest, cam: &Camera, sheets: &mut Vec<Sheet>) {
        let gte = glass(cam, g.native());
        let eye = cam.view().inverse();
        let white = self.white.get_or_insert_with(|| r.texture(1, 1, &[255; 4])).clone();
        for q in self.quads(g, &gte) {
            // (only the marked texels let the picture through, each page in its own way: 4 is solid)
            let mode = if q.semi { q.tpage >> 5 & 3 } else { 4 };
            let mut picture = |marked| self.picture(r, &g.data.vram.words, (q.tpage, q.clut, marked));
            let (layers, full) = if q.textured { (vec![(picture(false), 4), (picture(true), mode)], 128.) } else { (vec![(white.clone(), mode)], 255.) };
            for (texture, mode) in layers {
                let gain = if mode == 3 { 0.25 } else { 1. };
                let corners = [0, 1, 2, 1, 3, 2].map(|i| {
                    let [red, green, blue] = q.rgb[i].map(|c| f32::from(c) / full * gain);
                    let alpha = if mode == 0 { 0.5 } else { 1. };
                    StaticVertex { pos: unproject(&eye, q.pos[i]).into(), uv: q.uv[i].map(|t| t / 256.), color: [red, green, blue, alpha], cell: [0.; 4], normal: [0.; 4] }
                });
                if !sheets.last().is_some_and(|s| Arc::ptr_eq(&s.0, &texture)) {
                    sheets.push((texture, vec![], vec![], vec![]));
                }
                let Some(sheet) = sheets.last_mut() else { continue };
                match mode {
                    0 | 4 => sheet.1.extend(corners),
                    2 => sheet.3.extend(corners),
                    _ => sheet.2.extend(corners),
                }
            }
        }
    }
}

#[test]
fn a_corner_on_the_glass_is_back_where_it_was() {
    let cam = Camera::new(Vec3::new(1., 1.6, 5.), Vec3::new(0.2, 0.9, 0.), 0.7);
    let world = Mat4::from_translation(Vec3::new(0.4, 0., -0.3)) * Mat4::from_scale(Vec3::new(1., -1., -1.) / psx::NATIVE_PER_METRE);
    let gte = glass(&cam, world);
    let at = [120, -300, 80];
    let p = gte.rtps(at).unwrap();
    let [x, y, _, w] = gte.clip([p.sx, p.sy], 0.);
    let z = gte.slot_depth(p.otz + 0x10);
    let found = unproject(&cam.view().inverse(), [x, y, z, w]);
    let there = world.transform_point3(Vec3::from(at.map(|v| v as f32)));
    assert!(found.distance(there) < 0.02, "{found} {there}");
}
