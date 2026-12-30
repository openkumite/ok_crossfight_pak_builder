//! What plays before the menu and before a match: the opening with everybody's faces, and the page of a match that loads.
use super::*;

/// The opening: the title is struck together, and the page opens on the menu.
const STRUCK: f32 = 1.35;
const OPENS: f32 = 2.9;
const OPENED: f32 = 3.4;
/// The fighters of a match come in, meet, and go when it is loaded.
const MEET: f32 = 0.45;
const ENTERS: f32 = 0.95;
const LEAVES: f32 = 0.35;

fn ease(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(4)
}

/// A panel behind the figures, painted in order: a fighter's or an arena's picture in one colour above and another below.
pub(in crate::picker) struct Back {
    /// Whose, and his place among his game's fighters; an arena has none. None: plain.
    pub picture: Option<(String, Option<usize>)>,
    /// The corners from the upper left on, in shares of the page.
    pub at: [[f32; 2]; 4],
    pub tints: [[f32; 3]; 2],
    /// How far the picture is moved in it, in shares of itself.
    pub drift: f32,
}
impl Back {
    /// `wide`: the page's width over its height.
    pub fn draw(&self, r: &Renderer, art: &mut art::Art, root: &std::path::Path, wide: f32) -> (std::sync::Arc<gpu::Texture>, Vec<gpu::StaticVertex>) {
        let found = self.picture.as_ref().and_then(|(key, i)| art.wide(r, root, key, *i));
        // (dark where a game has no picture)
        let light = if found.is_none() && self.picture.is_some() { 0.02 } else { 1. };
        let (texture, picture) = found.unwrap_or_else(|| (r.texture(1, 1, &[255; 4]), 1.));
        let side = |k: usize| self.at.iter().map(|p| p[k]).fold([f32::MAX, f32::MIN], |[a, b], v| [a.min(v), b.max(v)]);
        let ([l, right], [top, foot]) = (side(0), side(1));
        let ratio = (right - l) * wide / (foot - top).max(1e-3) / picture;
        // (cut to the panel, the face kept)
        let (u, v) = (ratio.min(1.) * 0.9, ratio.recip().min(1.) * 0.9);
        let corner = |k: usize| {
            let [x, y] = self.at[k];
            let c = self.tints[usize::from(k > 1)];
            gpu::StaticVertex {
                pos: [x * 2. - 1., 1. - y * 2., 0.],
                uv: [(1. - u) * 0.5 + self.drift + (x - l) / (right - l).max(1e-3) * u, (1. - v) * 0.2 + (y - top) / (foot - top).max(1e-3) * v],
                color: [c[0] * light, c[1] * light, c[2] * light, 1.],
                cell: [0.; 4],
                normal: [0.; 4],
            }
        };
        (texture, [0, 1, 2, 0, 2, 3].map(corner).to_vec())
    }
}
fn shade_of(tint: Color32, k: f32) -> [f32; 3] {
    over_ink(tint, k).map(|v| (f32::from(v) / 255.).powf(2.2))
}

impl Canvas {
    /// The flash of a blow around `at`: `t` from 0 to 1.
    fn burst(&self, at: Pos2, size: f32, t: f32) {
        if !(0. ..1.).contains(&t) {
            return;
        }
        let (go, fade) = (ease(t), 1. - t);
        for k in 0..22 {
            let z = k as f32;
            let way = Vec2::angled(z * 2.399);
            let long = size * (0.7 + (z * 0.618).fract() * 1.5);
            let (from, to) = (at + way * long * go * 0.55, at + way * long * (0.25 + go * 0.75));
            let thick = self.unit * (2. + (z * 0.37).fract() * 7.) * fade;
            let side = way.rot90() * thick;
            let tint = if k % 3 == 0 { LIGHT } else { GOLD };
            self.p.add(egui::Shape::convex_polygon(vec![from + side, to, from - side], tint.gamma_multiply(fade), Stroke::NONE));
        }
        self.p.circle_stroke(at, size * 1.5 * go, Stroke::new(self.unit * 10. * fade, GOLD.gamma_multiply(fade * 0.8)));
    }
}

impl Menu {
    pub(crate) fn with_opening(mut self) -> Self {
        self.picker.opening = (!self.picker.fx.still).then(Instant::now);
        self
    }
    /// Is the opening still on? Whatever is pressed ends it, and does nothing else.
    pub(in crate::picker) fn opens(&mut self) -> bool {
        let Some(since) = self.picker.opening else { return false };
        let t = since.elapsed().as_secs_f32();
        if t >= OPENED {
            self.picker.opening = None;
            return false;
        }
        if (!self.picker.inputs.is_empty() || !self.picker.pressed.is_empty()) && t < OPENS {
            self.picker.opening = Instant::now().checked_sub(std::time::Duration::from_secs_f32(OPENS));
        }
        self.picker.inputs.clear();
        self.picker.pressed.clear();
        true
    }
    /// Everybody's faces run past, and the title is struck together over them; then it parts over the menu.
    pub(in crate::picker) fn opening(&mut self, ctx: &egui::Context) {
        let Some(since) = self.picker.opening else { return };
        let t = since.elapsed().as_secs_f32();
        let r = ctx.content_rect();
        let unit = (r.width() / 1400.).min(r.height() / 810.).max(0.4);
        // (the faces are read a few a picture)
        const COLUMNS: usize = 9;
        const ROWS: usize = 5;
        let mut new = 3;
        let root = self.picker.root.clone();
        let faces: Vec<_> = (0..COLUMNS * ROWS)
            .map(|k| {
                let game = k % self.games.len().max(1);
                let roster = self.games.get(game)?;
                let who = (k * 7 + k / self.games.len()) % roster.main.max(1);
                self.picker.art.thumb(ctx, root.as_ref()?, roster.fighters.get(who)?.choices.first()?, Some(who), 128, &mut new).map(|tex| (tex, game))
            })
            .collect();
        let apart = ease((t - OPENS) / (OPENED - OPENS));
        let middle = r.center();
        for left in [true, false] {
            let half = if left { Rect::from_min_max(r.min, pos2(middle.x, r.bottom())) } else { Rect::from_min_max(pos2(middle.x, r.top()), r.max) };
            let away = vec2(r.width() * 0.52 * apart * if left { -1. } else { 1. }, 0.);
            let c = Canvas { p: ctx.layer_painter(egui::LayerId::background()).with_clip_rect(half.translate(away).intersect(r)), at: None, cells: vec![], unit };
            c.fill(half.translate(away), INK);
            let (w, h) = (r.width() * 1.16 / COLUMNS as f32, r.height() / (ROWS - 1) as f32);
            let slant = h * 0.16;
            for (k, face) in faces.iter().enumerate() {
                let (col, row) = (k % COLUMNS, k / COLUMNS);
                let run = t * h * (0.55 + (col as f32 * 0.618).fract() * 0.5) * if col.is_multiple_of(2) { 1. } else { -1. };
                let y = (row as f32 * h + run).rem_euclid(ROWS as f32 * h) - h;
                let lean = (r.height() * 0.5 - y - h * 0.5) / h * slant;
                let b = Rect::from_min_size(r.min + away + vec2(col as f32 * w - r.width() * 0.08 + lean, y), vec2(w, h)).shrink(3. * unit);
                let Some((tex, game)) = face else { continue };
                let come = ease(t / 0.5 - col as f32 * 0.06) * (1. - 0.62 * ease((t - STRUCK) / 0.3));
                let [a, z] = [0.95, 0.5].map(|v| tint(*game, v).lerp_to_gamma(Color32::WHITE, 0.45).gamma_multiply(come));
                // (some pictures are cut out)
                let corners = [(0., 0.), (1., 0.), (1., 1.), (0., 1.)].map(|(x, y)| pos2(b.left() + b.width() * x + slant * (0.5 - y), b.top() + b.height() * y));
                c.p.add(egui::Shape::convex_polygon(corners.to_vec(), tint(*game, 0.32).gamma_multiply(come), Stroke::NONE));
                let crop = (b.aspect_ratio() / tex.aspect_ratio()).min(1.);
                let mut mesh = egui::Mesh::with_texture(tex.id());
                for (pos, (x, y, c)) in corners.into_iter().zip([(0., 0., a), (1., 0., a), (1., 1., z), (0., 1., z)]) {
                    mesh.vertices.push(egui::epaint::Vertex { pos, uv: pos2(0.5 + (x - 0.5) * crop, y * (tex.aspect_ratio() / b.aspect_ratio()).min(1.)), color: c });
                }
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(2, 3, 0);
                c.p.add(mesh);
            }
            // The two halves of the title come from their sides.
            let near = ((t - STRUCK + 0.3) / 0.3).clamp(0., 1.).powi(3);
            let shake = if t > STRUCK { vec2((t * 90.).sin(), (t * 71.).cos()) * 14. * unit * (1. - (t - STRUCK) / 0.35).max(0.) } else { Vec2::ZERO };
            let band = Rect::from_center_size(middle + away + shake, vec2(r.width(), r.height() * 0.3));
            c.shade(Rect::from_min_max(band.left_top(), band.right_center()), Color32::TRANSPARENT, INK.gamma_multiply(0.9 * near));
            c.shade(Rect::from_min_max(band.left_center(), band.right_bottom()), INK.gamma_multiply(0.9 * near), Color32::TRANSPARENT);
            let size = (r.height() * 0.26).min(r.width() * 0.17);
            let galley = c.p.layout_no_wrap("CROSS-FIGHT".into(), display(size), LIGHT);
            let split = c.p.layout_no_wrap("CROSS-".into(), display(size), LIGHT).size().x;
            let start = band.center().x - galley.size().x * 0.5;
            for (word, x, from, tint) in [("CROSS-", start, -1., color(0)), ("FIGHT", start + split, 1., color(1))] {
                if near <= 0. {
                    break;
                }
                let at = pos2(x + from * r.width() * (1. - near), band.center().y - galley.size().y * 0.5);
                for (back, k) in [(0.05, 0.25), (0.022, 0.5)] {
                    c.p.text(at + vec2(from * size * back * (1. + 6. * (1. - near)), 0.), Align2::LEFT_TOP, word, display(size), tint.gamma_multiply(k));
                }
                c.p.text(at, Align2::LEFT_TOP, word, display(size), LIGHT);
            }
            c.burst(middle + away, r.height() * 0.42, (t - STRUCK) / 0.6);
            c.fill(r, LIGHT.gamma_multiply(0.7 * (1. - (t - STRUCK) / 0.18).clamp(0., 1.) * f32::from(u8::from(t >= STRUCK))));
            let told = ease((t - STRUCK - 0.2) / 0.8);
            if told > 0. {
                let fighters: usize = self.games.iter().map(|g| g.fighters.len()).sum();
                let line = Rect::from_center_size(middle + away + vec2(0., r.height() * 0.17), vec2(r.width() * 0.8, r.height() * 0.05));
                let count = |n: usize| (n as f32 * told).round();
                c.text(
                    line,
                    &format!("{} GAMES     {} FIGHTERS     {} ARENAS", count(self.games.len()), count(fighters), count(self.stages.len())),
                    GOLD.gamma_multiply(told),
                    line.height(),
                    Align2::CENTER_CENTER,
                );
            }
            if apart > 0. {
                let edge = if left { half.right() } else { half.left() } + away.x;
                c.fill(Rect::from_center_size(pos2(edge, middle.y), vec2(8. * unit, r.height())), GOLD);
            }
        }
        ctx.request_repaint();
    }

    /// The page while a match loads, `done` of it so far, or `over`. True: it stands, and the next part may be loaded;
    /// or the fighters have gone, and it may begin.
    pub fn loading(&mut self, ctx: &egui::Context, done: f32, over: bool) -> bool {
        let still = self.picker.fx.still;
        let l = self.loading.get_or_insert_with(|| Loading { since: Instant::now(), bar: 0., left: None });
        l.bar += (done - l.bar) * if still { 1. } else { 0.25 };
        if over {
            l.left.get_or_insert_with(Instant::now);
        }
        let t = if still { ENTERS } else { l.since.elapsed().as_secs_f32() };
        let leave = l.left.map_or(0., |at| if still { 1. } else { (at.elapsed().as_secs_f32() / LEAVES).min(1.) });
        let bar = if over { 1. } else { l.bar };
        self.loading_page(ctx, t, bar, leave);
        if over {
            leave >= 1.
        } else {
            t >= ENTERS
        }
    }
    /// The fighters come in from their sides before their own pictures, over the arena and the bar.
    fn loading_page(&mut self, ctx: &egui::Context, t: f32, bar: f32, leave: f32) {
        let r = ctx.content_rect();
        let c = Canvas { p: ctx.layer_painter(egui::LayerId::background()), at: None, cells: vec![], unit: (r.width() / 1400.).min(r.height() / 810.).max(0.6) };
        let n = self.count();
        let (into, clash) = (ease(t / MEET) * (1. - leave.powi(2)), ((t - MEET) / 0.5).clamp(0., 1.));
        let upright = r.height() > r.width() * 1.08;
        let foot = rect(r, 0., 0.84, 1., 0.16);
        let ring = Rect::from_min_max(r.min, pos2(r.right(), foot.top()));
        let (lean, wide) = (ring.height() * 0.09, ring.width() / n as f32);
        let (name, id) = self.stages[self.stage].clone();
        // The arena's own picture, where its game has one, is behind the two halves.
        let mut backs = vec![Back { picture: Some((id.clone(), None)), at: leaning(r, ring, ring.left(), ring.right(), 0.), tints: [[0.5; 3], [0.16; 3]], drift: 0. }];
        let mut slabs = vec![];
        for i in 0..n {
            let left = i < n.div_ceil(2);
            let way = if left { -1. } else { 1. };
            let away = ring.width() * 0.62 * (1. - into) * way;
            let from = ring.left() + wide * i as f32 + away;
            let seat = self.seats[i];
            // (the outer ones reach the edges, which do not lean)
            let edges = [from - if i == 0 { 2. * lean } else { 0. }, from + wide + if i + 1 == n { 2. * lean } else { 0. }];
            let key = self.games[seat.game].fighters[seat.fighter].choices[0].clone();
            let at = leaning(r, ring, edges[0], edges[1], lean);
            // (many a picture is cut out)
            backs.push(Back { picture: None, at, tints: [shade_of(color(i), 0.34), shade_of(color(i), 0.05)], drift: 0. });
            backs.push(Back { picture: Some((key, Some(seat.fighter))), at, tints: [shade_of(color(i), 0.62), shade_of(color(i), 0.1)], drift: way * 0.045 * (t * 0.35).sin() });
            // Streaks run to the seam, faster while they come in.
            for k in 0..9 {
                let z = (k * 7 + i * 3) as f32;
                let u = ((z * 0.618).fract() + (t * 0.16 + ease(t / MEET) * 0.8) * (0.5 + (z * 0.37).fract())).fract();
                let x = from + wide * if left { u } else { 1. - u };
                let thin = c.unit * (1. + (z * 0.53).fract() * 3.);
                let light = 0.2 + 0.5 * (std::f32::consts::PI * u).sin();
                backs.push(Back { picture: None, at: leaning(r, ring, x - thin, x + thin, lean), tints: [shade_of(color(i), light), shade_of(color(i), light * 0.35)], drift: 0. });
            }
            if i > 0 {
                let glow = c.unit * if i == n.div_ceil(2) { 3. + 3. * clash * (0.5 + 0.5 * (t * 6.).sin()) } else { 2. };
                slabs.push((leaning(r, ring, from - glow, from + glow, lean), over_ink(if i == n.div_ceil(2) { GOLD } else { EDGE }, 1.)));
            }
            let high = (ring.height() * 0.73).min(wide * 1.7);
            // (away from the seam, which leans over his feet)
            let at = from
                + wide
                    * if n > 2 {
                        0.5
                    } else if left {
                        0.44
                    } else {
                        0.56
                    };
            let feet = ring.top() + ring.height() * 0.83;
            self.picker.stands[i] = Some([(at - r.left()) / r.width(), (feet - r.top()) / r.height(), high / r.height()]);
            let side = if n > 2 {
                Align2::CENTER_CENTER
            } else if left {
                Align2::LEFT_CENTER
            } else {
                Align2::RIGHT_CENTER
            };
            // His name follows him in.
            let late = way * ring.width() * 0.5 * (1. - ease((t - 0.2) / MEET));
            let pad = wide * if n > 2 { 0.12 } else { 0.07 };
            let name = Rect::from_min_size(
                pos2(from + late + pad - if n > 2 { lean * if i == 0 { 0.4 } else { 0.8 } } else { 0. }, ring.top() + ring.height() * 0.82),
                vec2(wide - 2. * pad, ring.height() * 0.12),
            );
            let who = label(&self.fighter(seat).label);
            c.text(name.translate(Vec2::splat(3. * c.unit)), &who, INK, name.height(), side);
            c.text(name, &who, LIGHT, name.height(), side);
            let game = Rect::from_min_size(name.left_bottom(), vec2(name.width(), ring.height() * 0.045));
            c.text(game, self.games[seat.game].game.name(), color(i), game.height() * 0.85, side);
        }
        (self.picker.slabs, self.picker.backs) = (slabs, backs);
        if clash > 0. {
            let beat = 1. + 0.03 * (t * 6.).sin();
            let size = ring.height() * if upright { 0.13 } else { 0.23 } * (2.6 - 1.6 * ease(clash)) * beat * (1. + leave);
            let at = if n == 3 { ring.left() + wide * 2. } else { ring.center().x };
            // (on the seam, which passes the middle at mid-height)
            let vs = Rect::from_center_size(pos2(at, ring.center().y), vec2(size * 1.6, size));
            let shown = ease(clash) * (1. - leave);
            c.burst(vs.center(), ring.height() * 0.34, clash);
            for (by, tint) in [(vec2(-6., 0.), color(0)), (vec2(6., 0.), color(1)), (vec2(4., 5.), INK)] {
                c.text(vs.translate(by * c.unit), "VS", tint.gamma_multiply(shown), size, Align2::CENTER_CENTER);
            }
            c.text(vs, "VS", GOLD.gamma_multiply(shown), size, Align2::CENTER_CENTER);
            c.fill(ring, LIGHT.gamma_multiply(0.45 * (1. - clash).powi(3)));
        }
        c.fill(foot, INK);
        let place = name.split_once(" · ").map_or(&*name, |n| n.1).to_uppercase();
        let from = id.split(':').next().and_then(Title::from_kind).map_or("", Title::name);
        let mut x = 0.035;
        let picture = self.picker.root.clone().and_then(|root| self.picker.art.thumb(ctx, &root, &id, None, 256, &mut 1));
        if let Some(tex) = picture.filter(|_| !upright) {
            let b = Rect::from_min_size(rect(foot, x, 0.14, 0., 0.).min, vec2(foot.height() * 1.05, foot.height() * 0.62));
            c.image(&tex, b, false, false);
            c.border(b, EDGE, c.unit);
            x += 0.015 + b.width() / foot.width();
        }
        c.text(rect(foot, x, 0.14, 0.8 - x, 0.4), &place, LIGHT.gamma_multiply(into), foot.height() * 0.4, Align2::LEFT_CENTER);
        c.text(rect(foot, x, 0.55, 0.8 - x, 0.21), from, DIM.gamma_multiply(into), foot.height() * 0.2, Align2::LEFT_CENTER);
        c.text(rect(foot, 0.81, 0.14, 0.155, 0.62), &format!("{:.0}%", bar * 100.), GOLD.gamma_multiply(into), foot.height() * 0.5, Align2::RIGHT_CENTER);
        let track = rect(foot, 0., 0.93, 1., 0.07);
        c.fill(track, PANEL);
        for i in 0..n {
            // (in the fighters' colours, one after the other)
            let (a, b) = (i as f32 / n as f32, ((i + 1) as f32 / n as f32).min(bar));
            if b > a {
                c.fill(rect(track, a, 0., b - a, 1.), color(i));
            }
        }
        c.fill(Rect::from_center_size(pos2(track.left() + track.width() * bar, track.center().y), vec2(6. * c.unit, track.height() * 1.8)), LIGHT);
    }
}

#[test]
fn a_press_ends_the_opening_and_does_nothing_else() {
    let mut m = Menu::default().with_opening();
    assert!(m.opens());
    m.picker.inputs.push((0, Op::Confirm));
    assert!(m.opens() && m.picker.inputs.is_empty());
    assert!(m.picker.opening.is_some_and(|t| t.elapsed().as_secs_f32() >= OPENS));
    m.picker.opening = Instant::now().checked_sub(std::time::Duration::from_secs(9));
    assert!(!m.opens() && m.picker.opening.is_none());
}
