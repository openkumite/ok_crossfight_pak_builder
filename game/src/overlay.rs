//! Optional presentation pack. A match works with only its fighters and arena.
use super::*;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect};
pub(super) enum Overlay {
    Classic(Box<(hud::Bars, art::Art)>),
    Standard(Option<hud::beast::Gauge>),
}

impl Overlay {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Classic(c) if c.0.beast.is_some() => "br3",
            Self::Standard(Some(_)) => "br3",
            Self::Classic(_) => "tekken3",
            Self::Standard(_) => "openkumite",
        }
    }
    pub fn load(ctx: &egui::Context, root: &Path, args: &[String], names: &[String], beast: bool) -> Result<(Self, Option<tekken::sound::SoundData>)> {
        // A missing or incomplete optional presentation pack must not prevent
        // a match between fighters from other games.
        let bars = hud::beast::Gauge::load(ctx, &root.join("packs/br3"));
        let gauge = if beast { Some(bars?) } else { bars.ok() };
        let classic = |media: &Path| -> Result<_> {
            let announcer = tekken::sound::SoundData::load(&ok_pak_assets::Assets { root: media.to_owned() }).context("Tekken 3 announcer audio missing from HUD assets")?;
            let art = art::Art::load(ctx, media);
            let data = hud::HudData::load(&art.screens, &serde_json::Value::Null);
            ensure!(data.bar_w() > 0 && !art.fonts.is_empty(), "--hud-assets must contain Tekken 3 HUD and fonts");
            Ok((art, data, announcer))
        };
        // Tag may contain just Tekken 3 screen art. Keep each candidate's
        // audio and art together, and let a complete standalone pack win.
        let media = if let Some(p) = arg(args, "--hud-assets") {
            Some(classic(Path::new(&p))?)
        } else {
            [root.join("packs/ttt/assets/t3"), root.join("packs/t3/assets"), root.join("t3"), root.to_owned()]
                .into_iter()
                .filter(|p| kumite_fs::exists(&p.join("gamedata/screens.json")))
                .find_map(|p| classic(&p).ok())
        };
        let Some((art, mut data, announcer)) = media else { return Ok((Self::Standard(gauge), None)) };
        for (seat, name) in names.iter().enumerate() {
            data.extra_names.insert(hud::plate(seat), name.clone());
        }
        let mut hud = hud::Hud::new(data);
        hud.reset(&hud::HudInfo { humans: [true, true], ..Default::default() });
        let hud = hud::Bars { wins_at_start: Default::default(), hud, beast: gauge };
        Ok((Self::Classic(Box::new((hud, art))), Some(announcer)))
    }
    pub fn step(&mut self, g: &hud::Board) {
        match self {
            Self::Classic(c) => c.0.step(g),
            Self::Standard(Some(gauge)) => gauge.step(g),
            Self::Standard(None) => {}
        }
    }
    pub fn draw(&self, ctx: &egui::Context, board: &hud::Board, paused: bool) {
        let g = board.game;
        if matches!(board.phase(), CrossPhase::Fight | CrossPhase::Ready | CrossPhase::Ko) {
            let area = hud::play_area(ctx);
            let scale = (area.width() / 640.).min(area.height() / 360.);
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("psx_gauge")));
            for seat in 0..board.count() {
                let Fighter::Psx(b) = board.fighter(seat) else { continue };
                let i = seat % 2;
                let sign = if i == 0 { 1. } else { -1. };
                let y = if hud::touch_controls() {
                    // (under all the rows of life bars)
                    area.top() + (91. + 44. * (board.count().div_ceil(2) - 1) as f32 + 24. * (seat / 2) as f32) * scale
                } else {
                    area.bottom() - (32. + hud::beast::GAUGE_ROW * board.gauges_under(seat) as f32) * scale
                };
                let edge = pos2(if i == 0 { area.left() } else { area.right() } + sign * 32. * scale, y);
                let rect = |part: f32| Rect::from_two_pos(edge, edge + vec2(sign * 146. * part, 8.) * scale);
                p.rect_filled(rect(1.).expand(scale), 1., Color32::from_black_alpha(210));
                let charge = (f32::from(b.gauge()) / 15360.).clamp(0., 1.);
                let color = if b.form() == 1 {
                    Color32::from_rgb(252, 147, 46)
                } else if charge >= 0.5 {
                    Color32::from_rgb(255, 214, 41)
                } else {
                    Color32::from_rgb(32, 188, 226)
                };
                p.rect_filled(rect(charge), 1., color);
                let mark = edge + vec2(sign * 73., 0.) * scale;
                p.line_segment([mark, mark + vec2(0., 8.) * scale], (scale, Color32::BLACK));
                p.text(edge - vec2(0., 2.) * scale, if i == 0 { Align2::LEFT_BOTTOM } else { Align2::RIGHT_BOTTOM }, "BEAST", FontId::proportional(11. * scale), Color32::WHITE);
            }
        }
        let gauge = match self {
            Self::Classic(c) => return c.0.draw(ctx, &c.1, board, paused),
            Self::Standard(gauge) => gauge,
        };
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("cross_hud")));
        let area = hud::play_area(ctx);
        let scale = (area.width() / 640.).min(area.height() / 360.);
        let mid = area.center().x;
        let y = area.top() + 20. * scale;
        let white = Color32::WHITE;
        let label = |at, align, text: &str, size: f32| {
            let font = FontId::proportional(size * scale);
            p.text(at + vec2(scale, scale), align, text, font.clone(), Color32::BLACK);
            p.text(at, align, text, font, white);
        };
        let phase = board.phase();
        if !matches!(phase, CrossPhase::Intro | CrossPhase::Result | CrossPhase::Over | CrossPhase::Replay) {
            if let Some(gauge) = gauge {
                gauge.draw(&p, board);
            } else {
                for (seat, name) in board.names.iter().enumerate() {
                    let i = seat % 2;
                    let sign = if i == 0 { -1. } else { 1. };
                    let edge = pos2(mid + sign * 30. * scale, y + 38. * scale * (seat / 2) as f32);
                    let width = (area.width() * 0.5 - 56. * scale).max(0.);
                    let rect = |t: f32| Rect::from_two_pos(edge, edge + vec2(width * t * sign, 13. * scale));
                    p.rect_filled(rect(1.), 2., Color32::from_black_alpha(210));
                    let hp = board.health(seat) as f32 / 10000.;
                    p.rect_filled(rect(hp).shrink(scale), 1., if hp < 0.25 { Color32::from_rgb(255, 80, 62) } else { Color32::from_rgb(39, 215, 173) });
                    label(edge + vec2(sign * width, 16. * scale), if i == 0 { Align2::LEFT_TOP } else { Align2::RIGHT_TOP }, name, 13.);
                    let Some(wins) = board.wins(seat) else { continue };
                    for w in 0..g.rounds {
                        let pos = edge + vec2(sign * (5. + 11. * w as f32), 22.) * scale;
                        p.circle_filled(pos, 3.8 * scale, if w < wins { Color32::GOLD } else { Color32::from_black_alpha(170) });
                    }
                }
                if g.training.is_none() {
                    label(pos2(mid, y + 6. * scale), Align2::CENTER_CENTER, &g.clock.div_ceil(60).to_string(), 24.);
                }
            }
        }
        let call = if paused {
            "PAUSE".into()
        } else {
            match phase {
                CrossPhase::Ready => "READY".into(),
                CrossPhase::Fight if g.phase_frame < 25 => "FIGHT".into(),
                CrossPhase::Ko if g.clock == 0 => "TIME UP".into(),
                CrossPhase::Ko if g.ring_out.is_some() => "RING OUT".into(),
                CrossPhase::Ko => "K.O.".into(),
                CrossPhase::Replay => "REPLAY".into(),
                CrossPhase::Result | CrossPhase::Over => board.winner().map_or_else(|| "DRAW".into(), |name| format!("{name} WINS")),
                _ => String::new(),
            }
        };
        if !call.is_empty() {
            label(area.center() - vec2(0., 75. * scale), Align2::CENTER_CENTER, &call, 25.);
        }
    }
}

#[cfg(test)]
#[test]
fn incomplete_tag_hud_is_optional_unless_requested() -> Result<()> {
    use std::fs;
    let root = std::env::temp_dir().join(format!("ok_cross_hud_{}", std::process::id()));
    let tag = root.join("packs/ttt/assets");
    let nested = tag.join("t3");
    fs::create_dir_all(nested.join("gamedata"))?;
    fs::write(nested.join("gamedata/screens.json"), b"{}")?;
    fs::create_dir_all(tag.join("gamedata"))?;
    fs::write(tag.join("gamedata/sound.json"), br#"{"dialect":"ttt"}"#)?;
    let ctx = egui::Context::default();
    let names = ["Yoshimitsu".into(), "Kasumi".into()];
    let (hud, audio) = Overlay::load(&ctx, &root, &[], &names, false)?;
    assert!(matches!(hud, Overlay::Standard(None)) && audio.is_none());
    let args = ["--hud-assets".into(), nested.to_string_lossy().into_owned()];
    let err = Overlay::load(&ctx, &root, &args, &names, false).err().context("explicit incomplete HUD path must fail")?;
    assert!(format!("{err:#}").contains("sound.json"));
    fs::write(nested.join("gamedata/sound.json"), b"invalid")?;
    assert!(matches!(Overlay::load(&ctx, &root, &[], &names, false)?, (Overlay::Standard(None), None)));
    fs::remove_dir_all(root)?;
    Ok(())
}
