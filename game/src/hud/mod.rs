//! The match's bars and texts: Tekken's, or Bloody Roar 3's where one of its fighters plays.
use crate::rules::{Match, Phase};
use egui::Color32;
use tekken_pak::art::{Art, Screen as View, Tex};
use tekken_pak::hud::{bar_step, draw_bar, name_plate, timer};
pub use tekken_pak::hud::{play_area, touch_controls, Hud, HudData, HudInfo};
use tekken_pak::rules::bout::Announcement;

pub mod beast;

pub struct Bars {
    pub hud: Hud,
    pub beast: Option<beast::Gauge>,
}

impl Bars {
    /// Step the active health bars once per match tick.
    pub fn step(&mut self, game: &Match) {
        self.hud.state.frame += 1;
        if game.phase == Phase::Ready && game.phase_frame <= 1 {
            self.hud.state.shown = [0; 4];
            self.hud.state.trail = [0; 4];
            self.hud.state.wins_at_start = game.wins;
        }
        if let Some(gauge) = &mut self.beast {
            gauge.step(game);
            return;
        }
        for i in 0..2 {
            let target = (game.views[i].health * self.hud.data.bar_w + 9999) / 10000;
            (self.hud.state.shown[i], self.hud.state.trail[i]) = bar_step(self.hud.state.shown[i], self.hud.state.trail[i], target);
        }
    }

    pub fn draw(&self, ctx: &egui::Context, art: &Art, game: &Match, info: &HudInfo, paused: bool) {
        let v = View::fit_wide(ctx.content_rect());
        let overlay = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("crossover_round")));
        if paused {
            art.text(&overlay, &v, 1, 0, 154., 220., "PAUSE", Color32::WHITE);
        } else if game.beast().is_some() {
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
        if game.beast().is_some() && matches!(game.phase, Phase::Result | Phase::Over) {
            if !paused {
                self.hud.result(d, &overlay, &v, art, game.winner, info);
            }
            return;
        }
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("crossover_hud"))).with_clip_rect(v.clip());
        if let Some(gauge) = &self.beast {
            gauge.draw(&painter, game, &info.names);
        } else {
            for i in 0..2 {
                draw_bar(d, &painter, &v, art, d.bar_xy[i], i, self.hud.state.shown[i], self.hud.state.trail[i]);
                name_plate(d, &painter, &v, art, info.models[i], info.costumes[i], d.name_x[i], d.name_y, i == 1);
                for k in 0..game.rounds {
                    let newest = k + 1 == game.wins[i] && self.hud.state.wins_at_start[i] != game.wins[i];
                    let won = k < game.wins[i] && (!newest || self.hud.state.frame & 0x10 != 0);
                    let t = Tex { page: d.bar_page, bpp: 4, u: d.gem_uv[0], v: d.gem_uv[1], clut: Some(d.gem_cluts[usize::from(!won)]) };
                    art.sprite(&painter, &v, &["exe"], &t, d.gem_size[0], d.gem_size[1], d.gem_x[i] + d.gem_step[i] * k as f32, d.gem_y, Color32::WHITE);
                }
            }
            timer(d, &painter, &v, art, game.clock);
        }
        // VF4 stages can place foreground geometry in front of the camera.
        if !game.vf4_walls && game.doa2_cage.is_none() {
            kumite_sdk::egui::behind(&painter);
        }
        if paused {
            return;
        }
        let painter = overlay;
        match game.phase {
            Phase::Ready if game.phase_frame < 30 => {
                if game.wins.iter().all(|&w| w + 1 >= game.rounds) {
                    d.final_round.draw(&painter, &v, art);
                } else {
                    let mut t = d.round.clone();
                    t.text = t.text.replace("%1x", &format!("{:x}", game.wins.iter().sum::<u32>() + 1));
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
                let t = if game.clock == 0 {
                    &d.time_up
                } else if game.announcement() == Announcement::Perfect {
                    &d.perfect
                } else if game.winner.is_none() {
                    &d.double_ko
                } else {
                    &d.ko
                };
                t.draw(&painter, &v, art);
            }
            Phase::Result | Phase::Over => self.hud.result(d, &painter, &v, art, game.winner, info),
            Phase::Intro | Phase::Fight | Phase::Replay => {}
        }
    }
}
