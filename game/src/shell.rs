//! The game as a pak: started, told what the players do, stepped and drawn by the engine.
use super::*;
use crate::picker::{Go, Menu, Next};
use kumite_sdk::{button, Event, Touch};
use kumite_settings::KeyCode;
use tekken_pak::gamepad::Gamepads;

/// Tekken 3's EMBU performed by Virtua Fighter 4's cast.
struct Cast(crate::embu_show::Show);
impl tekken_pak::Guests for Cast {
    fn upload(&mut self, r: &Renderer) {
        self.0.upload(r);
    }
    fn step(&mut self, scene: &tekken_pak::rules::embu::EmbuScene) {
        self.0.step(scene);
    }
    fn draw(&self, r: &Renderer) -> Vec<&SkinnedModel> {
        self.0.draw(r)
    }
}

/// A match on its way: what is left to do of it, and how many pictures it had so far of how many.
struct Loading {
    task: std::pin::Pin<Box<dyn std::future::Future<Output = Result<Runtime>>>>,
    /// The match, when all of it is there.
    run: Option<Result<Runtime>>,
    done: usize,
    of: usize,
}

struct Crossfight {
    loading: Option<Loading>,
    /// `--vf4-embu`: the show alone.
    show: Option<Box<tekken_pak::shell::Tekken>>,
    root: PathBuf,
    args: Vec<String>,
    /// The choice of a match. None: the command line made it.
    menu: Option<Menu>,
    run: Option<Runtime>,
    /// Why the last match did not go on.
    message: Option<String>,
    screen: kumite_sdk::egui::Screen,
    pads: Gamepads,
    /// What each player's pad holds this tick (`kumite_sdk::button`).
    held: [u16; 4],
    keys: HashSet<KeyCode>,
    /// Whether the choice of a match, all of it buttons, has the fingers.
    touch_menu: bool,
    /// The ticks so far.
    ticks: u32,
    /// `--report [TICK]`: when to tell how the match stands (0: at the first picture, a run without a window's last).
    report: Option<u32>,
}

/// A path as the pak names it: a pak has no `..`.
fn plain(path: &Path) -> Option<String> {
    let mut at: Vec<&str> = Vec::new();
    for part in path.components() {
        match part {
            std::path::Component::Normal(p) => at.push(p.to_str()?),
            std::path::Component::ParentDir => drop(at.pop()?),
            _ => {}
        }
    }
    Some(at.join("/"))
}

#[test]
fn a_path_up_and_down_is_the_paks_name() {
    assert_eq!(plain(Path::new("assets/packs/doa2/assets/../manifest.json")).as_deref(), Some("assets/packs/doa2/manifest.json"));
    assert_eq!(plain(Path::new("../assets")), None);
}

/// The game's log lines, in the engine's log.
struct Log;
impl log::Log for Log {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            kumite_sdk::log(&if r.level() == log::Level::Info { r.args().to_string() } else { format!("{}: {}", r.level(), r.args()) });
        }
    }
    fn flush(&self) {}
}

impl kumite_sdk::Game for Crossfight {
    fn new() -> Self {
        if log::set_logger(&Log).is_ok() {
            log::set_max_level(log::LevelFilter::Info);
        }
        kumite_sdk::log_panics();
        kumite_fs::set_source(|path| kumite_sdk::file(&plain(path)?), |path| kumite_sdk::file_size(&plain(path)?));
        let (root, args) = (PathBuf::from("assets"), kumite_sdk::args());
        let show = args.iter().any(|a| a == "--vf4-embu").then(|| {
            let cast = |scene: &_| -> Result<Box<dyn tekken_pak::Guests>> { Ok(Box::new(Cast(crate::embu_show::Show::load(scene, &root.join("packs/vf4/assets"))?))) };
            Box::new(tekken_pak::shell::Tekken::show(&args, cast))
        });
        let report = args.iter().any(|a| a == "--report").then(|| number(&args, "--report", 0).unwrap_or(0));
        let direct = ["--player", "--opponent"].iter().any(|a| args.iter().any(|b| a == b));
        let menu = (!direct && show.is_none()).then(|| selector::menu(&root).with_opening());
        let mut game = Self {
            loading: None,
            show,
            root,
            args,
            menu,
            run: None,
            message: None,
            screen: Default::default(),
            pads: Gamepads::new(),
            held: [0; 4],
            keys: HashSet::new(),
            touch_menu: false,
            ticks: 0,
            report,
        };
        if direct {
            let args = game.args.clone();
            game.start(&args);
        }
        game
    }

    fn tick(&mut self, input: &kumite_sdk::Input) {
        if let Some(show) = &mut self.show {
            return show.tick(input);
        }
        let choosing = self.run.as_ref().map_or(self.menu.is_some(), |r| r.menu.is_some());
        if self.touch_menu != choosing {
            self.touch_menu = choosing;
            kumite_sdk::touch_menu(choosing);
        }
        let devices = kumite_sdk::devices();
        let mut pressed = Vec::new();
        let mut events = devices.events.into_iter().peekable();
        while let Some(e) = events.next() {
            match e {
                Event::Button { player, button } => pressed.push((player, button)),
                Event::Key { key, down, repeat } => {
                    let text = match events.peek() {
                        Some(Event::Text(t)) => Some(t.clone()),
                        _ => None,
                    };
                    if let Some(code) = kumite_settings::key_numbered(key) {
                        self.key(code, down, repeat, text.as_deref());
                    }
                }
                Event::Finger { id, at, touch } => self.point(Some(id), Some(at), touch),
                Event::Pointer(at) => self.point(None, Some(at), Touch::Move),
                Event::PointerButton { at, right: false, down } => self.point(None, Some(at), if down { Touch::Down } else { Touch::Up }),
                Event::PointerGone => self.point(None, None, Touch::Gone),
                Event::Blurred => {
                    self.keys.clear();
                    if let Some(r) = &mut self.run {
                        r.open_pause(self.menu.is_some());
                    }
                }
                _ => {}
            }
        }
        self.held = devices.pads.map(|p| p.map_or(0, |p| p.pad));
        self.pads.take(devices.pads, pressed);
        if self.loading.is_some() {
            // (what is pressed now is meant for nobody)
            self.pads.poll();
        } else if self.run.is_some() {
            if let Err(e) = self.play() {
                self.leave(Some(e));
            }
        } else if let Some(m) = &mut self.menu {
            m.tick(&mut self.pads);
        }
        self.ticks += 1;
    }

    fn draw(&mut self, size: [f32; 2]) {
        if let Some(show) = &mut self.show {
            return show.draw(size);
        }
        if let Some(r) = &mut self.run {
            let drawn = r.draw(&mut self.screen, size);
            if self.report.is_some_and(|n| n <= self.ticks) {
                self.report = None;
                log::info!("crossover result: {}", r.report());
            }
            if let Err(e) = drawn {
                self.leave(Some(e));
            }
            return;
        }
        if self.loading.is_some() {
            return self.load(size);
        }
        let Some(menu) = &mut self.menu else { return };
        let mut next = None;
        self.screen.run(size, |ctx| {
            // (egui may ask twice: the first answer is the player's)
            let now = menu.frame(ctx, self.message.as_deref());
            next = next.take().or(now);
        });
        match next {
            Some(Next::Leave) => kumite_sdk::exit(""),
            Some(Next::Fight(mut args)) => {
                // what holds for every match: `--rounds`, `--round-time`, `--mute`...
                args.extend(self.args.iter().cloned());
                (self.message, self.loading) = (None, Some(self.begin(args)));
                self.keys.clear();
                self.load(size);
            }
            None => {
                if let Err(e) = menu.backdrop(&mut Renderer { size }) {
                    log::warn!("{e:#}");
                }
            }
        }
    }
}

impl Crossfight {
    fn begin(&self, args: Vec<String>) -> Loading {
        let players = 2 + ["--player3", "--player4"].iter().filter(|p| args.iter().any(|a| a == *p)).count();
        let root = self.root.clone();
        Loading { task: Box::pin(async move { Runtime::load_by_steps(&root, &args, Renderer { size: [1.; 2] }).await }), run: None, done: 0, of: load::STEPS + players }
    }

    /// A picture of the loading page, then the next part of the match; the match begins when the page has gone.
    fn load(&mut self, size: [f32; 2]) {
        let (Some(l), Some(menu)) = (&mut self.loading, &mut self.menu) else { return };
        let mut ready = false;
        self.screen.run(size, |ctx| ready = menu.loading(ctx, l.done as f32 / l.of as f32, l.run.is_some()));
        if let Err(e) = menu.backdrop(&mut Renderer { size }) {
            log::warn!("{e:#}");
        }
        if !ready {
            return;
        }
        if let Some(run) = l.run.take() {
            self.loading = None;
            menu.close();
            Renderer { size }.set_backdrop(vec![]);
            return self.enter(run);
        }
        l.done += 1;
        if let std::task::Poll::Ready(run) = l.task.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) {
            l.run = Some(run);
        }
    }

    fn start(&mut self, args: &[String]) {
        self.message = None;
        self.keys.clear();
        crate::picker::install_fonts(&self.screen.ctx);
        self.enter(Runtime::load(&self.root, args, Renderer { size: [1.; 2] }));
    }
    fn enter(&mut self, run: Result<Runtime>) {
        match run {
            Ok(r) => {
                r.set_levels();
                self.run = Some(r);
            }
            Err(e) => self.leave(Some(e)),
        }
    }

    /// Back to the choice, or out of a game the command line started.
    fn leave(&mut self, why: Option<anyhow::Error>) {
        self.run = None;
        kumite_sdk::duck(false);
        kumite_sdk::music_file(None);
        self.message = why.map(|e| format!("{e:#}"));
        if let Some(m) = &self.message {
            log::error!("crossover: {m}");
        }
        if self.menu.is_none() {
            kumite_sdk::exit(self.message.as_deref().unwrap_or_default());
        }
    }

    /// What was chosen in the menu over the match.
    fn go(&mut self, to: Option<Go>) {
        match (to, &mut self.menu) {
            (Some(Go::Heard), Some(m)) => {
                if let Some(r) = &self.run {
                    m.heard(r.quiet);
                }
            }
            (None | Some(Go::Heard), _) => {}
            (Some(to), m) => {
                if let Some(m) = m {
                    m.go(to);
                }
                self.leave(None);
            }
        }
    }

    fn point(&mut self, finger: Option<u64>, at: Option<[f32; 2]>, touch: Touch) {
        if self.loading.is_some() {
            return;
        }
        if let Some(r) = &mut self.run {
            let to = at.and_then(|at| r.pause_point(at.into(), touch));
            return self.go(to);
        }
        if self.run.is_none()
            && let Some(m) = &mut self.menu
        {
            m.pointer(finger, at.map(Into::into), touch);
        }
    }

    fn key(&mut self, code: KeyCode, down: bool, repeat: bool, text: Option<&str>) {
        if self.loading.is_some() {
            // (who holds a key when the match opens holds it in the match)
            _ = if down { self.keys.insert(code) } else { self.keys.remove(&code) };
            return;
        }
        let Some(r) = &mut self.run else {
            if let Some(m) = self.menu.as_mut().filter(|_| down) {
                m.key(code, repeat, text);
            }
            return;
        };
        if !down {
            self.keys.remove(&code);
            return;
        }
        self.keys.insert(code);
        if repeat {
            return;
        }
        if r.menu.is_some() {
            use kumite_settings::Key;
            let key = match code {
                KeyCode::KeyW | KeyCode::ArrowUp => Key::Up,
                KeyCode::KeyS | KeyCode::ArrowDown => Key::Down,
                KeyCode::KeyA | KeyCode::ArrowLeft => Key::Left,
                KeyCode::KeyD | KeyCode::ArrowRight => Key::Right,
                KeyCode::KeyF | KeyCode::Enter | KeyCode::NumpadEnter => Key::Button(0),
                KeyCode::Escape | KeyCode::BrowserBack | KeyCode::Backspace | KeyCode::Space => Key::Back,
                _ => return,
            };
            let to = r.pause_key(key);
            return self.go(to);
        }
        match code {
            KeyCode::Escape | KeyCode::BrowserBack | KeyCode::Space => r.open_pause(self.menu.is_some()),
            KeyCode::Enter | KeyCode::NumpadEnter => {
                r.request_skip();
            }
            _ => {}
        }
    }

    /// A tick of the match.
    fn play(&mut self) -> Result<()> {
        use kumite_settings::Key;
        for (_, _, key) in self.pads.poll() {
            let Some(r) = &mut self.run else { return Ok(()) };
            if r.menu.is_some() {
                let to = key.and_then(|key| r.pause_key(key));
                self.go(to);
                continue;
            }
            match key {
                Some(Key::Back) => r.open_pause(self.menu.is_some()),
                Some(Key::Start) if !r.request_skip() => {
                    if r.game.phase == CrossPhase::Over && r.net.is_none() {
                        r.start_over();
                    } else {
                        r.open_pause(self.menu.is_some());
                    }
                }
                _ => {}
            }
        }
        let Some(run) = &mut self.run else { return Ok(()) };
        let on = |k| self.keys.contains(&k);
        let keys: [Pad; MAX] = std::array::from_fn(|i| {
            if i >= 2 {
                return Pad::default();
            }
            use KeyCode::*;
            let [up, down, left, right, b1, b2, b3, b4] = if i == 0 { [KeyW, KeyS, KeyA, KeyD, KeyU, KeyI, KeyO, KeyP] } else { [ArrowUp, ArrowDown, ArrowLeft, ArrowRight, KeyJ, KeyK, KeyL, KeyH] };
            let fourth = if run.game.fighters[i].title() == Title::Br3 { 6 } else { 8 };
            Pad {
                up: on(up),
                down: on(down),
                left: on(left),
                right: on(right),
                buttons: u8::from(on(b1)) | u8::from(on(b2)) << 1 | u8::from(on(b3)) << 2 | if on(b4) { fourth } else { 0 },
                ..Default::default()
            }
        });
        let controllers = self.pads.frame_pads();
        let first = if run.party.is_some() { 0 } else { run.net.as_ref().filter(|net| net.peer).map_or(usize::from(run.ai[0] && !run.ai[1] && controllers[1].is_none()), network::Network::local) };
        let pads = std::array::from_fn(|i| {
            if i >= 2 + run.guests.len() {
                return Pad::default();
            }
            let mut pad = controllers[i ^ first].unwrap_or_default();
            let title = run.party.as_ref().map_or_else(|| run.game.fighters[i].title(), |p| p.fighter(&run.game, i).title());
            pad.buttons = pad.buttons & !15 | original(title, self.held[i ^ first]);
            kumite_settings::controls::merge(keys[i], pad)
        });
        // (online the match goes on under the menu, without this player's hands)
        run.step_all(if run.menu.is_some() { Default::default() } else { pads })?;
        // the final KO, its replay and result are over: the choice comes back (a match of the command line waits for START)
        if let Some(menu) = self.menu.as_mut().filter(|_| run.game.phase == CrossPhase::Over) {
            let wins = run.party.as_ref().map_or(&run.game.wins[..], |p| &p.wins[..]);
            let best = wins.iter().max().copied().unwrap_or(0);
            let mut first = (0..wins.len()).filter(|&i| wins[i] == best);
            let winner = first.next().filter(|_| first.next().is_none());
            menu.finished(winner);
            self.leave(None);
        }
        Ok(())
    }
}

/// A pad's buttons as the fighter's four commands, each where the fighter's own game has it by default.
fn original(title: Title, pad: u16) -> u8 {
    // square, triangle, cross, circle (X, Y, A, B on an Xbox pad), L1, L2, R1, R2
    let to: [u8; 8] = match title {
        Title::Vf4 => [1, 2, 2, 4, 3, 7, 6, 5],
        Title::Doa2 => [1, 2, 3, 4, 1, 1, 7, 7],
        Title::Doa3 => [4, 1, 8, 2, 4, 4, 4, 4],
        Title::Br1 | Title::Br2 => [2, 0, 4, 8, 1, 0, 1, 0],
        Title::Br3 => [2, 3, 4, 6, 1, 0, 1, 0],
        Title::Mkd => [1, 2, 4, 8, 12, 10, 5, 3],
        Title::Sc2 => [2, 8, 1, 4, 0, 0, 0, 0],
        Title::Tobal2 => [2, 8, 4, 1, 0, 0, 0, 0],
        Title::Ehrgeiz => [2, 4, 8, 1, 9, 0, 9, 0],
        Title::ZeroDivide => [1, 8, 4, 2, 0, 0, 0, 1],
        Title::SfEx3 => [1, 2, 4, 8, 0, 0, 2, 8],
        _ => [1, 2, 4, 8, 0, 0, 0, 0],
    };
    button::ATTACKS.into_iter().chain(button::SHOULDERS).zip(to).filter(|(b, _)| pad & b != 0).fold(0, |all, (_, c)| all | c)
}

#[cfg(target_os = "wasi")]
kumite_sdk::game!(Crossfight);

#[test]
fn a_pad_plays_each_fighter_as_in_the_game_of_origin() {
    let [square, triangle, cross, circle] = button::ATTACKS;
    let [_, _, r1, r2] = button::SHOULDERS;
    assert_eq!([square, triangle, cross, circle, square | cross].map(|b| original(Title::T5, b)), [1, 2, 4, 8, 5]);
    // guard, punch and kick are 1, 2 and 4
    assert_eq!([square, cross, circle, r1].map(|b| original(Title::Vf4, b)), [1, 2, 4, 6]);
    assert_eq!([square, circle, r1].map(|b| original(Title::Br3, b)), [2, 6, 1]);
    assert_eq!([cross, r2].map(|b| original(Title::Mkd, b)), [4, 3]);
}
