//! What the rules strike with and strike at, drawn over the fighters (`--hitboxes`, or training's menu).
use super::*;
use kumite_sdk::gpu::LineVertex;
use ok_pak_common::rig::Joint;
use std::collections::BTreeMap;
use tekken_sim::crossover::{Level, Sweep, View};

const HURT: [f32; 4] = [0.2, 0.95, 0.35, 1.];
const GUARDED: [f32; 4] = [0.3, 0.6, 1., 1.];
const UNTOUCHABLE: [f32; 4] = [0.6, 0.6, 0.6, 1.];
const STRIKE: [f32; 4] = [1., 0.15, 0.1, 1.];
const GRAB: [f32; 4] = [1., 0.85, 0.1, 1.];
const MARK: [f32; 4] = [1.; 4];
const STRUCK: [f32; 4] = [1., 0.5, 0.2, 0.6];
/// Frames a blow's mark stays.
const LINGER: u8 = 24;

#[derive(Default)]
pub(super) struct Hitboxes {
    pub on: bool,
    marks: Vec<(Vec3, Vec<Sweep>, u8)>,
    audit: [Audit; MAX],
}

/// How far what the rules measure of one fighter lies from what is drawn, metres.
#[derive(Default)]
struct Audit {
    frames: u32,
    /// By joint: frames it stood more than a hand's breadth out of all volumes, and the farthest.
    bare: BTreeMap<String, (u32, f32)>,
    /// The match's frames with all volumes in one place.
    collapsed: Vec<u64>,
    /// By blow: its volume farthest off the limbs.
    stray: BTreeMap<String, f32>,
    /// By blow: the contact farthest off the other's bones.
    far_hits: BTreeMap<String, f32>,
    /// Blows that went through the other's bones and did not count: how often.
    ghosts: BTreeMap<String, u32>,
    /// Blows that only went over a standing man's head: how far, at the least.
    over: BTreeMap<String, f32>,
    hits: u32,
    /// The blow under way, and whether it went through him; whether it counted.
    now: Option<(String, bool, bool)>,
    above: Option<f32>,
}

/// The drawn bones of a fighter.
struct Bones(Vec<(Joint, Vec3)>);

impl Bones {
    const LIMBS: [(Joint, Joint); 13] = {
        use Joint::*;
        [
            (Hips, Chest),
            (Chest, Head),
            (Chest, ArmL),
            (ArmL, ElbowL),
            (ElbowL, HandL),
            (Chest, ArmR),
            (ArmR, ElbowR),
            (ElbowR, HandR),
            (ThighL, KneeL),
            (KneeL, FootL),
            (ThighR, KneeR),
            (KneeR, FootR),
            (ThighL, ThighR),
        ]
    };
    fn at(&self, j: Joint) -> Option<Vec3> {
        self.0.iter().find(|b| b.0 == j).map(|b| b.1)
    }
    fn off(&self, p: Vec3) -> f32 {
        let to = |&(a, b): &(Joint, Joint)| {
            let (a, b) = (self.at(a)?, self.at(b)?);
            let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0., 1.);
            Some(p.distance(a.lerp(b, t)))
        };
        Self::LIMBS.iter().filter_map(to).fold(f32::MAX, f32::min)
    }
}

impl Audit {
    fn step(&mut self, frame: u64, v: &View, me: &Bones, other: &View, him: &Bones, hit: Option<&tekken_sim::crossover::Contact>) {
        self.frames += 1;
        // (some games take the volumes of an untouchable one away)
        for (j, p) in me.0.iter().filter(|_| !v.hurt.is_empty()) {
            let gap = v.hurt.iter().map(|s| s.to.distance(*p) - s.radius).fold(f32::MAX, f32::min);
            if gap > 0.1 {
                let e = self.bare.entry(format!("{j:?}")).or_default();
                *e = (e.0 + 1, e.1.max(gap));
            }
        }
        let first = v.hurt.first().map_or(Vec3::ZERO, |s| s.to);
        if !v.hurt.is_empty() && v.hurt.iter().all(|s| s.to.distance(first) < 0.2) {
            self.collapsed.push(frame);
        }
        let name = v.attack.as_ref().map(|a| a.name.clone());
        if self.now.as_ref().map(|n| &n.0) != name.as_ref() {
            let above = self.above.take();
            match self.now.take() {
                Some((name, true, false)) => *self.ghosts.entry(name).or_default() += 1,
                Some((name, _, false)) if above.is_some_and(|d| d > 0.) => {
                    self.over.insert(name, above.unwrap_or(0.));
                }
                _ => {}
            }
            self.now = name.map(|n| (n, false, false));
        }
        let worst = |m: &mut BTreeMap<String, f32>, name: String, d: f32| {
            let e = m.entry(name).or_insert(0.);
            *e = e.max(d);
        };
        if let Some(a) = &v.attack {
            let off = a.volumes.iter().map(|s| me.off(s.to) - s.radius).fold(0., f32::max);
            if off > 0.2 {
                worst(&mut self.stray, a.name.clone(), off);
            }
            let open = other.health > 0 && !other.invulnerable && other.down == (a.level == Level::Ground) && !(a.level == Level::High && other.crouch) && !(a.level == Level::Low && other.air);
            // (the hand or foot nearest the blow's volume, right in the other's bones)
            let end = [Joint::HandL, Joint::HandR, Joint::FootL, Joint::FootR]
                .iter()
                .filter_map(|j| me.at(*j))
                .min_by(|a_, b_| {
                    let d = |p: &Vec3| a.volumes.iter().map(|s| s.to.distance(*p)).fold(f32::MAX, f32::min);
                    d(a_).total_cmp(&d(b_))
                })
                .is_some_and(|p| him.off(p) < 0.07);
            let top = other.hurt.iter().map(|s| s.to.y + s.radius).fold(f32::MIN, f32::max);
            let upright = open && !other.crouch && !other.down && !other.air;
            for s in a.volumes.iter().filter(|s| upright && other.hurt.iter().any(|h| h.to.with_y(0.).distance(s.to.with_y(0.)) < h.radius + s.radius)) {
                let d = s.to.y.min(s.from.y) - s.radius - top;
                self.above = Some(self.above.map_or(d, |a| a.min(d)));
            }
            if let Some(now) = &mut self.now {
                now.1 |= open && end;
            }
        }
        if let Some(h) = hit {
            self.hits += 1;
            if let Some(now) = &mut self.now {
                now.2 = true;
            }
            let off = him.off(h.point);
            if off > 0.25 {
                worst(&mut self.far_hits, h.attack.name.clone(), off);
            }
        }
    }
    fn report(&self) -> serde_json::Value {
        let cm = |m: &BTreeMap<String, f32>| m.iter().map(|(k, v)| (k.clone(), (v * 100.) as i32)).collect::<BTreeMap<_, _>>();
        let bare = self.bare.iter().map(|(k, v)| (k, (v.0, (v.1 * 100.) as i32))).collect::<BTreeMap<_, _>>();
        serde_json::json!({
            "frames": self.frames, "hits": self.hits, "bare_cm": bare, "collapsed": self.collapsed.len(), "collapsed_at": &self.collapsed[..self.collapsed.len().min(12)],
            "stray_cm": cm(&self.stray), "far_hits_cm": cm(&self.far_hits), "ghosts": self.ghosts, "over_cm": cm(&self.over)
        })
    }
}

impl Hitboxes {
    pub fn new(on: bool) -> Self {
        Self { on, ..Self::default() }
    }

    /// After a frame of the rules.
    pub fn step(&mut self, g: &Match, party: Option<&Party>, feet: &crate::rules::FootPlacement) {
        self.marks.retain_mut(|m| {
            m.2 -= 1;
            m.2 > 0
        });
        if self.on {
            let hits = g.hits.iter().chain(party.into_iter().flat_map(|p| p.hits.iter().map(|h| &h.2)));
            self.marks.extend(hits.map(|h| (h.point, h.attack.volumes.clone(), LINGER)));
        }
        // (paired moves are placed, not measured)
        if !self.on || party.is_some() || g.phase != CrossPhase::Fight || g.grappling().is_some() || g.falling() {
            return;
        }
        let bones = [0, 1].map(|i| Bones(g.drawn_joints(feet.pose(g, i), i)));
        for i in 0..2 {
            let hit = g.hits.iter().find(|h| h.attacker == i);
            self.audit[i].step(g.frame, &g.views[i], &bones[i], &g.views[1 - i], &bones[1 - i], hit);
        }
    }

    /// To the log: how well volumes and bodies agreed (a line each, which has room for so much only).
    pub fn report(&self) {
        for (i, a) in self.audit[..2].iter().enumerate().filter(|_| self.on) {
            log::info!("hitboxes P{}: {}", i + 1, a.report());
        }
    }

    pub fn lines(&self, g: &Match, party: Option<&Party>) -> Vec<LineVertex> {
        let mut out = vec![];
        // (a replay shows the pictures again, not the fight)
        if !self.on || g.phase == crate::rules::Phase::Replay {
            return out;
        }
        for i in 0..party.map_or(2, Party::count) {
            // (nor in a throw: nobody strikes at the two of them)
            if party.map_or_else(|| g.grappling().is_some(), |p| p.out[i] || p.throwing(i)) {
                continue;
            }
            // shortcut: with four players Tekken 4's spheres are drawn whole, as they have a foe each to be measured by.
            let v = party.map_or_else(|| g.met(i), |p| p.view(g, i).clone());
            let colour = if v.invulnerable {
                UNTOUCHABLE
            } else if v.guard {
                GUARDED
            } else {
                HURT
            };
            // (where they are now: their way there would only blur them)
            v.hurt.iter().for_each(|s| ball(&mut out, s.to, s.radius, colour));
            v.attack.iter().flat_map(|a| &a.volumes).for_each(|s| sweep(&mut out, s, STRIKE));
            g.grab_volumes(party, i).iter().for_each(|s| sweep(&mut out, s, GRAB));
        }
        for (at, volumes, _) in &self.marks {
            volumes.iter().for_each(|s| sweep(&mut out, s, STRUCK));
            for d in [Vec3::X, Vec3::Y, Vec3::Z] {
                line(&mut out, *at - d * 0.12, *at + d * 0.12, MARK);
            }
        }
        out
    }

    /// Each fighter's live blow: its name in his own game, its height and damage.
    pub fn labels(&self, ctx: &egui::Context, g: &Match, party: Option<&Party>) {
        if !self.on || g.phase == crate::rules::Phase::Replay {
            return;
        }
        let area = hud::play_area(ctx);
        let s = (area.width() / 640.).min(area.height() / 360.);
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("hitboxes")));
        for i in 0..party.map_or(2, Party::count) {
            let v = party.map_or_else(|| &g.views[i], |p| p.view(g, i));
            let Some(a) = &v.attack else { continue };
            let text = format!("P{} {} {:?} {:.1}%{}", i + 1, a.name, a.level, a.damage as f32 / 100., if a.unblockable { " UNBLOCKABLE" } else { "" });
            p.text(area.left_bottom() + egui::vec2(12., 14. * i as f32 - 60.) * s, egui::Align2::LEFT_BOTTOM, text, egui::FontId::monospace(10. * s), egui::Color32::WHITE);
        }
    }
}

fn line(out: &mut Vec<LineVertex>, a: Vec3, b: Vec3, color: [f32; 4]) {
    out.extend([a, b].map(|p| LineVertex { pos: p.to_array(), color }));
}

fn sweep(out: &mut Vec<LineVertex>, s: &Sweep, colour: [f32; 4]) {
    ball(out, s.to, s.radius, colour);
    line(out, s.from, s.to, colour);
}

/// Three circles; a blow of no width gets a small one, to be seen at all.
fn ball(out: &mut Vec<LineVertex>, at: Vec3, radius: f32, colour: [f32; 4]) {
    const N: usize = 16;
    let r = radius.max(0.02);
    for (u, v) in [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::Z), (Vec3::Z, Vec3::X)] {
        let p = |i: usize| {
            let (s, c) = (i as f32 / N as f32 * std::f32::consts::TAU).sin_cos();
            at + (u * c + v * s) * r
        };
        (0..N).for_each(|i| line(out, p(i), p(i + 1), colour));
    }
}

/// Everybody fights a moment, struck where they are drawn. `AUDIT` names a file for all the measures, `ONLY` a game.
#[test]
#[ignore = "requires all local converted game packs"]
fn blows_touch_what_is_drawn() {
    let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").unwrap());
    let only = std::env::var("ONLY").unwrap_or_default();
    let menu = crate::selector::menu(&root);
    let keys: Vec<_> = menu.games.iter().flat_map(|g| g.fighters.iter().map(|f| f.choices[0].clone())).filter(|k| k.starts_with(&only)).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let fight = |key: &str| -> Result<String> {
        let foe = if key.starts_with("t4:") { "t3:3:1" } else { "t4:Paul:1" };
        let args = ["--player", key, "--opponent", foe, "--stage", "t4:0", "--mute", "--no-intros", "--ai", "1,2", "--hitboxes", "--positions", "-0.8,0,0.8,0"].map(str::to_owned);
        let mut run = Runtime::load(&root, &args, Renderer { size: [320., 180.] }, &Default::default())?;
        for _ in 0..900 {
            run.step_all(Default::default())?;
        }
        let [me, him, ..] = &run.hitboxes.audit;
        // (some creatures' hands are feelers, where nothing is drawn)
        let odd = |j: &str| key.starts_with("tobal2:") && j.starts_with("Hand");
        let bare: Vec<_> = me.bare.iter().filter(|(j, b)| !odd(j) && b.0 * 10 > me.frames).map(|b| b.0).collect();
        anyhow::ensure!(bare.is_empty() && me.ghosts.values().sum::<u32>() < 4, "BAD {bare:?} {:?}", me.ghosts);
        Ok(format!("{} {}", me.report(), him.report()))
    };
    let mut all: Vec<_> = std::thread::scope(|s| {
        let work = || {
            let mut out = vec![];
            while let Some(key) = keys.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                out.push(format!("{key}\t{}", fight(key).unwrap_or_else(|e| format!("{e:#}"))));
            }
            out
        };
        let hands: Vec<_> = (0..6).map(|_| s.spawn(work)).collect();
        hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    all.sort();
    if let Some(file) = std::env::var_os("AUDIT") {
        std::fs::write(file, all.join("\n")).unwrap();
    }
    let bad: Vec<_> = all.iter().filter(|l| !l.contains("\t{")).collect();
    assert!(!all.is_empty() && bad.is_empty(), "{bad:#?}");
}

#[test]
fn a_ball_is_as_large_as_the_volume() {
    let mut out = vec![];
    ball(&mut out, Vec3::Y, 0.3, HURT);
    assert!(out.iter().all(|v| (Vec3::from(v.pos).distance(Vec3::Y) - 0.3).abs() < 1e-5));
    assert_eq!(out.len(), 96);
}
