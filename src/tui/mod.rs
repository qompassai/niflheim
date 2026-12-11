//! The terminal front end: a second shell over the same engine-
//! independent core the Bevy shell drives. It renders `Game`
//! state as terminal cells and forwards the same intents — the
//! abstract keys, the editor channel, and the IO requests —
//! through the same core paths, including the core's own save
//! functions and path rules. Nothing here mutates game state
//! except through `Game`'s public surface.
//!
//! The loop runs on a fixed tick (~25 ticks/sec): poll input,
//! forward intents, tick the game, service IO (saves on this
//! thread; gate and lantern runs on worker threads, polled back
//! through channels — the Bevy shell's exact recipe), then draw.
//! Animation hangs off the tick count alone (see `anim`), so a
//! frame is a pure function of (game state, tick).

pub mod anim;
pub mod art;
pub mod input;
pub mod labels;
pub mod render;

use std::io::stdout;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use crossterm::event::{self, Event};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use crate::core::SaveError;
use crate::game::{Game, IoRequest, Overlay};
use crate::gate::{GateLimits, GateReport, LanternReport};
use crate::platform;
use crate::state::{Expedition, FoeState};

use input::{InputMode, Intent};

/// The tick's length: ~25 ticks per second.
const TICK_MS: u64 = 40;
/// The fixed step the game advances per tick (the GUI shell
/// clamps its frame delta to 0.05; the TUI's step sits inside).
const TICK_DT: f32 = 0.04;

/// The front end's whole state. Rendering reads it; the loop
/// mutates it; tests construct it directly.
pub struct App {
    /// The game core, driven exactly as the GUI shell drives it.
    pub game: Game,
    /// Ticks since launch — the animation clock.
    pub tick: u64,
    /// The decoded canon art (possibly empty).
    pub art: art::Art,
    /// Text-overlay scroll offset, in lines.
    pub scroll: u16,
    /// The tick at which a FOE most recently fell, for the
    /// dissolve. Decoration only; never saved.
    pub fall_tick: Option<u64>,
    /// Last frame's FOE states, for fall detection.
    foe_watch: [FoeState; 11],
    /// The in-flight gate run's verdict channel.
    gate_rx: Option<Receiver<GateReport>>,
    /// The in-flight lantern run's verdict channel.
    lantern_rx: Option<Receiver<LanternReport>>,
    /// The in-flight snippet run's channel (chamber battle
    /// programme v2): the verdict and the write-in's value.
    snippet_rx: Option<Receiver<crate::gate::SnippetVerdict>>,
    /// The (screen, overlay) the scroll offset belongs to.
    scroll_owner: (
        std::mem::Discriminant<crate::game::Screen>,
        std::mem::Discriminant<Overlay>,
    ),
    /// Set by the quit intent; the loop leaves at the next tick.
    quit: bool,
}

impl App {
    /// A front end over a game, with its art.
    pub fn new(game: Game, art: art::Art) -> App {
        let foe_watch = render::foe_states(&game.expedition);
        let scroll_owner = (
            std::mem::discriminant(&game.screen),
            std::mem::discriminant(&game.overlay),
        );
        App {
            game,
            tick: 0,
            art,
            scroll: 0,
            fall_tick: None,
            foe_watch,
            gate_rx: None,
            lantern_rx: None,
            snippet_rx: None,
            scroll_owner,
            quit: false,
        }
    }

    /// Which input channel the current overlay state selects.
    fn input_mode(&self) -> InputMode {
        match self.game.overlay {
            Overlay::Editor => InputMode::Editor {
                text: self.game.focused_element() == Some(crate::game::El::EditorArea),
            },
            Overlay::Reading(_)
            | Overlay::Log
            | Overlay::Codex
            | Overlay::GateRecord
            | Overlay::Menu => InputMode::TextScroll,
            _ => InputMode::Normal,
        }
    }

    /// Execute one key event's intent against the game.
    pub fn handle_key(&mut self, event: crossterm::event::KeyEvent) {
        match input::map_key(event, self.input_mode()) {
            Intent::GameKey(key) => self.game.key(key),
            Intent::EditorInsert(text) => {
                self.game.editor_insert(&text);
            }
            Intent::EditorBackspace => self.game.editor_backspace(),
            Intent::EditorDelete => self.game.editor_delete(),
            Intent::EditorMove(key, extend) => self.game.editor_move(key, extend),
            Intent::EditorLineEdge(end) => self.game.editor_line_edge(end),
            Intent::EditorSelectAll => self.game.editor_select_all(),
            Intent::ScrollUp(n) => self.scroll = self.scroll.saturating_sub(n),
            Intent::ScrollDown(n) => self.scroll = self.scroll.saturating_add(n),
            Intent::Quit => self.quit = true,
            Intent::None => {}
        }
    }

    /// Perform the game's file and gate requests, mirroring the
    /// Bevy shell's `io_system` step for step: saves are written
    /// atomically through `platform`, loads go through the core's
    /// own `load_json`, and gate/lantern runs execute on worker
    /// threads whose verdicts are polled back here. (The shell's
    /// log lines are the one omission: `log_line` prints to
    /// stdout, which the terminal owns while the TUI runs.)
    pub fn service_io(&mut self) {
        while let Some(request) = self.game.io.take() {
            match request {
                IoRequest::WriteSave { announce } => match self.game.expedition.save_json() {
                    Ok(json) => {
                        let path = platform::save_path();
                        match platform::write_atomic(&path, json.as_bytes()) {
                            Ok(()) => {
                                self.game.save_present = true;
                                if announce {
                                    self.game.on_save_written(json.len());
                                }
                            }
                            Err(error) => {
                                if announce {
                                    self.game.on_save_failed(error.to_string());
                                }
                            }
                        }
                    }
                    Err(error) => {
                        if announce {
                            self.game.on_save_failed(error.message());
                        }
                    }
                },
                IoRequest::ReadSave => {
                    let path = platform::save_path();
                    let result = std::fs::read_to_string(&path)
                        .map_err(|_| SaveError::NotASave)
                        .and_then(|text| Expedition::load_json(&text));
                    self.game.on_load_result(result);
                }
                IoRequest::RunGate {
                    code,
                    floor2,
                    floor3,
                } => {
                    let (sender, receiver) = std::sync::mpsc::channel();
                    self.gate_rx = Some(receiver);
                    let root = platform::gate_scratch_root();
                    std::thread::spawn(move || {
                        let report = if floor3 {
                            crate::gate::run_gate3(&root, &code, &GateLimits::default())
                        } else if floor2 {
                            crate::gate::run_gate2(&root, &code, &GateLimits::default())
                        } else {
                            crate::gate::run_gate(&root, &code, &GateLimits::default())
                        };
                        let _ = sender.send(report);
                    });
                }
                IoRequest::RunSnippet { code, spec } => {
                    let (sender, receiver) = std::sync::mpsc::channel();
                    self.snippet_rx = Some(receiver);
                    let root = platform::gate_scratch_root();
                    std::thread::spawn(move || {
                        let outcome = crate::gate::run_snippet_by_id(
                            &root,
                            &code,
                            &GateLimits::default(),
                            spec,
                        );
                        let _ = sender.send(outcome);
                    });
                }
                IoRequest::RunLantern { kind, code } => {
                    let (sender, receiver) = std::sync::mpsc::channel();
                    self.lantern_rx = Some(receiver);
                    let root = platform::gate_scratch_root();
                    std::thread::spawn(move || {
                        let report = if kind == 0 {
                            crate::gate::run_fmt(&root, &code, &GateLimits::default())
                        } else {
                            crate::gate::run_lint(&root, &code, &GateLimits::default())
                        };
                        let _ = sender.send(report);
                    });
                }
            }
        }
        if let Some(report) = poll_channel(&mut self.lantern_rx) {
            self.game.on_lantern_result(report);
        }
        if let Some(report) = poll_channel(&mut self.gate_rx) {
            self.game.on_gate_result(report);
        }
        if let Some((report, value)) = poll_channel(&mut self.snippet_rx) {
            self.game.on_snippet_result(report, value);
        }
    }

    /// Watch for a FOE fall and start the dissolve. Pure
    /// observation of public state; under reduced motion no
    /// effect is ever started.
    fn watch_foes(&mut self) {
        let now = render::foe_states(&self.game.expedition);
        if !self.game.expedition.settings.reduced_motion {
            for (before, after) in self.foe_watch.iter().zip(now.iter()) {
                if *before != FoeState::Fallen && *after == FoeState::Fallen {
                    self.fall_tick = Some(self.tick);
                }
            }
        }
        self.foe_watch = now;
    }

    /// One tick of the front end: advance the game, service its
    /// IO, and keep the shell's own bookkeeping (scroll owner,
    /// fall watch) current.
    pub fn step(&mut self) {
        self.game.today = platform::today_string();
        self.game.update(TICK_DT);
        self.service_io();
        self.watch_foes();
        let owner = (
            std::mem::discriminant(&self.game.screen),
            std::mem::discriminant(&self.game.overlay),
        );
        if owner != self.scroll_owner {
            self.scroll_owner = owner;
            self.scroll = 0;
        }
        self.tick += 1;
    }

    /// Whether the quit intent has fired.
    pub fn quit_requested(&self) -> bool {
        self.quit
    }

    /// The run loop: draw, drain input, step — until quit.
    fn run(
        &mut self,
        terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    ) -> std::io::Result<()> {
        loop {
            terminal.draw(|frame| render::draw(frame, self))?;
            if self.quit {
                return Ok(());
            }
            if event::poll(Duration::from_millis(TICK_MS))? {
                loop {
                    match event::read()? {
                        Event::Key(key) => self.handle_key(key),
                        Event::Resize(_, _) => self.art.clear_cache(),
                        _ => {}
                    }
                    if self.quit || !event::poll(Duration::ZERO)? {
                        break;
                    }
                }
            }
            if self.quit {
                return Ok(());
            }
            self.step();
        }
    }
}

/// Take a finished verdict off a worker channel, if one has
/// landed. A disconnected channel (a worker died) clears the
/// slot instead of polling a corpse forever.
fn poll_channel<T>(slot: &mut Option<Receiver<T>>) -> Option<T> {
    let receiver = slot.as_ref()?;
    match receiver.try_recv() {
        Ok(report) => {
            *slot = None;
            Some(report)
        }
        Err(TryRecvError::Disconnected) => {
            *slot = None;
            None
        }
        Err(TryRecvError::Empty) => None,
    }
}

/// Run the terminal front end: build the game as the GUI shell
/// builds it (save presence and the date from `platform`), load
/// the canon art, and serve the loop on the alternate screen.
/// The terminal is restored on every exit path, panic included.
pub fn run_app() {
    let mut game = Game::new();
    game.save_present = platform::save_path().exists();
    game.today = platform::today_string();
    let truecolor = art::detect_truecolor();
    let art = match art::art_dir() {
        Some(dir) => art::Art::load(&dir, truecolor),
        None => art::Art::none(truecolor),
    };
    let mut app = App::new(game, art);

    // Restore the terminal if the loop panics: a raw-mode corpse
    // helps no one.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(stdout(), LeaveAlternateScreen);
        hook(info);
    }));

    let result = serve(&mut app);
    let _ = disable_raw_mode();
    let _ = execute!(stdout(), LeaveAlternateScreen);
    if let Err(error) = result {
        eprintln!("niflheim-tui: {error}");
        std::process::exit(1);
    }
}

/// The terminal session itself: raw mode, alternate screen, loop.
fn serve(app: &mut App) -> std::io::Result<()> {
    enable_raw_mode()?;
    let mut out = stdout();
    execute!(out, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(out);
    let mut terminal = Terminal::new(backend)?;
    let result = app.run(&mut terminal);
    terminal.show_cursor()?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{El, Key, Screen};

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("niflheim-tui-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    /// Validation (hard gate): a save the TUI's servicing writes
    /// loads back through the core's own load path, byte for
    /// byte, and a core-written save is one the TUI reads.
    ///
    /// The save path comes from the environment
    /// (`NIFLHEIM_SAVE_PATH`), and the crate forbids `unsafe`, so
    /// the body runs in a child copy of this test binary with the
    /// variable set by the parent through `Command::env`.
    #[test]
    fn tui_serviced_save_round_trips_through_the_core() {
        if std::env::var_os("NIFLHEIM_TUI_SAVE_CHILD").is_none() {
            // Parent: re-run just this test in a child with the
            // save path pointed at a scratch directory.
            let dir = temp_dir("save-compat");
            let path = dir.join("niflheim-save.json");
            let exe = std::env::current_exe().expect("test binary");
            let status = std::process::Command::new(exe)
                .args([
                    "--exact",
                    "tui::tests::tui_serviced_save_round_trips_through_the_core",
                    "--test-threads=1",
                ])
                .env("NIFLHEIM_TUI_SAVE_CHILD", "1")
                .env("NIFLHEIM_SAVE_PATH", &path)
                .status()
                .expect("child test runs");
            assert!(status.success(), "the child round trip failed");
            assert!(path.exists(), "the child wrote the save");
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        // Child: the environment already names the save path.
        let path = platform::save_path();
        let mut app = App::new(Game::new(), art::Art::none(false));
        app.game.begin();
        assert!(
            matches!(app.game.io, Some(IoRequest::WriteSave { .. })),
            "beginning files an autosave"
        );
        app.service_io();
        assert!(path.exists(), "the TUI's servicing wrote the save");
        let text = std::fs::read_to_string(&path).expect("save reads");
        let loaded = Expedition::load_json(&text).expect("the core loads the TUI-written save");
        assert_eq!(
            loaded.save_json().expect("re-serialise"),
            text,
            "the round trip is byte-identical"
        );
        // The other direction: the core writes, the TUI reads.
        let mut other = App::new(Game::new(), art::Art::none(false));
        other.game.io = Some(IoRequest::ReadSave);
        other.service_io();
        assert_eq!(
            other.game.screen,
            Screen::Hub,
            "the load resumes at the hub"
        );
        assert_eq!(
            other.game.expedition.save_json().expect("re-serialise"),
            text,
            "the TUI read back the same expedition"
        );
    }

    /// Validation: the whole opening — title to hub to first
    /// chamber — is reachable by keyboard alone, through the
    /// core's own focus machinery.
    #[test]
    fn keyboard_alone_reaches_the_first_chamber() {
        let mut game = Game::new();
        game.save_present = false;
        focus_to(&mut game, El::Begin);
        game.key(Key::Confirm);
        assert_eq!(game.screen, Screen::Hub);
        focus_to(&mut game, El::DoorChamber(0));
        game.key(Key::Confirm);
        // The first chamber is held: its door opens the
        // battle scene (PROGRAMME.md §13).
        assert_eq!(game.screen, Screen::Battle);
    }

    /// Cycle the core's focus until `target` holds it.
    fn focus_to(game: &mut Game, target: El) {
        for _ in 0..256 {
            if game.focused_element() == Some(target) {
                return;
            }
            game.key(Key::Tab);
        }
        panic!("{target:?} never took focus on {:?}", game.screen);
    }

    /// Validation: the TUI services a real gate run end to end —
    /// the request leaves through the IO slot, a worker thread
    /// runs cargo, and the verdict lands back in the game. (The
    /// gate's scratch root is the platform default; the runner
    /// removes its project when the run ends.)
    #[test]
    fn tui_services_a_real_gate_run() {
        let mut app = App::new(Game::new(), art::Art::none(false));
        app.game.begin();
        app.game.io = None; // the begin autosave is not under test
        app.game.screen = Screen::Foe;
        app.game.overlay = Overlay::Editor;
        app.game.expedition.editor_code = crate::content::GATE_SCAFFOLD.to_string();
        app.game.activate(El::RunGate);
        assert!(app.game.gate_running, "the filing starts the run");
        // Service until the verdict lands (the unfinished
        // scaffold fails its gate — the pipeline is what is
        // under test, and a verdict either way proves it).
        let deadline = std::time::Instant::now() + Duration::from_secs(240);
        while app.game.gate_running {
            assert!(
                std::time::Instant::now() < deadline,
                "the gate verdict never landed"
            );
            app.service_io();
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            app.game.gate_record().is_some(),
            "the verdict stands in the record"
        );
        assert!(
            !app.game.gate_detail.is_empty(),
            "the record holds the suite's own words"
        );
    }

    /// The text captures the Owner reviews: title, hub, chamber,
    /// codex — rendered at a fixed tick on a 120×40 backend and
    /// written to `NIFLHEIM_CAPTURE_DIR`. Ignored in the suite;
    /// run explicitly when cutting a build.
    #[test]
    #[ignore = "capture generator: run with NIFLHEIM_CAPTURE_DIR set"]
    fn capture_screens() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let out_dir = std::env::var("NIFLHEIM_CAPTURE_DIR")
            .unwrap_or_else(|_| "/tmp/niflheim-tui-shots".to_string());
        std::fs::create_dir_all(&out_dir).expect("capture dir");
        let art = match art::art_dir() {
            Some(dir) => art::Art::load(&dir, false),
            None => art::Art::none(false),
        };
        let snap = |app: &mut App| -> String {
            let backend = TestBackend::new(120, 40);
            let mut terminal = Terminal::new(backend).expect("terminal");
            terminal
                .draw(|frame| render::draw(frame, app))
                .expect("draw");
            let buf = terminal.backend().buffer();
            let mut text = String::new();
            for y in 0..40 {
                for x in 0..120 {
                    text.push_str(buf[(x, y)].symbol());
                }
                text.push('\n');
            }
            text
        };
        // Title at a fixed tick, with the canon art loaded.
        let title_art = match art::art_dir() {
            Some(dir) => art::Art::load(&dir, false),
            None => art::Art::none(false),
        };
        let mut app = App::new(Game::new(), title_art);
        app.game.save_present = true;
        app.tick = 120;
        std::fs::write(format!("{out_dir}/title.txt"), snap(&mut app)).expect("title capture");
        // Hub.
        let mut app = App::new(Game::new(), art);
        app.game.begin();
        app.game.io = None;
        app.tick = 120;
        std::fs::write(format!("{out_dir}/hub.txt"), snap(&mut app)).expect("hub capture");
        // Chamber 1.
        app.game.activate(El::DoorChamber(0));
        std::fs::write(format!("{out_dir}/chamber.txt"), snap(&mut app)).expect("chamber capture");
        // Codex, from the earned fixture.
        let mut app = App::new(Game::new(), art::Art::none(false));
        let fixture = include_str!("../../tests/fixtures/floor7-earned.json");
        app.game.on_load_result(Expedition::load_json(fixture));
        app.game.key(Key::Codex);
        std::fs::write(format!("{out_dir}/codex.txt"), snap(&mut app)).expect("codex capture");
    }
}
