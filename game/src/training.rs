//! The figures of the last blows in training.
use super::*;
use egui::{pos2, vec2, Align2, Color32, FontId};

pub(super) fn draw(ctx: &egui::Context, g: &Match) {
    let Some(t) = &g.training else { return };
    let area = hud::play_area(ctx);
    let s = (area.width() / 640.).min(area.height() / 360.);
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("training")));
    let label = |at, align, text: &str, size: f32, colour| {
        let font = FontId::proportional(size * s);
        p.text(at + vec2(s, s), align, text, font.clone(), Color32::BLACK);
        p.text(at, align, text, font, colour);
    };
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
