//! The menu over a match that waits: under Escape and START.
use super::*;
use crate::rules::training::Dummy;
use crate::Runtime;
use kumite_settings::Key;

/// The page slides in for so long (seconds).
const OPENS: f32 = 0.16;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Entry {
    Resume,
    Restart,
    Dummy,
    Hitboxes,
    Music,
    Sound,
    Fighters,
    Home,
}
/// What the shell has to do for a press.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Go {
    Fighters,
    Home,
    /// Music or sound was turned on or off.
    Heard,
}
pub(crate) struct Pause {
    entries: Vec<Entry>,
    row: usize,
    since: Instant,
    /// The rows of the last picture.
    list: Rect,
    /// There is a main menu to go back to.
    menu: bool,
}

impl Pause {
    fn new(training: bool, online: bool, menu: bool) -> Self {
        use Entry::*;
        let all = [Resume, Restart, Dummy, Hitboxes, Music, Sound, Fighters, Home];
        let entries = all.into_iter().filter(|e| match e {
            Restart => !online,
            Dummy | Hitboxes => training,
            Fighters => menu,
            _ => true,
        });
        Self { entries: entries.collect(), row: 0, since: Instant::now(), list: Rect::NOTHING, menu }
    }
    /// `dummy`: what training's opponent does.
    pub(crate) fn draw(&mut self, ctx: &egui::Context, names: &[String], dummy: Option<&str>, hitboxes: bool, quiet: [bool; 2]) {
        let r = ctx.content_rect();
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("cross_pause")));
        let open = (self.since.elapsed().as_secs_f32() / OPENS).min(1.);
        let open = 1. - (1. - open).powi(3);
        let upright = r.height() > r.width() * 1.08;
        let unit = (r.width() / 1280.).min(r.height() / 720.).max(if upright { r.width() / 720. } else { 0. });
        p.rect_filled(r, 0., Color32::from_black_alpha((120. * open) as u8));
        let wide = if upright { r.width() * 0.96 } else { (470. * unit).min(r.width() * 0.6) };
        let left = r.left() - wide * 0.25 * (1. - open);
        let lean = r.height() * 0.07;
        let slab = |from: f32, to: f32, tint: Color32| {
            let points = vec![pos2(from + lean, r.top()), pos2(to + lean, r.top()), pos2(to - lean, r.bottom()), pos2(from - lean, r.bottom())];
            p.add(egui::Shape::convex_polygon(points, tint, Stroke::NONE));
        };
        slab(left - 2. * lean - wide, left + wide, paint::INK.gamma_multiply(0.93 * open));
        slab(left + wide, left + wide + 4. * unit, GOLD.gamma_multiply(open));
        let x = left + 44. * unit;
        let fit = |s: &str, font: FontId, tint: Color32, width: f32| {
            let galley = p.layout_no_wrap(s.to_owned(), font.clone(), tint);
            let by = (width / galley.size().x.max(1.)).min(1.);
            if by < 1. {
                p.layout_no_wrap(s.to_owned(), FontId::new((font.size * by).max(1.), font.family), tint)
            } else {
                galley
            }
        };
        let width = wide - lean - 72. * unit;
        let step = (52. * unit).min(r.height() * 0.62 / self.entries.len() as f32);
        let high = step * self.entries.len() as f32;
        let top = r.center().y - high * 0.5 + 34. * unit;
        let online = !self.entries.contains(&Entry::Restart);
        let head = fit(if online { "MATCH MENU" } else { "PAUSED" }, display(74. * unit), paint::LIGHT, width);
        p.galley(pos2(x, top - 34. * unit - head.size().y), head.clone(), paint::LIGHT);
        let who = if online { "The match goes on while this is open".to_owned() } else { names.join("  /  ") };
        let who = fit(&who, text(26. * unit), GOLD, width);
        p.galley(pos2(x, top - 18. * unit - who.size().y * 0.5), who, GOLD);
        self.list = Rect::from_min_size(pos2(x - 16. * unit, top + 6. * unit), vec2(width + 16. * unit, high));
        for (k, entry) in self.entries.iter().enumerate() {
            let b = Rect::from_min_size(self.list.min + vec2(0., step * k as f32), vec2(self.list.width(), step));
            let ink = if k == self.row { paint::INK } else { paint::LIGHT };
            if k == self.row {
                let (b, lean) = (b.shrink2(vec2(0., step * 0.06)), step * 0.16);
                let points = vec![b.left_top() + vec2(lean, 0.), b.right_top() + vec2(lean, 0.), b.right_bottom() - vec2(lean, 0.), b.left_bottom() - vec2(lean, 0.)];
                p.add(egui::Shape::convex_polygon(points, GOLD, Stroke::NONE));
            }
            let on = |on: bool| Some(if on { "ON" } else { "OFF" });
            let (name, value) = match entry {
                Entry::Resume => ("RESUME", None),
                Entry::Restart if dummy.is_some() => ("BACK TO THE START", None),
                Entry::Restart => ("RESTART MATCH", None),
                Entry::Dummy => ("OPPONENT", dummy),
                Entry::Hitboxes => ("HITBOXES", on(hitboxes)),
                Entry::Music => ("MUSIC", on(!quiet[0])),
                Entry::Sound => ("SOUND", on(!quiet[1])),
                Entry::Fighters => ("CHARACTER SELECT", None),
                Entry::Home if self.menu => ("MAIN MENU", None),
                Entry::Home => ("EXIT GAME", None),
            };
            let (from, to) = (b.left() + 16. * unit, b.right() - 18. * unit);
            let name = fit(name, display(step * 0.66), ink, (to - from) * if value.is_some() { 0.6 } else { 1. });
            p.galley(pos2(from, b.center().y - name.size().y * 0.5), name, ink);
            if let Some(value) = value {
                let value = fit(value, display(step * 0.56), ink, (to - from) * 0.38);
                p.galley(pos2(to - value.size().x, b.center().y - value.size().y * 0.5), value, ink);
            }
        }
    }
    fn at(&self, p: Pos2) -> Option<usize> {
        self.list.contains(p).then(|| ((p.y - self.list.top()) / self.list.height() * self.entries.len() as f32) as usize).filter(|&k| k < self.entries.len())
    }
}

impl Runtime {
    pub(crate) fn open_pause(&mut self, menu: bool) {
        if self.menu.is_none() {
            self.pause(true);
            self.menu = Some(Pause::new(self.game.training.is_some(), self.net.is_some(), menu));
        }
    }
    pub(crate) fn close_pause(&mut self) {
        self.menu = None;
        self.pause(false);
    }
    pub(crate) fn pause_key(&mut self, key: Key) -> Option<Go> {
        let m = self.menu.as_mut()?;
        let n = m.entries.len();
        let by = match key {
            Key::Up | Key::Down => {
                m.row = (m.row + if key == Key::Up { n - 1 } else { 1 }) % n;
                return None;
            }
            Key::Left => -1,
            Key::Right => 1,
            // (cross or square, and circle)
            Key::Button(0 | 2) => 0,
            Key::Button(3) | Key::Start | Key::Back => {
                self.close_pause();
                return None;
            }
            Key::Button(_) => return None,
        };
        match m.entries[m.row] {
            Entry::Dummy => {
                if let Some(t) = &mut self.game.training {
                    t.dummy.turn(if by < 0 { -1 } else { 1 });
                    self.ai[1] = t.dummy == Dummy::Cpu;
                }
            }
            Entry::Hitboxes => self.hitboxes.on ^= true,
            e @ (Entry::Music | Entry::Sound) => {
                self.quiet[usize::from(e == Entry::Sound)] ^= true;
                self.set_levels();
                return Some(Go::Heard);
            }
            _ if by != 0 => {}
            Entry::Resume => self.close_pause(),
            Entry::Restart => {
                if self.game.training.is_some() {
                    self.game.training_reset();
                } else {
                    self.start_over();
                }
                self.close_pause();
            }
            Entry::Fighters => return Some(Go::Fighters),
            Entry::Home => return Some(Go::Home),
        }
        None
    }
    /// The mouse or a finger over the menu.
    pub(crate) fn pause_point(&mut self, at: Pos2, touch: Touch) -> Option<Go> {
        let m = self.menu.as_mut()?;
        m.row = m.at(at)?;
        if touch == Touch::Up {
            self.pause_key(Key::Button(0))
        } else {
            None
        }
    }
}

#[test]
fn the_pause_menu_offers_what_the_match_can_do() {
    use Entry::*;
    assert_eq!(Pause::new(false, false, true).entries, [Resume, Restart, Music, Sound, Fighters, Home]);
    assert_eq!(Pause::new(true, false, true).entries, [Resume, Restart, Dummy, Hitboxes, Music, Sound, Fighters, Home]);
    assert_eq!(Pause::new(false, true, false).entries, [Resume, Music, Sound, Home]);
    let mut p = Pause::new(false, false, true);
    p.list = Rect::from_min_size(pos2(10., 100.), vec2(200., 60.));
    assert_eq!([p.at(pos2(20., 101.)), p.at(pos2(20., 159.)), p.at(pos2(20., 170.))], [Some(0), Some(5), None]);
}
