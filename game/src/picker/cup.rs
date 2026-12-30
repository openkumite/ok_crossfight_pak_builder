//! The tournament: eight or sixteen fighters of as many games, and a bracket down to the champion.
use super::*;
use picks::Mode;

pub(super) const SIZES: [usize; 2] = [8, 16];

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) enum Form {
    #[default]
    Duels,
    /// Two against two: a pair stays together to the end.
    Pairs,
    /// Four at once, and the last one standing goes on.
    Free,
}
impl Form {
    pub fn name(self) -> &'static str {
        match self {
            Self::Duels => "1 VS 1",
            Self::Pairs => "2 VS 2",
            Self::Free => "FREE FOR ALL",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Duels => Self::Pairs,
            Self::Pairs => Self::Free,
            Self::Free => Self::Duels,
        }
    }
}
#[derive(Default)]
pub(super) struct Cup {
    /// Index into [`SIZES`].
    pub size: usize,
    pub form: Form,
    pub fighters: Vec<Seat>,
    /// Each round's sides, in the order of the draw. A side is a fighter, or a pair of them.
    pub rounds: Vec<Vec<usize>>,
    /// The sides of the match to come as they take their seats.
    pub order: Vec<usize>,
}
impl Cup {
    pub fn places(&self) -> usize {
        SIZES[self.size]
    }
    /// The fighters of a side.
    pub fn side(&self, side: usize) -> &[Seat] {
        let per = if self.form == Form::Pairs { 2 } else { 1 };
        &self.fighters[side * per..(side + 1) * per]
    }
    /// How many sides each round has, down to the champion.
    pub fn sizes(&self) -> Vec<usize> {
        let (mut n, per) = match self.form {
            Form::Duels => (self.places(), 2),
            Form::Pairs => (self.places() / 2, 2),
            Form::Free => (self.places(), 4),
        };
        let mut all = vec![n];
        while n > 1 {
            // (the last two of eight in fours meet alone)
            n = n.div_ceil(per);
            all.push(n);
        }
        all
    }
    pub fn champion(&self) -> Option<usize> {
        self.rounds.last().filter(|_| self.rounds.len() == self.sizes().len()).map(|r| r[0])
    }
    /// The sides who meet next.
    pub fn next(&self) -> Vec<usize> {
        let sizes = self.sizes();
        // (the last round that is full is the one being fought)
        let Some(r) = (0..self.rounds.len()).rev().find(|&r| self.rounds[r].len() == sizes[r]).filter(|&r| r + 1 < sizes.len()) else { return vec![] };
        let per = sizes[r] / sizes[r + 1];
        let done = self.rounds.get(r + 1).map_or(0, Vec::len);
        self.rounds[r][done * per..(done + 1) * per].to_vec()
    }
    pub fn won(&mut self, side: usize) {
        let sizes = self.sizes();
        let round = self.rounds.len() - 1;
        match self.rounds.last_mut() {
            Some(last) if last.len() < sizes[round] => last.push(side),
            _ => self.rounds.push(vec![side]),
        }
    }
}

impl Menu {
    /// A tournament needs a game for each fighter: two of one game cannot meet.
    pub(super) fn enter_cup(&mut self) {
        if self.games.len() < SIZES[0] {
            self.picker.notify("A tournament needs fighters of eight games.");
            return;
        }
        let old = std::mem::take(&mut self.picker.cup);
        self.picker.cup = Cup { size: old.size, form: old.form, ..Default::default() };
        (self.picker.mode, self.picker.count, self.picker.phase) = (Mode::Cup, 1, Phase::Fighters);
        self.picker.ready.fill(false);
        self.seats[0].cpu = false;
    }
    pub(super) fn cup_size(&mut self, size: usize) {
        if SIZES[size] > self.games.len() {
            self.picker.notify("Sixteen fighters need sixteen games.");
            return;
        }
        self.picker.cup.size = size;
        self.picker.cup.fighters.truncate(SIZES[size]);
        self.draw_if_full();
    }
    /// The fighter under the cursor joins.
    pub(super) fn enlist(&mut self) {
        let seat = self.seats[0];
        if self.taken(0, seat.game) {
            self.picker.notify("Every fighter comes from another game. Use LB / RB to switch.");
            return;
        }
        self.picker.cup.fighters.push(seat);
        self.picker.open.fill(false);
        // (whoever plays more than one says so)
        self.seats[0].cpu = true;
        let free = (1..self.games.len()).map(|k| (seat.game + k) % self.games.len()).find(|&g| !self.taken(0, g));
        if let Some(g) = free {
            self.change_game(0, g);
        }
        self.draw_if_full();
    }
    /// The free places go to anybody.
    pub(super) fn fill(&mut self) {
        while self.picker.cup.fighters.len() < self.picker.cup.places() {
            let free: Vec<_> = (0..self.games.len()).filter(|&g| !self.taken(0, g)).collect();
            let game = free[self.picker.random(free.len())];
            let fighter = self.picker.random(self.games[game].main);
            self.picker.cup.fighters.push(Seat { game, fighter, cpu: true, ..Default::default() });
        }
        self.draw_if_full();
    }
    /// All are chosen: who meets whom.
    fn draw_if_full(&mut self) {
        if self.picker.cup.fighters.len() < self.picker.cup.places() {
            return;
        }
        let sides = self.picker.cup.sizes()[0];
        let mut draw: Vec<_> = (0..sides).collect();
        for i in (1..sides).rev() {
            let k = self.picker.random(i + 1);
            draw.swap(i, k);
        }
        self.picker.cup.rounds = vec![draw];
        self.picker.phase = Phase::Cup;
        self.next_match();
    }
    fn next_match(&mut self) {
        let cup = &self.picker.cup;
        let mut order = cup.next();
        if order.is_empty() {
            return;
        }
        // (the first pads belong to those who are played)
        order.sort_by_key(|&s| cup.side(s).iter().all(|f| f.cpu));
        let mut seats: Vec<Vec<Seat>> = order.iter().map(|&s| cup.side(s).to_vec()).collect();
        for side in &mut seats {
            side.sort_by_key(|f| f.cpu);
        }
        let pairs = cup.form == Form::Pairs;
        // (partners stand on every other seat)
        let all: Vec<Seat> = (0..seats[0].len()).flat_map(|k| seats.iter().map(move |s| s[k])).collect();
        self.seats[..all.len()].copy_from_slice(&all);
        (self.picker.count, self.picker.teams, self.picker.cup.order) = (all.len(), pairs, order);
        let near: Vec<_> = self.venues().into_iter().filter(|v| all.iter().any(|s| s.game == v.0 / 4)).flat_map(|v| v.1).collect();
        self.stage = if near.is_empty() { self.picker.random(self.stages.len()) } else { near[self.picker.random(near.len())] };
    }
    /// Nobody plays in the match to come: it need not be watched.
    pub(super) fn unplayed(&self) -> bool {
        self.picker.cup.champion().is_none() && self.seats[..self.count()].iter().all(|s| s.cpu)
    }
    /// The match was won from this seat's side.
    pub(super) fn cup_won(&mut self, seat: usize) {
        let Some(&side) = self.picker.cup.order.get(seat) else { return };
        self.picker.cup.won(side);
        self.next_match();
    }
    pub(super) fn cup_input(&mut self, inputs: &[(usize, Op)]) -> Option<Action> {
        let over = self.picker.cup.champion().is_some();
        match inputs.iter().find_map(|&(_, op)| matches!(op, Op::Confirm | Op::Random | Op::Back | Op::Exit).then_some(op))? {
            Op::Confirm if !over => return Some(Action::Start),
            Op::Random if self.unplayed() => {
                let seat = self.picker.random(self.picker.cup.order.len());
                self.cup_won(seat);
            }
            Op::Random => {}
            _ => self.home(),
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn menu() -> Menu {
        let games = crate::rules::registry::titles().map(|game| Roster {
            game,
            main: 3,
            fighters: (0..3).map(|i| Character { label: i.to_string(), choices: vec![format!("{}:{i}:1", game.kind())] }).collect(),
        });
        Menu::new(games.collect(), vec![("Cage".into(), "doa2:stage36".into()), ("Beach".into(), "t4:205".into())]).with_art(std::path::Path::new("unused")).at_home()
    }
    fn press(m: &mut Menu, op: Op) -> Option<Action> {
        m.picker.inputs.push((0, op));
        let layout = paint::Layout::new(Rect::from_min_size(Pos2::ZERO, vec2(1280., 720.)), m);
        m.dispatch(&layout)
    }
    fn enter(m: &mut Menu) {
        press(m, Op::Pick(home::HOME.iter().position(|r| r.0 == "TOURNAMENT").unwrap()));
    }
    #[test]
    fn every_form_comes_down_to_one_champion() {
        for (form, size, matches, players) in [(Form::Duels, 0, 7, 2), (Form::Duels, 1, 15, 2), (Form::Pairs, 0, 3, 4), (Form::Pairs, 1, 7, 4), (Form::Free, 0, 3, 4), (Form::Free, 1, 5, 4)] {
            let mut m = menu();
            enter(&mut m);
            while m.picker.cup.form != form {
                press(&mut m, Op::Teams);
            }
            press(&mut m, Op::Count(size));
            press(&mut m, Op::Confirm);
            assert_eq!((m.picker.phase, m.picker.cup.fighters.len()), (Phase::Fighters, 1));
            press(&mut m, Op::Fill);
            assert_eq!((m.picker.phase, m.count()), (Phase::Cup, players));
            let games: std::collections::HashSet<_> = m.picker.cup.fighters.iter().map(|s| s.game).collect();
            assert_eq!(games.len(), SIZES[size]);
            for fought in 0..matches {
                assert_eq!(m.picker.cup.champion(), None, "{form:?} {fought}");
                assert_eq!(press(&mut m, Op::Confirm), Some(Action::Start));
                assert_eq!(m.args(None).contains(&"--teams".into()), form == Form::Pairs);
                // The one who is played stands first, and nobody wins his match without him.
                if !m.unplayed() {
                    assert!(!m.seats[0].cpu);
                    press(&mut m, Op::Random);
                }
                let order = m.picker.cup.order.clone();
                m.close();
                // A drawn match is fought again.
                m.finished(None);
                assert_eq!(m.picker.cup.order, order);
                m.finished(Some(1));
                assert!(m.picker.cup.rounds.iter().flatten().filter(|&&s| s == order[1]).count() >= 2);
            }
            assert!(m.picker.cup.champion().is_some());
            assert_eq!((press(&mut m, Op::Confirm), m.picker.phase), (None, Phase::Home));
        }
    }
    #[test]
    fn a_game_sends_one_fighter_and_back_takes_the_last_away() {
        let mut m = menu();
        enter(&mut m);
        press(&mut m, Op::Confirm);
        let first = m.picker.cup.fighters[0];
        assert_ne!(m.seats[0].game, first.game);
        m.seats[0].game = first.game;
        press(&mut m, Op::Confirm);
        assert_eq!(m.picker.cup.fighters.len(), 1);
        press(&mut m, Op::Back);
        assert_eq!((m.picker.cup.fighters.len(), m.picker.phase), (0, Phase::Fighters));
        press(&mut m, Op::Back);
        assert_eq!(m.picker.phase, Phase::Home);
    }
    #[test]
    fn its_pages_can_be_drawn() {
        let ctx = egui::Context::default();
        let mut m = menu();
        enter(&mut m);
        for op in [Op::Teams, Op::Confirm, Op::Count(1), Op::Fill].into_iter().chain([Op::Confirm; 1]) {
            for size in [vec2(1280., 720.), vec2(500., 900.)] {
                let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..Default::default() };
                let _ = ctx.run_ui(input, |ui| drop(m.frame(ui.ctx(), None)));
            }
            press(&mut m, op);
        }
        assert_eq!(m.picker.phase, Phase::Cup);
        while m.picker.cup.champion().is_none() {
            m.finished(Some(0));
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280., 720.))), ..Default::default() };
            let _ = ctx.run_ui(input, |ui| drop(m.frame(ui.ctx(), None)));
        }
    }
}
