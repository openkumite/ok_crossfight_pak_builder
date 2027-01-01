//! The match's bars, in Cross-fight's own style, cut by the slant of its lettering (`calls`). A bar's colour tells how
//! much is left, the same for everyone; who it is, its side and its name tell.
use crate::calls::{line, slab, word, INK};
use crate::picker::{color, paint::LIGHT};
use crate::rules::br3::{FULL, READY};
use crate::rules::party::{Party, Rules, MAX};
use crate::rules::{Fighter, Match, Phase};
use egui::{pos2, Color32, Painter};
pub use tekken_pak::hud::{play_area, touch_controls};
use tekken_pak::rules::bout::Announcement;

/// Everyone the bars are for. A duel is one row of two; a third and a fourth fighter have the same bars a row below, on
/// their sides.
pub struct Board<'a> {
    pub game: &'a Match,
    pub party: Option<&'a Party>,
    pub names: Vec<&'a str>,
}

impl Board<'_> {
    pub fn count(&self) -> usize {
        self.names.len()
    }
    pub fn health(&self, i: usize) -> i32 {
        if let Some(t) = &self.game.training {
            return t.combos[i].bar();
        }
        self.party.map_or_else(|| self.game.views[i].health.clamp(0, 10000), |p| p.health(self.game, i))
    }
    pub fn fighter(&self, i: usize) -> &Fighter {
        self.party.map_or_else(|| &self.game.fighters[i], |p| p.fighter(self.game, i))
    }
    /// The rounds seat `i` has won; a team's are with its first fighter.
    pub fn wins(&self, i: usize) -> Option<u32> {
        match self.party {
            None => Some(self.game.wins[i]),
            Some(p) => (p.rules == Rules::Free || i < 2).then(|| p.wins[p.rules.side(i)]),
        }
    }
    /// The phase as a duel shows it: after a group's knockout comes the winner's name.
    pub fn phase(&self) -> Phase {
        match self.game.phase {
            Phase::Ko if self.party.is_some() && self.game.phase_frame >= GROUP_KO => Phase::Result,
            phase => phase,
        }
    }
    pub fn winner(&self) -> Option<String> {
        match self.party {
            None => self.game.winner.map(|i| self.names[i].to_owned()),
            Some(p) if p.rules == Rules::Teams => p.winner.map(|side| format!("{}P TEAM", side + 1)),
            Some(p) => p.winner.map(|i| self.names[i].to_owned()),
        }
    }
    pub fn announcement(&self) -> Announcement {
        match self.party {
            None => self.game.announcement(),
            _ if self.game.clock == 0 => Announcement::TimeUp,
            Some(p) if p.winner.is_none() => Announcement::DoubleKo,
            Some(_) => Announcement::Ko,
        }
    }
    /// The number of the round that begins; none: it is the last.
    pub fn round(&self) -> Option<u32> {
        let won = || (0..self.count()).filter_map(|i| self.wins(i));
        won().any(|w| w + 1 < self.game.rounds).then(|| won().sum::<u32>() + 1)
    }
    /// How many Beast gauges lie under seat `i`'s own in its corner.
    pub fn gauges_under(&self, i: usize) -> usize {
        (i + 2..self.count()).step_by(2).filter(|&k| matches!(self.fighter(k), Fighter::Psx(_) | Fighter::BloodyRoar(_))).count()
    }
}

/// How long a group's knockout is called before its winner is.
pub const GROUP_KO: u32 = 60;

#[derive(Clone, Copy, Default)]
struct Life {
    current: i32,
    trail: f32,
    hold: u8,
}

impl Life {
    /// A combo holds the strip at the first hit's life for 60 ticks after the last hit; then it closes by 1/16 a tick.
    fn step(&mut self, hp: i32, reset: bool) {
        let hp = hp.clamp(0, 10000);
        if reset || hp > self.current {
            self.trail = hp as f32;
            self.hold = 0;
        } else if hp < self.current {
            if self.hold == 0 {
                self.trail = self.current as f32;
            }
            self.hold = 60;
        }
        self.current = hp;
        if self.hold > 0 {
            self.hold -= 1;
        } else {
            self.trail += (hp as f32 - self.trail) / 16.;
        }
    }
}

/// From a side's bar to its partner's, and from a Beast gauge to the one above it.
const ROW: f32 = 32.;
const GAUGE_ROW: f32 = 30.;
/// The bars' top, their height, and how far they are from the middle of the screen and from its sides.
const TOP: f32 = 17.;
const HIGH: f32 = 12.;
const MIDDLE: f32 = 36.;
const SIDE: f32 = 18.;
/// Under this much health a bar is red; the timer is in its last seconds.
const LOW: i32 = 2500;
const LAST: u32 = 10;
const GOOD: [Color32; 2] = [Color32::from_rgb(255, 222, 110), Color32::from_rgb(244, 166, 42)];
const DANGER: [Color32; 2] = [Color32::from_rgb(255, 112, 92), Color32::from_rgb(222, 38, 42)];
/// What the last blows took.
const LOST: [Color32; 2] = [Color32::WHITE, Color32::from_rgb(214, 216, 226)];
const EMPTY: [Color32; 2] = [Color32::from_rgb(58, 61, 78), Color32::from_rgb(30, 32, 44)];

#[derive(Default)]
pub struct Bars {
    life: [Life; MAX],
}

impl Bars {
    /// Once per match tick.
    pub fn step(&mut self, board: &Board) {
        for (i, life) in self.life.iter_mut().enumerate().take(board.count()) {
            life.step(board.health(i), board.game.phase == Phase::Ready);
        }
    }

    pub fn draw(&self, ctx: &egui::Context, board: &Board, paused: bool) {
        let (game, phase) = (board.game, board.phase());
        if !paused {
            fade(ctx, game);
            crate::calls::draw(ctx, board);
        }
        // A replay shows earlier poses: not under the final health, timer and gauges. The winner is shown from so near that
        // the head would be under the clock.
        if !matches!(phase, Phase::Ready | Phase::Fight | Phase::Ko) {
            return;
        }
        let area = play_area(ctx);
        let unit = (area.width() / 640.).min(area.height() / 360.);
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("crossfight_bars"))).with_clip_rect(ctx.content_rect());
        let wide = area.width() / unit / 2. - MIDDLE - SIDE;
        // A shade behind it all, for the bright arenas.
        let rows = board.count().div_ceil(2) as f32;
        let mut shade = egui::Mesh::default();
        for (y, alpha) in [(area.top(), 150), (area.top() + (TOP + ROW * rows + 14.) * unit, 0)] {
            [0., ctx.content_rect().right()].into_iter().for_each(|x| shade.colored_vertex(pos2(x, y), Color32::from_black_alpha(alpha)));
        }
        shade.add_triangle(0, 1, 2);
        shade.add_triangle(1, 2, 3);
        p.add(shade);
        // (they fill up as the round is called)
        let filled = if phase == Phase::Ready { ((game.phase_frame + 1) as f32 / 30.).min(1.) } else { 1. };
        let pulse = 0.35 * (0.5 + 0.5 * (game.phase_frame as f32 * 0.2).sin());
        let danger = DANGER.map(|c| c.lerp_to_gamma(Color32::WHITE, pulse));
        for (seat, name) in board.names.iter().enumerate() {
            let sign = if seat % 2 == 0 { -1. } else { 1. };
            let top = TOP + ROW * (seat / 2) as f32;
            let at = |x: f32, y: f32| pos2(area.center().x + sign * x * unit, area.top() + (top + y) * unit);
            let part = |from: f32, to: f32, y: [f32; 2], [light, dark]: [Color32; 2]| slab(&p, at(from, y[0]), at(to, y[1]), light, dark);
            part(MIDDLE - 2., MIDDLE + wide + 2., [-2., HIGH + 2.], [INK; 2]);
            part(MIDDLE, MIDDLE + wide, [0., HIGH], EMPTY);
            let life = &self.life[seat];
            let reach = |hp: f32| MIDDLE + wide * hp / 10000. * filled;
            if life.trail > life.current as f32 {
                part(MIDDLE, reach(life.trail), [0., HIGH], LOST);
            }
            if life.current > 0 {
                part(MIDDLE, reach(life.current as f32), [0., HIGH], if life.current <= LOW { danger } else { GOOD });
            }
            // (who is whose and who is where is harder to see among four: there a name has its player's colour beside it)
            let mut edge = MIDDLE + wide;
            if let Some(party) = board.party {
                let [light, dark] = [color(if party.rules == Rules::Free { seat } else { seat % 2 }); 2];
                part(edge - 5., edge, [HIGH + 4.5, HIGH + 13.5], [light, dark]);
                edge -= 9.;
            }
            line(&p, at(edge, HIGH + 9.), -sign, [9. * unit, 190. * unit], name, LIGHT);
            let Some(wins) = board.wins(seat) else { continue };
            for mark in 0..game.rounds {
                let x = MIDDLE + 2. + 13. * mark as f32;
                part(x - 1.3, x + 11.3, [HIGH + 4.2, HIGH + 13.8], [INK; 2]);
                part(x, x + 10., [HIGH + 5.5, HIGH + 12.5], if mark < wins { GOOD } else { EMPTY });
            }
        }
        (0..board.count()).for_each(|seat| Self::beast(&p, board, seat, unit));
        if game.training.is_none() {
            let seconds = game.clock.div_ceil(60).min(99);
            let tint = if seconds <= LAST { danger[0] } else { LIGHT };
            word(&p, pos2(area.center().x, area.top() + (TOP + 10.) * unit), 24. * unit, 60. * unit, &format!("{seconds:02}"), 1., [tint; 2]);
        }
        // VF4 stages can place foreground geometry in front of the camera.
        if !game.vf4_walls && game.floors.is_none() {
            kumite_sdk::egui::behind(&p);
        }
    }

    /// What a Bloody Roar fighter has gathered to change, in the lower corner on his side.
    fn beast(p: &Painter, board: &Board, seat: usize, unit: f32) {
        let (charge, ready, beast) = match board.fighter(seat) {
            Fighter::Psx(b) => (f32::from(b.gauge()) / 15360., b.gauge() >= 7680, b.form() == 1),
            // (after a Hyper burst nothing is left to gather)
            Fighter::BloodyRoar(f) if f.spent() || (f.hyper() && f.gauge_beast()) => return,
            Fighter::BloodyRoar(f) => (f.energy().max(0) as f32 / FULL as f32, f.energy() >= READY, f.gauge_beast()),
            _ => return,
        };
        let area = play_area(p.ctx());
        let sign = if seat.is_multiple_of(2) { 1. } else { -1. };
        let y = if touch_controls() {
            // (under all the rows of life bars)
            area.top() + (62. + ROW * (board.count().div_ceil(2) - 1) as f32 + 22. * (seat / 2) as f32) * unit
        } else {
            area.bottom() - (32. + GAUGE_ROW * board.gauges_under(seat) as f32) * unit
        };
        let edge = if sign > 0. { area.left() } else { area.right() };
        let at = |x: f32, y2: f32| pos2(edge + sign * (SIDE + x) * unit, y + y2 * unit);
        let part = |from: f32, to: f32, y: [f32; 2], [light, dark]: [Color32; 2]| slab(p, at(from, y[0]), at(to, y[1]), light, dark);
        // (none of health's colours)
        let (text, tint) = match (beast, ready) {
            (true, _) => ("BEAST", Color32::from_rgb(190, 120, 255)),
            (_, true) => ("BEAST READY", Color32::from_rgb(64, 224, 255)),
            _ => ("BEAST", Color32::from_rgb(64, 120, 190)),
        };
        part(-1.6, 131.6, [-1.6, 7.6], [INK; 2]);
        part(0., 130., [0., 6.], EMPTY);
        part(0., 130. * charge.clamp(0., 1.), [0., 6.], [tint.lerp_to_gamma(Color32::WHITE, 0.4), tint]);
        part(64.4, 65.6, [0., 6.], [INK; 2]);
        line(p, at(0., -7.), sign, [8. * unit, 130. * unit], text, if ready || beast { tint.lerp_to_gamma(Color32::WHITE, 0.4) } else { LIGHT });
    }
}

/// Bloody Roar 3's fades from black: the opening's, the replay's and the next round's.
fn fade(ctx: &egui::Context, game: &Match) {
    let length = match game.phase {
        _ if game.beast().is_none() => 0,
        Phase::Intro if game.intro_focus() == Some(0) => 30,
        Phase::Replay => 10,
        Phase::Ready if game.wins != [0, 0] => 15,
        _ => 0,
    };
    if game.phase_frame < length {
        let alpha = 255 * (length - game.phase_frame) / length;
        ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("crossover_round"))).rect_filled(ctx.content_rect(), 0., Color32::from_black_alpha(alpha as u8));
    }
}

#[cfg(test)]
mod tests {
    use super::Life;

    #[test]
    fn combo_holds_the_first_life_then_drains() {
        let mut bar = Life::default();
        bar.step(10000, true);
        bar.step(8000, false);
        for _ in 0..60 {
            bar.step(6000, false);
        }
        assert_eq!((bar.current, bar.trail), (6000, 10000.));
        bar.step(6000, false);
        assert_eq!(bar.trail, 9750.);
        bar.step(5500, false);
        assert_eq!(bar.trail, 6000.);
    }

    #[test]
    fn recovery_and_new_round_clear_the_previous_trail() {
        let mut bar = Life::default();
        bar.step(10000, false);
        bar.step(0, false);
        bar.step(2000, false);
        assert_eq!((bar.trail, bar.hold), (2000., 0));
        bar.step(1000, true);
        assert_eq!((bar.trail, bar.hold), (1000., 0));
    }
}
