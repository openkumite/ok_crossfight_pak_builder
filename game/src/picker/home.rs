//! The main menu, and Arcade's ladder: one fighter against one of each of the other games.
use super::*;
use picks::Mode;

pub(super) const HOME: [(&str, &str); 8] = [
    ("ARCADE", "One fighter against eight from the other games"),
    ("VERSUS", "Two fighters, two games, one arena"),
    ("4 PLAYERS", "Two against two, or everybody for themselves"),
    ("TOURNAMENT", "Eight or sixteen fighters, one champion"),
    ("PRACTICE", "Try every move on a fighter who stands still"),
    ("ONLINE", "Fight a friend on another device in a room of your own"),
    ("OPTIONS", "Rounds, time, music and sound"),
    ("EXIT GAME", "Leave Cross-fight"),
];
const EXIT: usize = HOME.len() - 1;
/// The fights of a ladder.
pub(super) const RUNGS: usize = 8;
const TIMES: [u32; 4] = [30, 45, 60, 99];
/// The two who stand on the main menu change after so long without a press.
const SHOWN: std::time::Duration = std::time::Duration::from_secs(12);
const SAVED: &str = "options";

pub(super) struct Home {
    pub row: usize,
    /// Two fighters of two games.
    pub duel: [Seat; 2],
    pub since: Option<Instant>,
    /// Where the pointer was in the last picture.
    pub pointer: Option<Pos2>,
}
impl Default for Home {
    fn default() -> Self {
        Self { row: 1, duel: Default::default(), since: None, pointer: None }
    }
}
/// Arcade: whom one meets and where, and how far one has come.
#[derive(Default)]
pub(super) struct Ladder {
    pub rungs: Vec<(Seat, usize)>,
    pub at: usize,
    pub lost: bool,
}
impl Ladder {
    pub fn won(&self) -> bool {
        self.at >= self.rungs.len()
    }
}
/// What holds for every match.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Rules {
    pub rounds: u32,
    pub time: u32,
}
impl Default for Rules {
    fn default() -> Self {
        Self { rounds: 2, time: 60 }
    }
}

impl Menu {
    /// The main menu, with the options as they were left.
    pub(crate) fn at_home(mut self) -> Self {
        if let Some(v) = kumite_sdk::saved(SAVED).filter(|v| v.len() == 5) {
            self.picker.rules = Rules { rounds: u32::from(v[0]).clamp(1, 5), time: *TIMES.iter().find(|&&t| t == u32::from(v[1])).unwrap_or(&60) };
            self.picker.fx.set([v[2], v[3], v[4]].map(|n| n != 0));
        }
        self.home();
        self
    }
    pub(super) fn keep_options(&self) {
        let Rules { rounds, time } = self.picker.rules;
        let [a, b, c] = self.picker.fx.off().map(u8::from);
        kumite_sdk::save(SAVED, &[rounds as u8, time as u8, a, b, c]);
    }
    pub(super) fn home(&mut self) {
        self.picker.phase = Phase::Home;
        self.picker.mode = Mode::Versus;
        self.picker.ready.fill(false);
        self.picker.open.fill(false);
        self.picker.home.since = None;
        self.online = false;
    }
    /// Two others stand on the main menu.
    pub(super) fn change_duel(&mut self) {
        if self.picker.home.since.is_some_and(|t| t.elapsed() < SHOWN) {
            return;
        }
        let a = self.picker.random(self.games.len());
        let b = (a + 1 + self.picker.random(self.games.len() - 1)) % self.games.len();
        self.picker.home.duel = [a, b].map(|game| Seat { game, fighter: self.picker.random(self.games[game].main), ..Default::default() });
        self.picker.home.since = Some(Instant::now());
    }
    pub(super) fn home_input(&mut self, inputs: &[(usize, Op)]) -> Option<Action> {
        if self.picker.home.since.is_some() {
            self.picker.home.since = Some(Instant::now());
        }
        let row = &mut self.picker.home.row;
        for &(_, op) in inputs {
            match op {
                Op::Move(x, y) => *row = (*row as isize + if y != 0 { y } else { x }).rem_euclid(HOME.len() as isize) as usize,
                Op::Pick(k) if k < HOME.len() => {
                    *row = k;
                    return self.enter(k);
                }
                Op::Confirm => {
                    let k = *row;
                    return self.enter(k);
                }
                // (once to the way out, once more through it)
                Op::Back | Op::Exit if *row == EXIT => return Some(Action::Leave),
                Op::Back | Op::Exit => *row = EXIT,
                _ => {}
            }
        }
        None
    }
    fn enter(&mut self, row: usize) -> Option<Action> {
        let (mode, count) = [(Mode::Arcade, 1), (Mode::Versus, 2), (Mode::Versus, 4), (Mode::Cup, 1), (Mode::Practice, 2), (Mode::Online, 2)].get(row).copied().unwrap_or_default();
        if mode == Mode::Cup {
            self.enter_cup();
            return None;
        }
        if count == 0 {
            if row == EXIT {
                return Some(Action::Leave);
            }
            self.picker.settings = Some(0);
            return None;
        }
        (self.picker.mode, self.picker.count, self.picker.phase) = (mode, count, Phase::Fighters);
        self.seats[0].cpu = false;
        // (nobody has to sit at the third and fourth place)
        for i in 2..count {
            self.seats[i].cpu = !self.picker.pads[i];
        }
        if self.seats[0].game == self.seats[1].game {
            self.seats[1] = Seat { game: (self.seats[0].game + 1) % self.games.len(), ..Default::default() };
        }
        None
    }

    /// The first player's fighter is chosen: whom he meets.
    pub(super) fn climb(&mut self) {
        let mine = self.seats[0].game;
        let mut games: Vec<_> = (0..self.games.len()).filter(|&g| g != mine).collect();
        for i in (1..games.len()).rev() {
            let k = self.picker.random(i + 1);
            games.swap(i, k);
        }
        let mut rungs: Vec<(Seat, usize)> = vec![];
        for game in games.into_iter().cycle().take(RUNGS) {
            // (with few games each comes more than once, with another fighter)
            let met = |f: usize| rungs.iter().any(|(s, _)| (s.game, s.fighter) == (game, f));
            let main = self.games[game].main;
            let from = self.picker.random(main);
            let fighter = (0..main).map(|k| (from + k) % main).find(|&f| !met(f)).unwrap_or(from);
            // (at his own place, if his game has one)
            let near: Vec<_> = self.venues().into_iter().filter(|v| v.0 / 4 == game).flat_map(|v| v.1).collect();
            let stage = if near.is_empty() { self.picker.random(self.stages.len()) } else { near[self.picker.random(near.len())] };
            rungs.push((Seat { game, fighter, cpu: true, ..Default::default() }, stage));
        }
        self.picker.ladder = Ladder { rungs, ..Default::default() };
        (self.picker.phase, self.picker.count) = (Phase::Ladder, 2);
        self.next_rung();
    }
    fn next_rung(&mut self) {
        if let Some(&(seat, stage)) = self.picker.ladder.rungs.get(self.picker.ladder.at) {
            (self.seats[1], self.stage) = (seat, stage);
        }
    }
    pub(super) fn ladder_input(&mut self, inputs: &[(usize, Op)]) -> Option<Action> {
        match inputs.iter().find_map(|&(_, op)| matches!(op, Op::Confirm | Op::Back | Op::Exit).then_some(op))? {
            Op::Confirm if !self.picker.ladder.won() => Some(Action::Start),
            _ => {
                self.home();
                None
            }
        }
    }
    /// A match was fought to its end: the seat whose side won, if one did.
    pub(crate) fn finished(&mut self, winner: Option<usize>) {
        if let (Phase::Cup, Some(seat)) = (self.picker.phase, winner) {
            self.cup_won(seat);
        }
        if self.picker.phase == Phase::Ladder {
            let first_won = winner == Some(0);
            self.picker.ladder.lost = !first_won;
            self.picker.ladder.at += usize::from(first_won);
            self.next_rung();
        }
    }
    pub(super) fn turn(&mut self, op: Op) {
        let r = &mut self.picker.rules;
        match op {
            Op::Rounds => r.rounds = r.rounds % 5 + 1,
            _ => r.time = TIMES[(TIMES.iter().position(|&t| t == r.time).unwrap_or(0) + 1) % TIMES.len()],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn menu() -> Menu {
        let games = [Title::T4, Title::Br3, Title::Doa2].map(|game| Roster {
            game,
            main: 5,
            fighters: (0..5).map(|i| Character { label: i.to_string(), choices: vec![format!("{}:{i}:1", game.kind())] }).collect(),
        });
        Menu::new(games.into(), vec![("Cage".into(), "doa2:stage36".into()), ("Beach".into(), "t4:205".into())]).with_art(std::path::Path::new("unused")).at_home()
    }
    fn press(m: &mut Menu, op: Op) -> Option<Action> {
        m.picker.inputs.push((0, op));
        let layout = paint::Layout::new(Rect::from_min_size(Pos2::ZERO, vec2(1280., 720.)), m);
        m.dispatch(&layout)
    }
    #[test]
    fn every_row_opens_its_mode_and_back_returns() {
        for (row, mode, count) in [(0, Mode::Arcade, 1), (1, Mode::Versus, 2), (2, Mode::Versus, 4), (4, Mode::Practice, 2), (5, Mode::Online, 2)] {
            let mut m = menu();
            assert_eq!(press(&mut m, Op::Pick(row)), None);
            assert_eq!((m.picker.phase, m.picker.mode, m.count()), (Phase::Fighters, mode, count));
            press(&mut m, Op::Back);
            assert_eq!(m.picker.phase, Phase::Home);
        }
        let mut m = menu();
        press(&mut m, Op::Pick(6));
        press(&mut m, Op::Move(0, 1));
        press(&mut m, Op::Confirm);
        assert_eq!((m.picker.rules.rounds, m.picker.settings), (3, Some(1)));
        press(&mut m, Op::Back);
        assert_eq!((press(&mut m, Op::Exit), m.picker.phase), (None, Phase::Home));
        assert_eq!(press(&mut m, Op::Exit), Some(Action::Leave));
        press(&mut m, Op::Pick(1));
        assert!(m.args(None).windows(2).any(|a| a == ["--rounds", "3"]));
    }
    #[test]
    fn every_page_can_be_drawn_as_it_opens() {
        let ctx = egui::Context::default();
        let mut m = menu();
        let mut show = |op: Option<(usize, Op)>, phase| {
            m.picker.inputs.extend(op);
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280., 720.))), ..Default::default() };
            let _ = ctx.run_ui(input, |ui| drop(m.frame(ui.ctx(), None)));
            assert_eq!(m.picker.phase, phase);
        };
        show(None, Phase::Home);
        for (seat, op, phase) in [
            (0, Op::Pick(1), Phase::Fighters),
            (0, Op::Confirm, Phase::Fighters),
            (1, Op::Confirm, Phase::Arena),
            (0, Op::Back, Phase::Fighters),
            (0, Op::Exit, Phase::Home),
            (0, Op::Pick(0), Phase::Fighters),
            (0, Op::Confirm, Phase::Ladder),
            (0, Op::Back, Phase::Home),
            (0, Op::Pick(2), Phase::Fighters),
        ] {
            show(Some((seat, op)), phase);
        }
    }
    #[test]
    fn the_ladder_goes_up_with_wins_alone() {
        let mut m = menu();
        press(&mut m, Op::Pick(0));
        press(&mut m, Op::Confirm);
        assert_eq!(m.picker.phase, Phase::Ladder);
        let met: std::collections::HashSet<_> = m.picker.ladder.rungs.iter().map(|(s, _)| (s.game, s.fighter)).collect();
        assert_eq!((m.picker.ladder.rungs.len(), met.len()), (RUNGS, RUNGS));
        assert!(met.iter().all(|f| f.0 != m.seats[0].game));
        for fight in 0..RUNGS {
            for won in [false, true] {
                assert_eq!(m.picker.ladder.at, fight);
                assert_eq!(press(&mut m, Op::Confirm), Some(Action::Start));
                assert!(m.args(None).ends_with(&["--ai".into(), "2".into()]));
                m.close();
                m.finished(Some(usize::from(!won)));
            }
        }
        assert!(m.picker.ladder.won());
        assert_eq!((press(&mut m, Op::Confirm), m.picker.phase), (None, Phase::Home));
    }
}
