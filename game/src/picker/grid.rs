//! Every fighter of the pak on one screen: the games one after another, each under its own label.
use super::*;
use std::ops::Range;

pub(super) struct Cell {
    pub game: usize,
    pub fighter: usize,
    pub rect: Rect,
}
/// Places from the grid's top left corner.
pub(super) struct Grid {
    pub cells: Vec<Cell>,
    /// What stands over a game's cells in one row, and the game.
    pub labels: Vec<(Rect, usize)>,
    pub size: Vec2,
}
impl Grid {
    /// The largest cells that show everybody in `area`; never under `least`, where the grid is higher than the area.
    /// `groups`: games and which of their fighters.
    pub fn new(groups: &[(usize, Range<usize>)], area: Vec2, least: f32) -> Self {
        let mut side = (area.y * 0.5).min(area.x / 6.).min(area.y.max(area.x) * 0.1).max(least);
        loop {
            let grid = Self::flow(groups, area.x, side);
            if grid.size.y <= area.y || side <= least {
                return grid;
            }
            side = (side - 0.5).max(least);
        }
    }
    fn flow(groups: &[(usize, Range<usize>)], width: f32, side: f32) -> Self {
        // (one game alone needs no label)
        let label = if groups.len() > 1 { (side * 0.36).clamp(11., 20.) } else { 0. };
        let (mut cells, mut labels, mut row) = (Vec::<Cell>::new(), Vec::<(Rect, usize)>::new(), (0, 0));
        let (mut x, mut y) = (0., 0.);
        // (a full row stands in the middle)
        let centre = |cells: &mut [Cell], labels: &mut [(Rect, usize)], used: f32| {
            let by = vec2((width - used) * 0.5, 0.);
            cells.iter_mut().for_each(|c| c.rect = c.rect.translate(by));
            labels.iter_mut().for_each(|l| l.0 = l.0.translate(by));
        };
        for (game, who) in groups.iter().cloned() {
            let gap = if x > 0. { side * 0.22 } else { 0. };
            x += gap;
            for fighter in who.clone() {
                // (no game leaves one or two alone at the end of a row, or on the next one)
                let left = who.end - fighter;
                let need = if fighter == who.start || left == 3 { left.min(3) } else { 1 };
                if x > 0. && x + side * need as f32 > width + 0.1 {
                    centre(&mut cells[row.0..], &mut labels[row.1..], x - if fighter == who.start { gap } else { 0. });
                    row = (cells.len(), labels.len());
                    (x, y) = (0., y + label + side);
                }
                let rect = Rect::from_min_size(pos2(x, y + label), vec2(side, side));
                match labels[row.1..].last_mut().filter(|l| l.1 == game) {
                    Some(l) => l.0.max.x = rect.max.x,
                    None => labels.push((Rect::from_min_size(pos2(x, y), vec2(side, label)), game)),
                }
                cells.push(Cell { game, fighter, rect });
                x += side;
            }
        }
        centre(&mut cells[row.0..], &mut labels[row.1..], x);
        Self { cells, labels, size: vec2(width, y + label + side) }
    }
    /// Its cells so many times as wide.
    pub fn widen(&mut self, by: f32) {
        for r in self.cells.iter_mut().map(|c| &mut c.rect).chain(self.labels.iter_mut().map(|l| &mut l.0)) {
            (r.min.x, r.max.x) = (r.min.x * by, r.max.x * by);
        }
        self.size.x *= by;
    }
    /// The cell of a fighter; of one behind his game's last cell, that.
    pub fn at(&self, game: usize, fighter: usize) -> usize {
        self.cells.iter().rposition(|c| c.game == game && c.fighter <= fighter).unwrap_or(0)
    }
    /// Along the rows from end to end, or to the nearest cell of the next row.
    pub fn step(&self, at: usize, x: isize, y: isize) -> usize {
        let at = (at as isize + x).rem_euclid(self.cells.len() as isize) as usize;
        if y == 0 {
            return at;
        }
        let from = self.cells[at].rect.center();
        // (past the last row comes the first)
        let down = |c: &Cell| ((c.rect.center().y - from.y) * y as f32).rem_euclid(self.size.y);
        let next = self.cells.iter().map(down).filter(|&d| d > 1.).fold(f32::MAX, f32::min);
        let off = |c: &Cell| (c.rect.center().x - from.x).abs();
        (0..self.cells.len()).filter(|&i| (down(&self.cells[i]) - next).abs() < 1.).min_by(|&a, &b| off(&self.cells[a]).total_cmp(&off(&self.cells[b]))).unwrap_or(at)
    }
}

#[test]
fn everybody_is_shown_by_game_and_can_be_reached() {
    let games: Vec<_> = (0..18).map(|g| (g, 0..8 + g * 7 % 31)).collect();
    let all: usize = games.iter().map(|g| g.1.len()).sum();
    for (area, fits) in [(vec2(1250., 380.), true), (vec2(1880., 600.), true), (vec2(380., 420.), false)] {
        let g = Grid::new(&games, area, 24.);
        assert_eq!(g.cells.len(), all);
        assert_eq!(g.size.y <= area.y, fits, "{area:?}");
        for (i, c) in g.cells.iter().enumerate() {
            assert!(c.rect.min.x > -0.1 && c.rect.max.x < area.x + 0.1 && c.rect.max.y <= g.size.y + 0.1);
            assert!(g.cells[..i].iter().all(|o| !o.rect.shrink(0.1).intersects(c.rect)));
            assert!(g.labels.iter().any(|(r, game)| *game == c.game && (r.max.y - c.rect.min.y).abs() < 0.1 && r.x_range().contains(c.rect.center().x)));
        }
        let rows = g.cells.iter().filter(|c| c.rect.min.y > g.cells[0].rect.min.y).count();
        assert!(rows > 0);
        for i in 0..all {
            assert_eq!(g.step(g.step(i, 1, 0), -1, 0), i);
            let (up, down) = (g.step(i, 0, -1), g.step(i, 0, 1));
            assert!(g.cells[up].rect.min.y != g.cells[i].rect.min.y && g.cells[down].rect.min.y != g.cells[i].rect.min.y);
        }
        // (down from the last row is the first one)
        assert_eq!(g.cells[g.step(all - 1, 0, 1)].rect.min.y, g.cells[0].rect.min.y);
    }
}
