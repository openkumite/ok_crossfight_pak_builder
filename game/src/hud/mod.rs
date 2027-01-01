//! The match's bars and texts: Tekken's, or Bloody Roar 3's where one of its fighters plays.
use crate::rules::party::{Party, Rules, MAX};
use crate::rules::{Fighter, Match, Phase};
use egui::Color32;
use tekken_pak::art::{Art, Screen as View, Tex};
use tekken_pak::hud::{bar_step, draw_bar, name_plate, timer};
pub use tekken_pak::hud::{play_area, touch_controls, Hud, HudData, HudInfo};
use tekken_pak::rules::bout::Announcement;

pub mod beast;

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
            Phase::Ko if self.party.is_some() && self.game.phase_frame >= 60 => Phase::Result,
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
    fn announcement(&self) -> Announcement {
        match self.party {
            None => self.game.announcement(),
            _ if self.game.clock == 0 => Announcement::TimeUp,
            Some(p) if p.winner.is_none() => Announcement::DoubleKo,
            Some(_) => Announcement::Ko,
        }
    }
    /// How many Beast gauges lie under seat `i`'s own in its corner.
    pub fn gauges_under(&self, i: usize) -> usize {
        (i + 2..self.count()).step_by(2).filter(|&k| matches!(self.fighter(k), Fighter::Psx(_) | Fighter::BloodyRoar(_))).count()
    }
}

/// The model a seat's name is under in the bars' data.
pub fn plate(seat: usize) -> usize {
    usize::MAX - seat
}

/// From a side's bar to its partner's, in the Tekken bars' units.
const ROW: f32 = 48.;

pub struct Bars {
    pub wins_at_start: [u32; MAX],
    pub hud: Hud,
    pub beast: Option<beast::Gauge>,
}

impl Bars {
    /// Step the active health bars once per match tick.
    pub fn step(&mut self, board: &Board) {
        let game = board.game;
        self.hud.state.frame += 1;
        if game.phase == Phase::Ready && game.phase_frame <= 1 {
            self.hud.state.shown = [0; 4];
            self.hud.state.trail = [0; 4];
            self.wins_at_start = std::array::from_fn(|i| (i < board.count()).then(|| board.wins(i)).flatten().unwrap_or(0));
        }
        if let Some(gauge) = &mut self.beast {
            gauge.step(board);
            return;
        }
        for i in 0..board.count() {
            let target = (board.health(i) * self.hud.data.bar_w + 9999) / 10000;
            (self.hud.state.shown[i], self.hud.state.trail[i]) = bar_step(self.hud.state.shown[i], self.hud.state.trail[i], target);
        }
    }

    pub fn draw(&self, ctx: &egui::Context, art: &Art, board: &Board, paused: bool) {
        let v = View::fit_wide(ctx.content_rect());
        let (game, phase) = (board.game, board.phase());
        let result = |painter: &egui::Painter| {
            // (this font has a question mark for brackets and quotes)
            let name = board.winner().map(|n| n.split(" (").next().unwrap_or(&n).replace('"', ""));
            let info = HudInfo { names: [name.clone().unwrap_or_default(), String::new()], humans: [true; 2], ..HudInfo::default() };
            self.hud.result(&self.hud.data, painter, &v, art, name.map(|_| 0), &info);
        };
        let overlay = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("crossover_round")));
        if !paused && game.beast().is_some() {
            // BR3 screen fade 0x12c6c8, kind 1. The opening, replay and
            // next-round cuts use 30, 10 and 15 ticks respectively.
            let length = match game.phase {
                Phase::Intro if game.intro_focus() == Some(0) => 30,
                Phase::Replay => 10,
                Phase::Ready if game.wins != [0, 0] => 15,
                _ => 0,
            };
            if game.phase_frame < length {
                let alpha = 255 * (length - game.phase_frame) / length;
                overlay.rect_filled(ctx.content_rect(), 0., Color32::from_black_alpha(alpha as u8));
            }
        }
        if game.phase == Phase::Intro {
            return;
        }
        let d = &self.hud.data;
        // A replay shows earlier poses. Do not cover them with the final
        // health, timer and gauges or draw the replay call across the bars.
        if game.phase == Phase::Replay {
            if !paused {
                d.replay.draw(&overlay, &v, art);
            }
            return;
        }
        // (the winner is shown from so near that the head would be under the clock)
        if matches!(phase, Phase::Result | Phase::Over) {
            if !paused {
                result(&overlay);
            }
            return;
        }
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("crossover_hud"))).with_clip_rect(v.clip());
        if let Some(gauge) = &self.beast {
            gauge.draw(&painter, board);
        } else {
            for seat in 0..board.count() {
                let (i, down) = (seat % 2, ROW * (seat / 2) as f32);
                let [x, y] = d.bar_xy[i];
                draw_bar(d, &painter, &v, art, [x, y + down], i, self.hud.state.shown[seat], self.hud.state.trail[seat]);
                name_plate(d, &painter, &v, art, plate(seat), 0, d.name_x[i], d.name_y + down, i == 1);
                let Some(wins) = board.wins(seat) else { continue };
                for k in 0..game.rounds {
                    let newest = k + 1 == wins && self.wins_at_start[seat] != wins;
                    let won = k < wins && (!newest || self.hud.state.frame & 0x10 != 0);
                    let t = Tex { page: d.bar_page, bpp: 4, u: d.gem_uv[0], v: d.gem_uv[1], clut: Some(d.gem_cluts[usize::from(!won)]) };
                    art.sprite(&painter, &v, &["exe"], &t, d.gem_size[0], d.gem_size[1], d.gem_x[i] + d.gem_step[i] * k as f32, d.gem_y + down, Color32::WHITE);
                }
            }
            if game.training.is_none() {
                timer(d, &painter, &v, art, game.clock);
            }
        }
        // VF4 stages can place foreground geometry in front of the camera.
        if !game.vf4_walls && game.floors.is_none() {
            kumite_sdk::egui::behind(&painter);
        }
        if paused {
            return;
        }
        let painter = overlay;
        let won: Vec<u32> = (0..board.count()).filter_map(|i| board.wins(i)).collect();
        match phase {
            Phase::Ready if game.phase_frame < 30 => {
                if won.iter().all(|&w| w + 1 >= game.rounds) {
                    d.final_round.draw(&painter, &v, art);
                } else {
                    let mut t = d.round.clone();
                    t.text = t.text.replace("%1x", &format!("{:x}", won.iter().sum::<u32>() + 1));
                    t.draw(&painter, &v, art);
                }
            }
            Phase::Ready => d.ready.draw(&painter, &v, art),
            Phase::Ko if game.ring_out.is_some() => {
                let mut text = d.ko.clone();
                text.text = "RING OUT".into();
                text.x = (tekken_pak::art::SCREEN_W - art.text_w(text.font, &text.text)) * 0.5;
                text.draw(&painter, &v, art);
            }
            Phase::Ko => {
                let t = match board.announcement() {
                    Announcement::TimeUp => &d.time_up,
                    Announcement::Perfect => &d.perfect,
                    Announcement::DoubleKo => &d.double_ko,
                    _ => &d.ko,
                };
                t.draw(&painter, &v, art);
            }
            Phase::Intro | Phase::Fight | Phase::Replay | Phase::Result | Phase::Over => {}
        }
    }
}
