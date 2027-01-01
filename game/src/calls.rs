//! Cross-fight's own lettering for the calls over the fight. A word is cut by a slash: its halves come from
//! both sides and meet in the middle.
use crate::hud::{play_area, Board, GROUP_KO};
use crate::picker::paint::LIGHT;
use crate::rules::Phase;
use egui::{epaint::WHITE_UV, pos2, vec2, Color32, Mesh, Painter, Pos2, Rect, Rgba, Vec2};
use std::collections::HashMap;
use std::sync::Arc;
use tekken_pak::rules::bout::Announcement;

/// Of a call's upper half and of its lower.
const GOLD: [Color32; 2] = [Color32::from_rgb(255, 214, 98), Color32::from_rgb(255, 142, 36)];
pub const INK: Color32 = Color32::from_rgb(9, 10, 16);
/// Half a stroke's width; a letter is ten units high, without it.
const PEN: f32 = 1.15;
const RIM: f32 = 0.55;
/// How far a letter leans to the right over its height.
const LEAN: f32 = 0.2;
/// How much the slash falls to the left.
const FALL: f32 = 0.055;
/// The frames the halves take to meet, and to part.
const MEET: f32 = 9.;
const PART: f32 = 8.;

/// A letter's strokes: points of two digits, across (0 to 6) and down (0 to 10, `a`).
fn strokes(c: char) -> &'static [&'static str] {
    match c {
        'A' => &["0a 02 20 40 62 6a", "06 66"],
        'B' => &["00 50 61 64 55 66 69 5a 0a 00", "05 55"],
        'C' => &["62 61 50 10 01 09 1a 5a 69 68"],
        'D' => &["00 40 62 68 4a 0a 00"],
        'E' => &["60 00 0a 6a", "05 55"],
        'F' => &["60 00 0a", "05 55"],
        'G' => &["62 61 50 10 01 09 1a 5a 69 65 35"],
        'H' => &["00 0a", "60 6a", "05 65"],
        'I' => &["00 0a"],
        'J' => &["60 69 5a 1a 09 07"],
        'K' => &["00 0a", "60 62 35 05", "35 68 6a"],
        'L' => &["00 0a 6a"],
        'M' => &["0a 00 10 34 50 60 6a"],
        'N' => &["0a 00 10 5a 6a 60"],
        'O' => &["10 50 61 69 5a 1a 09 01 10"],
        'P' => &["0a 00 50 61 65 56 06"],
        'Q' => &["10 50 61 69 5a 1a 09 01 10", "37 6a"],
        'R' => &["0a 00 50 61 64 55 05", "35 68 6a"],
        'S' => &["62 61 50 10 01 04 15 55 66 69 5a 1a 09 08"],
        'T' => &["00 60", "30 3a"],
        'U' => &["00 09 1a 5a 69 60"],
        'V' => &["00 06 3a 66 60"],
        'W' => &["00 0a 1a 36 5a 6a 60"],
        'X' => &["00 02 68 6a", "60 62 08 0a"],
        'Y' => &["00 03 25 45 63 60", "35 3a"],
        'Z' => &["00 60 62 08 0a 6a"],
        '0' => &["10 50 61 69 5a 1a 09 01 10"],
        '1' => &["01 20 2a"],
        '2' => &["02 01 10 50 61 64 08 0a 6a"],
        '3' => &["01 10 50 61 64 55 66 69 5a 1a 09", "25 55"],
        '4' => &["40 06 07 67", "44 4a"],
        '5' => &["60 00 05 55 66 69 5a 1a 09"],
        '6' => &["61 50 10 01 09 1a 5a 69 66 55 05"],
        '7' => &["00 60 62 26 2a"],
        '8' => &["10 50 61 64 55 66 69 5a 1a 09 06 15 04 01 10", "15 55"],
        '9' => &["09 1a 5a 69 61 50 10 01 04 15 65"],
        '.' => &["0a 0a"],
        '!' => &["00 06", "0a 0a"],
        '-' => &["05 35"],
        '\'' => &["00 01"],
        '/' => &["60 0a"],
        '(' => &["20 02 08 2a"],
        ')' => &["00 22 28 0a"],
        ',' => &["19 0b"],
        ':' => &["02 02", "08 08"],
        '&' => &["6a 11 20 40 42 06 09 1a 4a 66"],
        '?' => &["01 10 50 61 64 35 36", "3a 3a"],
        _ => &[],
    }
}
fn points(stroke: &str) -> Vec<Vec2> {
    let digit = |c: Option<char>| c.and_then(|c| c.to_digit(12)).unwrap_or(0) as f32;
    stroke.split(' ').map(|p| vec2(digit(p.chars().next()), digit(p.chars().nth(1)))).collect()
}

/// The word's strokes one after the other, and how wide it is.
fn spell(text: &str) -> (Vec<Vec<Vec2>>, f32) {
    let (mut all, mut x) = (vec![], 0f32);
    for c in text.to_uppercase().chars() {
        let letter: Vec<_> = strokes(c).iter().map(|s| points(s)).collect();
        if letter.is_empty() {
            x += 4.5;
            continue;
        }
        let wide = letter.iter().flatten().map(|p| p.x).fold(0., f32::max);
        all.extend(letter.into_iter().map(|s| s.into_iter().map(|p| p + vec2(x, 0.)).collect()));
        x += wide + 2. * PEN + 1.1;
    }
    (all, (x - 2. * PEN - 1.1).max(0.))
}

/// The band between `from` and `to` to the side of a stroke, as quads.
fn band(line: &[Vec2], from: f32, to: f32) -> Vec<[Vec2; 4]> {
    let n = line.len();
    let closed = n > 2 && line.first() == line.last();
    // (a dot is a stroke of no length)
    let way = |i: usize| (line[i + 1] - line[i]).normalized();
    let way = |i: usize| if way(i) == Vec2::ZERO { vec2(1., 0.) } else { way(i) };
    let end = to.abs().max(from.abs());
    let at = |i: usize, side: f32| {
        let (a, b) = match i {
            0 if closed => (way(n - 2), way(0)),
            0 => (way(0), way(0)),
            i if i == n - 1 && closed => (way(n - 2), way(0)),
            i if i == n - 1 => (way(n - 2), way(n - 2)),
            i => (way(i - 1), way(i)),
        };
        let across = (a.rot90() + b.rot90()).normalized();
        // (a sharp corner's point is cut off)
        let p = line[i] + across * side / across.dot(a.rot90()).max(0.55);
        match i {
            0 if !closed => p - way(0) * end.min(PEN + RIM),
            i if i == n - 1 && !closed => p + way(n - 2) * end.min(PEN + RIM),
            _ => p,
        }
    };
    (0..n - 1).map(|i| [at(i, from), at(i + 1, from), at(i + 1, to), at(i, to)]).collect()
}

/// What of the corners (with how solid they are) is over the slash, or under it: `side` tells how far in a point is.
fn cut(quad: [(Vec2, f32); 4], side: impl Fn(Vec2) -> f32) -> Vec<(Vec2, f32)> {
    let mut out = vec![];
    for i in 0..4 {
        let (a, b) = (quad[i], quad[(i + 1) % 4]);
        let (da, db) = (side(a.0), side(b.0));
        if da >= 0. {
            out.push(a);
        }
        if (da >= 0.) != (db >= 0.) {
            let t = da / (da - db);
            out.push((a.0 + (b.0 - a.0) * t, a.1 * (1. - t) + b.1 * t));
        }
    }
    out
}

/// One word about `at`, its letters `high`, no wider than `wide`. `met`: how far the halves have come together (0 to 1), or
/// how far they have parted again (negative). `tints`: of the upper half and of the lower; two: the slash is between them.
pub fn word(p: &Painter, at: Pos2, high: f32, wide: f32, text: &str, met: f32, tints: [Color32; 2]) {
    let pixels = p.ctx().pixels_per_point();
    if met != 1. {
        p.add(shape(at, high, wide, text, met, tints, pixels));
        return;
    }
    // (a word at rest is drawn once: the names and the timer are there all the time)
    let key = egui::Id::unique((text, [at.x, at.y, high, wide, pixels].map(f32::to_bits), tints));
    let mesh = p.ctx().data_mut(|d| {
        let kept = d.get_temp_mut_or_default::<HashMap<egui::Id, Arc<Mesh>>>(egui::Id::unique("crossfight_words"));
        if kept.len() > 200 {
            kept.clear();
        }
        kept.entry(key).or_insert_with(|| Arc::new(shape(at, high, wide, text, met, tints, pixels))).clone()
    });
    p.add(mesh);
}

fn shape(at: Pos2, high: f32, wide: f32, text: &str, met: f32, tints: [Color32; 2], pixels: f32) -> Mesh {
    let mut mesh = Mesh::default();
    let (lines, width) = spell(text);
    if lines.is_empty() {
        return mesh;
    }
    let scale = (high / 10.).min(wide / (width + 10.));
    let soft = 0.5 / (scale * pixels);
    let mid = vec2(width / 2., 5.3);
    let over = |q: Vec2| mid.y - (q.x - mid.x) * FALL - q.y;
    // (in one colour, a name or another small word: the slash would strike it out)
    let slashed = tints[0] != tints[1];
    let gap = if slashed { 0.16 } else { 0. };
    let shown = met.abs();
    let apart = if met < 0. { -(1. - shown).powi(2) * 260. } else { (1. - shown).powi(3) * 130. };
    // (parting, they leave the picture as they are: see-through strokes would show where they overlap)
    let alpha = if met < 0. { 1. } else { (shown * 4.).min(1.) };
    for (half, tint) in tints.into_iter().enumerate() {
        let sign = if half == 0 { 1. } else { -1. };
        let place = |q: Vec2| {
            let q = q - mid;
            at + vec2(q.x - q.y * LEAN - sign * apart, q.y) * scale
        };
        // White at the edge of the word, its side's colour at the cut.
        let tint = Rgba::from(tint);
        let face = |q: Vec2| {
            let t = (1. - over(q).abs() / 6.5).clamp(0., 1.).powf(0.8);
            Rgba::WHITE * (1. - t) + tint * t
        };
        let ink = |_: Vec2| Rgba::from(INK);
        let mut lay = |reach: f32, shift: Vec2, strength: f32, paint: &dyn Fn(Vec2) -> Rgba| {
            for line in &lines {
                for (from, to, a, b) in [(-reach - soft, -reach + soft, 0., 1.), (-reach + soft, reach - soft, 1., 1.), (reach - soft, reach + soft, 1., 0.)] {
                    for [q, r, s, t] in band(line, from, to) {
                        let piece = cut([(q, a), (r, a), (s, b), (t, b)], |v| sign * over(v) - gap);
                        let first = mesh.vertices.len() as u32;
                        let count = piece.len() as u32;
                        mesh.vertices.extend(piece.into_iter().map(|(v, k)| egui::epaint::Vertex { pos: place(v + shift), uv: WHITE_UV, color: (paint(v) * (k * alpha * strength)).into() }));
                        (2..count).for_each(|i| mesh.add_triangle(first, first + i - 1, first + i));
                    }
                }
            }
        };
        lay(PEN + RIM, vec2(0.7, 0.8), 0.45, &ink);
        lay(PEN + RIM, Vec2::ZERO, 1., &ink);
        lay(PEN, Vec2::ZERO, 1., &face);
    }
    if !slashed {
        return mesh;
    }
    // The slash: it goes through as the halves meet.
    let reach = (width / 2. + 9.) * shown.powi(2);
    let blade = |x: f32, y: f32| at + vec2(x - y * LEAN, y + 0.3 - x * FALL) * scale;
    let flash = (1. - (shown - 1.).abs() * 8.).clamp(0., 1.);
    for (thick, color) in [(0.62, INK), (0.34, Color32::WHITE)] {
        let first = mesh.vertices.len() as u32;
        for (x, y) in [(-reach, 0.), (0., -thick), (reach, 0.), (0., thick)] {
            mesh.colored_vertex(blade(x, y), color.gamma_multiply(alpha * (0.55 + 0.45 * flash)));
        }
        mesh.add_triangle(first, first + 1, first + 2);
        mesh.add_triangle(first, first + 2, first + 3);
    }
    mesh
}

/// A line of small letters in one colour from `at` on, to the right or (`way` -1) to the left. `size`: its letters' height, and
/// the width it may take.
pub fn line(p: &Painter, at: Pos2, way: f32, [high, wide]: [f32; 2], text: &str, tint: Color32) {
    let width = spell(text).1 + 2. * PEN;
    let scale = (high / 10.).min(wide / width);
    word(p, at + vec2(way * width * scale / 2., 0.), scale * 10., f32::INFINITY, text, 1., [tint; 2]);
}

/// A bar between two corners, its ends cut at the letters' slant; `light` above, `dark` below.
pub fn slab(p: &Painter, a: Pos2, b: Pos2, light: Color32, dark: Color32) {
    let r = Rect::from_two_pos(a, b);
    let soft = 0.5 / p.ctx().pixels_per_point();
    let mut mesh = Mesh::default();
    for (grow, clear) in [(-soft, false), (soft, true)] {
        let r = Rect::from_min_max(r.min - Vec2::splat(grow), r.max + Vec2::splat(grow));
        for (x, y, c) in [(r.left(), r.top(), light), (r.right(), r.top(), light), (r.right(), r.bottom(), dark), (r.left(), r.bottom(), dark)] {
            mesh.colored_vertex(pos2(x - (y - r.center().y) * LEAN * 1.6, y), if clear { Color32::TRANSPARENT } else { c });
        }
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    for i in 0..4 {
        let j = (i + 1) % 4;
        mesh.add_triangle(i, j, j + 4);
        mesh.add_triangle(i, j + 4, i + 4);
    }
    p.add(mesh);
}

/// How far a call's halves have met, `t` frames after it began; `last`: when they have parted again.
fn met(t: u32, last: Option<u32>) -> Option<f32> {
    let t = t as f32 + 1.;
    match last.map(|l| l as f32 - t) {
        Some(left) if left <= 0. => None,
        Some(left) if left < PART => Some(-left / PART),
        _ => Some((t / MEET).min(1.)),
    }
}

/// The call of this moment over the picture.
pub fn draw(ctx: &egui::Context, board: &Board) {
    let game = board.game;
    if game.training.is_some() {
        return;
    }
    let area = play_area(ctx);
    let unit = (area.width() / 640.).min(area.height() / 360.);
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("crossfight_calls"))).with_clip_rect(ctx.content_rect());
    let t = game.phase_frame;
    let row = |y: f32| pos2(area.center().x, area.top() + area.height() * y);
    let big = |text: &str, high: f32, met: Option<f32>| {
        if let Some(met) = met {
            word(&p, row(0.42), high * unit, area.width() * 0.86, text, met, GOLD);
        }
    };
    match board.phase() {
        Phase::Ready => {
            let text = board.round().map_or_else(|| "FINAL ROUND".into(), |n| format!("ROUND {n}"));
            big(&text, 23., t.checked_sub(6).and_then(|t| met(t, Some(82))));
        }
        Phase::Fight => big("FIGHT!", 31., met(t, Some(44))),
        Phase::Ko => {
            let text = match board.announcement() {
                _ if game.ring_out.is_some() => "RING OUT",
                Announcement::TimeUp => "TIME UP",
                Announcement::DoubleKo => "DOUBLE K.O.",
                Announcement::Perfect => "PERFECT",
                Announcement::Great => "GREAT",
                _ => "K.O.",
            };
            big(text, if text == "K.O." { 42. } else { 29. }, met(t, None));
        }
        Phase::Replay => {
            let corner = Rect::from_min_size(area.right_top() + vec2(-96., 18.) * unit, vec2(80., 16.) * unit);
            word(&p, corner.center(), corner.height(), corner.width(), "REPLAY", 1., [LIGHT; 2]);
        }
        Phase::Result | Phase::Over => {
            // (a group's winner is named while the last one still falls, and stays so)
            let since = match (game.phase, board.party) {
                (Phase::Ko, _) => t.saturating_sub(GROUP_KO),
                (Phase::Result, None) => t,
                _ => 60,
            };
            let Some(met) = met(since, None) else { return };
            let Some(name) = board.winner() else {
                return word(&p, row(0.84), 22. * unit, area.width() * 0.8, "DRAW", met, GOLD);
            };
            // (a name's nickname in brackets is left out)
            let name = name.split(" (").next().unwrap_or(&name).to_owned();
            word(&p, row(0.84), 17. * unit, area.width() * 0.8, &name, met, [GOLD[0]; 2]);
            word(&p, row(0.91), 10. * unit, area.width() * 0.8, "WINS", met, [LIGHT; 2]);
        }
        Phase::Intro => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_of_a_call_or_a_name_is_drawn() {
        for c in "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.!-'?/(),:&".chars() {
            let (lines, _) = spell(&c.to_string());
            assert!(!lines.is_empty(), "{c}");
            for line in &lines {
                assert!(line.len() > 1, "{c}");
                assert!(band(line, -PEN, PEN).iter().flatten().all(|p| p.x.is_finite() && p.y.is_finite() && p.x > -4. && p.x < 10. && p.y > -4. && p.y < 14.), "{c}");
            }
        }
    }

    #[test]
    fn the_slash_parts_a_stroke_without_a_rest() {
        let quad = [vec2(0., 0.), vec2(2., 0.), vec2(2., 4.), vec2(0., 4.)].map(|v| (v, 1.));
        let area = |p: &[(Vec2, f32)]| (0..p.len()).map(|i| (p[i].0, p[(i + 1) % p.len()].0)).map(|(a, b)| a.x * b.y - b.x * a.y).sum::<f32>().abs() / 2.;
        let over = |v: Vec2| 1.5 - v.y + v.x * 0.5;
        let (a, b) = (cut(quad, over), cut(quad, |v| -over(v)));
        assert!((area(&a) + area(&b) - 8.).abs() < 1e-4 && area(&a) > 1. && area(&b) > 1.);
    }

    #[test]
    fn the_halves_meet_and_part() {
        assert!(met(0, Some(44)).is_some_and(|m| m < 0.2));
        assert_eq!(met(20, Some(44)), Some(1.));
        assert!(met(40, Some(44)).is_some_and(|m| m < 0.));
        assert_eq!(met(44, Some(44)), None);
        assert_eq!(met(900, None), Some(1.));
    }
}
