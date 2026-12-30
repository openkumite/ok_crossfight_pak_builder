//! Input is dispatched once per frame. Resolve all confirmations against the
//! same set of reservations, independent of device enumeration and event order.
use super::*;
pub(super) use crate::rules::party::MAX;
use std::collections::HashMap;
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Phase {
    #[default]
    Fighters,
    Arena,
    /// The main menu.
    Home,
    /// Arcade between its fights.
    Ladder,
    /// A tournament between its matches.
    Cup,
}
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Mode {
    #[default]
    Versus,
    Arcade,
    /// One player and a dummy.
    Practice,
    Online,
    /// A tournament: the first cursor chooses everybody.
    Cup,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Op {
    Move(isize, isize),
    Game(isize),
    /// An arena, or a cell of the grid.
    Pick(usize),
    Page(isize),
    Outfit(isize),
    Random,
    Confirm,
    Back,
    Count(usize),
    Cpu,
    Teams,
    Rounds,
    Time,
    Swap,
    Settings,
    Join,
    /// A tournament's free places go to anybody.
    Fill,
    Online,
    List,
    Exit,
    Setup(usize),
    Toggle(feedback::Toggle),
}
pub(super) struct Press {
    start: Pos2,
    tap: Option<(usize, Op)>,
    swipe: Option<usize>,
    moved: bool,
    /// It drags the grid: where it was last.
    drag: Option<(usize, f32)>,
}
#[derive(Default)]
pub(super) struct Picker {
    pub root: Option<PathBuf>,
    pub count: usize,
    pub phase: Phase,
    pub ready: [bool; MAX],
    pub pads: [bool; MAX],
    pub teams: bool,
    pub mode: Mode,
    pub home: home::Home,
    pub ladder: home::Ladder,
    pub cup: cup::Cup,
    pub rules: home::Rules,
    pub list: bool,
    pub settings: Option<usize>,
    pub cells: Vec<(Rect, usize, Op)>,
    pub inputs: Vec<(usize, Op)>,
    pub message: Option<(String, Instant)>,
    pub art: art::Art,
    pub fx: feedback::Feedback,
    pub lanes: Vec<(Rect, usize)>,
    /// Where the figures stand: `figure::Stands::show`.
    pub stands: [Option<[f32; 3]>; MAX],
    /// Behind them, for this picture.
    pub slabs: Vec<([[f32; 2]; 4], [u8; 3])>,
    /// Behind those, for this picture.
    pub backs: Vec<paint::Back>,
    /// Since when the game's opening is on.
    pub opening: Option<Instant>,
    /// How far a grid higher than its place is scrolled, that place, and the cells last seen under the cursors.
    /// (the grid of all, then each player's window)
    pub scroll: [f32; MAX + 1],
    pub tall: [Option<Rect>; MAX + 1],
    pub seen: [[Option<usize>; MAX]; MAX + 1],
    /// Who has the window of his game's extra fighters open.
    pub open: [bool; MAX],
    pub pressed: HashMap<Option<u64>, Press>,
    /// The pointer is a finger.
    pub touched: bool,
    repeat: [Option<(Op, Instant)>; MAX],
    history: [HashMap<usize, usize>; MAX],
    seed: usize,
}
impl Picker {
    pub fn clear_session(&mut self) {
        self.fx.stop();
        self.art.rest();
        self.cells.clear();
        self.lanes.clear();
        self.seen = Default::default();
        self.open.fill(false);
        self.inputs.clear();
        self.pressed.clear();
        self.repeat.fill(None);
        self.pads.fill(false);
        self.message = None;
        self.settings = None;
    }
    pub fn notify(&mut self, msg: impl Into<String>) {
        self.message = Some((msg.into(), Instant::now()))
    }
    pub fn random(&mut self, n: usize) -> usize {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.seed >> 8) % n
    }
}
fn shift(n: usize, d: isize, len: usize) -> usize {
    (n as isize + d).rem_euclid(len as isize) as usize
}

impl Menu {
    pub(crate) fn with_art(mut self, root: &std::path::Path) -> Self {
        self.picker.root = Some(root.to_owned());
        let mut stages = std::mem::take(&mut self.stages);
        stages.sort_by_key(|s| self.place_of(s));
        self.stages = stages;
        self.seats[1].cpu = false;
        self.picker.seed = kumite_sdk::random() as u32 as usize;
        for (i, (game, name)) in [(Title::T4, "Yoshimitsu"), (Title::Br3, "Bakuryu"), (Title::Ttt, "Xiaoyu"), (Title::Vf4, "Akira")].iter().enumerate() {
            if let Some(g) = self.games.iter().position(|r| r.game == *game) {
                let fighter = self.games[g].fighters.iter().position(|f| f.label.to_lowercase().contains(&name.to_lowercase())).unwrap_or(0);
                self.seats[i] = Seat { game: g, fighter, ..Default::default() };
            }
        }
        if self.games.len() >= 2 && self.seats[0].game == self.seats[1].game {
            self.seats[1] = Seat { game: (self.seats[0].game + 1) % self.games.len(), ..Default::default() }
        }
        self
    }
    pub(super) fn show_picker(&self) -> bool {
        self.ready() && self.picker.root.is_some() && !self.picker.list && !self.online
    }
    pub(super) fn gesture(&mut self, id: Option<u64>, p: Option<Pos2>, action: Touch) {
        const DEAD_ZONE: f32 = 24.;
        let Some(at) = p else {
            self.picker.pressed.remove(&id);
            return;
        };
        let hit = self.picker.cells.iter().rev().find(|(r, _, _)| r.contains(at)).map(|&(_, i, op)| (i, op));
        match action {
            Touch::Down => {
                let swipe = self.picker.lanes.iter().find(|(r, _)| r.contains(at)).map(|&(_, i)| i);
                let drag = self.picker.tall.iter().rposition(|r| r.is_some_and(|r| r.contains(at))).map(|k| (k, at.y));
                self.picker.pressed.insert(id, Press { start: at, tap: hit, swipe, moved: false, drag });
            }
            Touch::Move => {
                if let Some(press) = self.picker.pressed.get_mut(&id) {
                    press.moved |= press.start.distance(at) >= DEAD_ZONE;
                    if let Some((k, y)) = press.drag.as_mut().filter(|_| press.moved) {
                        self.picker.scroll[*k] += *y - at.y;
                        *y = at.y;
                    }
                }
            }
            Touch::Up => {
                let Some(press) = self.picker.pressed.remove(&id) else { return };
                let delta = press.start - at;
                if press.drag.is_some() && press.moved {
                } else if delta.length() >= DEAD_ZONE {
                    // Keep the finger's original seat even across panel boundaries.
                    if let Some(i) = press.swipe {
                        let op = if delta.x.abs() >= delta.y.abs() { Op::Move(delta.x.signum() as isize, 0) } else { Op::Move(0, delta.y.signum() as isize) };
                        self.picker.inputs.push((i, op));
                    }
                } else if !press.moved
                    && press.tap == hit
                    && let Some(h) = hit
                {
                    self.picker.inputs.push(h)
                }
            }
            Touch::Gone => {
                self.picker.pressed.remove(&id);
            }
        }
    }
    pub(super) fn key_press(&mut self, code: KeyCode, repeat: bool) {
        use KeyCode::*;
        use Op::*;
        let keys = [
            [KeyW, KeyS, KeyA, KeyD, KeyQ, KeyE, KeyF, KeyG, KeyX, KeyR, KeyZ, KeyC, Digit1],
            [ArrowUp, ArrowDown, ArrowLeft, ArrowRight, BracketLeft, BracketRight, Enter, Backspace, Slash, Period, PageUp, PageDown, Digit2],
            [KeyI, KeyK, KeyJ, KeyL, KeyU, KeyO, KeyN, KeyM, KeyH, KeyY, KeyB, KeyV, Digit3],
            [Numpad8, Numpad5, Numpad4, Numpad6, Numpad7, Numpad9, Numpad0, NumpadDecimal, Numpad1, Numpad3, NumpadSubtract, NumpadAdd, Digit4],
        ];
        let ops = [Move(0, -1), Move(0, 1), Move(-1, 0), Move(1, 0), Game(-1), Game(1), Confirm, Back, Outfit(1), Random, Page(-1), Page(1), Cpu];
        let item = match code {
            Escape | BrowserBack => (0, Exit),
            Space => (0, Confirm),
            F1 | F2 | Tab => (0, Settings),
            NumpadEnter => (3, Confirm),
            _ => {
                let Some(it) = keys.iter().enumerate().find_map(|(i, r)| r.iter().position(|&v| v == code).map(|k| (i, ops[k]))) else { return };
                it
            }
        };
        if !repeat || matches!(item.1, Move(..)) {
            self.picker.inputs.push(item)
        }
    }
    pub(super) fn poll(&mut self, pads: &mut Gamepads) {
        use Op::*;
        let pressed = pads.poll();
        let current = pads.held();
        let values = pads.frame_pads();
        let direction = |x, y| Move(x, y);
        for (i, buttons) in current.iter().enumerate() {
            if self.picker.pads[i] && buttons.is_none() && i < self.count() && self.picker.phase == Phase::Fighters {
                self.picker.ready[i] = false;
                self.picker.notify(format!("P{} disconnected. Reconnect or use the keyboard.", i + 1))
            }
            if !self.picker.pads[i] && buttons.is_some() && self.picker.phase == Phase::Fighters && !self.picker.ready[i] {
                self.seats[i].cpu = false
            }
            self.picker.pads[i] = buttons.is_some();
            let pad = values[i].unwrap_or_default();
            let d = if pad.left != pad.right {
                Some(direction(if pad.left { -1 } else { 1 }, 0))
            } else if pad.up != pad.down {
                Some(direction(0, if pad.up { -1 } else { 1 }))
            } else {
                None
            };
            let Some(dir) = d else {
                self.picker.repeat[i] = None;
                continue;
            };
            let now = Instant::now();
            let old = self.picker.repeat[i].filter(|(a, _)| *a == dir);
            if old.is_none_or(|(_, deadline)| now >= deadline) {
                self.picker.inputs.push((i, dir));
                self.picker.repeat[i] = Some((dir, now + std::time::Duration::from_millis(if old.is_some() { 110 } else { 310 })));
            }
        }
        for (i, button, _) in pressed {
            let op = match button {
                PadButton::South => Confirm,
                PadButton::East => Back,
                PadButton::West => Outfit(1),
                PadButton::North => Random,
                PadButton::L1 => Game(-1),
                PadButton::R1 => Game(1),
                PadButton::L2 => Page(-1),
                PadButton::R2 => Page(1),
                PadButton::R3 => {
                    if i != 0 {
                        continue;
                    }
                    if self.picker.mode == Mode::Cup {
                        self.picker.inputs.push((0, Cpu));
                        continue;
                    }
                    if let Some(j) = (1..self.count()).find(|&j| !self.picker.pads[j] && !self.seats[j].cpu).or_else(|| (1..self.count()).rev().find(|&j| self.seats[j].cpu)) {
                        self.picker.inputs.push((j, Cpu))
                    }
                    continue;
                }
                PadButton::Start => {
                    if matches!(self.picker.phase, Phase::Home | Phase::Ladder | Phase::Cup) {
                        Confirm
                    } else if i >= self.count() && self.picker.mode != Mode::Cup {
                        Join
                    } else {
                        Settings
                    }
                }
                PadButton::Home | PadButton::Select => Exit,
                _ => continue,
            };
            self.picker.inputs.push((i, op))
        }
    }
    fn set_count(&mut self, n: usize) {
        if !(2..=MAX).contains(&n) || self.picker.phase != Phase::Fighters || self.picker.mode != Mode::Versus {
            return;
        }
        let old = self.count();
        self.picker.count = n;
        for i in n.min(old)..MAX {
            self.picker.ready[i] = false;
            self.picker.open[i] = false
        }
        if n < old && self.picker.ready[..n].iter().all(|b| *b) {
            self.picker.ready.fill(false)
        }
        if n == 2 && self.seats[0].game == self.seats[1].game {
            self.picker.ready.fill(false)
        }
    }
    pub(super) fn taken(&self, i: usize, g: usize) -> bool {
        if self.picker.mode == Mode::Cup {
            return self.picker.cup.fighters.iter().any(|s| s.game == g);
        }
        self.count() == 2 && self.picker.ready[1 - i] && self.seats[1 - i].game == g
    }
    /// Every game with its cast, and one cell more where others wait behind it.
    pub(super) fn groups(&self) -> Vec<(usize, std::ops::Range<usize>)> {
        self.games.iter().enumerate().map(|(g, r)| (g, 0..r.fighters.len().min(r.main + 1))).collect()
    }
    fn place(&mut self, i: usize, game: usize, fighter: usize) {
        let s = &mut self.seats[i];
        if (s.game, s.fighter) != (game, fighter) {
            self.picker.history[i].insert(s.game, s.fighter);
            (s.game, s.fighter, s.costume) = (game, fighter, 0);
        }
    }
    pub(super) fn change_game(&mut self, i: usize, g: usize) {
        if self.seats[i].game != g {
            self.place(i, g, self.picker.history[i].get(&g).copied().unwrap_or(0));
        }
    }
    fn browse(&mut self, i: usize, op: Op, grid: &grid::Grid) {
        use Op::*;
        if matches!(op, Back) {
            if !std::mem::take(&mut self.picker.open[i]) {
                self.picker.ready[i] = false;
            }
            return;
        }
        if self.picker.ready[i] {
            return;
        }
        let s = self.seats[i];
        match op {
            Move(x, y) => {
                let to = &grid.cells[grid.step(grid.at(s.game, s.fighter), x, y)];
                self.place(i, to.game, to.fighter)
            }
            Pick(k) if k < grid.cells.len() => self.place(i, grid.cells[k].game, grid.cells[k].fighter),
            Game(d) => {
                self.picker.open[i] = false;
                let mut g = shift(s.game, d, self.games.len());
                while self.taken(i, g) {
                    g = shift(g, d, self.games.len())
                }
                self.change_game(i, g)
            }
            Random => {
                if self.picker.open[i] {
                    let extra = grid.cells[self.picker.random(grid.cells.len())].fighter;
                    return self.place(i, s.game, extra);
                }
                let mut g = self.picker.random(self.games.len());
                while self.taken(i, g) {
                    g = shift(g, 1, self.games.len())
                }
                let fighter = self.picker.random(self.games[g].main);
                self.place(i, g, fighter)
            }
            // (the grid has no pages: their buttons turn the outfits too)
            Outfit(d) | Page(d) => self.seats[i].costume = shift(s.costume, d, self.fighter(s).choices.len()),
            Cpu => self.seats[i].cpu ^= true,
            _ => {}
        }
    }
    fn lock(&mut self, requests: [bool; MAX]) {
        if self.picker.mode == Mode::Cup {
            if requests[0] {
                self.enlist();
            }
            return;
        }
        let n = self.count();
        let mut next = self.picker.ready;
        for (i, &request) in requests.iter().enumerate().take(n) {
            if !request {
                continue;
            }
            let conflict = (0..n).any(|j| i != j && (self.picker.ready[j] || requests[j]) && if n == 2 { self.seats[i].game == self.seats[j].game } else { self.pick(i) == self.pick(j) });
            if conflict {
                self.picker.notify(if n == 2 { "Pick fighters from different games." } else { "Outfit taken. Use X to change outfit or pick another fighter." })
            } else {
                next[i] = true
            }
        }
        if next[..n].iter().all(|b| *b) {
            if self.picker.mode == Mode::Arcade {
                return self.climb();
            }
            if self.seats[..n].iter().all(|s| s.game == self.seats[0].game) {
                self.picker.notify("Cross-fight needs two different games. Use LB / RB to switch.");
                return;
            }
            self.picker.phase = Phase::Arena;
        }
        for (open, ready) in self.picker.open.iter_mut().zip(next) {
            *open &= !ready
        }
        self.picker.ready = next;
    }
    /// The arenas of each game, which follow one another (`with_art`).
    pub(super) fn venues(&self) -> Vec<(usize, std::ops::Range<usize>)> {
        let mut groups: Vec<(usize, std::ops::Range<usize>)> = vec![];
        for (i, stage) in self.stages.iter().enumerate() {
            let game = self.place_of(stage);
            match groups.last_mut().filter(|g| g.0 == game) {
                Some(g) => g.1.end = i + 1,
                None => groups.push((game, i..i + 1)),
            }
        }
        groups
    }
    /// Where an arena stands: by its game among those of the fighters, last without one; then what joined Tekken 3.
    fn place_of(&self, (name, key): &(String, String)) -> usize {
        let game = self.games.iter().position(|r| key.split(':').next() == Some(r.game.kind())).unwrap_or(self.games.len());
        let joined = ["T1 ", "T2 ", "CS "].iter().position(|p| name.starts_with(p)).map_or(0, |n| n + 1);
        game * 4 + joined
    }
    fn arena(&mut self, op: Op, grid: &grid::Grid) {
        self.stage = match op {
            Op::Move(x, y) => grid.step(self.stage, x, y),
            Op::Random => self.picker.random(self.stages.len()),
            Op::Pick(k) if k < self.stages.len() => k,
            Op::Game(d) | Op::Page(d) => {
                let groups = self.venues();
                let at = groups.iter().position(|g| g.1.contains(&self.stage)).unwrap_or(0);
                groups[shift(at, d, groups.len())].1.start
            }
            _ => self.stage,
        }
    }
    pub(super) fn options(&self) -> Vec<(String, Op)> {
        let mut rows = vec![("RESUME".into(), Op::Settings)];
        if self.picker.phase == Phase::Fighters {
            if self.picker.mode == Mode::Versus {
                rows.extend((2..=MAX).map(|n| (format!("{n} PLAYERS"), Op::Count(n))));
            }
            if self.picker.mode == Mode::Cup {
                rows.extend(cup::SIZES.iter().enumerate().map(|(k, n)| (format!("{n} FIGHTERS"), Op::Count(k))));
                rows.push((self.picker.cup.form.name().into(), Op::Teams));
                rows.push(("FILL WITH CPU".into(), Op::Fill));
            }
            if self.count() == 4 {
                rows.push((if self.picker.teams { "2 VS 2" } else { "FREE FOR ALL" }.into(), Op::Teams))
            }
            if self.count() == 2 {
                rows.push(("TEXT MENU".into(), Op::List))
            }
        }
        if self.picker.phase == Phase::Arena && self.picker.mode == Mode::Versus && self.count() == 2 {
            rows.push(("ONLINE".into(), Op::Online))
        }
        rows.push((format!("ROUNDS TO WIN    {}", self.picker.rules.rounds), Op::Rounds));
        rows.push((format!("ROUND TIME    {}", self.picker.rules.time), Op::Time));
        rows.extend(self.picker.fx.settings());
        if self.picker.phase == Phase::Home {
            rows[0].0 = "BACK".into();
        } else {
            rows.push(("MAIN MENU".into(), Op::Exit));
        }
        rows
    }
    fn back(&mut self) {
        self.picker.phase = Phase::Fighters;
        self.picker.ready.fill(false);
    }
    pub(super) fn dispatch(&mut self, layout: &paint::Layout) -> Option<Action> {
        use Op::*;
        let mut inputs = std::mem::take(&mut self.picker.inputs);
        if inputs.is_empty() {
            return None;
        }
        self.picker.message = None;
        if let Some(k) = self.picker.settings {
            let opts = self.options();
            let mut op = inputs.first()?.1;
            match op {
                Move(x, y) => {
                    self.picker.settings = Some(shift(k, x + y, opts.len()));
                    return None;
                }
                Setup(v) => op = opts.get(v)?.1,
                Confirm => op = opts.get(k)?.1,
                Back | Exit | Settings => {
                    self.picker.settings = None;
                    return None;
                }
                _ => return None,
            }
            if let Toggle(_) | Rounds | Time = op {
                match op {
                    Toggle(t) => self.picker.fx.toggle(t, self.picker.root.as_deref()),
                    _ => self.turn(op),
                }
                self.keep_options();
                return None;
            }
            self.picker.settings = None;
            match op {
                Exit => {
                    self.home();
                    return None;
                }
                Settings => return None,
                _ => inputs = vec![(0, op)],
            }
        } else if inputs.iter().any(|&(_, op)| op == Settings) {
            self.picker.settings = Some(0);
            return None;
        }
        match self.picker.phase {
            Phase::Home => return self.home_input(&inputs),
            Phase::Ladder => return self.ladder_input(&inputs),
            Phase::Cup => return self.cup_input(&inputs),
            _ => {}
        }
        if inputs.iter().any(|&(_, op)| op == Exit) {
            if self.picker.phase == Phase::Fighters {
                if self.picker.open.contains(&true) {
                    self.picker.open.fill(false);
                    return None;
                }
                self.home();
                return None;
            }
            self.back();
            return None;
        }
        if self.picker.phase != Phase::Fighters {
            if inputs.iter().any(|&(_, a)| a == Back) {
                self.back();
                return None;
            }
            if self.count() == 2 && inputs.iter().any(|&(_, op)| op == Online) {
                return Some(Action::Online);
            }
            // Confirm the arena already on screen, even if another player
            // still has their stick held. Back always cancels the selection.
            if inputs.iter().any(|&(_, op)| op == Confirm || op == Pick(self.stage)) {
                return Some(if self.picker.mode == Mode::Online { Action::Online } else { Action::Start });
            }
            if let Some((_, op)) = inputs.first() {
                self.arena(*op, &layout.stages);
            }
            return None;
        }
        if self.picker.mode == Mode::Cup {
            // (every pad moves the one cursor)
            inputs.iter_mut().for_each(|i| i.0 = 0);
            if let Some(&(_, op)) = inputs.iter().find(|(_, op)| matches!(op, Count(_) | Teams | Fill)) {
                match op {
                    Count(k) => self.cup_size(k),
                    Teams => self.picker.cup.form = self.picker.cup.form.next(),
                    _ => self.fill(),
                }
                return None;
            }
            if inputs.iter().any(|&(_, op)| op == Back) && !self.picker.open[0] && self.picker.cup.fighters.pop().is_some() {
                return None;
            }
        }
        // (nothing left to take back)
        if inputs.iter().any(|&(i, op)| op == Back && !self.picker.open[i]) && !self.picker.ready.contains(&true) {
            self.home();
            return None;
        }
        let mut requests = [false; MAX];
        for (mut i, op) in inputs {
            match op {
                Join if i >= self.count() => {
                    self.set_count(i + 1);
                    continue;
                }
                Count(n) => {
                    self.set_count(n);
                    continue;
                }
                Teams => {
                    self.picker.teams ^= true;
                    continue;
                }
                List if self.count() == 2 => {
                    self.picker.list = true;
                    self.picker.ready.fill(false);
                    if self.seats[0].game == self.seats[1].game {
                        self.change_game(1, (self.seats[1].game + 1) % self.games.len())
                    }
                    return None;
                }
                Swap if self.count() == 2 && !self.picker.ready.contains(&true) => {
                    self.swap();
                    continue;
                }
                _ => {}
            }
            if i >= self.count() {
                continue;
            }
            if i == 0
                && self.picker.ready[0]
                && op != Back
                && op != Cpu
                && let Some(j) = (1..self.count()).find(|&j| !self.picker.ready[j] && self.seats[j].cpu)
            {
                i = j;
            }
            // (a cell chosen again is meant)
            let grid = layout.windows[i].as_ref().map_or(&layout.grid, |w| &w.grid);
            let Seat { game, fighter, .. } = self.seats[i];
            let again = matches!(op, Pick(k) if k == grid.at(game, fighter));
            let extra = |k: usize| layout.windows[i].is_none() && grid.cells.get(k).is_some_and(|c| c.fighter == self.games[c.game].main);
            if self.picker.ready[i] || !(op == Confirm || again || matches!(op, Pick(k) if extra(k))) {
                self.browse(i, op, grid)
            } else if extra(if let Pick(k) = op { k } else { grid.at(game, fighter) }) {
                if !again {
                    self.browse(i, op, grid)
                }
                self.picker.open[i] = true
            } else {
                requests[i] = true
            }
        }
        self.lock(requests);
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn menu() -> Menu {
        let games = [Title::T4, Title::Br3, Title::Doa2, Title::Vf4].map(|game| Roster {
            game,
            main: 12,
            fighters: (0..12).map(|i| Character { label: i.to_string(), choices: (1..=2).map(|o| format!("{}:{i}:{o}", game.kind())).collect() }).collect(),
        });
        let mut m = Menu::new(games.into(), vec![("Cage".into(), "doa2:stage36".into()), ("Beach".into(), "t4:205".into())]).with_art(std::path::Path::new("unused"));
        m.picker.pads = [true; MAX];
        m
    }
    /// Four games of twelve in a window that shows sixteen in a row.
    fn layout(m: &Menu) -> paint::Layout {
        let mut l = paint::Layout::new(Rect::from_min_size(Pos2::ZERO, vec2(1280., 720.)), m);
        l.grid = grid::Grid::new(&m.groups(), vec2(500., 1.), 30.);
        l
    }
    fn frame(m: &mut Menu, inputs: &[(usize, Op)]) -> Option<Action> {
        m.picker.inputs.extend(inputs.iter().copied());
        let layout = layout(m);
        m.dispatch(&layout)
    }
    #[test]
    fn arenas_stand_by_game_and_two_presses_start_one() {
        let mut m = menu();
        let stages = ["doa2:1", "tobal2:632", "t4:205", "T2 · doa2:2", "vf4:CAS", "t4:206"];
        m.stages = stages.iter().map(|k| (k.to_string(), k.trim_start_matches("T2 · ").to_string())).collect();
        m = m.with_art(std::path::Path::new("unused"));
        let order: Vec<_> = m.stages.iter().map(|s| &*s.1).collect();
        assert_eq!(order, ["t4:205", "t4:206", "doa2:1", "doa2:2", "vf4:CAS", "tobal2:632"]);
        assert_eq!(m.venues(), [(0, 0..2), (8, 2..3), (10, 3..4), (12, 4..5), (16, 5..6)]);
        m.picker.phase = Phase::Arena;
        for (op, stage) in [(Op::Game(1), 2), (Op::Game(1), 3), (Op::Game(-1), 2), (Op::Game(-1), 0), (Op::Game(-1), 5), (Op::Move(1, 0), 0), (Op::Pick(3), 3)] {
            assert_eq!(frame(&mut m, &[(0, op)]), None);
            assert_eq!(m.stage, stage, "{op:?}");
        }
        assert_eq!(frame(&mut m, &[(0, Op::Pick(3))]), Some(Action::Start));
    }
    #[test]
    fn simultaneous_swipes_keep_their_starting_seat_and_never_confirm() {
        use Touch::*;
        let mut m = menu();
        m.set_count(4);
        let panel = |x, y| Rect::from_min_size(pos2(x, y), vec2(160., 220.));
        m.picker.lanes = vec![(panel(0., 0.), 0), (panel(160., 0.), 1), (panel(0., 220.), 2), (panel(160., 220.), 3)];
        m.picker.cells.push((panel(160., 220.), 3, Op::Confirm));
        let mut touch = |id, x, y, state| m.gesture(Some(id), Some(pos2(x, y)), state);
        touch(1, 180., 30., Down);
        touch(2, 180., 320., Down);
        touch(1, 120., 30., Up);
        touch(2, 180., 245., Up);
        assert_eq!(m.picker.inputs, [(1, Op::Move(1, 0)), (3, Op::Move(0, 1))]);
        let l = layout(&m);
        let below = &l.grid.cells[l.grid.step(l.grid.at(m.seats[3].game, 0), 0, 1)];
        m.dispatch(&l);
        assert_eq!(m.seats.map(|s| s.fighter), [0, 1, 0, below.fighter]);
        assert_eq!(m.seats[3].game, below.game);
        assert_eq!(m.picker.ready, [false; MAX]);
        let mut touch = |x, state| m.gesture(Some(5), Some(pos2(x, 320.)), state);
        touch(210., Down);
        touch(260., Move);
        touch(210., Up);
        touch(210., Down);
        touch(210., Gone);
        touch(210., Up);
        assert!(m.picker.inputs.is_empty());
        m.gesture(Some(6), Some(pos2(210., 320.)), Down);
        m.gesture(Some(6), Some(pos2(212., 320.)), Up);
        assert_eq!(m.picker.inputs, [(3, Op::Confirm)]);
    }
    #[test]
    fn a_finger_chooses_once_though_it_is_the_pointer_too() {
        use Touch::*;
        let mut m = menu();
        m.picker.root = Some("".into());
        m.picker.cells.push((Rect::from_min_size(pos2(0., 0.), vec2(50., 50.)), 0, Op::Confirm));
        let at = Some(pos2(9., 9.));
        // (as the engine tells a tap: the finger, then the pointer)
        for (finger, at, touch) in [(Some(1), at, Down), (None, at, Move), (None, at, Down), (Some(1), at, Up), (None, at, Up), (None, None, Gone)] {
            m.pointer(finger, at, touch);
        }
        assert_eq!(m.picker.inputs, [(0, Op::Confirm)]);
        m.pointer(None, at, Down);
        m.pointer(None, at, Up);
        assert_eq!(m.picker.inputs.len(), 2);
    }
    #[test]
    fn independent_cursors_and_one_transition_per_frame() {
        use Op::*;
        let mut m = menu();
        frame(&mut m, &[(3, Join), (2, Join), (0, Move(1, 0)), (1, Pick(18)), (2, Outfit(1)), (3, Page(1))]);
        assert_eq!(m.count(), 4);
        assert_eq!(m.seats[0].fighter, 1);
        assert_eq!(m.seats[1].fighter, 6);
        assert_eq!(m.seats[2].costume, 1);
        assert_eq!(m.seats[3].costume, 1);
        // (P2 clicks the same cell again)
        frame(&mut m, &[(3, Page(-1)), (0, Confirm), (1, Pick(18)), (2, Confirm)]);
        assert_eq!(m.picker.ready, [true, true, true, false]);
        frame(&mut m, &[(0, Game(1)), (3, Confirm)]);
        assert_eq!(m.picker.phase, Phase::Arena);
        frame(&mut m, &[(2, Move(1, 0))]);
        assert_eq!(m.stage, 1);
        assert_eq!(frame(&mut m, &[(0, Confirm), (3, Confirm)]), Some(Action::Start));
        assert_eq!(m.args(None).join(" "), "--player t4:1:1 --opponent br3:6:1 --stage doa2:stage36 --player3 doa2:0:2 --player4 vf4:0:1");
    }
    #[test]
    fn simultaneous_reservations_are_symmetric_and_cpu_outfits_count() {
        use Op::*;
        for (a, b) in [(0, 2), (2, 0)] {
            let mut m = menu();
            m.set_count(3);
            m.change_game(2, 0);
            m.seats[2].cpu = true;
            frame(&mut m, &[(a, Confirm), (b, Confirm), (1, Confirm)]);
            assert_eq!(m.picker.ready, [false, true, false, false]);
            frame(&mut m, &[(a, Confirm)]);
            frame(&mut m, &[(b, Confirm)]);
            assert!(!m.picker.ready[b]);
            assert_eq!(m.seats[b].costume, 0);
            frame(&mut m, &[(b, Outfit(1)), (b, Confirm)]);
            assert_eq!(m.picker.phase, Phase::Arena);
            assert!(m.args(None).ends_with(&["--ai".into(), "3".into()]));
        }
    }
    #[test]
    fn ready_pad_never_steers_another_human_and_return_keeps_the_lineup() {
        use Op::*;
        let mut m = menu();
        m.picker.pads[1] = false;
        frame(&mut m, &[(0, Confirm)]);
        frame(&mut m, &[(0, Move(1, 0)), (0, Confirm)]);
        assert_eq!(m.seats[1].fighter, 0);
        assert!(!m.picker.ready[1]);
        frame(&mut m, &[(1, Cpu)]);
        frame(&mut m, &[(0, Move(1, 0)), (0, Confirm)]);
        assert_eq!(m.seats[1].fighter, 1);
        assert_eq!(m.picker.phase, Phase::Arena);
        frame(&mut m, &[(0, Confirm)]);
        let args = m.args(None);
        m.close();
        assert_eq!(m.picker.phase, Phase::Fighters);
        assert_eq!(m.picker.ready, [false; MAX]);
        assert_eq!(m.args(None), args);
    }
    #[test]
    fn extra_fighters_wait_behind_one_cell() {
        use Op::*;
        let mut m = menu();
        m.games[0].main = 9;
        let more = layout(&m).grid.at(0, 9);
        assert_eq!(layout(&m).grid.cells.len(), 4 * 12 - 2);
        // A click opens the window, a second one inside it moves, the third takes him.
        for (op, open, fighter, ready) in [
            (Pick(more), true, 9, false),
            (Pick(2), true, 11, false),
            (Pick(2), false, 11, true),
            (Back, false, 11, false),
            (Confirm, true, 11, false),
            (Move(1, 0), true, 9, false),
            (Back, false, 9, false),
            (Move(1, 0), false, 0, false),
        ] {
            frame(&mut m, &[(0, op)]);
            assert_eq!((m.picker.open[0], m.seats[0].fighter, m.picker.ready[0]), (open, fighter, ready), "{op:?}");
        }
        assert_eq!(m.seats[0].game, 1);
        // The pad's way in, and out by Escape.
        frame(&mut m, &[(0, Move(-1, 0)), (0, Confirm)]);
        assert!(m.picker.open[0]);
        assert_eq!(frame(&mut m, &[(0, Exit)]), None);
        assert_eq!(m.picker.open, [false; MAX]);
    }
    #[test]
    fn launch_plays_once_and_does_not_carry_inputs_into_the_fight() {
        let mut m = menu();
        let layout = layout(&m);
        m.picker.phase = Phase::Arena;
        m.picker.inputs.extend([(0, Op::Move(1, 0)), (1, Op::Confirm)]);
        assert_eq!(m.interact(&layout), Some(Action::Start));
        assert!(m.picker.inputs.is_empty());
        assert_eq!(m.interact(&layout), None);
    }
    #[test]
    fn four_to_two_drops_inactive_seats_and_keeps_the_room_pair_only() {
        use Op::*;
        let mut m = menu();
        m.set_count(4);
        frame(&mut m, &[(0, Teams), (2, Cpu), (2, Confirm), (3, Confirm)]);
        assert!(m.args(None).contains(&"--teams".to_owned()));
        m.set_count(2);
        assert_eq!(m.picker.ready, [false; MAX]);
        m.change_game(1, 0);
        frame(&mut m, &[(0, Confirm), (1, Confirm)]);
        assert_eq!(m.picker.ready, [false; MAX]);
        frame(&mut m, &[(1, Game(1)), (0, Confirm), (1, Confirm)]);
        assert_eq!(m.picker.phase, Phase::Arena);
        assert_eq!(frame(&mut m, &[(0, Online)]), Some(Action::Online));
        assert!(!m.args(Some(true)).iter().any(|s| matches!(s.as_str(), "--player3" | "--player4" | "--ai" | "--teams")));
    }
    #[test]
    #[ignore = "requires all local converted game packs"]
    fn roster_art() {
        let root = PathBuf::from(std::env::var_os("OPENKUMITE_ASSETS").unwrap());
        let menu = crate::selector::menu(&root);
        assert_eq!(menu.games.len(), crate::rules::registry::titles().count());
        let mut art = art::Art::default();
        let ctx = egui::Context::default();
        let mut missing = vec![];
        for r in &menu.games {
            for (i, f) in r.fighters.iter().enumerate() {
                if art.load(&ctx, &root, &f.choices[0], Some((i, false))).is_none() {
                    missing.push(&f.choices[0]);
                }
            }
        }
        assert!(missing.is_empty(), "{missing:?}");
        for (_, key) in menu.stages.iter().filter(|(_, key)| key.starts_with("tobal2:")) {
            assert!(art.load(&ctx, &root, key, None).is_some(), "{key}");
        }
    }
}
