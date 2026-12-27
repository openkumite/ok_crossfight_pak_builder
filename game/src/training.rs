//! Training's menu, under START, and the figures of the last blows.
use super::*;
use crate::rules::training::Dummy;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect};
use kumite_settings::Key;

const ROWS: [&str; 5] = ["CONTINUE", "DUMMY", "HITBOXES", "BACK TO THE START", "CHOOSE FIGHTERS"];

impl Runtime {
    /// A press in the menu. True: back to the choice of fighters.
    pub(super) fn training_key(&mut self, key: Key) -> bool {
        let row = &mut self.training_row;
        let side = match key {
            Key::Up => {
                *row = (*row + ROWS.len() - 1) % ROWS.len();
                return false;
            }
            Key::Down => {
                *row = (*row + 1) % ROWS.len();
                return false;
            }
            Key::Left => -1,
            Key::Right => 1,
            Key::Button(_) => 0,
            Key::Start | Key::Back => return false,
        };
        match (*row, side) {
            (1, _) => {
                if let Some(t) = &mut self.game.training {
                    t.dummy.turn(if side < 0 { -1 } else { 1 });
                    self.ai[1] = t.dummy == Dummy::Cpu;
                }
            }
            (0, 0) => self.pause(false),
            (2, _) => self.hitboxes.on ^= true,
            (3, 0) => {
                self.game.training_reset();
                self.pause(false);
            }
            (4, 0) => return true,
            _ => {}
        }
        false
    }
}

pub(super) fn draw(ctx: &egui::Context, g: &Match, paused: bool, row: usize, hitboxes: bool) {
    let Some(t) = &g.training else { return };
    let area = hud::play_area(ctx);
    let s = (area.width() / 640.).min(area.height() / 360.);
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("training")));
    let label = |at, align, text: &str, size: f32, colour| {
        let font = FontId::proportional(size * s);
        p.text(at + vec2(s, s), align, text, font.clone(), Color32::BLACK);
        p.text(at, align, text, font, colour);
    };
    if paused {
        let panel = Rect::from_center_size(area.center(), vec2(300., 40. + 30. * ROWS.len() as f32) * s);
        p.rect_filled(panel, 4. * s, Color32::from_black_alpha(225));
        label(panel.center_top() + vec2(0., 8. * s), Align2::CENTER_TOP, "TRAINING", 17., Color32::WHITE);
        for (i, name) in ROWS.iter().enumerate() {
            let y = panel.top() + (50. + 30. * i as f32) * s;
            let colour = if i == row { Color32::from_rgb(242, 193, 78) } else { Color32::LIGHT_GRAY };
            label(pos2(panel.left() + 20. * s, y), Align2::LEFT_CENTER, name, 15., colour);
            let value = match i {
                1 => t.dummy.name(),
                2 => ["OFF", "ON"][usize::from(hitboxes)],
                _ => continue,
            };
            label(pos2(panel.right() - 20. * s, y), Align2::RIGHT_CENTER, &format!("<  {value}  >"), 15., colour);
        }
        return;
    }
    // each player's blows on his own side: what the other took
    for k in 0..2 {
        let c = t.combos[1 - k];
        if c.hits == 0 {
            continue;
        }
        let (x, align) = if k == 0 { (area.left() + 20. * s, Align2::LEFT_CENTER) } else { (area.right() - 20. * s, Align2::RIGHT_CENTER) };
        for (i, (text, size)) in
            [(format!("{} HIT{}", c.hits, if c.hits == 1 { "" } else { "S" }), 20.), (format!("DAMAGE {:.1}%", c.damage as f32 / 100.), 14.), (format!("LAST BLOW {:.1}%", c.last as f32 / 100.), 11.)]
                .iter()
                .enumerate()
        {
            label(pos2(x, area.top() + (105. + 20. * i as f32) * s), align, text, *size, Color32::WHITE);
        }
    }
}
