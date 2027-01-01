use super::*;
use egui::ecolor::Hsva;
#[path = "intro.rs"]
mod intro;
pub(super) use intro::Back;
pub(super) struct Window {
    pub grid: grid::Grid,
    frame: Rect,
    area: Rect,
}
/// The players side by side (four in two rows on an upright window), and under them the grid of all fighters.
pub(super) struct Layout {
    pub grid: grid::Grid,
    /// The players' windows of extra fighters.
    pub windows: [Option<Window>; MAX],
    /// The arenas, on their page.
    pub stages: grid::Grid,
    split: bool,
    /// Of the page between its two bars.
    heroes: f32,
    bar: f32,
    unit: f32,
}
impl Layout {
    pub fn new(r: Rect, menu: &Menu) -> Self {
        let n = menu.count();
        let portrait = r.height() > r.width() * 1.08;
        let split = n > 2 && portrait;
        let unit = (r.width() / 1400.).min(r.height() / 810.).max(0.60);
        let mut l = Self {
            grid: grid::Grid::new(&[], Vec2::ONE, 1.),
            windows: Default::default(),
            stages: grid::Grid::new(&[], Vec2::ONE, 1.),
            split,
            heroes: if portrait && !split { 0.25 } else { 0.4 },
            bar: if portrait { 0.065 } else { 0.087 },
            unit,
        };
        let wall = l.wall(r);
        if menu.picker.phase == Phase::Arena {
            // (their pictures are wider than high)
            l.stages = grid::Grid::new(&menu.venues(), l.venues(r).size() / vec2(WIDE, 1.), 24.);
            l.stages.widen(WIDE);
            return l;
        }
        l.grid = grid::Grid::new(&menu.groups(), wall.size(), 24.);
        // Each opens on his side; the last who chooses has all the room.
        let choosing = (0..n).filter(|&i| !menu.picker.ready[i]).count();
        l.windows = std::array::from_fn(|i| {
            let game = &menu.games[menu.seats[i].game];
            if i >= n || !menu.picker.open[i] || game.main >= game.fighters.len() {
                return None;
            }
            let (at, of) = if choosing > 1 { (i as f32, n as f32) } else { (0., 1.) };
            let frame = if portrait { rect(wall, 0., at / of, 1., 1. / of) } else { rect(wall, at / of, 0., 1. / of, 1.) }.shrink(2. * unit);
            let area = Rect::from_min_max(frame.min + vec2(12., 34.) * unit, frame.max - vec2(12., 8.) * unit);
            Some(Window { grid: grid::Grid::new(&[(menu.seats[i].game, game.main..game.fighters.len())], area.size(), 24.), frame, area })
        });
        l
    }
    fn body(&self, r: Rect) -> Rect {
        rect(r, 0., self.bar, 1., 1. - 2. * self.bar)
    }
    /// The place of the arenas' grid.
    fn venues(&self, r: Rect) -> Rect {
        rect(self.body(r), 0., VENUE, 1., 1. - VENUE).shrink2(vec2(12., 7.) * self.unit)
    }
    fn wall(&self, r: Rect) -> Rect {
        rect(self.body(r), 0., self.heroes, 1., 1. - self.heroes - STATUS).shrink2(vec2(12., 7.) * self.unit)
    }
}

pub(super) const INK: Color32 = Color32::from_rgb(13, 14, 20);
/// The line under the fighters' grid, of the page between its two bars.
const STATUS: f32 = 0.042;
/// So much of the arenas' page shows the arena alone.
const VENUE: f32 = 0.4;
/// An arena's cell: so many times as wide as high.
const WIDE: f32 = 1.5;
/// Over the arena, which fills the page.
const GLASS: Color32 = Color32::from_black_alpha(150);
const EDGE: Color32 = Color32::from_rgb(54, 57, 70);
const PANEL: Color32 = Color32::from_rgb(32, 34, 45);
const DIM: Color32 = Color32::from_rgb(181, 183, 198);
pub(crate) const LIGHT: Color32 = Color32::from_rgb(251, 250, 248);
fn rect(r: Rect, x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(r.min + vec2(x * r.width(), y * r.height()), vec2(w * r.width(), h * r.height()))
}
fn tile(r: Rect, n: usize, cols: usize, rows: usize) -> Rect {
    let w = 1. / cols as f32;
    let h = 1. / rows as f32;
    let cell = rect(r, (n % cols) as f32 * w, (n / cols) as f32 * h, w, h);
    cell.shrink(cell.width().min(cell.height()) * 0.04)
}
fn short(game: Title) -> &'static str {
    match game {
        Title::T3 => "T3",
        Title::Ttt => "TAG",
        Title::T4 => "T4",
        Title::T5 => "T5",
        Title::Vf4 => "VF4",
        Title::Doa2 => "DOA2",
        Title::Mkd => "MKD",
        Title::LastBronx => "LAST BRONX",
        Title::Ehrgeiz => "EHRGEIZ",
        Title::Garouden => "GAROUDEN",
        Title::KofMi2 => "KOF MI2",
        Title::SfEx3 => "SF EX3",
        Title::RivalSchools => "RIVAL SCHOOLS",
        Title::Toshinden2 => "TOSHINDEN 2",
        Title::ZeroDivide => "ZERO DIVIDE",
        Title::Budokai3 => "BUDOKAI 3",
        Title::BushidoBlade2 => "BUSHIDO BLADE 2",
        Title::Doa3 => "DOA3",
        Title::TaoFeng => "TAO FENG",
        Title::Tobal2 => "TOBAL 2",
        Title::Sc2 => "SOULCALIBUR II",
        Title::Br1 => "BR1",
        Title::Br2 => "BR2",
        Title::Br3 => "BR3",
    }
}
/// Each game its own colour.
fn tint(game: usize, bright: f32) -> Color32 {
    Hsva::new((0.58 + game as f32 * 0.618).fract(), 0.5, bright, 1.).into()
}
fn label(name: &str) -> String {
    name.split(" / ").next().unwrap_or(name).to_uppercase()
}
/// An arena's name in a small cell: whose place it is, or its first word and its number.
fn brief(name: &str) -> String {
    let name = name.strip_prefix("STAGE ").and_then(|n| n.split_once('(')).map_or(name, |n| n.1);
    let mut words = name.split([' ', ',', ')']);
    let first: String = words.next().unwrap_or_default().chars().take(9).collect();
    match name.split(' ').next_back().filter(|w| words.next().is_some() && w.parse::<u8>().is_ok()) {
        Some(number) => format!("{first} {number}"),
        None => first,
    }
}
#[test]
fn small_cells_tell_arenas_apart() {
    let all = ["STAGE 22 (KAZUYA, TEKKEN 2)", "STAGE 1 (PAUL, BRYAN)", "BUILDING 2", "MOONLIT WILDERNESS", "TEKKEN FORCE STAGE 3"];
    assert_eq!(all.map(brief), ["KAZUYA", "PAUL", "BUILDING 2", "MOONLIT", "TEKKEN 3"]);
}
/// From `from` to `to` at mid-height of `ring`, leaning by `lean`, in shares of the page `r`.
fn leaning(r: Rect, ring: Rect, from: f32, to: f32, lean: f32) -> [[f32; 2]; 4] {
    let (top, bottom) = (ring.top(), ring.bottom());
    [[from + lean, top], [to + lean, top], [to - lean, bottom], [from - lean, bottom]].map(|[x, y]| [(x - r.left()) / r.width(), (y - r.top()) / r.height()])
}
fn over_ink(tint: Color32, k: f32) -> [u8; 3] {
    let [a, b] = [INK, tint].map(|c| [c.r(), c.g(), c.b()].map(f32::from));
    std::array::from_fn(|i| (a[i] + (b[i] - a[i]) * k) as u8)
}
/// A cell under a cursor: larger, within its grid's place.
fn enlarged(r: Rect, area: Rect, by: f32) -> Rect {
    let r = Rect::from_center_size(r.center(), r.size() * by);
    r.translate(vec2((area.left() - r.left()).max(0.) + (area.right() - r.right()).min(0.), (area.top() - r.top()).max(0.) + (area.bottom() - r.bottom()).min(0.)))
}
struct Canvas {
    p: egui::Painter,
    at: Option<Pos2>,
    cells: Vec<(Rect, usize, Op)>,
    unit: f32,
}
impl Canvas {
    // Clip the sweep to this seat, even when several pads lock together.
    fn sweep(&self, r: Rect, at: f32, tint: Color32) {
        if !(0.0..1.).contains(&at) {
            return;
        }
        let p = self.p.with_clip_rect(r);
        let x = r.left() + r.width() * (1.48 * at - 0.24);
        let skew = r.width() * 0.115;
        let edge = [pos2(x - skew, r.bottom()), pos2(x + skew, r.top())];
        for (width, alpha) in [(0.14, 0.075), (0.042, 0.14), (0.004, 0.55)] {
            p.line_segment(edge, Stroke::new((r.width() * width).max(1.), tint.gamma_multiply(alpha)));
        }
    }
    fn sparks(&self, r: Rect, seat: usize, locked: bool, when: Option<Instant>) {
        let p = self.p.with_clip_rect(r);
        let tint = color(seat);
        let clock = self.p.ctx().input(|i| i.time % 120.) as f32;
        let active = when.map(|t| t.elapsed().as_secs_f32() / if locked { 0.36 } else { 0.18 }).filter(|&t| t < 1.);
        if let Some(t) = active {
            self.sweep(r, t, tint);
            self.border(r, tint.gamma_multiply(1. - t), self.unit * 5.);
        }
        for k in 0..18 {
            let z = (k + seat * 19) as f32;
            let u = (clock * (0.17 + (z * 0.59).fract() * 0.13) + z * 0.38).fract();
            let x = (z * 0.618 + u * 0.16).fract();
            let at = pos2(r.left() + r.width() * x, r.bottom() - r.height() * u);
            let light = (std::f32::consts::PI * u).sin() * if locked { 0.76 } else { 0.44 };
            let size = self.unit * (1. + (z * 0.65).fract() * 1.9);
            p.circle_filled(at, size * 2.3, tint.gamma_multiply(light * 0.18));
            p.line_segment([at, at + vec2(size, -size * 1.7)], Stroke::new(size, tint.gamma_multiply(light)));
        }
    }
    fn fill(&self, r: Rect, col: Color32) {
        self.p.rect_filled(r, 0., col);
    }
    fn border(&self, r: Rect, col: Color32, w: f32) {
        self.p.rect_stroke(r, 3., Stroke::new(w.max(1.), col), egui::StrokeKind::Inside);
    }
    fn shade(&self, r: Rect, a: Color32, b: Color32) {
        let mut mesh = egui::Mesh::default();
        for (p, c) in [(r.left_top(), a), (r.right_top(), a), (r.right_bottom(), b), (r.left_bottom(), b)] {
            mesh.colored_vertex(p, c)
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(2, 3, 0);
        self.p.add(mesh);
    }
    /// `a` on the left into `b` on the right.
    fn across(&self, r: Rect, a: Color32, b: Color32) {
        let mut mesh = egui::Mesh::default();
        for (p, c) in [(r.left_top(), a), (r.right_top(), b), (r.right_bottom(), b), (r.left_bottom(), a)] {
            mesh.colored_vertex(p, c)
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(2, 3, 0);
        self.p.add(mesh);
    }
    fn text(&self, r: Rect, s: &str, col: Color32, size: f32, align: Align2) {
        let font = if size < 0. { FontId::proportional(-size) } else { display(size) };
        let mut galley = self.p.layout_no_wrap(s.to_string(), font.clone(), col);
        let scale = (r.width() / galley.size().x.max(1.)).min(r.height() / galley.size().y.max(1.));
        if scale < 1. {
            galley = self.p.layout_no_wrap(s.to_string(), FontId::new((font.size * scale).max(1.), font.family), col)
        }
        self.p.galley(align.align_size_within_rect(galley.size(), r).min, galley, col);
    }
    fn title(&self, r: Rect, s: &str, col: Color32) {
        self.text(r, s, col, r.height() * 0.94, Align2::CENTER_CENTER)
    }
    fn hit(&mut self, r: Rect, i: usize, op: Op) {
        self.cells.push((r, i, op));
        if self.at.is_some_and(|p| r.contains(p)) {
            self.border(r, GOLD, 1.6 * self.unit)
        }
    }
    fn button(&mut self, r: Rect, s: &str, i: usize, op: Op, col: Color32) {
        let bright = col != PANEL && col != INK;
        self.p.rect_filled(r, 4., col);
        if !bright {
            self.border(r, EDGE, self.unit)
        }
        self.text(r.shrink2(vec2(r.width() * 0.06, 1.)), s, if bright { INK } else { LIGHT }, 0.64 * r.height(), Align2::CENTER_CENTER);
        self.hit(r, i, op);
    }
    fn image(&self, t: &egui::TextureHandle, r: Rect, flip: bool, fit: bool) {
        let aspect = t.aspect_ratio();
        let ratio = r.aspect_ratio() / aspect;
        let (w, h) = if fit { (ratio.recip().min(1.), ratio.min(1.)) } else { (1., 1.) };
        let (u, v) = if fit { (1., 1.) } else { (ratio.min(1.), ratio.recip().min(1.)) };
        let mut uv = Rect::from_min_size(pos2((1. - u) * 0.5, (1. - v) * 0.24), vec2(u, v));
        if flip {
            std::mem::swap(&mut uv.min.x, &mut uv.max.x)
        }
        self.p.image(t.id(), rect(r, (1. - w) * 0.5, (1. - h) * 0.4, w, h), uv, Color32::WHITE);
    }
}
impl Menu {
    fn portrait(&mut self, c: &Canvas, g: usize, k: usize, alt: bool) -> Option<egui::TextureHandle> {
        let key = self.games[g].fighters[k].choices.first()?;
        self.picker.art.load(c.p.ctx(), self.picker.root.as_ref()?, key, Some((k, alt)))
    }
    fn hero(&mut self, c: &mut Canvas, r: Rect, i: usize) {
        let s = self.seats[i];
        let title = self.games[s.game].game;
        let color = color(i);
        let count = self.count();
        let duo = count <= 2;
        let right = duo && i == 1;
        let wide = duo && r.aspect_ratio() > 1.18;
        // His figure is drawn under the page (`figure`): nothing covers it on this side.
        let page = c.p.ctx().content_rect();
        let feet = r.top() + r.height() * if wide { 0.95 } else { 0.78 };
        let middle = r.left()
            + r.width()
                * if !wide {
                    0.76
                } else if right {
                    0.2
                } else {
                    0.8
                };
        let high = r.height() * if wide { 0.92 } else { 0.76 };
        self.picker.stands[i] = Some([(middle - page.left()) / page.width(), (feet - page.top()) / page.height(), high / page.height()]);
        let tint = color.gamma_multiply(0.42);
        if right {
            c.across(rect(r, 0.34, 0., 0.2, 1.), Color32::TRANSPARENT, tint);
            c.fill(rect(r, 0.54, 0., 0.46, 1.), tint);
        } else {
            c.fill(rect(r, 0., 0., 0.46, 1.), tint);
            c.across(rect(r, 0.46, 0., 0.2, 1.), tint, Color32::TRANSPARENT);
        }
        let flip = match title {
            Title::T4 => [1, 5, 7, 8, 10, 12, 14, 15, 17].contains(&s.fighter),
            Title::Ttt => [1, 4, 5, 6, 7, 9, 10, 12, 14, 17].contains(&s.fighter),
            Title::Br3 => [1, 4, 6, 7, 8, 9].contains(&s.fighter),
            _ => false,
        } ^ (if duo { right } else { i >= count.div_ceil(2) });
        if let Some(tex) = self.portrait(c, s.game, s.fighter, s.costume > 0) {
            let image = if wide { rect(r, if right { 0.33 } else { 0.41 }, 0.04, 0.26, 0.96) } else { rect(r, 0., 0., 0.55, 0.84) };
            c.image(&tex, image, flip, true);
        }
        if !wide {
            c.shade(rect(r, 0., 0.42, 0.55, 0.58), Color32::TRANSPARENT, Color32::from_black_alpha(200));
        }
        if !self.picker.fx.still {
            c.sparks(r, i, self.picker.ready[i], self.picker.fx.pulse[i]);
        }
        let panel = if wide { rect(r, if right { 0.6 } else { 0.04 }, 0.14, 0.36, 0.72) } else { rect(r, 0.052, 0.045, 0.896, 0.91) };
        let a = if right { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER };
        let strip = rect(panel, 0., 0., 1., if wide { 0.13 } else { 0.105 });
        let badge = strip.width().min(strip.height() * 8.);
        let badge = Rect::from_min_size(pos2(if right { strip.right() - badge } else { strip.left() }, strip.top()), vec2(badge, strip.height()));
        let id = rect(badge, if right { 0.74 } else { 0. }, 0., 0.26, 1.);
        c.p.rect_filled(id, 3., color);
        c.title(id.shrink(1.), &format!("P{}", i + 1), INK);
        let status = if s.cpu {
            "CPU"
        } else if self.picker.pads[i] {
            "PAD"
        } else {
            "HUMAN"
        };
        let control = rect(badge, if right { 0.24 } else { 0.30 }, 0., 0.42, 1.);
        c.fill(control, Color32::from_black_alpha(192));
        c.border(control, if self.picker.pads[i] { color } else { EDGE }, 1.);
        c.text(control.shrink(2.), status, LIGHT, -control.height() * 0.53, Align2::CENTER_CENTER);
        if self.picker.phase == Phase::Fighters {
            c.hit(control, i, Op::Cpu)
        }
        if count == 4 && self.picker.teams {
            let tag = rect(strip, 0.65, 0., 0.35, 1.);
            c.fill(tag, Color32::from_black_alpha(190));
            c.title(tag.shrink(2.), if i.is_multiple_of(2) { "TEAM A" } else { "TEAM B" }, color)
        }
        let name = label(&self.fighter(s).label);
        let nr = if wide { rect(panel, 0., 0.15, 1., 0.41) } else { rect(panel, 0., 0.555, 1., 0.19) };
        c.text(nr.translate(vec2(0., 2. * c.unit)), &name, Color32::BLACK, nr.height(), a);
        c.text(nr, &name, LIGHT, nr.height(), a);
        let line = rect(panel, 0., if wide { 0.56 } else { 0.74 }, 1., if wide { 0.105 } else { 0.082 });
        c.text(line, &title.name().to_uppercase(), color, -(line.height() * 0.76).min(16. * c.unit), a);
        let len = self.fighter(s).choices.len();
        let taken = (0..count).any(|j| j != i && self.picker.ready[j] && self.pick(i) == self.pick(j));
        let value = if taken {
            "TAKEN".into()
        } else if len == 1 {
            "DEFAULT".into()
        } else {
            format!("OUTFIT  {:02} / {:02}", s.costume + 1, len)
        };
        let low = rect(panel, 0., if wide { 0.74 } else { 0.83 }, 1., if wide { 0.24 } else { 0.17 });
        let bar = rect(low, if right { 0.46 } else { 0. }, 0., 0.54, 1.);
        c.fill(bar, Color32::from_black_alpha(147));
        c.border(bar, EDGE, 1.);
        c.text(rect(bar, 0.17, 0., 0.66, 1.), &value, if taken { GOLD } else { LIGHT }, -(bar.height() * 0.43).min(15. * c.unit), Align2::CENTER_CENTER);
        if len > 1 && self.picker.phase == Phase::Fighters && !self.picker.ready[i] {
            for (x, op, l) in [(0., Op::Outfit(-1), "<"), (0.8, Op::Outfit(1), ">")] {
                let b = rect(bar, x, 0., 0.2, 1.);
                c.title(b.shrink(b.height() * 0.14), l, LIGHT);
                c.hit(b, i, op)
            }
        }
        if self.picker.phase == Phase::Fighters {
            let ready = self.picker.ready[i];
            let b = rect(low, if right { 0. } else { 0.57 }, 0., 0.43, 1.);
            c.button(b, if ready { "READY" } else { "SELECT" }, i, if ready { Op::Back } else { Op::Confirm }, if ready { color } else { PANEL });
            if ready {
                c.border(r, color, 4. * c.unit);
            }
        }
    }
    /// Scrolls a grid that is higher than its place to the cursors that moved (player, cell). Where it stands, and by how
    /// much it is higher.
    fn follow(&mut self, grid: &grid::Grid, area: Rect, panel: usize, picks: &[(usize, usize)]) -> (Vec2, f32) {
        let high = grid.size.y - area.height();
        for &(i, k) in picks.iter().rev() {
            if self.picker.seen[panel][i].replace(k) != Some(k) {
                let r = grid.cells[k].rect;
                self.picker.scroll[panel] = self.picker.scroll[panel].max(r.max.y - area.height()).min((r.min.y - r.height() * 0.4).max(0.));
            }
        }
        self.picker.scroll[panel] = self.picker.scroll[panel].clamp(0., high.max(0.));
        self.picker.tall[panel] = (high > 0.).then_some(area);
        (area.min.to_vec2() + vec2(0., if high > 0. { -self.picker.scroll[panel] } else { -high * 0.5 }), high)
    }
    /// How far it is scrolled.
    fn track(&self, c: &Canvas, grid: &grid::Grid, area: Rect, panel: usize, high: f32) {
        if high > 0. {
            let track = Rect::from_min_max(pos2(area.right() + 3. * c.unit, area.top()), pos2(area.right() + 7. * c.unit, area.bottom()));
            c.fill(track, PANEL);
            c.fill(rect(track, 0., self.picker.scroll[panel] / grid.size.y, 1., area.height() / grid.size.y), DIM);
        }
    }
    /// The games over their cells. `title`: that over a cell, and a short one.
    fn labels(&self, c: &Canvas, grid: &grid::Grid, area: Rect, to: Vec2, title: impl Fn(usize) -> (String, String)) {
        for &(r, g) in &grid.labels {
            let r = r.translate(to);
            if !r.intersects(area) {
                continue;
            }
            let line = Rect::from_min_max(pos2(r.left() + 1., r.bottom() - 2.), pos2(r.right() - 1., r.bottom() - 0.5));
            c.fill(line, tint(g, 0.75));
            let (long, short) = title(grid.cells.iter().position(|c| c.game == g).unwrap_or(0));
            let font = r.height() * 0.86;
            let fits = c.p.layout_no_wrap(long.clone(), display(font), LIGHT).size().x <= r.width();
            c.text(Rect::from_min_max(r.min, pos2(r.right(), line.top())), if fits { &long } else { &short }, tint(g, 1.), font, Align2::LEFT_CENTER);
        }
    }
    /// Everybody, by game, and the players' cursors.
    /// `own`: the window of this player alone.
    fn wall(&mut self, c: &mut Canvas, grid: &grid::Grid, area: Rect, own: Option<usize>) {
        let n = self.count();
        let panel = own.map_or(0, |i| i + 1);
        let picks: Vec<_> = (0..n).filter(|&i| own.is_none_or(|o| o == i)).map(|i| (i, grid.at(self.seats[i].game, self.seats[i].fighter))).collect();
        let (to, high) = self.follow(grid, area, panel, &picks);
        let screen = c.p.clone();
        c.p = screen.with_clip_rect(area.expand(if high > 0. { 0. } else { 6. * c.unit }));
        // The mouse and the finger choose for the first who has not.
        let hand = own.or_else(|| (0..n).find(|&i| !self.picker.ready[i]));
        let shown = |r: Rect| r.intersects(area);
        self.labels(c, grid, area, to, |k| {
            let game = self.games[grid.cells[k].game].game;
            (game.name().to_uppercase(), short(game).into())
        });
        let mut new = 3;
        let side = grid.cells[0].rect.width();
        let pixels = ((side * c.p.ctx().pixels_per_point() * 1.4) as u32).next_power_of_two().clamp(32, 256);
        let names = side > 60. * c.unit.max(0.8);
        let over = c.at.filter(|p| area.contains(*p)).and_then(|p| grid.cells.iter().position(|k| k.rect.translate(to).contains(p)));
        let mut art = std::mem::take(&mut self.picker.art);
        let mut face = |c: &Canvas, k: usize, r: Rect, large: bool| {
            let cell = &grid.cells[k];
            let game = &self.games[cell.game];
            let who = &game.fighters[cell.fighter];
            let more = own.is_none() && cell.fighter == game.main;
            c.fill(r, PANEL);
            c.shade(r, tint(cell.game, 0.34), tint(cell.game, 0.12));
            let key = self.picker.root.as_ref().zip(who.choices.first());
            if let Some(tex) = key.and_then(|(root, key)| art.thumb(c.p.ctx(), root, key, Some(cell.fighter), pixels, &mut new)) {
                c.image(&tex, r, false, false)
            }
            if more {
                c.fill(r, Color32::from_black_alpha(150));
                c.title(rect(r, 0.04, 0.2, 0.92, 0.5), &format!("+{}", game.fighters.len() - game.main), GOLD);
            } else if names || large {
                let name = label(&who.label);
                let name = name.trim_start_matches("LING ").split(' ').next().unwrap_or(&name).to_string();
                c.shade(rect(r, 0., 0.5, 1., 0.5), Color32::TRANSPARENT, Color32::from_black_alpha(235));
                c.title(rect(r, 0.03, 0.73, 0.94, 0.25), &name, LIGHT);
            }
        };
        for (k, cell) in grid.cells.iter().enumerate() {
            let r = cell.rect.translate(to);
            if !shown(r) {
                continue;
            }
            let r = r.shrink(0.8);
            face(c, k, r, false);
            let gone = |key: &String| (0..n).any(|j| self.picker.ready[j] && self.pick(j) == key);
            let game = &self.games[cell.game];
            if hand.is_some_and(|i| self.taken(i, cell.game)) || (own.is_some() || cell.fighter < game.main) && game.fighters[cell.fighter].choices.iter().all(gone) {
                c.fill(r, Color32::from_black_alpha(165));
            }
        }
        // (the cells under the cursors stand out larger, over the others)
        let large = |k: usize| enlarged(grid.cells[k].rect.translate(to), area, if names { 1.12 } else { 1.7 });
        if let Some(k) = over.filter(|&k| picks.iter().all(|p| p.1 != k)) {
            let r = large(k);
            face(c, k, r, true);
            c.border(r, LIGHT, 1.5 * c.unit);
        }
        let glow = if self.picker.fx.still { 0. } else { 0.9 + 0.9 * (c.p.ctx().input(|i| i.time % 120.) as f32 * 4.).sin() };
        for &(i, k) in &picks {
            // (who stand on one cell share it)
            let same: Vec<_> = picks.iter().filter(|p| p.1 == k).map(|p| p.0).collect();
            let r = large(k);
            if same[0] == i {
                face(c, k, r, true);
            }
            let at = same.iter().position(|&j| j == i).unwrap_or(0);
            let ready = self.picker.ready[i];
            c.border(r.shrink(at as f32 * 3. * c.unit), color(i), (3. + if ready { 0. } else { glow }) * c.unit);
            let w = (0.36f32).min(1. / same.len() as f32);
            let chip = rect(r, at as f32 * w, 0., w, 0.27);
            c.fill(chip, if ready { LIGHT } else { color(i) });
            c.title(chip, &format!("P{}", i + 1), INK);
        }
        for (k, cell) in grid.cells.iter().enumerate() {
            let r = cell.rect.translate(to).intersect(area);
            if let (Some(i), true) = (hand, r.is_positive()) {
                c.cells.push((r, i, Op::Pick(k)));
            }
        }
        self.picker.art = art;
        if let Some(i) = hand {
            self.picker.lanes.push((area, i));
        }
        c.p = screen;
        self.track(c, grid, area, panel, high);
    }
}
impl Menu {
    fn venue(&mut self, c: &mut Canvas, page: Rect, r: Rect) {
        let (name, key) = &self.stages[self.stage];
        let image = self.picker.root.as_ref().and_then(|root| self.picker.art.load(c.p.ctx(), root, key, None));
        if let Some(tex) = image
            && !self.picker.art.preview.as_ref().is_some_and(|p| p.ready(key))
        {
            c.image(&tex, page, false, false)
        }
        c.shade(r, Color32::TRANSPARENT, Color32::from_black_alpha(102));
        let (prefix, name) = name.split_once(" · ").unwrap_or(("", name));
        let width = if r.aspect_ratio() < 1.4 { 0.88 } else { 0.64 };
        for i in 0..self.count() {
            let seat = self.seats[i];
            let label = format!("P{}  {}", i + 1, label(&self.fighter(seat).label));
            let b = rect(r, 0.04 + width * i as f32 / self.count() as f32, 0.07, width / self.count() as f32, 0.1);
            c.fill(b, Color32::from_black_alpha(193));
            c.text(b.shrink(3.), &label, color(i), -14. * c.unit, Align2::CENTER_CENTER);
            c.hit(b, i, Op::Back)
        }
        c.text(rect(r, 0.043, 0.56, 0.86, 0.09), prefix, GOLD, -18. * c.unit, Align2::LEFT_CENTER);
        c.text(rect(r, 0.04, 0.63, 0.92, 0.31), &name.to_uppercase(), LIGHT, r.height() * 0.29, Align2::LEFT_CENTER);
    }
    /// Every arena, by game, and the cursor.
    fn stages(&mut self, c: &mut Canvas, area: Rect, grid: &grid::Grid) {
        c.fill(area.expand2(vec2(12., 7.) * c.unit), Color32::from_black_alpha(205));
        let (to, high) = self.follow(grid, area, 0, &[(0, self.stage)]);
        let screen = c.p.clone();
        c.p = screen.with_clip_rect(area.expand(if high > 0. { 0. } else { 6. * c.unit }));
        self.labels(c, grid, area, to, |k| {
            let (name, key) = &self.stages[k];
            let tag = name.split_once(" · ").map_or("", |n| n.0);
            let game = Title::from_kind(key.split(':').next().unwrap_or_default());
            let long = match tag {
                "T1" => "TEKKEN".into(),
                "T2" => "TEKKEN 2".into(),
                "CS" => "COUNTER-STRIKE".into(),
                _ => game.map_or(tag.into(), |g| g.name().to_uppercase()),
            };
            (long, tag.into())
        });
        let mut new = 2;
        let size = grid.cells[0].rect.size();
        let pixels = ((size.y * c.p.ctx().pixels_per_point() * 1.4) as u32).next_power_of_two().clamp(32, 256);
        let mut art = std::mem::take(&mut self.picker.art);
        let mut face = |c: &Canvas, k: usize, r: Rect, large: bool| {
            let (name, key) = &self.stages[k];
            let name = name.split_once(" · ").map_or(&**name, |n| n.1).to_uppercase();
            let game = grid.cells[k].game;
            c.fill(r, PANEL);
            c.shade(r, tint(game, 0.5), tint(game, 0.18));
            let image = self.picker.root.as_ref().and_then(|root| art.thumb(c.p.ctx(), root, key, None, pixels, &mut new));
            if let Some(tex) = &image {
                c.image(tex, r, false, false)
            }
            if large || size.x > 90. * c.unit.max(0.8) {
                c.shade(rect(r, 0., 0.45, 1., 0.55), Color32::TRANSPARENT, Color32::from_black_alpha(235));
                c.title(rect(r, 0.03, 0.68, 0.94, 0.3), &name, LIGHT);
            } else if image.is_none() {
                // (its game has no picture of it)
                c.title(rect(r, 0.06, 0.25, 0.88, 0.5), &brief(&name), DIM);
            }
        };
        for (k, cell) in grid.cells.iter().enumerate() {
            let r = cell.rect.translate(to);
            if r.intersects(area) {
                face(c, k, r.shrink(0.8), false);
                c.cells.push((r.intersect(area), 0, Op::Pick(k)));
            }
        }
        let over = c.at.filter(|p| area.contains(*p)).and_then(|p| grid.cells.iter().position(|k| k.rect.translate(to).contains(p)));
        for (k, tint, line) in over.filter(|&k| k != self.stage).map(|k| (k, LIGHT, 1.5)).into_iter().chain([(self.stage, GOLD, 3.5)]) {
            let r = enlarged(grid.cells[k].rect.translate(to), area, 2.4);
            face(c, k, r, true);
            c.border(r, tint, line * c.unit);
        }
        self.picker.art = art;
        c.p = screen;
        self.track(c, grid, area, 0, high);
    }
    fn header(&self, c: &mut Canvas, r: Rect) {
        c.fill(r, if self.picker.phase == Phase::Arena { GLASS } else { INK });
        let thin = r.aspect_ratio() < 12.;
        let picking = self.picker.phase == Phase::Fighters;
        let back = rect(r, 0.018, 0.19, if thin { 0.08 } else { 0.034 }, 0.62);
        c.button(back, "<", 0, Op::Exit, PANEL);
        if !thin {
            c.title(rect(r, 0.062, 0.2, 0.122, 0.60), "OPENKUMITE", LIGHT);
            c.text(rect(r, 0.2, 0., 0.094, 1.), "CROSS-FIGHT", DIM, -14. * c.unit, Align2::LEFT_CENTER)
        }
        let steps = rect(r, if thin { 0.115 } else { 0.315 }, 0., if thin { 0.455 } else { 0.342 }, 1.);
        let second = match self.picker.mode {
            Mode::Arcade => (Phase::Ladder, "LADDER"),
            Mode::Cup => (Phase::Cup, "BRACKET"),
            _ => (Phase::Arena, "ARENA"),
        };
        for (i, (phase, k)) in [(Phase::Fighters, "FIGHTERS"), second].iter().enumerate() {
            let b = tile(steps, i, 2, 1);
            let active = self.picker.phase == *phase;
            let label = if thin { k.to_string() } else { format!("0{}  {k}", i + 1) };
            c.text(b, &label, if active { GOLD } else { DIM }, -15. * c.unit, Align2::CENTER_CENTER);
            if active {
                c.fill(rect(b, 0.1, 0.94, 0.8, 0.06), GOLD)
            }
            if !picking && *phase == Phase::Fighters {
                c.hit(b, 0, Op::Exit)
            }
        }
        if picking && self.picker.mode == Mode::Versus {
            let counts = if thin { rect(r, 0.58, 0.18, 0.28, 0.64) } else { rect(r, 0.792, 0.20, 0.122, 0.6) };
            for n in 2..=4 {
                c.button(tile(counts, n - 2, 3, 1), &format!("{n}P"), 0, Op::Count(n), if self.count() == n { GOLD } else { PANEL })
            }
            if self.count() == 4 && !thin {
                c.button(rect(r, 0.68, 0.22, 0.10, 0.56), if self.picker.teams { "2 VS 2" } else { "FREE FOR ALL" }, 0, Op::Teams, PANEL)
            }
        } else if picking && self.picker.mode == Mode::Cup {
            let sizes = if thin { rect(r, 0.58, 0.18, 0.28, 0.64) } else { rect(r, 0.792, 0.20, 0.122, 0.6) };
            for (k, n) in cup::SIZES.iter().enumerate() {
                c.button(tile(sizes, k, 2, 1), &n.to_string(), 0, Op::Count(k), if self.picker.cup.size == k { GOLD } else { PANEL })
            }
            if !thin {
                c.button(rect(r, 0.68, 0.22, 0.10, 0.56), self.picker.cup.form.name(), 0, Op::Teams, PANEL)
            }
        } else if !thin {
            let mode = match self.picker.mode {
                Mode::Versus => "VERSUS",
                Mode::Arcade => "ARCADE",
                Mode::Practice => "PRACTICE",
                Mode::Online => "ONLINE",
                Mode::Cup => self.picker.cup.form.name(),
            };
            c.text(rect(r, 0.70, 0., 0.21, 1.), mode, DIM, -15. * c.unit, Align2::RIGHT_CENTER)
        }
        c.button(rect(r, if thin { 0.87 } else { 0.925 }, 0.22, if thin { 0.11 } else { 0.056 }, 0.56), "MENU", 0, Op::Settings, PANEL)
    }
    fn footer(&self, c: &mut Canvas, r: Rect) {
        c.fill(r, if self.picker.phase == Phase::Arena { GLASS } else { INK });
        let thin = r.aspect_ratio() < 12.;
        let tag = if self.picker.mode != Mode::Versus {
            ""
        } else if self.count() == 4 && self.picker.teams {
            "P1 + P3   VS   P2 + P4"
        } else if self.count() < 4 {
            "START   Join player"
        } else {
            "FREE FOR ALL"
        };
        let (text, right) = match self.picker.phase {
            Phase::Fighters => {
                (if thin { "LB RB  Game    X  Outfit    A  Select    B  Undo" } else { "LB  RB   Game         LT  RT   Outfit         Y   Random         A   Select         B   Undo" }, tag)
            }
            Phase::Ladder => {
                let ladder = &self.picker.ladder;
                (
                    "",
                    if ladder.won() {
                        "A    MAIN MENU"
                    } else if ladder.lost {
                        "A    CONTINUE  >"
                    } else {
                        "A    FIGHT  >"
                    },
                )
            }
            Phase::Cup => {
                (if self.unplayed() { "Only the CPU plays here: watch it, or let it be decided." } else { "" }, if self.picker.cup.champion().is_some() { "A    MAIN MENU" } else { "A    FIGHT  >" })
            }
            _ => (
                "LB  RB   Game         Y   Random",
                match self.picker.mode {
                    Mode::Practice => "A    TRAIN  >",
                    Mode::Online => "A    GO ONLINE  >",
                    _ => "A    FIGHT  >",
                },
            ),
        };
        if self.picker.phase == Phase::Fighters {
            c.text(rect(r, 0.036, 0., 0.66, 1.), text, DIM, -16. * c.unit, Align2::LEFT_CENTER);
            c.text(rect(r, 0.716, 0., 0.25, 1.), right, GOLD, -16. * c.unit, Align2::RIGHT_CENTER)
        } else {
            let over = match self.picker.phase {
                Phase::Ladder => self.picker.ladder.won(),
                Phase::Cup => self.picker.cup.champion().is_some(),
                _ => false,
            };
            if !over {
                c.button(rect(r, 0.03, 0.17, 0.14, 0.66), if self.picker.phase == Phase::Arena { "<  BACK" } else { "<  GIVE UP" }, 0, Op::Back, PANEL);
            }
            if self.picker.phase == Phase::Cup && self.unplayed() {
                c.button(rect(r, 0.572, 0.17, 0.14, 0.66), "Y    SKIP", 0, Op::Random, PANEL);
            }
            c.text(rect(r, 0.198, 0., 0.348, 1.), text, DIM, -16. * c.unit, Align2::LEFT_CENTER);
            if self.picker.phase == Phase::Arena {
                c.button(rect(r, 0.572, 0.17, 0.14, 0.66), "RANDOM", 0, Op::Random, PANEL);
            }
            c.button(rect(r, 0.74, 0.17, 0.23, 0.66), right, 0, Op::Confirm, GOLD);
        }
    }
    /// The main menu: what can be played on the left, two fighters of two games on the right.
    fn title_page(&mut self, c: &mut Canvas, r: Rect) {
        self.change_duel();
        let upright = r.height() > r.width() * 1.08;
        let ring = if upright { rect(r, 0., 0.13, 1., 0.37) } else { rect(r, 0.36, 0., 0.64, 1.) };
        let lean = ring.height() * 0.09;
        let middle = ring.center().x;
        let mut slabs = vec![];
        let mut slab = |from: f32, to: f32, tint: Color32, k: f32| slabs.push((leaning(r, ring, from, to, lean), over_ink(tint, k)));
        slab(ring.left() + if upright { -lean } else { lean }, middle, color(0), 0.2);
        slab(middle, ring.right() + lean, color(1), 0.2);
        slab(middle - 1.5 * c.unit, middle + 1.5 * c.unit, GOLD, 1.);
        self.picker.slabs = slabs;
        let duel = self.picker.home.duel;
        for (i, seat) in duel.into_iter().enumerate() {
            let at = ring.left() + ring.width() * if i == 0 { 0.28 } else { 0.74 };
            let (feet, high) = if upright { (0.8, 0.74) } else { (0.8, 0.66) };
            self.picker.stands[i] = Some([(at - r.left()) / r.width(), (ring.top() + ring.height() * feet - r.top()) / r.height(), ring.height() * high / r.height()]);
            let name = rect(ring, if i == 0 { 0.04 } else { 0.51 }, 0.83, 0.45, 0.075);
            let side = if i == 0 { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER };
            c.text(name, &label(&self.fighter(seat).label), LIGHT, name.height(), side);
            let game = Rect::from_min_size(name.left_bottom(), vec2(name.width(), name.height() * 0.5));
            c.text(game, self.games[seat.game].game.name(), color(i), -15. * c.unit, side);
        }
        let brand = if upright { rect(r, 0.06, 0.025, 0.88, 0.095) } else { rect(r, 0.05, 0.075, 0.33, 0.2) };
        c.text(rect(brand, 0., 0., 1., 0.2), "OpenKumite", GOLD, -20. * c.unit, Align2::LEFT_CENTER);
        c.text(rect(brand, 0., 0.22, 1., 0.78), "CROSS-FIGHT", LIGHT, brand.height() * 0.78, Align2::LEFT_CENTER);
        let list = if upright { rect(r, 0.06, 0.53, 0.88, 0.4) } else { rect(r, 0.05, 0.32, 0.3, 0.56) };
        let row = list.height() / home::HOME.len() as f32;
        // (the pointer chooses when it moves: at rest it leaves the choice to the keys and the pads)
        if c.at != self.picker.home.pointer {
            self.picker.home.pointer = c.at;
            if let Some(k) = c.at.filter(|p| list.contains(*p)).map(|p| ((p.y - list.top()) / row) as usize) {
                self.picker.home.row = k.min(home::HOME.len() - 1);
            }
        }
        for (k, (name, _)) in home::HOME.iter().enumerate() {
            let b = Rect::from_min_size(list.min + vec2(0., row * k as f32), vec2(list.width(), row));
            let chosen = k == self.picker.home.row;
            if chosen {
                let (b, lean) = (b.shrink2(vec2(0., row * 0.06)), row * 0.16);
                let points = vec![b.left_top() + vec2(lean, 0.), b.right_top() + vec2(lean, 0.), b.right_bottom() - vec2(lean, 0.), b.left_bottom() - vec2(lean, 0.)];
                c.p.add(egui::Shape::convex_polygon(points, GOLD, Stroke::NONE));
            }
            let text = b.shrink2(vec2(row * 0.3, row * 0.1));
            c.text(text, name, if chosen { INK } else { LIGHT }, row * 0.68, Align2::LEFT_CENTER);
            c.cells.push((b, 0, Op::Pick(k)));
        }
        let what = if upright { rect(r, 0.06, 0.94, 0.88, 0.035) } else { rect(r, 0.05, 0.895, 0.3, 0.04) };
        c.text(what, home::HOME[self.picker.home.row].1, DIM, -17. * c.unit, Align2::LEFT_CENTER);
    }
    /// Arcade between its fights: who is beaten, who is next and where.
    fn ladder_page(&mut self, c: &mut Canvas, body: Rect) {
        c.p.rect_filled(rect(body, 0., 0., 1., 0.2), 0., INK);
        let strip = rect(body, 0.05, 0.03, 0.9, 0.15);
        let (at, won) = (self.picker.ladder.at, self.picker.ladder.won());
        let rungs = self.picker.ladder.rungs.clone();
        let mut new = 2;
        for (k, (seat, _)) in rungs.iter().enumerate() {
            let b = tile(strip, k, rungs.len(), 1);
            let b = Rect::from_center_size(b.center(), Vec2::splat(b.width().min(b.height())));
            self.small(c, b, *seat, &mut new);
            if k != at {
                c.fill(b, Color32::from_black_alpha(if k < at { 175 } else { 90 }));
            }
            if k < at {
                c.title(rect(b, 0.1, 0.35, 0.8, 0.3), "BEATEN", GOLD);
            }
            c.border(b, if k == at { GOLD } else { EDGE }, if k == at { 3.5 * c.unit } else { 1. });
        }
        let ring = rect(body, 0., 0.2, 1., 0.66);
        let half = |k: f32| rect(ring, k * 0.5, 0., 0.5, 1.);
        self.hero(c, half(0.), 0);
        let line = rect(body, 0.05, 0.875, 0.9, 0.1);
        c.fill(rect(body, 0., 0.86, 1., 0.14), INK);
        if won {
            self.picker.stands[1] = None;
            c.title(rect(ring, 0.54, 0.28, 0.42, 0.34), "CHAMPION", GOLD);
            c.text(line, "All eight are beaten.", LIGHT, line.height() * 0.7, Align2::CENTER_CENTER);
            return;
        }
        self.hero(c, half(1.), 1);
        c.title(rect(ring, 0.434, 0.33, 0.132, 0.2), "VS", GOLD);
        let place = self.stages[self.stage].0.split_once(" · ").map_or(&*self.stages[self.stage].0, |n| n.1).to_uppercase();
        let lead = if self.picker.ladder.lost { "BEATEN. TRY AGAIN" } else { "NEXT" };
        c.text(line, &format!("{lead}: FIGHT {} OF {}, {place}", at + 1, rungs.len()), LIGHT, line.height() * 0.6, Align2::CENTER_CENTER);
    }
    /// The small picture of a fighter.
    fn small(&mut self, c: &Canvas, b: Rect, seat: Seat, new: &mut usize) {
        c.fill(b, PANEL);
        c.shade(b, tint(seat.game, 0.34), tint(seat.game, 0.12));
        let key = self.games[seat.game].fighters[seat.fighter].choices[0].clone();
        if let Some(tex) = self.picker.root.as_ref().and_then(|root| self.picker.art.thumb(c.p.ctx(), root, &key, Some(seat.fighter), 128, new)) {
            c.image(&tex, b, false, false)
        }
    }
    /// Beside the one who is being chosen: who is in the tournament already.
    fn entrants(&mut self, c: &mut Canvas, r: Rect) {
        let (n, all) = (self.picker.cup.fighters.len(), self.picker.cup.places());
        c.text(rect(r, 0., 0., 0.6, 0.2), "TOURNAMENT", LIGHT, r.height(), Align2::LEFT_CENTER);
        c.text(rect(r, 0.62, 0., 0.38, 0.2), &format!("{n} OF {all}"), GOLD, r.height() * 0.15, Align2::RIGHT_CENTER);
        let place = rect(r, 0., 0.24, 1., 0.52);
        let rows = all / 8;
        let mut new = 2;
        for k in 0..all {
            let b = tile(place, k, 8, rows);
            let b = Rect::from_center_size(b.center(), Vec2::splat(b.width().min(b.height())));
            if let Some(&seat) = self.picker.cup.fighters.get(k) {
                self.small(c, b, seat, &mut new);
                if !seat.cpu {
                    let chip = rect(b, 0., 0.76, 1., 0.24);
                    c.fill(chip, color(0));
                    c.title(chip, "HUMAN", INK);
                }
            } else {
                c.fill(b, PANEL);
            }
            c.border(b, if k == n { GOLD } else { EDGE }, if k == n { 2.5 * c.unit } else { 1. });
        }
        c.button(rect(r, 0.62, 0.82, 0.38, 0.18), "FILL WITH CPU", 0, Op::Fill, PANEL);
        c.text(rect(r, 0., 0.82, 0.58, 0.18), "One fighter of each game. CPU or human: R3, or 1.", DIM, -16. * c.unit, Align2::LEFT_CENTER);
    }
    /// The tournament between its matches: the bracket closes in from both sides on the next match, and on the champion.
    fn bracket(&mut self, c: &mut Canvas, body: Rect) {
        let upright = body.height() > body.width();
        let (place, ring) = if upright { (rect(body, 0.02, 0.01, 0.96, 0.52), rect(body, 0., 0.54, 1., 0.36)) } else { (rect(body, 0.015, 0.02, 0.97, 0.86), rect(body, 0.3, 0.03, 0.4, 0.83)) };
        let sizes = self.picker.cup.sizes();
        let columns = sizes.len() - 1;
        let share = if upright { 0.48 } else { 0.29 };
        let rounds = self.picker.cup.rounds.clone();
        let next = self.picker.cup.next();
        let now = rounds.iter().rposition(|r| next.iter().all(|s| r.contains(s))).unwrap_or(columns);
        let mut new = 2;
        let wide = place.width() * share / columns as f32;
        // Where a round's side stands.
        let cell = |round: usize, k: usize| {
            let half = sizes[round] / 2;
            let (right, row) = (k >= half, k % half);
            let x = if right { place.right() - wide * (round as f32 + 0.5) } else { place.left() + wide * (round as f32 + 0.5) };
            let high = place.height() / half as f32;
            Rect::from_center_size(pos2(x, place.top() + high * (row as f32 + 0.5)), vec2(wide * 0.78, (high * 0.88).min(wide * 0.78)))
        };
        for round in 0..columns {
            for k in 0..sizes[round] {
                let b = cell(round, k);
                if sizes[round + 1] > 1 {
                    let to = cell(round + 1, k * sizes[round + 1] / sizes[round]);
                    let left = b.center().x < to.center().x;
                    let (from, to) = if left { (b.right_center(), to.left_center()) } else { (b.left_center(), to.right_center()) };
                    let x = (from.x + to.x) * 0.5;
                    c.p.add(egui::Shape::line(vec![from, pos2(x, from.y), pos2(x, to.y), to], Stroke::new(1.5 * c.unit, EDGE)));
                }
            }
        }
        for round in 0..columns {
            for k in 0..sizes[round] {
                let b = cell(round, k);
                let Some(&side) = rounds.get(round).and_then(|r| r.get(k)) else {
                    c.fill(b, PANEL);
                    c.border(b, EDGE, 1.);
                    continue;
                };
                let who = self.picker.cup.side(side).to_vec();
                let one = b.height().min(b.width() / who.len() as f32);
                let all = Rect::from_center_size(b.center(), vec2(one * who.len() as f32, one));
                for (i, &seat) in who.iter().enumerate() {
                    let b = tile(all, i, who.len(), 1);
                    self.small(c, b, seat, &mut new);
                    if !seat.cpu {
                        c.fill(rect(b, 0., 0.9, 1., 0.1), color(0));
                    }
                }
                let fighting = round == now && next.contains(&side);
                // (his group is decided, and he does not go on)
                let decided = rounds.get(round + 1).is_some_and(|r| r.len() > k * sizes[round + 1] / sizes[round]);
                if decided && !rounds[round + 1].contains(&side) {
                    c.fill(all, Color32::from_black_alpha(185));
                }
                c.border(all, if fighting { GOLD } else { EDGE }, if fighting { 3. * c.unit } else { 1. });
            }
        }
        let line = rect(body, 0.05, 0.91, 0.9, 0.07);
        let champion = self.picker.cup.champion().map(|s| self.picker.cup.side(s).to_vec());
        let who = champion.clone().unwrap_or_else(|| self.seats[..self.count()].to_vec());
        let page = c.p.ctx().content_rect();
        self.picker.stands = Default::default();
        // (behind the two sides, as on the page while a match loads)
        let lean = ring.height() * 0.06;
        let halves = [(ring.left(), ring.center().x, color(0)), (ring.center().x, ring.right(), color(1))];
        self.picker.slabs = if champion.is_some() { vec![] } else { halves.map(|(from, to, tint)| (leaning(page, ring, from, to, lean), over_ink(tint, 0.18))).to_vec() };
        // Partners stand together.
        let places: Vec<usize> = if champion.is_none() && self.picker.cup.form == cup::Form::Pairs { vec![0, 2, 1, 3] } else { (0..who.len()).collect() };
        let w = ring.width() / who.len() as f32;
        for (at, &i) in places.iter().enumerate() {
            let slot = Rect::from_min_size(ring.min + vec2(w * at as f32, 0.), vec2(w, ring.height()));
            let high = (ring.height() * 0.6).min(w * 1.7);
            let feet = ring.top() + ring.height() * 0.8;
            self.picker.stands[i] = Some([(slot.center().x - page.left()) / page.width(), (feet - page.top()) / page.height(), high / page.height()]);
            let tint = if champion.is_some() { GOLD } else { color(i) };
            c.text(rect(slot, 0.05, 0.84, 0.9, 0.08), &label(&self.fighter(who[i]).label), LIGHT, slot.height() * 0.08, Align2::CENTER_CENTER);
            c.text(rect(slot, 0.05, 0.925, 0.9, 0.05), self.games[who[i].game].game.name(), tint, -14. * c.unit, Align2::CENTER_CENTER);
        }
        let head = rect(ring, 0.05, 0., 0.9, 0.12);
        if champion.is_some() {
            c.title(head, if who.len() > 1 { "CHAMPIONS" } else { "CHAMPION" }, GOLD);
            return;
        }
        let name = match sizes[now] {
            n if n == next.len() => "FINAL".into(),
            4 => "SEMI-FINAL".into(),
            8 => "QUARTER-FINAL".into(),
            _ => format!("ROUND {}", now + 1),
        };
        c.title(head, &name, GOLD);
        if self.picker.cup.form != cup::Form::Free || who.len() == 2 {
            c.title(Rect::from_center_size(rect(ring, 0., 0.4, 1., 0.1).center(), Vec2::splat(ring.height() * 0.12)), "VS", GOLD);
        }
        let place = self.stages[self.stage].0.split_once(" · ").map_or(&*self.stages[self.stage].0, |n| n.1).to_uppercase();
        let fought: usize = rounds[1..].iter().map(Vec::len).sum();
        c.text(line, &format!("MATCH {} OF {}, {place}", fought + 1, sizes[1..].iter().sum::<usize>()), LIGHT, line.height() * 0.7, Align2::CENTER_CENTER);
    }
    pub(super) fn paint(&mut self, ctx: &egui::Context, layout: Layout, mouse: Option<Pos2>, message: Option<&str>) {
        let r = ctx.content_rect();
        let n = self.count();
        let mut c = Canvas { p: ctx.layer_painter(egui::LayerId::background()), at: mouse, cells: vec![], unit: layout.unit };
        let bar = layout.bar;
        let body = layout.body(r);
        self.picker.lanes.clear();
        self.picker.tall.fill(None);
        if self.picker.phase == Phase::Home {
            self.title_page(&mut c, r);
        } else {
            self.header(&mut c, rect(r, 0., 0., 1., bar));
            self.footer(&mut c, rect(r, 0., 1. - bar, 1., bar));
        }
        if self.picker.phase == Phase::Ladder {
            self.ladder_page(&mut c, body);
        } else if self.picker.phase == Phase::Cup {
            self.bracket(&mut c, body);
        } else if self.picker.phase == Phase::Arena {
            self.picker.lanes.push((body, 0));
            self.venue(&mut c, r, rect(body, 0., 0., 1., VENUE));
            self.stages(&mut c, layout.venues(r), &layout.stages)
        } else if self.picker.phase == Phase::Fighters {
            let split = layout.split;
            let area = rect(body, 0., 0., 1., layout.heroes);
            let per = if split { 2 } else { n.max(2) };
            for i in 0..if split { 4 } else { n } {
                let w = 1. / per as f32;
                let h = if split { 0.5 } else { 1. };
                let slot = rect(area, (i % per) as f32 * w, (i / per) as f32 * h, w, h);
                if i >= n {
                    c.fill(slot, INK);
                    c.button(rect(slot, 0.14, 0.395, 0.72, 0.19), "+   JOIN AS P4", 0, Op::Count(4), PANEL);
                    continue;
                }
                if !self.picker.ready[i] {
                    self.picker.lanes.push((slot, i));
                }
                self.hero(&mut c, slot, i);
                c.border(slot, EDGE, 1.);
            }
            if self.picker.mode == Mode::Cup {
                self.entrants(&mut c, rect(area, 0.53, 0.07, 0.44, 0.86));
            } else if n == 1 {
                let side = rect(area, 0.56, 0.2, 0.4, 0.6);
                c.text(rect(side, 0., 0., 1., 0.55), "ARCADE", LIGHT, side.height(), Align2::RIGHT_CENTER);
                c.text(rect(side, 0., 0.62, 1., 0.3), "Choose your fighter. Eight from the other games are waiting.", DIM, -17. * c.unit, Align2::RIGHT_CENTER);
            }
            if n == 2 {
                c.title(rect(area, 0.434, 0.27, 0.132, 0.24), "VS", GOLD);
                if !self.picker.ready.contains(&true) {
                    c.button(rect(area, 0.458, 0.57, 0.084, 0.115), "SWAP", 0, Op::Swap, INK)
                }
            }
        }
        if self.picker.phase == Phase::Fighters {
            c.fill(rect(body, 0., layout.heroes, 1., 1. - layout.heroes), INK);
            let wall = layout.wall(r);
            self.wall(&mut c, &layout.grid, wall, None);
            let line = rect(body, 0., 1. - STATUS, 1., STATUS);
            c.fill(line, PANEL);
            c.text(rect(line, 0.036, 0., 0.928, 1.), &self.total(), LIGHT, -15. * c.unit, Align2::LEFT_CENTER);
            for (i, w) in layout.windows.iter().enumerate() {
                let Some(w) = w else { continue };
                // (nothing under it can be chosen)
                c.cells.retain(|cell| !(wall.expand(1.).contains_rect(cell.0) && w.frame.intersects(cell.0)));
                self.picker.lanes.retain(|l| l.0 != wall);
                c.fill(w.frame, INK);
                c.border(w.frame, color(i), 2.5 * c.unit);
                let bar = Rect::from_min_max(w.frame.min + vec2(12., 5.) * c.unit, pos2(w.area.right(), w.area.top() - 4. * c.unit));
                let game = &self.games[self.seats[i].game];
                c.text(
                    rect(bar, 0., 0., 0.75, 1.),
                    &format!("P{}   {}   {} MORE", i + 1, game.game.name().to_uppercase(), game.fighters.len() - game.main),
                    color(i),
                    bar.height() * 0.84,
                    Align2::LEFT_CENTER,
                );
                c.button(Rect::from_min_max(pos2(bar.right() - bar.height() * 2.6, bar.top()), bar.max), "BACK", i, Op::Back, PANEL);
                self.wall(&mut c, &w.grid, w.area, Some(i));
            }
        }
        let fx = &self.picker.fx;
        if !fx.still {
            if let Some(t) = fx.transition {
                let progress = t.elapsed().as_secs_f32() / 0.42;
                if self.picker.phase == Phase::Arena {
                    c.sweep(rect(body, 0., 0., 1., VENUE), progress, GOLD);
                } else {
                    c.sweep(body, progress, GOLD)
                }
            }
            if let Some(t) = fx.rejected {
                let alpha = (1. - t.elapsed().as_secs_f32() * 4.).max(0.);
                if alpha > 0. {
                    c.border(body, color(1).gamma_multiply(alpha), 4. * c.unit);
                }
            }
        }
        if let Some(k) = self.picker.settings {
            c.cells.clear();
            c.fill(r, Color32::from_black_alpha(196));
            let panel = Rect::from_center_size(r.center(), vec2((r.height() * 0.76).min(r.width() * 0.94), r.height() * 0.84));
            c.fill(panel, INK);
            c.border(panel, EDGE, 1.);
            c.title(rect(panel, 0.07, 0.04, 0.86, 0.105), if self.picker.phase == Phase::Home { "OPTIONS" } else { "CROSS-FIGHT" }, GOLD);
            let items = self.options();
            let row = 0.57 / items.len() as f32;
            for (j, (value, _)) in items.iter().enumerate() {
                c.button(rect(panel, 0.11, 0.17 + row * j as f32, 0.78, row * 0.9), value, 0, Op::Setup(j), if j == k { GOLD } else { PANEL })
            }
            for (i, caption) in ["R3   CPU        START   Menu", "P1   WASD   F / G         P2   Arrows   Enter / Back", "P3   IJKL   N / M          P4   Num 8456   0 / ."].iter().enumerate() {
                c.text(rect(panel, 0.05, 0.77 + i as f32 * 0.06, 0.90, 0.055), caption, DIM, -16. * c.unit, Align2::CENTER_CENTER)
            }
        } else if let Some(text) = self.picker.message.as_ref().filter(|(_, t)| t.elapsed().as_secs_f32() < 2.4).map(|p| p.0.as_str()).or(message) {
            let toast = rect(r, 0.1, 0.88, 0.80, 0.075);
            c.fill(toast, Color32::from_black_alpha(232));
            c.text(toast.shrink(5.), text, GOLD, -18. * c.unit, Align2::CENTER_CENTER);
        }
        if self.picker.settings.is_some() {
            self.picker.tall.fill(None);
            self.picker.lanes.clear();
        }
        self.picker.cells = c.cells;
    }
}
