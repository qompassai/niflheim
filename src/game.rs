//! The engine-independent game: screens, overlays, input, layout,
//! and every interaction rule that is not the state machine itself.
//!
//! The shell translates native input into this module's calls
//! (pointer, abstract keys, editor keys), draws from [`layout`],
//! and services [`Game::io`] — the game's only requests to the
//! outside world (save reads/writes, gate runs). Because the rules
//! live here and not in the shell, the same game can be driven by
//! any shell, and its playthrough can be scripted end to end.

use crate::content::{self, CHAMBERS, FOE_CHALLENGE};
use crate::core::SaveError;
use crate::gate::GateReport;
use crate::puzzles;
use crate::state::{ChamberState, Expedition, FoeState, StrikePhase};

/// The design stage's width, in design units.
pub const DESIGN_W: f32 = 1280.0;
/// The design stage's height, in design units.
pub const DESIGN_H: f32 = 800.0;
/// Room grid columns.
pub const ROOM_COLS: i32 = 12;
/// Room grid rows.
pub const ROOM_ROWS: i32 = 9;
/// Room cell size, in design units.
pub const CELL: f32 = 62.0;
/// Room grid origin x.
pub const GRID_X: f32 = 24.0;
/// Room grid origin y.
pub const GRID_Y: f32 = 84.0;
/// Token speed, design units per second.
const MOVE_SPEED: f32 = 460.0;
/// Seconds per cell step under reduced motion.
const STEP_SECONDS: f32 = 0.14;
/// Seconds of display time per combat beat (D-1535). The
/// cadence is presentation; the integer tick it produces is
/// the state.
const BEAT_SECONDS: f32 = 0.5;
/// Editor lines shown at once.
pub const EDITOR_VISIBLE_LINES: usize = 26;

/// A rectangle in design coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub w: f32,
    /// Height.
    pub h: f32,
}

impl Rect {
    /// A rectangle from parts.
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// Horizontal centre.
    pub fn cx(self) -> f32 {
        self.x + self.w / 2.0
    }

    /// Vertical centre.
    pub fn cy(self) -> f32 {
        self.y + self.h / 2.0
    }

    /// Whether the point is inside (edges included).
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

/// The room cell's rectangle.
pub fn cell_rect(cx: i32, cy: i32) -> Rect {
    Rect::new(
        GRID_X + cx as f32 * CELL,
        GRID_Y + cy as f32 * CELL,
        CELL,
        CELL,
    )
}

/// Fixed layout rectangles.
pub mod rects {
    use super::Rect;

    /// The menu trigger: a small dark chip at the frame's
    /// top-left, where the header's title stood (shell UI rung,
    /// 2026-11-18: the cream header band is gone; the pop-up
    /// menu it opens carries everything the band carried).
    pub const MENU_TRIGGER: Rect = Rect::new(16.0, 12.0, 110.0, 40.0);

    /// Menu item `index` on the Floor 1 hub: a strip across the
    /// top of the dimmed room, above the guide's content.
    pub fn menu_strip(index: usize) -> Rect {
        Rect::new(254.0 + index as f32 * 140.0, 30.0, 128.0, 40.0)
    }

    /// Menu item `index` on any other screen: a column of rows
    /// centred in the frame.
    pub fn menu_row(index: usize) -> Rect {
        Rect::new(490.0, 216.0 + index as f32 * 48.0, 300.0, 42.0)
    }
    /// The room.
    pub const ROOM: Rect = Rect::new(16.0, 76.0, 760.0, 588.0);
    /// The side panel.
    pub const PANEL: Rect = Rect::new(792.0, 76.0, 472.0, 588.0);
    /// The proof slot (kept slot, for Chamber 4).
    pub const SLOT: Rect = Rect::new(808.0, 128.0, 440.0, 56.0);
    /// Chamber 4's second slot (restored).
    pub const SLOT2: Rect = Rect::new(808.0, 188.0, 440.0, 40.0);
    /// The strike seal's bounding square.
    pub const SEAL: Rect = Rect::new(990.0, 514.0, 76.0, 76.0);
    /// Strike confirmation.
    pub const SEAL_CONFIRM: Rect = Rect::new(808.0, 604.0, 200.0, 40.0);
    /// Strike stand-down.
    pub const SEAL_CANCEL: Rect = Rect::new(1016.0, 604.0, 200.0, 40.0);
    /// Title panel.
    pub const TITLE_PANEL: Rect = Rect::new(340.0, 110.0, 600.0, 580.0);
    /// Title: begin.
    pub const BEGIN: Rect = Rect::new(490.0, 396.0, 300.0, 48.0);
    /// Title: continue.
    pub const CONTINUE: Rect = Rect::new(490.0, 460.0, 300.0, 48.0);
    /// Reading overlay panel.
    pub const READING: Rect = Rect::new(230.0, 84.0, 820.0, 632.0);
    /// Reading overlay: text scale cycle.
    pub const READING_SCALE: Rect = Rect::new(690.0, 100.0, 200.0, 44.0);
    /// Overlay close button (reading-shaped overlays).
    pub const OVERLAY_CLOSE: Rect = Rect::new(906.0, 100.0, 120.0, 44.0);
    /// Map overlay panel.
    pub const MAP_PANEL: Rect = Rect::new(24.0, 72.0, 1232.0, 656.0);
    /// Map overlay close.
    pub const MAP_CLOSE: Rect = Rect::new(1176.0, 84.0, 56.0, 44.0);
    /// Pause overlay panel.
    pub const PAUSE_PANEL: Rect = Rect::new(390.0, 110.0, 500.0, 560.0);
    /// Editor overlay panel.
    pub const EDITOR_PANEL: Rect = Rect::new(40.0, 48.0, 1200.0, 704.0);
    /// Editor text area.
    pub const EDITOR_AREA: Rect = Rect::new(64.0, 118.0, 1152.0, 520.0);
    /// Editor: run the gate.
    pub const RUN_GATE: Rect = Rect::new(64.0, 660.0, 230.0, 44.0);
    /// Editor: reset the proof (restore the scaffold).
    pub const RESET_PROOF: Rect = Rect::new(310.0, 660.0, 230.0, 44.0);
    /// Editor: open the gate record.
    pub const GATE_RECORD_BTN: Rect = Rect::new(556.0, 660.0, 230.0, 44.0);
    /// Editor: close.
    pub const EDITOR_CLOSE: Rect = Rect::new(1002.0, 660.0, 214.0, 44.0);
    /// Hint reading: climb one rung deeper.
    pub const HINT_DEEPER: Rect = Rect::new(262.0, 648.0, 280.0, 44.0);
    /// Chamber/FOE panel: reset this challenge's proof.
    pub const RESET_BTN: Rect = Rect::new(1096.0, 80.0, 152.0, 30.0);

    /// Pause/settings row `index`.
    pub fn setting(index: usize) -> Rect {
        Rect::new(415.0, 196.0 + index as f32 * 58.0, 450.0, 46.0)
    }

    /// Title settings-strip button `index` (0 scale, 1 contrast, 2 motion).
    pub fn title_setting(index: usize) -> Rect {
        Rect::new(382.0 + index as f32 * 172.0, 560.0, 164.0, 42.0)
    }
}

/// The top-level screens.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Screen {
    /// The title.
    Title,
    /// Floor 1's hub: camp, doors, stairs.
    Hub,
    /// A chamber, by index (0–4).
    Chamber(usize),
    /// The FOE's chamber.
    Foe,
    /// The chamber battle scene (chamber battle programme
    /// v2.1, PROGRAMME.md §13): a held chamber's encounter,
    /// fought as its own mode — party and monsters as figures
    /// on a dedicated scene, entered from the chamber door and
    /// left on victory, withdraw, or a driven-back party.
    Battle,
    /// Floor 2's FOE chamber: the admission desk.
    Floor2Foe,
    /// Floor 2's hub: grounds, doors, roster.
    Floor2Hub,
    /// A Floor 2 chamber, by index (0–4).
    Floor2Chamber(usize),
    /// Floor 3's hub: the release office.
    Floor3Hub,
    /// Floor 4's hub: the Foundation Galleries.
    Floor4Hub,
    /// A Floor 4 chamber.
    Floor4Chamber(usize),
    /// A Floor 3 chamber, by index (0–4).
    Floor3Chamber(usize),
    /// Floor 3's FOE: the Gatehouse Release.
    Floor3Foe,
    /// Floor 4's FOE: the Crooked Foundation.
    Floor4Foe,
    /// Floor 5's hub: the Veilworks.
    Floor5Hub,
    /// A Floor 5 chamber, by index (0-4).
    Floor5Chamber(usize),
    /// Floor 5's FOE: the Thing Behind the Veil.
    Floor5Foe,
    /// Floor 6's hub: the Lockheart.
    Floor6Hub,
    /// A Floor 6 chamber, by index (0-4).
    Floor6Chamber(usize),
    /// Floor 6's FOE: the Heart Locked Twice.
    Floor6Foe,
    /// Floor 7's hub: the Loom of Many Hands.
    Floor7Hub,
    Floor8Hub,
    Floor9Hub,
    Floor9Foe,
    Floor9Chamber(usize),
    Floor10Hub,
    Floor11Hub,
    Floor11Chamber(usize),
    Floor11Foe,
    Floor12Hub,
    Floor12Chamber(usize),
    Floor12Foe,
    Floor10Foe,
    Floor10Chamber(usize),
    /// A Floor 7 chamber, by index (0-4).
    Floor7Chamber(usize),
    Floor8Chamber(usize),
    /// Floor 7's FOE: the Standing Seamstress.
    Floor7Foe,
    Floor8Foe,
}

/// What a reading overlay is showing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadingKind {
    /// The chamber's (or FOE's) carved rule.
    Inscription,
    /// The mechanism demonstrated, replayable.
    Demonstration,
    /// One rung of the hint ladder.
    Hint,
    /// The stairs gate's clauses.
    Stairs,
    /// The floor inscription at the camp stone.
    FloorIntro,
    /// The FOE's master plan, raw.
    MasterPlan,
}

/// The overlays, above any screen.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Overlay {
    /// No overlay.
    None,
    /// A reading view.
    Reading(ReadingKind),
    /// The Ferronia chart.
    Map,
    /// The expedition log.
    Log,
    /// Pause & settings.
    Pause,
    /// The Principle Codex and the pack.
    Codex,
    /// The editor: the Interner's Hoard draft.
    Editor,
    /// The gate record: the last verdict in full.
    GateRecord,
    /// The pop-up menu (scene R3-S6's Guide, generalised by
    /// the shell UI rung, 2026-11-18): the one player-triggered
    /// surface that carries what the cream header band, the
    /// bottom bar and the guide plate carried — the place, the
    /// status, the way to Floor/Map/Log/Codex/Pause, the
    /// screen's verbs, and on the Floor 1 hub the Lending
    /// Vaults' guide content (chambers, the Hoard, the stairs
    /// clauses, the chart dock).
    Menu,
}

/// The bottom-bar verbs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Verb {
    /// Look closely at the room's subject.
    Examine,
    /// Read the carved text.
    Read,
    /// File the chamber's proof.
    Prove,
    /// Enumerate a plan into a census (FOE).
    Enumerate,
    /// Exhibit the proof's key item (FOE).
    Exhibit,
    /// Climb the hint ladder.
    Hint,
    /// Open the map.
    Map,
}

impl Verb {
    /// The chip's label.
    pub fn label(self) -> &'static str {
        match self {
            Verb::Examine => "Examine · E",
            Verb::Read => "Read · R",
            Verb::Prove => "Prove · X",
            Verb::Enumerate => "Enumerate · N",
            Verb::Exhibit => "Exhibit · X",
            Verb::Hint => "Hint · H",
            Verb::Map => "Map · M",
        }
    }
}

/// An interactive element. Layout produces these with rectangles;
/// pointer and keyboard both activate them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HourAction {
    Page(u8),
    Exhibit(u8),
    Pressure,
    Select(u8),
    Read,
    Predict(u8),
    Identify,
    Policy,
    Card(u8),
    SignalSeal,
    SignalGeneration,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum El {
    /// Title: begin a fresh expedition.
    Begin,
    /// Title: continue from the save.
    Continue,
    /// A settings row (pause) or strip button (title), by index.
    Setting(usize),
    /// Menu row: to the floor hub.
    TabFloor,
    /// Menu row: the map.
    TabMap,
    /// Menu row: the log.
    TabLog,
    /// Menu row: the codex.
    TabCodex,
    /// The standing menu trigger: a dark chip in the frame's
    /// top-left corner (shell UI rung, 2026-11-18). It replaced
    /// the header band's tabs; the tabs themselves live on as
    /// rows inside the menu it opens.
    TabMenu,
    /// Menu row: pause.
    PauseBtn,
    /// Hub: a chamber door, by index.
    DoorChamber(u8),
    /// Hub: the FOE's door.
    DoorFoe,
    /// Floor 2 hub: the FOE's door.
    DoorFoe2,
    /// Hub: the stairs door.
    DoorStairs,
    /// Hub: the Floor 2 door.
    DoorFloor2,
    /// Floor 2 hub: the Floor 3 door.
    DoorFloor3,
    /// Floor 3 hub: a chamber door, by index.
    Floor3Door(u8),
    /// The door to Floor 4, on Floor 1's hub.
    DoorFloor4,
    /// A Floor 4 chamber door.
    Floor4Door(u8),
    /// The door to Floor 5, on Floor 4's hub.
    DoorFloor5,
    /// A Floor 5 chamber door.
    Floor5Door(u8),
    /// The door to Floor 6, on Floor 5's hub.
    DoorFloor6,
    /// A Floor 6 chamber door.
    Floor6Door(u8),
    /// The door to Floor 7, on Floor 5's hub.
    DoorFloor7,
    DoorFloor8,
    DoorFloor9,
    DoorFloor10,
    DoorFloor11,
    DoorFloor12,
    Floor11Door(u8),
    Floor12Door(u8),
    F11Return,
    F11Watch,
    F12Return,
    F12Watch,
    F12Audit(u8),
    F12Judge,
    F12Port,
    F12Boot(u8),
    F12Panic,
    F12Op(u8),
    F12Twin,
    F12NameClass(u8),
    F12Beat(u8),
    F12Road(u8),
    F12Compare,
    F12Foe(CellAction),
    F11ReadPage(u8),
    F11Prediction(u8),
    F11Verdict(u8),
    F11Judge,
    F11Mark(u8, u8),
    F11Capture(u8),
    F11Derive(u8),
    F11ErrorLine,
    F11ErrorReason,
    F11Gentle,
    F11Match(u8),
    F11Panic,
    Floor9Door(u8),
    Floor10Door(u8),
    F9Return,
    F10Return,
    F10Watch,
    F10Cross(u8),
    F10Layout(u8),
    F10Offset(u8),
    F10Twin,
    F10Judge,
    F10Outcome(u8),
    F10Price,
    F10Term(u8),
    F10Regenerate,
    F10Wrap(u8),
    F10Foe(TreatyAction),
    F11Foe(RuneAction),
    F9Prediction(u8, u8),
    F9Slot(u8),
    F9Next(u8),
    F9Judge,
    F9Watch,
    F9Probe(u8),
    F9FloodCost,
    F9Place,
    F9Flood,
    F9StewardPrediction,
    F9StewardRun,
    F9StewardCycle,
    F9StewardName,
    F9Block(u8),
    F9Suite,
    F9LastMile,
    F9Find,
    DoorFoe9,
    DoorFoe10,
    DoorFoe11,
    DoorFoe12,
    F9Foe(HoardAction),
    /// A Floor 7 chamber door.
    Floor7Door(u8),
    Floor8Door(u8),
    F8Poll(u8),
    F8Ring,
    DoorFoe8,
    F8Return,
    F8Ledger(u8),
    F8LedgerRead(u8),
    F8Foe(HourAction),
    F8Part(u8),
    F8Trial,
    F8Predict(u8),
    F8ReadEvent(u8),
    F8Judge,
    F8Pin,
    F8Move,
    /// Floor 2 hub: a chamber door, by index.
    Floor2Door(u8),
    /// Floor 2 hub: collapse or expand a roster group, by index.
    RosterToggle(u8),
    /// Floor 2 Chamber 1: watch both beasts perform the call.
    F2Watch,
    /// Floor 3 chambers: read the desk's charter.
    F3Watch,
    /// Floor 4: read the chamber's charter (the watch).
    F4Watch,
    /// Floor 5: watch the demonstration.
    F5Watch,
    /// Floor 6: watch the demonstration.
    F6Watch,
    /// Floor 7: watch the demonstration.
    F7Watch,
    F8Watch,
    /// Floor 7 Chamber 1: cycle one thread's join slot.
    F7JoinCycle(u8),
    /// Floor 7 Chamber 1: call the scope judge.
    F7ScopeJudge,
    /// Floor 7 Chamber 2: cycle one tool's seal.
    F7SealCycle(u8),
    /// Floor 7 Chamber 2: call the border judge.
    F7SealJudge,
    /// Floor 7 Chamber 3: chalk or un-chalk one edge.
    F7EdgeToggle(u8),
    /// Floor 7 Chamber 3: mark the next claim weakened.
    F7WeakCycle,
    /// Floor 7 Chamber 3: carry the stale tide's witness.
    F7StaleWitness,
    /// Floor 7 Chamber 3: call the wall's grade.
    F7WallGrade,
    /// Floor 7 Chamber 4: cycle one step's foretelling.
    F7PredictCycle(u8),
    /// Floor 7 Chamber 4: call the referee.
    F7ArcJudge,
    /// Floor 6 Chamber 1: walk one operation of the day.
    F6DayOp(u8),
    /// Floor 6 Chamber 2: make one call on the brazier.
    F6BrazierCall(u8),
    /// Floor 6 Chamber 3: raise the spin bound.
    F6BoundUp,
    /// Floor 6 Chamber 3: lower the spin bound.
    F6BoundDown,
    /// Floor 6 Chamber 3: run the heart at its bound.
    F6SpinRun,
    /// Floor 6 Chamber 3: cycle one claim's annotation.
    F6Annotate(u8),
    /// Floor 6 Chamber 4: count one more state of a class.
    F6CensusCycle(u8),
    /// Floor 6 Chamber 4: submit the census to the slate.
    F6CensusSubmit,
    /// Floor 6 Chamber 5: house one datum in the next kind.
    F6Choose(u8),
    /// Floor 6 Chamber 5: write one datum's door sentence.
    F6Invariant(u8),
    /// Floor 6's hub: the FOE's door.
    DoorFoe6,
    /// Floor 7's hub: the FOE's door.
    DoorFoe7,
    /// Floor 7 Chamber 5: cycle one history's verdict.
    F7VerdictCycle(u8),
    /// Floor 7 Chamber 5: cycle the named witness pair.
    F7WitnessCycle,
    /// The FOE: show one of the Seamstress's exhibits.
    F7Exhibit(u8),
    /// The FOE: draw one waits-for edge.
    F7FoeEdge(u8),
    /// The FOE: walk one stated load on the queue.
    F7Load(u8),
    /// The FOE: show the at-capacity exhibit.
    F7Pressure,
    /// The FOE: cycle one claimable's posted rank.
    F7OrderCycle(u8),
    /// The FOE: exhibit one sight of the staff.
    F6Exhibit(u8),
    /// The FOE: walk one of the loom's four cases.
    F6Loom(u8),
    /// The FOE: cycle one line of the staff's card.
    F6FoeCard(u8),
    /// Floor 5 Chamber 1: read one step's card.
    F5Card(u8),
    /// Floor 5 Chamber 1: walk the next step.
    F5Walk,
    /// Floor 5 Chamber 1: refuse the next step by name.
    F5RefuseStep,
    /// Floor 5 Chamber 2: cycle one placard's call.
    F5Placard(u8),
    /// Floor 5 Chamber 2: call the referee.
    F5Judge,
    /// Floor 5 Chamber 2: cycle one miss's annotation.
    F5Annotate(u8),
    /// Floor 5 Chamber 3: cycle one line of one tool's card.
    F5CardLine(u8, u8),
    /// Floor 5 Chamber 4: move the seam one word left.
    F5SplitDown,
    /// Floor 5 Chamber 4: move the seam one word right.
    F5SplitUp,
    /// Floor 5 Chamber 4: saw the seam at the chosen split.
    F5Seam,
    /// Floor 5 Chamber 4: reach past a half's end.
    F5Reach,
    /// Floor 5 Chamber 4: work both halves at once.
    F5WorkHalves,
    /// Floor 5 Chamber 4: drop the left half.
    F5DropLeft,
    /// Floor 5 Chamber 4: drop the right half.
    F5DropRight,
    /// Chamber 5: pass the lens over one station.
    F5Lens(u8),
    /// Chamber 5: cycle one station's verdict.
    F5Verdict(u8),
    /// Chamber 5: cycle one faulted station's card.
    F5FixCard(u8),
    /// The FOE: exhibit one sight of the trace.
    F5Exhibit(u8),
    /// The FOE: walk one of the referee's five cases.
    F5Case(u8),
    /// The FOE: cycle one line of the beam's rewritten card.
    F5FoeCard(u8),
    /// Floor 5's hub: the FOE's door.
    DoorFoe5,
    /// Floor 4 Chamber 1: put this stone on the slate.
    F4Stone(u8),
    /// Floor 4 Chamber 1: step the slate's size down.
    F4SizeDown,
    /// Floor 4 Chamber 1: step the slate's size up.
    F4SizeUp,
    /// Floor 4 Chamber 1: step the slate's alignment down.
    F4AlignDown,
    /// Floor 4 Chamber 1: step the slate's alignment up.
    F4AlignUp,
    /// Floor 4 Chamber 1: drop the plumb line.
    F4DropLine,
    /// Floor 4 Chamber 1: cycle the surprise's annotation.
    F4Annotate,
    /// Floor 4 Chamber 2: seat this stone next in the wall.
    F4Seat(u8),
    /// Floor 4 Chamber 2: clear the wall back to the bench.
    F4WallReset,
    /// Floor 4 Chamber 3: cycle one crest's cut.
    F4Crest(u8),
    /// Floor 4 Chamber 3: let the line measure one crest's cut.
    F4CrestProve(u8),
    /// Floor 4 Chamber 4: seat one stone next in the treaty wall.
    F4TreatySeat(u8),
    /// Floor 4 Chamber 4: take the treaty wall down.
    F4TreatyReset,
    /// Floor 4 Chamber 4: drop the line on the treaty wall.
    F4TreatyProve,
    /// Floor 4 Chamber 4: raise the book's final promise.
    F4PromiseUp,
    /// Floor 4 Chamber 4: lower the book's final promise.
    F4PromiseDown,
    /// Floor 4 Chamber 5: cycle one hollow stone's filling.
    F4Fill(u8),
    /// Floor 4 Chamber 5: cycle one hollow stone's tag.
    F4Tag(u8),
    /// Floor 4 Chamber 5: read one hollow stone as tagged.
    F4Read(u8),
    /// Floor 4 Chamber 5: fill one cell of the blank stone.
    F4Cell(u8),
    /// Floor 4 Chamber 5: use the blank stone.
    F4UseBlank,
    /// Floor 4's FOE: take the dimension book down.
    F4BookTake,
    /// Floor 4's FOE: drop the line on one book entry.
    F4Measure(u8),
    /// Floor 4's FOE: exhibit one entry beside its truth.
    F4Exhibit(u8),
    /// Floor 4's FOE: seat one foreign stone in the re-cut.
    F4ForeignSeat(u8),
    /// Floor 4's FOE: take the foreign set down.
    F4ForeignReset,
    /// Floor 4's FOE: drop the line on the foreign set.
    F4ForeignProve,
    /// Floor 4's FOE: seat one free stone in the re-cut.
    F4FreeSeat(u8),
    /// Floor 4's FOE: take the free set down.
    F4FreeReset,
    /// Floor 4's FOE: drop the line on the free set.
    F4FreeProve,
    /// Floor 3 Chamber 1: cycle one report's pair, by report.
    F3Pair(u8),
    /// Floor 3 Chamber 2: cycle one station's setting, by slot
    /// (0 portioner, 1 joiner, 2 gate).
    F3Station(u8),
    /// Floor 3 Chamber 3: cycle one ledger entry's verdict.
    F3Shout(u8),
    /// Floor 3 Chamber 3: cycle one entry's invariant.
    F3Invariant(u8),
    /// Floor 3 Chamber 4: work one slip (slip, action:
    /// 0 advance, 1 seal, 2 return).
    F3Slip(u8, u8),
    /// Floor 3 hub: the FOE's door.
    DoorFoe3,
    /// Floor 4 hub: the FOE's door.
    DoorFoe4,
    /// Floor 3 Chamber 5: cycle one line's verdict, by item.
    F3Check(u8),
    /// Floor 3 Chamber 5: cycle the set-aside line's reason.
    F3NaReason,
    /// Floor 3 Chamber 5: cycle the oldest-road stamp.
    F3Msrv,
    /// Floor 3 Chamber 5 and the Release: perform the rite's
    /// next act.
    F3Rite,
    /// The Release: take up the log-slate.
    F3SlateTake,
    /// The Release: cycle one slate entry's verdict.
    F3SlateEntry(u8),
    /// The Release: reconcile the slate.
    F3Reconcile,
    /// The Release: cycle the stamp.
    F3Stamp,
    /// The Release: light a lantern (0 format, 1 lint).
    F3Lantern(u8),
    /// Floor 2 Chamber 1: strike a charter candidate, by index.
    F2Charter(u8),
    /// Floor 2 Chamber 1: name the blind run's body, by performer index.
    F2RunChoice(u8),
    /// Floor 2 Chamber 2: toggle one sigil in one service's bound
    /// (service index, sigil bit index).
    F2BoundToggle(u8, u8),
    /// Floor 2 Chamber 3: run both kennels' deliveries.
    F2RunDeliveries,
    /// Floor 2 Chamber 3: name the contorted errand, by index.
    F2Errand(u8),
    /// Floor 2 Chamber 3: name the kennel that runs it naturally.
    F2Kennel(u8),
    /// Floor 2 Chamber 4: drive the Dawn Round through the Wide Door.
    F2DriveRound,
    /// Floor 2 Chamber 4: name one barred beast's bar (the barred
    /// beast's position in book order, the bar's label index).
    F2BarLabel(u8, u8),
    /// Floor 2 Chamber 5: take one joining route, by index.
    F2Route(u8),
    /// Floor 2 Chamber 5: hold to one reading of the collision, by index.
    F2Reading(u8),
    /// Floor 2 Chamber 5: the panel's sub-view (0 joining, 1 collision).
    F2PanelTab(u8),
    /// Floor 2 hub: act on one of the Herald's letters, by index.
    F2HeraldAct(u8),
    /// Floor 2 FOE: exhibit one admission's sigils, by audit row.
    F2FoeExhibit(u8),
    /// Floor 2 FOE: name one admission as the disagreement, by
    /// audit row.
    F2FoeName(u8),
    /// Floor 2 FOE: calibrate the Lens against the lit brazier.
    F2FoeCalibrate,
    /// Hub: the camp stone.
    CampStone,
    /// The room's subject (desk / engine / chart).
    Desk,
    /// The inscription stone.
    Stone,
    /// A bottom-bar verb chip.
    Chip(Verb),
    /// The strike seal.
    Seal,
    /// Confirm an armed strike.
    SealConfirm,
    /// Stand an armed strike down.
    SealCancel,
    /// C1: toggle a porter for an item (item, porter).
    HolderToggle(u8, u8),
    /// C1: the panel's sub-view (0 packing, 1 toll).
    PanelTab(u8),
    /// C1: file a toll candidate.
    TollChoice(u8),
    /// C2: cycle a person's block.
    PickToggle(u8),
    /// C3: step a lease field (lease, field 0=start/1=end, dir).
    LeaseStep(u8, u8, i8),
    /// C4: run the delivery.
    RunDelivery,
    /// C4: toggle committing the second room.
    CommitToggle,
    /// C4: select a record card.
    RecordCard(u8),
    /// C4: exhibit the selected record into a slot (0 kept, 1 restored).
    ProofSlot(u8),
    /// C5: cycle a placard's judgement.
    JudgeToggle(u8),
    /// C5: previous placard page.
    PagePrev,
    /// C5: next placard page.
    PageNext,
    /// FOE: verify a census row.
    VerifyRow(u8),
    /// FOE: click a census row (exhibit attempt).
    CensusCard(u8),
    /// FOE: open the editor.
    EditorOpen,
    /// Chamber/FOE: reset this challenge's proof to its authored
    /// start. Always exists, so no state is unsolvable.
    ResetChamber,
    /// Editor: the text area (focus).
    EditorArea,
    /// Battle (chamber battle programme v2): select a monster
    /// as the strike target, by index.
    BattleTarget(u8),
    /// Battle: select a party member as the mend target
    /// (0 the delver, 1 the keeper).
    BattleAlly(u8),
    /// Battle: a character's action (actor, kind) — kind
    /// 0 strike, 1 mend, 2 write-in, 3 hold. The snippet
    /// kinds open the editor on the action's draft; Hold
    /// resolves at once.
    BattleAction(u8, u8),
    /// Battle: withdraw from the fight (the encounter
    /// resets; the drafts are kept).
    BattleWithdraw,
    /// Editor, while a snippet filing is pending: file the
    /// action — run its snippet gate.
    FileSnippet,
    /// Editor: run the gate.
    RunGate,
    /// Editor: restore the scaffold.
    ResetProof,
    /// Editor: open the gate record.
    GateRecordBtn,
    /// Hint overlay: climb one rung deeper.
    HintDeeper,
    /// Reading overlay: text scale.
    ReadingScale,
    /// Overlay: close.
    OverlayClose,
    /// Pause: export the save (write it, announced).
    Export,
    /// Pause: import the save (read it).
    Import,
    /// Pause: resume.
    Resume,
}

/// Abstract keys, translated by the shell from native key events.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    /// Move up.
    Up,
    /// Move down.
    Down,
    /// Move left.
    Left,
    /// Move right.
    Right,
    /// Examine verb.
    Examine,
    /// Read verb.
    Read,
    /// Enumerate verb.
    Enumerate,
    /// Prove / exhibit verb.
    Exhibit,
    /// Hint verb.
    Hint,
    /// Map overlay.
    Map,
    /// Log overlay.
    Log,
    /// Codex overlay.
    Codex,
    /// The pop-up menu (R3-S6's guide key, generalised by the
    /// shell UI rung: the menu is the shell's, not the hub's).
    Menu,
    /// Cycle keyboard focus.
    Tab,
    /// Activate the focused element.
    Confirm,
    /// Close / stand down.
    Cancel,
}

/// The status line's tone. Every tone also carries a shape in the
/// shell's rendering — never colour alone.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StatusKind {
    /// Plain information.
    Info,
    /// A refusal, with its reason.
    Refusal,
    /// Something proven or earned.
    Good,
}

/// A request from the game to the outside world, serviced by the
/// shell. One at a time; the game polls its own field each frame.
#[derive(Clone, Debug)]
pub enum IoRequest {
    /// Write the save file.
    WriteSave {
        /// Narrate the write on completion.
        announce: bool,
    },
    /// Read the save file and hand back the result.
    ReadSave,
    /// Run a FOE gate on this code.
    RunGate {
        /// The player's submitted draft.
        code: String,
        /// Which floor's gate judges it: Floor 2's Desk when
        /// true, Floor 1's Hoard when false.
        floor2: bool,
        /// Floor 3's Release gate when true (it outranks the
        /// Desk flag; a draft belongs to one FOE at a time).
        floor3: bool,
    },
    /// Run a chamber battle snippet filing (chamber battle
    /// programme v2): the draft judged by its action's
    /// contract suite and the lanterns; the write-in files
    /// as `gate::SNIPPET_ID_WRITE_IN`.
    RunSnippet {
        /// The filed draft (the action's snippet, as edited).
        code: String,
        /// The filing's id (see `gate::run_snippet_by_id`).
        spec: u8,
    },
    /// Light one of the Release's lanterns on this code
    /// (kind 0 format, 1 lint).
    RunLantern {
        /// Which lantern.
        kind: u8,
        /// The draft as it stands.
        code: String,
    },
}

/// What an armed seal will strike.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ArmedFor {
    /// A chamber's repair.
    Chamber(usize),
    /// A Floor 2 chamber's repair.
    Floor2Chamber(usize),
    /// A Floor 3 chamber's repair.
    Floor3Chamber(usize),
    /// A Floor 4 chamber's repair.
    Floor4Chamber(usize),
    /// A Floor 5 chamber's repair.
    Floor5Chamber(usize),
    /// A Floor 6 chamber's repair.
    Floor6Chamber(usize),
    /// A Floor 7 chamber's repair.
    Floor7Chamber(usize),
    Floor8Chamber(usize),
    Floor9Chamber(usize),
    /// A Floor 10 chamber's repair.
    Floor10Chamber(usize),
    Floor11Chamber(usize),
    Floor12Chamber(usize),
    /// Floor 3 FOE's strike.
    Foe3,
    /// Floor 4 FOE's strike.
    Foe4,
    /// Floor 5 FOE's strike.
    Foe5,
    /// Floor 6 FOE's strike.
    Foe6,
    Foe7,
    Foe8,
    Foe9,
    /// Floor 10 FOE's strike.
    Foe10,
    /// Floor 11 FOE's strike.
    Foe11,
    /// Floor 12 FOE's strike.
    Foe12,
    /// The FOE's strike.
    Foe,
    /// Floor 2 FOE's strike.
    Foe2,
}

/// The game. Owns the expedition and every transient interaction
/// state the save does not record.
pub struct Game {
    /// The campaign state (the save's contents).
    pub expedition: Expedition,
    /// The current screen.
    pub screen: Screen,
    /// The current overlay.
    pub overlay: Overlay,
    /// The status line's text.
    pub status: String,
    /// The status line's tone.
    pub status_kind: StatusKind,
    /// A save exists on this platform.
    pub save_present: bool,
    /// The pending IO request, if any.
    pub io: Option<IoRequest>,
    /// Today's date (`YYYY-MM-DD`), supplied by the shell; used
    /// only to inscribe the chart when the FOE falls.
    pub today: String,
    /// A gate run is in flight.
    pub gate_running: bool,
    /// The gate run judges Floor 2's Desk (set when the run is
    /// filed; read when its verdict returns).
    pub gate_floor2: bool,
    /// The gate in flight judges Floor 3's Release.
    pub gate_floor3: bool,
    /// Floor 4 Chamber 1: the stone on the slate (ephemeral).
    pub f4_stone: u8,
    /// The last gate report's detail (the record view's body).
    pub gate_detail: String,
    /// The hint rung currently shown in the hint reading.
    pub hint_showing: u8,
    /// The editor's cursor, a byte index into the draft.
    pub editor_cursor: usize,
    /// The editor's selection anchor, when a selection stands.
    pub editor_anchor: Option<usize>,
    /// The editor's first visible line.
    pub editor_scroll: usize,
    /// The delver token's cell.
    player_cell: (i32, i32),
    /// The delver token's pixel position (top-left of its disc).
    player_px: (f32, f32),
    /// The cell the token is walking to, if any.
    walk_dest: Option<(i32, i32)>,
    /// Reduced-motion step timer.
    step_timer: f32,
    /// Combat beat timer (transient, like the step timer):
    /// accumulates display time toward the next beat; only the
    /// integer ticks it produces are state, and those live in
    /// the combat record, never here.
    beat_timer: f32,
    /// The selected strike target (monster index) in the
    /// chamber battle (transient UI state, like `c1_view`).
    fight_monster: usize,
    /// The selected mend target (actor index) in the chamber
    /// battle.
    fight_ally: usize,
    /// The snippet filing in the editor, when one is pending:
    /// (actor, slot) — slot 0 strike, 1 mend, 2 write-in.
    /// While it stands, the editor edits the action's draft
    /// and its file button is `El::FileSnippet`.
    fight_edit: Option<(u8, u8)>,
    /// A snippet gate run is in flight (the battle's analogue
    /// of `gate_running`).
    snippet_running: bool,
    /// Whether a pending write-in would strike (true) or
    /// mend (false): set by the last target selection, so the
    /// write-in's kind is chosen by aiming it.
    fight_write_strike: bool,
    /// The element the pointer went down on.
    pointer_hit: Option<El>,
    /// Whether the pointer is currently down.
    pub pointer_down: bool,
    /// The keyboard-focused element.
    focus: Option<El>,
    /// The chamber arm of the seal, when armed for a repair.
    armed: Option<ArmedFor>,
    /// C1's panel sub-view (0 packing, 1 toll).
    c1_view: u8,
    /// Floor 2 C5's panel sub-view (0 joining, 1 collision).
    f2c5_view: u8,
    /// C5's placard page (0 or 1).
    c5_page: u8,
    /// C4's selected record card.
    selected_record: Option<usize>,
    /// Visible-state revision; the shell rebuilds when it moves.
    revision: u64,
    /// Floor 9's ephemeral attribution cursor, never part of the proof.
    f9_operation: u8,
    /// The open presentation surface, if any (T2: portrait-over-world).
    pub presentation: Option<Presentation>,
    f11_page: u8,
}

/// An open presentation (T2): one joint reaction row (STD-F6)
/// presented portrait-over-world, with its face and blink state.
pub struct Presentation {
    /// The screen the surface opened on; it presents only there.
    pub screen: Screen,
    /// The joint row being presented.
    pub row: crate::present::ReactionRow,
    /// The speaker's face under the row's recipe.
    pub face: crate::present::FaceState,
    /// The blink clock, seeded at open.
    pub blink: crate::present::BlinkClock,
    /// The row recipe's blink-suppression weight, copied at open.
    pub blink_suppress: f32,
}

impl Default for Game {
    fn default() -> Self {
        Self::new()
    }
}

impl Game {
    /// A new game at the title screen.
    pub fn new() -> Self {
        Self {
            expedition: Expedition::new(),
            screen: Screen::Title,
            overlay: Overlay::None,
            status: "The descent waits.".to_string(),
            status_kind: StatusKind::Info,
            save_present: false,
            io: None,
            today: String::new(),
            gate_running: false,
            gate_floor2: false,
            gate_floor3: false,
            f4_stone: 0,
            gate_detail: String::new(),
            hint_showing: 0,
            editor_cursor: 0,
            editor_anchor: None,
            editor_scroll: 0,
            player_cell: (5, 7),
            player_px: cell_center(5, 7),
            walk_dest: None,
            step_timer: 0.0,
            beat_timer: 0.0,
            fight_monster: 0,
            fight_ally: 0,
            fight_edit: None,
            snippet_running: false,
            fight_write_strike: true,
            pointer_hit: None,
            pointer_down: false,
            focus: None,
            armed: None,
            c1_view: 0,
            f2c5_view: 0,
            c5_page: 0,
            selected_record: None,
            revision: 1,
            f9_operation: 0,
            presentation: None,
            f11_page: 0,
        }
    }

    /// The visible-state revision.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The open presentation, when it belongs to the current screen
    /// and no overlay covers it.
    pub fn presentation(&self) -> Option<&Presentation> {
        if self.overlay != Overlay::None {
            return None;
        }
        self.presentation
            .as_ref()
            .filter(|p| p.screen == self.screen)
    }

    /// The bottom bar's name line: the expedition is the named
    /// Delver's (D-1677 — the name renders on menu surfaces).
    pub fn header_name_line(&self) -> String {
        crate::present::header_name_line(self.expedition.display_name())
    }

    /// Mark a visual change (no save implied).
    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// Mark a state change: visual change + autosave, per the
    /// design's save discipline (on every state change).
    fn changed(&mut self) {
        self.bump();
        if self.io.is_none() {
            self.io = Some(IoRequest::WriteSave { announce: false });
        }
    }

    /// Open the presentation surface for an Examine line (T2):
    /// the floor's keeper where adopted art exists (Floor 1: the
    /// Oathwarden), the Delver elsewhere. The status line keeps the
    /// plain text; the surface presents the joint row over it.
    fn open_presentation(&mut self, text: &str) {
        use crate::present::{Anchor, ReactionRow, Speaker};
        let foe = matches!(
            self.screen,
            Screen::Foe
                | Screen::Floor2Foe
                | Screen::Floor3Foe
                | Screen::Floor4Foe
                | Screen::Floor5Foe
                | Screen::Floor6Foe
                | Screen::Floor7Foe
                | Screen::Floor8Foe
                | Screen::Floor9Foe
        );
        let (speaker, recipe, body): (Speaker, &str, &'static str) = match self.screen {
            Screen::Hub | Screen::Chamber(_) => (
                Speaker::Oathwarden,
                "Teaching",
                "standing at the chamber desk, ledger in hand",
            ),
            Screen::Foe => (
                Speaker::Oathwarden,
                "Stern",
                "barring the door, ledger shut",
            ),
            _ if foe => (
                Speaker::Delver(Anchor::Female),
                "Grave",
                "token planted, tally brooch catching the light",
            ),
            _ => (
                Speaker::Delver(Anchor::Female),
                "Neutral",
                "token planted on the chamber floor",
            ),
        };
        // On her own hub the Oathwarden greets the Delver by name;
        // everywhere else the surface presents the examined line.
        let line = if self.screen == Screen::Hub {
            crate::present::OATHWARDEN_GREETING
        } else {
            text
        };
        let name = self.expedition.display_name().to_string();
        let Ok(row) = ReactionRow::compose(speaker, recipe, body, None, line, &name) else {
            return;
        };
        let mut face = crate::present::FaceState::new(speaker);
        if face.apply_recipe(recipe).is_err() {
            return;
        }
        let blink_suppress = face.blink_suppress();
        let seed = 0x9E37_79B9_7F4A_7C15 ^ self.revision;
        self.presentation = Some(Presentation {
            screen: self.screen,
            row,
            face,
            blink: crate::present::BlinkClock::new(seed),
            blink_suppress,
        });
    }

    /// Set the status line.
    fn say(&mut self, kind: StatusKind, text: impl Into<String>) {
        self.status = text.into();
        self.status_kind = kind;
        self.bump();
    }

    /// The token's pixel position (its disc's centre).
    pub fn player_px(&self) -> (f32, f32) {
        self.player_px
    }

    /// Whether the token is visible on this screen.
    pub fn token_visible(&self) -> bool {
        matches!(
            self.screen,
            Screen::Hub
                | Screen::Floor2Hub
                | Screen::Floor3Hub
                | Screen::Floor4Hub
                | Screen::Floor4Chamber(_)
                | Screen::Floor5Hub
                | Screen::Floor5Chamber(_)
                | Screen::Floor6Hub
                | Screen::Floor6Chamber(_)
                | Screen::Floor7Hub
                | Screen::Floor8Hub
                | Screen::Floor9Hub
                | Screen::Floor10Hub
                | Screen::Floor11Hub
                | Screen::Floor12Hub
                | Screen::Floor9Chamber(_)
                | Screen::Floor10Chamber(_)
                | Screen::Floor11Chamber(_)
                | Screen::Floor12Chamber(_)
                | Screen::Floor7Chamber(_)
                | Screen::Floor8Chamber(_)
                | Screen::Chamber(_)
                | Screen::Floor2Chamber(_)
                | Screen::Floor3Chamber(_)
                | Screen::Floor3Foe
                | Screen::Floor4Foe
                | Screen::Floor5Foe
                | Screen::Floor6Foe
                | Screen::Floor8Foe
                | Screen::Floor9Foe
                | Screen::Floor10Foe
                | Screen::Floor11Foe
                | Screen::Floor12Foe
                | Screen::Floor7Foe
                | Screen::Foe
                | Screen::Floor2Foe
        )
    }

    /// The keyboard-focused element, if any.
    pub fn focused_element(&self) -> Option<El> {
        self.focus
    }

    /// Flip a Floor 2 roster group's collapsed state; the shell
    /// draws the board from `expedition.floor2.roster_collapsed`.
    pub fn toggle_roster_group(&mut self, group: usize) {
        if let Some(flag) = self.expedition.floor2.roster_collapsed.get_mut(group) {
            *flag = !*flag;
        }
        self.changed();
    }
    /// Flip a Floor 2 roster group's collapsed state; the shell
    /// draws the board from `expedition.floor2.roster_collapsed`.
    pub fn c1_view(&self) -> u8 {
        self.c1_view
    }

    /// Floor 2 C5's panel sub-view, for the shell.
    pub fn f2c5_view(&self) -> u8 {
        self.f2c5_view
    }

    /// C5's placard page, for the shell.
    pub fn c5_page(&self) -> u8 {
        self.c5_page
    }

    /// C4's selected record card, for the shell.
    pub fn selected_record(&self) -> Option<usize> {
        self.selected_record
    }

    /// Whether the seal stands armed on the current screen.
    pub fn seal_armed(&self) -> bool {
        match self.screen {
            Screen::Chamber(index) => self.armed == Some(ArmedFor::Chamber(index)),
            Screen::Floor2Chamber(index) => self.armed == Some(ArmedFor::Floor2Chamber(index)),
            Screen::Floor3Chamber(index) => self.armed == Some(ArmedFor::Floor3Chamber(index)),
            Screen::Floor4Chamber(index) => self.armed == Some(ArmedFor::Floor4Chamber(index)),
            Screen::Floor5Chamber(index) => self.armed == Some(ArmedFor::Floor5Chamber(index)),
            Screen::Floor6Chamber(index) => self.armed == Some(ArmedFor::Floor6Chamber(index)),
            Screen::Floor7Chamber(index) => self.armed == Some(ArmedFor::Floor7Chamber(index)),
            Screen::Floor8Chamber(index) => self.armed == Some(ArmedFor::Floor8Chamber(index)),
            Screen::Floor9Chamber(index) => self.armed == Some(ArmedFor::Floor9Chamber(index)),
            Screen::Floor10Chamber(index) => self.armed == Some(ArmedFor::Floor10Chamber(index)),
            Screen::Floor11Chamber(index) => self.armed == Some(ArmedFor::Floor11Chamber(index)),
            Screen::Floor12Chamber(index) => self.armed == Some(ArmedFor::Floor12Chamber(index)),
            Screen::Foe => self.expedition.foe.strike == StrikePhase::Armed,
            Screen::Floor2Foe => self.expedition.floor2.foe.strike == StrikePhase::Armed,
            Screen::Floor3Foe => self.expedition.floor3.foe.strike == StrikePhase::Armed,
            Screen::Floor4Foe => self.expedition.floor4.foe.strike == StrikePhase::Armed,
            Screen::Floor5Foe => self.expedition.floor5.foe.strike == StrikePhase::Armed,
            Screen::Floor6Foe => self.expedition.floor6.foe.strike == StrikePhase::Armed,
            Screen::Floor9Foe => self.expedition.floor9.foe.strike == StrikePhase::Armed,
            Screen::Floor10Foe => self.expedition.floor10.foe.strike == StrikePhase::Armed,
            Screen::Floor11Foe => self.expedition.floor11.foe.strike == StrikePhase::Armed,
            Screen::Floor12Foe => self.expedition.floor12.foe.strike == StrikePhase::Armed,
            Screen::Floor8Foe => self.expedition.floor8.foe.strike == StrikePhase::Armed,
            Screen::Floor7Foe => self.expedition.floor7.foe.strike == StrikePhase::Armed,
            _ => false,
        }
    }

    /// Begin a fresh expedition.
    pub fn begin(&mut self) {
        self.expedition = Expedition::new();
        self.expedition
            .log_push("The descent began. Floor 1 — The Lending Vaults.");
        self.screen = Screen::Hub;
        self.overlay = Overlay::None;
        self.armed = None;
        self.place_at_spawn();
        self.say(
            StatusKind::Info,
            "Floor 1 — The Lending Vaults. Five chambers, one rule, and the Hoard at \
             the heart of it.",
        );
        self.changed();
    }

    /// Ask the shell to load the save.
    pub fn continue_expedition(&mut self) {
        self.io = Some(IoRequest::ReadSave);
    }

    /// The shell's answer to a save read.
    pub fn on_load_result(&mut self, result: Result<Expedition, SaveError>) {
        match result {
            Ok(expedition) => {
                self.expedition = expedition;
                self.screen = Screen::Hub;
                self.overlay = Overlay::None;
                self.armed = None;
                self.editor_cursor = 0;
                self.editor_anchor = None;
                self.place_at_spawn();
                let repaired = self.expedition.chambers_repaired();
                self.say(
                    StatusKind::Good,
                    format!(
                        "The expedition resumes: {repaired} of 5 chambers repaired, \
                         the Hoard {}.",
                        match self.expedition.foe.state {
                            FoeState::Standing => "standing",
                            FoeState::Exposed => "exposed",
                            FoeState::Fallen => "fallen",
                        }
                    ),
                );
                self.bump();
            }
            Err(error) => {
                self.say(StatusKind::Refusal, error.message());
            }
        }
    }

    /// The shell reports a completed save write.
    pub fn on_save_written(&mut self, bytes: usize) {
        self.save_present = true;
        self.say(
            StatusKind::Good,
            format!("The save is written ({bytes} bytes)."),
        );
    }

    /// The shell reports a failed save write.
    pub fn on_save_failed(&mut self, reason: String) {
        self.say(
            StatusKind::Refusal,
            format!("The save could not be written: {reason}"),
        );
    }

    /// The shell's answer to a gate run.
    /// The shell's answer to a lantern run: the lantern
    /// lights by its doing, and the format lantern's doing
    /// rewrites the draft it returns.
    pub fn on_lantern_result(&mut self, report: crate::gate::LanternReport) {
        self.gate_running = false;
        if report.passed {
            if report.kind == 0 {
                self.expedition
                    .floor3_foe_light_lantern(0, Some(report.text));
                self.say(
                    StatusKind::Good,
                    "The format lantern lights: the draft stands as \
                     rustfmt leaves it.",
                );
            } else {
                self.expedition.floor3_foe_light_lantern(1, None);
                self.say(
                    StatusKind::Good,
                    "The lint lantern lights: clippy burns green over \
                     the draft as it stands.",
                );
            }
        } else {
            self.say(
                StatusKind::Refusal,
                if report.kind == 0 {
                    "rustfmt could not run over the draft — check its \
                     shape in the editor."
                } else {
                    "clippy burns red over the draft as it stands."
                },
            );
        }
        self.changed();
    }

    pub fn on_gate_result(&mut self, report: GateReport) {
        self.gate_running = false;
        self.gate_detail = report.detail.clone();
        if self.gate_floor3 {
            self.expedition.floor3.foe.gate_record = Some(report.summary.clone());
            if report.tests_passed {
                self.expedition.floor3_foe_mark_tests_passed();
            }
            if report.passed() {
                self.expedition.floor3_foe_mark_gate_passed();
                self.expedition
                    .log_push("The gate stood open: the Gatehouse Release passed.");
                self.say(StatusKind::Good, report.summary.clone());
            } else {
                self.expedition
                    .log_push("The gate refused the Release; the draft is kept.");
                self.say(StatusKind::Refusal, report.summary.clone());
            }
            self.changed();
            return;
        }
        if self.gate_floor2 {
            self.expedition.floor2.foe.gate_record = Some(report.summary.clone());
            if report.passed() {
                self.expedition.floor2_foe_mark_gate_passed();
                self.expedition
                    .log_push("The gate stood open: the Admission Desk passed.");
                self.say(StatusKind::Good, report.summary.clone());
            } else {
                self.expedition
                    .log_push("The gate refused the Desk; the draft is kept.");
                self.say(StatusKind::Refusal, report.summary.clone());
            }
            self.changed();
            return;
        }
        self.expedition.gate_record = Some(report.summary.clone());
        // The combat layer (D-1535): Floor 1's verdict strikes
        // or surges, translated from the report's discrete
        // fields only. A no-op in Judged mode, inside the seam.
        self.expedition.combat_gate_verdict(1, &report);
        if report.passed() {
            self.expedition.foe_mark_gate_passed();
            self.expedition
                .log_push("The gate stood open: the Interner's Hoard passed.");
            self.say(StatusKind::Good, report.summary.clone());
        } else {
            self.expedition
                .log_push("The gate refused the Hoard; the draft is kept.");
            self.say(StatusKind::Refusal, report.summary.clone());
        }
        self.changed();
    }

    /// The fight snapshot for `floor` (1-based): everything a
    /// shell may draw about the fight, computed in the combat
    /// module. Rung 1 exposes the state; Rung 2 renders it.
    pub fn fight_snapshot(&self, floor: usize) -> Option<crate::combat::FightSnapshot> {
        self.expedition.fight_snapshot(floor)
    }

    /// The (floor, chamber) the battle UI addresses from
    /// this screen: Floor 1's chambers are the pilot's;
    /// later rungs map their screens the same way.
    pub fn battle_floor_chamber(&self) -> (usize, usize) {
        match self.screen {
            Screen::Chamber(index) => (1, index),
            Screen::Battle => (1, 0),
            _ => (1, 0),
        }
    }

    /// The pending snippet filing, (actor, slot), while the
    /// editor carries one.
    pub fn fight_edit(&self) -> Option<(u8, u8)> {
        self.fight_edit
    }

    /// The selected strike target (monster index).
    pub fn fight_monster(&self) -> usize {
        self.fight_monster
    }

    /// The selected mend target (actor index).
    pub fn fight_ally(&self) -> usize {
        self.fight_ally
    }

    /// Whether a pending write-in would strike (true) or
    /// mend (false) — set by the last target selection.
    pub fn fight_write_strike(&self) -> bool {
        self.fight_write_strike
    }

    /// Whether a snippet gate run is in flight.
    pub fn snippet_running(&self) -> bool {
        self.snippet_running
    }

    /// File the pending snippet (the editor's File button,
    /// or the gate key while a filing is pending): the draft
    /// goes to its gate on the shell's thread, and the turn
    /// resolves when the verdict returns.
    fn file_snippet(&mut self) {
        if self.snippet_running {
            self.say(StatusKind::Info, "The gate is already running.");
            return;
        }
        let Some((actor, slot)) = self.fight_edit else {
            self.say(StatusKind::Refusal, "No snippet stands filed here.");
            return;
        };
        if self.editor_text().trim().is_empty() {
            self.say(
                StatusKind::Refusal,
                "The editor is empty — there is nothing to judge.",
            );
            return;
        }
        let spec = if slot == 2 {
            crate::gate::SNIPPET_ID_WRITE_IN
        } else {
            actor * 2 + slot
        };
        self.io = Some(IoRequest::RunSnippet {
            code: self.editor_text().to_string(),
            spec,
        });
        self.snippet_running = true;
        self.say(
            StatusKind::Info,
            "The vault's engines wake: cargo test, then the clippy and              format lanterns. This takes a little while.",
        );
        self.changed();
    }

    /// A snippet gate run has finished (chamber battle
    /// programme v2): the verdict resolves the pending
    /// filing's turn, the editor closes on the room, and the
    /// fight's flow is narrated.
    pub fn on_snippet_result(&mut self, report: GateReport, value: Option<u16>) {
        self.snippet_running = false;
        self.gate_detail = report.detail.clone();
        let Some((actor, slot)) = self.fight_edit.take() else {
            return;
        };
        self.overlay = Overlay::None;
        let (floor, chamber) = self.battle_floor_chamber();
        let kind = match slot {
            0 => crate::battle::ActionKind::Strike,
            1 => crate::battle::ActionKind::Mend,
            _ => crate::battle::ActionKind::WriteIn,
        };
        let (target, write_kind) = match kind {
            crate::battle::ActionKind::Strike => {
                (self.fight_monster, crate::battle::ActionKind::Strike)
            }
            crate::battle::ActionKind::Mend => (self.fight_ally, crate::battle::ActionKind::Mend),
            crate::battle::ActionKind::WriteIn => {
                if self.fight_write_strike {
                    (self.fight_monster, crate::battle::ActionKind::Strike)
                } else {
                    (self.fight_ally, crate::battle::ActionKind::Mend)
                }
            }
        };
        let flow = self.expedition.battle_apply_verdict(
            floor,
            chamber,
            &crate::battle::FiledVerdict {
                actor: actor as usize,
                kind,
                target,
                write_kind,
                report: &report,
                value,
            },
        );
        match flow {
            crate::battle::BattleFlow::Won => {
                // The battle mode ends (PROGRAMME.md §13):
                // back to the room, its stations open.
                self.enter_screen(Screen::Chamber(0));
                self.say(
                    StatusKind::Good,
                    "The room is clear. The stations stand open — the proof may                      be performed.",
                );
            }
            crate::battle::BattleFlow::DrivenBack => {
                self.enter_screen(Screen::Hub);
                self.say(
                    StatusKind::Refusal,
                    "Driven back to the hub. The room is held again — and your                      drafts are kept, as every draft is.",
                );
            }
            crate::battle::BattleFlow::Ongoing => {
                let kind = if report.passed() {
                    StatusKind::Good
                } else if report.tests_passed {
                    StatusKind::Info
                } else {
                    StatusKind::Refusal
                };
                self.say(kind, report.summary.clone());
            }
        }
        self.changed();
    }

    /// Narrate a battle flow that did not come from a gate
    /// verdict (a Hold, above all).
    fn after_battle_flow(&mut self, flow: crate::battle::BattleFlow) {
        match flow {
            crate::battle::BattleFlow::Won => {
                // The battle mode ends (PROGRAMME.md §13):
                // back to the room, its stations open.
                self.enter_screen(Screen::Chamber(0));
                self.say(
                    StatusKind::Good,
                    "The room is clear. The stations stand open — the proof may                      be performed.",
                );
            }
            crate::battle::BattleFlow::DrivenBack => {
                self.enter_screen(Screen::Hub);
                self.say(
                    StatusKind::Refusal,
                    "Driven back to the hub. The room is held again — and your                      drafts are kept, as every draft is.",
                );
            }
            crate::battle::BattleFlow::Ongoing => {}
        }
        self.changed();
    }

    /// Place the token at the current room's spawn.
    fn place_at_spawn(&mut self) {
        self.player_cell = (5, 7);
        self.player_px = cell_center(5, 7);
        self.walk_dest = None;
    }

    /// Enter a room screen, resetting per-room session state.
    fn enter_screen(&mut self, screen: Screen) {
        self.expedition.floor8.foe.strike = StrikePhase::Idle;
        self.expedition.floor9.foe.strike = StrikePhase::Idle;
        self.screen = screen;
        self.overlay = Overlay::None;
        self.fight_edit = None;
        self.armed = None;
        self.c1_view = 0;
        self.f2c5_view = 0;
        self.c5_page = 0;
        self.selected_record = None;
        self.place_at_spawn();
        self.bump();
    }

    /// The current challenge index for hints (0–4 chambers, 5 FOE),
    /// if the screen has one.
    fn current_challenge(&self) -> Option<usize> {
        match self.screen {
            Screen::Chamber(index) => Some(index),
            Screen::Foe => Some(FOE_CHALLENGE),
            _ => None,
        }
    }

    /// The verbs on this screen's bottom bar.
    pub fn verbs(&self) -> Vec<Verb> {
        match self.screen {
            Screen::Title => Vec::new(),
            Screen::Hub => vec![Verb::Read, Verb::Map],
            Screen::Floor2Hub
            | Screen::Floor3Hub
            | Screen::Floor4Hub
            | Screen::Floor5Hub
            | Screen::Floor6Hub
            | Screen::Floor7Hub
            | Screen::Floor8Hub
            | Screen::Floor9Hub
            | Screen::Floor10Hub
            | Screen::Floor11Hub
            | Screen::Floor12Hub => {
                vec![Verb::Read, Verb::Map]
            }
            Screen::Chamber(_)
            | Screen::Floor2Chamber(_)
            | Screen::Floor3Chamber(_)
            | Screen::Floor4Chamber(_)
            | Screen::Floor5Chamber(_)
            | Screen::Floor6Chamber(_)
            | Screen::Floor7Chamber(_)
            | Screen::Floor8Chamber(_)
            | Screen::Floor9Chamber(_)
            | Screen::Floor10Chamber(_)
            | Screen::Floor11Chamber(_)
            | Screen::Floor12Chamber(_) => vec![
                Verb::Examine,
                Verb::Read,
                Verb::Prove,
                Verb::Hint,
                Verb::Map,
            ],
            Screen::Foe => vec![
                Verb::Examine,
                Verb::Read,
                Verb::Enumerate,
                Verb::Exhibit,
                Verb::Hint,
                Verb::Map,
            ],
            Screen::Floor9Foe
            | Screen::Floor8Foe
            | Screen::Floor10Foe
            | Screen::Floor11Foe
            | Screen::Floor12Foe => {
                vec![
                    Verb::Examine,
                    Verb::Read,
                    Verb::Enumerate,
                    Verb::Prove,
                    Verb::Hint,
                    Verb::Map,
                ]
            }
            Screen::Floor2Foe
            | Screen::Floor3Foe
            | Screen::Floor4Foe
            | Screen::Floor5Foe
            | Screen::Floor6Foe
            | Screen::Floor7Foe => vec![
                Verb::Examine,
                Verb::Read,
                Verb::Enumerate,
                Verb::Hint,
                Verb::Map,
            ],
            Screen::Battle => vec![Verb::Map],
        }
    }
}

/// A ratio as the gallery speaks it: plainly when it is
/// ordinary, in the surveyor's shorthand when it is not — a
/// wrong tag's nonsense should read as nonsense, not as a
/// page of zeros.
pub fn ratio_text(value: f32) -> String {
    if value != 0.0 && (value.abs() < 0.001 || value.abs() >= 1.0e7) {
        format!("{value:e}")
    } else {
        format!("{value}")
    }
}
/// A cell's centre in design coordinates (the token's home there).
fn cell_center(cx: i32, cy: i32) -> (f32, f32) {
    let rect = cell_rect(cx, cy);
    (rect.cx(), rect.cy())
}

// ---------------------------------------------------------------------------
// Geometry shared by layout and the shell's drawing: one source for
// where every element sits, so what is drawn is what is hit.
// ---------------------------------------------------------------------------

/// Element rectangles that depend on indices.
pub mod geom {
    use super::{Rect, cell_rect};

    /// A chamber door along the hub's top wall.
    pub fn door_chamber(index: usize) -> Rect {
        Rect::new(30.0 + index as f32 * 124.0, 78.0, 112.0, 58.0)
    }

    /// The FOE's door, hub bottom-right.
    pub fn door_foe() -> Rect {
        Rect::new(582.0, 518.0, 186.0, 124.0)
    }

    /// The stairs door, hub bottom-left.
    pub fn door_stairs() -> Rect {
        Rect::new(86.0, 518.0, 124.0, 124.0)
    }
    /// The Floor 2 door, hub bottom row between stairs and FOE.
    pub fn door_floor2() -> Rect {
        Rect::new(252.0, 518.0, 168.0, 124.0)
    }

    /// The Menagerie's door on Floor 2's hub: the open ground to
    /// the right, clear of the camp stone at the field's heart
    /// and of the Herald's strip along the bottom (the bottom
    /// stone, tried first, stood over the letters' lines).
    pub fn door_foe2() -> Rect {
        Rect::new(600.0, 292.0, 168.0, 124.0)
    }

    /// Floor 3's door on Floor 2's hub: the upper-right field,
    /// stairs-stone size, clear of the roster and the strip.
    pub fn door_floor3() -> Rect {
        Rect::new(640.0, 150.0, 124.0, 124.0)
    }

    /// Floor 4's door on Floor 1's hub: the upper-right field,
    /// stairs-stone size, below the chamber row's end and clear
    /// of the panel — the spot Floor 3's door proved on Floor
    /// 2's hub.
    pub fn door_floor4() -> Rect {
        Rect::new(640.0, 150.0, 124.0, 124.0)
    }

    /// Floor 5's door, on Floor 4's hub: the upper field
    /// below the chamber row's end — the spot Floor 4's door
    /// proved on Floor 1's hub, clear of the panel and the
    /// FOE's door below.
    pub fn door_floor5() -> Rect {
        Rect::new(640.0, 150.0, 124.0, 124.0)
    }

    /// Floor 6's door, on Floor 5's hub: the upper field
    /// below the chamber row's end — the spot Floor 5's door
    /// proved on Floor 4's hub, clear of the panel and the
    /// FOE's door below.
    pub fn door_floor6() -> Rect {
        Rect::new(640.0, 150.0, 124.0, 124.0)
    }

    /// Floor 7's door, on Floor 5's hub: the upper field
    /// west of Floor 6's door — below the chamber row's end
    /// (y=136), clear of Floor 6's door (x from 640), the
    /// camp stone (y from 332), the FOE's door below (y
    /// from 292), and the panel (x from 792).
    pub fn door_floor7() -> Rect {
        Rect::new(440.0, 150.0, 124.0, 124.0)
    }

    /// Floor 9 on Floor 5: west of F7, leaving the far west for F10.
    pub fn door_floor9() -> Rect {
        Rect::new(240.0, 150.0, 124.0, 124.0)
    }

    /// Floor 10 on Floor 5: the far west of the hub door row —
    /// the slot door_floor9's own comment reserves for F10, on
    /// the same row (y=150), clear of the chamber row above
    /// (ends y=136) and of Floor 9's door (x from 240).
    pub fn door_floor10() -> Rect {
        Rect::new(40.0, 150.0, 124.0, 124.0)
    }

    pub fn floor9_return() -> Rect {
        Rect::new(380.0, 578.0, 376.0, 32.0)
    }

    /// Floor 11 on Floor 2: open upper field, west of Floor 3.
    pub fn door_floor11() -> Rect {
        Rect::new(440.0, 150.0, 124.0, 124.0)
    }

    pub fn floor11_return() -> Rect {
        Rect::new(380.0, 578.0, 376.0, 32.0)
    }

    /// Floor 12 on Floor 5: the middle band below Floor 7's
    /// door — the y=150 row is full (Floors 10, 9, 7, 6 west
    /// to east, the panel from x=792), so the Cell's door
    /// stands at (440, 292): clear of the chamber row (ends
    /// y=136), the door row (ends y=274), the camp stone
    /// (x 334–396, y 332–394; 44 px west clearance), Floor
    /// 5's FOE door (x from 600; 36 px east clearance), and
    /// the panel (x from 792). Verified against every
    /// element rect on Floor 5's hub by the Step 1 scaffold
    /// GUI test.
    pub fn door_floor12() -> Rect {
        Rect::new(440.0, 292.0, 124.0, 124.0)
    }

    pub fn floor12_return() -> Rect {
        Rect::new(380.0, 578.0, 376.0, 32.0)
    }

    pub fn floor10_return() -> Rect {
        Rect::new(380.0, 578.0, 376.0, 32.0)
    }

    /// Open upper field on Floor 6's hub, below the chamber row.
    pub fn door_floor8() -> Rect {
        Rect::new(640.0, 150.0, 124.0, 124.0)
    }

    /// Floor 7 chambers: one thread row.
    pub fn floor8_return() -> Rect {
        Rect::new(380.0, 578.0, 376.0, 32.0)
    }

    pub fn f7_op_row(index: usize) -> Rect {
        Rect::new(380.0, 100.0 + index as f32 * 56.0, 300.0, 30.0)
    }

    /// Floor 7 Chamber 2: one tool row (taller spacing:
    /// the card and its fine print stand beneath).
    pub fn f7_tool_row(index: usize) -> Rect {
        Rect::new(380.0, 96.0 + index as f32 * 62.0, 300.0, 30.0)
    }

    /// Floor 7 chambers: the judge's button.
    pub fn f7_judge_btn() -> Rect {
        Rect::new(380.0, 452.0, 220.0, 30.0)
    }

    /// Floor 7 Chamber 3: the witness button, beside the
    /// judge's.
    pub fn f7_stale_btn() -> Rect {
        Rect::new(620.0, 452.0, 156.0, 30.0)
    }

    /// Floor 7 Chamber 4: one script step's row.
    pub fn f7_step_row(index: usize) -> Rect {
        Rect::new(380.0, 96.0 + index as f32 * 48.0, 300.0, 30.0)
    }

    /// Floor 7 Chamber 4: the referee's button, below the
    /// eight rows.
    pub fn f7_arc_judge_btn() -> Rect {
        Rect::new(380.0, 500.0, 220.0, 30.0)
    }

    /// Floor 6 chambers 1-4: one operation/call row.
    pub fn f6_op_row(index: usize) -> Rect {
        Rect::new(380.0, 100.0 + index as f32 * 56.0, 300.0, 30.0)
    }

    /// Floor 6's FOE door, on Floor 6's hub: the same ground
    /// the earlier floors proved for theirs.
    pub fn door_foe6() -> Rect {
        Rect::new(600.0, 292.0, 168.0, 124.0)
    }

    /// Floor 7's hub: the Seamstress's door.
    pub fn door_foe7() -> Rect {
        Rect::new(600.0, 292.0, 168.0, 124.0)
    }

    /// Floor 7's FOE: one exhibit's button.
    pub fn f7foe_exhibit_btn(index: usize) -> Rect {
        Rect::new(96.0, 140.0 + index as f32 * 52.0, 220.0, 30.0)
    }

    /// Floor 7's FOE: the at-capacity button.
    pub fn f7foe_pressure_btn() -> Rect {
        Rect::new(96.0, 316.0, 220.0, 30.0)
    }

    /// Floor 7's FOE: one waits-for edge's row.
    pub fn f7foe_edge_row(index: usize) -> Rect {
        Rect::new(380.0, 96.0 + index as f32 * 48.0, 300.0, 30.0)
    }

    /// Floor 7's FOE: one stated load's row.
    pub fn f7foe_load_row(index: usize) -> Rect {
        Rect::new(380.0, 300.0 + index as f32 * 48.0, 300.0, 30.0)
    }

    /// Floor 7's FOE: one claimable's order button.
    pub fn f7foe_order_btn(index: usize) -> Rect {
        Rect::new(340.0 + index as f32 * 158.0, 500.0, 150.0, 30.0)
    }

    /// Floor 6 Chamber 5: one datum's housing row.
    pub fn f6_datum_row(index: usize) -> Rect {
        Rect::new(380.0, 96.0 + index as f32 * 150.0, 300.0, 30.0)
    }

    /// Floor 6 Chamber 5: one datum's door-sentence button.
    pub fn f6_sentence_btn(index: usize) -> Rect {
        Rect::new(380.0, 184.0 + index as f32 * 150.0, 300.0, 26.0)
    }

    /// The FOE: exhibit one sight of the staff.
    pub fn f6foe_exhibit_btn(exhibit: usize) -> Rect {
        Rect::new(56.0, 128.0 + exhibit as f32 * 52.0, 300.0, 30.0)
    }

    /// The FOE: walk one of the loom's cases.
    pub fn f6foe_case_btn(case: usize) -> Rect {
        Rect::new(56.0, 348.0 + case as f32 * 44.0, 300.0, 30.0)
    }

    /// The FOE: cycle one line of the staff's card (the
    /// line's current phrasing stands as text above it).
    pub fn f6foe_card_btn(line: usize) -> Rect {
        Rect::new(808.0, 222.0 + line as f32 * 92.0, 440.0, 26.0)
    }

    /// Floor 5 Chamber 1: one step's card row.
    pub fn f5_card_row(step: usize) -> Rect {
        Rect::new(380.0, 100.0 + step as f32 * 56.0, 300.0, 30.0)
    }

    /// Floor 5 Chamber 1: walk the next step.
    pub fn f5_walk_btn() -> Rect {
        Rect::new(380.0, 452.0, 180.0, 30.0)
    }

    /// Floor 5 Chamber 1: refuse the next step.
    pub fn f5_refuse_btn() -> Rect {
        Rect::new(580.0, 452.0, 188.0, 30.0)
    }

    /// Floor 5 Chamber 2: one placard's row.
    pub fn f5_placard_row(index: usize) -> Rect {
        Rect::new(380.0, 100.0 + index as f32 * 48.0, 300.0, 30.0)
    }

    /// Floor 5 Chamber 2: one miss's annotation cycle.
    pub fn f5_annotate_row(index: usize) -> Rect {
        Rect::new(688.0, 100.0 + index as f32 * 48.0, 88.0, 30.0)
    }

    /// Floor 5 Chamber 2: call the referee.
    pub fn f5_judge_btn() -> Rect {
        Rect::new(380.0, 508.0, 220.0, 30.0)
    }

    /// Floor 5 Chamber 3: one card line's row (tool-major).
    pub fn f5_cardline_row(tool: usize, line: usize) -> Rect {
        Rect::new(380.0, 100.0 + (tool * 3 + line) as f32 * 44.0, 300.0, 30.0)
    }

    /// Floor 5 Chamber 4: move the seam one word left.
    pub fn f5_split_down() -> Rect {
        Rect::new(380.0, 100.0, 120.0, 30.0)
    }

    /// Floor 5 Chamber 4: move the seam one word right.
    pub fn f5_split_up() -> Rect {
        Rect::new(510.0, 100.0, 120.0, 30.0)
    }

    /// Floor 5 Chamber 4: saw the seam at the chosen split.
    pub fn f5_seam_btn() -> Rect {
        Rect::new(640.0, 100.0, 136.0, 30.0)
    }

    /// Floor 5 Chamber 4: the referee's over-reach.
    pub fn f5_reach_btn() -> Rect {
        Rect::new(380.0, 150.0, 180.0, 30.0)
    }

    /// Floor 5 Chamber 4: work both halves at once.
    pub fn f5_work_btn() -> Rect {
        Rect::new(570.0, 150.0, 206.0, 30.0)
    }

    /// Floor 5 Chamber 4: drop the left half.
    pub fn f5_drop_left_btn() -> Rect {
        Rect::new(380.0, 200.0, 180.0, 30.0)
    }

    /// Floor 5 Chamber 4: drop the right half.
    pub fn f5_drop_right_btn() -> Rect {
        Rect::new(570.0, 200.0, 206.0, 30.0)
    }

    /// Floor 4 Chamber 1: one bench stone's row.
    pub fn f4_stone_row(stone: usize) -> Rect {
        Rect::new(380.0, 100.0 + stone as f32 * 56.0, 300.0, 30.0)
    }

    /// Floor 4 Chamber 1: the slate's size steppers.
    pub fn f4_size_down() -> Rect {
        Rect::new(380.0, 452.0, 44.0, 30.0)
    }

    /// Floor 4 Chamber 1: the slate's size steppers.
    pub fn f4_size_up() -> Rect {
        Rect::new(508.0, 452.0, 44.0, 30.0)
    }

    /// Floor 4 Chamber 1: the slate's alignment steppers.
    pub fn f4_align_down() -> Rect {
        Rect::new(596.0, 452.0, 44.0, 30.0)
    }

    /// Floor 4 Chamber 1: the slate's alignment steppers.
    pub fn f4_align_up() -> Rect {
        Rect::new(724.0, 452.0, 44.0, 30.0)
    }

    /// Floor 4 Chamber 1: the line drop.
    pub fn f4_drop_line() -> Rect {
        Rect::new(380.0, 500.0, 180.0, 30.0)
    }

    /// Floor 4 Chamber 1: the annotation cycle.
    pub fn f4_annotate() -> Rect {
        Rect::new(580.0, 500.0, 188.0, 30.0)
    }

    /// Floor 4 Chamber 2: one bench stone's seat row.
    pub fn f4_seat_row(stone: usize) -> Rect {
        Rect::new(380.0, 100.0 + stone as f32 * 56.0, 300.0, 30.0)
    }

    /// Floor 4 Chamber 2: clear the wall.
    pub fn f4_wall_reset() -> Rect {
        Rect::new(380.0, 500.0, 180.0, 30.0)
    }

    /// Floor 4 Chamber 3: one crest's row.
    pub fn f4_crest_row(crest: usize) -> Rect {
        Rect::new(380.0, 100.0 + crest as f32 * 76.0, 300.0, 30.0)
    }

    /// Floor 4 Chamber 3: one crest's measure button.
    pub fn f4_crest_prove(crest: usize) -> Rect {
        Rect::new(692.0, 100.0 + crest as f32 * 76.0, 76.0, 30.0)
    }

    /// Floor 4 Chamber 4: one stone's tray row.
    pub fn f4_treaty_row(stone: usize) -> Rect {
        Rect::new(380.0, 100.0 + stone as f32 * 56.0, 300.0, 30.0)
    }

    /// Floor 4 Chamber 4: drop the line.
    pub fn f4_treaty_prove() -> Rect {
        Rect::new(380.0, 500.0, 180.0, 30.0)
    }

    /// Floor 4 Chamber 4: take the wall down.
    pub fn f4_treaty_reset() -> Rect {
        Rect::new(580.0, 500.0, 188.0, 30.0)
    }

    /// Floor 4 Chamber 5: one hollow stone's filling cycle.
    pub fn f4_fill_btn(stone: usize) -> Rect {
        Rect::new(380.0, 120.0 + stone as f32 * 130.0, 170.0, 30.0)
    }

    /// Floor 4 Chamber 5: one hollow stone's tag cycle.
    pub fn f4_tag_btn(stone: usize) -> Rect {
        Rect::new(566.0, 120.0 + stone as f32 * 130.0, 174.0, 30.0)
    }

    /// Floor 4 Chamber 5: read one hollow stone as tagged.
    pub fn f4_read_btn(stone: usize) -> Rect {
        Rect::new(380.0, 162.0 + stone as f32 * 130.0, 170.0, 30.0)
    }

    /// Floor 4 Chamber 5: one cell of the blank stone.
    pub fn f4_cell(cell: usize) -> Rect {
        Rect::new(380.0 + cell as f32 * 92.0, 420.0, 84.0, 30.0)
    }

    /// Floor 4 Chamber 5: use the blank stone.
    pub fn f4_use_blank() -> Rect {
        Rect::new(380.0, 470.0, 220.0, 30.0)
    }

    /// Floor 4's FOE door on Floor 4's hub: the same proven
    /// ground the Release's door holds on Floor 3's hub.
    pub fn door_foe4() -> Rect {
        Rect::new(600.0, 292.0, 168.0, 124.0)
    }

    /// The Foundation: the take-the-book button.
    pub fn f4_book_take() -> Rect {
        Rect::new(380.0, 120.0, 300.0, 34.0)
    }

    /// The Foundation: drop the line on one book entry.
    pub fn f4_measure_btn(entry: usize) -> Rect {
        Rect::new(380.0, 96.0 + entry as f32 * 60.0, 170.0, 30.0)
    }

    /// The Foundation: exhibit one book entry.
    pub fn f4_exhibit_btn(entry: usize) -> Rect {
        Rect::new(566.0, 96.0 + entry as f32 * 60.0, 174.0, 30.0)
    }

    /// The Foundation: one foreign stone's tray row.
    pub fn f4_foreign_row(stone: usize) -> Rect {
        Rect::new(56.0, 96.0 + stone as f32 * 52.0, 300.0, 30.0)
    }

    /// The Foundation: drop the line on the foreign set.
    pub fn f4_foreign_prove() -> Rect {
        Rect::new(56.0, 372.0, 144.0, 30.0)
    }

    /// The Foundation: take the foreign set down.
    pub fn f4_foreign_reset() -> Rect {
        Rect::new(208.0, 372.0, 144.0, 30.0)
    }

    /// The Foundation: one free stone's tray row.
    pub fn f4_free_row(stone: usize) -> Rect {
        Rect::new(380.0, 416.0 + stone as f32 * 48.0, 300.0, 30.0)
    }

    /// The Foundation: drop the line on the free set.
    pub fn f4_free_prove() -> Rect {
        Rect::new(380.0, 620.0, 144.0, 30.0)
    }

    /// The Foundation: take the free set down.
    pub fn f4_free_reset() -> Rect {
        Rect::new(532.0, 620.0, 144.0, 30.0)
    }

    /// Floor 5's FOE door on Floor 5's hub: the ground the
    /// Foundation's door proved on the floor below.
    pub fn door_foe5() -> Rect {
        Rect::new(600.0, 292.0, 168.0, 124.0)
    }

    /// Chamber 5: one station's verdict button.
    pub fn f5_station_row(station: usize) -> Rect {
        Rect::new(808.0, 176.0 + station as f32 * 56.0, 300.0, 30.0)
    }

    /// Chamber 5: one station's lens button.
    pub fn f5_lens_btn(station: usize) -> Rect {
        Rect::new(1116.0, 176.0 + station as f32 * 56.0, 124.0, 30.0)
    }

    /// Chamber 5: one faulted station's card button.
    pub fn f5_fix_btn(station: usize) -> Rect {
        Rect::new(808.0, 210.0 + station as f32 * 56.0, 432.0, 22.0)
    }

    /// The FOE: exhibit one sight of the trace.
    pub fn f5foe_exhibit_btn(exhibit: usize) -> Rect {
        Rect::new(56.0, 128.0 + exhibit as f32 * 52.0, 300.0, 30.0)
    }

    /// The FOE: walk one of the referee's cases.
    pub fn f5foe_case_btn(case: usize) -> Rect {
        Rect::new(56.0, 348.0 + case as f32 * 44.0, 300.0, 30.0)
    }

    /// The FOE: cycle one line of the beam's card (the
    /// line's current phrasing stands as text above it).
    pub fn f5foe_card_btn(line: usize) -> Rect {
        Rect::new(808.0, 222.0 + line as f32 * 92.0, 440.0, 26.0)
    }
    /// A roster group header row on Floor 2's panel.
    pub fn roster_group(index: usize) -> Rect {
        Rect::new(808.0, 176.0 + index as f32 * 104.0, 440.0, 26.0)
    }

    /// The camp stone, hub centre.
    pub fn camp_stone() -> Rect {
        cell_rect(5, 4)
    }

    /// The room's subject block (desk / engine).
    pub fn desk() -> Rect {
        Rect::new(520.0, 208.0, 124.0, 124.0)
    }

    /// The inscription stone.
    pub fn stone() -> Rect {
        cell_rect(2, 7)
    }

    /// C1: an item row.
    pub fn c1_row(index: usize) -> Rect {
        Rect::new(808.0, 234.0 + index as f32 * 33.0, 440.0, 31.0)
    }

    /// C1: a porter toggle button within a row.
    pub fn holder_btn(item: usize, porter: usize) -> Rect {
        let row = c1_row(item);
        Rect::new(1096.0 + porter as f32 * 52.0, row.y + 2.0, 46.0, 27.0)
    }

    /// C1: a panel sub-view tab (0 packing, 1 toll).
    /// Floor 2 C1: a charter candidate button.
    pub fn f2_charter(choice: usize) -> Rect {
        Rect::new(808.0 + choice as f32 * 148.0, 388.0, 140.0, 30.0)
    }

    /// Floor 2 C1: a blind-run identification button.
    pub fn f2_run(choice: usize) -> Rect {
        Rect::new(808.0 + choice as f32 * 148.0, 452.0, 140.0, 30.0)
    }

    /// Floor 2 C1: the watch-performances button.
    pub fn f2_watch() -> Rect {
        Rect::new(808.0, 500.0, 220.0, 30.0)
    }

    /// Floor 3 Chamber 1: one report's pair button, right of
    /// the desk; the report's text stands above it, its chosen
    /// remedy below.
    pub fn f3_pair(report: usize) -> Rect {
        Rect::new(380.0, 104.0 + report as f32 * 120.0, 360.0, 30.0)
    }

    /// Floor 3 Chamber 2: one station's setting button.
    pub fn f3_station(slot: usize) -> Rect {
        Rect::new(380.0, 150.0 + slot as f32 * 90.0, 360.0, 30.0)
    }

    /// Floor 3 Chamber 3: one entry's verdict button.
    pub fn f3_shout(case: usize) -> Rect {
        Rect::new(380.0, 104.0 + case as f32 * 120.0, 170.0, 30.0)
    }

    /// Floor 3 Chamber 3: one entry's invariant button.
    pub fn f3_invariant(case: usize) -> Rect {
        Rect::new(566.0, 104.0 + case as f32 * 120.0, 174.0, 30.0)
    }

    /// Floor 3 Chamber 4: one slip's iron, by action
    /// (0 advance, 1 seal, 2 return).
    pub fn f3_slip(slip: usize, action: usize) -> Rect {
        Rect::new(
            380.0 + action as f32 * 122.0,
            130.0 + slip as f32 * 120.0,
            114.0,
            30.0,
        )
    }

    /// The Release's door on Floor 3's hub.
    pub fn door_foe3() -> Rect {
        Rect::new(600.0, 292.0, 168.0, 124.0)
    }

    /// Floor 3 Chamber 5: one Guideline line's verdict button.
    pub fn f3_check(item: usize) -> Rect {
        Rect::new(380.0, 104.0 + item as f32 * 76.0, 200.0, 30.0)
    }

    /// Floor 3 Chamber 5: the set-aside line's reason button.
    pub fn f3_na_reason() -> Rect {
        Rect::new(380.0, 500.0, 360.0, 30.0)
    }

    /// Floor 3 Chamber 5: the stamp button.
    pub fn f3_msrv() -> Rect {
        Rect::new(380.0, 556.0, 360.0, 30.0)
    }

    /// The rite's button in a room's field (Chamber 5's side
    /// desk and the Release's door share the shape).
    pub fn f3_rite_field() -> Rect {
        Rect::new(56.0, 556.0, 300.0, 30.0)
    }

    /// The Release: the take-the-slate button.
    pub fn f3_slate_take() -> Rect {
        Rect::new(380.0, 120.0, 300.0, 34.0)
    }

    /// The Release: one slate entry's verdict button.
    pub fn f3_slate_entry(entry: usize) -> Rect {
        Rect::new(380.0, 104.0 + entry as f32 * 120.0, 170.0, 30.0)
    }

    /// The Release: the reconcile button.
    pub fn f3_reconcile() -> Rect {
        Rect::new(380.0, 500.0, 360.0, 30.0)
    }

    /// The Release: the stamp button.
    pub fn f3_stamp() -> Rect {
        Rect::new(56.0, 262.0, 300.0, 30.0)
    }

    /// The Release: a lantern button (0 format, 1 lint).
    pub fn f3_lantern(kind: usize) -> Rect {
        Rect::new(56.0 + kind as f32 * 156.0, 422.0, 144.0, 30.0)
    }

    /// Floor 2 C2: a sigil toggle in a service's bound row.
    pub fn f2_bound(service: usize, sigil: usize) -> Rect {
        Rect::new(
            808.0 + sigil as f32 * 110.0,
            244.0 + service as f32 * 84.0,
            102.0,
            28.0,
        )
    }

    /// Floor 2 C3: the run-deliveries button.
    pub fn f2_run_deliveries() -> Rect {
        Rect::new(808.0, 500.0, 240.0, 30.0)
    }

    /// Floor 2 C3: an errand chip in the finding row.
    pub fn f2_errand(errand: usize) -> Rect {
        Rect::new(808.0 + errand as f32 * 148.0, 478.0, 140.0, 28.0)
    }

    /// Floor 2 C3: a kennel chip in the finding column.
    pub fn f2_kennel(kennel: usize) -> Rect {
        Rect::new(808.0, 528.0 + kennel as f32 * 30.0, 200.0, 26.0)
    }

    /// Floor 2 C4: the drive-the-round button.
    pub fn f2_drive() -> Rect {
        Rect::new(808.0, 560.0, 240.0, 30.0)
    }

    /// Floor 2 C4: a bar-label chip in one barred beast's naming
    /// row (barred-beast position, bar label).
    pub fn f2_bar(slot: usize, label: usize) -> Rect {
        Rect::new(
            808.0 + label as f32 * 148.0,
            292.0 + slot as f32 * 84.0,
            140.0,
            28.0,
        )
    }

    /// Floor 2 C5: a joining-route button.
    pub fn f2_route(route: usize) -> Rect {
        Rect::new(808.0, 352.0 + route as f32 * 76.0, 424.0, 30.0)
    }

    /// Floor 2 C5: a collision-reading chip.
    pub fn f2_reading(reading: usize) -> Rect {
        Rect::new(808.0 + reading as f32 * 148.0, 452.0, 140.0, 28.0)
    }

    /// Floor 2 hub: a Herald letter's act button, in the room.
    pub fn f2_herald_act(letter: usize) -> Rect {
        Rect::new(646.0, 468.0 + letter as f32 * 56.0, 122.0, 30.0)
    }

    pub fn panel_tab(view: usize) -> Rect {
        Rect::new(808.0 + view as f32 * 148.0, 196.0, 140.0, 30.0)
    }

    /// Case stations (chamber battle programme, PROGRAMME.md
    /// §9): Floor 1 Chamber 1's proof performed in the room,
    /// where the cream panel stood aside. All inside
    /// `rects::ROOM`, none covering the Desk, the Stone, or
    /// the core probe's click point (400, 300).
    ///
    /// The case's proof band: the desk's wants, on the room's
    /// south wall. A statement, not a control — the Prove
    /// verb files, as on the panel it replaces.
    pub fn case_slot() -> Rect {
        Rect::new(40.0, 392.0, 460.0, 32.0)
    }

    /// A case view tab (0 packing, 1 toll), under the band.
    pub fn case_tab(view: usize) -> Rect {
        Rect::new(40.0 + view as f32 * 148.0, 446.0, 140.0, 30.0)
    }

    /// A packing row at the case stations: two columns of
    /// four along the room's south floor.
    pub fn case_row(index: usize) -> Rect {
        Rect::new(
            40.0 + (index / 4) as f32 * 368.0,
            488.0 + (index % 4) as f32 * 40.0,
            328.0,
            36.0,
        )
    }

    /// A porter chip within a case row's east end.
    pub fn case_holder_btn(item: usize, porter: usize) -> Rect {
        let row = case_row(item);
        Rect::new(
            row.x + 188.0 + porter as f32 * 45.0,
            row.y + 5.0,
            42.0,
            26.0,
        )
    }

    /// A toll candidate at the case stations: a stack east of
    /// the keepers' lists.
    pub fn case_toll_btn(index: usize) -> Rect {
        Rect::new(472.0, 488.0 + index as f32 * 40.0, 264.0, 36.0)
    }

    /// The case's strike seal: a wax disc on the room's floor,
    /// east of the desk.
    pub fn case_seal() -> Rect {
        Rect::new(664.0, 340.0, 76.0, 76.0)
    }

    /// Confirm the case's strike, west of the seal.
    pub fn case_seal_confirm() -> Rect {
        Rect::new(524.0, 344.0, 128.0, 34.0)
    }

    /// Stand the case's strike down, west of the seal.
    pub fn case_seal_cancel() -> Rect {
        Rect::new(524.0, 386.0, 128.0, 34.0)
    }

    /// Reset the case's proof, at the room's north-east corner.
    pub fn case_reset() -> Rect {
        Rect::new(620.0, 88.0, 140.0, 30.0)
    }

    /// Battle scene geometry (chamber battle programme
    /// v2.1, PROGRAMME.md §13): the fight's own place — a
    /// full design-space scene, party west, monsters east,
    /// the band and the action decks south. No element
    /// covers the core probe's click point (400, 300).
    ///
    /// A monster's figure: the creature itself is the
    /// target. The Second Holder stands foremost; the
    /// Tallier's Echo behind it, higher and further — depth
    /// by placement, as the rooms do it.
    pub fn battle_monster(index: usize) -> Rect {
        match index {
            0 => Rect::new(620.0, 168.0, 240.0, 320.0),
            1 => Rect::new(892.0, 196.0, 192.0, 256.0),
            _ => Rect::new(1110.0, 168.0, 150.0, 200.0),
        }
    }

    /// A monster's plate, beneath its figure: name,
    /// epithet, HP track, and the telegraphed intent.
    pub fn battle_monster_plate(index: usize) -> Rect {
        match index {
            0 => Rect::new(596.0, 496.0, 288.0, 78.0),
            1 => Rect::new(892.0, 460.0, 252.0, 78.0),
            _ => Rect::new(1090.0, 376.0, 170.0, 78.0),
        }
    }

    /// A party figure: the delver and the keeper standing
    /// at the west, facing the monsters. The figure itself
    /// is the ally target.
    pub fn battle_party(actor: usize) -> Rect {
        match actor {
            0 => Rect::new(84.0, 268.0, 120.0, 160.0),
            _ => Rect::new(220.0, 258.0, 120.0, 160.0),
        }
    }

    /// A party plate, beneath the figures: name, poise
    /// track, and standing.
    pub fn battle_party_plate(actor: usize) -> Rect {
        Rect::new(56.0, 436.0 + actor as f32 * 70.0, 300.0, 62.0)
    }

    /// The battle band: the round and the fight's last
    /// events in words, at the scene's south-west. A
    /// statement, not a control.
    pub fn battle_band() -> Rect {
        Rect::new(40.0, 596.0, 430.0, 88.0)
    }

    /// Withdraw, at the battle scene's north-east.
    pub fn battle_withdraw() -> Rect {
        Rect::new(1100.0, 88.0, 140.0, 30.0)
    }

    /// A character's action-deck label (0 the delver's
    /// deck, 1 the keeper's).
    pub fn battle_action_label(actor: usize) -> Rect {
        Rect::new(486.0 + actor as f32 * 386.0, 592.0, 300.0, 20.0)
    }

    /// One action button: (actor, kind) — kind 0 strike,
    /// 1 mend, 2 write-in, 3 hold — two over two in the
    /// character's deck.
    pub fn battle_action(actor: usize, kind: usize) -> Rect {
        Rect::new(
            486.0 + actor as f32 * 386.0 + (kind % 2) as f32 * 158.0,
            616.0 + (kind / 2) as f32 * 36.0,
            150.0,
            32.0,
        )
    }

    /// C1: a toll candidate button.
    pub fn toll_btn(index: usize) -> Rect {
        let (x, y) = match index {
            0 => (808.0, 420.0),
            1 => (1030.0, 420.0),
            2 => (808.0, 464.0),
            _ => (1030.0, 464.0),
        };
        Rect::new(x, y, 210.0, 36.0)
    }

    /// C2: a person's row.
    pub fn c2_row(index: usize) -> Rect {
        Rect::new(808.0, 234.0 + index as f32 * 52.0, 440.0, 46.0)
    }

    /// C2: a person's block-cycle button.
    pub fn pick_btn(person: usize) -> Rect {
        let row = c2_row(person);
        Rect::new(996.0, row.y + 6.0, 244.0, 34.0)
    }

    /// C3: a lease stepper button (lease, field 0=start/1=end, dir).
    pub fn lease_step(lease: usize, field: usize, dir: i8) -> Rect {
        let y = 356.0 + lease as f32 * 44.0;
        let x = match (field, dir) {
            (0, -1) => 936.0,
            (0, _) => 1038.0,
            (1, -1) => 1096.0,
            _ => 1198.0,
        };
        Rect::new(x, y, 30.0, 32.0)
    }

    /// C4: the run button.
    pub fn run_btn() -> Rect {
        Rect::new(808.0, 304.0, 210.0, 36.0)
    }

    /// C4: the commit toggle.
    pub fn commit_btn() -> Rect {
        Rect::new(1030.0, 304.0, 210.0, 36.0)
    }

    /// C4: a record card.
    pub fn record_card(index: usize) -> Rect {
        Rect::new(808.0, 352.0 + index as f32 * 66.0, 440.0, 58.0)
    }

    /// C5: a placard row on the current page.
    pub fn c5_row(local: usize) -> Rect {
        Rect::new(808.0, 234.0 + local as f32 * 62.0, 440.0, 58.0)
    }

    /// C5: a placard's judgement button.
    pub fn judge_btn(local: usize) -> Rect {
        let row = c5_row(local);
        Rect::new(1104.0, row.y + 2.0, 136.0, 26.0)
    }

    /// C5: previous page.
    pub fn page_prev() -> Rect {
        Rect::new(1090.0, 196.0, 70.0, 30.0)
    }

    /// C5: next page.
    pub fn page_next() -> Rect {
        Rect::new(1170.0, 196.0, 70.0, 30.0)
    }

    /// FOE: a census row for uncopiable position `pos`.
    pub fn foe_row(pos: usize) -> Rect {
        Rect::new(808.0, 240.0 + pos as f32 * 30.0, 440.0, 28.0)
    }

    /// FOE: a census row's verify button.
    pub fn verify_btn(pos: usize) -> Rect {
        let row = foe_row(pos);
        Rect::new(1152.0, row.y + 1.0, 88.0, 26.0)
    }

    /// FOE: the editor-open button.
    pub fn editor_open() -> Rect {
        Rect::new(1030.0, 196.0, 210.0, 34.0)
    }

    /// Floor 2 FOE: an audit row on the desk's table.
    pub fn f2foe_row(pos: usize) -> Rect {
        Rect::new(808.0, 240.0 + pos as f32 * 34.0, 440.0, 32.0)
    }

    /// Floor 2 FOE: an audit row's exhibit button.
    pub fn f2foe_exhibit_btn(pos: usize) -> Rect {
        let row = f2foe_row(pos);
        Rect::new(1152.0, row.y + 3.0, 88.0, 26.0)
    }

    /// Floor 2 FOE: the calibrate button, under the audit table.
    pub fn f2foe_calibrate() -> Rect {
        Rect::new(808.0, 484.0, 176.0, 32.0)
    }
}

impl Game {
    // ------------------------------------------------------------------
    // Movement.
    // ------------------------------------------------------------------

    /// Whether a cell can be stood on in the current room.
    fn cell_blocked(&self, cell: (i32, i32)) -> bool {
        let (cx, cy) = cell;
        if cx < 0 || cy < 0 || cx >= ROOM_COLS || cy >= ROOM_ROWS {
            return true;
        }
        match self.screen {
            Screen::Hub
            | Screen::Floor2Hub
            | Screen::Floor3Hub
            | Screen::Floor4Hub
            | Screen::Floor5Hub
            | Screen::Floor6Hub
            | Screen::Floor7Hub
            | Screen::Floor8Hub
            | Screen::Floor9Hub
            | Screen::Floor10Hub
            | Screen::Floor11Hub
            | Screen::Floor12Hub => cy == 0 || cell == (5, 4),
            Screen::Chamber(_)
            | Screen::Floor2Chamber(_)
            | Screen::Floor3Chamber(_)
            | Screen::Floor4Chamber(_)
            | Screen::Floor5Chamber(_)
            | Screen::Floor6Chamber(_)
            | Screen::Floor7Chamber(_)
            | Screen::Floor8Chamber(_)
            | Screen::Floor9Chamber(_)
            | Screen::Floor10Chamber(_)
            | Screen::Floor11Chamber(_)
            | Screen::Floor12Chamber(_)
            | Screen::Foe
            | Screen::Floor2Foe
            | Screen::Floor3Foe
            | Screen::Floor4Foe
            | Screen::Floor5Foe
            | Screen::Floor6Foe
            | Screen::Floor8Foe
            | Screen::Floor9Foe
            | Screen::Floor10Foe
            | Screen::Floor11Foe
            | Screen::Floor12Foe
            | Screen::Floor7Foe => (8..10).contains(&cx) && (2..4).contains(&cy) || cell == (2, 7),
            Screen::Title | Screen::Battle => true,
        }
    }

    /// Send the token walking toward a cell, if it can be stood on.
    fn walk_to(&mut self, cell: (i32, i32)) {
        if !self.cell_blocked(cell) {
            self.walk_dest = Some(cell);
        }
    }

    /// Advance the combat beat clock (D-1535): one beat per
    /// [`BEAT_SECONDS`] of display time, only in Dynamic mode,
    /// only on Floor 1's FOE screen, only while no freezing
    /// overlay stands — the editor overlay does not freeze,
    /// coding under pressure is the game — and never while a
    /// gate run is in flight. The beat itself is the core's to
    /// refuse; this timer is transient and is never saved.
    fn combat_beat_update(&mut self, dt: f32) {
        if self.expedition.settings.combat_mode != crate::core::CombatMode::Dynamic {
            self.beat_timer = 0.0;
            return;
        }
        let clock_runs = self.screen == Screen::Foe
            && !self.gate_running
            && matches!(self.overlay, Overlay::None | Overlay::Editor);
        if !clock_runs {
            self.beat_timer = 0.0;
            return;
        }
        self.beat_timer += dt;
        while self.beat_timer >= BEAT_SECONDS {
            self.beat_timer -= BEAT_SECONDS;
            if self.expedition.combat_beat(1) {
                self.changed();
            }
        }
    }

    /// Advance the token.
    pub fn update(&mut self, dt: f32) {
        self.combat_beat_update(dt);
        // The presentation's blink clock (T2): advance it while the
        // surface is visible, and bump the revision when the lid
        // level moves so the shell re-renders the band.
        if self.overlay == Overlay::None
            && let Some(p) = &mut self.presentation
            && p.screen == self.screen
        {
            let before = p.blink.lid_level();
            p.blink.advance(dt, p.blink_suppress);
            if p.blink.lid_level() != before {
                self.bump();
            }
        }
        if self.overlay != Overlay::None {
            return;
        }
        let Some(dest) = self.walk_dest else { return };
        if dest == self.player_cell {
            self.walk_dest = None;
            return;
        }
        if self.expedition.settings.reduced_motion {
            self.step_timer += dt;
            if self.step_timer >= STEP_SECONDS {
                self.step_timer = 0.0;
                let (cx, cy) = self.player_cell;
                let next = if cx != dest.0 {
                    (cx + (dest.0 - cx).signum(), cy)
                } else {
                    (cx, cy + (dest.1 - cy).signum())
                };
                if self.cell_blocked(next) {
                    self.walk_dest = None;
                } else {
                    self.player_cell = next;
                    self.player_px = cell_center(next.0, next.1);
                    if next == dest {
                        self.walk_dest = None;
                    }
                }
            }
            return;
        }
        let target = cell_center(dest.0, dest.1);
        let (px, py) = self.player_px;
        let (dx, dy) = (target.0 - px, target.1 - py);
        let dist = (dx * dx + dy * dy).sqrt();
        let step = MOVE_SPEED * dt;
        if dist <= step || dist < 0.5 {
            // Arrive — unless the destination sits inside furniture
            // the straight line clipped; the cell check at walk_to
            // already refused those.
            self.player_px = target;
            self.player_cell = dest;
            self.walk_dest = None;
        } else {
            let nx = px + dx / dist * step;
            let ny = py + dy / dist * step;
            let next_cell = (
                ((nx - GRID_X) / CELL).floor() as i32,
                ((ny - GRID_Y) / CELL).floor() as i32,
            );
            if self.cell_blocked(next_cell) && next_cell != self.player_cell {
                self.walk_dest = None;
            } else {
                self.player_px = (nx, ny);
            }
        }
    }

    // ------------------------------------------------------------------
    // Pointer.
    // ------------------------------------------------------------------

    /// Pointer pressed at design coordinates.
    pub fn pointer_down(&mut self, x: f32, y: f32) {
        self.pointer_down = true;
        let hit = hit_test(self, x, y);
        if self.overlay == Overlay::Editor && hit == Some(El::EditorArea) {
            self.editor_click(x, y);
        }
        self.pointer_hit = hit;
        if hit.is_none() && self.overlay == Overlay::None && self.token_visible() {
            let cell = (
                ((x - GRID_X) / CELL).floor() as i32,
                ((y - GRID_Y) / CELL).floor() as i32,
            );
            if cell.0 >= 0 && cell.1 >= 0 && cell.0 < ROOM_COLS && cell.1 < ROOM_ROWS {
                self.walk_to(cell);
            }
        }
    }

    /// Pointer moved. (This build has no drag interactions; exhibit
    /// is tap-tap, per the design's touch mapping.)
    pub fn pointer_move(&mut self, _x: f32, _y: f32) {}

    /// Pointer released: a click is down-and-up on the same element.
    pub fn pointer_up(&mut self, x: f32, y: f32) {
        self.pointer_down = false;
        let hit = hit_test(self, x, y);
        if let Some(el) = hit
            && hit == self.pointer_hit
        {
            self.activate(el);
        }
        self.pointer_hit = None;
    }

    // ------------------------------------------------------------------
    // Keyboard.
    // ------------------------------------------------------------------

    /// An abstract key press.
    pub fn key(&mut self, key: Key) {
        match key {
            Key::Tab => {
                let els: Vec<El> = layout(self).into_iter().map(|(el, _)| el).collect();
                if els.is_empty() {
                    return;
                }
                let next = match self.focus {
                    Some(current) => els
                        .iter()
                        .position(|el| *el == current)
                        .map_or(0, |index| (index + 1) % els.len()),
                    None => 0,
                };
                self.focus = Some(els[next]);
                self.bump();
            }
            Key::Confirm => {
                if let Some(el) = self.focus {
                    // A stale focus from another screen never fires.
                    if layout(self).iter().any(|(candidate, _)| *candidate == el) {
                        self.activate(el);
                    }
                }
            }
            Key::Cancel => {
                if self.overlay != Overlay::None {
                    self.close_overlay();
                } else if self.armed.is_some()
                    || self.expedition.foe.strike == StrikePhase::Armed
                    || self.expedition.floor2.foe.strike == StrikePhase::Armed
                {
                    self.disarm();
                    self.say(StatusKind::Info, "The seal is stood down.");
                } else if self.screen != Screen::Title {
                    self.overlay = Overlay::Pause;
                    self.bump();
                }
            }
            Key::Up | Key::Down | Key::Left | Key::Right => {
                if self.overlay == Overlay::None && self.token_visible() {
                    let (cx, cy) = self.player_cell;
                    let dest = match key {
                        Key::Up => (cx, cy - 1),
                        Key::Down => (cx, cy + 1),
                        Key::Left => (cx - 1, cy),
                        _ => (cx + 1, cy),
                    };
                    self.walk_to(dest);
                }
            }
            Key::Examine => self.do_verb(Verb::Examine),
            Key::Read => self.do_verb(Verb::Read),
            Key::Enumerate => self.do_verb(Verb::Enumerate),
            Key::Exhibit => {
                if self.screen == Screen::Foe {
                    self.do_verb(Verb::Exhibit);
                } else {
                    self.do_verb(Verb::Prove);
                }
            }
            Key::Hint => self.do_verb(Verb::Hint),
            Key::Map => {
                self.overlay = Overlay::Map;
                self.bump();
            }
            Key::Log => {
                self.overlay = Overlay::Log;
                self.bump();
            }
            Key::Codex => {
                self.overlay = Overlay::Codex;
                self.bump();
            }
            Key::Menu => {
                // The menu is the shell's: every screen but the
                // title has one. (R3-S6's guide key was the
                // hub's alone; the shell UI rung generalised it
                // when the header band came down.)
                if self.screen != Screen::Title {
                    self.overlay = Overlay::Menu;
                    self.bump();
                }
            }
        }
    }

    /// Close the current overlay, persisting what it held.
    fn close_overlay(&mut self) {
        if self.overlay == Overlay::Editor {
            // Closing the editor abandons a pending snippet
            // filing; the draft itself is kept — edits write
            // through to the battle record as they are made.
            self.fight_edit = None;
            self.changed();
        }
        self.overlay = Overlay::None;
        self.bump();
    }

    /// Stand down any armed strike, silently.
    fn disarm(&mut self) {
        self.armed = None;
        self.expedition.floor8.foe.strike = StrikePhase::Idle;
        self.expedition.floor9.foe.strike = StrikePhase::Idle;
        if self.expedition.foe.strike == StrikePhase::Armed {
            self.expedition.foe_disarm_strike();
        }
        if self.expedition.floor2.foe.strike == StrikePhase::Armed {
            self.expedition.floor2_foe_disarm_strike();
        }
    }

    // ------------------------------------------------------------------
    // Verbs.
    // ------------------------------------------------------------------

    /// A bottom-bar verb (or its key).
    pub fn do_verb(&mut self, verb: Verb) {
        if self.overlay != Overlay::None && verb != Verb::Map {
            return;
        }
        self.disarm_unless_seal();
        if verb != Verb::Examine {
            self.presentation = None;
        }
        match verb {
            Verb::Examine => {
                let text = match self.screen {
                    Screen::Chamber(index) => EXAMINE_TEXTS[index],
                    Screen::Floor2Chamber(index) => F2_EXAMINE_TEXTS[index],
                    Screen::Floor3Chamber(index) => F3_EXAMINE_TEXTS[index],
                    Screen::Floor4Chamber(index) => content::F4_EXAMINE_TEXTS[index],
                    Screen::Floor5Chamber(index) => content::F5_EXAMINE_TEXTS[index],
                    Screen::Floor6Chamber(index) => content::F6_EXAMINE_TEXTS[index],
                    Screen::Floor7Chamber(index) => content::F7_EXAMINE_TEXTS[index],
                    Screen::Floor8Chamber(index) => content::F8_EXAMINE_TEXTS[index],
                    Screen::Foe => {
                        "The hoard-engine: a ledger the size of a door, turning its \
                         pages by itself, smiling with every leaf."
                    }
                    Screen::Floor2Foe => {
                        "The admission desk: seven slips under a brass weight, a \
                         brazier burning at the door for the calibration, and the \
                         Menagerie watching its own table be read."
                    }
                    Screen::Floor4Foe => {
                        "The master foundation: five load-bearing stones \
                         under a settling arch, a dimension book in a \
                         frame, and a plumb line hanging still beside \
                         stones nobody has measured in a generation."
                    }
                    Screen::Floor5Foe => {
                        "The shared beam: six cells in a gauze-hung \
                         frame, borrowed at both ends, chalked with \
                         addresses — and a fullness in the gauze \
                         behind it, shaped almost like a seventh cell."
                    }
                    Screen::Floor6Foe => {
                        "The broken staff: three lawful states enamelled \
                         on its shaft, a fourth mark budding between \
                         shared and exclusive, and a counter beside it \
                         reading a number the state does not hold."
                    }
                    Screen::Floor8Foe => {
                        "The state box stays at state 1 while previous-watch bells ring. Inspect seal and generation, never sound alone."
                    }
                    Screen::Floor7Foe => {
                        "The standing loom: two servants frozen mid-claim \
                         on two stairs, each holding one stair and \
                         reaching for the other — and the pattern that \
                         wears them both, watching you watch them."
                    }
                    Screen::Floor3Foe => {
                        "The Gatehouse Release: a great door, a lantern \
                         burning before its keeper came, and a slate that \
                         claims three passes."
                    }
                    Screen::Hub => {
                        "The vaults: five chamber doors, the Hoard's door, and the \
                         stairs — shut, for now."
                    }
                    Screen::Floor2Hub => {
                        "The Menagerie Grounds: five chamber doors, the roster \
                         board, and the Menagerie watching from its wide door."
                    }
                    Screen::Floor3Hub => {
                        "The Gatehouse: five desks, a checklist on the wall, \
                         and a green lantern over a release nobody inspected."
                    }
                    Screen::Floor4Hub => {
                        "The Foundation Galleries: five galleries of stones, \
                         each stencilled with its true dimensions, and a \
                         plumb line hanging in every room."
                    }
                    Screen::Floor5Hub => {
                        "The Veilworks: five workshops behind gauze, a sharp \
                         tool on every bench, and the Veilwalker watching \
                         hands, not faces."
                    }
                    Screen::Floor6Hub => {
                        "The Lockheart: strongboxes in a quiet warren, \
                         reading hearts behind glass, and every chest \
                         posting the rules of its own opening."
                    }
                    Screen::Floor7Hub => {
                        "The Loom of Many Hands: long halls of looms, \
                         charters on every wall, and many hands pulling \
                         one thread under a single posted order."
                    }
                    Screen::Floor9Foe => content::HOARDSTONE_TEXT,
                    Screen::Floor10Foe => content::TREATYSTONE_TEXT,
                    Screen::Floor11Foe => content::RUNESTONE_TEXT,
                    Screen::Floor12Foe => content::CELLSTONE_TEXT,
                    Screen::Floor9Hub => content::FLOOR9_INTRO,
                    Screen::Floor10Hub => content::FLOOR10_INTRO,
                    Screen::Floor11Hub => content::FLOOR11_INTRO,
                    Screen::Floor12Hub => content::FLOOR12_INTRO,
                    Screen::Floor11Chamber(index) => content::F11_EXAMINE_TEXTS[index],
                    Screen::Floor12Chamber(index) => content::F12_EXAMINE_TEXTS[index],
                    Screen::Floor9Chamber(index) => content::F9_EXAMINE_TEXTS[index],
                    Screen::Floor10Chamber(index) => content::F10_EXAMINE_TEXTS[index],
                    Screen::Floor8Hub => {
                        "The Stillroom of Hours: suspended bells and sleeping messengers, time kept in jars."
                    }
                    Screen::Battle => {
                        "Two shapes out of the chamber's own keeping: the Second \
                         Holder, still gripping the saw that was given to another, \
                         and the Tallier's Echo, counting itself twice."
                    }
                    Screen::Title => return,
                };
                self.open_presentation(text);
                self.say(StatusKind::Info, text);
            }
            Verb::Read => {
                self.overlay = Overlay::Reading(ReadingKind::Inscription);
                self.bump();
            }
            Verb::Enumerate => {
                if self.screen == Screen::Floor9Foe {
                    let result = self.expedition.floor9_foe_exhibit(0);
                    match result {
                        Ok(s) => self.say(StatusKind::Info, s),
                        Err(e) => self.say(StatusKind::Refusal, e.0),
                    }
                    self.changed();
                    return;
                }
                if self.screen == Screen::Floor8Foe {
                    let result = self.expedition.floor8_foe_exhibit(0);
                    match result {
                        Ok(s) => self.say(StatusKind::Info, s),
                        Err(e) => self.say(StatusKind::Refusal, e.0),
                    }
                    self.changed();
                } else if self.screen == Screen::Floor7Foe {
                    let first = !self.expedition.floor7.foe.exhibits[0];
                    match self.expedition.floor7_foe_show_exhibit(0) {
                        Ok(()) => {
                            if first {
                                self.expedition.log_push(
                                    "The Seamstress's first exhibit was shown: \
                                     each servant's claim order, spoken aloud.",
                                );
                            }
                            self.say(
                                StatusKind::Good,
                                "Ansel claims the North Stair, then the South. \
                                 Berta claims the South Stair, then the North. \
                                 The orders are spoken aloud — and they are \
                                 exact opposites.",
                            );
                        }
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
                if self.screen == Screen::Floor6Foe {
                    let first = !self.expedition.floor6.foe.exhibits[0];
                    match self.expedition.floor6_foe_exhibit(0) {
                        Ok(text) => {
                            if first {
                                self.expedition.log_push(
                                    "The staff's first sight was exhibited: the staff's own census.",
                                );
                            }
                            self.say(StatusKind::Good, text);
                        }
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
                if self.screen == Screen::Floor5Foe {
                    let first = !self.expedition.floor5.foe.exhibits[0];
                    match self.expedition.floor5_foe_exhibit(0) {
                        Ok(text) => {
                            if first {
                                self.expedition.log_push(
                                    "The trace's first sight was exhibited: a live shared loan.",
                                );
                            }
                            self.say(StatusKind::Good, text);
                        }
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
                if self.screen == Screen::Floor4Foe {
                    let first = !self.expedition.floor4.foe.book_taken;
                    self.expedition.floor4_foe_take_book();
                    if first {
                        self.expedition
                            .log_push("The dimension book was taken down for the re-survey.");
                    }
                    self.say(
                        StatusKind::Info,
                        "The book is down: five load-bearing entries in a \
                         beautiful hand. Drop the line on every stone it \
                         names — the book cannot acquit itself.",
                    );
                    self.changed();
                }
                if self.screen == Screen::Floor2Foe {
                    let first = !self.expedition.floor2.foe.audit_taken;
                    self.expedition.floor2_foe_take_audit();
                    if first {
                        self.expedition
                            .log_push("The desk's admissions were taken into audit.");
                    }
                    self.say(
                        StatusKind::Info,
                        format!(
                            "The audit is taken: {} admissions on the desk's table. \
                             Exhibit each beast's sigils against its post's bound; \
                             name the one admission whose slip and sigils disagree.",
                            content::FOE_ADMISSIONS.len()
                        ),
                    );
                    self.changed();
                }
                if self.screen == Screen::Foe {
                    let first = !self.expedition.foe.enumerated;
                    self.expedition.foe_enumerate();
                    if first {
                        self.expedition
                            .log_push("The master plan was enumerated into a census.");
                    }
                    let rows = puzzles::foe_census().rows.len();
                    self.say(
                        StatusKind::Info,
                        format!(
                            "The census is taken: {rows} items on the master plan. \
                             Verify each uncopiable row; exhibit the one that lies."
                        ),
                    );
                    self.changed();
                }
            }
            Verb::Exhibit => {
                if self.screen == Screen::Foe {
                    match puzzles::foe_double_row() {
                        Some(row) => self.exhibit_foe_row(row),
                        None => self.say(StatusKind::Refusal, "the census shows no seam"),
                    }
                }
            }
            Verb::Prove => {
                if self.screen == Screen::Battle {
                    self.say(
                        StatusKind::Refusal,
                        "The room is held — drive off the monsters before \
                         the proof can be performed.",
                    );
                    self.bump();
                    return;
                }
                if let Screen::Chamber(index) = self.screen {
                    if index == 0 && self.expedition.battle_standing(1, 0) {
                        self.say(
                            StatusKind::Refusal,
                            "The room is held — drive off the monsters before                              the proof can be performed.",
                        );
                        self.bump();
                        return;
                    }
                    match self.expedition.file_proof(index) {
                        Ok(text) => {
                            self.expedition
                                .log_push(format!("Proof filed in {}.", CHAMBERS[index].name));
                            self.say(StatusKind::Good, text);
                        }
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
                if let Screen::Floor2Chamber(index) = self.screen {
                    match self.expedition.floor2_file_proof(index) {
                        Ok(text) => {
                            self.expedition.log_push(format!(
                                "Proof filed in {}.",
                                content::MENAGERIE_CHAMBERS[index].name
                            ));
                            self.say(StatusKind::Good, text);
                        }
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
                if let Screen::Floor3Chamber(index) = self.screen {
                    match self.expedition.floor3_file_proof(index) {
                        Ok(text) => {
                            self.expedition.log_push(format!(
                                "Proof filed in {}.",
                                content::GATEHOUSE_CHAMBERS[index].name
                            ));
                            self.say(StatusKind::Good, text);
                        }
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
                if let Screen::Floor7Chamber(index) = self.screen {
                    match self.expedition.floor7_file_proof(index) {
                        Ok(text) => {
                            self.expedition.log_push(format!(
                                "Proof filed in {}.",
                                content::LOOM_CHAMBERS[index].name
                            ));
                            self.say(StatusKind::Good, text);
                        }
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
                if self.screen == Screen::Floor8Foe {
                    let result = self.expedition.floor8_foe_prove();
                    match result {
                        Ok(s) => self.say(StatusKind::Good, s),
                        Err(e) => self.say(StatusKind::Refusal, e.0),
                    }
                    self.changed();
                    return;
                }
                if self.screen == Screen::Floor9Foe {
                    let result = self.expedition.floor9_foe_prove();
                    match result {
                        Ok(s) => self.say(StatusKind::Good, s),
                        Err(e) => self.say(StatusKind::Refusal, e.0),
                    }
                    self.changed();
                    return;
                }
                if self.screen == Screen::Floor11Foe {
                    let result = self.expedition.floor11_foe_prove();
                    match result {
                        Ok(s) => self.say(StatusKind::Good, s),
                        Err(e) => self.say(StatusKind::Refusal, e.0),
                    }
                    self.changed();
                    return;
                }
                if self.screen == Screen::Floor12Foe {
                    let result = self.expedition.floor12_foe_prove();
                    match result {
                        Ok(s) => self.say(StatusKind::Good, s),
                        Err(e) => self.say(StatusKind::Refusal, e.0),
                    }
                    self.changed();
                    return;
                }
                if self.screen == Screen::Floor10Foe {
                    let result = self.expedition.floor10_foe_prove();
                    match result {
                        Ok(s) => self.say(StatusKind::Good, s),
                        Err(e) => self.say(StatusKind::Refusal, e.0),
                    }
                    self.changed();
                    return;
                }
                if let Screen::Floor9Chamber(index) = self.screen {
                    match self.expedition.floor9_file_proof(index) {
                        Ok(text) => self.say(StatusKind::Good, text),
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
                if let Screen::Floor11Chamber(index) = self.screen {
                    match self.expedition.floor11_file_proof(index) {
                        Ok(text) => self.say(StatusKind::Good, text),
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                    return;
                }
                if let Screen::Floor12Chamber(index) = self.screen {
                    match self.expedition.floor12_file_proof(index) {
                        Ok(text) => self.say(StatusKind::Good, text),
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                    return;
                }
                if let Screen::Floor10Chamber(index) = self.screen {
                    match self.expedition.floor10_file_proof(index) {
                        Ok(text) => self.say(StatusKind::Good, text),
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
                if let Screen::Floor8Chamber(index) = self.screen {
                    match self.expedition.floor8_file_proof(index) {
                        Ok(text) => {
                            self.expedition.log_push(format!(
                                "Proof filed in {}.",
                                content::HOUR_CHAMBERS[index].name
                            ));
                            self.say(StatusKind::Good, text);
                        }
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
                if let Screen::Floor6Chamber(index) = self.screen {
                    match self.expedition.floor6_file_proof(index) {
                        Ok(text) => {
                            self.expedition.log_push(format!(
                                "Proof filed in {}.",
                                content::LOCK_CHAMBERS[index].name
                            ));
                            self.say(StatusKind::Good, text);
                        }
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
                if let Screen::Floor5Chamber(index) = self.screen {
                    match self.expedition.floor5_file_proof(index) {
                        Ok(text) => {
                            self.expedition.log_push(format!(
                                "Proof filed in {}.",
                                content::VEIL_CHAMBERS[index].name
                            ));
                            self.say(StatusKind::Good, text);
                        }
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
                if let Screen::Floor4Chamber(index) = self.screen {
                    match self.expedition.floor4_file_proof(index) {
                        Ok(text) => {
                            self.expedition.log_push(format!(
                                "Proof filed in {}.",
                                content::FOUNDATION_CHAMBERS[index].name
                            ));
                            self.say(StatusKind::Good, text);
                        }
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
            }
            Verb::Hint => {
                if self.screen == Screen::Floor9Foe {
                    self.expedition.floor9.foe_hints_used =
                        self.expedition.floor9.foe_hints_used.max(1);
                    self.hint_showing = self.expedition.floor9.foe_hints_used;
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                    return;
                }
                if self.screen == Screen::Floor11Foe {
                    self.expedition.floor11.foe_hints_used =
                        self.expedition.floor11.foe_hints_used.max(1);
                    self.hint_showing = self.expedition.floor11.foe_hints_used;
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                    return;
                }
                if self.screen == Screen::Floor12Foe {
                    self.expedition.floor12.foe_hints_used =
                        self.expedition.floor12.foe_hints_used.max(1);
                    self.hint_showing = self.expedition.floor12.foe_hints_used;
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                    return;
                }
                if self.screen == Screen::Floor10Foe {
                    self.expedition.floor10.foe_hints_used =
                        self.expedition.floor10.foe_hints_used.max(1);
                    self.hint_showing = self.expedition.floor10.foe_hints_used;
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                    return;
                }
                if let Screen::Floor9Chamber(index) = self.screen {
                    let hints = &mut self.expedition.floor9.chambers[index].hints_used;
                    *hints = (*hints).max(1);
                    self.hint_showing = *hints;
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                    return;
                }
                if let Screen::Floor11Chamber(index) = self.screen {
                    let hints = &mut self.expedition.floor11.chambers[index].hints_used;
                    *hints = (*hints).max(1);
                    self.hint_showing = *hints;
                    if self.hint_showing == 4 {
                        self.expedition.floor11.chambers[index].facet = false;
                    }
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                    return;
                }
                if let Screen::Floor12Chamber(index) = self.screen {
                    let hints = &mut self.expedition.floor12.chambers[index].hints_used;
                    *hints = (*hints).max(1);
                    self.hint_showing = *hints;
                    if self.hint_showing == 4 {
                        self.expedition.floor12.chambers[index].facet = false;
                    }
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                    return;
                }
                if let Screen::Floor10Chamber(index) = self.screen {
                    let hints = &mut self.expedition.floor10.chambers[index].hints_used;
                    *hints = (*hints).max(1);
                    self.hint_showing = *hints;
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                    return;
                }
                if let Screen::Floor8Chamber(index) = self.screen {
                    if self.expedition.floor8_hints_used(index) == 0 {
                        self.expedition.floor8_view_hint(index);
                    }
                    self.hint_showing = self.expedition.floor8_hints_used(index).max(1);
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                } else if let Screen::Floor7Chamber(index) = self.screen {
                    if self.expedition.floor7_hints_used(index) == 0 {
                        self.expedition.floor7_view_hint(index);
                    }
                    self.hint_showing = self.expedition.floor7_hints_used(index).max(1);
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                } else if let Screen::Floor6Chamber(index) = self.screen {
                    if self.expedition.floor6_hints_used(index) == 0 {
                        self.expedition.floor6_view_hint(index);
                    }
                    self.hint_showing = self.expedition.floor6_hints_used(index).max(1);
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                } else if let Screen::Floor5Chamber(index) = self.screen {
                    if self.expedition.floor5_hints_used(index) == 0 {
                        self.expedition.floor5_view_hint(index);
                    }
                    self.hint_showing = self.expedition.floor5_hints_used(index).max(1);
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                } else if let Screen::Floor4Chamber(index) = self.screen {
                    if self.expedition.floor4_hints_used(index) == 0 {
                        self.expedition.floor4_view_hint(index);
                    }
                    self.hint_showing = self.expedition.floor4_hints_used(index).max(1);
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                } else if let Screen::Floor3Chamber(index) = self.screen {
                    if self.expedition.floor3_hints_used(index) == 0 {
                        self.expedition.floor3_view_hint(index);
                    }
                    self.hint_showing = self.expedition.floor3_hints_used(index).max(1);
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                } else if let Screen::Floor2Chamber(index) = self.screen {
                    if self.expedition.floor2_hints_used(index) == 0 {
                        self.expedition.floor2_view_hint(index);
                    }
                    self.hint_showing = self.expedition.floor2_hints_used(index).max(1);
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                } else if self.screen == Screen::Floor2Foe {
                    if self.expedition.floor2_foe_hints_used() == 0 {
                        self.expedition.floor2_foe_view_hint();
                    }
                    self.hint_showing = self.expedition.floor2_foe_hints_used().max(1);
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                } else if self.screen == Screen::Floor8Foe {
                    self.expedition.floor8.foe_hints_used =
                        self.expedition.floor8.foe_hints_used.max(1);
                    self.hint_showing = self.expedition.floor8.foe_hints_used;
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                } else if self.screen == Screen::Floor7Foe {
                    if self.expedition.floor7_foe_hints_used() == 0 {
                        self.expedition.floor7_foe_view_hint();
                    }
                    self.hint_showing = self.expedition.floor7_foe_hints_used().max(1);
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                } else if self.screen == Screen::Floor6Foe {
                    if self.expedition.floor6_foe_hints_used() == 0 {
                        self.expedition.floor6_foe_view_hint();
                    }
                    self.hint_showing = self.expedition.floor6_foe_hints_used().max(1);
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                } else if self.screen == Screen::Floor5Foe {
                    if self.expedition.floor5_foe_hints_used() == 0 {
                        self.expedition.floor5_foe_view_hint();
                    }
                    self.hint_showing = self.expedition.floor5_foe_hints_used().max(1);
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                } else if self.screen == Screen::Floor4Foe {
                    if self.expedition.floor4_foe_hints_used() == 0 {
                        self.expedition.floor4_foe_view_hint();
                    }
                    self.hint_showing = self.expedition.floor4_foe_hints_used().max(1);
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                } else if self.screen == Screen::Floor3Foe {
                    if self.expedition.floor3_foe_hints_used() == 0 {
                        self.expedition.floor3_foe_view_hint();
                    }
                    self.hint_showing = self.expedition.floor3_foe_hints_used().max(1);
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                } else if let Some(challenge) = self.current_challenge() {
                    if self.expedition.hints_used(challenge) == 0 {
                        self.expedition.view_hint(challenge);
                    }
                    self.hint_showing = self.expedition.hints_used(challenge).max(1);
                    self.overlay = Overlay::Reading(ReadingKind::Hint);
                    self.changed();
                }
            }
            Verb::Map => {
                self.overlay = Overlay::Map;
                self.bump();
            }
        }
    }

    /// The disarm rule: any act other than working the seal stands
    /// an armed strike down.
    fn disarm_unless_seal(&mut self) {
        self.disarm();
    }

    /// Exhibit a FOE census row, narrating exposure when it lands.
    fn exhibit_foe_row(&mut self, row: usize) {
        let was = self.expedition.foe.state;
        match self.expedition.foe_exhibit_row(row) {
            Ok(text) => {
                if self.expedition.foe.state == FoeState::Exposed && was != FoeState::Exposed {
                    self.expedition
                        .log_push("The Borrowed Hoard stands exposed.");
                    self.say(
                        StatusKind::Good,
                        "The census is complete and the seam is exhibited: THE \
                         BORROWED HOARD STANDS EXPOSED. What remains is the Hoard \
                         itself — write it, and pass the gate.",
                    );
                } else {
                    self.say(StatusKind::Good, text);
                }
            }
            Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
        }
        self.changed();
    }

    /// Verify a FOE census row, narrating exposure when it lands.
    fn verify_foe_row(&mut self, row: usize) {
        let was = self.expedition.foe.state;
        match self.expedition.foe_verify_row(row) {
            Ok(()) => {
                if self.expedition.foe.state == FoeState::Exposed && was != FoeState::Exposed {
                    self.expedition
                        .log_push("The Borrowed Hoard stands exposed.");
                    self.say(
                        StatusKind::Good,
                        "The last verification lands and the census is complete: \
                         THE BORROWED HOARD STANDS EXPOSED.",
                    );
                } else {
                    self.say(StatusKind::Info, "Verified — the row stands as counted.");
                }
            }
            Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
        }
        self.changed();
    }

    /// Exhibit a Floor 2 audit row, narrating exposure when it lands.
    fn exhibit_foe2_row(&mut self, row: usize) {
        let was = self.expedition.floor2.foe.state;
        match self.expedition.floor2_foe_exhibit(row) {
            Ok(text) => {
                if self.expedition.floor2.foe.state == FoeState::Exposed && was != FoeState::Exposed
                {
                    self.expedition.log_push("The Menagerie stands exposed.");
                    self.say(
                        StatusKind::Good,
                        "The audit is complete and the Lens calibrated: THE \
                         MENAGERIE STANDS EXPOSED. What remains is the Desk \
                         itself — re-post the bound, and pass the gate.",
                    );
                } else {
                    self.say(StatusKind::Good, text);
                }
            }
            Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
        }
        self.changed();
    }

    /// Name a Floor 2 disagreement, narrating exposure when it lands.
    fn name_foe2_disagreement(&mut self, row: usize) {
        let was = self.expedition.floor2.foe.state;
        match self.expedition.floor2_foe_name_disagreement(row) {
            Ok(text) => {
                if self.expedition.floor2.foe.state == FoeState::Exposed && was != FoeState::Exposed
                {
                    self.expedition.log_push("The Menagerie stands exposed.");
                    self.say(
                        StatusKind::Good,
                        "The seam is named and the proof complete: THE MENAGERIE \
                         STANDS EXPOSED. What remains is the Desk itself — \
                         re-post the bound, and pass the gate.",
                    );
                } else {
                    self.say(StatusKind::Good, text);
                }
            }
            Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
        }
        self.changed();
    }

    /// Calibrate the Lens against the brazier, narrating
    /// exposure when the record completes the proof.
    fn calibrate_foe2(&mut self) {
        let was = self.expedition.floor2.foe.state;
        match self.expedition.floor2_foe_calibrate() {
            Ok(text) => {
                if self.expedition.floor2.foe.state == FoeState::Exposed && was != FoeState::Exposed
                {
                    self.expedition.log_push("The Menagerie stands exposed.");
                    self.say(
                        StatusKind::Good,
                        "The calibration lands and the audit is whole: THE \
                         MENAGERIE STANDS EXPOSED. What remains is the Desk \
                         itself — re-post the bound, and pass the gate.",
                    );
                } else {
                    self.say(StatusKind::Good, text);
                }
            }
            Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
        }
        self.changed();
    }
    // ------------------------------------------------------------------
    // Activation: every element's one behaviour.
    // ------------------------------------------------------------------

    /// Activate an element (click, tap, or keyboard confirm).
    pub fn activate(&mut self, el: El) {
        if !matches!(
            el,
            El::Seal | El::SealConfirm | El::SealCancel | El::Chip(Verb::Prove)
        ) {
            self.disarm_unless_seal();
        }
        // The chamber battle (v2, PROGRAMME.md §6): while
        // Floor 1 Chamber 1's encounter stands, its stations
        // are barred — the layout does not emit them, and a
        // keyboard-driven activation is refused the same way.
        if matches!(self.screen, Screen::Chamber(0) | Screen::Battle)
            && self.expedition.battle_standing(1, 0)
            && matches!(
                el,
                El::HolderToggle(..)
                    | El::PanelTab(_)
                    | El::TollChoice(_)
                    | El::Seal
                    | El::SealConfirm
            )
        {
            self.say(
                StatusKind::Refusal,
                "The room is held — drive off the monsters before the proof                  can be performed.",
            );
            self.bump();
            return;
        }
        match el {
            El::Begin => self.begin(),
            El::Continue => self.continue_expedition(),
            El::Setting(index) => self.apply_setting(index),
            El::TabFloor => self.enter_screen(Screen::Hub),
            El::TabMap => {
                self.overlay = Overlay::Map;
                self.bump();
            }
            El::TabLog => {
                self.overlay = Overlay::Log;
                self.bump();
            }
            El::TabCodex => {
                self.overlay = Overlay::Codex;
                self.bump();
            }
            El::TabMenu => {
                self.overlay = Overlay::Menu;
                self.bump();
            }
            El::PauseBtn => {
                self.overlay = Overlay::Pause;
                self.bump();
            }
            El::DoorChamber(index) => {
                let index = index as usize;
                if index > 0 && self.expedition.chambers[index - 1].state != ChamberState::Repaired
                {
                    self.say(
                        StatusKind::Refusal,
                        format!(
                            "The Oathwarden bars this door until {} stands repaired — \
                             the chambers teach in order.",
                            CHAMBERS[index - 1].name
                        ),
                    );
                } else if index == 0 && self.expedition.battle_standing(1, 0) {
                    // The held room (PROGRAMME.md §13): the door
                    // opens the battle scene, not the room — the
                    // monsters stand between the party and the
                    // proof. Once the encounter is won, this same
                    // door opens the room below.
                    self.enter_screen(Screen::Battle);
                    self.say(
                        StatusKind::Info,
                        format!(
                            "Chamber {} — {}. The room is held: its monsters \
                             stand in the battle ground before the proof.",
                            index + 1,
                            CHAMBERS[index].name
                        ),
                    );
                } else {
                    self.enter_screen(Screen::Chamber(index));
                    self.say(
                        StatusKind::Info,
                        format!(
                            "Chamber {} — {}. {}",
                            index + 1,
                            CHAMBERS[index].name,
                            CHAMBERS[index].room
                        ),
                    );
                }
            }
            El::DoorFoe => {
                self.enter_screen(Screen::Foe);
                self.say(
                    StatusKind::Info,
                    "The Borrowed Hoard. Audit it, expose it, replace it, strike it.",
                );
            }
            El::DoorFoe2 => {
                self.enter_screen(Screen::Floor2Foe);
                self.say(
                    StatusKind::Info,
                    "The Menagerie at its desk. Audit the admissions, name the \
                     seam, calibrate the Lens, re-post the bound.",
                );
            }
            El::DoorStairs => {
                self.overlay = Overlay::Reading(ReadingKind::Stairs);
                self.bump();
            }
            El::DoorFloor4 => {
                let unmet = if self.expedition.floor4_reachable() {
                    None
                } else {
                    self.expedition
                        .stairs_clauses()
                        .iter()
                        .find(|(lit, _)| !lit)
                        .map(|(_, clause)| clause.clone())
                };
                match unmet {
                    None => {
                        self.enter_screen(Screen::Floor4Hub);
                        self.say(StatusKind::Info, content::FLOOR4_INTRO);
                    }
                    Some(clause) => {
                        self.say(
                            StatusKind::Refusal,
                            format!(
                                "The stairs answer by their inscription: \
                                 {clause} — not yet."
                            ),
                        );
                    }
                }
                self.bump();
            }

            El::DoorFloor3 => {
                if self.expedition.floor3_reachable() {
                    self.enter_screen(Screen::Floor3Hub);
                    self.say(
                        StatusKind::Info,
                        "Floor 3 — The Gatehouse. The Gatewright keeps the \
                         release office; every surface the guild sends out is \
                         inspected here.",
                    );
                } else {
                    self.say(
                        StatusKind::Refusal,
                        "The Gatehouse opens when both valley FOEs have fallen",
                    );
                }
                self.bump();
            }

            El::DoorFloor2 => {
                if self.expedition.floor2_reachable() {
                    self.enter_screen(Screen::Floor2Hub);
                    self.say(
                        StatusKind::Info,
                        "Floor 2 — The Menagerie Grounds. The Sigilwright keeps \
                         the roster; every beast is described by what it can do.",
                    );
                } else {
                    self.say(
                        StatusKind::Refusal,
                        "The way down is barred until the Borrowed Hoard has fallen",
                    );
                }
            }
            El::DoorFloor5 => {
                if self.expedition.floor5_reachable() {
                    self.enter_screen(Screen::Floor5Hub);
                    self.say(StatusKind::Info, content::FLOOR5_INTRO);
                } else {
                    self.say(
                        StatusKind::Refusal,
                        "The gauze door is barred until the Foundation \
                         Galleries stand complete — five chambers repaired \
                         and the Crooked Foundation fallen.",
                    );
                }
            }

            El::DoorFloor6 => {
                if self.expedition.floor6_reachable() {
                    self.enter_screen(Screen::Floor6Hub);
                    self.say(StatusKind::Info, content::FLOOR6_INTRO);
                } else {
                    self.say(
                        StatusKind::Refusal,
                        "The heart door is barred until the Veilworks \
                         stands charted through its third chamber — the \
                         Pointer Walks, the Two Tenants, and the Contract \
                         Cards repaired.",
                    );
                }
            }

            El::DoorFloor9 => {
                if self.expedition.floor9_reachable() {
                    self.enter_screen(Screen::Floor9Hub);
                    self.say(StatusKind::Info, content::FLOOR9_INTRO);
                } else {
                    self.say(StatusKind::Refusal, "The Hoard Beneath is barred: the Veilworks must stand complete — five chambers repaired and the Thing Behind the Veil fallen.");
                }
            }
            El::DoorFloor11 => {
                if self.screen != Screen::Floor2Hub {
                    return;
                }
                if self.expedition.floor11_reachable() {
                    self.enter_screen(Screen::Floor11Hub);
                    self.say(StatusKind::Info, content::FLOOR11_INTRO);
                } else {
                    self.say(StatusKind::Refusal, "The Second Tongue is barred: FOE 2 must fall and Stratum III must open (FOEs 4 and 5, plus two of 6, 7, 8).");
                }
            }
            El::DoorFloor12 => {
                if self.screen != Screen::Floor5Hub {
                    return;
                }
                if self.expedition.floor12_reachable() {
                    self.enter_screen(Screen::Floor12Hub);
                    self.say(StatusKind::Info, content::FLOOR12_INTRO);
                } else {
                    self.say(StatusKind::Refusal, "The Cell Without Windows is barred: Stratum III must stand open and the Veilworks must stand complete — five chambers repaired and the Thing Behind the Veil fallen.");
                }
            }
            El::Floor11Door(index) => {
                if self.screen != Screen::Floor11Hub || !self.expedition.floor11_reachable() {
                    return;
                }
                let index = usize::from(index);
                if index >= 5 {
                    self.say(
                        StatusKind::Refusal,
                        "This press awaits its commissioned trial.",
                    );
                } else if index > 0
                    && self.expedition.floor11.chambers[index - 1].state != ChamberState::Repaired
                {
                    self.say(StatusKind::Refusal, "Repair the prior chamber first.");
                } else {
                    self.enter_screen(Screen::Floor11Chamber(index));
                    self.say(StatusKind::Info, content::RUNE_CHAMBERS[index].inscription);
                }
            }
            El::Floor12Door(index) => {
                if self.screen != Screen::Floor12Hub || !self.expedition.floor12_reachable() {
                    return;
                }
                let index = usize::from(index);
                if index >= floor12_frontier() {
                    self.say(
                        StatusKind::Refusal,
                        "This press awaits its commissioned trial.",
                    );
                } else if index > 0
                    && self.expedition.floor12.chambers[index - 1].state != ChamberState::Repaired
                {
                    self.say(StatusKind::Refusal, "Repair the prior chamber first.");
                } else {
                    self.enter_screen(Screen::Floor12Chamber(index));
                    self.say(StatusKind::Info, content::CELL_CHAMBERS[index].inscription);
                }
            }
            El::F11Return => {
                if matches!(self.screen, Screen::Floor11Chamber(_) | Screen::Floor11Foe) {
                    self.enter_screen(Screen::Floor11Hub);
                    self.say(StatusKind::Info, content::FLOOR11_INTRO);
                }
            }
            El::F12Return => {
                if matches!(self.screen, Screen::Floor12Chamber(_) | Screen::Floor12Foe) {
                    self.enter_screen(Screen::Floor12Hub);
                    self.say(StatusKind::Info, content::FLOOR12_INTRO);
                }
            }
            El::F11ReadPage(page) => {
                if self.screen == Screen::Floor11Chamber(1) && page < 4 {
                    self.f11_page = page;
                    self.overlay = Overlay::Reading(ReadingKind::Inscription);
                    self.bump();
                }
            }
            El::F11Watch => {
                if let Screen::Floor11Chamber(index @ 0..=4) = self.screen {
                    self.expedition.floor11.chambers[index].work.watched = true;
                    self.overlay = Overlay::Reading(ReadingKind::Inscription);
                    self.changed();
                }
            }
            El::F12Watch => {
                if let Screen::Floor12Chamber(index @ 0..=4) = self.screen {
                    self.expedition.floor12.chambers[index].work.watched = true;
                    self.overlay = Overlay::Reading(ReadingKind::Inscription);
                    self.changed();
                }
            }
            El::F12Audit(store) => {
                if self.screen == Screen::Floor12Chamber(0)
                    && store < 6
                    && self.expedition.floor12.chambers[0].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor12.chambers[0];
                    p.work.audit[usize::from(store)] = (p.work.audit[usize::from(store)] + 1) % 2;
                    p.state = ChamberState::Unworked;
                    self.armed = None;
                    self.changed();
                }
            }
            El::F12Port => {
                if self.screen == Screen::Floor12Chamber(0)
                    && self.expedition.floor12.chambers[0].state != ChamberState::Repaired
                {
                    self.expedition.floor12.chambers[0].work.ported = true;
                    self.say(StatusKind::Info, puzzles::cell_port_summary());
                    self.changed();
                }
            }
            El::F12Judge => {
                if self.screen == Screen::Floor12Chamber(0)
                    && self.expedition.floor12.chambers[0].state != ChamberState::Repaired
                {
                    self.say(
                        StatusKind::Info,
                        puzzles::cell_audit_comparison(
                            &self.expedition.floor12.chambers[0].work.audit,
                        ),
                    );
                    self.overlay = Overlay::Reading(ReadingKind::Inscription);
                    self.changed();
                }
                if self.screen == Screen::Floor12Chamber(2)
                    && self.expedition.floor12.chambers[2].state != ChamberState::Repaired
                {
                    let w = &self.expedition.floor12.chambers[2].work;
                    self.say(
                        StatusKind::Info,
                        puzzles::cell_door_comparison(&w.ops, w.twin_failed, w.class_named),
                    );
                    self.overlay = Overlay::Reading(ReadingKind::Inscription);
                    self.changed();
                }
                if self.screen == Screen::Floor12Chamber(3)
                    && self.expedition.floor12.chambers[3].state != ChamberState::Repaired
                {
                    self.expedition.floor12.chambers[3].work.judged = true;
                    self.say(
                        StatusKind::Info,
                        puzzles::cell_storm_comparison(
                            &self.expedition.floor12.chambers[3].work.storm,
                        ),
                    );
                    self.overlay = Overlay::Reading(ReadingKind::Inscription);
                    self.changed();
                }
            }
            El::F12Boot(step) => {
                if self.screen == Screen::Floor12Chamber(1)
                    && step < 3
                    && self.expedition.floor12.chambers[1].state != ChamberState::Repaired
                {
                    let step = usize::from(step);
                    if self.expedition.floor12.chambers[1].work.boot[step] {
                        self.say(StatusKind::Info, "That step already stands walked.");
                    } else if step > 0 && !self.expedition.floor12.chambers[1].work.boot[step - 1] {
                        self.say(
                            StatusKind::Refusal,
                            format!(
                                "The boot walks in order: entry, greeting, halt — {} first.",
                                content::BOOT_STEPS[step - 1]
                            ),
                        );
                    } else {
                        self.expedition.floor12.chambers[1].work.boot[step] = true;
                        self.expedition.floor12.chambers[1].state = ChamberState::Unworked;
                        self.armed = None;
                        self.say(StatusKind::Info, content::BOOT_STEP_TEXTS[step]);
                    }
                    self.changed();
                }
            }
            El::F12Panic => {
                if self.screen == Screen::Floor12Chamber(1)
                    && self.expedition.floor12.chambers[1].state != ChamberState::Repaired
                {
                    if self.expedition.floor12.chambers[1]
                        .work
                        .boot
                        .iter()
                        .all(|v| *v)
                    {
                        self.expedition.floor12.chambers[1].work.panic_walked = true;
                        self.expedition.floor12.chambers[1].state = ChamberState::Unworked;
                        self.armed = None;
                        self.say(StatusKind::Info, content::PANIC_RITE_TEXT);
                    } else {
                        self.say(
                            StatusKind::Refusal,
                            "The cell must boot before it can panic on cue: walk entry, greeting, and halt first.",
                        );
                    }
                    self.changed();
                }
            }
            El::F12Op(touch) => {
                if self.screen == Screen::Floor12Chamber(2)
                    && self.expedition.floor12.chambers[2].state != ChamberState::Repaired
                {
                    let i = usize::from(touch);
                    let w = &mut self.expedition.floor12.chambers[2].work;
                    if i < 4 && w.ops[i] {
                        self.say(StatusKind::Info, content::DOOR_OP_TEXTS[i]);
                    } else if i > 0 && i < 4 && !w.ops[i - 1] {
                        self.say(
                            StatusKind::Info,
                            format!(
                                "The touches walk in order: each register touch is made deliberately, in sequence — {} first.",
                                content::DOOR_OPS[i - 1].0
                            ),
                        );
                    } else if i < 4 {
                        w.ops[i] = true;
                        self.expedition.floor12.chambers[2].state = ChamberState::Unworked;
                        self.armed = None;
                        self.say(StatusKind::Info, content::DOOR_OP_TEXTS[i]);
                    }
                    self.changed();
                }
            }
            El::F12Twin => {
                if self.screen == Screen::Floor12Chamber(2)
                    && self.expedition.floor12.chambers[2].state != ChamberState::Repaired
                {
                    self.expedition.floor12.chambers[2].work.twin_failed = true;
                    self.expedition.floor12.chambers[2].state = ChamberState::Unworked;
                    self.armed = None;
                    self.say(StatusKind::Info, content::TWIN_EXHIBIT_TEXT);
                    self.changed();
                }
            }
            El::F12NameClass(class) => {
                if self.screen == Screen::Floor12Chamber(2)
                    && self.expedition.floor12.chambers[2].state != ChamberState::Repaired
                {
                    if class == content::DOOR_CLASS_INDEX {
                        self.expedition.floor12.chambers[2].work.class_named = true;
                        self.expedition.floor12.chambers[2].state = ChamberState::Unworked;
                        self.armed = None;
                        self.say(StatusKind::Info, "Named: #10 The Ice Ledger — during the critical section the whole register block is frozen as a whole, and every touch goes volatile. The card is complete.");
                    } else {
                        self.say(StatusKind::Info, "The door's card does not name that class: the register block is frozen as a whole under another name.");
                    }
                    self.changed();
                }
            }
            El::F12Beat(beat) => {
                if self.screen == Screen::Floor12Chamber(3)
                    && self.expedition.floor12.chambers[3].state != ChamberState::Repaired
                {
                    let i = usize::from(beat);
                    let w = &mut self.expedition.floor12.chambers[3].work;
                    if i < 6 && w.storm[i] {
                        self.say(StatusKind::Info, content::STORM_BEAT_TEXTS[i]);
                    } else if i > 0 && i < 6 && !w.storm[i - 1] {
                        self.say(
                            StatusKind::Info,
                            format!(
                                "The beats walk in order: the storm is weathered beat by beat — {} first.",
                                content::STORM_BEATS[i - 1]
                            ),
                        );
                    } else if i < 6 {
                        w.storm[i] = true;
                        self.expedition.floor12.chambers[3].state = ChamberState::Unworked;
                        self.armed = None;
                        self.say(StatusKind::Info, content::STORM_BEAT_TEXTS[i]);
                    }
                    self.changed();
                }
            }
            El::F12Road(road) => {
                if self.screen == Screen::Floor12Chamber(4)
                    && self.expedition.floor12.chambers[4].state != ChamberState::Repaired
                {
                    let i = usize::from(road);
                    if i < 2 {
                        self.expedition.floor12.chambers[4].work.roads[i] = true;
                        self.expedition.floor12.chambers[4].state = ChamberState::Unworked;
                        self.armed = None;
                        self.say(
                            StatusKind::Info,
                            format!(
                                "{} The driver reads {}.",
                                content::ROAD_RUN_TEXTS[i],
                                puzzles::road_readings()[i]
                            ),
                        );
                    }
                    self.changed();
                }
            }
            El::F12Compare => {
                if self.screen == Screen::Floor12Chamber(4)
                    && self.expedition.floor12.chambers[4].state != ChamberState::Repaired
                {
                    if self.expedition.floor12.chambers[4]
                        .work
                        .roads
                        .iter()
                        .all(|v| *v)
                    {
                        let readings = puzzles::road_readings();
                        self.expedition.floor12.chambers[4].work.readings_match =
                            readings[0] == readings[1];
                        self.expedition.floor12.chambers[4].state = ChamberState::Unworked;
                        self.armed = None;
                        let w = &self.expedition.floor12.chambers[4].work;
                        self.say(
                            StatusKind::Info,
                            puzzles::cell_roads_comparison(&w.roads, w.readings_match),
                        );
                        self.overlay = Overlay::Reading(ReadingKind::Inscription);
                    } else {
                        self.say(
                            StatusKind::Refusal,
                            "Run the driver on both roads first: a comparison needs two readings.",
                        );
                    }
                    self.changed();
                }
            }
            El::F12Foe(action) => {
                if self.screen != Screen::Floor12Foe {
                    return;
                }
                use CellAction::*;
                if self.expedition.floor12.foe.state == FoeState::Fallen {
                    return;
                }
                self.armed = None;
                self.expedition.floor12.foe.strike = StrikePhase::Idle;
                let seen = self.expedition.floor12.foe.exhibits;
                let result = match action {
                    Exhibit(i) => self.expedition.floor12_foe_exhibit(usize::from(i)),
                    LogLine(i) if i < 5 && seen[2] => {
                        let idx = usize::from(i);
                        if idx > 0 && !self.expedition.floor12.foe.log[idx - 1] {
                            Err(crate::state::Refusal(format!(
                                "Walk log line {} first: the log is read in order.",
                                idx
                            )))
                        } else {
                            self.expedition.floor12.foe.log[idx] = true;
                            Ok(content::BOOT_LOG[idx].into())
                        }
                    }
                    OfferHalf if seen[2] => {
                        self.expedition.floor12.foe.half_refused = true;
                        Err(crate::state::Refusal(content::HALF_REFUSAL_TEXT.into()))
                    }
                    Part(i) if i < 4 && self.expedition.floor12.foe.log.iter().all(|v| *v) => {
                        let idx = usize::from(i);
                        self.expedition.floor12.foe.parts[idx] = true;
                        Ok(format!(
                            "{} is assembled under the one contract — the same contract the other parts answer to.",
                            content::FOE_PARTS[idx]
                        ))
                    }
                    _ => Err(crate::state::Refusal(
                        "Missing prior proof or invalid control.".into(),
                    )),
                };
                self.expedition.floor12.foe.gate_passed = self.expedition.floor12_foe_gate();
                match result {
                    Ok(s) => self.say(StatusKind::Info, s),
                    Err(e) => self.say(StatusKind::Refusal, e.0),
                }
                self.changed();
            }
            El::F11Prediction(row) => {
                if self.screen == Screen::Floor11Chamber(0)
                    && row < 5
                    && self.expedition.floor11.chambers[0].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor11.chambers[0];
                    p.work.predictions[usize::from(row)] =
                        (p.work.predictions[usize::from(row)] + 1) % (content::RUNE_COUNT_MAX + 1);
                    p.work.judged = false;
                    p.state = ChamberState::Unworked;
                    self.armed = None;
                    self.changed();
                }
            }
            El::F11Judge => {
                if self.screen == Screen::Floor11Chamber(0)
                    && self.expedition.floor11.chambers[0].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor11.chambers[0];
                    p.work.judged = true;
                    self.say(
                        StatusKind::Info,
                        puzzles::rune_die_comparison(
                            &self.expedition.floor11.chambers[0].work.predictions,
                        ),
                    );
                    self.overlay = Overlay::Reading(ReadingKind::Inscription);
                    self.changed();
                }
                if self.screen == Screen::Floor11Chamber(2)
                    && self.expedition.floor11.chambers[2].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor11.chambers[2];
                    p.work.judged = true;
                    self.say(
                        StatusKind::Info,
                        puzzles::press_comparison(
                            &self.expedition.floor11.chambers[2].work.verdicts,
                        ),
                    );
                    self.overlay = Overlay::Reading(ReadingKind::Inscription);
                    self.changed();
                }
                if self.screen == Screen::Floor11Chamber(3)
                    && self.expedition.floor11.chambers[3].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor11.chambers[3];
                    p.work.judged = true;
                    self.say(
                        StatusKind::Info,
                        puzzles::derive_comparison(
                            &self.expedition.floor11.chambers[3].work.derived,
                            self.expedition.floor11.chambers[3].work.error_line,
                            self.expedition.floor11.chambers[3].work.error_reason,
                        ),
                    );
                    self.overlay = Overlay::Reading(ReadingKind::Inscription);
                    self.changed();
                }
                if self.screen == Screen::Floor11Chamber(4)
                    && self.expedition.floor11.chambers[4].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor11.chambers[4];
                    p.work.judged = true;
                    self.say(
                        StatusKind::Info,
                        puzzles::gallery_comparison(
                            &self.expedition.floor11.chambers[4].work.matches,
                            self.expedition.floor11.chambers[4].work.gentle_flagged,
                            self.expedition.floor11.chambers[4].work.panic_flagged,
                        ),
                    );
                    self.overlay = Overlay::Reading(ReadingKind::Inscription);
                    self.changed();
                }
            }
            El::F11Verdict(row) => {
                if self.screen == Screen::Floor11Chamber(2)
                    && row < 5
                    && self.expedition.floor11.chambers[2].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor11.chambers[2];
                    p.work.verdicts[usize::from(row)] ^= 1;
                    p.work.judged = false;
                    p.state = ChamberState::Unworked;
                    self.armed = None;
                    self.changed();
                }
            }
            El::F11Mark(page, name) => {
                if self.screen == Screen::Floor11Chamber(1)
                    && page < 4
                    && name < 4
                    && self.expedition.floor11.chambers[1].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor11.chambers[1];
                    p.work.marks[usize::from(page)] ^= 1 << name;
                    p.state = ChamberState::Unworked;
                    self.armed = None;
                    self.changed();
                }
            }
            El::F11Capture(page) => {
                if self.screen == Screen::Floor11Chamber(1)
                    && page < 4
                    && self.expedition.floor11.chambers[1].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor11.chambers[1];
                    p.work.capture_found = if p.work.capture_found == page {
                        content::RUNE_CAPTURE_NOT_YET
                    } else {
                        page
                    };
                    p.state = ChamberState::Unworked;
                    self.armed = None;
                    self.changed();
                }
            }
            El::F11Derive(shape) => {
                if self.screen == Screen::Floor11Chamber(3)
                    && shape < 2
                    && self.expedition.floor11.chambers[3].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor11.chambers[3];
                    p.work.derived[usize::from(shape)] = !p.work.derived[usize::from(shape)];
                    p.work.judged = false;
                    p.state = ChamberState::Unworked;
                    self.armed = None;
                    self.changed();
                }
            }
            El::F11ErrorLine => {
                if self.screen == Screen::Floor11Chamber(3)
                    && self.expedition.floor11.chambers[3].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor11.chambers[3];
                    let line_count = content::DERIVE_SHAPES[usize::from(content::DERIVE_REFUSED)]
                        .1
                        .len() as u8;
                    p.work.error_line = (p.work.error_line + 1) % line_count;
                    p.work.judged = false;
                    p.state = ChamberState::Unworked;
                    self.armed = None;
                    self.changed();
                }
            }
            El::F11ErrorReason => {
                if self.screen == Screen::Floor11Chamber(3)
                    && self.expedition.floor11.chambers[3].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor11.chambers[3];
                    p.work.error_reason =
                        (p.work.error_reason + 1) % content::DERIVE_REASONS.len() as u8;
                    p.work.judged = false;
                    p.state = ChamberState::Unworked;
                    self.armed = None;
                    self.changed();
                }
            }
            El::F11Match(exhibit) => {
                if self.screen == Screen::Floor11Chamber(4)
                    && exhibit < 4
                    && self.expedition.floor11.chambers[4].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor11.chambers[4];
                    let i = usize::from(exhibit);
                    p.work.matches[i] =
                        (p.work.matches[i] + 1) % content::GALLERY_LINES.len() as u8;
                    p.work.judged = false;
                    p.state = ChamberState::Unworked;
                    self.armed = None;
                    self.changed();
                }
            }
            El::F11Gentle => {
                if self.screen == Screen::Floor11Chamber(4)
                    && self.expedition.floor11.chambers[4].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor11.chambers[4];
                    p.work.gentle_flagged = !p.work.gentle_flagged;
                    p.work.judged = false;
                    p.state = ChamberState::Unworked;
                    self.armed = None;
                    self.changed();
                }
            }
            El::F11Panic => {
                if self.screen == Screen::Floor11Chamber(4)
                    && self.expedition.floor11.chambers[4].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor11.chambers[4];
                    p.work.panic_flagged = !p.work.panic_flagged;
                    p.work.judged = false;
                    p.state = ChamberState::Unworked;
                    self.armed = None;
                    self.changed();
                }
            }
            El::DoorFloor10 => {
                if self.expedition.floor10_reachable() {
                    self.enter_screen(Screen::Floor10Hub);
                    self.say(StatusKind::Info, content::FLOOR10_INTRO);
                } else {
                    self.say(StatusKind::Refusal, "The Treaty of Two Tongues is barred: Stratum III opens only when the Stratum II wardens stand fallen — FOEs 4 and 5, and at least two of FOEs 6, 7, and 8.");
                }
            }
            El::Floor9Door(index) => {
                let index = usize::from(index);
                if self.screen != Screen::Floor9Hub || index >= 5 {
                    return;
                }
                if index > 0
                    && self.expedition.floor9.chambers[index - 1].state != ChamberState::Repaired
                {
                    self.say(StatusKind::Refusal, "Repair the prior chamber first.");
                    return;
                }
                self.enter_screen(Screen::Floor9Chamber(index));
                self.say(StatusKind::Info, content::FLOOR9_CHAMBER_INTROS[index]);
            }
            El::Floor10Door(index) => {
                let index = usize::from(index);
                if self.screen != Screen::Floor10Hub || index >= 5 {
                    return;
                }
                if index > 0
                    && self.expedition.floor10.chambers[index - 1].state != ChamberState::Repaired
                {
                    self.say(StatusKind::Refusal, "Repair the prior chamber first.");
                    return;
                }
                self.enter_screen(Screen::Floor10Chamber(index));
                self.say(StatusKind::Info, content::FLOOR10_CHAMBER_INTROS[index]);
            }
            El::F9Prediction(row, field) => {
                if self.screen == Screen::Floor9Chamber(0)
                    && row < 8
                    && field < 2
                    && self.expedition.floor9.chambers[0].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor9.chambers[0];
                    p.work.predictions[usize::from(row)][usize::from(field)] =
                        p.work.predictions[usize::from(row)][usize::from(field)].wrapping_add(1);
                    p.work.judged = false;
                    p.state = ChamberState::Unworked;
                    self.changed();
                }
            }
            El::F9Slot(row) | El::F9Next(row) => {
                if self.screen == Screen::Floor9Chamber(1)
                    && row < 6
                    && self.expedition.floor9.chambers[1].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor9.chambers[1];
                    if matches!(el, El::F9Slot(_)) {
                        p.work.slots[usize::from(row)] =
                            p.work.slots[usize::from(row)].wrapping_add(1) % 6;
                    } else {
                        let n = &mut p.work.nexts[usize::from(row)];
                        *n = if *n == 255 {
                            0
                        } else if *n >= 5 {
                            255
                        } else {
                            *n + 1
                        };
                    }
                    p.state = ChamberState::Unworked;
                    self.changed();
                }
            }
            El::F9Probe(_) | El::F9FloodCost | El::F9Place | El::F9Flood => {
                if self.screen == Screen::Floor9Chamber(2)
                    && self.expedition.floor9.chambers[1].state == ChamberState::Repaired
                    && self.expedition.floor9.chambers[2].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor9.chambers[2];
                    match el {
                        El::F9Probe(row) if row < 5 => {
                            p.work.probes[usize::from(row)] =
                                p.work.probes[usize::from(row)].wrapping_add(1);
                        }
                        El::F9FloodCost => p.work.flood_cost = p.work.flood_cost.wrapping_add(1),
                        El::F9Place => {
                            // The real replay places the authored set; watched opens the flood.
                            p.work.watched = true;
                            self.say(
                                StatusKind::Info,
                                format!(
                                    "Real probe-lantern walks (landing slots included):\n{}",
                                    puzzles::hoard_cellar_lantern()
                                ),
                            );
                        }
                        El::F9Flood if p.work.watched => {
                            let (_, cost) = puzzles::hoard_cellar_trace();
                            p.work.judged = true;
                            self.say(StatusKind::Info, format!("Four-key flood {:?} on a fresh cellar: real total probe cost {cost}. File your prediction with Judge.", content::F9_FLOOD_KEYS));
                        }
                        _ => return,
                    }
                    let p = &mut self.expedition.floor9.chambers[2];
                    if matches!(el, El::F9Probe(_) | El::F9FloodCost) {
                        p.work.judged = false;
                    }
                    p.state = ChamberState::Unworked;
                    self.changed();
                }
            }
            El::F9StewardPrediction | El::F9StewardRun | El::F9StewardCycle | El::F9StewardName => {
                if self.screen == Screen::Floor9Chamber(3)
                    && self.expedition.floor9.chambers[2].state == ChamberState::Repaired
                    && self.expedition.floor9.chambers[3].state != ChamberState::Repaired
                {
                    let p = &mut self.expedition.floor9.chambers[3];
                    match el {
                        El::F9StewardPrediction if !p.work.steward_missed => {
                            p.work.predicted = p.work.predicted.wrapping_add(1);
                            p.work.ran = false;
                            p.state = ChamberState::Unworked;
                        }
                        El::F9StewardRun if !p.work.steward_missed => {
                            let (costs, total) = puzzles::hoard_steward_run();
                            p.work.ran = true;
                            p.work.steward_missed = p.work.predicted != total;
                            p.state = ChamberState::Unworked;
                            let pending = p.work.steward_missed;
                            self.say(StatusKind::Info, format!("Real costs {costs:?}; total {total}. {}", if pending { "Miss pending: name the growth operation before re-predicting (under or over)." } else { "Exact count; file the accounting." }));
                        }
                        El::F9StewardCycle if p.work.steward_missed => {
                            self.f9_operation = (self.f9_operation + 1) % 10;
                        }
                        El::F9StewardName if p.work.steward_missed => {
                            if usize::from(self.f9_operation) == content::STEWARD_TRAP_OP {
                                p.work.misses_explained[content::STEWARD_TRAP_OP] = true;
                                p.work.steward_missed = false;
                                self.say(StatusKind::Good, "Growth buffer attributed. Re-predict, then run the exact count.");
                            } else {
                                self.say(StatusKind::Refusal, "Wrong operation: this face cost matches its real cost. The miss remains pending; prediction stays locked.");
                            }
                        }
                        _ => {
                            self.say(StatusKind::Refusal, "A miss is pending: name the growth operation before re-predicting or running again.");
                            return;
                        }
                    }
                    self.changed();
                }
            }
            El::DoorFoe9 => {
                if self.screen == Screen::Floor9Hub
                    && self.expedition.floor9_chambers_repaired() == 5
                {
                    self.enter_screen(Screen::Floor9Foe);
                    self.say(
                        StatusKind::Info,
                        "Three honest tallies; one lying sum. Exhibit them in sequence.",
                    );
                } else {
                    self.say(
                        StatusKind::Refusal,
                        "Repair all five chambers before entering The Hoard Beneath.",
                    );
                }
            }
            El::DoorFoe10 => {
                if self.screen == Screen::Floor10Hub
                    && self.expedition.floor10_chambers_repaired() == 5
                {
                    self.enter_screen(Screen::Floor10Foe);
                    self.say(
                        StatusKind::Info,
                        "The sieve sorts by appearance: a painted panel waved through as a stone. Exhibit them in sequence.",
                    );
                } else {
                    self.say(
                        StatusKind::Refusal,
                        "Repair all five chambers before entering The Treaty of Two Tongues.",
                    );
                }
            }
            El::DoorFoe11 => {
                if self.screen == Screen::Floor11Hub
                    && self.expedition.floor11_chambers_repaired() == 5
                {
                    self.enter_screen(Screen::Floor11Foe);
                    self.say(
                        StatusKind::Info,
                        "The press summarizes what the brief did not name into a default road. Exhibit them in sequence.",
                    );
                } else {
                    self.say(
                        StatusKind::Refusal,
                        "Repair all five chambers before entering The Second Tongue.",
                    );
                }
            }
            El::DoorFoe12 => {
                if self.screen == Screen::Floor12Hub
                    && self.expedition.floor12_chambers_repaired() == 5
                {
                    self.enter_screen(Screen::Floor12Foe);
                    self.say(
                        StatusKind::Info,
                        "Two halves, each signed complete, were never built as one. Exhibit them in sequence.",
                    );
                } else {
                    self.say(
                        StatusKind::Refusal,
                        "Repair all five chambers before entering The Cell Without Windows.",
                    );
                }
            }
            El::F9Block(_) | El::F9Suite | El::F9LastMile | El::F9Find => {
                if self.screen != Screen::Floor9Chamber(4)
                    || self.expedition.floor9.chambers[3].state != ChamberState::Repaired
                    || self.expedition.floor9.chambers[4].state == ChamberState::Repaired
                {
                    return;
                }
                let p = &mut self.expedition.floor9.chambers[4];
                let message=match el {
                    El::F9Block(i) if i<8 => {let v=&mut p.work.blocks[usize::from(i)];*v=if *v==255 {0} else if *v>=7 {255} else {*v+1};"Block assignment changed; file the full transcript again.".to_string()}
                    El::F9Suite => {p.work.suite_walked=true;format!("Unchanged Floor 1 suite: {} tests, rebuilt interner + line index. Heartstone Chart repeated three times dedupes to one block; same relative symbol order as the original. Real cargo suite verifies this walk.",content::GATE_TESTS.matches("#[test]").count())}
                    El::F9LastMile => {p.work.last_mile=p.work.last_mile.wrapping_add(1)%8;"Candidate changed; find the absent name in the seven-block diagnosis.".into()}
                    El::F9Find if p.work.watched && usize::from(p.work.last_mile)==crate::puzzles::hoard_last_mile() && p.work.blocks==crate::puzzles::hoard_intern_transcript(false).0 => {
                        let last=crate::puzzles::hoard_last_mile();p.work.blocks[last]=crate::puzzles::hoard_intern_transcript(true).0[last];
                        format!("Found {}. Interned now: block {}; real blocks_used {}.",content::PACK_ITEMS[last].name,p.work.blocks[last],crate::puzzles::hoard_intern_transcript(true).1)
                    }
                    El::F9Find=>"Refused: read the diagnosis, assign seven real handles and 255 to the absent string, then name that string.".into(),
                    _=>return,
                };
                p.state = ChamberState::Unworked;
                p.facet = false;
                self.armed = None;
                self.say(StatusKind::Info, message);
                self.changed();
            }
            El::F9Foe(action) => {
                if self.screen != Screen::Floor9Foe {
                    return;
                }
                use HoardAction::*;
                if self.expedition.floor9.foe.state == FoeState::Fallen
                    && !matches!(action, Page(_))
                {
                    return;
                }
                self.armed = None;
                self.expedition.floor9.foe.strike = StrikePhase::Idle;
                let result = match action {
                    Page(p) if p < 3 => {
                        self.expedition.floor9.foe.page = p;
                        Ok("Evidence, trial ledger, stamped repair.".into())
                    }
                    Exhibit(i) => self.expedition.floor9_foe_exhibit(usize::from(i)),
                    Class(i)
                        if i < 6
                            && self.expedition.floor9.foe.exhibits[0]
                            && !self.expedition.floor9.foe.exhibits[1] =>
                    {
                        let c = &mut self.expedition.floor9.foe.classes[usize::from(i)];
                        *c = (*c + 1) % 8;
                        Ok("Membership changed. Verify each identity in the real ledgers.".into())
                    }
                    Trial(i) if i < 3 && self.expedition.floor9_foe_proof() => {
                        self.expedition.floor9.foe.trials[usize::from(i)] = true;
                        Ok(content::F9_TRIALS[usize::from(i)].into())
                    }
                    Adversary(i) if i < 3 && self.expedition.floor9_foe_proof() => {
                        self.expedition.floor9.foe.adversaries[usize::from(i)] = true;
                        Ok(crate::puzzles::hoard_adversary(usize::from(i)).unwrap())
                    }
                    Stamp(i) if i < 3 => {
                        let f = &mut self.expedition.floor9.foe;
                        let j = usize::from(i);
                        f.stamps[j] = (f.stamps[j] + 1) % 3;
                        f.reissued[j] = None;
                        Ok("Choose bare, own census-scroll, or foreign scroll; the desk checks the fused value.".into())
                    }
                    Reissue(i) => self.expedition.floor9_foe_reissue(usize::from(i)),
                    _ => Err(crate::state::Refusal(
                        "Missing prior proof or invalid control.".into(),
                    )),
                };
                self.expedition.floor9.foe.gate_passed = self.expedition.floor9_foe_gate();
                match result {
                    Ok(s) => self.say(StatusKind::Info, s),
                    Err(e) => self.say(StatusKind::Refusal, e.0),
                }
                self.changed();
            }
            El::F9Judge => {
                if self.screen == Screen::Floor9Chamber(2)
                    && self.expedition.floor9.chambers[1].state == ChamberState::Repaired
                    && self.expedition.floor9.chambers[2].state != ChamberState::Repaired
                {
                    // A flood is the real run; edits invalidate it and require another flood.
                    let ok = self.expedition.floor9_diagnosed(2);
                    self.say(if ok { StatusKind::Good } else { StatusKind::Refusal }, if ok { "Real probe trace and flood cost match." } else { "PROBE TRACE + FLOOD COST mismatch: place, predict, flood and judge exact counts." });
                    self.changed();
                }
                if self.screen == Screen::Floor9Chamber(0) {
                    self.expedition.floor9.chambers[0].work.judged = true;
                    let ok = self.expedition.floor9_diagnosed(0);
                    self.say(if ok { StatusKind::Good } else { StatusKind::Refusal }, if ok { "All eight real shelf pairs match." } else { "LENGTH + CAPACITY mismatch at the real shelf; inspect every pair and boundary." });
                    self.changed();
                }
            }
            El::F9Watch => {
                if self.screen == Screen::Floor9Chamber(4) {
                    self.expedition.floor9.chambers[4].work.watched = true;
                    let (handles, count) = crate::puzzles::hoard_intern_transcript(false);
                    self.say(StatusKind::Info,format!("Diagnosis transcript {handles:?}: real blocks_used {count}. 255 = absent. Assign the pack in table order, then find and intern the last mile."));
                    self.changed();
                }
                if let Screen::Floor9Chamber(index @ 0..=1) = self.screen {
                    self.expedition.floor9.chambers[index].work.watched = true;
                    let text = if index == 0 {
                        let (_, costs) = puzzles::hoard_shelf_trace();
                        format!(
                            "Reserve {}. Crate seals {:?}. Copy costs {:?}; total {}. {}",
                            content::F9_RESERVE,
                            content::F9_CRATES,
                            costs,
                            costs.iter().sum::<usize>(),
                            puzzles::hoard_boundary_exhibit()
                        )
                    } else {
                        content::F9_CHAIN_WALL.into()
                    };
                    self.say(StatusKind::Info, text);
                    self.changed();
                }
            }
            El::F9Return => {
                if matches!(self.screen, Screen::Floor9Chamber(_) | Screen::Floor9Foe) {
                    self.enter_screen(Screen::Floor9Hub);
                    self.say(StatusKind::Info, content::FLOOR9_INTRO);
                }
            }
            El::F10Watch => {
                if let Screen::Floor10Chamber(index) = self.screen
                    && self.expedition.floor10.chambers[index].state != ChamberState::Repaired
                {
                    self.expedition.floor10.chambers[index].work.watched = true;
                    match index {
                        0 => self.say(StatusKind::Info, crate::puzzles::treaty_exhibit()),
                        1 => self.say(StatusKind::Info, crate::puzzles::treaty_stone_exhibit()),
                        2 => self.say(StatusKind::Info, crate::puzzles::treaty_callback_exhibit()),
                        3 => self.say(StatusKind::Info, crate::puzzles::treaty_terms_exhibit()),
                        4 => self.say(StatusKind::Info, crate::puzzles::treaty_manifest_exhibit()),
                        _ => self.say(StatusKind::Info, content::TREATYSTONE_TEXT),
                    }
                }
                self.changed();
            }
            El::F10Cross(dir) => {
                if self.screen == Screen::Floor10Chamber(0)
                    && self.expedition.floor10.chambers[0].state != ChamberState::Repaired
                {
                    match dir {
                        0 => {
                            self.expedition.floor10.chambers[0].work.crossed[0] = true;
                            self.say(
                                StatusKind::Info,
                                "The value crosses to the far side; its representation \
                                 travels under the treaty.",
                            );
                        }
                        1 => {
                            if self.expedition.floor10.chambers[0].work.crossed[0] {
                                self.expedition.floor10.chambers[0].work.crossed[1] = true;
                                self.say(
                                    StatusKind::Info,
                                    "The value walks back across the line, unchanged in type.",
                                );
                            } else {
                                self.say(
                                    StatusKind::Refusal,
                                    "Walk the value across before walking it back.",
                                );
                            }
                        }
                        _ => {}
                    }
                }
                self.changed();
            }
            El::F10Layout(side) => {
                if self.screen == Screen::Floor10Chamber(0) {
                    let p = &mut self.expedition.floor10.chambers[0];
                    if p.state != ChamberState::Repaired && (side as usize) < 2 {
                        let slot = &mut p.work.layouts[side as usize];
                        *slot = (*slot + 1) % 3;
                    }
                }
                self.changed();
            }
            El::F10Offset(field) => {
                if self.screen == Screen::Floor10Chamber(1) {
                    let p = &mut self.expedition.floor10.chambers[1];
                    if p.state != ChamberState::Repaired && (field as usize) < 4 {
                        let slot = &mut p.work.offsets[field as usize];
                        *slot = (*slot + 1) % 13;
                        p.work.judged = false;
                        p.state = ChamberState::Unworked;
                    }
                }
                self.changed();
            }
            El::F10Twin => {
                if self.screen == Screen::Floor10Chamber(1)
                    && self.expedition.floor10.chambers[1].state != ChamberState::Repaired
                {
                    self.expedition.floor10.chambers[1].work.twin_failed = true;
                    self.say(StatusKind::Info, crate::puzzles::treaty_twin_exhibit());
                }
                self.changed();
            }
            El::F10Judge => {
                if self.screen == Screen::Floor10Chamber(1)
                    && self.expedition.floor10.chambers[1].state != ChamberState::Repaired
                {
                    self.expedition.floor10.chambers[1].work.judged = true;
                    if self.expedition.floor10_diagnosed(1) {
                        self.say(
                            StatusKind::Good,
                            "Marchenvoy marks the stone true: offsets exact, the \
                             twin's failure walked.",
                        );
                    } else {
                        self.say(
                            StatusKind::Refusal,
                            "Marchenvoy finds the stone unproven: offsets or the \
                             twin's failure still mismatch.",
                        );
                    }
                }
                self.changed();
            }
            El::F10Outcome(cb) => {
                if self.screen == Screen::Floor10Chamber(2) {
                    let p = &mut self.expedition.floor10.chambers[2];
                    if p.state != ChamberState::Repaired && (cb as usize) < 5 {
                        let slot = &mut p.work.outcomes[cb as usize];
                        *slot = (*slot + 1) % 3;
                    }
                }
                self.changed();
            }
            El::F10Price => {
                if self.screen == Screen::Floor10Chamber(2)
                    && self.expedition.floor10.chambers[2].state != ChamberState::Repaired
                {
                    self.expedition.floor10.chambers[2].work.priced = true;
                    self.say(
                        StatusKind::Info,
                        "The envoy's acknowledgement is priced at the wall's rate; \
                         the schedule is complete.",
                    );
                }
                self.changed();
            }
            El::F10Term(good) => {
                if self.screen == Screen::Floor10Chamber(3) {
                    let p = &mut self.expedition.floor10.chambers[3];
                    if p.state != ChamberState::Repaired && (good as usize) < 3 {
                        let slot = &mut p.work.terms[good as usize];
                        *slot = (*slot + 1) % 3;
                    }
                }
                self.changed();
            }
            El::F10Regenerate => {
                if self.screen == Screen::Floor10Chamber(4)
                    && self.expedition.floor10.chambers[4].state != ChamberState::Repaired
                {
                    self.expedition.floor10.chambers[4].work.regenerated = true;
                    self.say(
                        StatusKind::Info,
                        "The manifest is regenerated from the treaty; the seal accepts the generated lines.",
                    );
                }
                self.changed();
            }
            El::F10Wrap(slot) => {
                if self.screen == Screen::Floor10Chamber(4) {
                    let p = &mut self.expedition.floor10.chambers[4];
                    if p.state != ChamberState::Repaired && (slot as usize) < 3 {
                        let cell = &mut p.work.wrapper[slot as usize];
                        *cell = (*cell + 1) % 3;
                    }
                }
                self.changed();
            }
            El::F10Foe(action) => {
                if self.screen != Screen::Floor10Foe {
                    return;
                }
                use TreatyAction::*;
                if self.expedition.floor10.foe.state == FoeState::Fallen {
                    return;
                }
                self.armed = None;
                self.expedition.floor10.foe.strike = StrikePhase::Idle;
                let result = match action {
                    Exhibit(i) => self.expedition.floor10_foe_exhibit(usize::from(i)),
                    Sort(i)
                        if i < 6
                            && self.expedition.floor10.foe.exhibits[0]
                            && !self.expedition.floor10.foe.exhibits[1] =>
                    {
                        let c = &mut self.expedition.floor10.foe.sort[usize::from(i)];
                        *c = (*c + 1) % 3;
                        Ok("Kind changed. The manifest, not the face, is the authority.".into())
                    }
                    Trial(i) if i < 3 && self.expedition.floor10_foe_proof() => {
                        self.expedition.floor10.foe.trials[usize::from(i)] = true;
                        Ok(content::F10_TRIALS[usize::from(i)].into())
                    }
                    _ => Err(crate::state::Refusal(
                        "Missing prior proof or invalid control.".into(),
                    )),
                };
                self.expedition.floor10.foe.gate_passed = self.expedition.floor10_foe_gate();
                match result {
                    Ok(s) => self.say(StatusKind::Info, s),
                    Err(e) => self.say(StatusKind::Refusal, e.0),
                }
                self.changed();
            }
            El::F11Foe(action) => {
                if self.screen != Screen::Floor11Foe {
                    return;
                }
                use RuneAction::*;
                if self.expedition.floor11.foe.state == FoeState::Fallen {
                    return;
                }
                self.armed = None;
                self.expedition.floor11.foe.strike = StrikePhase::Idle;
                let seen = self.expedition.floor11.foe.exhibits;
                let result = match action {
                    Exhibit(i) => self.expedition.floor11_foe_exhibit(usize::from(i)),
                    CensusCount if seen[0] => {
                        let c = &mut self.expedition.floor11.foe.census_count;
                        *c = (*c + 1) % 5;
                        Ok("Census count changed. The census is the proof.".into())
                    }
                    CensusName(i) if i < 4 && seen[0] => {
                        let n = &mut self.expedition.floor11.foe.census_names[usize::from(i)];
                        *n = !*n;
                        Ok("Census name changed.".into())
                    }
                    ClassSize if seen[1] => {
                        let c = &mut self.expedition.floor11.foe.class_size;
                        *c = (*c + 1) % 7;
                        Ok("Class size changed. The missed entries travel as one class.".into())
                    }
                    Arrival if seen[2] => {
                        let a = &mut self.expedition.floor11.foe.arrival;
                        *a = (*a + 1) % 5;
                        Ok("Arrival changed.".into())
                    }
                    Trial(i) if i < 5 && seen[2] => {
                        let t = &mut self.expedition.floor11.foe.trials[usize::from(i)];
                        *t = (*t + 1) % (content::RUNE_COUNT_MAX + 1);
                        Ok("Trial total changed. The die's own tables are the key.".into())
                    }
                    Table(i) if i < 3 && seen[2] => {
                        let t = &mut self.expedition.floor11.foe.table[usize::from(i)];
                        *t = (*t + 1) % (content::FOE_TABLE_UNSET + 1);
                        Ok("Table cell changed. The press accepts only the complete table.".into())
                    }
                    _ => Err(crate::state::Refusal(
                        "Missing prior proof or invalid control.".into(),
                    )),
                };
                self.expedition.floor11.foe.gate_passed = self.expedition.floor11_foe_gate();
                match result {
                    Ok(s) => self.say(StatusKind::Info, s),
                    Err(e) => self.say(StatusKind::Refusal, e.0),
                }
                self.changed();
            }
            El::F10Return => {
                if matches!(self.screen, Screen::Floor10Chamber(_) | Screen::Floor10Foe) {
                    self.enter_screen(Screen::Floor10Hub);
                    self.say(StatusKind::Info, content::FLOOR10_INTRO);
                }
            }
            El::DoorFloor8 => {
                if self.expedition.floor8_reachable() {
                    self.enter_screen(Screen::Floor8Hub);
                    self.say(StatusKind::Info, content::FLOOR8_INTRO);
                } else {
                    let mut missing = Vec::new();
                    if self.expedition.floor2.foe.state != FoeState::Fallen {
                        missing.push("the Menagerie FOE must fall");
                    }
                    if !self.expedition.floor6_complete() {
                        missing.push("the Lockheart must stand complete");
                    }
                    self.say(
                        StatusKind::Refusal,
                        format!("The Stillroom is barred: {}.", missing.join("; ")),
                    );
                }
            }
            El::F8Return => {
                if matches!(self.screen, Screen::Floor8Chamber(_) | Screen::Floor8Foe) {
                    self.enter_screen(Screen::Floor8Hub);
                    self.say(StatusKind::Info, content::FLOOR8_INTRO);
                }
            }
            El::DoorFoe8 => {
                self.enter_screen(Screen::Floor8Foe);
                self.say(StatusKind::Info, "The Suspended Hour: a previous watch rings completion for an errand still in state 1.");
            }
            El::F8Ledger(line) => {
                if self.screen == Screen::Floor8Chamber(4) {
                    let result = self.expedition.floor8_ledger_cycle(usize::from(line));
                    match result {
                        Ok(s) => self.say(StatusKind::Info, s),
                        Err(e) => self.say(StatusKind::Refusal, e.0),
                    }
                    self.changed();
                }
            }
            El::F8LedgerRead(line) => {
                if self.screen == Screen::Floor8Chamber(4) {
                    if let Some(entry) = crate::puzzles::hour::ledger().get(usize::from(line)) {
                        let trace = crate::puzzles::executor::run(&content::hour_ledger_roster());
                        let events: Vec<_> = trace
                            .iter()
                            .filter(|e| match e {
                                crate::puzzles::executor::Event::Accounting { seal, .. }
                                | crate::puzzles::executor::Event::CancelledWithCleanup {
                                    seal,
                                    ..
                                } => *seal == entry.0,
                                _ => false,
                            })
                            .collect();
                        self.say(StatusKind::Info, format!("Steward scope-guard witness, turn-stepped timer and cleanup: {events:?}"));
                    } else {
                        self.say(StatusKind::Refusal, "No such ledger line.");
                    }
                }
            }
            El::F8Foe(action) => {
                if self.screen == Screen::Floor8Foe {
                    use HourAction::*;
                    let read_only = matches!(action, Page(_) | Select(_) | Read);
                    if self.expedition.floor8.foe.state == FoeState::Fallen && !read_only {
                        self.say(StatusKind::Info, "The Suspended Hour remains fallen.");
                        return;
                    }
                    if !read_only {
                        self.armed = None;
                        self.expedition.floor8.foe.strike = StrikePhase::Idle;
                    }
                    let result: Result<String, crate::state::Refusal> = match action {
                        Page(page) if page < 3 => {
                            self.expedition.floor8.foe.page = page;
                            Ok("Choose evidence, roster walk or typed rewrite.".into())
                        }
                        Select(index) if index < 4 => {
                            self.expedition.floor8.foe.selected = index;
                            Ok(content::HOUR_ROSTERS[usize::from(index)].into())
                        }
                        Exhibit(index) => self.expedition.floor8_foe_exhibit(usize::from(index)),
                        Pressure => {
                            let signals = crate::puzzles::hour::stale_signals();
                            let f = &mut self.expedition.floor8.foe;
                            let event = &signals[usize::from(f.pressure).min(signals.len() - 1)];
                            f.pressure = (f.pressure + 1).min(3);
                            Ok(format!(
                                "Misleading bell (bounded {}/3): {event:?}. Evidence preserved; no completion published.",
                                f.pressure
                            ))
                        }
                        Read => {
                            let f = &self.expedition.floor8.foe;
                            let i = usize::from(f.selected);
                            let events = crate::puzzles::hour::presentation(i);
                            Ok(events
                                .get(f.predictions[i].len())
                                .map(|event| {
                                    format!("Next event {}: {event:?}", f.predictions[i].len() + 1)
                                })
                                .unwrap_or_else(|| "This computed roster is fully walked.".into()))
                        }
                        Predict(kind) => self.expedition.floor8_foe_predict(kind),
                        Identify => {
                            let i = usize::from(self.expedition.floor8.foe.selected);
                            if i != content::HOUR_UNSEQUENCED {
                                Err(crate::state::Refusal("This roster preserves canonical arrival order. Find the presentation permutation.".into()))
                            } else {
                                self.expedition.floor8.foe.unsequenced = Some(i);
                                Ok("The Unsequenced Bell identified: presentation reversed; canonical executor events unchanged, timer order intact.".into())
                            }
                        }
                        Policy => {
                            self.expedition.floor8.foe.policy_seen =
                                crate::puzzles::hour::policy_holds();
                            self.overlay = Overlay::Reading(ReadingKind::Demonstration);
                            Ok(format!(
                                "{} Panic cleanup and surviving completion verified; never-waking state retained by name. Read policy via the inscription.",
                                content::HOUR_POLICY
                            ))
                        }
                        Card(line) if line < 3 => {
                            let slot =
                                &mut self.expedition.floor8.foe.card_lines[usize::from(line)];
                            *slot = (*slot + 1) % 3;
                            Ok(content::HOUR_CARD[usize::from(line)][usize::from(*slot)].into())
                        }
                        SignalSeal => {
                            self.expedition.floor8.foe.signal_seal ^= 1;
                            Ok("Match the living errand's seal; a previous watch's seal is refused.".into())
                        }
                        SignalGeneration => {
                            let f = &mut self.expedition.floor8.foe;
                            f.signal_generation = (f.signal_generation + 1) % 4;
                            Ok(format!(
                                "Signal generation {}; living {:?}. Stale signals cannot publish.",
                                f.signal_generation,
                                crate::puzzles::hour::living_signal()
                            ))
                        }
                        _ => Err(crate::state::Refusal("No such Hour control.".into())),
                    };
                    self.expedition.floor8_refresh_gate();
                    match result {
                        Ok(s) => self.say(StatusKind::Info, s),
                        Err(e) => self.say(StatusKind::Refusal, e.0),
                    }
                    self.changed();
                }
            }
            El::F8Part(part) => {
                if self.screen == Screen::Floor8Chamber(2) {
                    let result = self.expedition.floor8_add_part(part);
                    match result {
                        Ok(s) => self.say(StatusKind::Info, s),
                        Err(e) => self.say(StatusKind::Refusal, e.0),
                    }
                    self.changed();
                }
            }
            El::F8Trial => {
                if self.screen == Screen::Floor8Chamber(2) {
                    let result = self.expedition.floor8_sleep_trial();
                    match result {
                        Ok(s) => self.say(StatusKind::Info, s),
                        Err(e) => self.say(StatusKind::Refusal, e.0),
                    }
                    self.changed();
                }
            }
            El::F8ReadEvent(slot) => {
                if self.screen == Screen::Floor8Chamber(3) {
                    if let Some(event) =
                        crate::puzzles::hour_attendant_trace().get(usize::from(slot))
                    {
                        self.say(StatusKind::Info, format!("Event {}: {event:?}", slot + 1));
                    } else {
                        self.say(StatusKind::Refusal, "No such event.");
                    }
                }
            }
            El::F8Predict(slot) => {
                if self.screen == Screen::Floor8Chamber(3) {
                    let result = self.expedition.floor8_predict(usize::from(slot));
                    match result {
                        Ok(s) => self.say(StatusKind::Info, s),
                        Err(e) => self.say(StatusKind::Refusal, e.0),
                    }
                    self.changed();
                }
            }
            El::F8Judge => {
                if self.screen == Screen::Floor8Chamber(3) {
                    let result = self.expedition.floor8_judge_roster();
                    match result {
                        Ok(s) => self.say(StatusKind::Info, s),
                        Err(e) => self.say(StatusKind::Refusal, e.0),
                    }
                    self.changed();
                }
            }
            El::F8Poll(report) => {
                if self.screen == Screen::Floor8Chamber(0) {
                    let result = self.expedition.floor8_poll(report);
                    match result {
                        Ok(s) => self.say(StatusKind::Info, s),
                        Err(e) => self.say(StatusKind::Refusal, e.0),
                    }
                    self.changed();
                }
            }
            El::F8Ring => {
                if self.screen == Screen::Floor8Chamber(0) {
                    let result = self.expedition.floor8_ring();
                    match result {
                        Ok(s) => self.say(StatusKind::Info, s),
                        Err(e) => self.say(StatusKind::Refusal, e.0),
                    }
                    self.changed();
                }
            }
            El::F8Pin | El::F8Move => {
                if self.screen == Screen::Floor8Chamber(1) {
                    let result = self.expedition.floor8_tapestry(el == El::F8Pin);
                    match result {
                        Ok(s) => self.say(StatusKind::Info, s),
                        Err(e) => self.say(StatusKind::Refusal, e.0),
                    }
                    self.changed();
                }
            }
            El::F8Watch => {
                if let Screen::Floor8Chamber(index) = self.screen {
                    self.expedition.floor8.chambers[index].work.watched = true;
                    let evidence = match index {
                        2 => {
                            let log: Vec<_> = crate::puzzles::executor::run(&content::hour_sleep_roster(false)).iter().filter_map(|e| match e {
                                crate::puzzles::executor::Event::Sleep { generation, .. } => Some(format!("sleep g{generation}")),
                                crate::puzzles::executor::Event::Wake { generation, .. } => Some(format!("wake g{generation}")), _ => None,
                            }).collect();
                            format!("Sleeping errand: {}. Spin twin: {} polls; sleep drive: {} polls.", log.join(" → "), crate::puzzles::hour_sleep_evidence().3, crate::puzzles::hour_sleep_evidence().2)
                        }
                        3 => "Four errands, Lockheart hearts. Read each computed event beside its prediction; judge all twelve after entering them.".into(),
                        _ => content::HOUR_CHAMBERS[index].demonstration.into(),
                    };
                    self.say(StatusKind::Info, evidence);
                    self.changed();
                }
            }
            El::DoorFloor7 => {
                if self.expedition.floor7_reachable() {
                    self.enter_screen(Screen::Floor7Hub);
                    self.say(StatusKind::Info, content::FLOOR7_INTRO);
                } else {
                    self.say(
                        StatusKind::Refusal,
                        "The loom door is barred until the Veilworks \
                         stands complete — five chambers repaired and \
                         the Thing Behind the Veil fallen. The \
                         Lockheart is recommended for its hearts, but \
                         the door does not wait on it.",
                    );
                }
            }

            El::Floor4Door(index) => {
                let index = index as usize;
                self.enter_screen(Screen::Floor4Chamber(index));
                self.say(StatusKind::Info, content::FLOOR4_CHAMBER_INTROS[index]);
                self.bump();
            }

            El::Floor5Door(index) => {
                let index = index as usize;
                self.enter_screen(Screen::Floor5Chamber(index));
                self.say(StatusKind::Info, content::FLOOR5_CHAMBER_INTROS[index]);
                self.bump();
            }

            El::Floor6Door(index) => {
                let index = index as usize;
                self.enter_screen(Screen::Floor6Chamber(index));
                self.say(StatusKind::Info, content::FLOOR6_CHAMBER_INTROS[index]);
                self.bump();
            }

            El::Floor7Door(index) => {
                let index = index as usize;
                self.enter_screen(Screen::Floor7Chamber(index));
                self.say(StatusKind::Info, content::FLOOR7_CHAMBER_INTROS[index]);
                self.bump();
            }
            El::Floor8Door(index) => {
                let index = index as usize;
                if index >= 5
                    || (index > 0
                        && self.expedition.floor8.chambers[index - 1].state
                            != ChamberState::Repaired)
                {
                    self.say(StatusKind::Refusal, "Repair the prior chamber first.");
                    return;
                }
                self.enter_screen(Screen::Floor8Chamber(index));
                self.say(StatusKind::Info, content::FLOOR8_CHAMBER_INTROS[index]);
                self.bump();
            }

            El::Floor3Door(index) => {
                let index = index as usize;
                self.enter_screen(Screen::Floor3Chamber(index));
                self.say(StatusKind::Info, content::FLOOR3_CHAMBER_INTROS[index]);
                self.bump();
            }

            El::Floor2Door(index) => {
                let index = index as usize;
                if index <= 4
                    && (index == 0
                        || self.expedition.floor2.chambers[index - 1].state
                            == ChamberState::Repaired)
                {
                    self.enter_screen(Screen::Floor2Chamber(index));
                    self.say(StatusKind::Info, F2_DOOR_TEXTS[index]);
                } else if index <= 4 {
                    self.say(
                        StatusKind::Refusal,
                        format!(
                            "Chamber {} — {} stands barred until Chamber {} \
                             — {} is repaired: the grounds teach in order.",
                            index + 1,
                            content::MENAGERIE_CHAMBERS[index].name,
                            index,
                            content::MENAGERIE_CHAMBERS[index - 1].name
                        ),
                    );
                } else {
                    self.say(
                        StatusKind::Info,
                        format!(
                            "Chamber {} — {}: its build lands in a later step; \
                             the scaffolding shows its door.",
                            index + 1,
                            content::MENAGERIE_CHAMBERS[index].name
                        ),
                    );
                }
            }
            El::RosterToggle(group) => {
                self.toggle_roster_group(group as usize);
            }

            El::F4Crest(crest) => {
                if matches!(self.screen, Screen::Floor4Chamber(2)) {
                    let crest = crest as usize;
                    let work = &mut self.expedition.floor4.chambers[2].work;
                    work.crest_choices[crest] = match work.crest_choices[crest] {
                        None => Some(0),
                        Some(2) => Some(0),
                        Some(choice) => Some(choice + 1),
                    };
                    work.crest_proven[crest] = false;
                    let choice = work.crest_choices[crest].unwrap_or(0);
                    self.say(
                        StatusKind::Info,
                        format!(
                            "{}: cut as {}. Its price is not known until the line \
                             measures it.",
                            content::CRESTS[crest],
                            content::CREST_CANDIDATES[crest][choice]
                        ),
                    );
                    self.changed();
                }
            }
            El::F4CrestProve(crest) => {
                if matches!(self.screen, Screen::Floor4Chamber(2)) {
                    let crest = crest as usize;
                    let work = &self.expedition.floor4.chambers[2].work;
                    match work.crest_choices[crest] {
                        None => {
                            self.say(
                                StatusKind::Refusal,
                                "Choose the crest's cut before you ask the line to \
                                 measure it.",
                            );
                        }
                        Some(choice) => {
                            let (size, align) = content::crest_candidate_facts(crest, choice);
                            self.expedition.floor4.chambers[2].work.crest_proven[crest] = true;
                            self.say(
                                StatusKind::Info,
                                format!(
                                    "The line measures {}: size {size}, alignment \
                                     {align}. The stone is spent either way — the \
                                     seat keeps what the line finds.",
                                    content::CREST_CANDIDATES[crest][choice]
                                ),
                            );
                        }
                    }
                    self.changed();
                }
            }
            El::F4TreatySeat(stone) => {
                if matches!(self.screen, Screen::Floor4Chamber(3)) {
                    let work = &mut self.expedition.floor4.chambers[3].work;
                    if work.treaty_order.contains(&stone) {
                        self.say(
                            StatusKind::Info,
                            format!(
                                "{} already stands in the wall.",
                                content::TREATY_STONES[stone as usize].0
                            ),
                        );
                    } else if work.treaty_order.len() >= 4 {
                        self.say(
                            StatusKind::Refusal,
                            "The wall has four seats and all are filled.",
                        );
                    } else {
                        let seat = work.treaty_order.len();
                        work.treaty_order.push(stone);
                        work.treaty_proven = false;
                        self.say(
                            StatusKind::Info,
                            format!(
                                "{} takes seat {}, where the book promises offset {}.",
                                content::TREATY_STONES[stone as usize].0,
                                seat + 1,
                                content::TREATY_PROMISES[seat]
                            ),
                        );
                    }
                    self.changed();
                }
            }
            El::F4TreatyReset => {
                if matches!(self.screen, Screen::Floor4Chamber(3)) {
                    let work = &mut self.expedition.floor4.chambers[3].work;
                    work.treaty_order.clear();
                    work.treaty_proven = false;
                    self.say(
                        StatusKind::Info,
                        "The wall comes down; the stones return to the tray.",
                    );
                    self.changed();
                }
            }
            El::F4TreatyProve => {
                if matches!(self.screen, Screen::Floor4Chamber(3)) {
                    let order = self.expedition.floor4.chambers[3].work.treaty_order.clone();
                    if order.len() < 4 {
                        self.say(
                            StatusKind::Refusal,
                            "The line drops on a finished wall: four seats, no fewer.",
                        );
                    } else if order.contains(&4) {
                        self.say(
                            StatusKind::Refusal,
                            "The line stops at the free-cut arch: it is under no \
                             treaty and promises no offset. A wall that must be \
                             proven cannot stand on a stone that owes nothing.",
                        );
                    } else {
                        let dims: Vec<(u32, u32)> = order
                            .iter()
                            .map(|&stone| {
                                let (_, size, align) = content::TREATY_STONES[stone as usize];
                                (size, align)
                            })
                            .collect();
                        let offsets = puzzles::c_offsets(&dims);
                        self.expedition.floor4.chambers[3].work.treaty_proven = true;
                        let seats: Vec<String> = (0..4)
                            .map(|seat| {
                                let promised = content::TREATY_PROMISES[seat];
                                if offsets[seat] == promised {
                                    format!("seat {}: {}", seat + 1, offsets[seat])
                                } else {
                                    format!(
                                        "seat {}: the book says {promised}, the line \
                                         reads {}",
                                        seat + 1,
                                        offsets[seat]
                                    )
                                }
                            })
                            .collect();
                        self.say(
                            StatusKind::Info,
                            format!("The line reads the wall: {}.", seats.join(" · ")),
                        );
                    }
                    self.changed();
                }
            }
            El::F4PromiseUp => {
                if matches!(self.screen, Screen::Floor4Chamber(3)) {
                    let work = &mut self.expedition.floor4.chambers[3].work;
                    work.final_promise = (work.final_promise + 1).min(32);
                    let promise = work.final_promise;
                    self.say(
                        StatusKind::Info,
                        format!("The book's final promise now reads {promise}."),
                    );
                    self.changed();
                }
            }
            El::F4Fill(stone) => {
                if matches!(self.screen, Screen::Floor4Chamber(4)) {
                    let stone = stone as usize;
                    let work = &mut self.expedition.floor4.chambers[4].work;
                    work.fillings[stone] = (work.fillings[stone] + 1) % 3;
                    let (name, number, ratio) = content::HOLLOW_STONES[stone];
                    let text = match work.fillings[stone] {
                        1 => format!("{name} is filled with the whole number: {number}."),
                        2 => format!("{name} is filled with the ratio: {}.", ratio_text(ratio)),
                        _ => format!("{name} stands empty again."),
                    };
                    self.say(StatusKind::Info, text);
                    self.changed();
                }
            }
            El::F4Tag(stone) => {
                if matches!(self.screen, Screen::Floor4Chamber(4)) {
                    let stone = stone as usize;
                    let work = &mut self.expedition.floor4.chambers[4].work;
                    work.tags[stone] = (work.tags[stone] + 1) % 3;
                    let text = match work.tags[stone] {
                        1 => "The mason tags it in his head: a whole number.".to_string(),
                        2 => "The mason tags it in his head: a ratio.".to_string(),
                        _ => "The mason clears the tag from his head.".to_string(),
                    };
                    self.say(StatusKind::Info, text);
                    self.changed();
                }
            }
            El::F4Read(stone) => {
                if matches!(self.screen, Screen::Floor4Chamber(4)) {
                    let stone = stone as usize;
                    let work = &self.expedition.floor4.chambers[4].work;
                    let (name, number, ratio) = content::HOLLOW_STONES[stone];
                    let text = match puzzles::hollow_bits(work.fillings[stone], number, ratio) {
                        None => format!(
                            "{name} is empty: the tag claims over a cavity \
                             with nothing in it."
                        ),
                        Some(bits) => match work.tags[stone] {
                            0 => format!(
                                "{name} holds its filling untagged: the \
                                 mason has made no claim, and the stone \
                                 keeps its counsel."
                            ),
                            1 => format!(
                                "Read as the tag claims — a whole number: \
                                 {name} answers {bits}."
                            ),
                            _ => format!(
                                "Read as the tag claims — a ratio: {name} \
                                 answers {}.",
                                ratio_text(puzzles::hollow_as_ratio(bits))
                            ),
                        },
                    };
                    self.say(StatusKind::Info, text);
                    self.changed();
                }
            }
            El::F4Cell(cell) => {
                if matches!(self.screen, Screen::Floor4Chamber(4)) {
                    let cell = cell as usize;
                    let work = &mut self.expedition.floor4.chambers[4].work;
                    if work.blank_cells[cell] {
                        self.say(StatusKind::Info, "That cell already stands filled.");
                    } else {
                        work.blank_cells[cell] = true;
                        let filled = work.blank_cells.iter().filter(|c| **c).count();
                        self.say(
                            StatusKind::Info,
                            format!(
                                "The blank stone takes its filling: {filled} \
                                 of four cells stand full."
                            ),
                        );
                    }
                    self.changed();
                }
            }
            El::F4UseBlank => {
                if matches!(self.screen, Screen::Floor4Chamber(4)) {
                    let work = &mut self.expedition.floor4.chambers[4].work;
                    if work.blank_cells.iter().all(|cell| *cell) {
                        work.blank_used = true;
                        self.say(
                            StatusKind::Good,
                            "The blank is used whole: four cells, every one \
                             filled, and the gallery's referee nods it \
                             through.",
                        );
                    } else {
                        work.referee_catches += 1;
                        let filled = work.blank_cells.iter().filter(|c| **c).count();
                        let catches = work.referee_catches;
                        self.say(
                            StatusKind::Refusal,
                            format!(
                                "A whistle: Miri, the gallery's referee, \
                                 catches the use — {filled} of four cells \
                                 filled. The catch stands on the record \
                                 ({catches} so far). Fill the blank whole."
                            ),
                        );
                    }
                    self.changed();
                }
            }
            El::F5Lens(station) => {
                if matches!(self.screen, Screen::Floor5Chamber(4)) {
                    let station = station as usize;
                    let work = &mut self.expedition.floor5.chambers[4].work;
                    if let Some(slot) = work.lensed.get_mut(station) {
                        *slot = true;
                    }
                    match content::STATIONS.get(station) {
                        Some(meta) => match meta.fault {
                            Some(fault) => self.say(
                                StatusKind::Info,
                                format!(
                                    "Through the lens at {}: the fault shows \
                                     plain — {}.",
                                    meta.name,
                                    content::FAULT_KINDS[fault]
                                ),
                            ),
                            None => self.say(
                                StatusKind::Info,
                                format!(
                                    "Through the lens at {}: hands and \
                                     promise agree — nothing hunts here.",
                                    meta.name
                                ),
                            ),
                        },
                        None => self.say(StatusKind::Refusal, "No such station."),
                    }
                    self.changed();
                }
            }
            El::F5Verdict(station) => {
                if matches!(self.screen, Screen::Floor5Chamber(4)) {
                    let station = station as usize;
                    let work = &mut self.expedition.floor5.chambers[4].work;
                    let mut entered = None;
                    if let Some(slot) = work.verdicts.get_mut(station) {
                        *slot = match *slot {
                            0 => 1,
                            1 => 2,
                            _ => 1,
                        };
                        entered = Some(*slot);
                    }
                    match (content::STATIONS.get(station), entered) {
                        (Some(meta), Some(1)) => self.say(
                            StatusKind::Info,
                            format!("{} — verdict entered: sound.", meta.name),
                        ),
                        (Some(meta), Some(_)) => self.say(
                            StatusKind::Info,
                            format!(
                                "{} — verdict entered: faulted. If the \
                                 lens agrees, set its card to the one \
                                 true contract.",
                                meta.name
                            ),
                        ),
                        _ => self.say(StatusKind::Refusal, "No such station."),
                    }
                    self.changed();
                }
            }
            El::F5FixCard(station) => {
                if matches!(self.screen, Screen::Floor5Chamber(4)) {
                    let station = station as usize;
                    match content::STATIONS.get(station) {
                        Some(meta) if meta.fault.is_some() => {
                            let work = &mut self.expedition.floor5.chambers[4].work;
                            let mut showing = 0usize;
                            if let Some(slot) = work.cards.get_mut(station) {
                                *slot = (*slot + 1) % 3;
                                showing = *slot as usize;
                            }
                            self.say(
                                StatusKind::Info,
                                format!(
                                    "{}'s card now reads: {}",
                                    meta.name, meta.contracts[showing]
                                ),
                            );
                        }
                        Some(meta) => self.say(
                            StatusKind::Refusal,
                            format!("{} stands sound: it carries no card to rewrite.", meta.name),
                        ),
                        None => self.say(StatusKind::Refusal, "No such station."),
                    }
                    self.changed();
                }
            }
            El::F5Exhibit(exhibit) => {
                if self.screen == Screen::Floor5Foe {
                    match self.expedition.floor5_foe_exhibit(exhibit as usize) {
                        Ok(text) => self.say(StatusKind::Good, text),
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
            }
            El::F5Case(case) => {
                if self.screen == Screen::Floor5Foe {
                    match self.expedition.floor5_foe_walk_case(case as usize) {
                        Ok(text) => self.say(StatusKind::Good, text),
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
            }
            El::F5FoeCard(line) => {
                if self.screen == Screen::Floor5Foe {
                    let line = line as usize;
                    let foe = &mut self.expedition.floor5.foe;
                    let mut showing = None;
                    if let Some(slot) = foe.card.get_mut(line) {
                        *slot = (*slot + 1) % 3;
                        showing = Some(*slot as usize);
                    }
                    match (content::FOE5_CARD.get(line), showing) {
                        (Some(phrasings), Some(index)) => self.say(
                            StatusKind::Info,
                            format!("The beam's card, line {}: {}", line + 1, phrasings[index]),
                        ),
                        _ => self.say(StatusKind::Refusal, "The card has three lines."),
                    }
                    self.changed();
                }
            }
            El::F4BookTake => {
                if self.screen == Screen::Floor4Foe {
                    self.expedition.floor4_foe_take_book();
                    self.say(
                        StatusKind::Info,
                        "The book is in hand: five load-bearing entries. \
                         Drop the line on every stone it names.",
                    );
                    self.changed();
                }
            }
            El::F4Measure(entry) => {
                if self.screen == Screen::Floor4Foe {
                    match self.expedition.floor4_foe_measure(entry as usize) {
                        Ok(text) => self.say(StatusKind::Info, text),
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
            }
            El::F4Exhibit(entry) => {
                if self.screen == Screen::Floor4Foe {
                    match self.expedition.floor4_foe_exhibit(entry as usize) {
                        Ok(text) => self.say(StatusKind::Good, text),
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
            }
            El::F4ForeignSeat(stone) => {
                if self.screen == Screen::Floor4Foe {
                    let foe = &mut self.expedition.floor4.foe;
                    if foe.foreign_order.contains(&stone) {
                        self.say(
                            StatusKind::Info,
                            format!(
                                "{} already stands in the set.",
                                content::RECUT_FOREIGN[stone as usize].0
                            ),
                        );
                    } else if foe.foreign_order.len() >= 4 {
                        self.say(
                            StatusKind::Refusal,
                            "The set has four seats and all are filled.",
                        );
                    } else {
                        foe.foreign_order.push(stone);
                        foe.foreign_proven = false;
                        foe.gate_passed = false;
                        let seat = foe.foreign_order.len();
                        self.say(
                            StatusKind::Info,
                            format!(
                                "{} takes seat {seat} of the foreign set.",
                                content::RECUT_FOREIGN[stone as usize].0
                            ),
                        );
                    }
                    self.changed();
                }
            }
            El::F4ForeignReset => {
                if self.screen == Screen::Floor4Foe {
                    let foe = &mut self.expedition.floor4.foe;
                    foe.foreign_order.clear();
                    foe.foreign_proven = false;
                    foe.gate_passed = false;
                    self.say(
                        StatusKind::Info,
                        "The foreign set is taken down; the tray is as it was.",
                    );
                    self.changed();
                }
            }
            El::F4ForeignProve => {
                if self.screen == Screen::Floor4Foe {
                    match self.expedition.floor4_foe_prove_foreign() {
                        Ok(text) => self.say(StatusKind::Good, text),
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
            }
            El::F4FreeSeat(stone) => {
                if self.screen == Screen::Floor4Foe {
                    let foe = &mut self.expedition.floor4.foe;
                    if foe.free_order.contains(&stone) {
                        self.say(
                            StatusKind::Info,
                            format!(
                                "{} already stands in the set.",
                                content::RECUT_FREE[stone as usize].0
                            ),
                        );
                    } else if foe.free_order.len() >= 4 {
                        self.say(
                            StatusKind::Refusal,
                            "The set has four seats and all are filled.",
                        );
                    } else {
                        foe.free_order.push(stone);
                        foe.free_proven = false;
                        foe.gate_passed = false;
                        let seat = foe.free_order.len();
                        self.say(
                            StatusKind::Info,
                            format!(
                                "{} takes seat {seat} of the free set.",
                                content::RECUT_FREE[stone as usize].0
                            ),
                        );
                    }
                    self.changed();
                }
            }
            El::F4FreeReset => {
                if self.screen == Screen::Floor4Foe {
                    let foe = &mut self.expedition.floor4.foe;
                    foe.free_order.clear();
                    foe.free_proven = false;
                    foe.gate_passed = false;
                    self.say(
                        StatusKind::Info,
                        "The free set is taken down; the tray is as it was.",
                    );
                    self.changed();
                }
            }
            El::F4FreeProve => {
                if self.screen == Screen::Floor4Foe {
                    match self.expedition.floor4_foe_prove_free() {
                        Ok(text) => self.say(StatusKind::Good, text),
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
            }
            El::F4PromiseDown => {
                if matches!(self.screen, Screen::Floor4Chamber(3)) {
                    let work = &mut self.expedition.floor4.chambers[3].work;
                    work.final_promise = work.final_promise.saturating_sub(1);
                    let promise = work.final_promise;
                    self.say(
                        StatusKind::Info,
                        format!("The book's final promise now reads {promise}."),
                    );
                    self.changed();
                }
            }

            El::F5Watch => {
                if let Screen::Floor5Chamber(index) = self.screen {
                    if let Some(progress) = self.expedition.floor5.chambers.get_mut(index) {
                        progress.work.watched = true;
                    }
                    self.say(
                        StatusKind::Info,
                        match index {
                            0 => content::WALK_CHARTER,
                            1 => content::TENANCY_CHARTER,
                            2 => content::CARD_CHARTER,
                            3 => content::BEAM_CHARTER,
                            4 => content::HUNT_CHARTER,
                            _ => "The Veilwalker nods at the gauze.",
                        },
                    );
                    self.changed();
                }
            }

            El::F5CardLine(tool, line) => {
                if let Screen::Floor5Chamber(2) = self.screen {
                    let tool = tool as usize;
                    let line = line as usize;
                    if let Some(slot) = self
                        .expedition
                        .floor5
                        .chambers
                        .get_mut(2)
                        .and_then(|progress| progress.work.card_lines.get_mut(tool))
                        .and_then(|lines| lines.get_mut(line))
                    {
                        *slot = (*slot + 1) % 3;
                        let phrasing = *slot;
                        let (name, lines, _) = &content::CARD_TOOLS[tool];
                        self.say(
                            StatusKind::Info,
                            format!(
                                "{} — line {} now reads: {}",
                                name,
                                line + 1,
                                lines[line][phrasing as usize]
                            ),
                        );
                    }
                    self.changed();
                }
            }

            El::F5SplitDown => {
                if let Screen::Floor5Chamber(3) = self.screen {
                    let message = {
                        let work = &mut self.expedition.floor5.chambers[3].work;
                        if work.split == 0 {
                            None
                        } else {
                            work.split -= 1;
                            if work.seamed {
                                work.seamed = false;
                                work.access_refused = false;
                                work.worked = [false, false];
                                work.dropped = [false, false];
                                Some(
                                    "A new seam chosen: the beam stands \
                                     unseamed again, and the referee's walk \
                                     is spent — it begins over at the saw."
                                        .to_string(),
                                )
                            } else {
                                Some(format!(
                                    "The chalked seam moves: {} word{} from \
                                     the left end.",
                                    work.split,
                                    if work.split == 1 { "" } else { "s" }
                                ))
                            }
                        }
                    };
                    match message {
                        None => self.say(
                            StatusKind::Info,
                            "The seam stands at the beam's left end already.",
                        ),
                        Some(text) => self.say(StatusKind::Info, text),
                    }
                    self.changed();
                }
            }

            El::F5SplitUp => {
                if let Screen::Floor5Chamber(3) = self.screen {
                    let message = {
                        let work = &mut self.expedition.floor5.chambers[3].work;
                        if work.split >= 6 {
                            None
                        } else {
                            work.split += 1;
                            if work.seamed {
                                work.seamed = false;
                                work.access_refused = false;
                                work.worked = [false, false];
                                work.dropped = [false, false];
                                Some(
                                    "A new seam chosen: the beam stands \
                                     unseamed again, and the referee's walk \
                                     is spent — it begins over at the saw."
                                        .to_string(),
                                )
                            } else {
                                Some(format!(
                                    "The chalked seam moves: {} word{} from \
                                     the left end.",
                                    work.split,
                                    if work.split == 1 { "" } else { "s" }
                                ))
                            }
                        }
                    };
                    match message {
                        None => self.say(
                            StatusKind::Info,
                            "The seam stands at the beam's right end already.",
                        ),
                        Some(text) => self.say(StatusKind::Info, text),
                    }
                    self.changed();
                }
            }

            El::F5Seam => {
                if let Screen::Floor5Chamber(3) = self.screen {
                    let work = &mut self.expedition.floor5.chambers[3].work;
                    if work.seamed {
                        self.say(
                            StatusKind::Info,
                            "The beam already stands seamed at this split.",
                        );
                    } else if work.split == 0 {
                        self.say(
                            StatusKind::Refusal,
                            "A seam at the very start leaves no left half \
                             at all: the face will not seam air.",
                        );
                    } else if work.split >= 6 {
                        self.say(
                            StatusKind::Refusal,
                            "A seam at the very end leaves no right half \
                             at all: the face will not seam air.",
                        );
                    } else {
                        work.seamed = true;
                        let (left, right) = puzzles::beam_halves(work.split);
                        self.say(
                            StatusKind::Good,
                            format!(
                                "Seamed: {} word{} to the left of the seam, \
                                 {} to the right. The seam's contract now \
                                 governs both halves.",
                                left.len(),
                                if left.len() == 1 { "" } else { "s" },
                                right.len()
                            ),
                        );
                    }
                    self.changed();
                }
            }

            El::F5Reach => {
                if let Screen::Floor5Chamber(3) = self.screen {
                    let work = &mut self.expedition.floor5.chambers[3].work;
                    if !work.seamed {
                        self.say(
                            StatusKind::Refusal,
                            "Seam the beam first: unseamed, there are no \
                             halves, and nothing for a hand to reach past.",
                        );
                    } else if work.access_refused {
                        self.say(
                            StatusKind::Info,
                            "The face has already refused the over-reach; \
                             the ruling stands on the record.",
                        );
                    } else {
                        work.access_refused = true;
                        self.say(
                            StatusKind::Refusal,
                            "A hand reaches one word past the left half's \
                             end — and the face refuses it, by the seam's \
                             card: a half ends where its contract says it \
                             ends. The ruling stands on the record.",
                        );
                    }
                    self.changed();
                }
            }

            El::F5WorkHalves => {
                if let Screen::Floor5Chamber(3) = self.screen {
                    let work = &mut self.expedition.floor5.chambers[3].work;
                    if !work.seamed {
                        self.say(
                            StatusKind::Refusal,
                            "Seam the beam first: the crews work halves, \
                             and unseamed there are none.",
                        );
                    } else if work.worked == [true, true] {
                        self.say(StatusKind::Info, "Both halves already stand worked.");
                    } else {
                        work.worked = [true, true];
                        self.say(
                            StatusKind::Good,
                            "Both crews work at once, one to each half; \
                             neither hand crosses the seam, and the beam \
                             holds under both.",
                        );
                    }
                    self.changed();
                }
            }

            El::F5DropLeft => {
                if let Screen::Floor5Chamber(3) = self.screen {
                    let work = &mut self.expedition.floor5.chambers[3].work;
                    if !work.seamed {
                        self.say(
                            StatusKind::Refusal,
                            "Seam the beam first: there is nothing to drop \
                             in order until the halves exist.",
                        );
                    } else if work.worked != [true, true] {
                        self.say(
                            StatusKind::Refusal,
                            "Work both halves first: the drop is the \
                             walk's last ruling, not its first.",
                        );
                    } else if work.dropped[0] {
                        self.say(StatusKind::Info, "The left half already lies on the floor.");
                    } else {
                        work.dropped[0] = true;
                        self.say(
                            StatusKind::Good,
                            "The left half comes down first, in the order \
                             the seam's card prescribes.",
                        );
                    }
                    self.changed();
                }
            }

            El::F5DropRight => {
                if let Screen::Floor5Chamber(3) = self.screen {
                    let work = &mut self.expedition.floor5.chambers[3].work;
                    if !work.seamed {
                        self.say(
                            StatusKind::Refusal,
                            "Seam the beam first: there is nothing to drop \
                             in order until the halves exist.",
                        );
                    } else if !work.dropped[0] {
                        self.say(
                            StatusKind::Refusal,
                            "The card's order is left first: a right-first \
                             drop is refused, with the reason on the card \
                             — the left half still stands on its trestle.",
                        );
                    } else if work.dropped[1] {
                        self.say(
                            StatusKind::Info,
                            "The right half already lies on the floor.",
                        );
                    } else {
                        work.dropped[1] = true;
                        self.say(
                            StatusKind::Good,
                            "The right half comes down after the left. The \
                             drop order stands kept, and the beam's walk \
                             is complete.",
                        );
                    }
                    self.changed();
                }
            }

            El::F5Card(step) => {
                if let Screen::Floor5Chamber(0) = self.screen {
                    let step = step as usize;
                    self.expedition.floor5.chambers[0].work.cards_read[step] = true;
                    let (card, seen, _) = content::STEP_CARDS[step];
                    self.say(
                        StatusKind::Info,
                        format!("Card {} — {card} The yard shows: {seen}.", step + 1),
                    );
                    self.changed();
                }
            }

            El::F5Walk => {
                if let Screen::Floor5Chamber(0) = self.screen {
                    let (walked, read) = {
                        let work = &self.expedition.floor5.chambers[0].work;
                        (
                            work.walked,
                            work.cards_read.get(work.walked).copied().unwrap_or(false),
                        )
                    };
                    if walked >= 6 {
                        self.say(StatusKind::Info, "The path stands walked.");
                    } else if !read {
                        self.say(
                            StatusKind::Refusal,
                            "Read the card first: the walker steps on read \
                             cards only — an unread step is a guess with \
                             your weight on it.",
                        );
                    } else if puzzles::step_cracked(walked) {
                        self.say(
                            StatusKind::Refusal,
                            "The pole rings the stone and it gives a dull, \
                             split note — the footing fails its card. This \
                             step is not walked; it is refused, by name.",
                        );
                    } else {
                        self.expedition.floor5.chambers[0].work.walked += 1;
                        let now = self.expedition.floor5.chambers[0].work.walked;
                        self.say(
                            StatusKind::Info,
                            if now == 6 {
                                "The last stone takes her weight true. The \
                                 path stands walked."
                                    .to_string()
                            } else {
                                format!("Step {} stands. The yard holds.", now)
                            },
                        );
                    }
                    self.changed();
                }
            }

            El::F5RefuseStep => {
                if let Screen::Floor5Chamber(0) = self.screen {
                    let (walked, read) = {
                        let work = &self.expedition.floor5.chambers[0].work;
                        (
                            work.walked,
                            work.cards_read.get(work.walked).copied().unwrap_or(false),
                        )
                    };
                    if walked >= 6 {
                        self.say(StatusKind::Info, "The path stands walked.");
                    } else if !read {
                        self.say(
                            StatusKind::Refusal,
                            "Read the card first: a refusal, like a step, \
                             is made on the card — not on a hunch.",
                        );
                    } else if puzzles::step_cracked(walked) {
                        let work = &mut self.expedition.floor5.chambers[0].work;
                        work.refused = true;
                        work.walked += 1;
                        self.say(
                            StatusKind::Good,
                            "Refused by name: the cracked stone is stepped \
                             around, its card honoured in the only way it \
                             can be. The refusal stands on the record.",
                        );
                    } else {
                        self.say(
                            StatusKind::Refusal,
                            "This footing holds: the yard rings true and \
                             the card allows the step. Refusing a sound \
                             step is not caution — it is a misread card.",
                        );
                    }
                    self.changed();
                }
            }

            El::F5Placard(index) => {
                if let Screen::Floor5Chamber(1) = self.screen {
                    let index = index as usize;
                    if self.expedition.floor5.chambers[1].work.judged {
                        self.say(
                            StatusKind::Info,
                            "The referee has stamped the calls; what \
                             remains is the annotations.",
                        );
                    } else if let Some(slot) = self.expedition.floor5.chambers[1]
                        .work
                        .predictions
                        .get_mut(index)
                    {
                        *slot = (*slot + 1) % 3;
                        let word = match *slot {
                            1 => "SOUND",
                            2 => "UNSOUND",
                            _ => "uncalled",
                        };
                        self.say(
                            StatusKind::Info,
                            format!("Tenancy {} called {word}.", index + 1),
                        );
                    }
                    self.changed();
                }
            }

            El::F5Judge => {
                if let Screen::Floor5Chamber(1) = self.screen {
                    let work = &mut self.expedition.floor5.chambers[1].work;
                    if work.judged {
                        self.say(
                            StatusKind::Info,
                            "The referee has already stamped this set.",
                        );
                    } else if work.predictions.contains(&0) {
                        self.say(
                            StatusKind::Refusal,
                            "Call every placard first: the referee stamps \
                             a full set, or none.",
                        );
                    } else {
                        work.judged = true;
                        let correct = puzzles::tenancy_correct(&work.predictions);
                        self.say(
                            StatusKind::Info,
                            format!(
                                "The referee stamps the set: {correct} of 8 \
                                 true. {}",
                                if correct >= 7 {
                                    "The calls stand — annotate every miss \
                                     with its deciding rule."
                                } else {
                                    "Below the bar of seven: reset the \
                                     chamber and call them again."
                                }
                            ),
                        );
                    }
                    self.changed();
                }
            }

            El::F5Annotate(index) => {
                if let Screen::Floor5Chamber(1) = self.screen {
                    let index = index as usize;
                    let missed = {
                        let work = &self.expedition.floor5.chambers[1].work;
                        work.judged && puzzles::tenancy_missed(&work.predictions, index)
                    };
                    if !missed {
                        self.say(
                            StatusKind::Refusal,
                            "Only a stamped miss is annotated: the true \
                             calls need no rule named under them.",
                        );
                    } else {
                        let work = &mut self.expedition.floor5.chambers[1].work;
                        let next = match work.annotations[index] {
                            None => Some(0),
                            Some(rule) if rule + 1 < content::TENANCY_RULES.len() => Some(rule + 1),
                            Some(_) => None,
                        };
                        work.annotations[index] = next;
                        self.say(
                            StatusKind::Info,
                            match next {
                                Some(rule) => format!(
                                    "Tenancy {} annotated: {}",
                                    index + 1,
                                    content::TENANCY_RULES[rule]
                                ),
                                None => format!("Tenancy {} annotation cleared.", index + 1),
                            },
                        );
                    }
                    self.changed();
                }
            }

            El::F6DayOp(op) => {
                if let Screen::Floor6Chamber(0) = self.screen {
                    let op = op as usize;
                    let walked = self.expedition.floor6.chambers[0].work.day_walked;
                    if walked.get(op).copied().unwrap_or(false) {
                        self.say(
                            StatusKind::Info,
                            "That operation already stands on the day.",
                        );
                    } else if walked.iter().take(op).any(|done| !*done) {
                        self.say(
                            StatusKind::Refusal,
                            "The day is walked in order: an operation \
                             stands only on the ones before it.",
                        );
                    } else {
                        self.expedition.floor6.chambers[0].work.day_walked[op] = true;
                        let walked = self.expedition.floor6.chambers[0].work.day_walked;
                        let (state, refused) = puzzles::cell_day_replay(&walked);
                        let (porter, action, _) = content::CELL_DAY[op];
                        if refused == Some(op) {
                            self.expedition.floor6.chambers[0].work.bell_struck = true;
                            self.say(
                                StatusKind::Good,
                                format!(
                                    "{porter} {action} — and the heart refuses: \
                                     a share still stands held. The bell strikes, \
                                     and the refusal stands on the record."
                                ),
                            );
                        } else {
                            self.say(
                                StatusKind::Info,
                                format!(
                                    "{porter} {action} — the heart stands {}.",
                                    puzzles::flag_state_name(state)
                                ),
                            );
                        }
                    }
                    self.changed();
                }
            }

            El::F6BrazierCall(call) => {
                if let Screen::Floor6Chamber(1) = self.screen {
                    let call = call as usize;
                    let calls = self.expedition.floor6.chambers[1].work.calls;
                    if calls.get(call).copied().unwrap_or(false) {
                        let (_, count) = puzzles::brazier_replay(&calls);
                        self.say(
                            StatusKind::Info,
                            format!(
                                "That call already stands. The brazier has \
                                 been kindled {count} time in all."
                            ),
                        );
                    } else if calls.iter().take(call).any(|done| !*done) {
                        self.say(
                            StatusKind::Refusal,
                            "The calls are made in order: a call stands \
                             only on the ones before it.",
                        );
                    } else {
                        self.expedition.floor6.chambers[1].work.calls[call] = true;
                        let calls = self.expedition.floor6.chambers[1].work.calls;
                        let (lit, count) = puzzles::brazier_replay(&calls);
                        self.say(
                            StatusKind::Info,
                            format!(
                                "{} — {}.",
                                content::BRAZIER_CALLS[call],
                                if lit {
                                    format!(
                                        "the flame stands lit; kindled {count} \
                                         time in all"
                                    )
                                } else {
                                    "the brazier stands dark".to_string()
                                }
                            ),
                        );
                    }
                    self.changed();
                }
            }

            El::F6BoundUp => {
                if let Screen::Floor6Chamber(2) = self.screen {
                    let bound = {
                        let work = &mut self.expedition.floor6.chambers[2].work;
                        if work.spin_bound < 9 {
                            work.spin_bound += 1;
                            work.gave_up = false;
                        }
                        work.spin_bound
                    };
                    self.say(StatusKind::Info, format!("The bound stands at {bound}."));
                    self.changed();
                }
            }

            El::F6BoundDown => {
                if let Screen::Floor6Chamber(2) = self.screen {
                    let bound = {
                        let work = &mut self.expedition.floor6.chambers[2].work;
                        if work.spin_bound > 0 {
                            work.spin_bound -= 1;
                            work.gave_up = false;
                        }
                        work.spin_bound
                    };
                    self.say(
                        StatusKind::Info,
                        if bound == 0 {
                            "The bound is lifted: the heart is unbounded \
                             again — and unproven."
                                .to_string()
                        } else {
                            format!("The bound stands at {bound}.")
                        },
                    );
                    self.changed();
                }
            }

            El::F6SpinRun => {
                if let Screen::Floor6Chamber(2) = self.screen {
                    let bound = self.expedition.floor6.chambers[2].work.spin_bound;
                    if bound == 0 {
                        self.say(
                            StatusKind::Refusal,
                            "Set the bound first: an unbounded spin is \
                             not a heart, it is a hazard with a handle.",
                        );
                    } else {
                        let (attempts, acquired) = puzzles::spin_heart_run(bound, false);
                        self.expedition.floor6.chambers[2].work.gave_up = !acquired;
                        self.say(
                            StatusKind::Good,
                            format!(
                                "The heart spins: {attempts} attempts, and \
                                 the flag never rises — the setter is \
                                 another porter's work, and she never \
                                 comes. At its bound the heart gives up, \
                                 honestly and on the record."
                            ),
                        );
                    }
                    self.changed();
                }
            }

            El::F6Annotate(claim) => {
                if let Screen::Floor6Chamber(2) = self.screen {
                    let claim = claim as usize;
                    if let Some(slot) = self.expedition.floor6.chambers[2]
                        .work
                        .spin_annotations
                        .get_mut(claim)
                    {
                        *slot = (*slot + 1) % 4;
                        let choice = *slot;
                        self.say(
                            StatusKind::Info,
                            if choice == 0 {
                                format!("Claim {} annotation cleared.", claim + 1)
                            } else {
                                let ordering = content::ORDERING_NAMES
                                    [content::SPIN_CLAIMS[claim].1[choice as usize - 1]];
                                format!(
                                    "Claim {} annotated: {ordering} — recorded, \
                                     provisional until the Loom Halls.",
                                    claim + 1
                                )
                            },
                        );
                    }
                    self.changed();
                }
            }

            El::F6CensusCycle(class) => {
                if let Screen::Floor6Chamber(3) = self.screen {
                    let class = class as usize;
                    let work = &mut self.expedition.floor6.chambers[3].work;
                    if let Some(slot) = work.census.get_mut(class) {
                        *slot = (*slot + 1) % 6;
                        work.census_judged = false;
                        let count = *slot;
                        self.say(
                            StatusKind::Info,
                            format!("{} counted at {count}.", content::CENSUS_CLASSES[class]),
                        );
                    }
                    self.changed();
                }
            }

            El::F6CensusSubmit => {
                if let Screen::Floor6Chamber(3) = self.screen {
                    let census = self.expedition.floor6.chambers[3].work.census;
                    if census == puzzles::day_census() {
                        self.expedition.floor6.chambers[3].work.census_judged = true;
                        self.say(
                            StatusKind::Good,
                            "The slate tallies with the day: every state \
                             the heart can truly reach, counted once, no \
                             more conjured. The census stands judged true.",
                        );
                    } else {
                        self.say(
                            StatusKind::Info,
                            "The slate disagrees with the day. Count \
                             again — every ordering of every turn, every \
                             refusal standing as itself — and submit \
                             again; a wrong census costs nothing but \
                             the recount.",
                        );
                    }
                    self.changed();
                }
            }

            El::F6Choose(datum) => {
                if let Screen::Floor6Chamber(4) = self.screen {
                    let datum = datum as usize;
                    if let Some(slot) = self.expedition.floor6.chambers[4]
                        .work
                        .choices
                        .get_mut(datum)
                    {
                        *slot = (*slot + 1) % 4;
                        let choice = *slot;
                        self.say(
                            StatusKind::Info,
                            if choice == 0 {
                                format!("{} stands unhoused.", content::CELL_DATA[datum].name)
                            } else {
                                format!(
                                    "{} is housed in {}.",
                                    content::CELL_DATA[datum].name,
                                    content::CELL_KINDS[choice as usize - 1]
                                )
                            },
                        );
                    }
                    self.changed();
                }
            }

            El::F6Invariant(datum) => {
                if let Screen::Floor6Chamber(4) = self.screen {
                    let datum = datum as usize;
                    if let Some(slot) = self.expedition.floor6.chambers[4]
                        .work
                        .invariants
                        .get_mut(datum)
                    {
                        *slot = (*slot + 1) % 4;
                        let choice = *slot;
                        self.say(
                            StatusKind::Info,
                            if choice == 0 {
                                format!(
                                    "{}'s door stands unwritten.",
                                    content::CELL_DATA[datum].name
                                )
                            } else {
                                format!(
                                    "{}'s door now reads: {}",
                                    content::CELL_DATA[datum].name,
                                    content::CELL_DATA[datum].sentences[choice as usize - 1]
                                )
                            },
                        );
                    }
                    self.changed();
                }
            }

            El::F6Exhibit(exhibit) => {
                if self.screen == Screen::Floor6Foe {
                    match self.expedition.floor6_foe_exhibit(exhibit as usize) {
                        Ok(text) => self.say(StatusKind::Good, text),
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
            }

            El::F6Loom(case) => {
                if self.screen == Screen::Floor6Foe {
                    match self.expedition.floor6_foe_walk_case(case as usize) {
                        Ok(text) => self.say(StatusKind::Good, text),
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
            }

            El::F6FoeCard(line) => {
                if self.screen == Screen::Floor6Foe {
                    let line = line as usize;
                    let foe = &mut self.expedition.floor6.foe;
                    let mut showing = None;
                    if let Some(slot) = foe.card_lines.get_mut(line) {
                        *slot = (*slot + 1) % 3;
                        showing = Some(*slot as usize);
                    }
                    match (content::FOE6_CARD.get(line), showing) {
                        (Some(phrasings), Some(index)) => self.say(
                            StatusKind::Info,
                            format!("The staff's card, line {}: {}", line + 1, phrasings[index]),
                        ),
                        _ => self.say(StatusKind::Refusal, "The card has three lines."),
                    }
                    self.changed();
                }
            }

            El::F6Watch => {
                if let Screen::Floor6Chamber(index) = self.screen {
                    if let Some(progress) = self.expedition.floor6.chambers.get_mut(index) {
                        progress.work.watched = true;
                    }
                    self.say(
                        StatusKind::Info,
                        match index {
                            0 => content::CELL_CHARTER,
                            1 => content::BRAZIER_CHARTER,
                            2 => content::SPIN_CHARTER,
                            3 => content::CENSUS_CHARTER,
                            4 => content::CHOOSING_CHARTER,
                            _ => "Lockheart nods at the strongboxes.",
                        },
                    );
                    self.changed();
                }
            }

            El::F7JoinCycle(thread) => {
                if let Screen::Floor7Chamber(0) = self.screen {
                    let thread = thread as usize;
                    if let Some(work) = self.expedition.floor7.chambers[0]
                        .work
                        .join_order
                        .get_mut(thread)
                    {
                        *work = (*work + 1) % 7;
                    }
                    self.expedition.floor7.chambers[0].work.scoped = false;
                    let slot = self.expedition.floor7.chambers[0].work.join_order[thread];
                    let meta = &content::SCOPED_THREADS[thread];
                    self.say(
                        StatusKind::Info,
                        format!(
                            "{} — join slot {}.",
                            meta.name,
                            if slot == 0 {
                                "unassigned".to_string()
                            } else {
                                slot.to_string()
                            }
                        ),
                    );
                    self.changed();
                }
            }

            El::F7ScopeJudge => {
                if let Screen::Floor7Chamber(0) = self.screen {
                    let order = self.expedition.floor7.chambers[0].work.join_order;
                    match puzzles::scoped_order_fault(&order) {
                        None => {
                            self.expedition.floor7.chambers[0].work.scoped = true;
                            self.say(
                                StatusKind::Good,
                                "The order stands: every thread joined inside \
                                 the scope, the early threads home in time.",
                            );
                        }
                        Some(fault) => {
                            self.expedition.floor7.chambers[0].work.scoped = false;
                            self.say(StatusKind::Refusal, format!("The order fails: {fault}."));
                        }
                    }
                    self.changed();
                }
            }

            El::F7SealCycle(tool) => {
                if let Screen::Floor7Chamber(1) = self.screen {
                    let tool = tool as usize;
                    if let Some(work) = self.expedition.floor7.chambers[1].work.seals.get_mut(tool)
                    {
                        *work = (*work + 1) % 4;
                    }
                    self.expedition.floor7.chambers[1].work.judged = false;
                    let seal = self.expedition.floor7.chambers[1].work.seals[tool];
                    let meta = &content::SEAL_TOOLS[tool];
                    self.say(
                        StatusKind::Info,
                        format!(
                            "{} — {}.",
                            meta.name,
                            if seal == 0 {
                                "unsealed".to_string()
                            } else {
                                content::SEAL_NAMES[(seal - 1) as usize].to_string()
                            }
                        ),
                    );
                    self.changed();
                }
            }

            El::F7SealJudge => {
                if let Screen::Floor7Chamber(1) = self.screen {
                    let seals = self.expedition.floor7.chambers[1].work.seals;
                    if puzzles::seals_complete(&seals) {
                        self.expedition.floor7.chambers[1].work.judged = true;
                        self.say(
                            StatusKind::Good,
                            "The seals stand true: each tool sealed as it \
                             is — and the phantom seal refused.",
                        );
                    } else {
                        self.expedition.floor7.chambers[1].work.judged = false;
                        self.say(
                            StatusKind::Refusal,
                            "The desk refuses the set: a seal does not match \
                             its tool. Read the cards again — parts, then \
                             fine print.",
                        );
                    }
                    self.changed();
                }
            }

            El::F7EdgeToggle(edge) => {
                if let Screen::Floor7Chamber(2) = self.screen {
                    let edge = edge as usize;
                    if let Some(work) = self.expedition.floor7.chambers[2].work.edges.get_mut(edge)
                    {
                        *work = !*work;
                    }
                    self.expedition.floor7.chambers[2].work.graded = false;
                    let (before, after) = content::WALL_EDGES[edge];
                    let chalked = self.expedition.floor7.chambers[2].work.edges[edge];
                    self.say(
                        StatusKind::Info,
                        format!(
                            "{} → {} — {}.",
                            before,
                            after,
                            if chalked {
                                "chalked as an edge"
                            } else {
                                "un-chalked"
                            }
                        ),
                    );
                    self.changed();
                }
            }

            El::F7WeakCycle => {
                if let Screen::Floor7Chamber(2) = self.screen {
                    let work = &mut self.expedition.floor7.chambers[2].work;
                    work.weak_marked = (work.weak_marked + 1) % 5;
                    work.graded = false;
                    let marked = self.expedition.floor7.chambers[2].work.weak_marked;
                    self.say(
                        StatusKind::Info,
                        format!(
                            "The weakened claim marked: {}.",
                            if marked == 0 {
                                "none".to_string()
                            } else {
                                format!("claim {}", marked)
                            }
                        ),
                    );
                    self.changed();
                }
            }

            El::F7StaleWitness => {
                if let Screen::Floor7Chamber(2) = self.screen {
                    self.expedition.floor7.chambers[2].work.stale_found = true;
                    self.say(
                        StatusKind::Good,
                        "You carry the witness: the shuttle's token is in the \
                         spin heart's hand — claimed at the second bell and \
                         held since. The dawn note was true when written; \
                         standing against the token, it is a stale tide, \
                         and it is found.",
                    );
                    self.changed();
                }
            }

            El::F7WallGrade => {
                if let Screen::Floor7Chamber(2) = self.screen {
                    let work = &self.expedition.floor7.chambers[2].work;
                    let (edges, weak, stale) = (work.edges, work.weak_marked, work.stale_found);
                    match puzzles::wall_fault(&edges, weak, stale) {
                        None => {
                            self.expedition.floor7.chambers[2].work.graded = true;
                            self.say(
                                StatusKind::Good,
                                "The wall stands graded true: its edges are the \
                                 true set, its weakened claim is marked, and \
                                 its stale tide is found by the witness.",
                            );
                        }
                        Some(fault) => {
                            self.expedition.floor7.chambers[2].work.graded = false;
                            self.say(
                                StatusKind::Refusal,
                                format!("The wall does not grade: {fault}."),
                            );
                        }
                    }
                    self.changed();
                }
            }

            El::F7PredictCycle(step) => {
                if let Screen::Floor7Chamber(3) = self.screen {
                    let step = step as usize;
                    if let Some(work) = self.expedition.floor7.chambers[3]
                        .work
                        .predictions
                        .get_mut(step)
                    {
                        *work = (*work + 1) % 4;
                    }
                    self.expedition.floor7.chambers[3].work.judged = false;
                    let foretold = self.expedition.floor7.chambers[3].work.predictions[step];
                    self.say(
                        StatusKind::Info,
                        format!(
                            "Step {} foretold: {}.",
                            step + 1,
                            if foretold == 0 {
                                "—".to_string()
                            } else {
                                foretold.to_string()
                            }
                        ),
                    );
                    self.changed();
                }
            }

            El::F7ArcJudge => {
                if let Screen::Floor7Chamber(3) = self.screen {
                    let predictions = self.expedition.floor7.chambers[3].work.predictions;
                    if puzzles::arc_foretold(&predictions) {
                        self.expedition.floor7.chambers[3].work.judged = true;
                        self.say(
                            StatusKind::Good,
                            "The referee's book agrees, step for step: the \
                             echoes and the counts as foretold.",
                        );
                    } else {
                        self.expedition.floor7.chambers[3].work.judged = false;
                        self.say(
                            StatusKind::Refusal,
                            "The referee's book disagrees: somewhere an echo \
                             was trusted past its book, or a count was \
                             hoped instead of held. Run the script again \
                             in your hands.",
                        );
                    }
                    self.changed();
                }
            }

            El::F7VerdictCycle(history) => {
                if let Screen::Floor7Chamber(4) = self.screen {
                    let history = history as usize;
                    if let Some(work) = self.expedition.floor7.chambers[4]
                        .work
                        .verdicts
                        .get_mut(history)
                    {
                        *work = (*work + 1) % 3;
                    }
                    let verdict = self.expedition.floor7.chambers[4].work.verdicts[history];
                    self.say(
                        StatusKind::Info,
                        format!(
                            "History {} — verdict: {}.",
                            history + 1,
                            match verdict {
                                1 => "linearizable",
                                2 => "not linearizable",
                                _ => "unentered",
                            }
                        ),
                    );
                    self.changed();
                }
            }

            El::F7WitnessCycle => {
                if let Screen::Floor7Chamber(4) = self.screen {
                    let work = &mut self.expedition.floor7.chambers[4].work;
                    work.witness = (work.witness + 1) % 4;
                    let witness = self.expedition.floor7.chambers[4].work.witness;
                    self.say(
                        StatusKind::Info,
                        format!(
                            "The irreconcilable pair named: {}.",
                            if witness == 0 {
                                "none".to_string()
                            } else {
                                let (a, b) = content::WITNESS_PAIRS[(witness - 1) as usize];
                                format!("{a} / {b}")
                            }
                        ),
                    );
                    self.changed();
                }
            }

            El::F7Exhibit(exhibit) => {
                if self.screen == Screen::Floor7Foe {
                    let shown = exhibit as usize;
                    match self.expedition.floor7_foe_show_exhibit(shown) {
                        Ok(()) => {
                            let text = match shown {
                                0 => "Ansel claims the North Stair, then the \
                                      South. Berta claims the South Stair, \
                                      then the North. The orders are spoken \
                                      aloud — and they are exact opposites."
                                    .to_string(),
                                1 => "The waits-for chart is unrolled between \
                                      them. Draw its four edges: who waits \
                                      for what, and who holds it — until the \
                                      cycle stands visible."
                                    .to_string(),
                                _ => {
                                    let report = puzzles::loom::explore(
                                        &puzzles::foe_servant_programs(),
                                        4096,
                                    );
                                    let trace =
                                        report
                                            .deadlock
                                            .map(|choices| {
                                                choices
                                                    .iter()
                                                    .map(|choice| {
                                                        if *choice == 0 { "Ansel" } else { "Berta" }
                                                    })
                                                    .collect::<Vec<_>>()
                                                    .join(" steps; ")
                                            })
                                            .unwrap_or_default();
                                    format!(
                                        "The loom runs it — not argued, RUN: {trace} \
                                         steps. Then no hand can move: Ansel holds \
                                         the North Stair and waits for the South; \
                                         Berta holds the South and waits for the \
                                         North. {} interleavings were searched to \
                                         stand here.",
                                        report.interleavings_tested
                                    )
                                }
                            };
                            self.say(StatusKind::Good, text);
                        }
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
            }

            El::F7FoeEdge(edge) => {
                if self.screen == Screen::Floor7Foe {
                    let edge = edge as usize;
                    match self.expedition.floor7_foe_connect_edge(edge) {
                        Ok(()) => self.say(
                            StatusKind::Good,
                            format!("Drawn: {}.", content::FOE7_EDGES[edge]),
                        ),
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
            }

            El::F7Load(load) => {
                if self.screen == Screen::Floor7Foe {
                    let load = load as usize;
                    match self.expedition.floor7_foe_walk_load(load) {
                        Ok(report) => {
                            let (name, producers, per_producer) = content::FOE7_LOADS[load];
                            self.say(
                                StatusKind::Good,
                                format!(
                                    "{} walks the queue: {} hands × {} messages \
                                     — {} sent, {} received, and the received \
                                     set is the sent set, exactly.",
                                    name, producers, per_producer, report.sent, report.received
                                ),
                            );
                        }
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
            }

            El::F7Pressure => {
                if self.screen == Screen::Floor7Foe {
                    match self.expedition.floor7_foe_show_pressure() {
                        Ok((standing, _)) => self.say(
                            StatusKind::Good,
                            format!(
                                "The queue fills: {standing} messages stand \
                                 in it, and the next send WAITS — held by \
                                 the hall's own hand, neither dropped nor \
                                 spun. Back-pressure, shown."
                            ),
                        ),
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
            }

            El::F7OrderCycle(claimable) => {
                if self.screen == Screen::Floor7Foe {
                    let claimable = claimable as usize;
                    if self.expedition.floor7_foe_cycle_order(claimable).is_ok() {
                        let rank = self.expedition.floor7_foe_order_rank(claimable);
                        self.say(
                            StatusKind::Info,
                            format!(
                                "{} — posted {}.",
                                content::FOE7_CLAIMABLES[claimable],
                                if rank == 0 {
                                    "unranked".to_string()
                                } else {
                                    format!("rank {rank}")
                                }
                            ),
                        );
                    }
                    self.changed();
                }
            }

            El::F7Watch => {
                if let Screen::Floor7Chamber(index) = self.screen {
                    if let Some(progress) = self.expedition.floor7.chambers.get_mut(index) {
                        progress.work.watched = true;
                    }
                    self.say(
                        StatusKind::Info,
                        match index {
                            0 => content::SCOPED_CHARTER,
                            1 => content::SEALS_CHARTER,
                            2 => content::WALL_WITNESS_CHARTER,
                            3 => content::ARC_CHARTER,
                            4 => content::STACK_CHARTER,
                            _ => "Threadweaver nods at the looms.",
                        },
                    );
                    self.changed();
                }
            }

            El::F4Watch => {
                if let Screen::Floor4Chamber(index) = self.screen {
                    if let Some(progress) = self.expedition.floor4.chambers.get_mut(index) {
                        progress.work.watched = true;
                    }
                    self.say(
                        StatusKind::Info,
                        match index {
                            0 => content::BENCH_CHARTER,
                            1 => content::WALL_CHARTER,
                            2 => content::CREST_CHARTER,
                            3 => content::TREATY_CHARTER,
                            4 => content::HOLLOW_CHARTER,
                            _ => "The Plumbmason nods at the gallery.",
                        },
                    );
                    self.changed();
                }
            }
            El::F4Stone(stone) => {
                if self.screen == Screen::Floor4Chamber(0) {
                    self.f4_stone = stone;
                    self.say(StatusKind::Info, content::BENCH_STONES[stone as usize]);
                    self.bump();
                }
            }
            El::F4SizeUp => {
                if self.screen == Screen::Floor4Chamber(0) {
                    let stone = self.f4_stone as usize;
                    let work = &mut self.expedition.floor4.chambers[0].work;
                    work.pred_size[stone] = Some(match work.pred_size[stone] {
                        None => 1,
                        Some(64) => 1,
                        Some(size) => size + 1,
                    });
                    self.changed();
                }
            }
            El::F4SizeDown => {
                if self.screen == Screen::Floor4Chamber(0) {
                    let stone = self.f4_stone as usize;
                    let work = &mut self.expedition.floor4.chambers[0].work;
                    work.pred_size[stone] = Some(match work.pred_size[stone] {
                        None => 64,
                        Some(1) => 64,
                        Some(size) => size - 1,
                    });
                    self.changed();
                }
            }
            El::F4AlignUp => {
                if self.screen == Screen::Floor4Chamber(0) {
                    let stone = self.f4_stone as usize;
                    let work = &mut self.expedition.floor4.chambers[0].work;
                    work.pred_align[stone] = Some(match work.pred_align[stone] {
                        None => 1,
                        Some(1) => 2,
                        Some(2) => 4,
                        Some(4) => 8,
                        Some(8) => 16,
                        Some(_) => 1,
                    });
                    self.changed();
                }
            }
            El::F4AlignDown => {
                if self.screen == Screen::Floor4Chamber(0) {
                    let stone = self.f4_stone as usize;
                    let work = &mut self.expedition.floor4.chambers[0].work;
                    work.pred_align[stone] = Some(match work.pred_align[stone] {
                        None => 16,
                        Some(16) => 8,
                        Some(8) => 4,
                        Some(4) => 2,
                        Some(2) => 1,
                        Some(_) => 16,
                    });
                    self.changed();
                }
            }
            El::F4DropLine => {
                if self.screen == Screen::Floor4Chamber(0) {
                    let stone = self.f4_stone as usize;
                    let said = {
                        let work = &mut self.expedition.floor4.chambers[0].work;
                        match (work.pred_size[stone], work.pred_align[stone]) {
                            (Some(size), Some(align)) => {
                                work.measured[stone] = true;
                                let (true_size, true_align) = content::bench_stone_facts(stone);
                                if (size, align) == (true_size, true_align) {
                                    (
                                        StatusKind::Good,
                                        format!(
                                            "The line falls: size {true_size}, \
                                             alignment {true_align} — the slate \
                                             is true."
                                        ),
                                    )
                                } else {
                                    (
                                        StatusKind::Info,
                                        format!(
                                            "The line falls: size {true_size}, \
                                             alignment {true_align} — the slate \
                                             said {size} and {align}. A \
                                             surprise: annotate it."
                                        ),
                                    )
                                }
                            }
                            _ => (
                                StatusKind::Refusal,
                                "The slate is blank for this stone: commit \
                                 a size and an alignment before the line \
                                 may drop."
                                    .to_string(),
                            ),
                        }
                    };
                    let (kind, text) = said;
                    self.say(kind, text);
                    self.changed();
                }
            }
            El::F4Annotate => {
                if self.screen == Screen::Floor4Chamber(0) {
                    let stone = self.f4_stone as usize;
                    let said = {
                        let work = &mut self.expedition.floor4.chambers[0].work;
                        if !work.measured[stone] {
                            None
                        } else {
                            work.annotate[stone] = Some(match work.annotate[stone] {
                                None => 0,
                                Some(2) => 0,
                                Some(choice) => choice + 1,
                            });
                            work.annotate[stone].map(|choice| content::BENCH_CAUSES[stone][choice])
                        }
                    };
                    match said {
                        Some(cause) => self.say(StatusKind::Info, cause),
                        None => self.say(
                            StatusKind::Refusal,
                            "There is nothing to annotate until the line \
                             has dropped on this stone.",
                        ),
                    }
                    self.changed();
                }
            }
            El::F4Seat(stone) => {
                if self.screen == Screen::Floor4Chamber(1) {
                    let said = {
                        let work = &mut self.expedition.floor4.chambers[1].work;
                        if work.wall_order.contains(&stone) {
                            (
                                StatusKind::Info,
                                "That stone already stands in the wall.".to_string(),
                            )
                        } else if work.wall_order.len() >= content::WALL_STONES.len() {
                            (
                                StatusKind::Info,
                                "The wall is full: five stones stand in it.".to_string(),
                            )
                        } else {
                            work.wall_order.push(stone);
                            let seated: Vec<(u32, u32)> = work
                                .wall_order
                                .iter()
                                .map(|seated| {
                                    let (_, size, align) = content::WALL_STONES[*seated as usize];
                                    (size, align)
                                })
                                .collect();
                            let (total, voids) = crate::puzzles::wall_layout(&seated);
                            (
                                StatusKind::Info,
                                format!(
                                    "Seated. The wall as it stands: span \
                                     {total}, voids {voids}."
                                ),
                            )
                        }
                    };
                    let (kind, text) = said;
                    self.say(kind, text);
                    self.changed();
                }
            }
            El::F4WallReset => {
                if self.screen == Screen::Floor4Chamber(1) {
                    self.expedition.floor4.chambers[1].work.wall_order.clear();
                    self.say(
                        StatusKind::Info,
                        "The wall is cleared: the five stones stand on \
                         the bench again.",
                    );
                    self.changed();
                }
            }

            El::F3Watch => {
                if let Screen::Floor3Chamber(index) = self.screen {
                    if let Some(progress) = self.expedition.floor3.chambers.get_mut(index) {
                        progress.work.watched = true;
                    }
                    self.say(
                        StatusKind::Info,
                        match index {
                            0 => {
                                "The charter of the Named Failures desk: every \
                                  failure leaves by a named door, with its \
                                  remedy written under the name."
                            }
                            1 => {
                                "The belt's charter: portion, join, gate — \
                                  in that order — and the desk runs the chain \
                                  itself."
                            }
                            2 => {
                                "The booth's charter: what a traveller causes \
                                  leaves by a named door; what only the house \
                                  can cause may stand — with its invariant \
                                  named."
                            }
                            3 => {
                                "The rail's charter: unaddressed, addressed, \
                                  bodied, sealed — and the press knows the \
                                  order in iron."
                            }
                            _ => {
                                "The wall's charter: answer every line \
                                  honestly, name the set-aside line's reason, \
                                  and stamp the oldest road."
                            }
                        },
                    );
                    self.changed();
                }
            }
            El::F3Pair(report) => {
                if self.screen == Screen::Floor3Chamber(0) {
                    let report = report as usize;
                    let next = match self.expedition.floor3.chambers[0]
                        .work
                        .pair_choices
                        .get(report)
                    {
                        Some(Some(4)) | None | Some(None) => Some(0),
                        Some(Some(choice)) => Some(choice + 1),
                    };
                    if let Some(slot) = self.expedition.floor3.chambers[0]
                        .work
                        .pair_choices
                        .get_mut(report)
                    {
                        *slot = next;
                    }
                    if let Some(pair) = next {
                        let (kind, remedy) = content::FAILURE_PAIRS[pair];
                        self.say(
                            StatusKind::Info,
                            if pair == 4 {
                                "The Gatewright's voice, mildly: 'That bin is \
                                 emptied into the river at night.'"
                                    .to_string()
                            } else {
                                format!("Filed under {kind} — {remedy}")
                            },
                        );
                    }
                    self.changed();
                }
            }
            El::F3Station(slot) => {
                if self.screen == Screen::Floor3Chamber(1) {
                    let slot = slot as usize;
                    let work = &mut self.expedition.floor3.chambers[1].work;
                    let choice = match slot {
                        0 => &mut work.portion_choice,
                        1 => &mut work.dedup_choice,
                        _ => &mut work.halt_choice,
                    };
                    *choice = Some(match *choice {
                        None => 0,
                        Some(2) => 0,
                        Some(choice) => choice + 1,
                    });
                    let picked = *choice;
                    let work = &self.expedition.floor3.chambers[1].work;
                    let (options, picked): (&[&str; 3], usize) = match slot {
                        0 => (&content::PORTION_OPTIONS, picked.unwrap_or(0)),
                        1 => (&content::DEDUP_OPTIONS, picked.unwrap_or(0)),
                        _ => (&content::HALT_OPTIONS, picked.unwrap_or(0)),
                    };
                    let mut line = options[picked].to_string();
                    if let (Some(portion), Some(dedup), Some(halt)) =
                        (work.portion_choice, work.dedup_choice, work.halt_choice)
                    {
                        let (out, _) = puzzles::conveyor_run(portion, dedup, halt);
                        line = format!("{line}. The belt would deliver: {}", out.join(" · "));
                    }
                    self.say(StatusKind::Info, line);
                    self.changed();
                }
            }

            El::F3Shout(case) => {
                if self.screen == Screen::Floor3Chamber(2) {
                    let case = case as usize;
                    let verdict = {
                        let work = &mut self.expedition.floor3.chambers[2].work;
                        match work.shout_choices.get_mut(case) {
                            Some(slot) => {
                                *slot = Some(match *slot {
                                    None => 0,
                                    Some(0) => 1,
                                    Some(_) => 0,
                                });
                                *slot
                            }
                            None => None,
                        }
                    };
                    if verdict.is_some() {
                        self.say(
                            StatusKind::Info,
                            match verdict {
                                Some(0) => {
                                    "A named refusal: the traveller is told \
                                            what was wrong, and may correct it."
                                }
                                _ => "The shout stands — if its invariant can be named.",
                            },
                        );
                    }
                    self.changed();
                }
            }
            El::F3Invariant(case) => {
                if self.screen == Screen::Floor3Chamber(2) {
                    let case = case as usize;
                    let picked = {
                        let work = &mut self.expedition.floor3.chambers[2].work;
                        match work.invariant_choices.get_mut(case) {
                            Some(slot) => {
                                *slot = Some(match *slot {
                                    None => 0,
                                    Some(3) => 0,
                                    Some(choice) => choice + 1,
                                });
                                *slot
                            }
                            None => None,
                        }
                    };
                    if let Some(choice) = picked {
                        self.say(StatusKind::Info, content::INVARIANT_CANDIDATES[choice]);
                    }
                    self.changed();
                }
            }
            El::F3Slip(slip, action) => {
                if self.screen == Screen::Floor3Chamber(3) {
                    match self
                        .expedition
                        .floor3_slip_act(slip as usize, action as usize)
                    {
                        Ok(text) => self.say(StatusKind::Info, text),
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
            }

            El::DoorFoe3 => {
                if self.expedition.floor3.foe.state == FoeState::Fallen {
                    self.say(
                        StatusKind::Info,
                        "The great door stands open and empty: the Release \
                         has left, and its lantern burns honest without it.",
                    );
                } else {
                    self.enter_screen(Screen::Floor3Foe);
                    self.say(StatusKind::Info, content::FOE3_INTRO);
                }
                self.bump();
            }
            El::DoorFoe6 => {
                if self.expedition.floor6.foe.state == FoeState::Fallen {
                    self.say(
                        StatusKind::Info,
                        "The curtain hangs still: the staff stands \
                         re-forged in its cradle, and the heart is \
                         locked once, and truly.",
                    );
                } else {
                    self.enter_screen(Screen::Floor6Foe);
                    self.say(StatusKind::Info, content::FOE6_INTRO);
                }
                self.bump();
            }

            El::DoorFoe7 => {
                if self.expedition.floor7.foe.state == FoeState::Fallen {
                    self.say(
                        StatusKind::Info,
                        "The first chair by the door is taken: the \
                         Seamstress sits in it, demonstrator still, and \
                         watches the apprentices' hands with something \
                         that is almost pride.",
                    );
                } else {
                    self.enter_screen(Screen::Floor7Foe);
                    self.say(StatusKind::Info, content::FOE7_INTRO);
                }
                self.bump();
            }

            El::DoorFoe5 => {
                if self.expedition.floor5.foe.state == FoeState::Fallen {
                    self.say(
                        StatusKind::Info,
                        "The gauze hangs empty: the beam stands \
                         unborrowed in its frame, and nothing moves \
                         behind the veil.",
                    );
                } else {
                    self.enter_screen(Screen::Floor5Foe);
                    self.say(StatusKind::Info, content::FOE5_INTRO);
                }
                self.bump();
            }
            El::DoorFoe4 => {
                if self.expedition.floor4.foe.state == FoeState::Fallen {
                    self.say(
                        StatusKind::Info,
                        "The master foundation stands re-laid and level: \
                         the galleries settle no more, and the line hangs \
                         quiet beside honest stones.",
                    );
                } else {
                    self.enter_screen(Screen::Floor4Foe);
                    self.say(StatusKind::Info, content::FOE4_INTRO);
                }
                self.bump();
            }
            El::F3Check(item) => {
                if self.screen == Screen::Floor3Chamber(4) {
                    let item = item as usize;
                    let work = &mut self.expedition.floor3.chambers[4].work;
                    if let Some(slot) = work.checklist_choices.get_mut(item) {
                        *slot = Some(match *slot {
                            None => 0,
                            Some(2) => 0,
                            Some(choice) => choice + 1,
                        });
                        if let Some(choice) = *slot {
                            self.say(StatusKind::Info, content::INSPECTION_VERDICTS[choice]);
                        }
                    }
                    self.changed();
                }
            }
            El::F3NaReason => {
                if self.screen == Screen::Floor3Chamber(4) {
                    let work = &mut self.expedition.floor3.chambers[4].work;
                    work.na_reason = Some(match work.na_reason {
                        None => 0,
                        Some(2) => 0,
                        Some(choice) => choice + 1,
                    });
                    if let Some(choice) = work.na_reason {
                        self.say(StatusKind::Info, content::NA_REASONS[choice]);
                    }
                    self.changed();
                }
            }
            El::F3Msrv => {
                if self.screen == Screen::Floor3Chamber(4) {
                    let work = &mut self.expedition.floor3.chambers[4].work;
                    work.msrv_choice = Some(match work.msrv_choice {
                        None => 0,
                        Some(2) => 0,
                        Some(choice) => choice + 1,
                    });
                    if let Some(choice) = work.msrv_choice {
                        self.say(StatusKind::Info, content::MSRV_CANDIDATES[choice]);
                    }
                    self.changed();
                }
            }
            El::F3Rite => {
                if self.screen == Screen::Floor3Chamber(4) {
                    match self.expedition.floor3_rite_act() {
                        Ok(text) => self.say(StatusKind::Good, text),
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                } else if self.screen == Screen::Floor3Foe {
                    match self.expedition.floor3_foe_rite_act() {
                        Ok(text) => self.say(StatusKind::Good, text),
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
            }
            El::F3SlateTake => {
                if self.screen == Screen::Floor3Foe {
                    self.expedition.floor3_foe_take_slate();
                    self.say(
                        StatusKind::Info,
                        "The slate is in hand: three passes claimed. Judge \
                         each by its paper and its hand.",
                    );
                    self.changed();
                }
            }
            El::F3SlateEntry(entry) => {
                if self.screen == Screen::Floor3Foe {
                    let entry = entry as usize;
                    let verdict = {
                        let foe = &mut self.expedition.floor3.foe;
                        foe.slate_choices.get_mut(entry).map(|slot| {
                            *slot = Some(match *slot {
                                None => 0,
                                Some(0) => 1,
                                Some(_) => 0,
                            });
                            *slot
                        })
                    };
                    if let Some(choice) = verdict {
                        self.say(
                            StatusKind::Info,
                            if choice == Some(0) {
                                "It ran."
                            } else {
                                "It never ran."
                            },
                        );
                    }
                    self.changed();
                }
            }
            El::F3Reconcile => {
                if self.screen == Screen::Floor3Foe {
                    match self.expedition.floor3_foe_reconcile() {
                        Ok(text) => self.say(StatusKind::Good, text),
                        Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                    }
                    self.changed();
                }
            }
            El::F3Stamp => {
                if self.screen == Screen::Floor3Foe {
                    let foe = &mut self.expedition.floor3.foe;
                    foe.stamp_choice = Some(match foe.stamp_choice {
                        None => 0,
                        Some(2) => 0,
                        Some(choice) => choice + 1,
                    });
                    if let Some(choice) = foe.stamp_choice {
                        self.say(StatusKind::Info, content::MSRV_CANDIDATES[choice]);
                    }
                    self.changed();
                }
            }
            El::F3Lantern(kind) => {
                if self.screen == Screen::Floor3Foe {
                    if self.gate_running {
                        self.say(StatusKind::Info, "The engines are already awake on a run.");
                    } else if self.editor_text().trim().is_empty() {
                        self.say(
                            StatusKind::Refusal,
                            "The editor is empty — there is no draft to light a lantern over.",
                        );
                    } else {
                        self.io = Some(IoRequest::RunLantern {
                            kind,
                            code: self.editor_text().to_string(),
                        });
                        self.gate_running = true;
                        self.say(
                            StatusKind::Info,
                            if kind == 0 {
                                "rustfmt wakes: the format lantern is lit by the doing."
                            } else {
                                "clippy wakes: the lint lantern is lit by the doing."
                            },
                        );
                    }
                    self.bump();
                }
            }

            El::F2Watch => {
                if let Screen::Floor2Chamber(index) = self.screen {
                    if let Some(progress) = self.expedition.floor2.chambers.get_mut(index) {
                        progress.work.watched = true;
                    }
                    self.say(
                        StatusKind::Info,
                        "Both beasts perform the Anvil Call, each in its own \
                         body. Their performances stand in the panel — study \
                         the endings.",
                    );
                    self.changed();
                }
            }
            El::F2Charter(choice) => {
                if let Screen::Floor2Chamber(index) = self.screen {
                    if let Some(progress) = self.expedition.floor2.chambers.get_mut(index) {
                        progress.work.charter_choice = Some(choice as usize);
                    }
                    self.floor2_unfile(index);
                    self.changed();
                }
            }
            El::F2RunChoice(choice) => {
                if let Screen::Floor2Chamber(index) = self.screen {
                    if let Some(progress) = self.expedition.floor2.chambers.get_mut(index) {
                        progress.work.run_choice = Some(choice as usize);
                    }
                    self.floor2_unfile(index);
                    self.changed();
                }
            }
            El::F2BoundToggle(service, sigil) => {
                if let Screen::Floor2Chamber(index) = self.screen {
                    if let Some(progress) = self.expedition.floor2.chambers.get_mut(index) {
                        let work = &mut progress.work;
                        if work.bound_masks.len() < content::STABLE_SERVICES.len() {
                            work.bound_masks
                                .resize(content::STABLE_SERVICES.len(), content::POSTED_BOUND);
                        }
                        if let Some(mask) = work.bound_masks.get_mut(service as usize) {
                            *mask ^= 1 << sigil;
                        }
                    }
                    self.floor2_unfile(index);
                    self.changed();
                }
            }
            El::F2RunDeliveries => {
                if let Screen::Floor2Chamber(index) = self.screen {
                    if let Some(progress) = self.expedition.floor2.chambers.get_mut(index) {
                        progress.work.ran_deliveries = true;
                    }
                    self.say(
                        StatusKind::Info,
                        "Both kennels run their errands. Their records stand \
                         in the panel — read how each errand actually ran \
                         from each house.",
                    );
                    self.changed();
                }
            }
            El::F2Errand(choice) => {
                if let Screen::Floor2Chamber(index) = self.screen {
                    if let Some(progress) = self.expedition.floor2.chambers.get_mut(index) {
                        progress.work.errand_choice = Some(choice as usize);
                    }
                    self.floor2_unfile(index);
                    self.changed();
                }
            }
            El::F2Kennel(choice) => {
                if let Screen::Floor2Chamber(index) = self.screen {
                    if let Some(progress) = self.expedition.floor2.chambers.get_mut(index) {
                        progress.work.kennel_choice = Some(choice as usize);
                    }
                    self.floor2_unfile(index);
                    self.changed();
                }
            }
            El::F2DriveRound => {
                if let Screen::Floor2Chamber(index) = self.screen {
                    if let Some(progress) = self.expedition.floor2.chambers.get_mut(index) {
                        progress.work.drove_round = true;
                    }
                    self.say(
                        StatusKind::Info,
                        "The Dawn Round is driven through the Wide Door: \
                         three beasts answer in their own bodies and pass; \
                         three the door refuses. Their placards stand in \
                         the panel — name each bar.",
                    );
                    self.changed();
                }
            }
            El::F2BarLabel(slot, label) => {
                if let Screen::Floor2Chamber(index) = self.screen {
                    if let Some(progress) = self.expedition.floor2.chambers.get_mut(index) {
                        let work = &mut progress.work;
                        let barred = content::REGISTRY_BEASTS
                            .iter()
                            .filter(|entry| !entry.passes)
                            .count();
                        if work.bar_choices.len() < barred {
                            work.bar_choices.resize(barred, None);
                        }
                        if let Some(choice) = work.bar_choices.get_mut(slot as usize) {
                            *choice = Some(label as usize);
                        }
                    }
                    self.floor2_unfile(index);
                    self.changed();
                }
            }
            El::F2Route(route) => {
                if let Screen::Floor2Chamber(index) = self.screen {
                    if let Some(progress) = self.expedition.floor2.chambers.get_mut(index) {
                        progress.work.route_choice = Some(route as usize);
                    }
                    self.floor2_unfile(index);
                    self.changed();
                }
            }
            El::F2Reading(reading) => {
                if let Screen::Floor2Chamber(index) = self.screen {
                    if let Some(progress) = self.expedition.floor2.chambers.get_mut(index) {
                        progress.work.collision_choice = Some(reading as usize);
                    }
                    self.floor2_unfile(index);
                    self.changed();
                }
            }
            El::F2PanelTab(view) => {
                self.f2c5_view = view;
                self.bump();
            }
            El::F2HeraldAct(letter) => match self.expedition.floor2_herald_act(letter as usize) {
                Ok(text) => {
                    self.say(StatusKind::Info, text);
                    self.changed();
                }
                Err(refusal) => {
                    self.say(StatusKind::Refusal, refusal.message());
                }
            },

            El::F2FoeExhibit(row) => self.exhibit_foe2_row(row as usize),
            El::F2FoeName(row) => self.name_foe2_disagreement(row as usize),
            El::F2FoeCalibrate => self.calibrate_foe2(),
            El::CampStone => {
                self.overlay = Overlay::Reading(ReadingKind::FloorIntro);
                self.bump();
            }
            El::Desk => {
                self.overlay = Overlay::Reading(ReadingKind::Demonstration);
                self.bump();
            }
            El::Stone => {
                self.overlay = Overlay::Reading(ReadingKind::Inscription);
                self.bump();
            }
            El::Chip(verb) => {
                // A verb chosen from the pop-up menu fires as
                // the menu closes: the verb's own guard would
                // refuse it while any overlay stands.
                if self.overlay == Overlay::Menu {
                    self.overlay = Overlay::None;
                }
                self.do_verb(verb);
            }
            El::Seal => self.press_seal(),
            El::SealConfirm => self.confirm_seal(),
            El::SealCancel => {
                self.disarm();
                self.say(StatusKind::Info, "The seal is stood down.");
            }
            El::HolderToggle(item, porter) => {
                let work = &mut self.expedition.chambers[0].work;
                if let Some(mask) = work.assignments.get_mut(item as usize) {
                    *mask ^= 1 << porter;
                }
                if work.packing_ok {
                    work.packing_ok = false;
                    self.unfile(0);
                }
                self.changed();
            }
            El::PanelTab(view) => {
                self.c1_view = view;
                self.bump();
            }
            El::TollChoice(choice) => {
                self.expedition.chambers[0].work.toll_choice = Some(choice as usize);
                if self.expedition.chambers[0].work.toll_ok {
                    self.expedition.chambers[0].work.toll_ok = false;
                    self.unfile(0);
                }
                let count = content::TOLL_CANDIDATES[choice as usize];
                self.say(
                    StatusKind::Info,
                    format!("The toll is chalked at {count} crates — file the plan to prove it."),
                );
                self.changed();
            }
            El::PickToggle(person) => {
                let work = &mut self.expedition.chambers[1].work;
                if let Some(pick) = work.picks.get_mut(person as usize) {
                    *pick = 1 - (*pick).min(1);
                }
                self.unfile(1);
                self.changed();
            }
            El::LeaseStep(lease, field, dir) => {
                let work = &mut self.expedition.chambers[2].work;
                if let Some(pair) = work.leases.get_mut(lease as usize) {
                    let slot = if field == 0 {
                        &mut pair[0]
                    } else {
                        &mut pair[1]
                    };
                    *slot = (*slot + i32::from(dir) * content::LEASE_STEP).clamp(0, 36);
                }
                self.unfile(2);
                self.changed();
            }
            El::RunDelivery => {
                match self.expedition.run_delivery(3) {
                    Ok(()) => {
                        self.selected_record = None;
                        self.unfile(3);
                        self.say(
                            StatusKind::Info,
                            "The delivery crosses both rooms. Two records come back — \
                             exhibit each where it belongs.",
                        );
                    }
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }
            El::CommitToggle => {
                let work = &mut self.expedition.chambers[3].work;
                work.commit_second = !work.commit_second;
                work.ran = false;
                work.records.clear();
                work.slot_kept = None;
                work.slot_restored = None;
                self.selected_record = None;
                self.unfile(3);
                self.say(
                    StatusKind::Info,
                    if self.expedition.chambers[3].work.commit_second {
                        "The second room will be committed in the book too. Run the \
                         delivery to see what that changes."
                    } else {
                        "The second room stays uncommitted. Run the delivery."
                    },
                );
                self.changed();
            }
            El::RecordCard(record) => {
                self.selected_record = Some(record as usize);
                self.bump();
            }
            El::ProofSlot(slot) => {
                let Some(record) = self.selected_record else {
                    self.say(
                        StatusKind::Info,
                        "Choose a record card first, then its slot.",
                    );
                    return;
                };
                match self.expedition.exhibit_record(3, record, slot as usize) {
                    Ok(text) => {
                        self.selected_record = None;
                        self.say(StatusKind::Good, text);
                    }
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }
            El::JudgeToggle(placard) => {
                let placard = placard as usize;
                let work = &mut self.expedition.chambers[4].work;
                if let Some(slot) = work.judgements.get_mut(placard) {
                    *slot = match *slot {
                        None => Some(true),
                        Some(true) => Some(false),
                        Some(false) => None,
                    };
                }
                work.wrong_marks.retain(|mark| *mark != placard);
                self.unfile(4);
                self.changed();
            }
            El::PagePrev => {
                self.c5_page = self.c5_page.saturating_sub(1);
                self.bump();
            }
            El::PageNext => {
                self.c5_page = (self.c5_page + 1).min(2);
                self.bump();
            }
            El::VerifyRow(row) => self.verify_foe_row(row as usize),
            El::CensusCard(row) => self.exhibit_foe_row(row as usize),
            El::ResetChamber => match self.screen {
                Screen::Chamber(index) => {
                    self.expedition.reset_chamber(index);
                    self.say(
                        StatusKind::Info,
                        "The proof is reset: the chamber stands as it was first \
                         entered. Hint rungs already climbed stay on the record.",
                    );
                    self.changed();
                }
                Screen::Floor2Chamber(index) => {
                    self.expedition.floor2_reset_chamber(index);
                    self.say(
                        StatusKind::Info,
                        "The proof is reset: the chamber stands as it was first \
                         entered. Hint rungs already climbed stay on the record.",
                    );
                    self.changed();
                }
                Screen::Foe => {
                    self.expedition.foe_reset_proof();
                    self.say(
                        StatusKind::Info,
                        "The census proof is reset: verifications and the exhibit \
                         are given back. The gate's verdict and your draft stand.",
                    );
                    self.changed();
                }
                Screen::Floor2Foe => {
                    self.expedition.floor2_foe_reset_proof();
                    self.say(
                        StatusKind::Info,
                        "The audit proof is reset: exhibits, the naming, and the \
                         calibration are given back. The gate's verdict and your \
                         Desk draft stand.",
                    );
                    self.changed();
                }
                Screen::Floor3Chamber(index) => {
                    self.expedition.floor3_reset_chamber(index);
                    self.say(
                        StatusKind::Info,
                        "The proof is reset: the chamber stands as it was first \
                         entered. Hint rungs already climbed stay on the record.",
                    );
                    self.changed();
                }

                Screen::Floor7Chamber(index) => {
                    self.expedition.floor7_reset_chamber(index);
                    self.say(
                        StatusKind::Info,
                        "The chamber is reset: threads home, slate wiped, \
                         the work begun again.",
                    );
                    self.changed();
                }
                Screen::Floor9Chamber(index) => {
                    // The FOE depends on all five repairs; retain only its hint history.
                    self.expedition.floor9.foe = Default::default();
                    // Later proofs depend on this repair; keep the ordered save valid.
                    for p in self.expedition.floor9.chambers.iter_mut().skip(index) {
                        p.work = Default::default();
                        p.state = ChamberState::Unworked;
                        p.facet = false;
                    }
                    self.say(
                        StatusKind::Info,
                        "This chamber and its dependent proofs are reset. Hint records stay.",
                    );
                    self.changed();
                }
                Screen::Floor11Chamber(index) => {
                    self.expedition.floor11_reset_chamber(index);
                    self.armed = None;
                    self.say(
                        StatusKind::Info,
                        "This chamber and its dependent proofs are reset. Hint records stay.",
                    );
                    self.changed();
                }
                Screen::Floor12Chamber(index) => {
                    self.expedition.floor12_reset_chamber(index);
                    self.armed = None;
                    self.say(
                        StatusKind::Info,
                        "This chamber and its dependent proofs are reset. Hint records stay.",
                    );
                    self.changed();
                }
                Screen::Floor10Chamber(index) => {
                    // The FOE depends on all five repairs; retain only its hint history.
                    self.expedition.floor10.foe = Default::default();
                    // Later proofs depend on this repair; keep the ordered save valid.
                    for p in self.expedition.floor10.chambers.iter_mut().skip(index) {
                        p.work = Default::default();
                        p.state = ChamberState::Unworked;
                        p.facet = false;
                    }
                    self.say(
                        StatusKind::Info,
                        "This chamber and its dependent proofs are reset. Hint records stay.",
                    );
                    self.changed();
                }
                Screen::Floor8Chamber(index) => {
                    self.expedition.floor8_reset_chamber(index);
                    self.say(
                        StatusKind::Info,
                        "The chamber is reset: threads home, slate wiped, \
                         the work begun again.",
                    );
                    self.changed();
                }
                Screen::Floor6Chamber(index) => {
                    self.expedition.floor6_reset_chamber(index);
                    self.say(
                        StatusKind::Info,
                        "The chamber is reset: flags home, slate wiped, \
                         the work begun again.",
                    );
                    self.changed();
                }
                Screen::Floor5Chamber(index) => {
                    self.expedition.floor5_reset_chamber(index);
                    self.say(
                        StatusKind::Info,
                        "The workshop is reset: tools racked, cards squared, \
                         the work begun again.",
                    );
                    self.changed();
                }
                Screen::Floor4Chamber(index) => {
                    self.expedition.floor4_reset_chamber(index);
                    self.say(
                        StatusKind::Info,
                        "The proof is reset: the chamber stands as it was first \
                         entered. Hint rungs already climbed stay on the record.",
                    );
                    self.changed();
                }

                _ => {}
            },
            El::EditorOpen => {
                self.overlay = Overlay::Editor;
                self.editor_cursor = self.editor_cursor.min(self.editor_text().len());
                self.say(
                    StatusKind::Info,
                    if self.screen == Screen::Floor2Foe {
                        "The Admission Desk, in your own hand. Run the gate when \
                         the bound is re-posted; the draft is kept whatever the \
                         verdict."
                    } else {
                        "The Interner's Hoard, in your own hand. Run the gate when \
                         it is written; the draft is kept whatever the verdict."
                    },
                );
            }
            El::EditorArea => {
                self.focus = Some(El::EditorArea);
                self.bump();
            }
            El::BattleTarget(index) => {
                self.fight_monster = index as usize;
                self.fight_write_strike = true;
                self.bump();
            }
            El::BattleAlly(index) => {
                self.fight_ally = index as usize;
                self.fight_write_strike = false;
                self.bump();
            }
            El::BattleWithdraw => {
                let (floor, chamber) = self.battle_floor_chamber();
                self.expedition.battle_withdraw(floor, chamber);
                self.enter_screen(Screen::Hub);
                self.say(
                    StatusKind::Info,
                    "You withdraw. The monsters settle; the room is held again.",
                );
                self.changed();
            }
            El::BattleAction(actor, kind) => {
                let (floor, chamber) = self.battle_floor_chamber();
                let actor = actor as usize;
                if !self.expedition.battle_standing(floor, chamber) {
                    self.say(StatusKind::Refusal, "No fight stands in this room.");
                } else if kind == 3 {
                    // Hold resolves at once.
                    if self.expedition.battle_may_act(floor, chamber, actor) {
                        let flow = self.expedition.battle_hold(floor, chamber, actor);
                        self.after_battle_flow(flow);
                    } else {
                        self.say(
                            StatusKind::Refusal,
                            "That character cannot act again this round.",
                        );
                    }
                } else if kind > 3 {
                    self.bump();
                } else if !self.expedition.battle_may_act(floor, chamber, actor) {
                    self.say(
                        StatusKind::Refusal,
                        "That character cannot act again this round.",
                    );
                } else if kind == 2
                    && self
                        .expedition
                        .battle_state(floor, chamber)
                        .is_some_and(|encounter| encounter.write_ins[actor])
                {
                    self.say(
                        StatusKind::Refusal,
                        "The write-in is spent — once per character, per fight.",
                    );
                } else {
                    self.fight_edit = Some((actor as u8, kind));
                    self.overlay = Overlay::Editor;
                    self.editor_cursor = self.editor_text().len();
                    self.editor_anchor = None;
                    self.editor_scroll = 0;
                    let brief = if kind == 2 {
                        content::WRITE_IN_BRIEF.to_string()
                    } else {
                        match content::chamber_actions(floor, chamber) {
                            Some(actions) => actions[actor * 2 + kind as usize].brief.to_string(),
                            None => String::new(),
                        }
                    };
                    self.say(StatusKind::Info, brief);
                }
                self.changed();
            }
            El::FileSnippet => self.file_snippet(),
            El::RunGate => {
                if self.fight_edit.is_some() {
                    // The keyboard's gate key files the
                    // pending snippet, as the button does.
                    self.file_snippet();
                    return;
                }
                if self.gate_running {
                    self.say(StatusKind::Info, "The gate is already running.");
                } else if self.editor_text().trim().is_empty() {
                    self.say(
                        StatusKind::Refusal,
                        "The editor is empty — there is nothing to judge.",
                    );
                } else {
                    self.gate_floor2 = self.screen == Screen::Floor2Foe;
                    self.gate_floor3 = self.screen == Screen::Floor3Foe;
                    self.io = Some(IoRequest::RunGate {
                        code: self.editor_text().to_string(),
                        floor2: self.gate_floor2,
                        floor3: self.gate_floor3,
                    });
                    self.gate_running = true;
                    // The combat layer (D-1535): filing Floor 1's
                    // gate pays the filing cost and freezes the
                    // fight's clock until the verdict. A no-op in
                    // Judged mode, inside the seam.
                    if self.screen == Screen::Foe {
                        self.expedition.combat_gate_filed(1);
                    }
                    self.say(
                        StatusKind::Info,
                        "The vault's engines wake: cargo test, then the clippy \
                         lanterns. This takes a little while.",
                    );
                }
            }
            El::ResetProof => {
                if let Some((actor, slot)) = self.fight_edit {
                    let (floor, chamber) = self.battle_floor_chamber();
                    self.expedition.battle_reset_draft(
                        floor,
                        chamber,
                        actor as usize,
                        slot as usize,
                    );
                    self.editor_cursor = 0;
                    self.editor_anchor = None;
                    self.editor_scroll = 0;
                    self.say(
                        StatusKind::Info,
                        "The snippet is reset: the scaffold stands in the                          editor again.",
                    );
                    self.changed();
                    return;
                }
                if self.screen == Screen::Floor2Foe {
                    *self.expedition.floor2_foe_draft_mut() = content::GATE2_SCAFFOLD.to_string();
                } else if self.screen == Screen::Floor3Foe {
                    *self.expedition.floor3_foe_draft_mut() = content::GATE3_SCAFFOLD.to_string();
                    self.expedition.floor3_foe_douse_lanterns();
                } else {
                    self.expedition.editor_code = content::GATE_SCAFFOLD.to_string();
                }
                self.editor_cursor = 0;
                self.editor_anchor = None;
                self.editor_scroll = 0;
                self.say(
                    StatusKind::Info,
                    "The proof is reset: the scaffold stands in the editor again.",
                );
                self.changed();
            }
            El::GateRecordBtn => {
                self.overlay = Overlay::GateRecord;
                self.bump();
            }
            El::HintDeeper => {
                if self.screen == Screen::Floor9Foe {
                    self.expedition.floor9.foe_hints_used =
                        (self.expedition.floor9.foe_hints_used + 1).min(4);
                    self.hint_showing = self.expedition.floor9.foe_hints_used;
                    self.changed();
                    return;
                }
                if self.screen == Screen::Floor11Foe {
                    self.expedition.floor11.foe_hints_used =
                        (self.expedition.floor11.foe_hints_used + 1).min(4);
                    self.hint_showing = self.expedition.floor11.foe_hints_used;
                    self.changed();
                    return;
                }
                if self.screen == Screen::Floor12Foe {
                    self.expedition.floor12.foe_hints_used =
                        (self.expedition.floor12.foe_hints_used + 1).min(4);
                    self.hint_showing = self.expedition.floor12.foe_hints_used;
                    self.changed();
                    return;
                }
                if self.screen == Screen::Floor10Foe {
                    self.expedition.floor10.foe_hints_used =
                        (self.expedition.floor10.foe_hints_used + 1).min(4);
                    self.hint_showing = self.expedition.floor10.foe_hints_used;
                    self.changed();
                    return;
                }
                if let Screen::Floor9Chamber(index) = self.screen {
                    let hints = &mut self.expedition.floor9.chambers[index].hints_used;
                    *hints = hints.saturating_add(1).min(4);
                    self.hint_showing = *hints;
                    self.changed();
                    return;
                }
                if let Screen::Floor11Chamber(index) = self.screen {
                    let hints = &mut self.expedition.floor11.chambers[index].hints_used;
                    *hints = hints.saturating_add(1).min(4);
                    self.hint_showing = *hints;
                    if self.hint_showing == 4 {
                        self.expedition.floor11.chambers[index].facet = false;
                    }
                    self.changed();
                    return;
                }
                if let Screen::Floor12Chamber(index) = self.screen {
                    let hints = &mut self.expedition.floor12.chambers[index].hints_used;
                    *hints = hints.saturating_add(1).min(4);
                    self.hint_showing = *hints;
                    if self.hint_showing == 4 {
                        self.expedition.floor12.chambers[index].facet = false;
                    }
                    self.changed();
                    return;
                }
                if let Screen::Floor10Chamber(index) = self.screen {
                    let hints = &mut self.expedition.floor10.chambers[index].hints_used;
                    *hints = hints.saturating_add(1).min(4);
                    self.hint_showing = *hints;
                    self.changed();
                    return;
                }
                if self.screen == Screen::Floor8Foe {
                    self.expedition.floor8.foe_hints_used =
                        (self.expedition.floor8.foe_hints_used + 1).min(4);
                    self.hint_showing = self.expedition.floor8.foe_hints_used;
                    self.changed();
                    return;
                }
                if let Screen::Floor8Chamber(index) = self.screen {
                    self.expedition.floor8_view_hint(index);
                    self.hint_showing = self.expedition.floor8_hints_used(index);
                    self.changed();
                } else if let Screen::Floor2Chamber(index) = self.screen {
                    self.expedition.floor2_view_hint(index);
                    self.hint_showing = self.expedition.floor2_hints_used(index);
                    self.changed();
                } else if self.screen == Screen::Floor2Foe {
                    self.expedition.floor2_foe_view_hint();
                    self.hint_showing = self.expedition.floor2_foe_hints_used();
                    self.changed();
                } else if let Some(challenge) = self.current_challenge() {
                    self.expedition.view_hint(challenge);
                    self.hint_showing = self.expedition.hints_used(challenge);
                    self.changed();
                }
            }
            El::ReadingScale => {
                self.expedition.settings.text_scale = self.expedition.settings.text_scale.next();
                self.changed();
            }
            El::OverlayClose => self.close_overlay(),
            El::Export => {
                self.io = Some(IoRequest::WriteSave { announce: true });
            }
            El::Import => {
                self.io = Some(IoRequest::ReadSave);
            }
            El::Resume => {
                self.overlay = Overlay::None;
                self.bump();
            }
        }
    }

    /// A settings row/strip activation: 0 scale, 1 contrast,
    /// 2 motion, 3 combat mode (D-1535; the pause strip grows
    /// its fourth row in Rung 2's presentation pass).
    fn apply_setting(&mut self, index: usize) {
        match index {
            0 => {
                self.expedition.settings.text_scale = self.expedition.settings.text_scale.next();
            }
            1 => {
                self.expedition.settings.high_contrast = !self.expedition.settings.high_contrast;
            }
            2 => {
                self.expedition.settings.reduced_motion = !self.expedition.settings.reduced_motion;
            }
            3 => {
                self.expedition.settings.combat_mode = self.expedition.settings.combat_mode.next();
            }
            _ => return,
        }
        self.changed();
    }

    /// Return a diagnosed chamber to UNWORKED when its filed proof
    /// is edited — the filing no longer describes the work.
    fn unfile(&mut self, chamber: usize) {
        if self.expedition.chambers[chamber].state == ChamberState::Diagnosed {
            self.expedition.chambers[chamber].state = ChamberState::Unworked;
        }
    }

    /// The Floor 2 form of `unfile`.
    fn floor2_unfile(&mut self, chamber: usize) {
        if let Some(progress) = self.expedition.floor2.chambers.get_mut(chamber)
            && progress.state == ChamberState::Diagnosed
        {
            progress.state = ChamberState::Unworked;
        }
    }

    /// Press the seal: arm the current screen's strike.
    fn press_seal(&mut self) {
        match self.screen {
            Screen::Floor2Chamber(index) => match self.expedition.floor2.chambers[index].state {
                ChamberState::Diagnosed => {
                    self.armed = Some(ArmedFor::Floor2Chamber(index));
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm to strike the repair home, or \
                         stand down.",
                    );
                }
                ChamberState::Repaired => {
                    self.say(StatusKind::Info, "This chamber already stands repaired.");
                }
                ChamberState::Unworked => {
                    self.say(
                        StatusKind::Refusal,
                        "The seal sleeps until the proof is complete.",
                    );
                }
            },
            Screen::Floor4Chamber(index) => match self.expedition.floor4.chambers[index].state {
                ChamberState::Diagnosed => {
                    self.armed = Some(ArmedFor::Floor4Chamber(index));
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm to strike the repair home, or \
                         stand down.",
                    );
                }
                ChamberState::Repaired => {
                    self.say(StatusKind::Info, "This chamber already stands repaired.");
                }
                ChamberState::Unworked => {
                    self.say(
                        StatusKind::Refusal,
                        "The seal sleeps until the proof is complete.",
                    );
                }
            },

            Screen::Floor5Chamber(index) => match self.expedition.floor5.chambers[index].state {
                ChamberState::Diagnosed => {
                    self.armed = Some(ArmedFor::Floor5Chamber(index));
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm to strike the repair home, or \
                         stand down.",
                    );
                }
                ChamberState::Repaired => {
                    self.say(StatusKind::Info, "This chamber already stands repaired.");
                }
                ChamberState::Unworked => {
                    self.say(
                        StatusKind::Refusal,
                        "The seal sleeps until the proof is complete.",
                    );
                }
            },

            Screen::Floor6Chamber(index) => match self.expedition.floor6.chambers[index].state {
                ChamberState::Diagnosed => {
                    self.armed = Some(ArmedFor::Floor6Chamber(index));
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm to strike the repair home, or \
                         stand down.",
                    );
                }
                ChamberState::Repaired => {
                    self.say(StatusKind::Info, "This chamber already stands repaired.");
                }
                ChamberState::Unworked => {
                    self.say(
                        StatusKind::Refusal,
                        "The seal sleeps until the proof is complete.",
                    );
                }
            },

            Screen::Floor7Chamber(index) => match self.expedition.floor7.chambers[index].state {
                ChamberState::Diagnosed => {
                    self.armed = Some(ArmedFor::Floor7Chamber(index));
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm to strike the repair home, or \
                         stand down.",
                    );
                }
                ChamberState::Repaired => {
                    self.say(StatusKind::Info, "This chamber already stands repaired.");
                }
                ChamberState::Unworked => {
                    self.say(
                        StatusKind::Refusal,
                        "The seal sleeps until the proof is complete.",
                    );
                }
            },
            Screen::Floor9Foe => match self.expedition.floor9_foe_arm_strike() {
                Ok(()) => {
                    self.armed = Some(ArmedFor::Foe9);
                    self.say(
                        StatusKind::Info,
                        "Stamped repair proven. Confirm the strike or stand down.",
                    );
                }
                Err(e) => self.say(StatusKind::Refusal, e.0),
            },
            Screen::Floor11Foe => match self.expedition.floor11_foe_arm_strike() {
                Ok(()) => {
                    self.armed = Some(ArmedFor::Foe11);
                    self.say(
                        StatusKind::Info,
                        "Exhaustive table proven. Confirm the strike or stand down.",
                    );
                }
                Err(e) => self.say(StatusKind::Refusal, e.0),
            },
            Screen::Floor12Foe => match self.expedition.floor12_foe_arm_strike() {
                Ok(()) => {
                    self.armed = Some(ArmedFor::Foe12);
                    self.say(
                        StatusKind::Info,
                        "Single construction proven. Confirm the strike or stand down.",
                    );
                }
                Err(e) => self.say(StatusKind::Refusal, e.0),
            },
            Screen::Floor10Foe => match self.expedition.floor10_foe_arm_strike() {
                Ok(()) => {
                    self.armed = Some(ArmedFor::Foe10);
                    self.say(
                        StatusKind::Info,
                        "Declared-kind repair proven. Confirm the strike or stand down.",
                    );
                }
                Err(e) => self.say(StatusKind::Refusal, e.0),
            },
            Screen::Floor9Chamber(index) => {
                if self.expedition.floor9.chambers[index].state == ChamberState::Diagnosed
                    && self.expedition.floor9_diagnosed(index)
                {
                    self.armed = Some(ArmedFor::Floor9Chamber(index));
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm the repair or stand down.",
                    );
                } else {
                    self.say(
                        StatusKind::Refusal,
                        "The seal sleeps until the proof is complete.",
                    );
                }
            }
            Screen::Floor11Chamber(index) => {
                if self.expedition.floor11.chambers[index].state == ChamberState::Diagnosed
                    && self.expedition.floor11_diagnosed(index)
                {
                    self.armed = Some(ArmedFor::Floor11Chamber(index));
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm the repair or stand down.",
                    );
                } else {
                    self.say(
                        StatusKind::Refusal,
                        "The seal sleeps until the proof is complete.",
                    );
                }
            }
            Screen::Floor12Chamber(index) => {
                if self.expedition.floor12.chambers[index].state == ChamberState::Diagnosed
                    && self.expedition.floor12_diagnosed(index)
                {
                    self.armed = Some(ArmedFor::Floor12Chamber(index));
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm the repair or stand down.",
                    );
                } else {
                    self.say(
                        StatusKind::Refusal,
                        "The seal sleeps until the proof is complete.",
                    );
                }
            }
            Screen::Floor10Chamber(index) => {
                if self.expedition.floor10.chambers[index].state == ChamberState::Diagnosed
                    && self.expedition.floor10_diagnosed(index)
                {
                    self.armed = Some(ArmedFor::Floor10Chamber(index));
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm the repair or stand down.",
                    );
                } else {
                    self.say(
                        StatusKind::Refusal,
                        "The seal sleeps until the proof is complete.",
                    );
                }
            }
            Screen::Floor8Chamber(index) => match self.expedition.floor8.chambers[index].state {
                ChamberState::Diagnosed => {
                    self.armed = Some(ArmedFor::Floor8Chamber(index));
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm to strike the repair home, or \
                         stand down.",
                    );
                }
                ChamberState::Repaired => {
                    self.say(StatusKind::Info, "This chamber already stands repaired.");
                }
                ChamberState::Unworked => {
                    self.say(
                        StatusKind::Refusal,
                        "The seal sleeps until the proof is complete.",
                    );
                }
            },

            Screen::Floor3Chamber(index) => match self.expedition.floor3.chambers[index].state {
                ChamberState::Diagnosed => {
                    self.armed = Some(ArmedFor::Floor3Chamber(index));
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm to strike the repair home, or \
                         stand down.",
                    );
                }
                ChamberState::Repaired => {
                    self.say(StatusKind::Info, "This chamber already stands repaired.");
                }
                ChamberState::Unworked => {
                    self.say(
                        StatusKind::Refusal,
                        "The seal sleeps until the proof is complete.",
                    );
                }
            },

            Screen::Chamber(index) => match self.expedition.chambers[index].state {
                ChamberState::Diagnosed => {
                    self.armed = Some(ArmedFor::Chamber(index));
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm to strike the repair home, or \
                         stand down.",
                    );
                }
                ChamberState::Repaired => {
                    self.say(StatusKind::Info, "This chamber already stands repaired.");
                }
                ChamberState::Unworked => {
                    self.say(
                        StatusKind::Refusal,
                        "The seal sleeps until the proof is complete.",
                    );
                }
            },
            Screen::Foe => match self.expedition.foe_arm_strike() {
                Ok(()) => {
                    self.armed = Some(ArmedFor::Foe);
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm to strike the second claim \
                         and re-route it — or stand down.",
                    );
                }
                Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
            },

            Screen::Floor6Foe => match self.expedition.floor6_foe_arm_strike() {
                Ok(()) => {
                    self.armed = Some(ArmedFor::Foe6);
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm to re-forge the \
                         staff and lock the Heart once, and truly — \
                         or stand down.",
                    );
                }
                Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
            },

            Screen::Floor8Foe => match self.expedition.floor8_foe_arm_strike() {
                Ok(()) => {
                    self.armed = Some(ArmedFor::Foe8);
                    self.say(
                        StatusKind::Info,
                        "Typed signal repair proven. Confirm the strike or stand down.",
                    );
                }
                Err(e) => self.say(StatusKind::Refusal, e.0),
            },
            Screen::Floor7Foe => match self.expedition.floor7_foe_arm_strike() {
                Ok(()) => {
                    self.armed = Some(ArmedFor::Foe7);
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm to seat the \
                         Seamstress — the demonstration complete, the \
                         cycle forbidden by her own posted order — or \
                         stand down.",
                    );
                }
                Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
            },

            Screen::Floor5Foe => match self.expedition.floor5_foe_arm_strike() {
                Ok(()) => {
                    self.armed = Some(ArmedFor::Foe5);
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm to draw the veil \
                         aside and strike the Thing from the beam's \
                         frame — or stand down.",
                    );
                }
                Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
            },
            Screen::Floor4Foe => match self.expedition.floor4_foe_arm_strike() {
                Ok(()) => {
                    self.armed = Some(ArmedFor::Foe4);
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm to re-lay the master \
                         foundation from the measured stones — or stand down.",
                    );
                }
                Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
            },
            Screen::Floor3Foe => match self.expedition.floor3_foe_arm_strike() {
                Ok(()) => {
                    self.armed = Some(ArmedFor::Foe3);
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm to strike the Release's \
                         lantern wire, or stand down.",
                    );
                }
                Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
            },

            Screen::Floor2Foe => match self.expedition.floor2_foe_arm_strike() {
                Ok(()) => {
                    self.armed = Some(ArmedFor::Foe2);
                    self.say(
                        StatusKind::Info,
                        "The seal is pressed. Confirm to re-post the bound and \
                         reassign the hound — or stand down.",
                    );
                }
                Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
            },
            _ => {}
        }
    }

    /// Confirm an armed strike.
    fn confirm_seal(&mut self) {
        match self.armed {
            Some(ArmedFor::Floor2Chamber(index)) => {
                self.armed = None;
                match self.expedition.floor2_repair_chamber(index) {
                    Ok(text) => {
                        self.expedition.log_push(format!(
                            "{} repaired.",
                            content::MENAGERIE_CHAMBERS[index].name
                        ));
                        self.say(StatusKind::Good, text);
                    }
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }
            Some(ArmedFor::Floor4Chamber(index)) => {
                self.armed = None;
                match self.expedition.floor4_repair_chamber(index) {
                    Ok(text) => {
                        self.expedition.log_push(format!(
                            "{} repaired.",
                            content::FOUNDATION_CHAMBERS[index].name
                        ));
                        self.say(StatusKind::Good, text);
                    }
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }

            Some(ArmedFor::Floor5Chamber(index)) => {
                self.armed = None;
                match self.expedition.floor5_repair_chamber(index) {
                    Ok(text) => {
                        self.expedition
                            .log_push(format!("{} repaired.", content::VEIL_CHAMBERS[index].name));
                        self.say(StatusKind::Good, text);
                    }
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }

            Some(ArmedFor::Floor6Chamber(index)) => {
                self.armed = None;
                match self.expedition.floor6_repair_chamber(index) {
                    Ok(text) => {
                        self.expedition
                            .log_push(format!("{} repaired.", content::LOCK_CHAMBERS[index].name));
                        self.say(StatusKind::Good, text);
                    }
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }

            Some(ArmedFor::Floor7Chamber(index)) => {
                self.armed = None;
                match self.expedition.floor7_repair_chamber(index) {
                    Ok(text) => {
                        self.expedition
                            .log_push(format!("{} repaired.", content::LOOM_CHAMBERS[index].name));
                        self.say(StatusKind::Good, text);
                    }
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }
            Some(ArmedFor::Floor9Chamber(index)) => {
                self.armed = None;
                match self.expedition.floor9_repair_chamber(index) {
                    Ok(text) => self.say(StatusKind::Good, text),
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }
            Some(ArmedFor::Floor11Chamber(index)) => {
                self.armed = None;
                match self.expedition.floor11_repair_chamber(index) {
                    Ok(text) => self.say(StatusKind::Good, text),
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }
            Some(ArmedFor::Floor12Chamber(index)) => {
                self.armed = None;
                match self.expedition.floor12_repair_chamber(index) {
                    Ok(text) => self.say(StatusKind::Good, text),
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }
            Some(ArmedFor::Floor10Chamber(index)) => {
                self.armed = None;
                match self.expedition.floor10_repair_chamber(index) {
                    Ok(text) => self.say(StatusKind::Good, text),
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }
            Some(ArmedFor::Floor8Chamber(index)) => {
                self.armed = None;
                match self.expedition.floor8_repair_chamber(index) {
                    Ok(text) => {
                        self.expedition
                            .log_push(format!("{} repaired.", content::HOUR_CHAMBERS[index].name));
                        self.say(StatusKind::Good, text);
                    }
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }

            Some(ArmedFor::Floor3Chamber(index)) => {
                self.armed = None;
                match self.expedition.floor3_repair_chamber(index) {
                    Ok(text) => {
                        self.expedition.log_push(format!(
                            "{} repaired.",
                            content::GATEHOUSE_CHAMBERS[index].name
                        ));
                        self.say(StatusKind::Good, text);
                    }
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }

            Some(ArmedFor::Chamber(index)) => {
                self.armed = None;
                match self.expedition.repair_chamber(index) {
                    Ok(text) => {
                        self.expedition
                            .log_push(format!("{} repaired.", CHAMBERS[index].name));
                        self.say(StatusKind::Good, text);
                    }
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }
            Some(ArmedFor::Foe) => {
                self.armed = None;
                let date = if self.today.is_empty() {
                    "an unrecorded day".to_string()
                } else {
                    self.today.clone()
                };
                match self.expedition.foe_confirm_strike(&date) {
                    Ok(text) => {
                        self.expedition
                            .log_push(format!("The Borrowed Hoard fell on {date}."));
                        self.expedition.log_push(
                            "The Plank Stone entered the codex; the Interner's \
                             Hoard, the pack.",
                        );
                        self.say(StatusKind::Good, text);
                    }
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }

            Some(ArmedFor::Foe3) => {
                self.armed = None;
                let date = if self.today.is_empty() {
                    "an unrecorded day".to_string()
                } else {
                    self.today.clone()
                };
                match self.expedition.floor3_foe_confirm_strike(&date) {
                    Ok(text) => {
                        self.expedition
                            .log_push(format!("The Gatehouse Release fell on {date}."));
                        self.expedition.log_push(
                            "The Lantern Stone entered the codex; the Gatehouse \
                             Key, the pack.",
                        );
                        self.say(StatusKind::Good, text);
                    }
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }

            Some(ArmedFor::Foe6) => {
                self.armed = None;
                let date = if self.today.is_empty() {
                    "an unrecorded day".to_string()
                } else {
                    self.today.clone()
                };
                match self.expedition.floor6_foe_confirm_strike(&date) {
                    Ok(text) => {
                        self.expedition
                            .log_push(format!("The Heart Locked Twice fell on {date}."));
                        self.expedition.log_push(
                            "The Lockheart Stone entered the codex; the \
                             Lockheart Pair, the pack.",
                        );
                        self.say(StatusKind::Good, text);
                    }
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }

            Some(ArmedFor::Foe9) => {
                self.armed = None;
                match self.expedition.floor9_foe_confirm_strike(&self.today) {
                    Ok(s) => self.say(StatusKind::Good, s),
                    Err(e) => self.say(StatusKind::Refusal, e.0),
                }
                self.changed();
            }
            Some(ArmedFor::Foe10) => {
                self.armed = None;
                match self.expedition.floor10_foe_confirm_strike(&self.today) {
                    Ok(s) => self.say(StatusKind::Good, s),
                    Err(e) => self.say(StatusKind::Refusal, e.0),
                }
                self.changed();
            }
            Some(ArmedFor::Foe11) => {
                self.armed = None;
                match self.expedition.floor11_foe_confirm_strike(&self.today) {
                    Ok(s) => self.say(StatusKind::Good, s),
                    Err(e) => self.say(StatusKind::Refusal, e.0),
                }
                self.changed();
            }
            Some(ArmedFor::Foe12) => {
                self.armed = None;
                match self.expedition.floor12_foe_confirm_strike(&self.today) {
                    Ok(s) => self.say(StatusKind::Good, s),
                    Err(e) => self.say(StatusKind::Refusal, e.0),
                }
                self.changed();
            }
            Some(ArmedFor::Foe8) => {
                self.armed = None;
                let result = self.expedition.floor8_foe_confirm_strike(&self.today);
                match result {
                    Ok(s) => self.say(StatusKind::Good, s),
                    Err(e) => self.say(StatusKind::Refusal, e.0),
                }
                self.changed();
            }
            Some(ArmedFor::Foe7) => {
                self.armed = None;
                let date = if self.today.is_empty() {
                    "an unrecorded day".to_string()
                } else {
                    self.today.clone()
                };
                match self.expedition.floor7_foe_confirm_strike(&date) {
                    Ok(text) => {
                        self.expedition
                            .log_push(format!("The Standing Seamstress sat on {date}."));
                        self.expedition.log_push(
                            "The Loomstone entered the codex; the \
                             Threadweaver's Arc & Queue, the pack.",
                        );
                        self.say(StatusKind::Good, text);
                    }
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }

            Some(ArmedFor::Foe5) => {
                self.armed = None;
                let date = if self.today.is_empty() {
                    "an unrecorded day".to_string()
                } else {
                    self.today.clone()
                };
                match self.expedition.floor5_foe_confirm_strike(&date) {
                    Ok(text) => {
                        self.expedition
                            .log_push(format!("The Thing Behind the Veil fell on {date}."));
                        self.expedition.log_push(
                            "The Ice Stone entered the codex; the Veilwalker's \
                             Buffer, the pack.",
                        );
                        self.say(StatusKind::Good, text);
                    }
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }
            Some(ArmedFor::Foe4) => {
                self.armed = None;
                let date = if self.today.is_empty() {
                    "an unrecorded day".to_string()
                } else {
                    self.today.clone()
                };
                match self.expedition.floor4_foe_confirm_strike(&date) {
                    Ok(text) => {
                        self.expedition
                            .log_push(format!("The Crooked Foundation fell on {date}."));
                        self.expedition.log_push(
                            "The Brass Eye Stone entered the codex; the Plumb \
                             Line, the pack.",
                        );
                        self.say(StatusKind::Good, text);
                    }
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }
            Some(ArmedFor::Foe2) => {
                self.armed = None;
                let date = if self.today.is_empty() {
                    "an unrecorded day".to_string()
                } else {
                    self.today.clone()
                };
                match self.expedition.floor2_foe_confirm_strike(&date) {
                    Ok(text) => {
                        self.expedition
                            .log_push(format!("The Menagerie fell on {date}."));
                        self.expedition.log_push(
                            "The Lens Stone entered the codex; the Plugin \
                             Menagerie, the pack.",
                        );
                        self.say(StatusKind::Good, text);
                    }
                    Err(refusal) => self.say(StatusKind::Refusal, refusal.message()),
                }
                self.changed();
            }
            None => {}
        }
    }

    // ------------------------------------------------------------------
    // The editor.
    // ------------------------------------------------------------------

    /// The draft the editor edits on this screen: the Admission
    /// Desk at the Menagerie's desk, the Interner's Hoard
    /// everywhere else. The two drafts are separate records; the
    /// editor machinery below speaks only through these.
    pub fn editor_text(&self) -> &str {
        if let Some((actor, slot)) = self.fight_edit {
            let (floor, chamber) = self.battle_floor_chamber();
            return self
                .expedition
                .battle_draft(floor, chamber, actor as usize, slot as usize)
                .unwrap_or("");
        }
        if self.screen == Screen::Floor2Foe {
            self.expedition.floor2_foe_draft()
        } else if self.screen == Screen::Floor3Foe {
            self.expedition.floor3_foe_draft()
        } else {
            &self.expedition.editor_code
        }
    }

    /// Editing the Release's draft douses its lanterns:
    /// they were lit for the draft as it stood.
    fn douse_if_release(&mut self) {
        if self.screen == Screen::Floor3Foe {
            self.expedition.floor3_foe_douse_lanterns();
        }
    }

    /// The draft the editor edits, writable.
    fn editor_text_mut(&mut self) -> &mut String {
        if let Some((actor, slot)) = self.fight_edit {
            let (floor, chamber) = self.battle_floor_chamber();
            return self.expedition.battle_draft_mut_or_editor(
                floor,
                chamber,
                actor as usize,
                slot as usize,
            );
        }
        if self.screen == Screen::Floor2Foe {
            self.expedition.floor2_foe_draft_mut()
        } else if self.screen == Screen::Floor3Foe {
            self.expedition.floor3_foe_draft_mut()
        } else {
            &mut self.expedition.editor_code
        }
    }

    /// The current screen's gate record: the Desk's verdict at
    /// the Menagerie's desk, the Hoard's elsewhere — for the
    /// editor's verdict line and the gate record view.
    pub fn gate_record(&self) -> Option<&str> {
        if self.screen == Screen::Floor2Foe {
            self.expedition.floor2.foe.gate_record.as_deref()
        } else if self.screen == Screen::Floor3Foe {
            self.expedition.floor3.foe.gate_record.as_deref()
        } else {
            self.expedition.gate_record.as_deref()
        }
    }
    /// Position the cursor from an editor-area click.
    fn editor_click(&mut self, x: f32, y: f32) {
        let area = rects::EDITOR_AREA;
        let line = self.editor_scroll + (((y - area.y) / EDITOR_LINE_H).floor().max(0.0) as usize);
        let col = ((x - area.x - EDITOR_PAD_X) / EDITOR_CHAR_W)
            .floor()
            .max(0.0) as usize;
        self.editor_cursor = byte_at_line_col(self.editor_text(), line, col);
        self.editor_anchor = None;
        self.focus = Some(El::EditorArea);
        self.bump();
    }

    /// Insert text at the cursor (replacing any selection).
    pub fn editor_insert(&mut self, text: &str) {
        self.douse_if_release();
        self.editor_delete_selection();
        let at = clamp_boundary(self.editor_text(), self.editor_cursor);
        self.editor_text_mut().insert_str(at, text);
        self.editor_cursor = at + text.len();
        self.editor_anchor = None;
        self.editor_sync_scroll();
        self.bump();
    }

    /// Delete the selection, if one stands. Returns whether it did.
    fn editor_delete_selection(&mut self) -> bool {
        let Some(anchor) = self.editor_anchor else {
            return false;
        };
        let (start, end) = ordered(anchor, self.editor_cursor);
        let (start, end) = (
            clamp_boundary(self.editor_text(), start),
            clamp_boundary(self.editor_text(), end),
        );
        if start == end {
            self.editor_anchor = None;
            return false;
        }
        self.editor_text_mut().drain(start..end);
        self.editor_cursor = start;
        self.editor_anchor = None;
        true
    }

    /// Backspace: delete the selection, or one char back.
    pub fn editor_backspace(&mut self) {
        self.douse_if_release();
        if self.editor_delete_selection() {
            self.editor_sync_scroll();
            self.bump();
            return;
        }
        let cursor = clamp_boundary(self.editor_text(), self.editor_cursor);
        if cursor == 0 {
            return;
        }
        let prev = prev_boundary(self.editor_text(), cursor);
        self.editor_text_mut().drain(prev..cursor);
        self.editor_cursor = prev;
        self.editor_sync_scroll();
        self.bump();
    }

    /// Delete: one char forward.
    pub fn editor_delete(&mut self) {
        self.douse_if_release();
        if self.editor_delete_selection() {
            self.editor_sync_scroll();
            self.bump();
            return;
        }
        let cursor = clamp_boundary(self.editor_text(), self.editor_cursor);
        if cursor >= self.editor_text().len() {
            return;
        }
        let next = next_boundary(self.editor_text(), cursor);
        self.editor_text_mut().drain(cursor..next);
        self.editor_sync_scroll();
        self.bump();
    }

    /// Select the whole draft.
    pub fn editor_select_all(&mut self) {
        self.editor_anchor = Some(0);
        self.editor_cursor = self.editor_text().len();
        self.bump();
    }

    /// Move the editor cursor. `extend` grows a selection.
    pub fn editor_move(&mut self, key: Key, extend: bool) {
        let cursor = clamp_boundary(self.editor_text(), self.editor_cursor);
        if extend && self.editor_anchor.is_none() {
            self.editor_anchor = Some(cursor);
        }
        if !extend {
            self.editor_anchor = None;
        }
        let text = self.editor_text();
        let (line, col) = line_col_of_byte(text, cursor);
        let new = match key {
            Key::Left => prev_boundary(text, cursor),
            Key::Right => next_boundary(text, cursor),
            Key::Up => byte_at_line_col(text, line.saturating_sub(1), col),
            Key::Down => byte_at_line_col(text, line + 1, col),
            _ => cursor,
        };
        self.editor_cursor = new;
        self.editor_sync_scroll();
        self.bump();
    }

    /// Home/End for the editor: line start / line end.
    pub fn editor_line_edge(&mut self, end: bool) {
        let text = self.editor_text();
        let cursor = clamp_boundary(text, self.editor_cursor);
        let (line, _) = line_col_of_byte(text, cursor);
        self.editor_cursor = if end {
            let starts = line_starts(text);
            let start = starts.get(line).copied().unwrap_or(0);
            let next = starts.get(line + 1).copied().unwrap_or(text.len());
            // Line end is just before the newline, if one is there.
            if next > start && text.as_bytes().get(next - 1) == Some(&b'\n') {
                next - 1
            } else {
                next
            }
        } else {
            line_starts(text).get(line).copied().unwrap_or(0)
        };
        self.editor_anchor = None;
        self.editor_sync_scroll();
        self.bump();
    }

    /// Keep the cursor's line inside the visible window.
    fn editor_sync_scroll(&mut self) {
        let (line, _) = line_col_of_byte(self.editor_text(), self.editor_cursor);
        if line < self.editor_scroll {
            self.editor_scroll = line;
        } else if line >= self.editor_scroll + EDITOR_VISIBLE_LINES {
            self.editor_scroll = line + 1 - EDITOR_VISIBLE_LINES;
        }
    }

    /// The cursor's (line, column in chars), 0-based.
    pub fn editor_line_col(&self) -> (usize, usize) {
        line_col_of_byte(self.editor_text(), self.editor_cursor)
    }

    /// The draft's line count.
    pub fn editor_line_count(&self) -> usize {
        line_starts(self.editor_text()).len()
    }

    // ------------------------------------------------------------------
    // Reading views.
    // ------------------------------------------------------------------

    /// The current reading overlay's title.
    pub fn reading_title(&self, kind: ReadingKind) -> String {
        match kind {
            ReadingKind::Inscription => match self.screen {
                Screen::Floor11Chamber(index) => format!(
                    "Chamber {} — {}",
                    index + 1,
                    content::RUNE_CHAMBERS[index].name
                ),
                Screen::Floor12Chamber(index) => format!(
                    "Chamber {} — {}",
                    index + 1,
                    content::CELL_CHAMBERS[index].name
                ),
                Screen::Chamber(index) => CHAMBERS[index].inscription_title.to_string(),
                Screen::Floor2Chamber(index) => content::MENAGERIE_CHAMBERS[index]
                    .inscription_title
                    .to_string(),
                Screen::Floor3Chamber(index) => format!(
                    "Chamber {} — {}",
                    index + 1,
                    content::GATEHOUSE_CHAMBERS[index].name
                ),
                Screen::Floor4Chamber(index) => format!(
                    "Chamber {} — {}",
                    index + 1,
                    content::FOUNDATION_CHAMBERS[index].name
                ),
                Screen::Floor5Chamber(index) => format!(
                    "Chamber {} — {}",
                    index + 1,
                    content::VEIL_CHAMBERS[index].name
                ),
                Screen::Floor6Chamber(index) => format!(
                    "Chamber {} — {}",
                    index + 1,
                    content::LOCK_CHAMBERS[index].name
                ),
                Screen::Floor7Chamber(index) => format!(
                    "Chamber {} — {}",
                    index + 1,
                    content::LOOM_CHAMBERS[index].name
                ),
                Screen::Floor8Chamber(index) => format!(
                    "Chamber {} — {}",
                    index + 1,
                    content::HOUR_CHAMBERS[index].name
                ),
                Screen::Foe => "The Hoard's Inscription".to_string(),
                Screen::Floor2Foe => "The Menagerie's Inscription".to_string(),
                Screen::Floor3Foe => "The Release's Inscription".to_string(),
                Screen::Floor4Foe => "The Foundation's Inscription".to_string(),
                Screen::Floor5Foe => "The Thing's Inscription".to_string(),
                Screen::Floor6Foe => "The Heart's Inscription".to_string(),
                Screen::Floor9Foe => "The Hoardstone".into(),
                Screen::Floor8Foe => "The Pinstone".into(),
                Screen::Floor7Foe => "The Loomstone".to_string(),
                _ => "The Inscription".to_string(),
            },
            ReadingKind::Demonstration => "The Demonstration".to_string(),
            ReadingKind::Hint => "The Hint Ladder".to_string(),
            ReadingKind::Stairs => "The Stairs Gate — Stratum I to Stratum II".to_string(),
            ReadingKind::FloorIntro => match self.screen {
                Screen::Floor2Hub => format!("Floor 2 — {}", content::FLOOR2_NAME),
                Screen::Floor3Hub => format!("Floor 3 — {}", content::FLOOR3_NAME),
                Screen::Floor4Hub => format!("Floor 4 — {}", content::FLOOR4_NAME),
                Screen::Floor5Hub => format!("Floor 5 — {}", content::FLOOR5_NAME),
                Screen::Floor6Hub => format!("Floor 6 — {}", content::FLOOR6_NAME),
                Screen::Floor7Hub => format!("Floor 7 — {}", content::FLOOR7_NAME),
                Screen::Floor8Hub => format!("Floor 8 — {}", content::FLOOR8_NAME),
                Screen::Floor9Hub => format!("Floor 9 — {}", content::FLOOR9_NAME),
                Screen::Floor10Hub => format!("Floor 10 — {}", content::FLOOR10_NAME),
                Screen::Floor11Hub => format!("Floor 11 — {}", content::FLOOR11_NAME),
                Screen::Floor12Hub => format!("Floor 12 — {}", content::FLOOR12_NAME),
                _ => format!("Floor 1 — {}", content::FLOOR_NAME),
            },
            ReadingKind::MasterPlan => "The Master Plan".to_string(),
        }
    }

    /// The current reading overlay's body text.
    pub fn reading_text(&self, kind: ReadingKind) -> String {
        match kind {
            ReadingKind::Inscription => match self.screen {
                Screen::Floor11Chamber(index) => {
                    let mut body = format!("{}\n\n", content::RUNE_CHAMBERS[index].inscription);
                    if index == 0 {
                        for (row, brief) in content::RUNE_BRIEFS.iter().enumerate() {
                            body.push_str(&format!("Brief {}: {}\n", row + 1, brief));
                        }
                        let w = &self.expedition.floor11.chambers[0].work;
                        if w.judged {
                            body.push_str(&format!(
                                "\n{}",
                                puzzles::rune_die_comparison(&w.predictions)
                            ));
                        }
                    } else if index == 1 {
                        body.push_str("Mark each occurrence: DIE or ROOM. Numbers below match the four buttons on each page.\n\n");
                        let page = usize::from(self.f11_page);
                        let (context, names) = &content::RUNE_PAGES[page];
                        body.push_str(&format!("Page {}: {}\n\n", page + 1, context));
                        for (i, name) in names.iter().enumerate() {
                            body.push_str(&format!("{}: {}\n", i + 1, name));
                        }
                        body.push_str("\nClose this page to mark its names. Use Read page 1–4 to inspect each context.");
                    } else if index == 2 {
                        for (row, brief) in content::PRESS_BRIEFS.iter().enumerate() {
                            body.push_str(&format!("Brief {}: {}\n", row + 1, brief));
                        }
                        let w = &self.expedition.floor11.chambers[2].work;
                        if w.judged {
                            body.push_str(&format!("\n{}", puzzles::press_comparison(&w.verdicts)));
                        }
                    } else if index == 3 {
                        let w = &self.expedition.floor11.chambers[3].work;
                        for (shape, entry) in content::DERIVE_SHAPES.iter().enumerate() {
                            body.push_str(&format!("{}:\n", entry.0));
                            for line in entry.1.iter() {
                                body.push_str(&format!("  {}\n", line));
                            }
                            if shape < 2 {
                                body.push_str(&format!(
                                    "  filed: {}\n",
                                    if w.derived[shape] {
                                        "DERIVED"
                                    } else {
                                        "not derived"
                                    }
                                ));
                            }
                        }
                        body.push_str(&format!(
                            "\nLoom error filed: line {} ({}), reason: {}\n",
                            w.error_line + 1,
                            content::DERIVE_SHAPES[usize::from(content::DERIVE_REFUSED)].1
                                [usize::from(w.error_line)],
                            content::DERIVE_REASONS[usize::from(w.error_reason)]
                        ));
                        body.push_str("\nAll four candidate reasons:\n");
                        for (i, reason) in content::DERIVE_REASONS.iter().enumerate() {
                            body.push_str(&format!("{}: {}\n", i + 1, reason));
                        }
                        if w.judged {
                            body.push_str(&format!(
                                "\n{}",
                                puzzles::derive_comparison(
                                    &w.derived,
                                    w.error_line,
                                    w.error_reason
                                )
                            ));
                        }
                    } else if index == 4 {
                        let w = &self.expedition.floor11.chambers[4].work;
                        for (exhibit, entry) in content::GALLERY_EXHIBITS.iter().enumerate() {
                            body.push_str(&format!(
                                "Exhibit {} — {}: {}\n  filed line {}: {}\n",
                                exhibit + 1,
                                entry.0,
                                entry.1,
                                w.matches[exhibit] + 1,
                                content::GALLERY_LINES[usize::from(w.matches[exhibit])]
                            ));
                        }
                        body.push_str(&format!("\nFifth card: {}\n", content::GALLERY_PANIC));
                        body.push_str(&format!(
                            "The Gentle Total (exhibit {}): {}\nThe die-panic: {}\n",
                            content::GALLERY_GENTLE + 1,
                            if w.gentle_flagged {
                                "FLAGGED"
                            } else {
                                "not flagged"
                            },
                            if w.panic_flagged {
                                "FLAGGED"
                            } else {
                                "not flagged"
                            }
                        ));
                        body.push_str("\nAll four plain-language lines:\n");
                        for (i, line) in content::GALLERY_LINES.iter().enumerate() {
                            body.push_str(&format!("{}: {}\n", i + 1, line));
                        }
                        if w.judged {
                            body.push_str(&format!(
                                "\n{}",
                                puzzles::gallery_comparison(
                                    &w.matches,
                                    w.gentle_flagged,
                                    w.panic_flagged
                                )
                            ));
                        }
                    } else {
                        body.push_str("This trial awaits its commission.\n");
                    }
                    body
                }
                Screen::Floor12Chamber(index) => {
                    let mut body = format!("{}\n\n", content::CELL_CHAMBERS[index].inscription);
                    if index == 0 {
                        body.push_str(
                            "The stores-manifest — the manifest claims core for all six:\n",
                        );
                        for (i, (name, mechanism)) in content::CELL_STORES.iter().enumerate() {
                            body.push_str(&format!("Store {} — {}: {}\n", i + 1, name, mechanism));
                        }
                        let w = &self.expedition.floor12.chambers[0].work;
                        body.push_str(&format!("\nFiled audit: {:?}\n", w.audit));
                        if w.ported {
                            body.push_str(&format!("\n{}", puzzles::cell_port_summary()));
                        }
                    } else if index == 1 {
                        for text in content::BOOT_STEP_TEXTS {
                            body.push_str(&format!("{text}\n"));
                        }
                        body.push_str(&format!("\n{}", content::PANIC_RITE_TEXT));
                        let w = &self.expedition.floor12.chambers[1].work;
                        body.push_str(&format!(
                            "\n\nFiled boot: {:?}; panic {}",
                            w.boot,
                            if w.panic_walked {
                                "handled"
                            } else {
                                "not induced"
                            }
                        ));
                    } else if index == 2 {
                        body.push_str("The touches, in order:\n");
                        for (i, (label, write)) in content::DOOR_OPS.iter().enumerate() {
                            body.push_str(&format!(
                                "{}. {} — {}\n",
                                i + 1,
                                label,
                                match write {
                                    Some(v) => format!("write {v}"),
                                    None => "read".to_string(),
                                }
                            ));
                        }
                        body.push_str(&format!(
                            "\nThe door's card offers three classes: {}. One freezes the register block as a whole.\n",
                            content::DOOR_CLASSES.join(", ")
                        ));
                        let w = &self.expedition.floor12.chambers[2].work;
                        if w.twin_failed {
                            body.push_str(&format!("\n{}\n", content::TWIN_EXHIBIT_TEXT));
                        }
                        body.push_str(&format!(
                            "\nFiled: touches {}/4 walked; twin {}; class {}.",
                            w.ops.iter().filter(|v| **v).count(),
                            if w.twin_failed {
                                "failure exhibited"
                            } else {
                                "not exhibited"
                            },
                            if w.class_named { "named" } else { "not named" },
                        ));
                    } else if index == 3 {
                        body.push_str("The beats, in order:\n");
                        for (i, beat) in content::STORM_BEATS.iter().enumerate() {
                            body.push_str(&format!("{}. {}\n", i + 1, beat));
                        }
                        let w = &self.expedition.floor12.chambers[3].work;
                        if w.judged {
                            body.push_str(&format!(
                                "\n{}",
                                puzzles::cell_storm_comparison(&w.storm)
                            ));
                        } else {
                            body.push_str(&format!(
                                "\nFiled: beats {}/6 walked; the storm is unjudged.",
                                w.storm.iter().filter(|v| **v).count()
                            ));
                        }
                    } else if index == 4 {
                        body.push_str(&format!(
                            "The stream both roads carry: {:?} — one driver, two deliveries.\n",
                            content::ROAD_STREAM
                        ));
                        let w = &self.expedition.floor12.chambers[4].work;
                        if w.roads.iter().any(|v| *v) {
                            body.push_str(&format!(
                                "\n{}",
                                puzzles::cell_roads_comparison(&w.roads, w.readings_match)
                            ));
                        } else {
                            body.push_str("\nFiled: neither road run.");
                        }
                    }
                    body
                }
                Screen::Floor9Chamber(index) => {
                    content::HOARD_CHAMBERS[index].inscription.to_string()
                }
                Screen::Chamber(index) => CHAMBERS[index].inscription.to_string(),
                Screen::Floor2Chamber(index) => {
                    content::MENAGERIE_CHAMBERS[index].inscription.to_string()
                }
                Screen::Floor3Chamber(index) => content::FLOOR3_CHAMBER_INTROS[index].to_string(),
                Screen::Floor4Chamber(index) => content::FLOOR4_CHAMBER_INTROS[index].to_string(),
                Screen::Floor5Chamber(index) => content::FLOOR5_CHAMBER_INTROS[index].to_string(),
                Screen::Floor6Chamber(index) => content::FLOOR6_CHAMBER_INTROS[index].to_string(),
                Screen::Floor7Chamber(index) => content::FLOOR7_CHAMBER_INTROS[index].to_string(),
                Screen::Floor8Chamber(index) => content::FLOOR8_CHAMBER_INTROS[index].to_string(),
                Screen::Foe => content::FOE_INSCRIPTION.to_string(),
                Screen::Floor2Foe => content::FOE2_INSCRIPTION.to_string(),
                Screen::Floor3Foe => content::FOE3_INSCRIPTION.to_string(),
                Screen::Floor4Foe => content::FOE4_INSCRIPTION.to_string(),
                Screen::Floor5Foe => content::FOE5_INSCRIPTION.to_string(),
                Screen::Floor6Foe => content::FOE6_INSCRIPTION.to_string(),
                Screen::Floor8Foe => format!(
                    "{}\n{}\nState / wake / generation exhibits (computed): {:?}",
                    content::PINSTONE_TEXT,
                    content::HOUR_POLICY,
                    crate::puzzles::hour::stale_trace()
                ),
                Screen::Floor9Foe => content::HOARDSTONE_TEXT.into(),
                Screen::Floor7Foe => content::FOE7_INSCRIPTION.to_string(),
                _ => content::FLOOR_INTRO.to_string(),
            },
            ReadingKind::Demonstration => match self.screen {
                Screen::Floor11Chamber(index) => format!(
                    "{}\n\n{}",
                    content::RUNE_CHAMBERS[index].demonstration,
                    self.reading_text(ReadingKind::Inscription)
                ),
                Screen::Floor12Chamber(index) => format!(
                    "{}\n\n{}",
                    content::CELL_CHAMBERS[index].demonstration,
                    self.reading_text(ReadingKind::Inscription)
                ),
                Screen::Floor9Chamber(index) => {
                    content::HOARD_CHAMBERS[index].demonstration.to_string()
                }
                Screen::Chamber(index) => CHAMBERS[index].demonstration.to_string(),
                Screen::Floor2Chamber(index) => {
                    content::MENAGERIE_CHAMBERS[index].demonstration.to_string()
                }
                Screen::Floor3Chamber(index) => match index {
                    0 => content::FAILURE_CHARTER.to_string(),
                    1 => content::CONVEYOR_CHARTER.to_string(),
                    2 => content::SHOUT_CHARTER.to_string(),
                    3 => content::RAIL_CHARTER.to_string(),
                    _ => content::FLOOR3_CHAMBER_INTROS[index].to_string(),
                },
                Screen::Floor4Chamber(index) => content::FOUNDATION_CHAMBERS[index]
                    .demonstration
                    .to_string(),
                Screen::Floor5Chamber(index) => {
                    content::VEIL_CHAMBERS[index].demonstration.to_string()
                }
                Screen::Floor6Chamber(index) => {
                    content::LOCK_CHAMBERS[index].demonstration.to_string()
                }
                Screen::Floor7Chamber(index) => {
                    content::LOOM_CHAMBERS[index].demonstration.to_string()
                }
                Screen::Floor8Chamber(index) => {
                    content::HOUR_CHAMBERS[index].demonstration.to_string()
                }
                Screen::Foe => content::FOE_DEMONSTRATION.to_string(),
                Screen::Floor2Foe => content::FOE2_DEMONSTRATION.to_string(),
                Screen::Floor3Foe => content::FOE3_INTRO.to_string(),
                Screen::Floor4Foe => content::FOE4_DEMONSTRATION.to_string(),
                Screen::Floor5Foe => content::FOE5_DEMONSTRATION.to_string(),
                Screen::Floor6Foe => content::FOE6_DEMONSTRATION.to_string(),
                Screen::Floor8Foe => format!(
                    "{}\nComputed policy events: {:?}\nDistinct message kinds prevent wrong-meaning handling; seal and generation tokens prevent stale completion publishing.",
                    content::HOUR_POLICY,
                    crate::puzzles::hour::policy_trace()
                ),
                Screen::Floor9Foe => content::HOARDSTONE_TEXT.into(),
                Screen::Floor7Foe => content::FOE7_DEMONSTRATION.to_string(),
                _ => content::FLOOR_INTRO.to_string(),
            },
            ReadingKind::Hint => {
                let rung = self.hint_showing.max(1) as usize;
                let text = match self.screen {
                    Screen::Floor2Chamber(index) => content::floor2_hints(index)[rung - 1],
                    Screen::Floor3Chamber(index) => content::floor3_chamber_hints(index)[rung - 1],
                    Screen::Floor4Chamber(index) => content::floor4_chamber_hints(index)[rung - 1],
                    Screen::Floor5Chamber(index) => content::floor5_chamber_hints(index)[rung - 1],
                    Screen::Floor6Chamber(index) => content::floor6_chamber_hints(index)[rung - 1],
                    Screen::Floor7Chamber(index) => content::floor7_chamber_hints(index)[rung - 1],
                    Screen::Floor8Chamber(index) => content::floor8_chamber_hints(index)[rung - 1],
                    Screen::Floor9Chamber(index) => content::floor9_chamber_hints(index)[rung - 1],
                    Screen::Floor10Chamber(index) => {
                        content::floor10_chamber_hints(index)[rung - 1]
                    }
                    Screen::Floor11Chamber(index) => {
                        content::floor11_chamber_hints(index)[rung - 1]
                    }
                    Screen::Floor12Chamber(index) => {
                        content::floor12_chamber_hints(index)[rung - 1]
                    }
                    Screen::Floor2Foe => content::floor2_foe_hints()[rung - 1],
                    Screen::Floor3Foe => content::floor3_foe_hints()[rung - 1],
                    Screen::Floor4Foe => content::floor4_foe_hints()[rung - 1],
                    Screen::Floor5Foe => content::floor5_foe_hints()[rung - 1],
                    Screen::Floor6Foe => content::floor6_foe_hints()[rung - 1],
                    Screen::Floor9Foe => content::floor9_foe_hints()[rung - 1],
                    Screen::Floor10Foe => content::floor10_foe_hints()[rung - 1],
                    Screen::Floor11Foe => content::floor11_foe_hints()[rung - 1],
                    Screen::Floor12Foe => content::floor12_foe_hints()[rung - 1],
                    Screen::Floor8Foe => content::floor8_foe_hints()[rung - 1],
                    Screen::Floor7Foe => content::floor7_foe_hints()[rung - 1],
                    _ => {
                        let challenge = self.current_challenge().unwrap_or(0);
                        content::hints(challenge)[rung - 1]
                    }
                };
                let mut body = format!("Rung {rung} of 4.\n\n{text}");
                if rung >= 4 {
                    body.push_str(
                        "\n\nThe seam is named. This challenge's facet is forfeit — \
                         the floor still completes, and the record keeps it honestly.",
                    );
                }
                body
            }
            ReadingKind::Stairs => {
                let mut body = String::from(
                    "The stairs out of Stratum I open when every clause stands lit:\n",
                );
                for (lit, text) in self.expedition.stairs_clauses() {
                    body.push_str(&format!(
                        "\n{} {}",
                        if lit { "[lit]" } else { "[unlit]" },
                        text
                    ));
                }
                body.push_str(
                    "\n\nThe stairs are shut — for now. A chart is drawn one verified \
                     floor at a time.",
                );
                body
            }
            ReadingKind::FloorIntro => match self.screen {
                Screen::Floor2Hub => content::FLOOR2_INTRO.to_string(),
                Screen::Floor3Hub => content::FLOOR3_INTRO.to_string(),
                Screen::Floor4Hub => content::FLOOR4_INTRO.to_string(),
                Screen::Floor5Hub => content::FLOOR5_INTRO.to_string(),
                Screen::Floor6Hub => content::FLOOR6_INTRO.to_string(),
                Screen::Floor7Hub => content::FLOOR7_INTRO.to_string(),
                Screen::Floor8Hub => content::FLOOR8_INTRO.to_string(),
                Screen::Floor9Hub => content::FLOOR9_INTRO.to_string(),
                Screen::Floor10Hub => content::FLOOR10_INTRO.to_string(),
                Screen::Floor11Hub => content::FLOOR11_INTRO.to_string(),
                Screen::Floor12Hub => content::FLOOR12_INTRO.to_string(),
                _ => content::FLOOR_INTRO.to_string(),
            },
            ReadingKind::MasterPlan => content::MASTER_PLAN.to_string(),
        }
    }
}

/// Per-chamber door narrations, Floor 2, for the chambers whose
/// builds have landed.
const F2_DOOR_TEXTS: [&str; 5] = [
    "Chamber 1 — Traits and impls. The forge where every beast is \
     marked: watch the call, strike the sigil, name the body.",
    "Chamber 2 — Generics and bounds. The Generic Stable: loosen the \
     posted bound, service by service, until it demands exactly what \
     each service's work asks — no more, no less.",
    "Chamber 3 — Associated types. The Two Kennels: run the same \
     errands from both houses, and find the one that runs contorted \
     where the kennel chooses.",
    "Chamber 4 — Trait objects and the Wide Door. The registry: drive \
     the Dawn Round through the one door that admits any beast by \
     sigil, and name the bars on the three it refuses.",
    "Chamber 5 — Coherence. Foreign Marks: a foreign beast, a foreign \
     sigil, and the one lawful joining — a collar of your own making.",
];

/// Per-chamber Examine narrations, Floor 2.
const F2_EXAMINE_TEXTS: [&str; 5] = [
    "The forge: an anvil, a screen of hammered copper, and the sigil-book \
     open at the Anvil Call.",
    "The Generic Stable: three postings, one posted bound demanding \
     every sigil of every beast, and the Sigilwright waiting with her \
     reasons.",
    "The Two Kennels: two courier houses, one service, and a wall of \
     delivery records waiting to be read.",
    "The registry: six beasts in the book, one service routine, and \
     a door wide enough for any beast whose charter can be answered \
     without knowing its kind.",
    "The forge and the desk: a river-horse with the floods' mud on \
     her legs, a foreign sigil, and two collars claiming the same \
     mark.",
];

/// Per-chamber Examine narrations.
const EXAMINE_TEXTS: [&str; 5] = [
    "The issue desk: eight things to pack, three porters, and a plan that already \
     failed once at the vault door.",
    "The reading room: one chart, five people, and a pen that must never write \
     over a held page.",
    "The long lease: a charter on the wall, its term drawn as one brass bracket \
     of thirty-six months.",
    "The steward's desk: a delivery book, a rope coil, and a crate with chalk \
     marks still fresh.",
    "The gauntlet yard: ten placards on ten posts, and the yard's gate watching \
     your hands.",
];

/// Editor text metrics, shared with the shell's rendering.
pub const EDITOR_LINE_H: f32 = 19.0;
/// Editor character advance (Liberation Mono at 14px ≈ 0.6em).
pub const EDITOR_CHAR_W: f32 = 8.4;
/// Editor text left padding inside its area (past the line-number
/// gutter the shell draws).
pub const EDITOR_PAD_X: f32 = 52.0;

/// Byte offsets of every line start in `text`.
fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (index, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(index + 1);
        }
    }
    starts
}

/// The (line, column in chars) of a byte index.
fn line_col_of_byte(text: &str, byte: usize) -> (usize, usize) {
    let byte = clamp_boundary(text, byte.min(text.len()));
    let starts = line_starts(text);
    let line = starts.iter().rposition(|start| *start <= byte).unwrap_or(0);
    let col = text[starts[line]..byte].chars().count();
    (line, col)
}

/// The byte index at (line, column in chars), clamped to the line.
fn byte_at_line_col(text: &str, line: usize, col: usize) -> usize {
    let starts = line_starts(text);
    let Some(start) = starts.get(line).copied() else {
        return text.len();
    };
    let line_end = starts.get(line + 1).copied().unwrap_or(text.len());
    let mut byte = start;
    let mut seen = 0;
    while byte < line_end && seen < col {
        byte = next_boundary(text, byte);
        seen += 1;
    }
    // Do not rest the cursor on the newline itself when the column
    // overshoots a short line: the line's last char boundary before
    // '\n' is the resting place.
    if byte > start && text.as_bytes().get(byte - 1) == Some(&b'\n') && byte == line_end {
        return byte - 1;
    }
    byte
}

/// Clamp an index to a char boundary at or before it.
fn clamp_boundary(text: &str, index: usize) -> usize {
    let mut at = index.min(text.len());
    while at > 0 && !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// The char boundary before `index`.
fn prev_boundary(text: &str, index: usize) -> usize {
    let mut at = clamp_boundary(text, index);
    if at > 0 {
        at -= 1;
        at = clamp_boundary(text, at);
    }
    at
}

/// The char boundary after `index`.
fn next_boundary(text: &str, index: usize) -> usize {
    let mut at = clamp_boundary(text, index);
    if at < text.len() {
        at += 1;
        while at < text.len() && !text.is_char_boundary(at) {
            at += 1;
        }
    }
    at
}

/// Order a pair of indices.
fn ordered(a: usize, b: usize) -> (usize, usize) {
    if a <= b { (a, b) } else { (b, a) }
}

// ---------------------------------------------------------------------------
// Layout and hit-testing.
// ---------------------------------------------------------------------------

/// The pop-up menu's items, in order: the five ways on (the
/// old header tabs), the screen's verbs (the old bottom-bar
/// chips — the map verb rides the Map row), and Close.
fn menu_items(game: &Game) -> Vec<El> {
    let mut items = vec![
        El::TabFloor,
        El::TabMap,
        El::TabLog,
        El::TabCodex,
        El::PauseBtn,
    ];
    for verb in game.verbs() {
        if verb != Verb::Map {
            items.push(El::Chip(verb));
        }
    }
    items.push(El::OverlayClose);
    items
}

/// Every interactive element on screen, with its rectangle, in
/// drawing order (hit-testing walks it in reverse).
pub fn layout(game: &Game) -> Vec<(El, Rect)> {
    let mut els = Vec::new();
    match game.screen {
        Screen::Title => {
            els.push((El::Begin, rects::BEGIN));
            if game.save_present {
                els.push((El::Continue, rects::CONTINUE));
            }
            for index in 0..3 {
                els.push((El::Setting(index), rects::title_setting(index)));
            }
            return els;
        }
        Screen::Hub
        | Screen::Floor2Hub
        | Screen::Chamber(_)
        | Screen::Floor2Chamber(_)
        | Screen::Floor3Chamber(_)
        | Screen::Floor4Chamber(_)
        | Screen::Floor5Chamber(_)
        | Screen::Floor6Chamber(_)
        | Screen::Floor7Chamber(_)
        | Screen::Floor8Chamber(_)
        | Screen::Floor9Chamber(_)
        | Screen::Floor10Chamber(_)
        | Screen::Floor11Chamber(_)
        | Screen::Floor12Chamber(_)
        | Screen::Foe
        | Screen::Floor2Foe
        | Screen::Floor3Foe
        | Screen::Floor4Foe
        | Screen::Floor5Foe
        | Screen::Floor6Foe
        | Screen::Floor8Foe
        | Screen::Floor9Foe
        | Screen::Floor10Foe
        | Screen::Floor11Foe
        | Screen::Floor12Foe
        | Screen::Floor7Foe
        | Screen::Floor3Hub
        | Screen::Floor4Hub
        | Screen::Floor5Hub
        | Screen::Floor6Hub
        | Screen::Floor7Hub
        | Screen::Floor8Hub
        | Screen::Floor9Hub
        | Screen::Floor10Hub
        | Screen::Floor11Hub
        | Screen::Floor12Hub
        | Screen::Battle => {
            els.push((El::TabMenu, rects::MENU_TRIGGER));
        }
    }
    match game.screen {
        Screen::Hub => {
            for index in 0..5 {
                els.push((El::DoorChamber(index as u8), geom::door_chamber(index)));
            }
            els.push((El::DoorFoe, geom::door_foe()));
            els.push((El::DoorStairs, geom::door_stairs()));
            els.push((El::DoorFloor2, geom::door_floor2()));
            els.push((El::DoorFloor4, geom::door_floor4()));
            els.push((El::CampStone, geom::camp_stone()));
        }
        Screen::Floor3Hub => {
            els.push((El::CampStone, geom::camp_stone()));
            for index in 0..5 {
                els.push((El::Floor3Door(index as u8), geom::door_chamber(index)));
            }
            els.push((El::DoorFoe3, geom::door_foe3()));
        }
        Screen::Floor4Hub => {
            els.push((El::CampStone, geom::camp_stone()));
            for index in 0..5 {
                els.push((El::Floor4Door(index as u8), geom::door_chamber(index)));
            }
            els.push((El::DoorFoe4, geom::door_foe4()));
            els.push((El::DoorFloor5, geom::door_floor5()));
        }
        Screen::Floor5Hub => {
            els.push((El::CampStone, geom::camp_stone()));
            for index in 0..5 {
                els.push((El::Floor5Door(index as u8), geom::door_chamber(index)));
            }
            els.push((El::DoorFoe5, geom::door_foe5()));
            els.push((El::DoorFloor6, geom::door_floor6()));
            els.push((El::DoorFloor7, geom::door_floor7()));
            els.push((El::DoorFloor9, geom::door_floor9()));
            els.push((El::DoorFloor10, geom::door_floor10()));
            els.push((El::DoorFloor12, geom::door_floor12()));
        }
        Screen::Floor7Hub => {
            els.push((El::CampStone, geom::camp_stone()));
            for index in 0..5 {
                els.push((El::Floor7Door(index as u8), geom::door_chamber(index)));
            }
            els.push((El::DoorFoe7, geom::door_foe7()));
        }
        Screen::Floor9Hub => {
            els.push((El::DoorFoe9, geom::door_foe()));
            els.push((El::CampStone, geom::camp_stone()));
            for index in 0..5 {
                els.push((El::Floor9Door(index as u8), geom::door_chamber(index)));
            }
        }
        Screen::Floor11Hub => {
            els.push((El::DoorFoe11, geom::door_foe()));
            els.push((El::CampStone, geom::camp_stone()));
            for index in 0..5 {
                els.push((El::Floor11Door(index as u8), geom::door_chamber(index)));
            }
        }
        Screen::Floor12Hub => {
            els.push((El::DoorFoe12, geom::door_foe()));
            els.push((El::CampStone, geom::camp_stone()));
            for index in 0..5 {
                els.push((El::Floor12Door(index as u8), geom::door_chamber(index)));
            }
        }
        Screen::Floor10Hub => {
            els.push((El::DoorFoe10, geom::door_foe()));
            els.push((El::CampStone, geom::camp_stone()));
            for index in 0..5 {
                els.push((El::Floor10Door(index as u8), geom::door_chamber(index)));
            }
        }
        Screen::Floor9Chamber(index) => {
            els.push((El::F9Return, geom::floor9_return()));
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.push((El::ResetChamber, rects::RESET_BTN));
            els.extend(
                floor9_controls(game, index)
                    .into_iter()
                    .map(|(el, rect, _)| (el, rect)),
            );
            layout_seal(&mut els, game);
        }
        Screen::Floor11Chamber(index) => {
            els.push((El::F11Return, geom::floor11_return()));
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.push((El::ResetChamber, rects::RESET_BTN));
            els.extend(
                floor11_controls(game, index)
                    .into_iter()
                    .map(|(el, rect, _)| (el, rect)),
            );
            layout_seal(&mut els, game);
        }
        Screen::Floor12Chamber(index) => {
            els.push((El::F12Return, geom::floor12_return()));
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.push((El::ResetChamber, rects::RESET_BTN));
            els.extend(
                floor12_controls(game, index)
                    .into_iter()
                    .map(|(el, rect, _)| (el, rect)),
            );
            layout_seal(&mut els, game);
        }
        Screen::Floor10Chamber(index) => {
            els.push((El::F10Return, geom::floor10_return()));
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.push((El::ResetChamber, rects::RESET_BTN));
            els.extend(
                floor10_controls(game, index)
                    .into_iter()
                    .map(|(el, rect, _)| (el, rect)),
            );
            layout_seal(&mut els, game);
        }
        Screen::Floor8Hub => {
            els.push((El::DoorFoe8, geom::door_foe()));
            els.push((El::CampStone, geom::camp_stone()));
            for index in 0..5 {
                els.push((El::Floor8Door(index as u8), geom::door_chamber(index)));
            }
        }
        Screen::Floor6Hub => {
            els.push((El::CampStone, geom::camp_stone()));
            for index in 0..5 {
                els.push((El::Floor6Door(index as u8), geom::door_chamber(index)));
            }
            els.push((El::DoorFoe6, geom::door_foe6()));
            els.push((El::DoorFloor8, geom::door_floor8()));
        }

        Screen::Floor2Hub => {
            els.push((El::CampStone, geom::camp_stone()));
            for index in 0..5 {
                els.push((El::Floor2Door(index as u8), geom::door_chamber(index)));
            }
            els.push((El::DoorFoe2, geom::door_foe2()));
            els.push((El::DoorFloor3, geom::door_floor3()));
            els.push((El::DoorFloor11, geom::door_floor11()));
            for group in 0..content::ROSTER_GROUPS.len() {
                els.push((El::RosterToggle(group as u8), geom::roster_group(group)));
            }
            for letter in 0..content::HERALD_LETTERS.len() {
                els.push((El::F2HeraldAct(letter as u8), geom::f2_herald_act(letter)));
            }
        }
        Screen::Battle => {
            els.push((El::BattleWithdraw, geom::battle_withdraw()));
            layout_battle_panel(&mut els, game);
        }
        Screen::Chamber(index) => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            if index == 0 {
                // The cleared room (chamber battle
                // programme): the proof performed at stations
                // in the room; the cream panel's geometry is
                // not emitted at all.
                els.push((El::ResetChamber, geom::case_reset()));
                layout_case_panel(&mut els, game);
                layout_case_seal(&mut els, game);
            } else {
                els.push((El::ResetChamber, rects::RESET_BTN));
                layout_chamber_panel(&mut els, game, index);
                layout_seal(&mut els, game);
            }
        }
        Screen::Floor4Chamber(index) => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.push((El::ResetChamber, rects::RESET_BTN));
            layout_floor4_chamber_panel(&mut els, game, index);
            layout_floor4_chamber34(&mut els, index);
            layout_floor4_chamber5(&mut els, index);
            layout_seal(&mut els, game);
        }

        Screen::Floor5Chamber(index) => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.push((El::ResetChamber, rects::RESET_BTN));
            layout_floor5_chamber_panel(&mut els, game, index);
            layout_seal(&mut els, game);
        }

        Screen::Floor6Chamber(index) => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.push((El::ResetChamber, rects::RESET_BTN));
            layout_floor6_chamber_panel(&mut els, game, index);
            layout_seal(&mut els, game);
        }

        Screen::Floor7Chamber(index) => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.push((El::ResetChamber, rects::RESET_BTN));
            layout_floor7_chamber_panel(&mut els, game, index);
            layout_seal(&mut els, game);
        }
        Screen::Floor8Chamber(index) => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.push((El::ResetChamber, rects::RESET_BTN));
            layout_floor8_chamber_panel(&mut els, game, index);
            layout_seal(&mut els, game);
        }

        Screen::Floor3Chamber(index) => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.push((El::ResetChamber, rects::RESET_BTN));
            layout_floor3_chamber_panel(&mut els, game, index);
            layout_seal(&mut els, game);
        }

        Screen::Floor2Chamber(index) => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.push((El::ResetChamber, rects::RESET_BTN));
            layout_floor2_chamber_panel(&mut els, game, index);
            layout_seal(&mut els, game);
        }
        Screen::Foe => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.push((El::ResetChamber, rects::RESET_BTN));
            els.push((El::EditorOpen, geom::editor_open()));
            if game.expedition.foe.enumerated {
                let uncopiable = puzzles::foe_uncopiable_rows();
                for (pos, row) in uncopiable.iter().enumerate() {
                    els.push((El::CensusCard(*row as u8), geom::foe_row(pos)));
                    let verified = game
                        .expedition
                        .foe
                        .verified
                        .get(*row)
                        .copied()
                        .unwrap_or(false);
                    if !verified {
                        els.push((El::VerifyRow(*row as u8), geom::verify_btn(pos)));
                    }
                }
            }
            layout_seal(&mut els, game);
        }
        Screen::Floor3Foe => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.push((El::ResetChamber, rects::RESET_BTN));
            els.push((El::EditorOpen, geom::editor_open()));
            if !game.expedition.floor3.foe.slate_taken {
                els.push((El::F3SlateTake, geom::f3_slate_take()));
            } else {
                for entry in 0..content::LOG_SLATE.len() {
                    els.push((El::F3SlateEntry(entry as u8), geom::f3_slate_entry(entry)));
                }
                if !game.expedition.floor3.foe.slate_done {
                    els.push((El::F3Reconcile, geom::f3_reconcile()));
                }
                els.push((El::F3Stamp, geom::f3_stamp()));
                els.push((El::F3Rite, geom::f3_rite_field()));
                els.push((El::F3Lantern(0), geom::f3_lantern(0)));
                els.push((El::F3Lantern(1), geom::f3_lantern(1)));
            }
            layout_seal(&mut els, game);
        }
        Screen::Floor4Foe => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.push((El::ResetChamber, rects::RESET_BTN));
            if !game.expedition.floor4.foe.book_taken {
                els.push((El::F4BookTake, geom::f4_book_take()));
            } else {
                for entry in 0..content::DIMENSION_BOOK.len() {
                    els.push((El::F4Measure(entry as u8), geom::f4_measure_btn(entry)));
                    if !game.expedition.floor4.foe.exhibited[entry] {
                        els.push((El::F4Exhibit(entry as u8), geom::f4_exhibit_btn(entry)));
                    }
                }
                for stone in 0..content::RECUT_FOREIGN.len() {
                    els.push((El::F4ForeignSeat(stone as u8), geom::f4_foreign_row(stone)));
                }
                els.push((El::F4ForeignProve, geom::f4_foreign_prove()));
                els.push((El::F4ForeignReset, geom::f4_foreign_reset()));
                for stone in 0..content::RECUT_FREE.len() {
                    els.push((El::F4FreeSeat(stone as u8), geom::f4_free_row(stone)));
                }
                els.push((El::F4FreeProve, geom::f4_free_prove()));
                els.push((El::F4FreeReset, geom::f4_free_reset()));
            }
            layout_seal(&mut els, game);
        }

        Screen::Floor5Foe => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.push((El::ResetChamber, rects::RESET_BTN));
            for exhibit in 0..content::FOE5_EXHIBITS.len() {
                els.push((
                    El::F5Exhibit(exhibit as u8),
                    geom::f5foe_exhibit_btn(exhibit),
                ));
            }
            for case in 0..content::FOE5_CASES.len() {
                els.push((El::F5Case(case as u8), geom::f5foe_case_btn(case)));
            }
            for line in 0..content::FOE5_CARD.len() {
                els.push((El::F5FoeCard(line as u8), geom::f5foe_card_btn(line)));
            }
            layout_seal(&mut els, game);
        }
        Screen::Floor6Foe => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.push((El::ResetChamber, rects::RESET_BTN));
            for exhibit in 0..content::FOE6_EXHIBIT_NAMES.len() {
                els.push((
                    El::F6Exhibit(exhibit as u8),
                    geom::f6foe_exhibit_btn(exhibit),
                ));
            }
            for case in 0..content::FOE6_CASES.len() {
                els.push((El::F6Loom(case as u8), geom::f6foe_case_btn(case)));
            }
            for line in 0..content::FOE6_CARD.len() {
                els.push((El::F6FoeCard(line as u8), geom::f6foe_card_btn(line)));
            }
            layout_seal(&mut els, game);
        }

        Screen::Floor9Foe => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.extend(
                floor9_foe_controls(game)
                    .into_iter()
                    .map(|(e, r, _)| (e, r)),
            );
            layout_seal(&mut els, game);
        }
        Screen::Floor10Foe => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.extend(
                floor10_foe_controls(game)
                    .into_iter()
                    .map(|(e, r, _)| (e, r)),
            );
            layout_seal(&mut els, game);
        }
        Screen::Floor11Foe => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.extend(
                floor11_foe_controls(game)
                    .into_iter()
                    .map(|(e, r, _)| (e, r)),
            );
            layout_seal(&mut els, game);
        }
        Screen::Floor12Foe => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.extend(
                floor12_foe_controls(game)
                    .into_iter()
                    .map(|(e, r, _)| (e, r)),
            );
            layout_seal(&mut els, game);
        }
        Screen::Floor8Foe => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.extend(
                floor8_foe_controls(game)
                    .into_iter()
                    .map(|(el, rect, _)| (el, rect)),
            );
            layout_seal(&mut els, game);
        }
        Screen::Floor7Foe => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.push((El::ResetChamber, rects::RESET_BTN));
            for exhibit in 0..content::FOE7_EXHIBITS.len() {
                els.push((
                    El::F7Exhibit(exhibit as u8),
                    geom::f7foe_exhibit_btn(exhibit),
                ));
            }
            for edge in 0..content::FOE7_EDGES.len() {
                els.push((El::F7FoeEdge(edge as u8), geom::f7foe_edge_row(edge)));
            }
            for load in 0..content::FOE7_LOADS.len() {
                els.push((El::F7Load(load as u8), geom::f7foe_load_row(load)));
            }
            els.push((El::F7Pressure, geom::f7foe_pressure_btn()));
            for claimable in 0..content::FOE7_CLAIMABLES.len() {
                els.push((
                    El::F7OrderCycle(claimable as u8),
                    geom::f7foe_order_btn(claimable),
                ));
            }
            layout_seal(&mut els, game);
        }

        Screen::Floor2Foe => {
            els.push((El::Desk, geom::desk()));
            els.push((El::Stone, geom::stone()));
            els.push((El::ResetChamber, rects::RESET_BTN));
            els.push((El::EditorOpen, geom::editor_open()));
            if game.expedition.floor2.foe.audit_taken {
                for row in 0..content::FOE_ADMISSIONS.len() {
                    els.push((El::F2FoeName(row as u8), geom::f2foe_row(row)));
                    let exhibited = game
                        .expedition
                        .floor2
                        .foe
                        .audit_exhibited
                        .get(row)
                        .copied()
                        .unwrap_or(false);
                    if !exhibited {
                        els.push((El::F2FoeExhibit(row as u8), geom::f2foe_exhibit_btn(row)));
                    }
                }
                els.push((El::F2FoeCalibrate, geom::f2foe_calibrate()));
            }
            layout_seal(&mut els, game);
        }
        Screen::Title => {}
    }
    // While an overlay stands open, it owns input entirely: the
    // layout for hit-testing and focus is the overlay's alone.
    let mut over: Vec<(El, Rect)> = Vec::new();
    match game.overlay {
        Overlay::None => return els,
        Overlay::Reading(kind) => {
            over.push((El::ReadingScale, rects::READING_SCALE));
            over.push((El::OverlayClose, rects::OVERLAY_CLOSE));
            if kind == ReadingKind::Hint && game.hint_showing < 4 {
                over.push((El::HintDeeper, rects::HINT_DEEPER));
            }
        }
        Overlay::Map => {
            over.push((El::OverlayClose, rects::MAP_CLOSE));
        }
        Overlay::Log | Overlay::Codex | Overlay::GateRecord => {
            over.push((El::OverlayClose, rects::OVERLAY_CLOSE));
        }
        Overlay::Menu => {
            // The pop-up menu carries everything the cream
            // header band, bottom bar and guide plate carried:
            // the ways on (the old header tabs, as rows), the
            // screen's verbs (the old bottom-bar chips — the
            // map verb rides the Map row), and Close. Nothing
            // beneath it is laid out, so nothing beneath it can
            // be clicked (S8's rule).
            let hub_strip = game.screen == Screen::Hub;
            for (index, el) in menu_items(game).into_iter().enumerate() {
                let rect = if hub_strip {
                    rects::menu_strip(index)
                } else {
                    rects::menu_row(index)
                };
                over.push((el, rect));
            }
        }
        Overlay::Pause => {
            for index in 0..3 {
                over.push((El::Setting(index), rects::setting(index)));
            }
            over.push((El::Export, rects::setting(3)));
            over.push((El::Import, rects::setting(4)));
            over.push((El::Resume, rects::setting(5)));
        }
        Overlay::Editor => {
            over.push((El::EditorArea, rects::EDITOR_AREA));
            if game.fight_edit().is_some() {
                over.push((El::FileSnippet, rects::RUN_GATE));
            } else {
                over.push((El::RunGate, rects::RUN_GATE));
            }
            over.push((El::ResetProof, rects::RESET_PROOF));
            over.push((El::GateRecordBtn, rects::GATE_RECORD_BTN));
            over.push((El::OverlayClose, rects::EDITOR_CLOSE));
        }
    }
    over
}

/// The battle scene's elements (chamber battle programme
/// v2.1, PROGRAMME.md §13): the monster and party figures
/// (targets), and each character's four actions, at battle
/// scene geometry.
fn layout_battle_panel(els: &mut Vec<(El, Rect)>, game: &Game) {
    let Some(encounter) = game.expedition.battle_state(1, 0) else {
        return;
    };
    let Some(def) = content::chamber_encounter(1, 0) else {
        return;
    };
    for index in 0..def.monsters.len() {
        if encounter.monsters[index] > 0 {
            els.push((El::BattleTarget(index as u8), geom::battle_monster(index)));
        }
    }
    for actor in 0..crate::state::PARTY_SIZE {
        els.push((El::BattleAlly(actor as u8), geom::battle_party(actor)));
        for kind in 0..4u8 {
            els.push((
                El::BattleAction(actor as u8, kind),
                geom::battle_action(actor, kind as usize),
            ));
        }
    }
}

/// The cleared room's stations (chamber battle programme):
/// Floor 1 Chamber 1's panel elements, at room geometry —
/// the same elements the panel carried, stood in the room.
fn layout_case_panel(els: &mut Vec<(El, Rect)>, game: &Game) {
    // The proof band itself carries no element — as on the
    // panel it replaces, the band states and the Prove verb
    // (its chip in the verb bar) files.
    els.push((El::PanelTab(0), geom::case_tab(0)));
    els.push((El::PanelTab(1), geom::case_tab(1)));
    if game.c1_view == 0 {
        for item in 0..content::PACK_ITEMS.len() {
            for porter in 0..content::PORTERS.len() {
                els.push((
                    El::HolderToggle(item as u8, porter as u8),
                    geom::case_holder_btn(item, porter),
                ));
            }
        }
    } else {
        for choice in 0..content::TOLL_CANDIDATES.len() {
            els.push((El::TollChoice(choice as u8), geom::case_toll_btn(choice)));
        }
    }
}

/// The pilot case's seal elements, at room geometry.
fn layout_case_seal(els: &mut Vec<(El, Rect)>, game: &Game) {
    els.push((El::Seal, geom::case_seal()));
    if game.armed == Some(ArmedFor::Chamber(0)) {
        els.push((El::SealConfirm, geom::case_seal_confirm()));
        els.push((El::SealCancel, geom::case_seal_cancel()));
    }
}

/// The seal elements for the current screen, when relevant.
fn layout_seal(els: &mut Vec<(El, Rect)>, game: &Game) {
    let armed = match game.screen {
        Screen::Chamber(index) => game.armed == Some(ArmedFor::Chamber(index)),
        Screen::Floor2Chamber(index) => game.armed == Some(ArmedFor::Floor2Chamber(index)),
        Screen::Floor3Chamber(index) => game.armed == Some(ArmedFor::Floor3Chamber(index)),
        Screen::Floor4Chamber(index) => game.armed == Some(ArmedFor::Floor4Chamber(index)),
        Screen::Floor5Chamber(index) => game.armed == Some(ArmedFor::Floor5Chamber(index)),
        Screen::Floor6Chamber(index) => game.armed == Some(ArmedFor::Floor6Chamber(index)),
        Screen::Floor7Chamber(index) => game.armed == Some(ArmedFor::Floor7Chamber(index)),
        Screen::Floor8Chamber(index) => game.armed == Some(ArmedFor::Floor8Chamber(index)),
        Screen::Floor9Chamber(index) => game.armed == Some(ArmedFor::Floor9Chamber(index)),
        Screen::Floor10Chamber(index) => game.armed == Some(ArmedFor::Floor10Chamber(index)),
        Screen::Floor11Chamber(index) => game.armed == Some(ArmedFor::Floor11Chamber(index)),
        Screen::Floor12Chamber(index) => game.armed == Some(ArmedFor::Floor12Chamber(index)),
        Screen::Foe => game.expedition.foe.strike == StrikePhase::Armed,
        Screen::Floor2Foe => game.expedition.floor2.foe.strike == StrikePhase::Armed,
        Screen::Floor3Foe => game.expedition.floor3.foe.strike == StrikePhase::Armed,
        Screen::Floor4Foe => game.expedition.floor4.foe.strike == StrikePhase::Armed,
        Screen::Floor5Foe => game.expedition.floor5.foe.strike == StrikePhase::Armed,
        Screen::Floor6Foe => game.expedition.floor6.foe.strike == StrikePhase::Armed,
        Screen::Floor9Foe => game.expedition.floor9.foe.strike == StrikePhase::Armed,
        Screen::Floor10Foe => game.expedition.floor10.foe.strike == StrikePhase::Armed,
        Screen::Floor11Foe => game.expedition.floor11.foe.strike == StrikePhase::Armed,
        Screen::Floor12Foe => game.expedition.floor12.foe.strike == StrikePhase::Armed,
        Screen::Floor8Foe => game.expedition.floor8.foe.strike == StrikePhase::Armed,
        Screen::Floor7Foe => game.expedition.floor7.foe.strike == StrikePhase::Armed,
        _ => false,
    };
    els.push((El::Seal, rects::SEAL));
    if armed {
        els.push((El::SealConfirm, rects::SEAL_CONFIRM));
        els.push((El::SealCancel, rects::SEAL_CANCEL));
    }
}

/// The Floor 6 chambers' panel elements: the watch; each
/// chamber's own controls land with its step.
fn layout_floor6_chamber_panel(els: &mut Vec<(El, Rect)>, game: &Game, chamber: usize) {
    let _ = game;
    els.push((El::F6Watch, geom::f2_watch()));
    match chamber {
        0 => {
            for op in 0..6 {
                els.push((El::F6DayOp(op as u8), geom::f6_op_row(op)));
            }
        }
        1 => {
            for call in 0..5 {
                els.push((El::F6BrazierCall(call as u8), geom::f6_op_row(call)));
            }
        }
        2 => {
            for claim in 0..4 {
                els.push((El::F6Annotate(claim as u8), geom::f6_op_row(claim)));
            }
            els.push((El::F6BoundDown, geom::f6_op_row(4)));
            els.push((El::F6BoundUp, geom::f6_op_row(5)));
            els.push((El::F6SpinRun, geom::f6_op_row(6)));
        }
        3 => {
            for class in 0..3 {
                els.push((El::F6CensusCycle(class as u8), geom::f6_op_row(class)));
            }
            els.push((El::F6CensusSubmit, geom::f6_op_row(3)));
        }
        4 => {
            for datum in 0..3 {
                els.push((El::F6Choose(datum as u8), geom::f6_datum_row(datum)));
                els.push((El::F6Invariant(datum as u8), geom::f6_sentence_btn(datum)));
            }
        }
        _ => {}
    }
}

/// The Floor 7 chambers' panel elements: the watch; each
/// chamber's own controls land with its step.
pub fn floor8_foe_controls(game: &Game) -> Vec<(El, Rect, String)> {
    use HourAction::*;
    let f = &game.expedition.floor8.foe;
    let mut controls = vec![(
        El::F8Return,
        geom::floor8_return(),
        "Return to the Stillroom".into(),
    )];
    for (i, title) in ["Evidence", "Roster gate", "Typed repair"]
        .iter()
        .enumerate()
    {
        controls.push((
            El::F8Foe(Page(i as u8)),
            Rect::new(380.0 + i as f32 * 128.0, 100.0, 120.0, 36.0),
            title.to_string(),
        ));
    }
    let mut row = |action, y, label: String| {
        controls.push((El::F8Foe(action), Rect::new(380.0, y, 376.0, 36.0), label))
    };
    match f.page {
        0 => {
            for (i, name) in content::HOUR_EXHIBITS.iter().enumerate() {
                row(
                    Exhibit(i as u8),
                    154.0 + i as f32 * 44.0,
                    format!(
                        "{}: {} {}",
                        i + 1,
                        name,
                        if f.exhibits[i] { "SEEN" } else { "" }
                    ),
                );
            }
            row(
                Pressure,
                286.0,
                format!("Hear misleading stale bell {}/3", f.pressure),
            );
        }
        1 => {
            for (i, title) in content::HOUR_ROSTERS.iter().enumerate() {
                row(
                    Select(i as u8),
                    144.0 + i as f32 * 40.0,
                    format!("{} · {} events walked", title, f.predictions[i].len()),
                );
            }
            row(
                Read,
                310.0,
                "Read next computed event (seal + generation)".into(),
            );
            row(
                Identify,
                354.0,
                "Name selected roster as unsequenced".into(),
            );
            row(
                Policy,
                398.0,
                format!("Demonstrate panic / shutdown: {}", f.policy_seen),
            );
        }
        _ => {
            for i in 0..3 {
                row(
                    Card(i as u8),
                    154.0 + i as f32 * 44.0,
                    content::HOUR_CARD[i][usize::from(f.card_lines[i]).min(2)].into(),
                );
            }
            row(
                SignalSeal,
                286.0,
                format!(
                    "Signal seal: {}",
                    if f.signal_seal == 1 {
                        "living errand"
                    } else {
                        "previous watch"
                    }
                ),
            );
            row(
                SignalGeneration,
                330.0,
                format!(
                    "Signal generation: {} (read living provenance)",
                    f.signal_generation
                ),
            );
        }
    }
    if f.page == 1 {
        for kind in 1..=9 {
            let i = kind - 1;
            controls.push((
                El::F8Foe(Predict(kind)),
                Rect::new(
                    380.0 + f32::from(i % 3) * 128.0,
                    450.0 + f32::from(i / 3) * 40.0,
                    120.0,
                    32.0,
                ),
                content::F8_EVENT_KINDS[usize::from(kind)].into(),
            ));
        }
    }
    controls
}

pub fn floor8_controls(game: &Game, chamber: usize) -> Vec<(El, Rect, String)> {
    if chamber == 4 {
        let names = [
            "unentered",
            "completed",
            "cancelled + cleanup",
            "running by name",
        ];
        let mut controls = Vec::new();
        for (i, &state) in game.expedition.floor8.chambers[4]
            .work
            .ledger
            .iter()
            .enumerate()
        {
            let y = 154.0 + i as f32 * 44.0;
            controls.push((
                El::F8Ledger(i as u8),
                Rect::new(380.0, y, 278.0, 36.0),
                format!(
                    "Line {}: {}",
                    i + 1,
                    names.get(usize::from(state)).unwrap_or(&"invalid")
                ),
            ));
            controls.push((
                El::F8LedgerRead(i as u8),
                Rect::new(666.0, y, 94.0, 36.0),
                format!("Read {}", i + 1),
            ));
        }
        return controls;
    }
    if chamber == 3 {
        let mut controls: Vec<_> = game.expedition.floor8.chambers[3]
            .work
            .roster
            .iter()
            .enumerate()
            .map(|(i, &kind)| {
                (
                    El::F8Predict(i as u8),
                    Rect::new(
                        380.0 + (i % 2) as f32 * 194.0,
                        154.0 + (i / 2) as f32 * 44.0,
                        140.0,
                        36.0,
                    ),
                    format!(
                        "{}: {}",
                        i + 1,
                        content::F8_EVENT_KINDS
                            .get(usize::from(kind))
                            .unwrap_or(&"invalid")
                    ),
                )
            })
            .collect();
        for i in 0..12 {
            controls.push((
                El::F8ReadEvent(i),
                Rect::new(
                    524.0 + f32::from(i % 2) * 194.0,
                    154.0 + f32::from(i / 2) * 44.0,
                    42.0,
                    36.0,
                ),
                "Read".into(),
            ));
        }
        controls.push((
            El::F8Judge,
            Rect::new(380.0, 452.0, 380.0, 32.0),
            "Judge all twelve events".into(),
        ));
        return controls;
    }
    let labels = match chamber {
        0 => vec![
            (El::F8Poll(1), "Poll: Pending"),
            (El::F8Poll(2), "Poll: Ready"),
            (El::F8Ring, "Ring at completion"),
        ],
        1 => vec![
            (El::F8Move, "Move referent / pinned handle"),
            (El::F8Pin, "Pin the referent"),
        ],
        2 => vec![
            (El::F8Part(1), "Fit counter"),
            (El::F8Part(2), "Fit errand name"),
            (El::F8Part(3), "Fit generation stamp"),
            (El::F8Part(4), "Fit wake face"),
            (El::F8Trial, "Walk sleep trial"),
        ],
        _ => vec![],
    };
    labels
        .into_iter()
        .enumerate()
        .map(|(i, (el, label))| {
            (
                el,
                Rect::new(380.0, 154.0 + i as f32 * 44.0, 380.0, 36.0),
                label.into(),
            )
        })
        .collect()
}

fn layout_floor8_chamber_panel(els: &mut Vec<(El, Rect)>, game: &Game, chamber: usize) {
    els.push((El::F8Return, geom::floor8_return()));
    els.push((El::F8Watch, Rect::new(380.0, 100.0, 300.0, 36.0)));
    els.extend(
        floor8_controls(game, chamber)
            .into_iter()
            .map(|(el, rect, _)| (el, rect)),
    );
}

fn layout_floor7_chamber_panel(els: &mut Vec<(El, Rect)>, game: &Game, chamber: usize) {
    let _ = game;
    els.push((El::F7Watch, geom::f2_watch()));
    match chamber {
        0 => {
            for thread in 0..6 {
                els.push((El::F7JoinCycle(thread as u8), geom::f7_op_row(thread)));
            }
            els.push((El::F7ScopeJudge, geom::f7_judge_btn()));
        }
        1 => {
            for tool in 0..6 {
                els.push((El::F7SealCycle(tool as u8), geom::f7_tool_row(tool)));
            }
            els.push((El::F7SealJudge, geom::f7_judge_btn()));
        }
        2 => {
            for edge in 0..5 {
                els.push((El::F7EdgeToggle(edge as u8), geom::f7_op_row(edge)));
            }
            els.push((El::F7WeakCycle, geom::f7_op_row(5)));
            els.push((El::F7StaleWitness, geom::f7_stale_btn()));
            els.push((El::F7WallGrade, geom::f7_judge_btn()));
        }
        3 => {
            for step in 0..8 {
                els.push((El::F7PredictCycle(step as u8), geom::f7_step_row(step)));
            }
            els.push((El::F7ArcJudge, geom::f7_arc_judge_btn()));
        }
        4 => {
            for history in 0..6 {
                els.push((
                    El::F7VerdictCycle(history as u8),
                    geom::f7_step_row(history),
                ));
            }
            els.push((El::F7WitnessCycle, geom::f7_step_row(6)));
        }
        _ => {}
    }
}

/// The Floor 5 chambers' panel elements: the watch; each
/// chamber's own controls land with its step.
fn layout_floor5_chamber_panel(els: &mut Vec<(El, Rect)>, game: &Game, chamber: usize) {
    els.push((El::F5Watch, geom::f2_watch()));
    if chamber == 0 {
        for step in 0..content::STEP_CARDS.len() {
            els.push((El::F5Card(step as u8), geom::f5_card_row(step)));
        }
        els.push((El::F5Walk, geom::f5_walk_btn()));
        els.push((El::F5RefuseStep, geom::f5_refuse_btn()));
    }
    if chamber == 1 {
        for index in 0..content::TENANCIES.len() {
            els.push((El::F5Placard(index as u8), geom::f5_placard_row(index)));
            let work = &game.expedition.floor5.chambers[1].work;
            if work.judged && puzzles::tenancy_missed(&work.predictions, index) {
                els.push((El::F5Annotate(index as u8), geom::f5_annotate_row(index)));
            }
        }
        els.push((El::F5Judge, geom::f5_judge_btn()));
    }
    if chamber == 2 {
        for tool in 0..content::CARD_TOOLS.len() {
            for line in 0..3 {
                els.push((
                    El::F5CardLine(tool as u8, line as u8),
                    geom::f5_cardline_row(tool, line),
                ));
            }
        }
    }
    if chamber == 4 {
        for station in 0..6 {
            els.push((El::F5Verdict(station as u8), geom::f5_station_row(station)));
            els.push((El::F5Lens(station as u8), geom::f5_lens_btn(station)));
            let work = &game.expedition.floor5.chambers[4].work;
            if work.verdicts[station] == 2 && crate::content::STATIONS[station].fault.is_some() {
                els.push((El::F5FixCard(station as u8), geom::f5_fix_btn(station)));
            }
        }
    }
    if chamber == 3 {
        els.push((El::F5SplitDown, geom::f5_split_down()));
        els.push((El::F5SplitUp, geom::f5_split_up()));
        els.push((El::F5Seam, geom::f5_seam_btn()));
        els.push((El::F5Reach, geom::f5_reach_btn()));
        els.push((El::F5WorkHalves, geom::f5_work_btn()));
        els.push((El::F5DropLeft, geom::f5_drop_left_btn()));
        els.push((El::F5DropRight, geom::f5_drop_right_btn()));
    }
}

/// The Floor 4 chambers' panel elements: the watch, Chamber
/// 1's stone rows, steppers, line drop, and annotation;
/// Chamber 2's seat rows and the wall's reset.
fn layout_floor4_chamber_panel(els: &mut Vec<(El, Rect)>, game: &Game, chamber: usize) {
    let _ = game;
    els.push((El::F4Watch, geom::f2_watch()));
    if chamber == 0 {
        for stone in 0..content::BENCH_STONES.len() {
            els.push((El::F4Stone(stone as u8), geom::f4_stone_row(stone)));
        }
        els.push((El::F4SizeDown, geom::f4_size_down()));
        els.push((El::F4SizeUp, geom::f4_size_up()));
        els.push((El::F4AlignDown, geom::f4_align_down()));
        els.push((El::F4AlignUp, geom::f4_align_up()));
        els.push((El::F4DropLine, geom::f4_drop_line()));
        els.push((El::F4Annotate, geom::f4_annotate()));
    }
    if chamber == 1 {
        for stone in 0..content::WALL_STONES.len() {
            els.push((El::F4Seat(stone as u8), geom::f4_seat_row(stone)));
        }
        els.push((El::F4WallReset, geom::f4_wall_reset()));
    }
}

/// Floor 4 Chambers 3–4 panel elements: the crests' cuts
/// and proofs; the treaty tray, the line, the amendment.
fn layout_floor4_chamber34(els: &mut Vec<(El, Rect)>, chamber: usize) {
    if chamber == 2 {
        for crest in 0..3u8 {
            els.push((El::F4Crest(crest), geom::f4_crest_row(crest as usize)));
            els.push((
                El::F4CrestProve(crest),
                geom::f4_crest_prove(crest as usize),
            ));
        }
    }
    if chamber == 3 {
        for stone in 0..5u8 {
            els.push((El::F4TreatySeat(stone), geom::f4_treaty_row(stone as usize)));
        }
        els.push((El::F4PromiseDown, geom::f4_size_down()));
        els.push((El::F4PromiseUp, geom::f4_size_up()));
        els.push((El::F4TreatyProve, geom::f4_treaty_prove()));
        els.push((El::F4TreatyReset, geom::f4_treaty_reset()));
    }
}

/// Floor 4 Chamber 5 panel elements: the hollow stones'
/// fillings, tags, and readings; the blank's cells and use.
fn layout_floor4_chamber5(els: &mut Vec<(El, Rect)>, chamber: usize) {
    if chamber == 4 {
        for stone in 0..2u8 {
            els.push((El::F4Fill(stone), geom::f4_fill_btn(stone as usize)));
            els.push((El::F4Tag(stone), geom::f4_tag_btn(stone as usize)));
            els.push((El::F4Read(stone), geom::f4_read_btn(stone as usize)));
        }
        for cell in 0..4u8 {
            els.push((El::F4Cell(cell), geom::f4_cell(cell as usize)));
        }
        els.push((El::F4UseBlank, geom::f4_use_blank()));
    }
}

/// The Floor 3 chambers' panel elements: the watch, Chamber 1's
/// four pair buttons, Chamber 2's three station buttons.
fn layout_floor3_chamber_panel(els: &mut Vec<(El, Rect)>, game: &Game, chamber: usize) {
    let _ = game;
    els.push((El::F3Watch, geom::f2_watch()));
    if chamber == 0 {
        for report in 0..content::FAILURE_REPORTS.len() {
            els.push((El::F3Pair(report as u8), geom::f3_pair(report)));
        }
    }
    if chamber == 1 {
        for slot in 0..3 {
            els.push((El::F3Station(slot as u8), geom::f3_station(slot)));
        }
    }
    if chamber == 2 {
        for case in 0..content::SHOUT_CASES.len() {
            els.push((El::F3Shout(case as u8), geom::f3_shout(case)));
            els.push((El::F3Invariant(case as u8), geom::f3_invariant(case)));
        }
    }
    if chamber == 3 {
        for slip in 0..content::REQUEST_SLIPS.len() {
            for action in 0..3 {
                els.push((
                    El::F3Slip(slip as u8, action as u8),
                    geom::f3_slip(slip, action),
                ));
            }
        }
    }
    if chamber == 4 {
        for item in 0..content::INSPECTION_ITEMS.len() {
            els.push((El::F3Check(item as u8), geom::f3_check(item)));
        }
        els.push((El::F3NaReason, geom::f3_na_reason()));
        els.push((El::F3Msrv, geom::f3_msrv()));
        els.push((El::F3Rite, geom::f3_rite_field()));
    }
}

/// The Floor 3 chamber facet lines for the Examine verb.
const F3_EXAMINE_TEXTS: [&str; 5] = [
    "The Named Failures desk: four reports on the wall, five pairs \
     on the desk, and the great bin chalked BROKEN standing fuller \
     than every named door together.",
    "The Conveyor: gear, gear, spring, a cracked gear, spring, \
     cam, cam, bell — and three stations between the belt and \
     the office.",
    "The Audit of Shouts: a soundproof booth, a ledger of four \
     shouts, and two chairs — one for the failures a traveller \
     can cause, one for the ones only the house can.",
    "The Sealed Request: a press, a wax pot, and three slips on \
     a rail that runs unaddressed, addressed, bodied, sealed — \
     and nowhere else.",
    "The Inspection: the Guidelines wall and the Hoard open under \
     audit. This desk is not open yet.",
];
/// The Floor 2 chamber panels' elements. Chamber 1: the watch
/// button, the three charter candidates, and the two bodies the
/// blind run may be named as. Chamber 2: one sigil toggle per
/// sigil per stable service. Chamber 3: the run button, the three
/// errands, and the two kennels of the finding. Chamber 4: the
/// drive button and the bar-naming chips. Chamber 5: the two
/// panel tabs, the three routes, and the collision readings.
fn layout_floor2_chamber_panel(els: &mut Vec<(El, Rect)>, game: &Game, chamber: usize) {
    let _ = game;
    if chamber == 0 {
        els.push((El::F2Watch, geom::f2_watch()));
        for choice in 0..content::CHARTER_CANDIDATES.len() {
            els.push((El::F2Charter(choice as u8), geom::f2_charter(choice)));
        }
        for choice in 0..content::TRICK_PERFORMERS.len() {
            els.push((El::F2RunChoice(choice as u8), geom::f2_run(choice)));
        }
    }
    if chamber == 1 {
        for service in 0..content::STABLE_SERVICES.len() {
            for sigil in 0..content::STABLE_SIGILS.len() {
                els.push((
                    El::F2BoundToggle(service as u8, sigil as u8),
                    geom::f2_bound(service, sigil),
                ));
            }
        }
    }
    if chamber == 2 {
        els.push((El::F2RunDeliveries, geom::f2_run_deliveries()));
        for errand in 0..content::ERRANDS.len() {
            els.push((El::F2Errand(errand as u8), geom::f2_errand(errand)));
        }
        for kennel in 0..content::KENNELS.len() {
            els.push((El::F2Kennel(kennel as u8), geom::f2_kennel(kennel)));
        }
    }
    if chamber == 3 {
        els.push((El::F2DriveRound, geom::f2_drive()));
        let barred = content::REGISTRY_BEASTS
            .iter()
            .filter(|entry| !entry.passes)
            .count();
        for slot in 0..barred {
            for label in 0..content::BAR_REASON_LABELS.len() {
                els.push((
                    El::F2BarLabel(slot as u8, label as u8),
                    geom::f2_bar(slot, label),
                ));
            }
        }
    }
    if chamber == 4 {
        els.push((El::F2PanelTab(0), geom::panel_tab(0)));
        els.push((El::F2PanelTab(1), geom::panel_tab(1)));
        for route in 0..content::COLLAR_ROUTES.len() {
            els.push((El::F2Route(route as u8), geom::f2_route(route)));
        }
        for reading in 0..content::COLLISION_READINGS.len() {
            els.push((El::F2Reading(reading as u8), geom::f2_reading(reading)));
        }
    }
}

/// The per-chamber panel elements.
fn layout_chamber_panel(els: &mut Vec<(El, Rect)>, game: &Game, chamber: usize) {
    let work = &game.expedition.chambers[chamber].work;
    match chamber {
        0 => {
            els.push((El::PanelTab(0), geom::panel_tab(0)));
            els.push((El::PanelTab(1), geom::panel_tab(1)));
            if game.c1_view == 0 {
                for item in 0..content::PACK_ITEMS.len() {
                    for porter in 0..3 {
                        els.push((
                            El::HolderToggle(item as u8, porter as u8),
                            geom::holder_btn(item, porter),
                        ));
                    }
                }
            } else {
                for choice in 0..content::TOLL_CANDIDATES.len() {
                    els.push((El::TollChoice(choice as u8), geom::toll_btn(choice)));
                }
            }
        }
        1 => {
            for person in 0..content::READERS.len() {
                els.push((El::PickToggle(person as u8), geom::pick_btn(person)));
            }
        }
        2 => {
            for lease in 0..3 {
                for field in 0..2 {
                    els.push((
                        El::LeaseStep(lease as u8, field as u8, -1),
                        geom::lease_step(lease, field, -1),
                    ));
                    els.push((
                        El::LeaseStep(lease as u8, field as u8, 1),
                        geom::lease_step(lease, field, 1),
                    ));
                }
            }
        }
        3 => {
            els.push((El::RunDelivery, geom::run_btn()));
            els.push((El::CommitToggle, geom::commit_btn()));
            for record in 0..work.records.len() {
                els.push((El::RecordCard(record as u8), geom::record_card(record)));
            }
            els.push((El::ProofSlot(0), rects::SLOT));
            els.push((El::ProofSlot(1), rects::SLOT2));
        }
        4 => {
            els.push((El::PagePrev, geom::page_prev()));
            els.push((El::PageNext, geom::page_next()));
            let page = game.c5_page as usize;
            for local in 0..4 {
                let global = page * 4 + local;
                if global < content::PLACARDS.len() {
                    els.push((El::JudgeToggle(global as u8), geom::judge_btn(local)));
                }
            }
        }
        _ => {}
    }
}

/// The element at a point, topmost first.
pub fn hit_test(game: &Game, x: f32, y: f32) -> Option<El> {
    layout(game)
        .iter()
        .rev()
        .find(|(_, rect)| rect.contains(x, y))
        .map(|(el, _)| *el)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor_game() -> Game {
        let mut game = Game::new();
        game.begin();
        game.io = None; // the shell drains the begin-autosave at once
        game.screen = Screen::Foe;
        game.overlay = Overlay::Editor;
        game.expedition.editor_code = "line one\nline two\nline three\nline four\n".to_string();
        game.editor_cursor = 0;
        game
    }

    /// A passing gate report for the combat playthrough.
    fn passing_gate_report() -> GateReport {
        GateReport {
            tests_passed: true,
            tests_run: 12,
            tests_failed: 0,
            clippy_passed: true,
            fmt_checked: false,
            fmt_passed: false,
            timed_out: false,
            summary: "The gate stood open.".to_string(),
            detail: String::new(),
        }
    }

    /// Validation (D-1535 Rung 1): the scripted Dynamic Floor 1
    /// playthrough — beats on the FOE screen, the tick clock
    /// frozen across the whole gate run, the verdict breaking
    /// the ward, and the standing seal felling the Hoard.
    #[test]
    fn dynamic_f1_playthrough_breaks_and_fells_the_hoard() {
        let mut game = Game::new();
        game.begin();
        game.io = None;
        game.expedition.foe_enumerate();
        let double = crate::puzzles::foe_double_row().expect("double row");
        game.expedition.foe_exhibit_row(double).expect("exhibit");
        for row in crate::puzzles::foe_uncopiable_rows() {
            game.expedition.foe_verify_row(row).expect("verify");
        }
        assert_eq!(game.expedition.foe.state, FoeState::Exposed);
        game.screen = Screen::Foe;
        game.expedition.editor_code = "pub fn hoard() {}".to_string();
        // Three beats of thinking: ticks pass, the Sitter waits.
        game.update(1.5);
        let snap = game.fight_snapshot(1).expect("snapshot");
        assert_eq!(snap.tick, 3);
        assert_eq!(snap.poise, crate::combat::POISE_MAX);
        assert_eq!(snap.advance, 0, "the Sitter never advances");
        // File the gate: the filing cost lands, then the clock
        // freezes for the whole run — thirty seconds of display
        // time cost zero ticks, whatever the machine's speed.
        game.activate(El::RunGate);
        assert!(game.gate_running);
        game.io = None;
        assert_eq!(game.fight_snapshot(1).expect("s").tick, 3 + 5);
        game.update(30.0);
        assert_eq!(
            game.fight_snapshot(1).expect("s").tick,
            3 + 5,
            "the clock is frozen while the gate runs"
        );
        // The verdict: a clean, unhinted pass strikes at the cap
        // and breaks the Sitter's ward outright.
        game.on_gate_result(passing_gate_report());
        let snap = game.fight_snapshot(1).expect("snapshot");
        assert!(snap.broken);
        assert_eq!(snap.ward, 0);
        // The standing two-step seal fells it.
        game.activate(El::Seal);
        game.activate(El::SealConfirm);
        assert_eq!(game.expedition.foe.state, FoeState::Fallen);
    }

    /// Validation (D-1535 Rung 1): the beat clock's freezes —
    /// the pause overlay stops it, the editor does not (coding
    /// under pressure is the game), and Judged mode never ticks.
    #[test]
    fn dynamic_beats_freeze_by_overlay_and_mode() {
        let mut game = Game::new();
        game.begin();
        game.io = None;
        game.screen = Screen::Foe;
        game.update(1.0);
        assert_eq!(game.fight_snapshot(1).expect("s").tick, 2);
        game.overlay = Overlay::Pause;
        game.update(2.0);
        assert_eq!(
            game.fight_snapshot(1).expect("s").tick,
            2,
            "the pause overlay freezes the clock"
        );
        game.overlay = Overlay::Editor;
        game.update(1.0);
        assert_eq!(
            game.fight_snapshot(1).expect("s").tick,
            4,
            "the editor runs under pressure"
        );
        game.overlay = Overlay::None;
        game.expedition.settings.combat_mode = crate::core::CombatMode::Judged;
        game.update(2.0);
        assert_eq!(
            game.fight_snapshot(1).expect("s").tick,
            4,
            "Judged mode never ticks"
        );
    }

    /// Regression (found by the 2026-11-09 scripted playthrough):
    /// while the editor overlay was open, pointer_up returned
    /// early and NO editor button could ever be pressed — the
    /// FOE's gate was unreachable by mouse or touch.
    #[test]
    fn editor_buttons_answer_the_pointer() {
        let mut game = editor_game();
        let rect = rects::RUN_GATE;
        game.pointer_down(rect.cx(), rect.cy());
        game.pointer_up(rect.cx(), rect.cy());
        assert!(
            matches!(game.io, Some(IoRequest::RunGate { .. })),
            "Run the gate must answer the pointer while the editor is open"
        );
        assert!(game.gate_running);
    }

    /// The other half of that regression: pressing a button must
    /// not also place the editor cursor (the playthrough watched
    /// the cursor drift four lines on the Run-the-gate click).
    #[test]
    fn editor_button_press_keeps_the_cursor() {
        let mut game = editor_game();
        let rect = rects::RUN_GATE;
        game.pointer_down(rect.cx(), rect.cy());
        assert_eq!(
            game.editor_cursor, 0,
            "button press must not place the cursor"
        );
        game.pointer_up(rect.cx(), rect.cy());
        assert_eq!(game.editor_cursor, 0);
    }

    /// Adversarial: clicking the text area places the cursor and
    /// files no request of any kind.
    #[test]
    fn editor_area_click_places_cursor_and_files_nothing() {
        let mut game = editor_game();
        let area = rects::EDITOR_AREA;
        let x = area.x + EDITOR_PAD_X + 4.0;
        let y = area.y + EDITOR_LINE_H * 2.5;
        game.pointer_down(x, y);
        game.pointer_up(x, y);
        assert!(game.io.is_none(), "a text click must not file a request");
        assert!(game.editor_cursor > 0, "the click must place the cursor");
        assert_eq!(game.focus, Some(El::EditorArea));
    }

    /// Floor 2's hub door answers the pointer: the Menagerie's
    /// chamber opens from the grounds.
    #[test]
    fn floor2_foe_door_answers_the_pointer() {
        let mut game = Game::new();
        game.begin();
        game.screen = Screen::Floor2Hub;
        let rect = geom::door_foe2();
        game.pointer_down(rect.cx(), rect.cy());
        game.pointer_up(rect.cx(), rect.cy());
        assert_eq!(game.screen, Screen::Floor2Foe);
    }

    /// The editor at the Menagerie's desk edits the Desk draft,
    /// never the Hoard: the two drafts are separate records.
    #[test]
    fn editor_at_the_desk_edits_the_desk_draft() {
        let mut game = Game::new();
        game.begin();
        game.io = None; // the shell drains the begin-autosave at once
        game.screen = Screen::Floor2Foe;
        game.overlay = Overlay::Editor;
        let hoard_before = game.expedition.editor_code.clone();
        game.editor_insert("x");
        assert_eq!(game.expedition.editor_code, hoard_before);
        assert!(game.expedition.floor2_foe_draft().starts_with('x'));
    }

    /// Step 5 integration: the whole of Floor 2 driven through
    /// the GUI surface itself — layout hit-testing and pointer
    /// presses, the game's own editor, and the real Desk gate
    /// answered through the io slot exactly as the shell answers
    /// it. Fixture: Floor 1's FOE is felled at the state level
    /// first (the way down is barred until the Hoard falls);
    /// everything on Floor 2 itself is played, not set.
    #[test]
    fn floor2_gui_playthrough_fells_the_menagerie() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        fn repair(game: &mut Game, index: usize) {
            click(game, El::Chip(Verb::Prove));
            click(game, El::Seal);
            click(game, El::SealConfirm);
            assert_eq!(
                game.expedition.floor2.chambers[index].state,
                ChamberState::Repaired,
                "chamber {index} repaired through the seal"
            );
            click(game, El::TabFloor);
            click(game, El::DoorFloor2);
        }

        let mut game = Game::new();
        game.begin();
        game.io = None; // the shell drains the begin-autosave at once
        // Fixture: fell Floor 1's FOE at the state level.
        {
            let expedition = &mut game.expedition;
            expedition.foe_enumerate();
            let double = crate::puzzles::foe_double_row().expect("double row");
            expedition.foe_exhibit_row(double).expect("exhibit");
            for row in crate::puzzles::foe_uncopiable_rows() {
                expedition.foe_verify_row(row).expect("verify");
            }
            expedition.foe_mark_gate_passed();
            expedition.foe_arm_strike().expect("arm");
            expedition.foe_confirm_strike("2026-11-10").expect("strike");
        }
        click(&mut game, El::DoorFloor2);
        assert_eq!(game.screen, Screen::Floor2Hub);

        // Chamber 1 — Traits and impls.
        click(&mut game, El::Floor2Door(0));
        click(&mut game, El::F2Watch);
        let charter = (0..content::CHARTER_CANDIDATES.len())
            .find(|choice| crate::puzzles::trick_charter_ok(content::CHARTER_CANDIDATES[*choice]))
            .expect("a true charter");
        click(&mut game, El::F2Charter(charter as u8));
        let runner = (0..content::TRICK_PERFORMERS.len())
            .find(|choice| crate::puzzles::identification_ok(*choice))
            .expect("the blind run named");
        click(&mut game, El::F2RunChoice(runner as u8));
        repair(&mut game, 0);

        // Chamber 2 — Generics and bounds: toggle each service's
        // bound to exactly the sigils its work requires.
        click(&mut game, El::Floor2Door(1));
        for (service, spec) in content::STABLE_SERVICES.iter().enumerate() {
            let current = game.expedition.floor2.chambers[1]
                .work
                .bound_masks
                .get(service)
                .copied()
                .unwrap_or(content::POSTED_BOUND);
            for sigil in 0..content::STABLE_SIGILS.len() {
                let want = spec.required & (1 << sigil) != 0;
                let has = current & (1 << sigil) != 0;
                if want != has {
                    click(&mut game, El::F2BoundToggle(service as u8, sigil as u8));
                }
            }
        }
        repair(&mut game, 1);

        // Chamber 3 — Associated types.
        click(&mut game, El::Floor2Door(2));
        click(&mut game, El::F2RunDeliveries);
        let errand = (0..content::ERRANDS.len())
            .find(|choice| crate::puzzles::errand_choice_ok(*choice))
            .expect("the contorted errand");
        click(&mut game, El::F2Errand(errand as u8));
        let kennel = (0..content::KENNELS.len())
            .find(|kennel| crate::puzzles::kennel_choice_ok(*kennel))
            .expect("the found kennel");
        click(&mut game, El::F2Kennel(kennel as u8));
        repair(&mut game, 2);

        // Chamber 4 — Trait objects and the Wide Door.
        click(&mut game, El::Floor2Door(3));
        click(&mut game, El::F2DriveRound);
        for (slot, label) in [(0u8, 0u8), (1, 1), (2, 2)] {
            click(&mut game, El::F2BarLabel(slot, label));
        }
        repair(&mut game, 3);

        // Chamber 5 — Coherence.
        click(&mut game, El::Floor2Door(4));
        click(&mut game, El::F2Route(1));
        click(&mut game, El::F2Reading(2));
        repair(&mut game, 4);

        // The Herald's letters, acted from the hub strip.
        for letter in 0..content::HERALD_LETTERS.len() {
            click(&mut game, El::F2HeraldAct(letter as u8));
        }
        assert!(
            game.expedition
                .floor2
                .herald_filed
                .iter()
                .all(|filed| *filed)
        );

        // The FOE: the audit, the exhibits, the naming, the
        // brazier calibration.
        click(&mut game, El::DoorFoe2);
        assert_eq!(game.screen, Screen::Floor2Foe);
        click(&mut game, El::Chip(Verb::Enumerate));
        assert!(game.expedition.floor2.foe.audit_taken);
        for row in 0..content::FOE_ADMISSIONS.len() {
            click(&mut game, El::F2FoeExhibit(row as u8));
        }
        let seam = crate::puzzles::foe2_disagreement_row().expect("the seam");
        click(&mut game, El::F2FoeName(seam as u8));
        click(&mut game, El::F2FoeCalibrate);
        assert_eq!(game.expedition.floor2.foe.state, FoeState::Exposed);

        // The Desk, written in the game's own editor and judged
        // by the real gate through the io slot.
        click(&mut game, El::EditorOpen);
        let reference = content::GATE2_SCAFFOLD
            .replacen("todo!()", "beast", 1)
            .replacen("todo!()", "beast", 1)
            .replacen(
                "todo!()",
                "!bound.is_empty() && bound.iter().all(|sigil| sigils.contains(sigil))",
                1,
            );
        game.editor_select_all();
        for ch in reference.chars() {
            let mut buf = [0u8; 4];
            game.editor_insert(ch.encode_utf8(&mut buf));
        }
        click(&mut game, El::RunGate);
        let code = match game.io.take() {
            Some(IoRequest::RunGate { code, floor2, .. }) => {
                assert!(floor2, "the desk files the second gate");
                code
            }
            other => panic!("expected a gate filing, got {other:?}"),
        };
        let scratch = std::env::temp_dir().join("niflheim-step5-playthrough-gate");
        let report = crate::gate::run_gate2(&scratch, &code, &crate::gate::GateLimits::default());
        assert!(report.passed(), "the Desk gate: {}", report.summary);
        game.on_gate_result(report);
        assert!(game.expedition.floor2.foe.gate_record.is_some());
        click(&mut game, El::OverlayClose);

        // The strike, through the seal.
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(game.expedition.floor2.foe.state, FoeState::Fallen);
        assert!(
            game.expedition
                .codex
                .iter()
                .any(|s| s == content::LENS_STONE)
        );
        assert!(
            game.expedition
                .pack
                .iter()
                .any(|s| s == content::PLUGIN_MENAGERIE)
        );
        assert!(game.expedition.floor2_complete());

        // The stairs recite the floor's standing: clause 3 reads
        // both Stratum I lanterns lit.
        let clauses = game.expedition.stairs_clauses();
        assert!(
            clauses[2].1.contains("Floor 1's lantern is lit")
                && clauses[2].1.contains("Floor 2's lantern is lit"),
            "clause 3: {}",
            clauses[2].1
        );

        // The whole record round-trips through the save.
        let save = game.expedition.save_json().expect("save");
        let loaded = Expedition::load_json(&save).expect("load");
        assert_eq!(loaded, game.expedition);
    }

    /// Floor 3's door answers the pointer when both valley
    /// FOEs have fallen, and refuses it while either stands.
    #[test]
    fn floor3_door_answers_the_pointer_when_reachable() {
        let mut game = Game::new();
        game.begin();
        game.io = None;
        game.screen = Screen::Floor2Hub;
        let rect = geom::door_floor3();
        game.pointer_down(rect.cx(), rect.cy());
        game.pointer_up(rect.cx(), rect.cy());
        assert_eq!(
            game.screen,
            Screen::Floor2Hub,
            "barred while the FOEs stand"
        );
        game.expedition.foe.state = FoeState::Fallen;
        game.expedition.floor2.foe.state = FoeState::Fallen;
        game.pointer_down(rect.cx(), rect.cy());
        game.pointer_up(rect.cx(), rect.cy());
        assert_eq!(game.screen, Screen::Floor3Hub);
    }

    /// Driven playthrough: Floor 3's first two chambers played
    /// on the GUI surface — the sort judged pair by pair (the
    /// Broken bin refused by the filing), the belt set station
    /// by station, both proofs filed, both seals struck.
    #[test]
    fn floor3_chambers_1_and_2_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        game.expedition.foe.state = FoeState::Fallen;
        game.expedition.floor2.foe.state = FoeState::Fallen;
        game.screen = Screen::Floor3Hub;

        // Chamber 1 — Named Failures.
        click(&mut game, El::Floor3Door(0));
        assert_eq!(game.screen, Screen::Floor3Chamber(0));
        click(&mut game, El::F3Watch);
        assert!(game.expedition.floor3.chambers[0].work.watched);
        // Sort each report: from unsorted, the pair button cycles
        // 0,1,2,3,4 — report r's own pair takes pair+1 presses.
        for (report, entry) in content::FAILURE_REPORTS.iter().enumerate() {
            for _ in 0..=entry.pair {
                click(&mut game, El::F3Pair(report as u8));
            }
        }
        assert!(game.expedition.floor3_diagnosed(0));
        // One report re-sorted under Broken unmakes the proof.
        click(&mut game, El::F3Pair(0));
        assert!(!game.expedition.floor3_diagnosed(0));
        assert!(game.expedition.floor3_file_proof(0).is_err());
        for _ in 0..4 {
            click(&mut game, El::F3Pair(0));
        }
        assert!(game.expedition.floor3_diagnosed(0));
        game.do_verb(Verb::Prove);
        assert_eq!(
            game.expedition.floor3.chambers[0].state,
            ChamberState::Diagnosed
        );
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor3.chambers[0].state,
            ChamberState::Repaired
        );

        // Chamber 2 — the Conveyor.
        game.screen = Screen::Floor3Hub;
        click(&mut game, El::Floor3Door(1));
        assert_eq!(game.screen, Screen::Floor3Chamber(1));
        click(&mut game, El::F3Watch);
        // Stations cycle from unset: portion 2 takes 3 presses,
        // dedup 1 takes 2, halt 1 takes 2.
        for _ in 0..3 {
            click(&mut game, El::F3Station(0));
        }
        for _ in 0..2 {
            click(&mut game, El::F3Station(1));
        }
        for _ in 0..2 {
            click(&mut game, El::F3Station(2));
        }
        assert!(game.expedition.floor3_diagnosed(1));
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor3.chambers[1].state,
            ChamberState::Repaired
        );
        assert_eq!(game.expedition.floor3_chambers_repaired(), 2);
    }

    /// Driven playthrough: Floor 3's third and fourth chambers
    /// on the GUI surface — the audit judged (one shout first
    /// left invariant-less, and the filing refused), and the
    /// rail worked against its interlock (the press refused
    /// early, twice, before it may fall).
    #[test]
    fn floor3_chambers_3_and_4_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        game.expedition.foe.state = FoeState::Fallen;
        game.expedition.floor2.foe.state = FoeState::Fallen;
        game.screen = Screen::Floor3Hub;

        // Chamber 3 — the Audit of Shouts.
        click(&mut game, El::Floor3Door(2));
        assert_eq!(game.screen, Screen::Floor3Chamber(2));
        click(&mut game, El::F3Watch);
        // Verdicts cycle unjudged → refusal → stands: cases 0,2
        // take one press, cases 1,3 take two.
        click(&mut game, El::F3Shout(0));
        click(&mut game, El::F3Shout(1));
        click(&mut game, El::F3Shout(1));
        click(&mut game, El::F3Shout(2));
        click(&mut game, El::F3Shout(3));
        click(&mut game, El::F3Shout(3));
        // Invariant buttons cycle unjudged → 1 → 2 → 3 → 4:
        // case 1 carries invariant 1 (one press), case 3
        // invariant 2 (two presses).
        click(&mut game, El::F3Invariant(1));
        click(&mut game, El::F3Invariant(3));
        assert!(!game.expedition.floor3_diagnosed(2));
        click(&mut game, El::F3Invariant(3));
        assert!(game.expedition.floor3_diagnosed(2));
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor3.chambers[2].state,
            ChamberState::Repaired
        );

        // Chamber 4 — the Sealed Request.
        game.screen = Screen::Floor3Hub;
        click(&mut game, El::Floor3Door(3));
        assert_eq!(game.screen, Screen::Floor3Chamber(3));
        click(&mut game, El::F3Watch);
        // The press refuses the first slip unbodied (state
        // unchanged), then the order is worked honestly.
        click(&mut game, El::F3Slip(0, 1));
        assert_eq!(game.expedition.floor3.chambers[3].work.slip_stages[0], 0);
        click(&mut game, El::F3Slip(0, 0));
        click(&mut game, El::F3Slip(0, 0));
        click(&mut game, El::F3Slip(0, 1));
        click(&mut game, El::F3Slip(1, 0));
        click(&mut game, El::F3Slip(1, 1));
        // The stranger's slip cannot advance; it returns.
        click(&mut game, El::F3Slip(2, 0));
        assert_eq!(game.expedition.floor3.chambers[3].work.slip_stages[2], 1);
        click(&mut game, El::F3Slip(2, 2));
        assert!(game.expedition.floor3_diagnosed(3));
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor3.chambers[3].state,
            ChamberState::Repaired
        );
        assert_eq!(game.expedition.floor3_chambers_repaired(), 2);
    }

    /// Driven playthrough: Chamber 5 and the Release on the
    /// GUI surface — the inspection answered, the rite gating
    /// the seal on the record, and the FOE's arc: slate,
    /// stamp, rite, lanterns lit through the game's own
    /// result handlers, an edit dousing them, and the strike.
    #[test]
    fn floor3_chamber5_and_the_release_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        game.expedition.foe.state = FoeState::Fallen;
        game.expedition.floor2.foe.state = FoeState::Fallen;
        // Chambers 1–4 stand repaired (their own tests played
        // them); this test plays 5 and the FOE.
        for index in 0..4 {
            game.expedition.floor3.chambers[index].state = ChamberState::Repaired;
        }
        game.screen = Screen::Floor3Hub;

        // Chamber 5 — the Inspection.
        click(&mut game, El::Floor3Door(4));
        assert_eq!(game.screen, Screen::Floor3Chamber(4));
        click(&mut game, El::F3Watch);
        // Verdicts cycle unanswered → conforms → repaired →
        // not applicable: item truths are [1, 0, 2, 0, 1].
        for (item, presses) in [(0, 2), (1, 1), (2, 3), (3, 1), (4, 2)] {
            for _ in 0..presses {
                click(&mut game, El::F3Check(item));
            }
        }
        click(&mut game, El::F3NaReason); // — unnamed — → reason 0
        click(&mut game, El::F3Msrv); // — unstamped — → stamp 0
        assert!(game.expedition.floor3_diagnosed(4));
        game.do_verb(Verb::Prove);
        // The seal refuses while the rite stands undone.
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor3.chambers[4].state,
            ChamberState::Diagnosed,
            "the rite gates the repair"
        );
        click(&mut game, El::F3Rite);
        click(&mut game, El::F3Rite);
        click(&mut game, El::F3Rite);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor3.chambers[4].state,
            ChamberState::Repaired
        );

        // The Release: back up through the hubs to Floor 3's.
        click(&mut game, El::TabFloor);
        click(&mut game, El::DoorFloor2);
        click(&mut game, El::DoorFloor3);
        assert_eq!(game.screen, Screen::Floor3Hub);
        click(&mut game, El::DoorFoe3);
        assert_eq!(game.screen, Screen::Floor3Foe);
        click(&mut game, El::F3SlateTake);
        assert_eq!(game.expedition.floor3.foe.state, FoeState::Exposed);
        // Verdicts cycle unjudged → ran → never ran: the slate
        // reads [never, never, ran].
        click(&mut game, El::F3SlateEntry(0));
        click(&mut game, El::F3SlateEntry(0));
        click(&mut game, El::F3SlateEntry(1));
        click(&mut game, El::F3SlateEntry(1));
        click(&mut game, El::F3SlateEntry(2));
        click(&mut game, El::F3Reconcile);
        assert!(game.expedition.floor3.foe.slate_done);
        click(&mut game, El::F3Stamp);
        click(&mut game, El::F3Rite);
        click(&mut game, El::F3Rite);
        click(&mut game, El::F3Rite);
        assert!(game.expedition.floor3_foe_proof_complete());
        // The lanterns light through the result handlers, as
        // the shell delivers them. The gate flag stands as the
        // RunGate press left it: this room's gate is Floor 3's.
        game.gate_floor3 = true;
        game.on_lantern_result(crate::gate::LanternReport {
            kind: 0,
            passed: true,
            text: game.editor_text().to_string(),
        });
        game.on_lantern_result(crate::gate::LanternReport {
            kind: 1,
            passed: true,
            text: String::new(),
        });
        game.on_gate_result(crate::gate::GateReport {
            tests_passed: true,
            tests_run: 6,
            tests_failed: 0,
            clippy_passed: true,
            fmt_checked: true,
            fmt_passed: true,
            timed_out: false,
            summary: "The gate stood open.".to_string(),
            detail: String::new(),
        });
        assert_eq!(game.expedition.floor3.foe.lanterns, [true, true, true]);
        assert!(game.expedition.floor3.foe.gate_passed);
        // An edit douses all three lanterns and the gate.
        game.editor_insert(" ");
        assert_eq!(game.expedition.floor3.foe.lanterns, [false, false, false]);
        assert!(!game.expedition.floor3.foe.gate_passed);
        game.editor_backspace();
        // Light them again and strike.
        game.on_lantern_result(crate::gate::LanternReport {
            kind: 0,
            passed: true,
            text: game.editor_text().to_string(),
        });
        game.on_lantern_result(crate::gate::LanternReport {
            kind: 1,
            passed: true,
            text: String::new(),
        });
        game.on_gate_result(crate::gate::GateReport {
            tests_passed: true,
            tests_run: 6,
            tests_failed: 0,
            clippy_passed: true,
            fmt_checked: true,
            fmt_passed: true,
            timed_out: false,
            summary: "The gate stood open.".to_string(),
            detail: String::new(),
        });
        game.today = "2026-11-10".to_string();
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(game.expedition.floor3.foe.state, FoeState::Fallen);
        assert!(game.expedition.floor3_complete());
        assert!(
            game.expedition
                .codex
                .iter()
                .any(|stone| *stone == content::LANTERN_STONE)
        );
        assert!(
            game.expedition
                .pack
                .iter()
                .any(|loot| *loot == content::GATEHOUSE_KEY)
        );
    }

    /// Driven playthrough: the whole of Floor 3 on the GUI
    /// surface — both prerequisite FOEs felled at the state
    /// level, the doors walked honestly, all five chambers
    /// played and sealed through their desks, the Release's
    /// lanterns lit by the real engines through the io slot,
    /// the real third gate run on the typed draft, and the
    /// strike through the seal.
    #[test]
    fn floor3_gui_playthrough_fells_the_release() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        fn back_to_gatehouse(game: &mut Game) {
            click(game, El::TabFloor);
            click(game, El::DoorFloor2);
            click(game, El::DoorFloor3);
            assert_eq!(game.screen, Screen::Floor3Hub);
        }
        fn repair(game: &mut Game, index: usize) {
            click(game, El::Chip(Verb::Prove));
            click(game, El::Seal);
            click(game, El::SealConfirm);
            assert_eq!(
                game.expedition.floor3.chambers[index].state,
                ChamberState::Repaired,
                "chamber {index} repaired through the seal"
            );
            back_to_gatehouse(game);
        }

        let mut game = Game::new();
        game.begin();
        game.io = None; // the shell drains the begin-autosave at once
        // Fixture: fell both prerequisite FOEs at the state level.
        {
            let expedition = &mut game.expedition;
            expedition.foe_enumerate();
            let double = crate::puzzles::foe_double_row().expect("double row");
            expedition.foe_exhibit_row(double).expect("exhibit");
            for row in crate::puzzles::foe_uncopiable_rows() {
                expedition.foe_verify_row(row).expect("verify");
            }
            expedition.foe_mark_gate_passed();
            expedition.foe_arm_strike().expect("arm");
            expedition.foe_confirm_strike("2026-11-10").expect("strike");
            expedition.floor2_foe_take_audit();
            for row in 0..content::FOE_ADMISSIONS.len() {
                expedition.floor2_foe_exhibit(row).expect("exhibit 2");
            }
            let seam = crate::puzzles::foe2_disagreement_row().expect("seam row");
            expedition
                .floor2_foe_name_disagreement(seam)
                .expect("name the seam");
            expedition.floor2_foe_calibrate().expect("calibrate");
            expedition.floor2_foe_mark_gate_passed();
            expedition.floor2_foe_arm_strike().expect("arm 2");
            expedition
                .floor2_foe_confirm_strike("2026-11-10")
                .expect("strike 2");
        }
        click(&mut game, El::DoorFloor2);
        click(&mut game, El::DoorFloor3);
        assert_eq!(game.screen, Screen::Floor3Hub);

        // Chamber 1 — Named Failures: the true sort.
        click(&mut game, El::Floor3Door(0));
        click(&mut game, El::F3Watch);
        for (report, entry) in content::FAILURE_REPORTS.iter().enumerate() {
            for _ in 0..=entry.pair {
                click(&mut game, El::F3Pair(report as u8));
            }
        }
        assert!(game.expedition.floor3_diagnosed(0));
        repair(&mut game, 0);

        // Chamber 2 — the Conveyor at its one true setting.
        click(&mut game, El::Floor3Door(1));
        click(&mut game, El::F3Watch);
        for _ in 0..3 {
            click(&mut game, El::F3Station(0));
        }
        for _ in 0..2 {
            click(&mut game, El::F3Station(1));
        }
        for _ in 0..2 {
            click(&mut game, El::F3Station(2));
        }
        assert!(game.expedition.floor3_diagnosed(1));
        repair(&mut game, 1);

        // Chamber 3 — the Audit of Shouts: the true sort.
        click(&mut game, El::Floor3Door(2));
        click(&mut game, El::F3Watch);
        click(&mut game, El::F3Shout(0));
        click(&mut game, El::F3Shout(1));
        click(&mut game, El::F3Shout(1));
        click(&mut game, El::F3Shout(2));
        click(&mut game, El::F3Shout(3));
        click(&mut game, El::F3Shout(3));
        click(&mut game, El::F3Invariant(1));
        click(&mut game, El::F3Invariant(3));
        click(&mut game, El::F3Invariant(3));
        assert!(game.expedition.floor3_diagnosed(2));
        repair(&mut game, 2);

        // Chamber 4 — the Sealed Request, worked in its order.
        click(&mut game, El::Floor3Door(3));
        click(&mut game, El::F3Watch);
        click(&mut game, El::F3Slip(0, 0));
        click(&mut game, El::F3Slip(0, 0));
        click(&mut game, El::F3Slip(0, 1));
        click(&mut game, El::F3Slip(1, 0));
        click(&mut game, El::F3Slip(1, 1));
        click(&mut game, El::F3Slip(2, 2));
        assert!(game.expedition.floor3_diagnosed(3));
        repair(&mut game, 3);

        // Chamber 5 — the Inspection, its rite before its seal.
        click(&mut game, El::Floor3Door(4));
        click(&mut game, El::F3Watch);
        for (item, presses) in [(0u8, 2), (1, 1), (2, 3), (3, 1), (4, 2)] {
            for _ in 0..presses {
                click(&mut game, El::F3Check(item));
            }
        }
        click(&mut game, El::F3NaReason);
        click(&mut game, El::F3Msrv);
        assert!(game.expedition.floor3_diagnosed(4));
        click(&mut game, El::Chip(Verb::Prove));
        click(&mut game, El::F3Rite);
        click(&mut game, El::F3Rite);
        click(&mut game, El::F3Rite);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor3.chambers[4].state,
            ChamberState::Repaired
        );
        assert_eq!(game.expedition.floor3_chambers_repaired(), 5);
        back_to_gatehouse(&mut game);

        // The Release — slate, stamp, and rite on the GUI.
        click(&mut game, El::DoorFoe3);
        assert_eq!(game.screen, Screen::Floor3Foe);
        click(&mut game, El::F3SlateTake);
        click(&mut game, El::F3SlateEntry(0));
        click(&mut game, El::F3SlateEntry(0));
        click(&mut game, El::F3SlateEntry(1));
        click(&mut game, El::F3SlateEntry(1));
        click(&mut game, El::F3SlateEntry(2));
        click(&mut game, El::F3Reconcile);
        assert!(game.expedition.floor3.foe.slate_done);
        click(&mut game, El::F3Stamp);
        click(&mut game, El::F3Rite);
        click(&mut game, El::F3Rite);
        click(&mut game, El::F3Rite);
        assert!(game.expedition.floor3_foe_proof_complete());

        // The draft, written in the game's own editor.
        click(&mut game, El::EditorOpen);
        game.editor_select_all();
        for ch in content::GATE3_REFERENCE.chars() {
            let mut buf = [0u8; 4];
            game.editor_insert(ch.encode_utf8(&mut buf));
        }

        click(&mut game, El::OverlayClose);

        // The format lantern, lit by the real rustfmt through
        // the io slot, as the shell runs it.
        click(&mut game, El::F3Lantern(0));
        let code = match game.io.take() {
            Some(IoRequest::RunLantern { kind: 0, code }) => code,
            other => panic!("expected the format lantern filing, got {other:?}"),
        };
        let scratch = std::env::temp_dir().join("niflheim-step5-playthrough-fmt");
        let report = crate::gate::run_fmt(&scratch, &code, &crate::gate::GateLimits::default());
        assert!(report.passed, "the format lantern: {}", report.text);
        game.on_lantern_result(report);
        assert!(game.expedition.floor3.foe.lanterns[0]);

        // The lint lantern, lit by the real clippy.
        click(&mut game, El::F3Lantern(1));
        let code = match game.io.take() {
            Some(IoRequest::RunLantern { kind: 1, code }) => code,
            other => panic!("expected the lint lantern filing, got {other:?}"),
        };
        let scratch = std::env::temp_dir().join("niflheim-step5-playthrough-lint");
        let report = crate::gate::run_lint(&scratch, &code, &crate::gate::GateLimits::default());
        assert!(report.passed, "the lint lantern: {}", report.text);
        game.on_lantern_result(report);
        assert!(game.expedition.floor3.foe.lanterns[1]);

        // The Release's own gate, run for real on the draft,
        // filed from the editor as the Desk's was.
        click(&mut game, El::EditorOpen);
        click(&mut game, El::RunGate);
        let code = match game.io.take() {
            Some(IoRequest::RunGate { code, floor3, .. }) => {
                assert!(floor3, "the Release files the third gate");
                code
            }
            other => panic!("expected a gate filing, got {other:?}"),
        };
        let scratch = std::env::temp_dir().join("niflheim-step5-playthrough-gate");
        let report = crate::gate::run_gate3(&scratch, &code, &crate::gate::GateLimits::default());
        assert!(report.passed(), "the Release gate: {}", report.summary);
        assert!(report.fmt_passed, "the gate's own format verdict");
        game.on_gate_result(report);
        assert_eq!(game.expedition.floor3.foe.lanterns, [true, true, true]);
        assert!(game.expedition.floor3.foe.gate_record.is_some());
        click(&mut game, El::OverlayClose);

        // The strike, through the seal.
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(game.expedition.floor3.foe.state, FoeState::Fallen);
        assert!(
            game.expedition
                .codex
                .iter()
                .any(|s| s == content::LANTERN_STONE)
        );
        assert!(
            game.expedition
                .pack
                .iter()
                .any(|s| s == content::GATEHOUSE_KEY)
        );
        assert!(game.expedition.floor3_complete());

        // The stairs recite the descent's standing: clause 3
        // reads all three Stratum I lanterns lit.
        let clauses = game.expedition.stairs_clauses();
        assert!(
            clauses[2].1.contains("Floor 1's lantern is lit")
                && clauses[2].1.contains("Floor 2's lantern is lit")
                && clauses[2].1.contains("Floor 3's lantern is lit"),
            "clause 3: {}",
            clauses[2].1
        );

        // The whole record round-trips through the save.
        let save = game.expedition.save_json().expect("save");
        let loaded = Expedition::load_json(&save).expect("load");
        assert_eq!(loaded, game.expedition);
    }

    /// Floor 4's door answers the pointer when the Stratum I
    /// stairs stand lit, and refuses it while any clause waits.
    #[test]
    fn floor4_door_answers_the_pointer_when_the_stairs_stand_lit() {
        let mut game = Game::new();
        game.begin();
        game.io = None;
        game.screen = Screen::Hub;
        let rect = geom::door_floor4();
        game.pointer_down(rect.cx(), rect.cy());
        game.pointer_up(rect.cx(), rect.cy());
        assert_eq!(game.screen, Screen::Hub, "barred while the stairs wait");
        // Light the stairs: FOEs 1 and 2 fallen; the lanterns
        // by Floor 1's gate, Floor 2's chambers, Floor 3's gate.
        game.expedition.foe.state = FoeState::Fallen;
        game.expedition.foe.gate_passed = true;
        game.expedition.floor2.foe.state = FoeState::Fallen;
        game.expedition.floor3.foe.gate_passed = true;
        for chamber in game.expedition.floor2.chambers.iter_mut() {
            chamber.state = ChamberState::Repaired;
        }
        assert!(game.expedition.floor4_reachable());
        game.pointer_down(rect.cx(), rect.cy());
        game.pointer_up(rect.cx(), rect.cy());
        assert_eq!(game.screen, Screen::Floor4Hub);
    }

    /// Floor 5's door answers the pointer when Floor 4 stands
    /// complete, and refuses it while any part waits.
    #[test]
    fn floor5_door_answers_the_pointer_when_floor4_stands_complete() {
        let mut game = Game::new();
        game.begin();
        game.io = None;
        game.screen = Screen::Hub;
        // Light the Stratum I stairs (Floor 4 Step 1's fixture).
        game.expedition.foe.state = FoeState::Fallen;
        game.expedition.foe.gate_passed = true;
        game.expedition.floor2.foe.state = FoeState::Fallen;
        game.expedition.floor3.foe.gate_passed = true;
        for chamber in game.expedition.floor2.chambers.iter_mut() {
            chamber.state = ChamberState::Repaired;
        }
        let door4 = geom::door_floor4();
        game.pointer_down(door4.cx(), door4.cy());
        game.pointer_up(door4.cx(), door4.cy());
        assert_eq!(game.screen, Screen::Floor4Hub);
        let rect = geom::door_floor5();
        game.pointer_down(rect.cx(), rect.cy());
        game.pointer_up(rect.cx(), rect.cy());
        assert_eq!(
            game.screen,
            Screen::Floor4Hub,
            "barred while Floor 4 stands incomplete"
        );
        for chamber in game.expedition.floor4.chambers.iter_mut() {
            chamber.state = ChamberState::Repaired;
        }
        game.expedition.floor4.foe.state = FoeState::Fallen;
        assert!(game.expedition.floor5_reachable());
        game.pointer_down(rect.cx(), rect.cy());
        game.pointer_up(rect.cx(), rect.cy());
        assert_eq!(game.screen, Screen::Floor5Hub);
    }

    /// Floor 6 Step 5 — the shipped whole-floor playthrough:
    /// every chamber and the FOE driven end-to-end on the
    /// GUI surface from a fresh expedition, every press a
    /// real press handler, closing on the completed floor.
    #[test]
    fn floor6_whole_floor_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        fn to_floor6_hub(game: &mut Game) {
            game.screen = Screen::Hub;
            game.expedition.foe.state = FoeState::Fallen;
            game.expedition.foe.gate_passed = true;
            game.expedition.floor2.foe.state = FoeState::Fallen;
            game.expedition.floor3.foe.gate_passed = true;
            for chamber in game.expedition.floor2.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            for chamber in game.expedition.floor4.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            game.expedition.floor4.foe.state = FoeState::Fallen;
            for chamber in game.expedition.floor5.chambers.iter_mut().take(3) {
                chamber.state = ChamberState::Repaired;
            }
            click(game, El::DoorFloor4);
            click(game, El::DoorFloor5);
            click(game, El::DoorFloor6);
            assert_eq!(game.screen, Screen::Floor6Hub);
        }
        fn seal_chamber(game: &mut Game, index: usize) {
            game.do_verb(Verb::Prove);
            click(game, El::Seal);
            click(game, El::SealConfirm);
            assert_eq!(
                game.expedition.floor6.chambers[index].state,
                ChamberState::Repaired
            );
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        to_floor6_hub(&mut game);
        // Chamber 1 — the Cell Heart.
        click(&mut game, El::Floor6Door(0));
        click(&mut game, El::F6Watch);
        click(&mut game, El::F6DayOp(2));
        assert_eq!(
            game.expedition.floor6.chambers[0].work.day_walked,
            [false; 6]
        );
        for op in 0..6u8 {
            click(&mut game, El::F6DayOp(op));
        }
        assert!(game.expedition.floor6.chambers[0].work.bell_struck);
        assert!(game.expedition.floor6_diagnosed(0));
        seal_chamber(&mut game, 0);
        // Chamber 2 — the Borrow-Flag Brazier.
        click(&mut game, El::TabFloor);
        to_floor6_hub(&mut game);
        click(&mut game, El::Floor6Door(1));
        click(&mut game, El::F6Watch);
        for call in 0..5u8 {
            click(&mut game, El::F6BrazierCall(call));
        }
        assert!(game.expedition.floor6_diagnosed(1));
        seal_chamber(&mut game, 1);
        // Chamber 3 — the Spin Heart.
        click(&mut game, El::TabFloor);
        to_floor6_hub(&mut game);
        click(&mut game, El::Floor6Door(2));
        click(&mut game, El::F6Watch);
        click(&mut game, El::F6SpinRun);
        assert!(!game.expedition.floor6.chambers[2].work.gave_up);
        click(&mut game, El::F6BoundUp);
        click(&mut game, El::F6BoundUp);
        click(&mut game, El::F6BoundUp);
        click(&mut game, El::F6SpinRun);
        assert!(game.expedition.floor6.chambers[2].work.gave_up);
        for claim in 0..4u8 {
            click(&mut game, El::F6Annotate(claim));
        }
        assert!(game.expedition.floor6_diagnosed(2));
        seal_chamber(&mut game, 2);
        // Chamber 4 — the Day Census.
        click(&mut game, El::TabFloor);
        to_floor6_hub(&mut game);
        click(&mut game, El::Floor6Door(3));
        click(&mut game, El::F6Watch);
        click(&mut game, El::F6CensusSubmit);
        assert!(!game.expedition.floor6.chambers[3].work.census_judged);
        click(&mut game, El::F6CensusCycle(0));
        for _ in 0..3 {
            click(&mut game, El::F6CensusCycle(1));
        }
        click(&mut game, El::F6CensusCycle(2));
        click(&mut game, El::F6CensusSubmit);
        assert!(game.expedition.floor6_diagnosed(3));
        seal_chamber(&mut game, 3);
        // Chamber 5 — Choosing the Cell.
        click(&mut game, El::TabFloor);
        to_floor6_hub(&mut game);
        click(&mut game, El::Floor6Door(4));
        click(&mut game, El::F6Watch);
        for (datum, datum_meta) in content::CELL_DATA.iter().enumerate() {
            for _ in 0..=datum_meta.true_kind {
                click(&mut game, El::F6Choose(datum as u8));
            }
            for _ in 0..=datum_meta.true_sentence {
                click(&mut game, El::F6Invariant(datum as u8));
            }
        }
        assert!(game.expedition.floor6_diagnosed(4));
        seal_chamber(&mut game, 4);
        // The FOE — the Heart Locked Twice.
        click(&mut game, El::TabFloor);
        to_floor6_hub(&mut game);
        click(&mut game, El::DoorFoe6);
        assert_eq!(game.screen, Screen::Floor6Foe);
        click(&mut game, El::F6Exhibit(1));
        assert!(!game.expedition.floor6.foe.exhibits[1]);
        for exhibit in 0..3u8 {
            click(&mut game, El::F6Exhibit(exhibit));
        }
        assert!(game.expedition.floor6_foe_proof_complete());
        for case in 0..4u8 {
            click(&mut game, El::F6Loom(case));
        }
        assert!(game.expedition.floor6.foe.gate_passed);
        click(&mut game, El::Seal);
        assert!(game.armed.is_none());
        click(&mut game, El::F6FoeCard(0));
        click(&mut game, El::F6FoeCard(1));
        click(&mut game, El::F6FoeCard(1));
        assert!(game.expedition.floor6_foe_repair_ok());
        click(&mut game, El::Seal);
        assert!(game.armed.is_some());
        click(&mut game, El::SealConfirm);
        assert_eq!(game.expedition.floor6.foe.state, FoeState::Fallen);
        // The floor stands complete. (The save round-trip of
        // a fully earned Floor 6 state is the Step 5 probe's
        // closing assertion: this test's earlier-floor
        // fixtures mark chambers repaired without their
        // work, which the loader's invariant check rightly
        // refuses — the earned state is the probe's to load.)
        assert!(game.expedition.floor6_complete());
        assert_eq!(game.expedition.floor6_chambers_repaired(), 5);
        game.expedition.save_json().expect("the save serializes");
    }
    /// Floor 6 Step 4, driven on the GUI surface: Choosing
    /// the Cell houses the three data and writes their
    /// doors; the Heart Locked Twice is exhibited in order,
    /// walked on the loom, rewritten, and struck — the
    /// stone and the pair change hands.
    #[test]
    fn floor6_chamber_five_and_foe_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        fn to_floor6_hub(game: &mut Game) {
            game.screen = Screen::Hub;
            game.expedition.foe.state = FoeState::Fallen;
            game.expedition.foe.gate_passed = true;
            game.expedition.floor2.foe.state = FoeState::Fallen;
            game.expedition.floor3.foe.gate_passed = true;
            for chamber in game.expedition.floor2.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            for chamber in game.expedition.floor4.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            game.expedition.floor4.foe.state = FoeState::Fallen;
            for chamber in game.expedition.floor5.chambers.iter_mut().take(3) {
                chamber.state = ChamberState::Repaired;
            }
            click(game, El::DoorFloor4);
            click(game, El::DoorFloor5);
            click(game, El::DoorFloor6);
            assert_eq!(game.screen, Screen::Floor6Hub);
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        to_floor6_hub(&mut game);
        // Chamber 5 — Choosing the Cell.
        click(&mut game, El::Floor6Door(4));
        click(&mut game, El::F6Watch);
        // House each datum: presses cycle unhoused → plain →
        // many-readers → borrow-flag, so the press count is
        // the true kind + 1.
        for (datum, datum_meta) in content::CELL_DATA.iter().enumerate() {
            for _ in 0..=datum_meta.true_kind {
                click(&mut game, El::F6Choose(datum as u8));
            }
            for _ in 0..=datum_meta.true_sentence {
                click(&mut game, El::F6Invariant(datum as u8));
            }
        }
        assert!(game.expedition.floor6_diagnosed(4));
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor6.chambers[4].state,
            ChamberState::Repaired
        );
        // The FOE — the Heart Locked Twice.
        click(&mut game, El::TabFloor);
        to_floor6_hub(&mut game);
        click(&mut game, El::DoorFoe6);
        assert_eq!(game.screen, Screen::Floor6Foe);
        // Out of order: the worked day cannot precede the
        // census.
        click(&mut game, El::F6Exhibit(1));
        assert!(!game.expedition.floor6.foe.exhibits[1]);
        for exhibit in 0..3u8 {
            click(&mut game, El::F6Exhibit(exhibit));
        }
        assert!(game.expedition.floor6_foe_proof_complete());
        for case in 0..4u8 {
            click(&mut game, El::F6Loom(case));
        }
        assert!(game.expedition.floor6.foe.gate_passed);
        // The card: line 1 once, line 2 twice, line 3 never.
        click(&mut game, El::F6FoeCard(0));
        click(&mut game, El::F6FoeCard(1));
        click(&mut game, El::F6FoeCard(1));
        assert!(game.expedition.floor6_foe_repair_ok());
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(game.expedition.floor6.foe.state, FoeState::Fallen);
        assert!(
            game.expedition
                .codex
                .iter()
                .any(|stone| stone == content::LOCKHEART_STONE)
        );
        assert!(
            game.expedition
                .pack
                .iter()
                .any(|loot| loot == content::LOCKHEART_PAIR)
        );
    }
    /// Floor 6 Step 3, driven on the GUI surface: the Spin
    /// Heart's bound is set, the heart gives up honestly,
    /// four claims are recorded provisional; the Day Census
    /// is submitted wrong, recounted, and judged true; both
    /// chambers through the seal.
    #[test]
    fn floor6_chambers_three_and_four_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        fn to_floor6_hub(game: &mut Game) {
            game.screen = Screen::Hub;
            game.expedition.foe.state = FoeState::Fallen;
            game.expedition.foe.gate_passed = true;
            game.expedition.floor2.foe.state = FoeState::Fallen;
            game.expedition.floor3.foe.gate_passed = true;
            for chamber in game.expedition.floor2.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            for chamber in game.expedition.floor4.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            game.expedition.floor4.foe.state = FoeState::Fallen;
            for chamber in game.expedition.floor5.chambers.iter_mut().take(3) {
                chamber.state = ChamberState::Repaired;
            }
            click(game, El::DoorFloor4);
            click(game, El::DoorFloor5);
            click(game, El::DoorFloor6);
            assert_eq!(game.screen, Screen::Floor6Hub);
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        to_floor6_hub(&mut game);
        // Chamber 3 — the Spin Heart.
        click(&mut game, El::Floor6Door(2));
        click(&mut game, El::F6Watch);
        // No bound, no run: the heart refuses to spin free.
        click(&mut game, El::F6SpinRun);
        assert!(!game.expedition.floor6.chambers[2].work.gave_up);
        click(&mut game, El::F6BoundUp);
        click(&mut game, El::F6BoundUp);
        click(&mut game, El::F6BoundUp);
        assert_eq!(game.expedition.floor6.chambers[2].work.spin_bound, 3);
        click(&mut game, El::F6SpinRun);
        assert!(game.expedition.floor6.chambers[2].work.gave_up);
        for claim in 0..4u8 {
            click(&mut game, El::F6Annotate(claim));
        }
        assert!(game.expedition.floor6_diagnosed(2));
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor6.chambers[2].state,
            ChamberState::Repaired
        );
        // Chamber 4 — the Day Census.
        click(&mut game, El::TabFloor);
        to_floor6_hub(&mut game);
        click(&mut game, El::Floor6Door(3));
        click(&mut game, El::F6Watch);
        // A wrong census is refused nothing — it is simply
        // not judged, and may be submitted again.
        click(&mut game, El::F6CensusSubmit);
        assert!(!game.expedition.floor6.chambers[3].work.census_judged);
        click(&mut game, El::F6CensusCycle(0));
        for _ in 0..3 {
            click(&mut game, El::F6CensusCycle(1));
        }
        click(&mut game, El::F6CensusCycle(2));
        click(&mut game, El::F6CensusSubmit);
        assert!(game.expedition.floor6.chambers[3].work.census_judged);
        assert!(game.expedition.floor6_diagnosed(3));
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor6.chambers[3].state,
            ChamberState::Repaired
        );
    }
    /// Floor 6 Step 2, driven on the GUI surface: the Cell
    /// Heart's day is walked in order — out-of-order refused,
    /// the exclusive refused with the bell — and the
    /// Brazier's five calls kindle once; both chambers
    /// through the seal.
    #[test]
    fn floor6_chambers_one_and_two_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        fn to_floor6_hub(game: &mut Game) {
            game.screen = Screen::Hub;
            game.expedition.foe.state = FoeState::Fallen;
            game.expedition.foe.gate_passed = true;
            game.expedition.floor2.foe.state = FoeState::Fallen;
            game.expedition.floor3.foe.gate_passed = true;
            for chamber in game.expedition.floor2.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            for chamber in game.expedition.floor4.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            game.expedition.floor4.foe.state = FoeState::Fallen;
            for chamber in game.expedition.floor5.chambers.iter_mut().take(3) {
                chamber.state = ChamberState::Repaired;
            }
            click(game, El::DoorFloor4);
            click(game, El::DoorFloor5);
            assert_eq!(game.screen, Screen::Floor5Hub);
            click(game, El::DoorFloor6);
            assert_eq!(game.screen, Screen::Floor6Hub);
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        to_floor6_hub(&mut game);
        // Chamber 1 — the Cell Heart.
        click(&mut game, El::Floor6Door(0));
        click(&mut game, El::F6Watch);
        // Out of order: the day refuses to skip ahead.
        click(&mut game, El::F6DayOp(2));
        assert_eq!(
            game.expedition.floor6.chambers[0].work.day_walked,
            [false; 6]
        );
        for op in 0..6u8 {
            click(&mut game, El::F6DayOp(op));
        }
        assert!(game.expedition.floor6.chambers[0].work.bell_struck);
        assert!(game.expedition.floor6_diagnosed(0));
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor6.chambers[0].state,
            ChamberState::Repaired
        );
        // Chamber 2 — the Borrow-Flag Brazier.
        click(&mut game, El::TabFloor);
        to_floor6_hub(&mut game);
        click(&mut game, El::Floor6Door(1));
        click(&mut game, El::F6Watch);
        for call in 0..5u8 {
            click(&mut game, El::F6BrazierCall(call));
        }
        assert!(game.expedition.floor6_diagnosed(1));
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor6.chambers[1].state,
            ChamberState::Repaired
        );
    }

    /// Floor 7 Step 5 — the whole floor on the GUI surface,
    /// one continuous playthrough from a fresh expedition:
    /// all five chambers worked, judged, proven, and sealed
    /// by clicks, then the Standing Seamstress demonstrated
    /// to and seated at the seal. Ends at floor7_complete().
    #[test]
    fn floor7_whole_floor_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        fn to_floor7_hub(game: &mut Game) {
            game.screen = Screen::Hub;
            game.expedition.foe.state = FoeState::Fallen;
            game.expedition.foe.gate_passed = true;
            game.expedition.floor2.foe.state = FoeState::Fallen;
            game.expedition.floor3.foe.gate_passed = true;
            for chamber in game.expedition.floor2.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            for chamber in game.expedition.floor4.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            game.expedition.floor4.foe.state = FoeState::Fallen;
            for chamber in game.expedition.floor5.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            game.expedition.floor5.foe.state = FoeState::Fallen;
            click(game, El::DoorFloor4);
            click(game, El::DoorFloor5);
            click(game, El::DoorFloor7);
            assert_eq!(game.screen, Screen::Floor7Hub);
        }
        fn seal_chamber(game: &mut Game) {
            game.do_verb(Verb::Prove);
            click(game, El::Seal);
            click(game, El::SealConfirm);
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        to_floor7_hub(&mut game);
        // Chamber 1 — the Scoped Loom: [4, 2, 5, 6, 3, 1].
        click(&mut game, El::Floor7Door(0));
        click(&mut game, El::F7Watch);
        for (thread, clicks) in [(0u8, 4), (1, 2), (2, 5), (3, 6), (4, 3), (5, 1)] {
            for _ in 0..clicks {
                click(&mut game, El::F7JoinCycle(thread));
            }
        }
        click(&mut game, El::F7ScopeJudge);
        assert!(game.expedition.floor7_diagnosed(0));
        seal_chamber(&mut game);
        assert_eq!(
            game.expedition.floor7.chambers[0].state,
            ChamberState::Repaired
        );
        // Chamber 2 — the Border Seals: [1, 2, 1, 2, 3, 1].
        click(&mut game, El::TabFloor);
        to_floor7_hub(&mut game);
        click(&mut game, El::Floor7Door(1));
        click(&mut game, El::F7Watch);
        for (tool, clicks) in [(0u8, 1), (1, 2), (2, 1), (3, 2), (4, 3), (5, 1)] {
            for _ in 0..clicks {
                click(&mut game, El::F7SealCycle(tool));
            }
        }
        click(&mut game, El::F7SealJudge);
        assert!(game.expedition.floor7_diagnosed(1));
        seal_chamber(&mut game);
        assert_eq!(
            game.expedition.floor7.chambers[1].state,
            ChamberState::Repaired
        );
        // Chamber 3 — the Charter Wall.
        click(&mut game, El::TabFloor);
        to_floor7_hub(&mut game);
        click(&mut game, El::Floor7Door(2));
        click(&mut game, El::F7Watch);
        for edge in [0u8, 1, 2, 4] {
            click(&mut game, El::F7EdgeToggle(edge));
        }
        click(&mut game, El::F7StaleWitness);
        for _ in 0..3 {
            click(&mut game, El::F7WeakCycle);
        }
        click(&mut game, El::F7WallGrade);
        assert!(game.expedition.floor7_diagnosed(2));
        seal_chamber(&mut game);
        assert_eq!(
            game.expedition.floor7.chambers[2].state,
            ChamberState::Repaired
        );
        // Chamber 4 — Arc and Weak Echoes: [2, 1, 2, 1, 1, 1, 0, 2].
        click(&mut game, El::TabFloor);
        to_floor7_hub(&mut game);
        click(&mut game, El::Floor7Door(3));
        click(&mut game, El::F7Watch);
        for (step, clicks) in [(0u8, 2), (1, 1), (2, 2), (3, 1), (4, 1), (5, 1), (7, 2)] {
            for _ in 0..clicks {
                click(&mut game, El::F7PredictCycle(step));
            }
        }
        click(&mut game, El::F7ArcJudge);
        assert!(game.expedition.floor7_diagnosed(3));
        seal_chamber(&mut game);
        assert_eq!(
            game.expedition.floor7.chambers[3].state,
            ChamberState::Repaired
        );
        // Chamber 5 — the Lock-Free Stack: [1, 1, 2, 1, 1, 1], witness 2.
        click(&mut game, El::TabFloor);
        to_floor7_hub(&mut game);
        click(&mut game, El::Floor7Door(4));
        click(&mut game, El::F7Watch);
        for history in 0..6u8 {
            click(&mut game, El::F7VerdictCycle(history));
        }
        click(&mut game, El::F7VerdictCycle(2));
        click(&mut game, El::F7WitnessCycle);
        click(&mut game, El::F7WitnessCycle);
        assert!(game.expedition.floor7_diagnosed(4));
        seal_chamber(&mut game);
        assert_eq!(
            game.expedition.floor7.chambers[4].state,
            ChamberState::Repaired
        );
        assert_eq!(game.expedition.floor7_chambers_repaired(), 5);
        assert!(!game.expedition.floor7_complete(), "she still stands");
        // The Standing Seamstress.
        click(&mut game, El::TabFloor);
        to_floor7_hub(&mut game);
        click(&mut game, El::DoorFoe7);
        click(&mut game, El::F7Exhibit(0));
        click(&mut game, El::F7Exhibit(1));
        for edge in 0..4u8 {
            click(&mut game, El::F7FoeEdge(edge));
        }
        click(&mut game, El::F7Exhibit(2));
        assert!(game.expedition.floor7.foe.loom_run);
        for load in 0..3u8 {
            click(&mut game, El::F7Load(load));
        }
        click(&mut game, El::F7Pressure);
        assert!(game.expedition.floor7.foe.gate_passed);
        for (claimable, rank) in [(0u8, 1u8), (1, 2), (2, 3), (3, 4)] {
            for _ in 0..rank {
                click(&mut game, El::F7OrderCycle(claimable));
            }
        }
        assert!(game.expedition.floor7_foe_proof_complete());
        game.press_seal();
        assert!(game.seal_armed());
        click(&mut game, El::SealConfirm);
        assert_eq!(game.expedition.floor7.foe.state, FoeState::Fallen);
        assert!(game.expedition.floor7_complete());
    }

    /// Floor 7 Step 4, driven on the GUI surface: the
    /// Lock-Free Stack is judged verdict by verdict with
    /// its witness named, then the Standing Seamstress is
    /// demonstrated to — exhibits in order, edges drawn,
    /// the deadlock run, the queue walked, the order
    /// posted — and sits at the seal.
    #[test]
    fn floor7_stack_and_seamstress_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        fn to_floor7_hub(game: &mut Game) {
            game.screen = Screen::Hub;
            game.expedition.foe.state = FoeState::Fallen;
            game.expedition.foe.gate_passed = true;
            game.expedition.floor2.foe.state = FoeState::Fallen;
            game.expedition.floor3.foe.gate_passed = true;
            for chamber in game.expedition.floor2.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            for chamber in game.expedition.floor4.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            game.expedition.floor4.foe.state = FoeState::Fallen;
            for chamber in game.expedition.floor5.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            game.expedition.floor5.foe.state = FoeState::Fallen;
            click(game, El::DoorFloor4);
            click(game, El::DoorFloor5);
            click(game, El::DoorFloor7);
            assert_eq!(game.screen, Screen::Floor7Hub);
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        to_floor7_hub(&mut game);
        // Chamber 5 — the Lock-Free Stack.
        click(&mut game, El::Floor7Door(4));
        click(&mut game, El::F7Watch);
        // Verdicts [1, 1, 2, 1, 1, 1]: one click each, two
        // for the third history.
        for history in 0..6u8 {
            click(&mut game, El::F7VerdictCycle(history));
        }
        click(&mut game, El::F7VerdictCycle(2));
        assert!(!game.expedition.floor7_diagnosed(4), "witness unnamed");
        click(&mut game, El::F7WitnessCycle);
        click(&mut game, El::F7WitnessCycle);
        assert!(game.expedition.floor7_diagnosed(4));
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor7.chambers[4].state,
            ChamberState::Repaired
        );
        // The Seamstress.
        click(&mut game, El::TabFloor);
        to_floor7_hub(&mut game);
        click(&mut game, El::DoorFoe7);
        assert_eq!(game.screen, Screen::Floor7Foe);
        // Her order is hers: the chart refuses first, and
        // the run refuses an unfinished chart.
        click(&mut game, El::F7Exhibit(1));
        assert!(!game.expedition.floor7_foe_exhibit_seen(1));
        click(&mut game, El::F7Exhibit(0));
        click(&mut game, El::F7Exhibit(1));
        click(&mut game, El::F7Exhibit(2));
        assert!(!game.expedition.floor7_foe_exhibit_seen(2));
        for edge in 0..4u8 {
            click(&mut game, El::F7FoeEdge(edge));
        }
        click(&mut game, El::F7Exhibit(2));
        assert!(game.expedition.floor7.foe.loom_run);
        // The gate: three loads and the pressure exhibit.
        for load in 0..3u8 {
            click(&mut game, El::F7Load(load));
        }
        assert!(!game.expedition.floor7.foe.gate_passed);
        click(&mut game, El::F7Pressure);
        assert!(game.expedition.floor7.foe.gate_passed);
        // The seal refuses before the repair is posted.
        game.press_seal();
        assert!(!game.seal_armed());
        for (claimable, rank) in [(0u8, 1u8), (1, 2), (2, 3), (3, 4)] {
            for _ in 0..rank {
                click(&mut game, El::F7OrderCycle(claimable));
            }
        }
        assert!(game.expedition.floor7_foe_proof_complete());
        game.press_seal();
        assert!(game.seal_armed());
        click(&mut game, El::SealConfirm);
        assert_eq!(game.expedition.floor7.foe.state, FoeState::Fallen);
        assert!(game.expedition.floor7_receipt_standing());
    }
    /// Floor 7 Step 3, driven on the GUI surface: the
    /// Charter Wall is graded piece by piece — edges
    /// chalked, the weakened claim marked, the stale tide
    /// found by its witness — and the pattern-book's eight
    /// steps are foretold to the referee's trace; both
    /// chambers through the seal.
    #[test]
    fn floor7_chambers_three_and_four_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        fn to_floor7_hub(game: &mut Game) {
            game.screen = Screen::Hub;
            game.expedition.foe.state = FoeState::Fallen;
            game.expedition.foe.gate_passed = true;
            game.expedition.floor2.foe.state = FoeState::Fallen;
            game.expedition.floor3.foe.gate_passed = true;
            for chamber in game.expedition.floor2.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            for chamber in game.expedition.floor4.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            game.expedition.floor4.foe.state = FoeState::Fallen;
            for chamber in game.expedition.floor5.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            game.expedition.floor5.foe.state = FoeState::Fallen;
            click(game, El::DoorFloor4);
            click(game, El::DoorFloor5);
            click(game, El::DoorFloor7);
            assert_eq!(game.screen, Screen::Floor7Hub);
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        to_floor7_hub(&mut game);
        // Chamber 3 — the Charter Wall.
        click(&mut game, El::Floor7Door(2));
        click(&mut game, El::F7Watch);
        click(&mut game, El::F7WallGrade);
        assert!(!game.expedition.floor7.chambers[2].work.graded);
        for edge in [0u8, 1, 2, 4] {
            click(&mut game, El::F7EdgeToggle(edge));
        }
        // Chalk the backwards pair too: the grade refuses.
        click(&mut game, El::F7EdgeToggle(3));
        click(&mut game, El::F7StaleWitness);
        for _ in 0..3 {
            click(&mut game, El::F7WeakCycle);
        }
        click(&mut game, El::F7WallGrade);
        assert!(!game.expedition.floor7.chambers[2].work.graded);
        click(&mut game, El::F7EdgeToggle(3));
        click(&mut game, El::F7WallGrade);
        assert!(game.expedition.floor7.chambers[2].work.graded);
        assert!(game.expedition.floor7_diagnosed(2));
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor7.chambers[2].state,
            ChamberState::Repaired
        );
        // Chamber 4 — Arc and Weak Echoes.
        click(&mut game, El::TabFloor);
        to_floor7_hub(&mut game);
        click(&mut game, El::Floor7Door(3));
        click(&mut game, El::F7Watch);
        click(&mut game, El::F7ArcJudge);
        assert!(!game.expedition.floor7.chambers[3].work.judged);
        // Foretell the model's trace [2, 1, 2, 1, 1, 1, 0, 2].
        for (step, clicks) in [(0u8, 2), (1, 1), (2, 2), (3, 1), (4, 1), (5, 1), (7, 2)] {
            for _ in 0..clicks {
                click(&mut game, El::F7PredictCycle(step));
            }
        }
        click(&mut game, El::F7ArcJudge);
        assert!(game.expedition.floor7.chambers[3].work.judged);
        assert!(game.expedition.floor7_diagnosed(3));
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor7.chambers[3].state,
            ChamberState::Repaired
        );
    }
    /// Floor 7 Step 2, driven on the GUI surface: the Scoped
    /// Loom's order is posted slot by slot and judged — a
    /// stranded order refused first — and the Border Seals'
    /// six tools are sealed and judged whole, phantom and
    /// all; both chambers through the seal.
    #[test]
    fn floor7_chambers_one_and_two_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        fn to_floor7_hub(game: &mut Game) {
            game.screen = Screen::Hub;
            game.expedition.foe.state = FoeState::Fallen;
            game.expedition.foe.gate_passed = true;
            game.expedition.floor2.foe.state = FoeState::Fallen;
            game.expedition.floor3.foe.gate_passed = true;
            for chamber in game.expedition.floor2.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            for chamber in game.expedition.floor4.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            game.expedition.floor4.foe.state = FoeState::Fallen;
            for chamber in game.expedition.floor5.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            game.expedition.floor5.foe.state = FoeState::Fallen;
            click(game, El::DoorFloor4);
            click(game, El::DoorFloor5);
            assert_eq!(game.screen, Screen::Floor5Hub);
            click(game, El::DoorFloor7);
            assert_eq!(game.screen, Screen::Floor7Hub);
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        to_floor7_hub(&mut game);
        // Chamber 1 — the Scoped Loom.
        click(&mut game, El::Floor7Door(0));
        click(&mut game, El::F7Watch);
        click(&mut game, El::F7ScopeJudge);
        assert!(!game.expedition.floor7.chambers[0].work.scoped);
        // Post the order [4, 2, 5, 6, 3, 1] slot by slot.
        for (thread, clicks) in [(0u8, 4), (1, 2), (2, 5), (3, 6), (4, 3), (5, 1)] {
            for _ in 0..clicks {
                click(&mut game, El::F7JoinCycle(thread));
            }
        }
        assert_eq!(
            game.expedition.floor7.chambers[0].work.join_order,
            [4, 2, 5, 6, 3, 1]
        );
        click(&mut game, El::F7ScopeJudge);
        assert!(game.expedition.floor7.chambers[0].work.scoped);
        assert!(game.expedition.floor7_diagnosed(0));
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor7.chambers[0].state,
            ChamberState::Repaired
        );
        // Chamber 2 — the Border Seals.
        click(&mut game, El::TabFloor);
        to_floor7_hub(&mut game);
        click(&mut game, El::Floor7Door(1));
        click(&mut game, El::F7Watch);
        // Seal the phantom kit SEND first: the desk refuses.
        for (tool, clicks) in [(0u8, 1), (1, 2), (2, 1), (3, 2), (4, 1), (5, 1)] {
            for _ in 0..clicks {
                click(&mut game, El::F7SealCycle(tool));
            }
        }
        click(&mut game, El::F7SealJudge);
        assert!(!game.expedition.floor7.chambers[1].work.judged);
        // Correct the phantom to NEITHER (two more cycles).
        click(&mut game, El::F7SealCycle(4));
        click(&mut game, El::F7SealCycle(4));
        assert_eq!(
            game.expedition.floor7.chambers[1].work.seals,
            [1, 2, 1, 2, 3, 1]
        );
        click(&mut game, El::F7SealJudge);
        assert!(game.expedition.floor7.chambers[1].work.judged);
        assert!(game.expedition.floor7_diagnosed(1));
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor7.chambers[1].state,
            ChamberState::Repaired
        );
    }
    /// Floor 7's door answers the pointer when the Veilworks
    /// stands complete, and refuses it while the Thing still
    /// stands — the Lockheart, recommended though it is,
    /// never gates the door.
    #[test]
    fn floor8_door_and_chamber_order_refuse_missing_provenance() {
        let mut game = Game::new();
        game.screen = Screen::Floor6Hub;
        game.activate(El::DoorFloor8);
        assert_eq!(game.screen, Screen::Floor6Hub);
        game.screen = Screen::Floor8Hub;
        game.activate(El::Floor8Door(1));
        assert_eq!(game.screen, Screen::Floor8Hub);
        game.activate(El::Floor8Door(255));
        assert_eq!(game.screen, Screen::Floor8Hub);
    }

    #[test]
    fn floor8_whole_floor_gui_playthrough() {
        fn click(g: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && g.overlay == Overlay::None
            {
                click(g, El::TabMenu);
            }
            let rect = layout(g)
                .into_iter()
                .find(|(found, _)| *found == el)
                .unwrap_or_else(|| panic!("{el:?} missing on {:?} / {:?}", g.screen, g.overlay))
                .1;
            assert_eq!(
                hit_test(g, rect.cx(), rect.cy()),
                Some(el),
                "overlapping {el:?}"
            );
            g.pointer_down(rect.cx(), rect.cy());
            g.pointer_up(rect.cx(), rect.cy());
        }
        fn repair(g: &mut Game, room: usize) {
            click(g, El::Chip(Verb::Prove));
            click(g, El::Seal);
            click(g, El::SealConfirm);
            assert_eq!(
                g.expedition.floor8.chambers[room].state,
                ChamberState::Repaired
            );
            assert!(g.expedition.floor8.chambers[room].facet);
            click(g, El::F8Return);
            assert_eq!(g.screen, Screen::Floor8Hub);
        }
        let mut g = Game::new();
        g.begin();
        g.io = None;
        g.today = "2026-11-10".into();
        // Only the already-earned prior-floor fixture and starting room are
        // installed. Every Floor 8 progress transition uses pointer handlers.
        g.expedition =
            Expedition::load_json(include_str!("../tests/fixtures/floor7-earned.json")).unwrap();
        assert!(g.expedition.floor8_reachable());
        assert!(!g.expedition.floor8_complete());
        g.screen = Screen::Floor6Hub;
        click(&mut g, El::DoorFloor8);
        assert_eq!(g.screen, Screen::Floor8Hub);
        click(&mut g, El::Floor8Door(1));
        assert_eq!(g.screen, Screen::Floor8Hub);
        click(&mut g, El::Floor8Door(0));
        click(&mut g, El::F8Watch);
        click(&mut g, El::F8Poll(2));
        click(&mut g, El::F8Ring);
        assert_eq!(g.expedition.floor8.chambers[0].work.polls, [0; 5]);
        for report in crate::puzzles::hour_bell_reports() {
            click(&mut g, El::F8Poll(report));
        }
        click(&mut g, El::F8Ring);
        repair(&mut g, 0);
        click(&mut g, El::Floor8Door(1));
        click(&mut g, El::F8Watch);
        click(&mut g, El::F8Pin);
        assert!(!g.expedition.floor8.chambers[1].work.pinned);
        click(&mut g, El::F8Move);
        click(&mut g, El::F8Move);
        assert!(!g.expedition.floor8.chambers[1].work.moved);
        click(&mut g, El::F8Pin);
        click(&mut g, El::F8Move);
        repair(&mut g, 1);
        click(&mut g, El::Floor8Door(2));
        click(&mut g, El::F8Watch);
        click(&mut g, El::F8Part(4));
        click(&mut g, El::F8Trial);
        assert!(!g.expedition.floor8.chambers[2].work.trial_walked);
        for part in 1..=4 {
            click(&mut g, El::F8Part(part));
        }
        click(&mut g, El::F8Trial);
        repair(&mut g, 2);
        click(&mut g, El::Floor8Door(3));
        click(&mut g, El::F8Watch);
        click(&mut g, El::F8Judge);
        assert!(!g.expedition.floor8.chambers[3].work.judged);
        for (i, event) in crate::puzzles::hour_attendant_trace().iter().enumerate() {
            click(&mut g, El::F8ReadEvent(i as u8));
            for _ in 0..crate::puzzles::hour_event_kind(event) {
                click(&mut g, El::F8Predict(i as u8));
            }
        }
        click(&mut g, El::F8Judge);
        repair(&mut g, 3);
        click(&mut g, El::Floor8Door(4));
        click(&mut g, El::F8Watch);
        for (i, (_, state)) in crate::puzzles::hour::ledger().iter().enumerate() {
            click(&mut g, El::F8LedgerRead(i as u8));
            for _ in 0..*state {
                click(&mut g, El::F8Ledger(i as u8));
            }
        }
        repair(&mut g, 4);
        click(&mut g, El::DoorFoe8);
        click(&mut g, El::Seal);
        assert!(!g.seal_armed());
        click(&mut g, El::F8Foe(HourAction::Exhibit(2)));
        assert_eq!(g.expedition.floor8.foe.exhibits, [false; 3]);
        for i in 0..3 {
            click(&mut g, El::F8Foe(HourAction::Exhibit(i)));
        }
        click(&mut g, El::Chip(Verb::Prove));
        assert_eq!(g.expedition.floor8.foe.state, FoeState::Exposed);
        click(&mut g, El::F8Foe(HourAction::Page(1)));
        click(&mut g, El::F8Foe(HourAction::Identify));
        assert_eq!(g.expedition.floor8.foe.unsequenced, None);
        for i in 0..4 {
            click(&mut g, El::F8Foe(HourAction::Select(i)));
            let events = crate::puzzles::hour::presentation(usize::from(i));
            let wrong = crate::puzzles::hour_event_kind(&events[0]) % 9 + 1;
            click(&mut g, El::F8Foe(HourAction::Predict(wrong)));
            assert!(g.expedition.floor8.foe.predictions[usize::from(i)].is_empty());
            for event in &events {
                click(&mut g, El::F8Foe(HourAction::Read));
                click(
                    &mut g,
                    El::F8Foe(HourAction::Predict(crate::puzzles::hour_event_kind(event))),
                );
            }
            assert_eq!(
                g.expedition.floor8.foe.predictions[usize::from(i)].len(),
                events.len()
            );
            if usize::from(i) == content::HOUR_UNSEQUENCED {
                click(&mut g, El::F8Foe(HourAction::Identify));
            }
        }
        click(&mut g, El::F8Foe(HourAction::Policy));
        assert!(matches!(g.overlay, Overlay::Reading(_)));
        assert!(
            g.reading_text(ReadingKind::Demonstration)
                .contains("Panicked")
        );
        click(&mut g, El::OverlayClose);
        assert!(g.expedition.floor8.foe.gate_passed);
        click(&mut g, El::F8Foe(HourAction::Page(2)));
        for i in 0..3 {
            click(&mut g, El::F8Foe(HourAction::Card(i)));
        }
        click(&mut g, El::F8Foe(HourAction::SignalSeal));
        for generation in 1..=crate::puzzles::hour::living_signal().1 {
            click(&mut g, El::F8Foe(HourAction::SignalGeneration));
            assert_eq!(
                g.expedition.floor8_foe_rewrite(),
                generation == crate::puzzles::hour::living_signal().1
            );
        }
        click(&mut g, El::Seal);
        assert!(g.seal_armed());
        click(&mut g, El::SealCancel);
        assert!(!g.seal_armed());
        click(&mut g, El::Seal);
        click(&mut g, El::SealConfirm);
        assert!(g.expedition.floor8_complete());
        assert_eq!(g.expedition.floor8.foe.state, FoeState::Fallen);
        let save = g.expedition.save_json().unwrap();
        assert_eq!(Expedition::load_json(&save).unwrap(), g.expedition);
        if let Ok(path) = std::env::var("NIFLHEIM_GUI_SAVE_OUT") {
            std::fs::write(path, save).unwrap();
        }
        click(&mut g, El::F8Return);
        assert_eq!(g.screen, Screen::Floor8Hub);
    }

    #[test]
    fn floor8_keyboard_and_touch_share_refusals_and_event_order() {
        fn touch(g: &mut Game, el: El) {
            let r = layout(g).into_iter().find(|(e, _)| *e == el).unwrap().1;
            g.pointer_down(r.cx(), r.cy());
            g.pointer_up(r.cx(), r.cy());
        }
        fn keyboard(g: &mut Game, el: El) {
            for _ in 0..=layout(g).len() {
                if g.focused_element() == Some(el) {
                    g.key(Key::Confirm);
                    return;
                }
                g.key(Key::Tab);
            }
            panic!("unfocusable {el:?}");
        }
        let mut a = Game::new();
        a.begin();
        a.io = None;
        a.screen = Screen::Floor8Foe;
        let mut b = Game::new();
        b.begin();
        b.io = None;
        b.screen = Screen::Floor8Foe;
        let mut actions = vec![
            El::F8Foe(HourAction::Exhibit(2)),
            El::F8Foe(HourAction::Page(1)),
            El::F8Foe(HourAction::Predict(9)),
        ];
        for event in crate::puzzles::hour::presentation(0) {
            actions.push(El::F8Foe(HourAction::Read));
            actions.push(El::F8Foe(HourAction::Predict(
                crate::puzzles::hour_event_kind(&event),
            )));
        }
        actions.push(El::F8Return);
        for action in actions {
            touch(&mut a, action);
            keyboard(&mut b, action);
            assert_eq!(a.expedition, b.expedition);
            assert_eq!(a.screen, b.screen);
        }
        assert!(!a.expedition.floor8.foe.gate_passed);
        assert_ne!(a.expedition.floor8.foe.state, FoeState::Fallen);
        a.screen = Screen::Floor8Chamber(4);
        for (_, rect, _) in floor8_controls(&a, 4) {
            let b = geom::floor8_return();
            assert!(
                rect.x + rect.w <= b.x
                    || b.x + b.w <= rect.x
                    || rect.y + rect.h <= b.y
                    || b.y + b.h <= rect.y
            );
        }
    }

    #[test]
    fn floor8_foe_pages_and_ledger_are_real_pointer_controls() {
        fn click(g: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && g.overlay == Overlay::None
            {
                click(g, El::TabMenu);
            }
            let r = layout(g).into_iter().find(|(e, _)| *e == el).unwrap().1;
            g.pointer_down(r.cx(), r.cy());
            g.pointer_up(r.cx(), r.cy());
        }
        let mut g = Game::new();
        g.begin();
        g.io = None;
        g.screen = Screen::Floor8Hub;
        click(&mut g, El::DoorFoe8);
        assert_eq!(g.screen, Screen::Floor8Foe);
        for i in 0..3 {
            click(&mut g, El::F8Foe(HourAction::Exhibit(i)));
        }
        g.do_verb(Verb::Prove);
        assert_eq!(g.expedition.floor8.foe.state, FoeState::Exposed);
        click(&mut g, El::F8Foe(HourAction::Page(2)));
        for i in 0..3 {
            click(&mut g, El::F8Foe(HourAction::Card(i)));
        }
        click(&mut g, El::F8Foe(HourAction::SignalSeal));
        for _ in 0..crate::puzzles::hour::living_signal().1 {
            click(&mut g, El::F8Foe(HourAction::SignalGeneration));
        }
        assert!(g.expedition.floor8_foe_rewrite());
        g.screen = Screen::Floor8Chamber(4);
        for (i, (_, state)) in crate::puzzles::hour::ledger().iter().enumerate() {
            click(&mut g, El::F8LedgerRead(i as u8));
            for _ in 0..*state {
                click(&mut g, El::F8Ledger(i as u8));
            }
        }
        g.do_verb(Verb::Prove);
        click(&mut g, El::Seal);
        click(&mut g, El::SealConfirm);
        assert_eq!(
            g.expedition.floor8.chambers[4].state,
            ChamberState::Repaired
        );
    }
    #[test]
    fn floor8_foe_controls_never_overlap_or_bypass_gate() {
        let mut g = Game::new();
        g.begin();
        g.io = None;
        g.screen = Screen::Floor8Foe;
        for page in 0..3 {
            g.activate(El::F8Foe(HourAction::Page(page)));
            let controls = floor8_foe_controls(&g);
            for (i, (_, a, _)) in controls.iter().enumerate() {
                for (_, b, _) in &controls[i + 1..] {
                    assert!(
                        a.x + a.w <= b.x
                            || b.x + b.w <= a.x
                            || a.y + a.h <= b.y
                            || b.y + b.h <= a.y
                    );
                }
                let b = rects::SEAL;
                assert!(
                    a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y
                );
            }
        }
        g.activate(El::F8Foe(HourAction::Identify));
        assert_eq!(g.expedition.floor8.foe.unsequenced, None);
        g.activate(El::Seal);
        g.activate(El::SealConfirm);
        assert_eq!(g.expedition.floor8.foe.state, FoeState::Standing);
        g.screen = Screen::Floor8Chamber(0);
        let before = g.expedition.clone();
        g.activate(El::F8Foe(HourAction::Policy));
        g.activate(El::F8Ledger(0));
        assert_eq!(before, g.expedition);
    }

    #[test]
    fn floor8_waker_and_attendant_play_through_buttons() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .into_iter()
                .find(|(found, _)| *found == el)
                .unwrap_or_else(|| panic!("{el:?} missing"))
                .1;
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        game.screen = Screen::Floor8Chamber(2);
        for part in 1..=4 {
            click(&mut game, El::F8Part(part));
        }
        click(&mut game, El::F8Trial);
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor8.chambers[2].state,
            ChamberState::Repaired
        );
        game.screen = Screen::Floor8Chamber(3);
        for (i, event) in crate::puzzles::hour_attendant_trace().iter().enumerate() {
            click(&mut game, El::F8ReadEvent(i as u8));
            assert!(game.status.contains(&format!("Event {}:", i + 1)));
            for _ in 0..crate::puzzles::hour_event_kind(event) {
                click(&mut game, El::F8Predict(i as u8));
            }
        }
        click(&mut game, El::F8Judge);
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor8.chambers[3].state,
            ChamberState::Repaired
        );
    }

    #[test]
    fn floor8_later_controls_have_clearance_and_refuse_wrong_room() {
        let mut game = Game::new();
        game.begin();
        game.io = None;
        for room in [2, 3] {
            game.screen = Screen::Floor8Chamber(room);
            let controls = floor8_controls(&game, room);
            for (i, (_, a, _)) in controls.iter().enumerate() {
                for (_, b, _) in &controls[i + 1..] {
                    assert!(
                        a.x + a.w <= b.x
                            || b.x + b.w <= a.x
                            || a.y + a.h <= b.y
                            || b.y + b.h <= a.y
                    );
                }
            }
        }
        game.screen = Screen::Floor8Chamber(0);
        let before = game.expedition.clone();
        for el in [El::F8Part(1), El::F8Trial, El::F8Predict(0), El::F8Judge] {
            game.activate(el);
        }
        assert_eq!(before, game.expedition);
    }

    #[test]
    fn floor8_first_two_rooms_play_through_real_buttons() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .into_iter()
                .find(|(found, _)| *found == el)
                .unwrap_or_else(|| panic!("{el:?} missing"))
                .1;
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }

        let mut game = Game::new();
        game.begin();
        game.io = None;
        game.screen = Screen::Floor8Hub;
        click(&mut game, El::Floor8Door(0));
        for report in crate::puzzles::hour_bell_reports() {
            click(&mut game, El::F8Poll(report));
        }
        click(&mut game, El::F8Ring);
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor8.chambers[0].state,
            ChamberState::Repaired
        );
        game.screen = Screen::Floor8Hub;
        click(&mut game, El::Floor8Door(1));
        click(&mut game, El::F8Move);
        click(&mut game, El::F8Pin);
        click(&mut game, El::F8Move);
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor8.chambers[1].state,
            ChamberState::Repaired
        );
    }

    #[test]
    fn floor8_buttons_refuse_wrong_room_and_premature_seal() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .into_iter()
                .find(|(found, _)| *found == el)
                .unwrap_or_else(|| panic!("{el:?} missing"))
                .1;
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }

        let mut game = Game::new();
        game.begin();
        game.io = None;
        game.screen = Screen::Floor8Chamber(0);
        click(&mut game, El::F8Poll(2));
        click(&mut game, El::F8Ring);
        game.activate(El::F8Pin);
        game.activate(El::F8Move);
        click(&mut game, El::Seal);
        game.activate(El::SealConfirm);
        assert_eq!(
            game.expedition.floor8.chambers[0].state,
            ChamberState::Unworked
        );
        assert_eq!(game.expedition.floor8.chambers[0].work.polls, [0; 5]);
        assert!(!game.expedition.floor8.chambers[1].work.torn);
    }

    #[test]
    fn floor8_fourth_hint_is_reachable_and_usage_is_bounded() {
        let mut game = Game::new();
        game.screen = Screen::Floor8Chamber(0);
        game.do_verb(Verb::Hint);
        for _ in 0..8 {
            game.activate(El::HintDeeper);
        }
        assert_eq!(game.hint_showing, 4);
        assert_eq!(game.expedition.floor8_hints_used(0), 4);
        let save = game.expedition.save_json().unwrap();
        assert_eq!(
            Expedition::load_json(&save).unwrap().floor8_hints_used(0),
            4
        );
    }

    #[test]
    fn floor8_geometry_and_first_room_are_real_layout() {
        let mut game = Game::new();
        game.screen = Screen::Floor6Hub;
        assert!(
            layout(&game)
                .iter()
                .any(|(el, rect)| *el == El::DoorFloor8 && *rect == geom::door_floor8())
        );
        let door = geom::door_floor8();
        assert_eq!(
            (door.x, door.y, door.w, door.h),
            (640.0, 150.0, 124.0, 124.0)
        );
        assert!(door.y >= geom::door_chamber(4).y + geom::door_chamber(4).h);
        assert!(door.y + door.h <= geom::door_foe6().y);
        game.screen = Screen::Floor8Hub;
        game.activate(El::Floor8Door(0));
        assert_eq!(game.screen, Screen::Floor8Chamber(0));
        game.activate(El::F8Watch);
        assert!(game.expedition.floor8.chambers[0].work.watched);
    }

    #[test]
    fn floor7_door_answers_the_pointer_when_floor5_stands_complete() {
        let mut game = Game::new();
        game.begin();
        game.io = None;
        game.screen = Screen::Hub;
        // Light the Stratum I stairs (Floor 4 Step 1's fixture).
        game.expedition.foe.state = FoeState::Fallen;
        game.expedition.foe.gate_passed = true;
        game.expedition.floor2.foe.state = FoeState::Fallen;
        game.expedition.floor3.foe.gate_passed = true;
        for chamber in game.expedition.floor2.chambers.iter_mut() {
            chamber.state = ChamberState::Repaired;
        }
        let door4 = geom::door_floor4();
        game.pointer_down(door4.cx(), door4.cy());
        game.pointer_up(door4.cx(), door4.cy());
        assert_eq!(game.screen, Screen::Floor4Hub);
        // Floor 4 complete opens the Veilworks.
        for chamber in game.expedition.floor4.chambers.iter_mut() {
            chamber.state = ChamberState::Repaired;
        }
        game.expedition.floor4.foe.state = FoeState::Fallen;
        let door5 = geom::door_floor5();
        game.pointer_down(door5.cx(), door5.cy());
        game.pointer_up(door5.cx(), door5.cy());
        assert_eq!(game.screen, Screen::Floor5Hub);
        // The Loom's door: barred with the Veilworks unworked.
        let rect = geom::door_floor7();
        game.pointer_down(rect.cx(), rect.cy());
        game.pointer_up(rect.cx(), rect.cy());
        assert_eq!(
            game.screen,
            Screen::Floor5Hub,
            "barred while the Veilworks stands unworked"
        );
        for chamber in game.expedition.floor5.chambers.iter_mut() {
            chamber.state = ChamberState::Repaired;
        }
        game.pointer_down(rect.cx(), rect.cy());
        game.pointer_up(rect.cx(), rect.cy());
        assert_eq!(
            game.screen,
            Screen::Floor5Hub,
            "the chambers alone do not complete the Veilworks"
        );
        game.expedition.floor5.foe.state = FoeState::Fallen;
        assert!(game.expedition.floor7_reachable());
        game.pointer_down(rect.cx(), rect.cy());
        game.pointer_up(rect.cx(), rect.cy());
        assert_eq!(game.screen, Screen::Floor7Hub);
    }
    /// Floor 6's door answers the pointer when the Veilworks
    /// stands charted through its third chamber, and refuses
    /// it while any of the first three chambers waits —
    /// the fourth chamber is not the third, and the door
    /// does not wait on the Thing.
    #[test]
    fn floor6_door_answers_the_pointer_when_floor5_stands_charted_through_chamber_three() {
        let mut game = Game::new();
        game.begin();
        game.io = None;
        game.screen = Screen::Hub;
        // Light the Stratum I stairs (Floor 4 Step 1's fixture).
        game.expedition.foe.state = FoeState::Fallen;
        game.expedition.foe.gate_passed = true;
        game.expedition.floor2.foe.state = FoeState::Fallen;
        game.expedition.floor3.foe.gate_passed = true;
        for chamber in game.expedition.floor2.chambers.iter_mut() {
            chamber.state = ChamberState::Repaired;
        }
        let door4 = geom::door_floor4();
        game.pointer_down(door4.cx(), door4.cy());
        game.pointer_up(door4.cx(), door4.cy());
        assert_eq!(game.screen, Screen::Floor4Hub);
        // Floor 4 complete opens the Veilworks.
        for chamber in game.expedition.floor4.chambers.iter_mut() {
            chamber.state = ChamberState::Repaired;
        }
        game.expedition.floor4.foe.state = FoeState::Fallen;
        let door5 = geom::door_floor5();
        game.pointer_down(door5.cx(), door5.cy());
        game.pointer_up(door5.cx(), door5.cy());
        assert_eq!(game.screen, Screen::Floor5Hub);
        // The Lockheart's door: barred with nothing charted.
        let rect = geom::door_floor6();
        game.pointer_down(rect.cx(), rect.cy());
        game.pointer_up(rect.cx(), rect.cy());
        assert_eq!(
            game.screen,
            Screen::Floor5Hub,
            "barred while the Veilworks stands uncharted"
        );
        game.expedition.floor5.chambers[0].state = ChamberState::Repaired;
        game.expedition.floor5.chambers[1].state = ChamberState::Repaired;
        game.expedition.floor5.chambers[3].state = ChamberState::Repaired;
        game.pointer_down(rect.cx(), rect.cy());
        game.pointer_up(rect.cx(), rect.cy());
        assert_eq!(
            game.screen,
            Screen::Floor5Hub,
            "the fourth chamber is not the third"
        );
        game.expedition.floor5.chambers[2].state = ChamberState::Repaired;
        assert!(game.expedition.floor6_reachable());
        game.pointer_down(rect.cx(), rect.cy());
        game.pointer_up(rect.cx(), rect.cy());
        assert_eq!(game.screen, Screen::Floor6Hub);
    }
    /// Floor 5 Step 2, driven on the GUI surface: the Pointer
    /// Walks is read, walked, and refused at the cracked
    /// stone, and the Two Tenants are called, stamped, and
    /// annotated — both chambers through the seal.
    #[test]
    fn floor5_chambers_one_and_two_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        fn to_floor5_hub(game: &mut Game) {
            game.screen = Screen::Hub;
            game.expedition.foe.state = FoeState::Fallen;
            game.expedition.foe.gate_passed = true;
            game.expedition.floor2.foe.state = FoeState::Fallen;
            game.expedition.floor3.foe.gate_passed = true;
            for chamber in game.expedition.floor2.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            for chamber in game.expedition.floor4.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            game.expedition.floor4.foe.state = FoeState::Fallen;
            click(game, El::DoorFloor4);
            click(game, El::DoorFloor5);
            assert_eq!(game.screen, Screen::Floor5Hub);
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        to_floor5_hub(&mut game);
        // Chamber 1 — the Pointer Walks.
        click(&mut game, El::Floor5Door(0));
        click(&mut game, El::F5Watch);
        for step in 0..6u8 {
            click(&mut game, El::F5Card(step));
            if step == 3 {
                click(&mut game, El::F5RefuseStep);
            } else {
                click(&mut game, El::F5Walk);
            }
        }
        assert!(game.expedition.floor5_diagnosed(0));
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor5.chambers[0].state,
            ChamberState::Repaired
        );
        // Chamber 2 — the Two Tenants.
        click(&mut game, El::TabFloor);
        to_floor5_hub(&mut game);
        click(&mut game, El::Floor5Door(1));
        click(&mut game, El::F5Watch);
        for (index, (_, sound, _)) in content::TENANCIES.iter().enumerate() {
            // One deliberate miss: the repainting writer (index
            // 1) is called sound.
            let presses = if index == 1 || *sound { 1 } else { 2 };
            for _ in 0..presses {
                click(&mut game, El::F5Placard(index as u8));
            }
        }
        click(&mut game, El::F5Judge);
        assert!(game.expedition.floor5.chambers[1].work.judged);
        assert!(!game.expedition.floor5_diagnosed(1));
        for _ in 0..3 {
            click(&mut game, El::F5Annotate(1));
        }
        assert_eq!(
            game.expedition.floor5.chambers[1].work.annotations[1],
            Some(2)
        );
        assert!(game.expedition.floor5_diagnosed(1));
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor5.chambers[1].state,
            ChamberState::Repaired
        );
    }

    /// Floor 5 Step 5 — the shipped whole-floor playthrough:
    /// every chamber and the FOE driven end-to-end on the GUI
    /// surface from a fresh expedition, every press a real
    /// press handler, closing on the completed floor and a
    /// save that round-trips.
    #[test]
    fn floor5_whole_floor_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        fn to_floor5_hub(game: &mut Game) {
            game.screen = Screen::Hub;
            game.expedition.foe.state = FoeState::Fallen;
            game.expedition.foe.gate_passed = true;
            game.expedition.floor2.foe.state = FoeState::Fallen;
            game.expedition.floor3.foe.gate_passed = true;
            for chamber in game.expedition.floor2.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            for chamber in game.expedition.floor4.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            game.expedition.floor4.foe.state = FoeState::Fallen;
            click(game, El::DoorFloor4);
            click(game, El::DoorFloor5);
            assert_eq!(game.screen, Screen::Floor5Hub);
        }
        fn seal_chamber(game: &mut Game, index: usize) {
            game.do_verb(Verb::Prove);
            click(game, El::Seal);
            click(game, El::SealConfirm);
            assert_eq!(
                game.expedition.floor5.chambers[index].state,
                ChamberState::Repaired
            );
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        to_floor5_hub(&mut game);
        // Chamber 1 — the Pointer Walks.
        click(&mut game, El::Floor5Door(0));
        click(&mut game, El::F5Watch);
        for step in 0..6u8 {
            click(&mut game, El::F5Card(step));
            if step == 3 {
                click(&mut game, El::F5RefuseStep);
            } else {
                click(&mut game, El::F5Walk);
            }
        }
        assert!(game.expedition.floor5_diagnosed(0));
        seal_chamber(&mut game, 0);
        // Chamber 2 — the Two Tenants.
        click(&mut game, El::TabFloor);
        to_floor5_hub(&mut game);
        click(&mut game, El::Floor5Door(1));
        click(&mut game, El::F5Watch);
        for (index, (_, sound, _)) in content::TENANCIES.iter().enumerate() {
            let presses = if index == 1 || *sound { 1 } else { 2 };
            for _ in 0..presses {
                click(&mut game, El::F5Placard(index as u8));
            }
        }
        click(&mut game, El::F5Judge);
        assert!(!game.expedition.floor5_diagnosed(1));
        for _ in 0..3 {
            click(&mut game, El::F5Annotate(1));
        }
        assert!(game.expedition.floor5_diagnosed(1));
        seal_chamber(&mut game, 1);
        // Chamber 3 — the Contract Cards.
        click(&mut game, El::TabFloor);
        to_floor5_hub(&mut game);
        click(&mut game, El::Floor5Door(2));
        click(&mut game, El::F5Watch);
        for (tool, (_, _, key)) in content::CARD_TOOLS.iter().enumerate() {
            for (line, checkable) in key.iter().enumerate() {
                for _ in 0..*checkable {
                    click(&mut game, El::F5CardLine(tool as u8, line as u8));
                }
            }
        }
        assert!(game.expedition.floor5_diagnosed(2));
        seal_chamber(&mut game, 2);
        // Chamber 4 — the Split Beam.
        click(&mut game, El::TabFloor);
        to_floor5_hub(&mut game);
        click(&mut game, El::Floor5Door(3));
        click(&mut game, El::F5Watch);
        click(&mut game, El::F5DropRight);
        assert_eq!(
            game.expedition.floor5.chambers[3].work.dropped,
            [false, false]
        );
        click(&mut game, El::F5SplitUp);
        click(&mut game, El::F5SplitUp);
        click(&mut game, El::F5SplitUp);
        click(&mut game, El::F5Seam);
        click(&mut game, El::F5Reach);
        click(&mut game, El::F5WorkHalves);
        click(&mut game, El::F5DropRight);
        assert_eq!(
            game.expedition.floor5.chambers[3].work.dropped,
            [false, false]
        );
        click(&mut game, El::F5DropLeft);
        click(&mut game, El::F5DropRight);
        assert!(game.expedition.floor5_diagnosed(3));
        seal_chamber(&mut game, 3);
        // Chamber 5 — the UB Hunt.
        click(&mut game, El::TabFloor);
        to_floor5_hub(&mut game);
        click(&mut game, El::Floor5Door(4));
        click(&mut game, El::F5Watch);
        for station in 0..6u8 {
            click(&mut game, El::F5Lens(station));
        }
        for station in [0u8, 3, 5] {
            click(&mut game, El::F5Verdict(station));
        }
        for station in [1u8, 2, 4] {
            click(&mut game, El::F5Verdict(station));
            click(&mut game, El::F5Verdict(station));
        }
        click(&mut game, El::F5FixCard(1));
        click(&mut game, El::F5FixCard(1));
        click(&mut game, El::F5FixCard(4));
        assert!(game.expedition.floor5_diagnosed(4));
        seal_chamber(&mut game, 4);
        // The FOE — the Thing Behind the Veil.
        click(&mut game, El::TabFloor);
        to_floor5_hub(&mut game);
        click(&mut game, El::DoorFoe5);
        assert_eq!(game.screen, Screen::Floor5Foe);
        click(&mut game, El::F5Exhibit(1));
        assert!(!game.expedition.floor5.foe.exhibits[1]);
        click(&mut game, El::F5Exhibit(0));
        click(&mut game, El::F5Exhibit(1));
        click(&mut game, El::F5Exhibit(2));
        assert!(game.expedition.floor5_foe_proof_complete());
        for case in 0..5u8 {
            click(&mut game, El::F5Case(case));
        }
        assert!(game.expedition.floor5.foe.gate_passed);
        click(&mut game, El::Seal);
        assert!(game.armed.is_none());
        click(&mut game, El::F5FoeCard(0));
        click(&mut game, El::F5FoeCard(1));
        click(&mut game, El::F5FoeCard(1));
        click(&mut game, El::F5FoeCard(2));
        assert!(game.expedition.floor5_foe_repair_ok());
        click(&mut game, El::Seal);
        assert!(game.armed.is_some());
        click(&mut game, El::SealConfirm);
        assert_eq!(game.expedition.floor5.foe.state, FoeState::Fallen);
        // The floor stands complete. (The save round-trip of
        // a fully earned Floor 5 state is the Step 5 probe's
        // closing assertion: this test's earlier-floor
        // fixtures mark chambers repaired without their
        // work, which the loader's invariant check rightly
        // refuses — the earned state is the probe's to load.)
        assert!(game.expedition.floor5_complete());
        assert_eq!(game.expedition.floor5_chambers_repaired(), 5);
        game.expedition.save_json().expect("the save serializes");
    }

    /// Floor 5 Step 4, driven on the GUI surface: the UB
    /// Hunt is lensed, judged, and carded through the seal,
    /// and the Thing Behind the Veil is diagnosed in order,
    /// walked through the referee's five cases, given a
    /// rewritten card, and struck — completing the floor.
    /// (Chambers 1–4 are set up at the state level; their
    /// own steps' playthroughs covered their GUI.)
    #[test]
    fn floor5_chamber_5_and_the_thing_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        game.expedition.foe.state = FoeState::Fallen;
        game.expedition.foe.gate_passed = true;
        game.expedition.floor2.foe.state = FoeState::Fallen;
        game.expedition.floor3.foe.gate_passed = true;
        for chamber in game.expedition.floor2.chambers.iter_mut() {
            chamber.state = ChamberState::Repaired;
        }
        for chamber in game.expedition.floor3.chambers.iter_mut() {
            chamber.state = ChamberState::Repaired;
        }
        game.expedition.floor3.foe.state = FoeState::Fallen;
        for chamber in game.expedition.floor4.chambers.iter_mut() {
            chamber.state = ChamberState::Repaired;
        }
        game.expedition.floor4.foe.state = FoeState::Fallen;
        // Chambers 1–4 of this floor, worked at state level.
        {
            let work = &mut game.expedition.floor5.chambers[0].work;
            work.watched = true;
            work.cards_read = [true; 6];
            work.walked = 6;
            work.refused = true;
        }
        {
            let work = &mut game.expedition.floor5.chambers[1].work;
            work.watched = true;
            for (index, (_, sound, _)) in content::TENANCIES.iter().enumerate() {
                work.predictions[index] = if *sound { 1 } else { 2 };
            }
            work.judged = true;
        }
        {
            let work = &mut game.expedition.floor5.chambers[2].work;
            work.watched = true;
            work.card_lines = [[1, 0, 1], [0, 2, 1], [2, 0, 1], [0, 1, 2]];
        }
        {
            let work = &mut game.expedition.floor5.chambers[3].work;
            work.watched = true;
            work.split = 2;
            work.seamed = true;
            work.access_refused = true;
            work.worked = [true, true];
            work.dropped = [true, true];
        }
        for index in 0..4 {
            game.expedition.floor5_file_proof(index).expect("filed");
            game.expedition
                .floor5_repair_chamber(index)
                .expect("repaired");
        }
        game.screen = Screen::Floor5Hub;
        // Chamber 5 — the UB Hunt.
        click(&mut game, El::Floor5Door(4));
        assert_eq!(game.screen, Screen::Floor5Chamber(4));
        click(&mut game, El::F5Watch);
        for station in 0..6u8 {
            click(&mut game, El::F5Lens(station));
        }
        for station in [0u8, 3, 5] {
            click(&mut game, El::F5Verdict(station));
        }
        for station in [1u8, 2, 4] {
            click(&mut game, El::F5Verdict(station));
            click(&mut game, El::F5Verdict(station));
        }
        click(&mut game, El::F5FixCard(1));
        click(&mut game, El::F5FixCard(1));
        click(&mut game, El::F5FixCard(4));
        assert!(game.expedition.floor5_diagnosed(4));
        click(&mut game, El::Chip(Verb::Prove));
        click(&mut game, El::Seal);
        assert!(game.armed.is_some());
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor5.chambers[4].state,
            ChamberState::Repaired
        );
        // The FOE — the Thing Behind the Veil.
        click(&mut game, El::TabFloor);
        click(&mut game, El::DoorFloor4);
        click(&mut game, El::DoorFloor5);
        click(&mut game, El::DoorFoe5);
        assert_eq!(game.screen, Screen::Floor5Foe);
        // Out of order: the growth cannot precede the loan.
        click(&mut game, El::F5Exhibit(1));
        assert!(!game.expedition.floor5.foe.exhibits[1]);
        assert_eq!(game.status_kind, StatusKind::Refusal);
        click(&mut game, El::F5Exhibit(0));
        assert_eq!(game.expedition.floor5.foe.state, FoeState::Exposed);
        click(&mut game, El::F5Exhibit(1));
        click(&mut game, El::F5Exhibit(2));
        assert!(game.expedition.floor5_foe_proof_complete());
        for case in 0..5u8 {
            click(&mut game, El::F5Case(case));
        }
        assert!(game.expedition.floor5.foe.gate_passed);
        // The seal refuses until the card stands rewritten.
        click(&mut game, El::Seal);
        assert!(game.armed.is_none());
        click(&mut game, El::F5FoeCard(0));
        click(&mut game, El::F5FoeCard(1));
        click(&mut game, El::F5FoeCard(1));
        click(&mut game, El::F5FoeCard(2));
        assert!(game.expedition.floor5_foe_repair_ok());
        click(&mut game, El::Seal);
        assert!(game.armed.is_some());
        click(&mut game, El::SealConfirm);
        assert_eq!(game.expedition.floor5.foe.state, FoeState::Fallen);
        assert!(game.expedition.floor5_complete());
        assert!(
            game.expedition
                .codex
                .iter()
                .any(|stone| stone == content::ICE_STONE)
        );
        assert!(
            game.expedition
                .pack
                .iter()
                .any(|loot| loot == content::VEILWALKERS_BUFFER)
        );
    }

    /// Floor 5 Step 3, driven on the GUI surface: the Contract
    /// Cards are cycled line by line to the checkable
    /// phrasings, and the Split Beam is seamed, refused at the
    /// over-reach, worked on both halves, and dropped in the
    /// card's order — both chambers through the seal.
    #[test]
    fn floor5_chambers_three_and_four_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        fn to_floor5_hub(game: &mut Game) {
            game.screen = Screen::Hub;
            game.expedition.foe.state = FoeState::Fallen;
            game.expedition.foe.gate_passed = true;
            game.expedition.floor2.foe.state = FoeState::Fallen;
            game.expedition.floor3.foe.gate_passed = true;
            for chamber in game.expedition.floor2.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            for chamber in game.expedition.floor4.chambers.iter_mut() {
                chamber.state = ChamberState::Repaired;
            }
            game.expedition.floor4.foe.state = FoeState::Fallen;
            click(game, El::DoorFloor4);
            click(game, El::DoorFloor5);
            assert_eq!(game.screen, Screen::Floor5Hub);
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        to_floor5_hub(&mut game);
        // Chamber 3 — the Contract Cards.
        click(&mut game, El::Floor5Door(2));
        click(&mut game, El::F5Watch);
        for (tool, (_, _, key)) in content::CARD_TOOLS.iter().enumerate() {
            for (line, checkable) in key.iter().enumerate() {
                for _ in 0..*checkable {
                    click(&mut game, El::F5CardLine(tool as u8, line as u8));
                }
            }
        }
        assert!(game.expedition.floor5_diagnosed(2));
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor5.chambers[2].state,
            ChamberState::Repaired
        );
        // Chamber 4 — the Split Beam.
        click(&mut game, El::TabFloor);
        to_floor5_hub(&mut game);
        click(&mut game, El::Floor5Door(3));
        click(&mut game, El::F5Watch);
        // A right-first drop before the seam is refused outright.
        click(&mut game, El::F5DropRight);
        assert_eq!(
            game.expedition.floor5.chambers[3].work.dropped,
            [false, false]
        );
        click(&mut game, El::F5SplitUp);
        click(&mut game, El::F5SplitUp);
        click(&mut game, El::F5SplitUp);
        click(&mut game, El::F5Seam);
        assert!(game.expedition.floor5.chambers[3].work.seamed);
        // The right half cannot come down before the left.
        click(&mut game, El::F5Reach);
        click(&mut game, El::F5WorkHalves);
        click(&mut game, El::F5DropRight);
        assert_eq!(
            game.expedition.floor5.chambers[3].work.dropped,
            [false, false]
        );
        click(&mut game, El::F5DropLeft);
        click(&mut game, El::F5DropRight);
        assert!(game.expedition.floor5_diagnosed(3));
        game.do_verb(Verb::Prove);
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor5.chambers[3].state,
            ChamberState::Repaired
        );
    }
    /// Floor 4 Step 3, driven on the GUI surface: the crests
    /// are cut to their niches and measured, and the treaty
    /// wall is seated, proven, and its book amended — both
    /// chambers through the seal.
    /// Regression (D-1189 fold-in): Floor 3's chambers lay
    /// out a ResetChamber button whose press used to fall
    /// through to the match's catch-all — the reset now
    /// works, and hint usage stays on the record.
    #[test]
    fn floor3_chamber_reset_button_resets_the_work() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        // Floor 3's prerequisite: both earlier FOEs fallen.
        game.expedition.foe.state = FoeState::Fallen;
        game.expedition.foe.gate_passed = true;
        game.expedition.floor2.foe.state = FoeState::Fallen;
        game.screen = Screen::Hub;
        click(&mut game, El::DoorFloor2);
        click(&mut game, El::DoorFloor3);
        assert_eq!(game.screen, Screen::Floor3Hub);
        click(&mut game, El::Floor3Door(0));
        click(&mut game, El::F3Watch);
        click(&mut game, El::F3Pair(0));
        {
            let work = &game.expedition.floor3.chambers[0].work;
            assert!(work.watched);
            assert_eq!(work.pair_choices[0], Some(0));
        }
        game.expedition.floor3_view_hint(0);
        click(&mut game, El::ResetChamber);
        let progress = &game.expedition.floor3.chambers[0];
        assert_eq!(progress.state, ChamberState::Unworked);
        assert!(!progress.work.watched);
        assert_eq!(progress.work.pair_choices[0], None);
        assert_eq!(progress.hints_used, 1, "hint rungs stay on the record");
    }

    #[test]
    fn floor4_chambers_3_and_4_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        // The stairs stand lit (the Step 1 fixture).
        game.expedition.foe.state = FoeState::Fallen;
        game.expedition.foe.gate_passed = true;
        game.expedition.floor2.foe.state = FoeState::Fallen;
        game.expedition.floor3.foe.gate_passed = true;
        for chamber in game.expedition.floor2.chambers.iter_mut() {
            chamber.state = ChamberState::Repaired;
        }
        game.screen = Screen::Hub;
        click(&mut game, El::DoorFloor4);
        assert_eq!(game.screen, Screen::Floor4Hub);
        // Chamber 3 — the Seal Stones.
        click(&mut game, El::Floor4Door(2));
        assert_eq!(game.screen, Screen::Floor4Chamber(2));
        click(&mut game, El::F4Watch);
        for _ in 0..3 {
            click(&mut game, El::F4Crest(0));
        }
        click(&mut game, El::F4CrestProve(0));
        for _ in 0..2 {
            click(&mut game, El::F4Crest(1));
        }
        click(&mut game, El::F4CrestProve(1));
        for _ in 0..3 {
            click(&mut game, El::F4Crest(2));
        }
        click(&mut game, El::F4CrestProve(2));
        assert!(game.expedition.floor4_diagnosed(2));
        click(&mut game, El::Chip(Verb::Prove));
        click(&mut game, El::Seal);
        assert!(game.armed.is_some());
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor4.chambers[2].state,
            ChamberState::Repaired
        );
        // Chamber 4 — the treaty wall.
        click(&mut game, El::TabFloor);
        click(&mut game, El::DoorFloor4);
        click(&mut game, El::Floor4Door(3));
        assert_eq!(game.screen, Screen::Floor4Chamber(3));
        click(&mut game, El::F4Watch);
        for stone in 0..4u8 {
            click(&mut game, El::F4TreatySeat(stone));
        }
        click(&mut game, El::F4TreatyProve);
        assert!(game.expedition.floor4.chambers[3].work.treaty_proven);
        assert!(!game.expedition.floor4_diagnosed(3));
        for _ in 0..6 {
            click(&mut game, El::F4PromiseUp);
        }
        assert!(game.expedition.floor4_diagnosed(3));
        click(&mut game, El::Chip(Verb::Prove));
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(game.expedition.floor4_chambers_repaired(), 2);
    }

    /// Driven playthrough: Floor 4's first two chambers on
    /// the GUI surface — the slate committed by steppers and
    /// graded by the dropped line (two surprises annotated),
    /// and the wall seated stone by stone to its least span.
    #[test]
    fn floor4_chambers_1_and_2_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        fn back_to_galleries(game: &mut Game) {
            click(game, El::TabFloor);
            click(game, El::DoorFloor4);
            assert_eq!(game.screen, Screen::Floor4Hub);
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        // The stairs stand lit (the Step 1 fixture).
        game.expedition.foe.state = FoeState::Fallen;
        game.expedition.foe.gate_passed = true;
        game.expedition.floor2.foe.state = FoeState::Fallen;
        game.expedition.floor3.foe.gate_passed = true;
        for chamber in game.expedition.floor2.chambers.iter_mut() {
            chamber.state = ChamberState::Repaired;
        }
        game.screen = Screen::Hub;
        click(&mut game, El::DoorFloor4);
        assert_eq!(game.screen, Screen::Floor4Hub);

        // Chamber 1 — the bench. True slates are (size,
        // align-presses): the align stepper walks 1,2,4,8,16,
        // so alignment A takes its position + 1 presses.
        click(&mut game, El::Floor4Door(0));
        assert_eq!(game.screen, Screen::Floor4Chamber(0));
        click(&mut game, El::F4Watch);
        // (stone, size presses, align presses, annotate presses)
        let slate: [(u8, u32, u32, u32); 6] = [
            (0, 1, 1, 0),  // u8: 1 · 1, true
            (1, 5, 3, 2),  // (u8, u32): slate 5 · 4 — surprise, annotate to 1
            (2, 16, 4, 0), // &str: 16 · 8, true
            (3, 2, 1, 0),  // Option<u8>: 2 · 1, true
            (4, 16, 4, 2), // Option<&u64>: slate 16 · 8 — surprise, annotate to 1
            (5, 24, 4, 0), // Vec<u8>: 24 · 8, true
        ];
        for (stone, sizes, aligns, annotates) in slate {
            click(&mut game, El::F4Stone(stone));
            for _ in 0..sizes {
                click(&mut game, El::F4SizeUp);
            }
            for _ in 0..aligns {
                click(&mut game, El::F4AlignUp);
            }
            click(&mut game, El::F4DropLine);
            for _ in 0..annotates {
                click(&mut game, El::F4Annotate);
            }
        }
        assert!(game.expedition.floor4_diagnosed(0));
        click(&mut game, El::Chip(Verb::Prove));
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor4.chambers[0].state,
            ChamberState::Repaired
        );
        back_to_galleries(&mut game);

        // Chamber 2 — the wall seated to its least span:
        // beam, plate, rod, shim, pin.
        click(&mut game, El::Floor4Door(1));
        assert_eq!(game.screen, Screen::Floor4Chamber(1));
        click(&mut game, El::F4Watch);
        for stone in [1u8, 2, 4, 3, 0] {
            click(&mut game, El::F4Seat(stone));
        }
        assert!(game.expedition.floor4_diagnosed(1));
        click(&mut game, El::Chip(Verb::Prove));
        click(&mut game, El::Seal);
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor4.chambers[1].state,
            ChamberState::Repaired
        );
        assert_eq!(game.expedition.floor4_chambers_repaired(), 2);
    }

    /// The general pointer path still works outside overlays:
    /// a hub door opens its chamber — and the held first
    /// chamber opens its battle (PROGRAMME.md §13).
    #[test]
    fn hub_door_answers_the_pointer() {
        let mut game = Game::new();
        game.begin();
        let rect = geom::door_chamber(0);
        game.pointer_down(rect.cx(), rect.cy());
        game.pointer_up(rect.cx(), rect.cy());
        assert_eq!(game.screen, Screen::Battle);
    }

    /// Floor 4 Step 4, driven on the GUI surface: the hollow
    /// stones are filled, tagged, read, and repaired through
    /// the seal — with the referee's catch landing on the way —
    /// and the Crooked Foundation is taken down, re-surveyed,
    /// exhibited, re-cut in both sets, and struck through its
    /// door on Floor 4's hub.
    #[test]
    fn floor4_chamber_5_and_the_foundation_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        // The stairs stand lit (the Step 1 fixture).
        game.expedition.foe.state = FoeState::Fallen;
        game.expedition.foe.gate_passed = true;
        game.expedition.floor2.foe.state = FoeState::Fallen;
        game.expedition.floor3.foe.gate_passed = true;
        for chamber in game.expedition.floor2.chambers.iter_mut() {
            chamber.state = ChamberState::Repaired;
        }
        game.screen = Screen::Hub;
        click(&mut game, El::DoorFloor4);
        assert_eq!(game.screen, Screen::Floor4Hub);
        // Chamber 5 — the Hollow Stones.
        click(&mut game, El::Floor4Door(4));
        assert_eq!(game.screen, Screen::Floor4Chamber(4));
        click(&mut game, El::F4Watch);
        // A use on the part-filled blank is caught, and the
        // catch stays on the record.
        click(&mut game, El::F4Cell(0));
        click(&mut game, El::F4UseBlank);
        assert_eq!(game.expedition.floor4.chambers[4].work.referee_catches, 1);
        assert!(!game.expedition.floor4.chambers[4].work.blank_used);
        for cell in 1..4u8 {
            click(&mut game, El::F4Cell(cell));
        }
        click(&mut game, El::F4UseBlank);
        assert!(game.expedition.floor4.chambers[4].work.blank_used);
        // Stone 0 takes the number, tagged a number; stone 1
        // takes the ratio, tagged a ratio.
        click(&mut game, El::F4Fill(0));
        click(&mut game, El::F4Tag(0));
        click(&mut game, El::F4Fill(1));
        click(&mut game, El::F4Fill(1));
        click(&mut game, El::F4Tag(1));
        click(&mut game, El::F4Tag(1));
        click(&mut game, El::F4Read(0));
        click(&mut game, El::F4Read(1));
        assert!(game.expedition.floor4_diagnosed(4));
        click(&mut game, El::Chip(Verb::Prove));
        click(&mut game, El::Seal);
        assert!(game.armed.is_some());
        click(&mut game, El::SealConfirm);
        assert_eq!(
            game.expedition.floor4.chambers[4].state,
            ChamberState::Repaired
        );
        // The FOE — the Crooked Foundation.
        click(&mut game, El::TabFloor);
        click(&mut game, El::DoorFloor4);
        click(&mut game, El::DoorFoe4);
        assert_eq!(game.screen, Screen::Floor4Foe);
        click(&mut game, El::F4BookTake);
        assert_eq!(game.expedition.floor4.foe.state, FoeState::Exposed);
        for entry in 0..5u8 {
            click(&mut game, El::F4Measure(entry));
        }
        for entry in [1u8, 3, 4] {
            click(&mut game, El::F4Exhibit(entry));
        }
        assert!(game.expedition.floor4_foe_proof_complete());
        // The seal refuses before the re-cut stands verified.
        click(&mut game, El::Seal);
        assert!(game.armed.is_none());
        for stone in 0..4u8 {
            click(&mut game, El::F4ForeignSeat(stone));
        }
        click(&mut game, El::F4ForeignProve);
        assert!(game.expedition.floor4.foe.foreign_proven);
        assert!(!game.expedition.floor4.foe.gate_passed);
        for stone in [1u8, 2, 3, 0] {
            click(&mut game, El::F4FreeSeat(stone));
        }
        click(&mut game, El::F4FreeProve);
        assert!(game.expedition.floor4.foe.gate_passed);
        click(&mut game, El::Seal);
        assert!(game.armed.is_some());
        click(&mut game, El::SealConfirm);
        assert_eq!(game.expedition.floor4.foe.state, FoeState::Fallen);
        assert!(
            game.expedition
                .codex
                .iter()
                .any(|stone| stone == content::BRASS_EYE_STONE)
        );
        assert!(
            game.expedition
                .pack
                .iter()
                .any(|loot| loot == content::PLUMB_LINE)
        );
    }

    /// Floor 4 Step 5 — the shipped whole-floor playthrough:
    /// all five galleries and the Crooked Foundation, played
    /// end to end on the GUI surface from the stairs-lit
    /// fixture, with no state touched except through clicks.
    /// The floor completes here: five chambers repaired at
    /// full standard (no hint spent anywhere), the FOE
    /// fallen, its stone and its loot in hand.
    #[test]
    fn floor4_whole_floor_played_on_the_gui() {
        fn click(game: &mut Game, el: El) {
            // Shell UI rung: the tabs and verb chips live in the
            // pop-up menu now — a pointer player opens it first.
            if matches!(
                el,
                El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
            ) && game.overlay == Overlay::None
            {
                click(game, El::TabMenu);
            }
            let rect = layout(game)
                .iter()
                .find(|(found, _)| *found == el)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
            game.pointer_down(rect.cx(), rect.cy());
            game.pointer_up(rect.cx(), rect.cy());
        }
        fn back_to_galleries(game: &mut Game) {
            click(game, El::TabFloor);
            click(game, El::DoorFloor4);
            assert_eq!(game.screen, Screen::Floor4Hub);
        }
        fn seal_the_chamber(game: &mut Game, index: usize) {
            click(game, El::Chip(Verb::Prove));
            click(game, El::Seal);
            assert!(game.armed.is_some());
            click(game, El::SealConfirm);
            assert_eq!(
                game.expedition.floor4.chambers[index].state,
                ChamberState::Repaired
            );
        }
        let mut game = Game::new();
        game.begin();
        game.io = None;
        // The stairs stand lit (the Step 1 fixture).
        game.expedition.foe.state = FoeState::Fallen;
        game.expedition.foe.gate_passed = true;
        game.expedition.floor2.foe.state = FoeState::Fallen;
        game.expedition.floor3.foe.gate_passed = true;
        for chamber in game.expedition.floor2.chambers.iter_mut() {
            chamber.state = ChamberState::Repaired;
        }
        game.screen = Screen::Hub;
        click(&mut game, El::DoorFloor4);
        assert_eq!(game.screen, Screen::Floor4Hub);

        // Chamber 1 — the Surveyor's Bench.
        click(&mut game, El::Floor4Door(0));
        assert_eq!(game.screen, Screen::Floor4Chamber(0));
        click(&mut game, El::F4Watch);
        // (stone, size presses, align presses, annotate presses)
        let slate: [(u8, u32, u32, u32); 6] = [
            (0, 1, 1, 0),  // u8: 1 · 1, true
            (1, 5, 3, 2),  // (u8, u32): slate 5 · 4 — surprise, annotate to 1
            (2, 16, 4, 0), // &str: 16 · 8, true
            (3, 2, 1, 0),  // Option<u8>: 2 · 1, true
            (4, 16, 4, 2), // Option<&u64>: slate 16 · 8 — surprise, annotate to 1
            (5, 24, 4, 0), // Vec<u8>: 24 · 8, true
        ];
        for (stone, sizes, aligns, annotates) in slate {
            click(&mut game, El::F4Stone(stone));
            for _ in 0..sizes {
                click(&mut game, El::F4SizeUp);
            }
            for _ in 0..aligns {
                click(&mut game, El::F4AlignUp);
            }
            click(&mut game, El::F4DropLine);
            for _ in 0..annotates {
                click(&mut game, El::F4Annotate);
            }
        }
        assert!(game.expedition.floor4_diagnosed(0));
        seal_the_chamber(&mut game, 0);
        back_to_galleries(&mut game);

        // Chamber 2 — the Alignment Wall at its least span.
        click(&mut game, El::Floor4Door(1));
        assert_eq!(game.screen, Screen::Floor4Chamber(1));
        click(&mut game, El::F4Watch);
        for stone in [1u8, 2, 4, 3, 0] {
            click(&mut game, El::F4Seat(stone));
        }
        assert!(game.expedition.floor4_diagnosed(1));
        seal_the_chamber(&mut game, 1);
        back_to_galleries(&mut game);

        // Chamber 3 — the Seal Stones.
        click(&mut game, El::Floor4Door(2));
        assert_eq!(game.screen, Screen::Floor4Chamber(2));
        click(&mut game, El::F4Watch);
        for _ in 0..3 {
            click(&mut game, El::F4Crest(0));
        }
        click(&mut game, El::F4CrestProve(0));
        for _ in 0..2 {
            click(&mut game, El::F4Crest(1));
        }
        click(&mut game, El::F4CrestProve(1));
        for _ in 0..3 {
            click(&mut game, El::F4Crest(2));
        }
        click(&mut game, El::F4CrestProve(2));
        assert!(game.expedition.floor4_diagnosed(2));
        seal_the_chamber(&mut game, 2);
        back_to_galleries(&mut game);

        // Chamber 4 — the Treaty Wall.
        click(&mut game, El::Floor4Door(3));
        assert_eq!(game.screen, Screen::Floor4Chamber(3));
        click(&mut game, El::F4Watch);
        for stone in 0..4u8 {
            click(&mut game, El::F4TreatySeat(stone));
        }
        click(&mut game, El::F4TreatyProve);
        assert!(!game.expedition.floor4_diagnosed(3));
        for _ in 0..6 {
            click(&mut game, El::F4PromiseUp);
        }
        assert!(game.expedition.floor4_diagnosed(3));
        seal_the_chamber(&mut game, 3);
        back_to_galleries(&mut game);

        // Chamber 5 — the Hollow Stones.
        click(&mut game, El::Floor4Door(4));
        assert_eq!(game.screen, Screen::Floor4Chamber(4));
        click(&mut game, El::F4Watch);
        click(&mut game, El::F4Cell(0));
        click(&mut game, El::F4UseBlank);
        assert_eq!(game.expedition.floor4.chambers[4].work.referee_catches, 1);
        for cell in 1..4u8 {
            click(&mut game, El::F4Cell(cell));
        }
        click(&mut game, El::F4UseBlank);
        click(&mut game, El::F4Fill(0));
        click(&mut game, El::F4Tag(0));
        click(&mut game, El::F4Fill(1));
        click(&mut game, El::F4Fill(1));
        click(&mut game, El::F4Tag(1));
        click(&mut game, El::F4Tag(1));
        assert!(game.expedition.floor4_diagnosed(4));
        seal_the_chamber(&mut game, 4);
        back_to_galleries(&mut game);
        assert_eq!(game.expedition.floor4_chambers_repaired(), 5);

        // The FOE — the Crooked Foundation.
        click(&mut game, El::DoorFoe4);
        assert_eq!(game.screen, Screen::Floor4Foe);
        click(&mut game, El::F4BookTake);
        for entry in 0..5u8 {
            click(&mut game, El::F4Measure(entry));
        }
        for entry in [1u8, 3, 4] {
            click(&mut game, El::F4Exhibit(entry));
        }
        assert!(game.expedition.floor4_foe_proof_complete());
        click(&mut game, El::Seal);
        assert!(game.armed.is_none(), "the re-cut is not yet verified");
        for stone in 0..4u8 {
            click(&mut game, El::F4ForeignSeat(stone));
        }
        click(&mut game, El::F4ForeignProve);
        for stone in [1u8, 2, 3, 0] {
            click(&mut game, El::F4FreeSeat(stone));
        }
        click(&mut game, El::F4FreeProve);
        assert!(game.expedition.floor4.foe.gate_passed);
        click(&mut game, El::Seal);
        assert!(game.armed.is_some());
        click(&mut game, El::SealConfirm);
        assert_eq!(game.expedition.floor4.foe.state, FoeState::Fallen);

        // The floor stands complete, at full standard.
        assert!(game.expedition.floor4_complete());
        assert!(
            game.expedition
                .floor4
                .chambers
                .iter()
                .all(|chamber| chamber.facet),
            "no hint was spent: every chamber keeps its facet"
        );
        assert!(
            game.expedition
                .codex
                .iter()
                .any(|stone| stone == content::BRASS_EYE_STONE)
        );
        assert!(
            game.expedition
                .pack
                .iter()
                .any(|loot| loot == content::PLUMB_LINE)
        );
    }
}

#[cfg(test)]
mod floor9_scaffolding_tests {
    use super::*;
    fn overlap(a: Rect, b: Rect) -> bool {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    }
    #[test]
    fn floor9_door_geometry_and_pointer_entry() {
        let door = geom::door_floor9();
        assert_eq!((door.w, door.h), (124.0, 124.0));
        let mut game = Game::new();
        game.expedition =
            Expedition::load_json(include_str!("../tests/fixtures/floor7-earned.json")).unwrap();
        game.screen = Screen::Floor5Hub;
        for (el, rect) in layout(&game) {
            if matches!(
                el,
                El::CampStone | El::DoorFoe5 | El::DoorFloor6 | El::DoorFloor7 | El::Floor5Door(_)
            ) {
                assert!(!overlap(door, rect), "{el:?}");
            }
        }
        assert!(!overlap(door, rects::PANEL));
        // Reserved free rectangle for F10; no F10 element is created.
        assert!(!overlap(door, Rect::new(40.0, 150.0, 124.0, 124.0)));
        game.pointer_down(door.cx(), door.cy());
        game.pointer_up(door.cx(), door.cy());
        assert_eq!(game.screen, Screen::Floor9Hub);
        let first = geom::door_chamber(0);
        game.pointer_down(first.cx(), first.cy());
        game.pointer_up(first.cx(), first.cy());
        assert_eq!(game.screen, Screen::Floor9Chamber(0));
        assert!(
            game.reading_text(ReadingKind::Inscription)
                .contains("capacity")
        );
        game.activate(El::F9Return);
        assert_eq!(game.screen, Screen::Floor9Hub);
    }
    #[test]
    fn floor9_header_covers_all_chambers_and_hint_rungs() {
        let mut game = Game::new();
        for index in 0..5 {
            let meta = &content::HOARD_CHAMBERS[index];
            assert!(!meta.name.is_empty() && !meta.slot_wants.is_empty());
            assert!(!content::FLOOR9_CHAMBER_INTROS[index].is_empty());
            assert!(!content::F9_EXAMINE_TEXTS[index].is_empty());
            game.screen = Screen::Floor9Chamber(index);
            game.overlay = Overlay::None;
            game.do_verb(Verb::Hint);
            for rung in 1..=4 {
                assert_eq!(game.hint_showing, rung);
                assert!(
                    game.reading_text(ReadingKind::Hint)
                        .contains(content::floor9_chamber_hints(index)[usize::from(rung - 1)])
                );
                game.activate(El::HintDeeper);
            }
            assert_eq!(game.expedition.floor9.chambers[index].hints_used, 4);
        }
    }
    #[test]
    fn floor9_barred_and_ordered_doors_refuse() {
        let mut game = Game::new();
        game.screen = Screen::Floor5Hub;
        game.activate(El::DoorFloor9);
        assert_eq!(game.screen, Screen::Floor5Hub);
        assert!(game.status.contains("Veilworks"));
        game.screen = Screen::Floor9Hub;
        for index in [1, 4, 255] {
            game.activate(El::Floor9Door(index));
            assert_eq!(game.screen, Screen::Floor9Hub);
        }
        game.screen = Screen::Hub;
        game.activate(El::Floor9Door(0));
        assert_eq!(game.screen, Screen::Hub);
    }
    #[test]
    fn floor9_scaffolding_cannot_file_proof_or_strike() {
        let mut game = Game::new();
        game.screen = Screen::Floor9Chamber(0);
        game.do_verb(Verb::Prove);
        game.activate(El::Seal);
        assert_eq!(
            game.expedition.floor9.chambers[0].state,
            ChamberState::Unworked
        );
        assert_eq!(game.expedition.floor9.foe.state, FoeState::Standing);
        assert!(!game.expedition.floor9.chambers[0].facet);
    }
    #[test]
    fn floor10_door_geometry_and_pointer_entry() {
        let door = geom::door_floor10();
        assert_eq!((door.w, door.h), (124.0, 124.0));
        assert!(!overlap(door, geom::door_floor9()));
        assert!(!overlap(door, geom::door_floor7()));
        let mut game = Game::new();
        game.screen = Screen::Floor5Hub;
        for (el, rect) in layout(&game) {
            if matches!(
                el,
                El::CampStone
                    | El::DoorFoe5
                    | El::DoorFloor6
                    | El::DoorFloor7
                    | El::DoorFloor9
                    | El::Floor5Door(_)
            ) {
                assert!(!overlap(door, rect), "{el:?}");
            }
        }
        assert!(!overlap(door, rects::PANEL));
        game.expedition.floor4.foe.state = FoeState::Fallen;
        game.expedition.floor5.foe.state = FoeState::Fallen;
        game.expedition.floor6.foe.state = FoeState::Fallen;
        game.expedition.floor7.foe.state = FoeState::Fallen;
        game.pointer_down(door.cx(), door.cy());
        game.pointer_up(door.cx(), door.cy());
        assert_eq!(game.screen, Screen::Floor10Hub);
        let first = geom::door_chamber(0);
        game.pointer_down(first.cx(), first.cy());
        game.pointer_up(first.cx(), first.cy());
        assert_eq!(game.screen, Screen::Floor10Chamber(0));
        game.activate(El::F10Return);
        assert_eq!(game.screen, Screen::Floor10Hub);
    }

    #[test]
    fn floor10_barred_and_ordered_doors_refuse() {
        let mut game = Game::new();
        game.screen = Screen::Floor5Hub;
        game.activate(El::DoorFloor10);
        assert_eq!(game.screen, Screen::Floor5Hub);
        assert!(game.status.contains("Stratum II wardens"));
        game.screen = Screen::Floor10Hub;
        for index in [1, 4, 255] {
            game.activate(El::Floor10Door(index));
            assert_eq!(game.screen, Screen::Floor10Hub);
        }
        game.screen = Screen::Hub;
        game.activate(El::Floor10Door(0));
        assert_eq!(game.screen, Screen::Hub);
    }
}

/// One geometry source for drawing and hit-testing. Work is in the side panel.
pub fn floor9_controls(game: &Game, chamber: usize) -> Vec<(El, Rect, String)> {
    let mut out = vec![];
    if chamber > 4 {
        return out;
    }
    let w = &game.expedition.floor9.chambers[chamber].work;
    if chamber == 4 {
        out.push((
            El::F9Watch,
            Rect::new(380.0, 100.0, 376.0, 32.0),
            "Read seven-block diagnosis".into(),
        ));
        out.push((
            El::F9Suite,
            Rect::new(380.0, 150.0, 376.0, 32.0),
            format!("Walk unchanged suite: {}", w.suite_walked),
        ));
        for i in 0..8u8 {
            out.push((
                El::F9Block(i),
                Rect::new(808.0, 194.0 + f32::from(i) * 28.0, 436.0, 26.0),
                format!(
                    "{}: block {}",
                    content::PACK_ITEMS[usize::from(i)].name,
                    w.blocks[usize::from(i)]
                ),
            ));
        }
        out.push((
            El::F9LastMile,
            Rect::new(380.0, 390.0, 376.0, 32.0),
            format!(
                "Last mile: {}",
                content::PACK_ITEMS[usize::from(w.last_mile).min(7)].name
            ),
        ));
        out.push((
            El::F9Find,
            Rect::new(380.0, 434.0, 376.0, 32.0),
            "Find and intern last mile".into(),
        ));
    }
    if chamber == 2 {
        out.push((
            El::F9Place,
            Rect::new(380.0, 100.0, 376.0, 32.0),
            "Place five keys".into(),
        ));
        for row in 0..5u8 {
            out.push((
                El::F9Probe(row),
                Rect::new(808.0, 194.0 + f32::from(row) * 40.0, 436.0, 34.0),
                format!(
                    "Key {} probes: {}",
                    content::F9_CELLAR_KEYS[usize::from(row)],
                    w.probes[usize::from(row)]
                ),
            ));
        }
        out.push((
            El::F9FloodCost,
            Rect::new(808.0, 394.0, 436.0, 34.0),
            format!("Flood total cost: {}", w.flood_cost),
        ));
        out.push((
            El::F9Flood,
            Rect::new(380.0, 450.0, 376.0, 32.0),
            "Run four-key flood".into(),
        ));
        out.push((
            El::F9Judge,
            Rect::new(808.0, 454.0, 214.0, 30.0),
            "Judge probe record".into(),
        ));
    } else if chamber == 3 {
        out.push((
            El::F9StewardPrediction,
            Rect::new(808.0, 194.0, 436.0, 34.0),
            format!(
                "Predict allocations: {}{}",
                w.predicted,
                if w.steward_missed { " (locked)" } else { "" }
            ),
        ));
        out.push((
            El::F9StewardRun,
            Rect::new(808.0, 234.0, 436.0, 34.0),
            "Run / check prediction".into(),
        ));
        if w.steward_missed {
            out.push((
                El::F9StewardCycle,
                Rect::new(808.0, 294.0, 436.0, 34.0),
                format!("Name operation: {} (cycle)", game.f9_operation + 1),
            ));
            out.push((
                El::F9StewardName,
                Rect::new(808.0, 334.0, 436.0, 34.0),
                "File attribution".into(),
            ));
        }
    }
    if chamber < 2 {
        out.push((
            El::F9Watch,
            Rect::new(380.0, 100.0, 376.0, 32.0),
            "Read the exhibit".into(),
        ));
        if chamber == 0 {
            for row in 0..8u8 {
                for field in 0..2u8 {
                    out.push((
                        El::F9Prediction(row, field),
                        Rect::new(
                            808.0 + f32::from(field) * 222.0,
                            194.0 + f32::from(row) * 32.0,
                            214.0,
                            28.0,
                        ),
                        format!(
                            "Push {} {}: {}",
                            row + 1,
                            if field == 0 { "len" } else { "cap" },
                            w.predictions[usize::from(row)][usize::from(field)]
                        ),
                    ));
                }
            }
            out.push((
                El::F9Judge,
                Rect::new(808.0, 454.0, 214.0, 30.0),
                "Judge trace".into(),
            ));
        } else {
            for row in 0..6u8 {
                let y = 194.0 + f32::from(row) * 40.0;
                out.push((
                    El::F9Slot(row),
                    Rect::new(808.0, y, 214.0, 34.0),
                    format!(
                        "{} slot: {}",
                        content::F9_NODES[usize::from(row)],
                        w.slots[usize::from(row)]
                    ),
                ));
                out.push((
                    El::F9Next(row),
                    Rect::new(1030.0, y, 214.0, 34.0),
                    format!("Slot {row} next: {}", w.nexts[usize::from(row)]),
                ));
            }
        }
    }
    out.push((
        El::Chip(Verb::Prove),
        Rect::new(1030.0, 454.0, 214.0, 30.0),
        "File proof".into(),
    ));
    out
}

/// Pointer controls for Floor 10 chambers 0-3, with authored labels.
pub fn floor10_controls(game: &Game, chamber: usize) -> Vec<(El, Rect, String)> {
    let mut out: Vec<(El, Rect, String)> = Vec::new();
    if chamber > 4 {
        return out;
    }
    let w = &game.expedition.floor10.chambers[chamber].work;
    out.push((
        El::F10Watch,
        Rect::new(380.0, 100.0, 376.0, 32.0),
        "Read the exhibit".to_string(),
    ));
    match chamber {
        0 => {
            out.push((
                El::F10Cross(0),
                Rect::new(380.0, 150.0, 376.0, 32.0),
                format!("Walk the value across: {}", w.crossed[0]),
            ));
            out.push((
                El::F10Cross(1),
                Rect::new(380.0, 194.0, 376.0, 32.0),
                format!("Walk the value back: {}", w.crossed[1]),
            ));
            for side in 0..2u8 {
                let idx = w.layouts[side as usize] as usize;
                out.push((
                    El::F10Layout(side),
                    Rect::new(808.0, 194.0 + f32::from(side) * 44.0, 436.0, 34.0),
                    format!(
                        "{} side states: {}",
                        if side == 0 { "Near" } else { "Far" },
                        content::TREATY_LAYOUT_STATEMENTS[side as usize][idx]
                    ),
                ));
            }
        }
        2 => {
            out.push((
                El::F10Price,
                Rect::new(380.0, 150.0, 376.0, 32.0),
                format!("Price the unpriced callback: {}", w.priced),
            ));
            for cb in 0..5u8 {
                let idx = w.outcomes[cb as usize] as usize;
                out.push((
                    El::F10Outcome(cb),
                    Rect::new(808.0, 194.0 + f32::from(cb) * 40.0, 436.0, 34.0),
                    format!(
                        "{}: {}",
                        content::TREATY_CALLBACKS[cb as usize],
                        content::TREATY_OUTCOME_NAMES[idx]
                    ),
                ));
            }
        }
        3 => {
            for good in 0..3u8 {
                let idx = w.terms[good as usize] as usize;
                out.push((
                    El::F10Term(good),
                    Rect::new(808.0, 194.0 + f32::from(good) * 40.0, 436.0, 34.0),
                    format!(
                        "{}: {}",
                        content::TREATY_GOODS[good as usize],
                        content::TREATY_TERM_CLAUSES[good as usize][idx]
                    ),
                ));
            }
        }
        4 => {
            out.push((
                El::F10Regenerate,
                Rect::new(380.0, 150.0, 376.0, 32.0),
                format!("Regenerate the manifest: {}", w.regenerated),
            ));
            for slot in 0..3u8 {
                let idx = w.wrapper[slot as usize] as usize;
                out.push((
                    El::F10Wrap(slot),
                    Rect::new(808.0, 194.0 + f32::from(slot) * 40.0, 436.0, 34.0),
                    format!(
                        "Wrapper slot {}: {}",
                        slot + 1,
                        content::TREATY_WRAPPER_PARTS[idx]
                    ),
                ));
            }
        }
        _ => {
            out.push((
                El::F10Twin,
                Rect::new(380.0, 150.0, 376.0, 32.0),
                format!("Walk the twin's failure: {}", w.twin_failed),
            ));
            for field in 0..4u8 {
                out.push((
                    El::F10Offset(field),
                    Rect::new(808.0, 194.0 + f32::from(field) * 40.0, 436.0, 34.0),
                    format!(
                        "{} offset: {}",
                        content::TREATY_STONE_FIELDS[field as usize],
                        w.offsets[field as usize]
                    ),
                ));
            }
            out.push((
                El::F10Judge,
                Rect::new(808.0, 394.0, 436.0, 34.0),
                "Judge the stone".to_string(),
            ));
        }
    }
    out.push((
        El::Chip(Verb::Prove),
        Rect::new(1030.0, 454.0, 214.0, 30.0),
        "File proof".to_string(),
    ));
    out
}

/// Actions on Floor 10's FOE screen.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TreatyAction {
    Exhibit(u8),
    Trial(u8),
    Sort(u8),
}

/// Pointer controls for Floor 10's FOE, with authored labels.
pub fn floor10_foe_controls(game: &Game) -> Vec<(El, Rect, String)> {
    use TreatyAction::*;
    let f = &game.expedition.floor10.foe;
    let mut out = vec![(
        El::F10Return,
        geom::floor10_return(),
        "Return to the Treaty".to_string(),
    )];
    for (i, name) in content::F10_EXHIBITS.iter().enumerate() {
        out.push((
            El::F10Foe(Exhibit(i as u8)),
            Rect::new(380.0, 150.0 + i as f32 * 44.0, 376.0, 36.0),
            format!(
                "{}: {} {}",
                i + 1,
                name,
                if f.exhibits[i] { "SEEN" } else { "" }
            ),
        ));
    }
    for i in 0..3u8 {
        out.push((
            El::F10Foe(Trial(i)),
            Rect::new(380.0, 342.0 + f32::from(i) * 44.0, 376.0, 36.0),
            format!("Treaty trial {}: {}", i + 1, f.trials[usize::from(i)]),
        ));
    }
    for (i, crossing) in crate::puzzles::TREATY_CROSSINGS.iter().enumerate() {
        out.push((
            El::F10Foe(Sort(i as u8)),
            Rect::new(808.0, 194.0 + i as f32 * 38.0, 436.0, 34.0),
            format!(
                "{} (looks {}): {}",
                crossing.name,
                content::TREATY_KIND_NAMES[usize::from(crossing.appearance)],
                content::TREATY_KIND_NAMES[usize::from(f.sort[i]).min(2)]
            ),
        ));
    }
    out
}

/// Actions on Floor 11's FOE screen.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuneAction {
    Exhibit(u8),
    CensusCount,
    CensusName(u8),
    ClassSize,
    Arrival,
    Trial(u8),
    Table(u8),
}

/// Pointer controls for Floor 11's FOE, with authored labels.
pub fn floor11_foe_controls(game: &Game) -> Vec<(El, Rect, String)> {
    use RuneAction::*;
    let f = &game.expedition.floor11.foe;
    let mut out = vec![(
        El::F11Return,
        geom::floor11_return(),
        "Return to the Second Tongue".to_string(),
    )];
    for (i, name) in content::F11_FOE_EXHIBITS.iter().enumerate() {
        out.push((
            El::F11Foe(Exhibit(i as u8)),
            Rect::new(380.0, 150.0 + i as f32 * 44.0, 376.0, 36.0),
            format!(
                "{}: {} {}",
                i + 1,
                name,
                if f.exhibits[i] { "SEEN" } else { "" }
            ),
        ));
    }
    for i in 0..5usize {
        out.push((
            El::F11Foe(Trial(i as u8)),
            Rect::new(380.0, 294.0 + i as f32 * 38.0, 376.0, 34.0),
            format!(
                "Trial {} — {}: {}",
                i + 1,
                content::RUNE_BRIEFS[i],
                f.trials[i]
            ),
        ));
    }
    out.push((
        El::F11Foe(CensusCount),
        Rect::new(808.0, 148.0, 436.0, 34.0),
        format!("Census count: {} (cycle 0-4)", f.census_count),
    ));
    for (i, name) in content::FOE_CENSUS_CANDIDATES.iter().enumerate() {
        out.push((
            El::F11Foe(CensusName(i as u8)),
            Rect::new(808.0, 190.0 + i as f32 * 34.0, 436.0, 30.0),
            format!(
                "Census: {} — {}",
                name,
                if f.census_names[i] {
                    "filed"
                } else {
                    "not filed"
                }
            ),
        ));
    }
    out.push((
        El::F11Foe(ClassSize),
        Rect::new(808.0, 330.0, 436.0, 30.0),
        format!("Default class size: {} (cycle 0-6)", f.class_size),
    ));
    out.push((
        El::F11Foe(Arrival),
        Rect::new(808.0, 368.0, 436.0, 30.0),
        format!(
            "Traveller {} arrives: {}",
            content::FOE_TRAVELLER,
            content::FOE_ARRIVAL_CANDIDATES[usize::from(f.arrival).min(4)]
        ),
    ));
    for (i, cell) in content::FOE_TABLE_CELLS.iter().enumerate() {
        out.push((
            El::F11Foe(Table(i as u8)),
            Rect::new(808.0, 416.0 + i as f32 * 32.0, 436.0, 30.0),
            if f.table[i] == content::FOE_TABLE_UNSET {
                format!("{}: still unnamed", cell)
            } else {
                format!("{}: {} roads", cell, f.table[i])
            },
        ));
    }
    out
}

/// Pointer actions for Floor 12's FOE screen.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CellAction {
    Exhibit(u8),
    LogLine(u8),
    Part(u8),
    OfferHalf,
}

/// Pointer controls for Floor 12's FOE, with authored labels.
pub fn floor12_foe_controls(game: &Game) -> Vec<(El, Rect, String)> {
    use CellAction::*;
    let f = &game.expedition.floor12.foe;
    let mut out = vec![(
        El::F12Return,
        geom::floor12_return(),
        "Return to the Cell".to_string(),
    )];
    for (i, name) in content::F12_FOE_EXHIBITS.iter().enumerate() {
        out.push((
            El::F12Foe(Exhibit(i as u8)),
            Rect::new(380.0, 150.0 + i as f32 * 44.0, 376.0, 36.0),
            format!(
                "{}: {} {}",
                i + 1,
                name,
                if f.exhibits[i] { "SEEN" } else { "" }
            ),
        ));
    }
    for i in 0..5usize {
        out.push((
            El::F12Foe(LogLine(i as u8)),
            Rect::new(380.0, 294.0 + i as f32 * 38.0, 376.0, 34.0),
            format!(
                "Log line {} — bells {}: {}",
                i + 1,
                content::BOOT_LOG_BELLS[i],
                if f.log[i] { "WALKED" } else { "not walked" }
            ),
        ));
    }
    out.push((
        El::F12Foe(OfferHalf),
        Rect::new(808.0, 148.0, 436.0, 34.0),
        format!(
            "Offer the gate a half-built dwelling: {}",
            if f.half_refused {
                "REFUSED"
            } else {
                "not offered"
            }
        ),
    ));
    for (i, part) in content::FOE_PARTS.iter().enumerate() {
        out.push((
            El::F12Foe(Part(i as u8)),
            Rect::new(808.0, 190.0 + i as f32 * 34.0, 436.0, 30.0),
            format!(
                "Assemble {} under the one contract: {}",
                part,
                if f.parts[i] {
                    "ASSEMBLED"
                } else {
                    "not assembled"
                }
            ),
        ));
    }
    out
}

#[cfg(test)]
mod floor9_step2_gui_tests {
    use super::*;
    fn click(g: &mut Game, el: El) {
        // Shell UI rung: the tabs and verb chips live in the
        // pop-up menu now — a pointer player opens it first.
        if matches!(
            el,
            El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
        ) && g.overlay == Overlay::None
        {
            click(g, El::TabMenu);
        }
        let r = layout(g).into_iter().find(|(e, _)| *e == el).unwrap().1;
        assert_eq!(hit_test(g, r.cx(), r.cy()), Some(el));
        g.pointer_down(r.cx(), r.cy());
        g.pointer_up(r.cx(), r.cy());
    }
    fn repair(g: &mut Game) {
        click(g, El::Chip(Verb::Prove));
        click(g, El::Seal);
        assert!(g.seal_armed());
        click(g, El::SealConfirm);
    }
    pub fn earn(g: &mut Game) {
        g.screen = Screen::Floor9Hub;
        click(g, El::Floor9Door(0));
        click(g, El::F9Watch);
        for (i, pair) in puzzles::hoard_shelf_trace().0.iter().enumerate() {
            for (f, n) in pair.iter().enumerate() {
                for _ in 0..*n {
                    click(g, El::F9Prediction(i as u8, f as u8));
                }
            }
        }
        click(g, El::F9Judge);
        repair(g);
        click(g, El::F9Return);
        click(g, El::Floor9Door(1));
        click(g, El::F9Watch);
        let (slots, nexts) = puzzles::hoard_chain_indices();
        for i in 0..6 {
            for _ in 0..slots[i] {
                click(g, El::F9Slot(i as u8));
            }
            while g.expedition.floor9.chambers[1].work.nexts[i] != nexts[i] {
                click(g, El::F9Next(i as u8));
            }
        }
        repair(g);
    }
    #[test]
    fn both_chambers_earned_by_pointer_handlers() {
        let mut g = Game::new();
        g.begin();
        g.io = None;
        earn(&mut g);
        assert_eq!(g.expedition.floor9_chambers_repaired(), 2);
        assert!(g.expedition.floor9.chambers[..2].iter().all(|c| c.facet));
    }
    #[test]
    fn resetting_prior_repair_preserves_ordered_loadable_state() {
        let mut g = Game::new();
        g.begin();
        g.io = None;
        earn(&mut g);
        g.expedition.floor9.chambers[1].hints_used = 3;
        g.screen = Screen::Floor9Chamber(0);
        click(&mut g, El::ResetChamber);
        assert_eq!(g.expedition.floor9_chambers_repaired(), 0);
        assert_eq!(g.expedition.floor9.chambers[1].hints_used, 3);
        assert_eq!(
            crate::state::Expedition::load_json(&g.expedition.save_json().unwrap()).unwrap(),
            g.expedition
        );
    }
    #[test]
    fn controls_share_draw_and_hit_geometry_without_overlap() {
        let mut g = Game::new();
        g.begin();
        g.io = None;
        for c in 0..2 {
            g.screen = Screen::Floor9Chamber(c);
            for armed in [false, true] {
                g.armed = if armed {
                    Some(ArmedFor::Floor9Chamber(c))
                } else {
                    None
                };
                let all = layout(&g);
                for (i, (el, a)) in all.iter().enumerate() {
                    assert_eq!(hit_test(&g, a.cx(), a.cy()), Some(*el));
                    for (other, b) in &all[i + 1..] {
                        assert!(
                            !(a.x < b.x + b.w
                                && b.x < a.x + a.w
                                && a.y < b.y + b.h
                                && b.y < a.y + a.h),
                            "{el:?} overlaps {other:?}"
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn malformed_numeric_work_and_out_of_range_buttons_stay_safe() {
        let mut g = Game::new();
        g.begin();
        g.io = None;
        g.screen = Screen::Floor9Chamber(0);
        g.expedition.floor9.chambers[0].work.predictions[0][0] = 255;
        click(&mut g, El::F9Prediction(0, 0));
        assert_eq!(g.expedition.floor9.chambers[0].work.predictions[0][0], 0);
        let before = g.expedition.floor9.clone();
        for el in [
            El::F9Prediction(255, 0),
            El::F9Prediction(0, 255),
            El::F9Slot(255),
            El::F9Next(255),
        ] {
            g.activate(el);
        }
        assert_eq!(before, g.expedition.floor9);
        g.screen = Screen::Floor9Chamber(1);
        g.expedition.floor9.chambers[1].work.slots[0] = 255;
        click(&mut g, El::F9Slot(0));
        assert!(!g.expedition.floor9_diagnosed(1));
    }
    #[test]
    fn wrong_room_actions_and_premature_strikes_refuse() {
        let mut g = Game::new();
        let before = g.expedition.floor9.clone();
        for el in [
            El::F9Prediction(0, 0),
            El::F9Slot(0),
            El::F9Next(0),
            El::F9Judge,
            El::F9Watch,
        ] {
            g.activate(el);
        }
        assert_eq!(before, g.expedition.floor9);
        g.screen = Screen::Floor9Chamber(0);
        g.activate(El::Seal);
        g.activate(El::SealConfirm);
        assert_eq!(
            g.expedition.floor9.chambers[0].state,
            ChamberState::Unworked
        );
    }
    #[test]
    fn editing_invalidates_judgment_and_reset_preserves_hints() {
        let mut g = Game::new();
        g.begin();
        g.io = None;
        g.screen = Screen::Floor9Chamber(0);
        g.expedition.floor9.chambers[0].work.predictions = puzzles::hoard_shelf_trace().0;
        click(&mut g, El::F9Judge);
        click(&mut g, El::Chip(Verb::Prove));
        click(&mut g, El::F9Prediction(0, 0));
        assert!(!g.expedition.floor9_diagnosed(0));
        assert!(!g.expedition.floor9.chambers[0].work.judged);
        g.expedition.floor9.chambers[0].hints_used = 3;
        click(&mut g, El::ResetChamber);
        assert_eq!(g.expedition.floor9.chambers[0].hints_used, 3);
        assert_eq!(g.expedition.floor9.chambers[0].work, Default::default());
    }
}

#[cfg(test)]
mod floor9_step3_gui_tests {
    use super::*;
    fn click(g: &mut Game, el: El) {
        // Shell UI rung: the tabs and verb chips live in the
        // pop-up menu now — a pointer player opens it first.
        if matches!(
            el,
            El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
        ) && g.overlay == Overlay::None
        {
            click(g, El::TabMenu);
        }
        let r = layout(g).into_iter().find(|(e, _)| *e == el).unwrap().1;
        assert_eq!(hit_test(g, r.cx(), r.cy()), Some(el));
        g.pointer_down(r.cx(), r.cy());
        g.pointer_up(r.cx(), r.cy());
    }
    fn repair(g: &mut Game) {
        click(g, El::Chip(Verb::Prove));
        click(g, El::Seal);
        assert!(g.seal_armed());
        click(g, El::SealConfirm);
    }
    fn three() -> Game {
        let mut g = Game::new();
        g.begin();
        g.io = None;
        super::floor9_step2_gui_tests::earn(&mut g);
        click(&mut g, El::F9Return);
        click(&mut g, El::Floor9Door(2));
        click(&mut g, El::F9Place);
        let (probes, flood) = puzzles::hoard_cellar_trace();
        for (i, n) in probes.into_iter().enumerate() {
            for _ in 0..n {
                click(&mut g, El::F9Probe(i as u8));
            }
        }
        for _ in 0..flood {
            click(&mut g, El::F9FloodCost);
        }
        click(&mut g, El::F9Flood);
        click(&mut g, El::F9Judge);
        repair(&mut g);
        g
    }
    fn four_room() -> Game {
        let mut g = three();
        click(&mut g, El::F9Return);
        click(&mut g, El::Floor9Door(3));
        g
    }
    fn set_prediction(g: &mut Game, n: u8) {
        while g.expedition.floor9.chambers[3].work.predicted != n {
            click(g, El::F9StewardPrediction);
        }
    }
    fn name_trap(g: &mut Game) {
        while usize::from(g.f9_operation) != content::STEWARD_TRAP_OP {
            click(g, El::F9StewardCycle);
        }
        click(g, El::F9StewardName);
    }
    #[test]
    fn chambers_three_four_earned_by_real_pointer_handlers() {
        let mut g = four_room();
        set_prediction(&mut g, puzzles::hoard_steward_run().1);
        click(&mut g, El::F9StewardRun);
        repair(&mut g);
        assert_eq!(g.expedition.floor9_chambers_repaired(), 4);
        assert!(g.expedition.floor9.chambers[..4].iter().all(|p| p.facet));
        assert_eq!(
            Expedition::load_json(&g.expedition.save_json().unwrap()).unwrap(),
            g.expedition
        );
    }
    #[test]
    fn steward_both_miss_directions_resolve_by_true_name() {
        let total = puzzles::hoard_steward_run().1;
        for wrong in [total - 1, total + 1] {
            let mut g = four_room();
            set_prediction(&mut g, wrong);
            click(&mut g, El::F9StewardRun);
            assert!(g.expedition.floor9.chambers[3].work.ran);
            assert!(g.expedition.floor9.chambers[3].work.steward_missed);
            name_trap(&mut g);
            set_prediction(&mut g, total);
            click(&mut g, El::F9StewardRun);
            repair(&mut g);
            assert_eq!(g.expedition.floor9_chambers_repaired(), 4);
        }
    }
    #[test]
    fn step3_all_control_rectangles_clear_including_pending_and_armed() {
        let mut g = four_room();
        for c in 2..4 {
            for pending in [false, true] {
                for armed in [false, true] {
                    g.screen = Screen::Floor9Chamber(c);
                    g.expedition.floor9.chambers[c].work.steward_missed = pending;
                    g.armed = if armed {
                        Some(ArmedFor::Floor9Chamber(c))
                    } else {
                        None
                    };
                    let all = layout(&g);
                    for (i, (el, a)) in all.iter().enumerate() {
                        assert_eq!(hit_test(&g, a.cx(), a.cy()), Some(*el));
                        for (other, b) in &all[i + 1..] {
                            assert!(
                                !(a.x < b.x + b.w
                                    && b.x < a.x + a.w
                                    && a.y < b.y + b.h
                                    && b.y < a.y + a.h),
                                "{el:?} overlaps {other:?}"
                            );
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn step3_reset_clears_pending_and_downstream_keeps_hints() {
        let mut g = four_room();
        click(&mut g, El::F9StewardRun);
        g.expedition.floor9.chambers[3].hints_used = 3;
        g.screen = Screen::Floor9Chamber(2);
        click(&mut g, El::ResetChamber);
        assert_eq!(g.expedition.floor9.chambers[3].work, Default::default());
        assert_eq!(g.expedition.floor9.chambers[3].hints_used, 3);
        assert_eq!(g.expedition.floor9_chambers_repaired(), 2);
        assert!(Expedition::load_json(&g.expedition.save_json().unwrap()).is_ok());
    }
    #[test]
    fn wrong_operation_cannot_unlock_or_set_any_flag_even_after_load() {
        let mut g = four_room();
        click(&mut g, El::F9StewardRun);
        click(&mut g, El::F9StewardName);
        assert_eq!(
            g.expedition.floor9.chambers[3].work.misses_explained,
            [false; 10]
        );
        let before = g.expedition.floor9.chambers[3].work.clone();
        click(&mut g, El::F9StewardPrediction);
        click(&mut g, El::F9StewardRun);
        assert_eq!(before, g.expedition.floor9.chambers[3].work);
        g.expedition = Expedition::load_json(&g.expedition.save_json().unwrap()).unwrap();
        click(&mut g, El::F9StewardPrediction);
        assert_eq!(before, g.expedition.floor9.chambers[3].work);
        click(&mut g, El::Chip(Verb::Prove));
        click(&mut g, El::Seal);
        assert!(!g.seal_armed());
    }
    #[test]
    fn cellar_premature_flood_and_edited_record_cannot_prove() {
        let mut g = three();
        g.screen = Screen::Floor9Chamber(2);
        click(&mut g, El::ResetChamber);
        click(&mut g, El::F9Flood);
        assert!(!g.expedition.floor9.chambers[2].work.judged);
        click(&mut g, El::F9Place);
        click(&mut g, El::F9Flood);
        click(&mut g, El::F9Probe(0));
        assert!(!g.expedition.floor9.chambers[2].work.judged);
        click(&mut g, El::Chip(Verb::Prove));
        assert_eq!(
            g.expedition.floor9.chambers[2].state,
            ChamberState::Unworked
        );
    }
    #[test]
    fn step3_wrong_room_out_of_range_and_repaired_edits_do_nothing() {
        let mut g = three();
        let before = g.expedition.floor9.clone();
        for el in [
            El::F9Probe(255),
            El::F9Probe(0),
            El::F9Flood,
            El::F9Place,
            El::F9FloodCost,
            El::F9Judge,
            El::F9StewardRun,
            El::F9StewardPrediction,
            El::F9StewardCycle,
            El::F9StewardName,
        ] {
            g.activate(el);
        }
        assert_eq!(before, g.expedition.floor9);
        g.screen = Screen::Floor9Hub;
        for el in [El::F9Probe(0), El::F9StewardRun, El::F9StewardPrediction] {
            g.activate(el);
        }
        assert_eq!(before, g.expedition.floor9);
    }
    #[test]
    fn repeated_miss_retains_explanation_but_still_requires_new_attribution() {
        let mut g = four_room();
        click(&mut g, El::F9StewardRun);
        name_trap(&mut g);
        click(&mut g, El::F9StewardRun);
        assert!(g.expedition.floor9.chambers[3].work.misses_explained[content::STEWARD_TRAP_OP]);
        assert!(g.expedition.floor9.chambers[3].work.steward_missed);
        assert!(!g.expedition.floor9_diagnosed(3));
        click(&mut g, El::F9StewardPrediction);
        assert_eq!(g.expedition.floor9.chambers[3].work.predicted, 0);
        name_trap(&mut g);
        set_prediction(&mut g, puzzles::hoard_steward_run().1);
        assert!(!g.expedition.floor9.chambers[3].work.ran);
        assert!(!g.expedition.floor9_diagnosed(3));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoardAction {
    Page(u8),
    Exhibit(u8),
    Class(u8),
    Trial(u8),
    Adversary(u8),
    Stamp(u8),
    Reissue(u8),
}
/// Pages keep controls readable without hiding a gate behind timing or motion.
pub fn floor9_foe_controls(game: &Game) -> Vec<(El, Rect, String)> {
    use HoardAction::*;
    let f = &game.expedition.floor9.foe;
    let mut out = vec![(
        El::F9Return,
        geom::floor9_return(),
        "Return to the Hoard".into(),
    )];
    for (i, name) in ["Evidence", "Trial ledger", "Stamped repair"]
        .iter()
        .enumerate()
    {
        out.push((
            El::F9Foe(Page(i as u8)),
            Rect::new(380.0 + i as f32 * 128.0, 100.0, 120.0, 32.0),
            name.to_string(),
        ));
    }
    match f.page {
        0 => {
            for (i, name) in content::F9_EXHIBITS.iter().enumerate() {
                out.push((
                    El::F9Foe(Exhibit(i as u8)),
                    Rect::new(380.0, 342.0 + i as f32 * 44.0, 376.0, 36.0),
                    format!(
                        "{}: {} {}",
                        i + 1,
                        name,
                        if f.exhibits[i] { "SEEN" } else { "" }
                    ),
                ));
            }
            for (i, c) in f.classes.iter().enumerate() {
                out.push((
                    El::F9Foe(Class(i as u8)),
                    Rect::new(808.0, 194.0 + i as f32 * 38.0, 436.0, 34.0),
                    format!(
                        "{}: {}",
                        content::PACK_ITEMS[i].name,
                        content::F9_CLASSES[usize::from(*c).min(7)]
                    ),
                ));
            }
        }
        1 => {
            for i in 0..3u8 {
                out.push((
                    El::F9Foe(Trial(i)),
                    Rect::new(380.0, 342.0 + f32::from(i) * 44.0, 376.0, 36.0),
                    format!(
                        "{} trial: {}",
                        ["Shelf", "Cellar", "Hoard"][usize::from(i)],
                        f.trials[usize::from(i)]
                    ),
                ));
                out.push((
                    El::F9Foe(Adversary(i)),
                    Rect::new(808.0, 194.0 + f32::from(i) * 44.0, 436.0, 36.0),
                    format!(
                        "{}: {}",
                        ["Growth refusal", "Collision flood", "Arena exhaustion"][usize::from(i)],
                        f.adversaries[usize::from(i)]
                    ),
                ));
            }
        }
        _ => {
            for i in 0..3u8 {
                out.push((
                    El::F9Foe(Stamp(i)),
                    Rect::new(380.0, 342.0 + f32::from(i) * 44.0, 376.0, 36.0),
                    format!(
                        "Tally {}: {}",
                        i + 1,
                        ["BARE", "own scroll", "foreign scroll"]
                            [usize::from(f.stamps[usize::from(i)]).min(2)]
                    ),
                ));
                out.push((
                    El::F9Foe(Reissue(i)),
                    Rect::new(808.0, 194.0 + f32::from(i) * 44.0, 436.0, 36.0),
                    format!(
                        "Re-issue tally {}: {}",
                        i + 1,
                        f.reissued[usize::from(i)].is_some()
                    ),
                ));
            }
        }
    }
    out.push((
        El::Chip(Verb::Prove),
        Rect::new(1030.0, 454.0, 214.0, 30.0),
        "File identity proof".into(),
    ));
    out
}

#[cfg(test)]
mod floor9_step4_gui_tests {
    use super::*;
    fn click(g: &mut Game, e: El) {
        // Shell UI rung: the tabs and verb chips live in the
        // pop-up menu now — a pointer player opens it first.
        if matches!(
            e,
            El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
        ) && g.overlay == Overlay::None
        {
            click(g, El::TabMenu);
        }
        let r = layout(g).into_iter().find(|(el, _)| *el == e).unwrap().1;
        assert_eq!(hit_test(g, r.cx(), r.cy()), Some(e));
        g.pointer_down(r.cx(), r.cy());
        g.pointer_up(r.cx(), r.cy());
    }
    fn ready() -> Game {
        let mut g = Game::new();
        g.begin();
        g.io = None;
        g.expedition = crate::state::floor9_step4_tests::ready();
        g.screen = Screen::Floor9Hub;
        g
    }
    fn fifth(g: &mut Game) {
        click(g, El::Floor9Door(4));
        click(g, El::F9Watch);
        click(g, El::F9Suite);
        let expected = crate::puzzles::hoard_intern_transcript(false).0;
        for (i, h) in expected.into_iter().enumerate() {
            while g.expedition.floor9.chambers[4].work.blocks[i] != h {
                click(g, El::F9Block(i as u8));
            }
        }
        while usize::from(g.expedition.floor9.chambers[4].work.last_mile)
            != crate::puzzles::hoard_last_mile()
        {
            click(g, El::F9LastMile);
        }
        click(g, El::F9Find);
        click(g, El::Chip(Verb::Prove));
        click(g, El::Seal);
        assert!(g.seal_armed());
        click(g, El::SealConfirm);
        click(g, El::F9Return);
    }
    fn proof(g: &mut Game) {
        use HoardAction::*;
        fifth(g);
        click(g, El::DoorFoe9);
        click(g, El::F9Foe(Exhibit(0)));
        for (i, c) in crate::puzzles::hoard_census().0.into_iter().enumerate() {
            for _ in 0..c {
                click(g, El::F9Foe(Class(i as u8)));
            }
        }
        click(g, El::F9Foe(Exhibit(1)));
        click(g, El::F9Foe(Exhibit(2)));
        click(g, El::Chip(Verb::Prove));
    }
    fn full(g: &mut Game) {
        use HoardAction::*;
        proof(g);
        click(g, El::F9Foe(Page(1)));
        for i in 0..3 {
            click(g, El::F9Foe(Trial(i)));
            click(g, El::F9Foe(Adversary(i)));
        }
        click(g, El::F9Foe(Page(2)));
        for i in 0..3 {
            click(g, El::F9Foe(Stamp(i)));
            click(g, El::F9Foe(Reissue(i)));
        }
    }
    #[test]
    fn c5_two_phase_transcript_is_pointer_earned() {
        let mut g = ready();
        fifth(&mut g);
        assert_eq!(
            g.expedition.floor9.chambers[4].state,
            ChamberState::Repaired
        );
        assert!(g.expedition.floor9.chambers[4].facet);
        assert_eq!(
            crate::state::Expedition::load_json(&g.expedition.save_json().unwrap()).unwrap(),
            g.expedition
        );
    }
    #[test]
    fn foe_pointer_proof_gate_reissue_and_shared_strike() {
        let mut g = ready();
        full(&mut g);
        click(&mut g, El::Seal);
        assert!(g.seal_armed());
        click(&mut g, El::SealCancel);
        assert!(!g.seal_armed());
        click(&mut g, El::Seal);
        click(&mut g, El::SealConfirm);
        assert!(g.expedition.floor9_complete());
        let saved = g.expedition.save_json().unwrap();
        assert_eq!(
            crate::state::Expedition::load_json(&saved).unwrap(),
            g.expedition
        );
        let mut expected = g.expedition.clone();
        expected.floor9.foe.page = 0;
        click(&mut g, El::F9Foe(HoardAction::Page(0)));
        click(&mut g, El::F9Foe(HoardAction::Class(0)));
        assert_eq!(expected, g.expedition);
    }
    #[test]
    fn c5_and_foe_geometry_has_no_overlaps_and_centres_hit() {
        let mut g = ready();
        fifth(&mut g);
        let mut screens = vec![(Screen::Floor9Chamber(4), 0)];
        for p in 0..3 {
            screens.push((Screen::Floor9Foe, p));
        }
        for (screen, page) in screens {
            g.screen = screen;
            g.expedition.floor9.foe.page = page;
            for armed in [false, true] {
                g.armed = if armed {
                    Some(if screen == Screen::Floor9Foe {
                        ArmedFor::Foe9
                    } else {
                        ArmedFor::Floor9Chamber(4)
                    })
                } else {
                    None
                };
                g.expedition.floor9.foe.strike = if armed {
                    StrikePhase::Armed
                } else {
                    StrikePhase::Idle
                };
                let controls = layout(&g);
                for (i, (a, r)) in controls.iter().enumerate() {
                    assert_eq!(hit_test(&g, r.cx(), r.cy()), Some(*a));
                    for (b, s) in controls.iter().skip(i + 1) {
                        assert!(
                            !(r.x < s.x + s.w
                                && s.x < r.x + r.w
                                && r.y < s.y + s.h
                                && s.y < r.y + r.h),
                            "{a:?} overlaps {b:?}"
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn reset_invalidates_foe_dependents_but_keeps_hints() {
        let mut g = ready();
        full(&mut g);
        click(&mut g, El::Seal);
        click(&mut g, El::SealConfirm);
        g.expedition.floor9.foe_hints_used = 2;
        g.expedition.floor9.chambers[4].hints_used = 3;
        g.screen = Screen::Floor9Chamber(4);
        click(&mut g, El::ResetChamber);
        assert_eq!(g.expedition.floor9.foe, Default::default());
        assert_eq!(g.expedition.floor9.foe_hints_used, 2);
        assert_eq!(g.expedition.floor9.chambers[4].hints_used, 3);
        assert_eq!(
            crate::state::Expedition::load_json(&g.expedition.save_json().unwrap()).unwrap(),
            g.expedition
        );
    }
    #[test]
    fn early_foe_entry_and_wrong_room_actions_are_inert() {
        let mut g = ready();
        g.activate(El::DoorFoe9);
        assert_eq!(g.screen, Screen::Floor9Hub);
        let before = g.expedition.clone();
        for e in [
            El::F9Block(0),
            El::F9Suite,
            El::F9Find,
            El::F9Foe(HoardAction::Trial(0)),
            El::F9Foe(HoardAction::Reissue(0)),
        ] {
            g.activate(e);
        }
        assert_eq!(g.expedition, before);
    }
    #[test]
    fn wrong_last_mile_and_diagnosis_only_cannot_file() {
        let mut g = ready();
        click(&mut g, El::Floor9Door(4));
        click(&mut g, El::F9Find);
        assert!(!g.expedition.floor9_diagnosed(4));
        for e in [El::F9Block(255), El::F9Foe(HoardAction::Page(255))] {
            g.activate(e);
        }
        click(&mut g, El::Chip(Verb::Prove));
        click(&mut g, El::Seal);
        assert!(!g.seal_armed());
        assert_eq!(
            g.expedition.floor9.chambers[4].state,
            ChamberState::Unworked
        );
    }
    #[test]
    fn bare_reissue_and_skipped_trial_keep_seal_asleep() {
        use HoardAction::*;
        let mut g = ready();
        proof(&mut g);
        click(&mut g, El::F9Foe(Page(2)));
        click(&mut g, El::F9Foe(Reissue(0)));
        click(&mut g, El::Seal);
        assert!(!g.seal_armed());
        click(&mut g, El::F9Foe(Page(1)));
        for i in 0..3 {
            click(&mut g, El::F9Foe(Adversary(i)));
            if i != 1 {
                click(&mut g, El::F9Foe(Trial(i)));
            }
        }
        assert!(!g.expedition.floor9_foe_gate());
        click(&mut g, El::Seal);
        assert!(!g.seal_armed());
        click(&mut g, El::F9Foe(Trial(1)));
        click(&mut g, El::F9Foe(Page(2)));
        click(&mut g, El::F9Foe(Reissue(0)));
        assert!(g.expedition.floor9.foe.reissued[0].is_none());
        click(&mut g, El::F9Foe(Stamp(0)));
        click(&mut g, El::F9Foe(Stamp(0)));
        click(&mut g, El::F9Foe(Reissue(0)));
        assert!(g.expedition.floor9.foe.reissued[0].is_none());
    }
    #[test]
    fn armed_edit_cancels_strike_and_foreign_stamp_is_not_accepted() {
        let mut g = ready();
        full(&mut g);
        click(&mut g, El::Seal);
        click(&mut g, El::F9Foe(HoardAction::Stamp(0)));
        assert!(!g.seal_armed());
        assert!(g.expedition.floor9.foe.reissued[0].is_none());
        click(&mut g, El::F9Foe(HoardAction::Reissue(0)));
        assert!(!g.expedition.floor9_foe_rewrite());
        g.activate(El::SealConfirm);
        assert_ne!(g.expedition.floor9.foe.state, FoeState::Fallen);
    }
}

// ---------------------------------------------------------------------------
// T2 wiring tests: the presentation surface, and the Delver's name in
// dialogue and menu surfaces.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod t2_tests {
    use super::*;

    fn named_game() -> Game {
        let mut game = Game::new();
        game.expedition
            .set_delver_name("  Sigrun  ")
            .expect("a lawful name is accepted");
        game
    }

    #[test]
    fn examine_on_the_hub_opens_the_presentation_and_the_keeper_names_the_delver() {
        let mut game = named_game();
        game.screen = Screen::Hub;
        game.do_verb(Verb::Examine);
        let presentation = game.presentation().expect("the surface opens");
        assert_eq!(
            presentation.row.text,
            "Mind the holds, Sigrun — the Vaults audit every hand that signs."
        );
        assert_eq!(
            presentation
                .row
                .speaker
                .label(game.expedition.display_name()),
            "The Oathwarden"
        );
        assert_eq!(presentation.face.recipe(), "Teaching");
    }

    #[test]
    fn the_delver_speaks_under_the_players_own_name() {
        let mut game = named_game();
        game.screen = Screen::Floor2Chamber(0);
        game.do_verb(Verb::Examine);
        let presentation = game.presentation().expect("the surface opens");
        assert_eq!(
            presentation
                .row
                .speaker
                .label(game.expedition.display_name()),
            "Sigrun",
            "the Delver's name plate is the player-supplied name"
        );
    }

    #[test]
    fn the_menu_name_line_carries_the_player_name() {
        let game = named_game();
        assert_eq!(game.header_name_line(), "Delver · Sigrun");
        let unnamed = Game::new();
        assert_eq!(unnamed.header_name_line(), "Delver · Delver");
    }

    #[test]
    fn another_verb_closes_the_surface() {
        let mut game = named_game();
        game.screen = Screen::Hub;
        game.do_verb(Verb::Examine);
        assert!(game.presentation().is_some());
        game.do_verb(Verb::Prove);
        assert!(game.presentation.is_none(), "the stored surface is cleared");
    }

    #[test]
    fn the_blink_clock_runs_while_the_surface_is_open() {
        let mut game = named_game();
        game.screen = Screen::Hub;
        game.do_verb(Verb::Examine);
        let mut saw_lid = false;
        for _ in 0..240 {
            game.update(0.05);
            if game
                .presentation()
                .expect("surface stays")
                .blink
                .lid_level()
                > 0
            {
                saw_lid = true;
                break;
            }
        }
        assert!(saw_lid, "an unsuppressed blink fires within 12 seconds");
    }
}

#[cfg(test)]
mod floor10_step2_gui_tests {
    use super::*;

    fn click(g: &mut Game, el: El) {
        // Shell UI rung: the tabs and verb chips live in the
        // pop-up menu now — a pointer player opens it first.
        if matches!(
            el,
            El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
        ) && g.overlay == Overlay::None
        {
            click(g, El::TabMenu);
        }
        let r = layout(g).into_iter().find(|(e, _)| *e == el).unwrap().1;
        assert_eq!(hit_test(g, r.cx(), r.cy()), Some(el));
        g.pointer_down(r.cx(), r.cy());
        g.pointer_up(r.cx(), r.cy());
    }

    fn repair(g: &mut Game) {
        click(g, El::Chip(Verb::Prove));
        click(g, El::Seal);
        assert!(g.seal_armed());
        click(g, El::SealConfirm);
    }

    fn earn(g: &mut Game) {
        g.screen = Screen::Floor10Hub;
        click(g, El::Floor10Door(0));
        click(g, El::F10Watch);
        click(g, El::F10Cross(0));
        click(g, El::F10Cross(1));
        // Cycle each side's statement away and back to the proven one.
        for side in 0..2u8 {
            click(g, El::F10Layout(side));
            click(g, El::F10Layout(side));
            click(g, El::F10Layout(side));
        }
        repair(g);
        click(g, El::F10Return);
        click(g, El::Floor10Door(1));
        click(g, El::F10Watch);
        for (field, target) in [(0u8, 0u8), (1, 4), (2, 8), (3, 10)] {
            for _ in 0..target {
                click(g, El::F10Offset(field));
            }
        }
        click(g, El::F10Twin);
        click(g, El::F10Judge);
        repair(g);
    }

    #[test]
    fn floor10_chambers_0_and_1_earn_by_pointer() {
        let mut game = Game::new();
        earn(&mut game);
        assert_eq!(game.expedition.floor10_chambers_repaired(), 2);
        assert!(game.expedition.floor10.chambers[0].facet);
        assert!(game.expedition.floor10.chambers[1].facet);
    }

    #[test]
    fn floor10_reset_preserves_hint_history() {
        let mut game = Game::new();
        earn(&mut game);
        game.expedition.floor10.chambers[1].hints_used = 3;
        game.screen = Screen::Floor10Chamber(0);
        click(&mut game, El::ResetChamber);
        assert_eq!(game.expedition.floor10_chambers_repaired(), 0);
        assert_eq!(game.expedition.floor10.chambers[1].hints_used, 3);
    }

    #[test]
    fn floor10_stone_judge_rejects_twin_offsets() {
        let mut game = Game::new();
        // Prior-chamber gate: chamber 1 cannot file before chamber 0.
        assert!(game.expedition.floor10_file_proof(1).is_err());
        game.expedition.floor10.chambers[0].state = ChamberState::Repaired;
        game.expedition.floor10.chambers[1].work.offsets = [0, 1, 5, 7];
        game.expedition.floor10.chambers[1].work.twin_failed = true;
        game.expedition.floor10.chambers[1].work.judged = true;
        assert!(!game.expedition.floor10_diagnosed(1));
        match game.expedition.floor10_file_proof(1) {
            Err(r) => assert!(
                r.message().contains("FIELD OFFSETS"),
                "unexpected refusal: {}",
                r.message()
            ),
            Ok(_) => panic!("twin offsets must not file"),
        }
    }
}

#[cfg(test)]
mod floor10_step3_gui_tests {
    use super::*;

    fn click(g: &mut Game, el: El) {
        // Shell UI rung: the tabs and verb chips live in the
        // pop-up menu now — a pointer player opens it first.
        if matches!(
            el,
            El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
        ) && g.overlay == Overlay::None
        {
            click(g, El::TabMenu);
        }
        let r = layout(g).into_iter().find(|(e, _)| *e == el).unwrap().1;
        assert_eq!(hit_test(g, r.cx(), r.cy()), Some(el));
        g.pointer_down(r.cx(), r.cy());
        g.pointer_up(r.cx(), r.cy());
    }

    fn repair(g: &mut Game) {
        click(g, El::Chip(Verb::Prove));
        click(g, El::Seal);
        assert!(g.seal_armed());
        click(g, El::SealConfirm);
    }

    fn earn(g: &mut Game) {
        // Chambers 0 and 1 stand repaired (earned in the Step 2 tests);
        // the ordered gate requires them before 2 and 3 may file.
        g.expedition.floor10.chambers[0].state = ChamberState::Repaired;
        g.expedition.floor10.chambers[1].state = ChamberState::Repaired;
        g.screen = Screen::Floor10Hub;
        click(g, El::Floor10Door(2));
        click(g, El::F10Watch);
        for (cb, target) in [(0u8, 0u8), (1, 1), (2, 0), (3, 2), (4, 1)] {
            for _ in 0..target {
                click(g, El::F10Outcome(cb));
            }
        }
        click(g, El::F10Price);
        repair(g);
        click(g, El::F10Return);
        click(g, El::Floor10Door(3));
        click(g, El::F10Watch);
        for (good, target) in [(0u8, 0u8), (1, 1), (2, 1)] {
            for _ in 0..target {
                click(g, El::F10Term(good));
            }
        }
        repair(g);
    }

    #[test]
    fn floor10_chambers_2_and_3_earn_by_pointer() {
        let mut game = Game::new();
        earn(&mut game);
        assert_eq!(game.expedition.floor10_chambers_repaired(), 4);
        assert!(game.expedition.floor10.chambers[2].facet);
        assert!(game.expedition.floor10.chambers[3].facet);
    }

    #[test]
    fn floor10_wall_judge_rejects_all_returned() {
        let mut game = Game::new();
        game.expedition.floor10.chambers[0].state = ChamberState::Repaired;
        game.expedition.floor10.chambers[1].state = ChamberState::Repaired;
        // All five callbacks left at "returned", and priced: the
        // firewall's true outcomes are not all returns.
        game.expedition.floor10.chambers[2].work.priced = true;
        assert!(!game.expedition.floor10_diagnosed(2));
        match game.expedition.floor10_file_proof(2) {
            Err(r) => assert!(
                r.message().contains("CALLBACK OUTCOMES"),
                "unexpected refusal: {}",
                r.message()
            ),
            Ok(_) => panic!("all-returned outcomes must not file"),
        }
    }

    #[test]
    fn floor10_terms_judge_rejects_both_free() {
        let mut game = Game::new();
        game.expedition.floor10.chambers[0].state = ChamberState::Repaired;
        game.expedition.floor10.chambers[1].state = ChamberState::Repaired;
        game.expedition.floor10.chambers[2].state = ChamberState::Repaired;
        game.expedition.floor10.chambers[3].work.terms = [2, 2, 2];
        assert!(!game.expedition.floor10_diagnosed(3));
        match game.expedition.floor10_file_proof(3) {
            Err(r) => assert!(
                r.message().contains("TERMS FOR THREE GOODS"),
                "unexpected refusal: {}",
                r.message()
            ),
            Ok(_) => panic!("both-free terms must not file"),
        }
    }
}

#[cfg(test)]
mod floor10_step4_gui_tests {
    use super::*;

    fn click(g: &mut Game, el: El) {
        // Shell UI rung: the tabs and verb chips live in the
        // pop-up menu now — a pointer player opens it first.
        if matches!(
            el,
            El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
        ) && g.overlay == Overlay::None
        {
            click(g, El::TabMenu);
        }
        let r = layout(g).into_iter().find(|(e, _)| *e == el).unwrap().1;
        assert_eq!(hit_test(g, r.cx(), r.cy()), Some(el));
        g.pointer_down(r.cx(), r.cy());
        g.pointer_up(r.cx(), r.cy());
    }

    fn repair(g: &mut Game) {
        click(g, El::Chip(Verb::Prove));
        click(g, El::Seal);
        assert!(g.seal_armed());
        click(g, El::SealConfirm);
    }

    #[test]
    fn floor10_chamber_4_and_foe_complete_the_floor() {
        let mut game = Game::new();
        for c in 0..4 {
            game.expedition.floor10.chambers[c].state = ChamberState::Repaired;
        }
        // The FOE proof also requires every chamber diagnosed: set
        // each earlier chamber's work to its treaty truth.
        game.expedition.floor10.chambers[0].work.crossed = [true, true];
        game.expedition.floor10.chambers[0].work.layouts = crate::puzzles::treaty_true_layouts();
        game.expedition.floor10.chambers[1].work.judged = true;
        game.expedition.floor10.chambers[1].work.twin_failed = true;
        game.expedition.floor10.chambers[1].work.offsets =
            crate::puzzles::treaty_offsets().map(|o| o as u8);
        game.expedition.floor10.chambers[2].work.priced = true;
        game.expedition.floor10.chambers[2].work.outcomes =
            crate::puzzles::treaty_callback_outcomes();
        game.expedition.floor10.chambers[3].work.terms = crate::puzzles::treaty_true_terms();
        game.screen = Screen::Floor10Hub;
        click(&mut game, El::Floor10Door(4));
        click(&mut game, El::F10Watch);
        click(&mut game, El::F10Regenerate);
        for (slot, target) in [(0u8, 0u8), (1, 1), (2, 2)] {
            for _ in 0..target {
                click(&mut game, El::F10Wrap(slot));
            }
        }
        repair(&mut game);
        assert_eq!(game.expedition.floor10_chambers_repaired(), 5);
        click(&mut game, El::F10Return);
        click(&mut game, El::DoorFoe10);
        use TreatyAction::*;
        click(&mut game, El::F10Foe(Exhibit(0)));
        for (i, target) in [(0u8, 0u8), (1, 1), (2, 2), (3, 0), (4, 2), (5, 1)] {
            for _ in 0..target {
                click(&mut game, El::F10Foe(Sort(i)));
            }
        }
        click(&mut game, El::F10Foe(Exhibit(1)));
        click(&mut game, El::F10Foe(Exhibit(2)));
        click(&mut game, El::Chip(Verb::Prove));
        for i in 0..3 {
            click(&mut game, El::F10Foe(Trial(i)));
        }
        click(&mut game, El::Seal);
        assert!(game.seal_armed());
        click(&mut game, El::SealConfirm);
        assert!(game.expedition.floor10_complete());
        assert!(
            game.expedition
                .codex
                .iter()
                .any(|s| s == content::TREATYSTONE_TEXT)
        );
        assert!(
            game.expedition
                .pack
                .iter()
                .any(|s| s == "The Marchenvoy's Treaty")
        );
        let saved = game.expedition.save_json().unwrap();
        assert_eq!(
            crate::state::Expedition::load_json(&saved).unwrap(),
            game.expedition
        );
    }

    #[test]
    fn floor10_foe_sort_by_appearance_is_refused() {
        let mut game = Game::new();
        for c in 0..5 {
            game.expedition.floor10.chambers[c].state = ChamberState::Repaired;
        }
        // The sieve's own sort: by appearance.
        game.expedition.floor10.foe.sort = crate::puzzles::treaty_crossing_appearances();
        game.expedition.floor10.foe.exhibits[0] = true;
        match game.expedition.floor10_foe_exhibit(1) {
            Err(r) => assert!(
                r.message().contains("DECLARED KIND"),
                "unexpected refusal: {}",
                r.message()
            ),
            Ok(_) => panic!("appearance sort must not exhibit"),
        }
        assert!(!game.expedition.floor10_foe_proof());
    }
}

#[cfg(test)]
mod floor10_step5_gui_tests {
    use super::*;

    fn click(g: &mut Game, el: El) {
        // Shell UI rung: the tabs and verb chips live in the
        // pop-up menu now — a pointer player opens it first.
        if matches!(
            el,
            El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
        ) && g.overlay == Overlay::None
        {
            click(g, El::TabMenu);
        }
        let r = layout(g).into_iter().find(|(e, _)| *e == el).unwrap().1;
        assert_eq!(hit_test(g, r.cx(), r.cy()), Some(el));
        g.pointer_down(r.cx(), r.cy());
        g.pointer_up(r.cx(), r.cy());
    }

    fn repair(g: &mut Game) {
        click(g, El::Chip(Verb::Prove));
        click(g, El::Seal);
        assert!(g.seal_armed());
        click(g, El::SealConfirm);
    }

    /// The shipped whole-floor playthrough: all five chambers and
    /// the FOE earned on the GUI surface, driving the real press
    /// handlers end to end (Step 5 integration).
    #[test]
    fn floor10_full_playthrough_by_pointer() {
        let mut game = Game::new();
        game.screen = Screen::Floor10Hub;
        // C1 Two Crossings.
        click(&mut game, El::Floor10Door(0));
        click(&mut game, El::F10Watch);
        click(&mut game, El::F10Cross(0));
        click(&mut game, El::F10Cross(1));
        for side in 0..2u8 {
            click(&mut game, El::F10Layout(side));
            click(&mut game, El::F10Layout(side));
            click(&mut game, El::F10Layout(side));
        }
        repair(&mut game);
        click(&mut game, El::F10Return);
        // C2 The Treaty Stone.
        click(&mut game, El::Floor10Door(1));
        click(&mut game, El::F10Watch);
        for (field, target) in [(0u8, 0u8), (1, 4), (2, 8), (3, 10)] {
            for _ in 0..target {
                click(&mut game, El::F10Offset(field));
            }
        }
        click(&mut game, El::F10Twin);
        click(&mut game, El::F10Judge);
        repair(&mut game);
        click(&mut game, El::F10Return);
        // C3 The Callback Wall.
        click(&mut game, El::Floor10Door(2));
        click(&mut game, El::F10Watch);
        for (cb, target) in [(0u8, 0u8), (1, 1), (2, 0), (3, 2), (4, 1)] {
            for _ in 0..target {
                click(&mut game, El::F10Outcome(cb));
            }
        }
        click(&mut game, El::F10Price);
        repair(&mut game);
        click(&mut game, El::F10Return);
        // C4 Ownership Terms.
        click(&mut game, El::Floor10Door(3));
        click(&mut game, El::F10Watch);
        for (good, target) in [(0u8, 0u8), (1, 1), (2, 1)] {
            for _ in 0..target {
                click(&mut game, El::F10Term(good));
            }
        }
        repair(&mut game);
        click(&mut game, El::F10Return);
        // C5 The Generated Manifest.
        click(&mut game, El::Floor10Door(4));
        click(&mut game, El::F10Watch);
        click(&mut game, El::F10Regenerate);
        for (slot, target) in [(0u8, 0u8), (1, 1), (2, 2)] {
            for _ in 0..target {
                click(&mut game, El::F10Wrap(slot));
            }
        }
        repair(&mut game);
        assert_eq!(game.expedition.floor10_chambers_repaired(), 5);
        assert!(
            game.expedition.floor10.chambers.iter().all(|c| c.facet),
            "a hint-free playthrough earns every facet"
        );
        click(&mut game, El::F10Return);
        // The FOE: Marchenvoy.
        click(&mut game, El::DoorFoe10);
        use TreatyAction::*;
        click(&mut game, El::F10Foe(Exhibit(0)));
        for (i, target) in [(0u8, 0u8), (1, 1), (2, 2), (3, 0), (4, 2), (5, 1)] {
            for _ in 0..target {
                click(&mut game, El::F10Foe(Sort(i)));
            }
        }
        click(&mut game, El::F10Foe(Exhibit(1)));
        click(&mut game, El::F10Foe(Exhibit(2)));
        click(&mut game, El::Chip(Verb::Prove));
        for i in 0..3 {
            click(&mut game, El::F10Foe(Trial(i)));
        }
        click(&mut game, El::Seal);
        assert!(game.seal_armed());
        click(&mut game, El::SealConfirm);
        assert!(game.expedition.floor10_complete());
        let saved = game.expedition.save_json().unwrap();
        assert_eq!(
            crate::state::Expedition::load_json(&saved).unwrap(),
            game.expedition
        );
    }
}

#[cfg(test)]
mod floor11_scaffold_gui_tests {
    use super::*;
    #[test]
    fn barred_door_pointer_refuses_and_geometry_is_clear() {
        let mut g = Game::new();
        g.screen = Screen::Floor2Hub;
        let door = geom::door_floor11();
        let rects = layout(&g);
        for (el, r) in rects {
            if el == El::DoorFloor11 {
                continue;
            }
            assert!(
                !(door.x < r.x + r.w
                    && r.x < door.x + door.w
                    && door.y < r.y + r.h
                    && r.y < door.y + door.h),
                "overlap {el:?}"
            );
        }
        assert_eq!(hit_test(&g, door.cx(), door.cy()), Some(El::DoorFloor11));
        g.pointer_down(door.cx(), door.cy());
        g.pointer_up(door.cx(), door.cy());
        assert_eq!(g.screen, Screen::Floor2Hub);
        assert_eq!(g.expedition.floor11, crate::state::Floor11Progress::new());
    }
    #[test]
    fn reachable_door_enters_hub_and_lists_five_presses() {
        let mut g = Game::new();
        g.screen = Screen::Floor2Hub;
        g.expedition.floor2.foe.state = FoeState::Fallen;
        g.expedition.floor4.foe.state = FoeState::Fallen;
        g.expedition.floor5.foe.state = FoeState::Fallen;
        g.expedition.floor6.foe.state = FoeState::Fallen;
        g.expedition.floor7.foe.state = FoeState::Fallen;
        let r = geom::door_floor11();
        g.pointer_down(r.cx(), r.cy());
        g.pointer_up(r.cx(), r.cy());
        assert_eq!(g.screen, Screen::Floor11Hub);
        assert_eq!(
            layout(&g)
                .iter()
                .filter(|(el, _)| matches!(el, El::Floor11Door(_)))
                .count(),
            5
        );
        assert!(!g.expedition.floor11_complete());
    }
}

#[cfg(test)]
mod floor12_scaffold_gui_tests {
    use super::*;
    // adversarial: the Cell's door rect overlaps no other
    // element on Floor 5's hub, hit-tests to itself, and a
    // barred click refuses without moving or mutating.
    #[test]
    fn barred_door_pointer_refuses_and_geometry_is_clear() {
        let mut g = Game::new();
        g.screen = Screen::Floor5Hub;
        let door = geom::door_floor12();
        let rects = layout(&g);
        for (el, r) in &rects {
            if *el == El::DoorFloor12 {
                continue;
            }
            assert!(
                !(door.x < r.x + r.w
                    && r.x < door.x + door.w
                    && door.y < r.y + r.h
                    && r.y < door.y + door.h),
                "overlap {el:?}"
            );
        }
        assert_eq!(hit_test(&g, door.cx(), door.cy()), Some(El::DoorFloor12));
        g.pointer_down(door.cx(), door.cy());
        g.pointer_up(door.cx(), door.cy());
        assert_eq!(g.screen, Screen::Floor5Hub);
        assert!(
            g.status.contains("barred"),
            "the refusal speaks its condition: {}",
            g.status
        );
        assert_eq!(g.expedition.floor12, crate::state::Floor12Progress::new());
    }
    // validation: with both reachability legs earned, the door
    // enters the Cell's hub, which lists five chamber doors —
    // and at Step 1 every chamber door reports its trial
    // pending.
    #[test]
    fn reachable_door_enters_hub_and_lists_five_cells() {
        let mut g = Game::new();
        g.screen = Screen::Floor5Hub;
        g.expedition.floor4.foe.state = FoeState::Fallen;
        g.expedition.floor5.foe.state = FoeState::Fallen;
        g.expedition.floor6.foe.state = FoeState::Fallen;
        g.expedition.floor7.foe.state = FoeState::Fallen;
        for c in g.expedition.floor5.chambers.iter_mut() {
            c.state = ChamberState::Repaired;
        }
        assert!(g.expedition.floor12_reachable());
        let r = geom::door_floor12();
        g.pointer_down(r.cx(), r.cy());
        g.pointer_up(r.cx(), r.cy());
        assert_eq!(g.screen, Screen::Floor12Hub);
        assert_eq!(
            layout(&g)
                .iter()
                .filter(|(el, _)| matches!(el, El::Floor12Door(_)))
                .count(),
            5
        );
        assert!(!g.expedition.floor12_complete());
        // Doors inside the frontier enter their chambers;
        // doors beyond it report their trials pending.
        let door0 = layout(&g)
            .into_iter()
            .find(|(el, _)| *el == El::Floor12Door(0))
            .unwrap()
            .1;
        g.pointer_down(door0.cx(), door0.cy());
        g.pointer_up(door0.cx(), door0.cy());
        assert_eq!(g.screen, Screen::Floor12Chamber(0));
        let back = layout(&g)
            .into_iter()
            .find(|(el, _)| *el == El::F12Return)
            .unwrap()
            .1;
        g.pointer_down(back.cx(), back.cy());
        g.pointer_up(back.cx(), back.cy());
        assert_eq!(g.screen, Screen::Floor12Hub);
        let door4 = layout(&g)
            .into_iter()
            .find(|(el, _)| *el == El::Floor12Door(4))
            .unwrap()
            .1;
        g.pointer_down(door4.cx(), door4.cy());
        g.pointer_up(door4.cx(), door4.cy());
        assert_eq!(g.screen, Screen::Floor12Hub);
        assert!(
            g.status.contains("Repair the prior chamber first"),
            "ordered-door refusal: {}",
            g.status
        );
    }
}

#[cfg(test)]
mod floor12_step2_gui_tests {
    use super::*;
    fn click(g: &mut Game, el: El) {
        // Shell UI rung: the tabs and verb chips live in the
        // pop-up menu now — a pointer player opens it first.
        if matches!(
            el,
            El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
        ) && g.overlay == Overlay::None
        {
            click(g, El::TabMenu);
        }
        let r = layout(g)
            .into_iter()
            .find(|(e, _)| *e == el)
            .unwrap_or_else(|| panic!("missing {el:?} on {:?} / {:?}", g.screen, g.overlay))
            .1;
        assert_eq!(hit_test(g, r.cx(), r.cy()), Some(el));
        g.pointer_down(r.cx(), r.cy());
        g.pointer_up(r.cx(), r.cy());
    }
    fn ready() -> Game {
        let mut g = Game::new();
        g.continue_expedition();
        g.on_load_result(Expedition::load_json(include_str!(
            "../tests/fixtures/floor7-earned.json"
        )));
        assert_eq!(g.expedition.floor12, crate::state::Floor12Progress::new());
        click(&mut g, El::DoorFloor4);
        click(&mut g, El::DoorFloor5);
        click(&mut g, El::DoorFloor12);
        assert_eq!(g.screen, Screen::Floor12Hub);
        g
    }
    fn close(g: &mut Game) {
        click(g, El::OverlayClose);
    }
    fn repair(g: &mut Game) {
        click(g, El::Chip(Verb::Prove));
        click(g, El::Seal);
        assert!(g.seal_armed(), "{}", g.status);
        click(g, El::SealConfirm);
        assert!(!g.seal_armed());
    }
    fn quarry(g: &mut Game) {
        click(g, El::Floor12Door(0));
        click(g, El::F12Watch);
        close(g);
        click(g, El::F12Port);
        click(g, El::F12Audit(5));
        click(g, El::F12Judge);
        close(g);
        repair(g);
        assert_eq!(
            g.expedition.floor12.chambers[0].state,
            ChamberState::Repaired
        );
        click(g, El::F12Return);
    }
    // validation: C1 earned by pointer — watch, port, audit,
    // judge, seal — and the save roundtrips.
    #[test]
    fn quarry_pointer_earn_repair_and_roundtrip() {
        let mut g = ready();
        quarry(&mut g);
        assert!(g.expedition.floor12.chambers[0].facet);
        assert_eq!(g.expedition.floor12_chambers_repaired(), 1);
        let json = g.expedition.save_json().unwrap();
        assert_eq!(Expedition::load_json(&json).unwrap(), g.expedition);
    }
    // adversarial: filing before the work refuses by name;
    // a wrong audit (a core store filed tainted) refuses;
    // the chamber reset clears the work.
    #[test]
    fn quarry_refusals_and_reset() {
        let mut g = ready();
        click(&mut g, El::Floor12Door(0));
        click(&mut g, El::Chip(Verb::Prove));
        assert!(
            g.status.contains("STORE AUDIT + PORT WALK"),
            "refusal names the proof kind: {}",
            g.status
        );
        click(&mut g, El::F12Audit(0));
        click(&mut g, El::F12Port);
        click(&mut g, El::Chip(Verb::Prove));
        assert!(g.status.contains("STORE AUDIT + PORT WALK"), "{}", g.status);
        click(&mut g, El::ResetChamber);
        assert_eq!(
            g.expedition.floor12.chambers[0].work,
            crate::state::CellWork::default()
        );
    }
    // validation: C2 earned by pointer after C1 — boot in
    // order, the panic induced, the seal struck.
    #[test]
    fn panic_doors_pointer_earn_and_repair() {
        let mut g = ready();
        quarry(&mut g);
        click(&mut g, El::Floor12Door(1));
        click(&mut g, El::F12Watch);
        close(&mut g);
        for step in 0..3u8 {
            click(&mut g, El::F12Boot(step));
        }
        click(&mut g, El::F12Panic);
        assert!(g.expedition.floor12.chambers[1].work.panic_walked);
        repair(&mut g);
        assert_eq!(g.expedition.floor12_chambers_repaired(), 2);
        let json = g.expedition.save_json().unwrap();
        assert_eq!(Expedition::load_json(&json).unwrap(), g.expedition);
    }
    // adversarial: out-of-order boot presses and an early
    // panic are refused and walk nothing.
    #[test]
    fn panic_doors_refuse_out_of_order() {
        let mut g = ready();
        quarry(&mut g);
        click(&mut g, El::Floor12Door(1));
        click(&mut g, El::F12Panic);
        assert!(
            g.status.contains("must boot before it can panic"),
            "{}",
            g.status
        );
        click(&mut g, El::F12Boot(1));
        assert!(g.status.contains("walks in order"), "{}", g.status);
        assert_eq!(g.expedition.floor12.chambers[1].work.boot, [false; 3]);
        click(&mut g, El::F12Boot(0));
        click(&mut g, El::F12Boot(2));
        assert!(g.status.contains("walks in order"), "{}", g.status);
        assert_eq!(
            g.expedition.floor12.chambers[1].work.boot,
            [true, false, false]
        );
        click(&mut g, El::Chip(Verb::Prove));
        assert!(
            g.status.contains("BOOT SEQUENCE + PANIC HANDLED"),
            "{}",
            g.status
        );
    }
}

/// Floor 11's shared draw/hit-test surface; the shell draws these exact rectangles.
pub fn floor11_controls(game: &Game, chamber: usize) -> Vec<(El, Rect, String)> {
    if chamber >= 5 {
        return Vec::new();
    }
    let w = &game.expedition.floor11.chambers[chamber].work;
    let mut out = vec![(
        El::F11Watch,
        Rect::new(30.0, 150.0, 374.0, 34.0),
        "Read the worked briefs / page".into(),
    )];
    if chamber == 0 {
        for row in 0..5 {
            out.push((
                El::F11Prediction(row as u8),
                Rect::new(808.0, 202.0 + row as f32 * 44.0, 440.0, 34.0),
                format!(
                    "Brief {}: {} hashmarks (cycle 0–{})",
                    row + 1,
                    w.predictions[row],
                    content::RUNE_COUNT_MAX
                ),
            ));
        }
        out.push((
            El::F11Judge,
            Rect::new(808.0, 430.0, 440.0, 34.0),
            "Judge all five expansions".into(),
        ));
    } else if chamber == 1 {
        let page = usize::from(game.f11_page);
        for (name, label) in content::RUNE_PAGES[page].1.iter().enumerate() {
            let owner = if w.marks[page] & (1 << name) != 0 {
                "DIE"
            } else {
                "ROOM"
            };
            out.push((
                El::F11Mark(page as u8, name as u8),
                Rect::new(808.0, 202.0 + name as f32 * 44.0, 440.0, 34.0),
                format!("P{} #{} {}: {}", page + 1, name + 1, label, owner),
            ));
        }
        for page in 0..4 {
            out.push((
                El::F11ReadPage(page as u8),
                Rect::new(30.0 + page as f32 * 184.0, 350.0, 178.0, 34.0),
                format!(
                    "Read page {}{}",
                    page + 1,
                    if game.f11_page == page as u8 {
                        " [open]"
                    } else {
                        ""
                    }
                ),
            ));
            out.push((
                El::F11Capture(page as u8),
                Rect::new(30.0 + page as f32 * 184.0, 404.0, 178.0, 34.0),
                format!(
                    "Capture P{}: {}",
                    page + 1,
                    if w.capture_found == page as u8 {
                        "YES"
                    } else {
                        "no"
                    }
                ),
            ));
        }
    } else if chamber == 2 {
        for row in 0..5 {
            out.push((
                El::F11Verdict(row as u8),
                Rect::new(808.0, 202.0 + row as f32 * 44.0, 440.0, 34.0),
                format!(
                    "Brief {}: {}",
                    row + 1,
                    if w.verdicts[row] == 0 {
                        "BUILDABLE"
                    } else {
                        "REFUSED"
                    }
                ),
            ));
        }
        out.push((
            El::F11Judge,
            Rect::new(808.0, 430.0, 440.0, 34.0),
            "Judge all five verdicts".into(),
        ));
    } else if chamber == 3 {
        for (shape, derived_flag) in w.derived.iter().enumerate() {
            out.push((
                El::F11Derive(shape as u8),
                Rect::new(808.0, 202.0 + shape as f32 * 44.0, 440.0, 34.0),
                format!(
                    "{}: {}",
                    content::DERIVE_SHAPES[shape].0,
                    if *derived_flag {
                        "DERIVED"
                    } else {
                        "not derived"
                    }
                ),
            ));
        }
        out.push((
            El::F11ErrorLine,
            Rect::new(808.0, 290.0, 440.0, 34.0),
            format!(
                "Loom error line {}: {}",
                w.error_line + 1,
                content::DERIVE_SHAPES[usize::from(content::DERIVE_REFUSED)].1
                    [usize::from(w.error_line)]
            ),
        ));
        out.push((
            El::F11ErrorReason,
            Rect::new(808.0, 334.0, 440.0, 34.0),
            format!(
                "Loom error reason {} of {} (cycle)",
                w.error_reason + 1,
                content::DERIVE_REASONS.len()
            ),
        ));
        out.push((
            El::F11Judge,
            Rect::new(808.0, 430.0, 440.0, 34.0),
            "Judge the derivations".into(),
        ));
    } else {
        for exhibit in 0..4 {
            out.push((
                El::F11Match(exhibit as u8),
                Rect::new(808.0, 190.0 + exhibit as f32 * 40.0, 440.0, 34.0),
                format!(
                    "Exhibit {}: line {} — {}",
                    exhibit + 1,
                    w.matches[exhibit] + 1,
                    content::GALLERY_LINES[w.matches[exhibit] as usize]
                ),
            ));
        }
        out.push((
            El::F11Gentle,
            Rect::new(808.0, 354.0, 440.0, 34.0),
            format!(
                "The Gentle Total (exhibit {}): {}",
                content::GALLERY_GENTLE + 1,
                if w.gentle_flagged {
                    "FLAGGED"
                } else {
                    "not flagged"
                }
            ),
        ));
        out.push((
            El::F11Panic,
            Rect::new(808.0, 398.0, 440.0, 34.0),
            format!(
                "The die-panic card: {}",
                if w.panic_flagged {
                    "FLAGGED"
                } else {
                    "not flagged"
                }
            ),
        ));
        out.push((
            El::F11Judge,
            Rect::new(808.0, 446.0, 440.0, 34.0),
            "Judge the matches".into(),
        ));
    }
    out
}

/// How many of the Cell's chambers have landed their trials;
/// the frontier grows per step (Step 1: none — every chamber
/// door reports its trial pending).
fn floor12_frontier() -> usize {
    5
}

/// Floor 12's shared draw/hit-test surface; the shell draws
/// these exact rectangles.
pub fn floor12_controls(game: &Game, chamber: usize) -> Vec<(El, Rect, String)> {
    if chamber >= 5 {
        return Vec::new();
    }
    let w = &game.expedition.floor12.chambers[chamber].work;
    let mut out = vec![(
        El::F12Watch,
        Rect::new(30.0, 150.0, 374.0, 34.0),
        "Watch the demonstration".into(),
    )];
    if chamber == 0 {
        out.push((
            El::F12Port,
            Rect::new(30.0, 202.0, 374.0, 34.0),
            format!(
                "Run the port trial on the Cell: {}",
                if w.ported { "WALKED" } else { "not walked" }
            ),
        ));
        for (i, (name, _)) in content::CELL_STORES.iter().enumerate() {
            out.push((
                El::F12Audit(i as u8),
                Rect::new(808.0, 190.0 + i as f32 * 38.0, 440.0, 34.0),
                format!(
                    "Store {} — {}: {}",
                    i + 1,
                    name,
                    if w.audit[i] == 0 {
                        "CORE-ONLY"
                    } else {
                        "STD-TAINTED"
                    }
                ),
            ));
        }
        out.push((
            El::F12Judge,
            Rect::new(808.0, 430.0, 440.0, 34.0),
            "Judge the audit".into(),
        ));
    } else if chamber == 1 {
        for (i, step) in content::BOOT_STEPS.iter().enumerate() {
            out.push((
                El::F12Boot(i as u8),
                Rect::new(808.0, 202.0 + i as f32 * 44.0, 440.0, 34.0),
                format!(
                    "Press {} — {}: {}",
                    i + 1,
                    step,
                    if w.boot[i] { "WALKED" } else { "not walked" }
                ),
            ));
        }
        out.push((
            El::F12Panic,
            Rect::new(808.0, 354.0, 440.0, 34.0),
            format!(
                "Strike the red press — induce the panic: {}",
                if w.panic_walked {
                    "HANDLED"
                } else {
                    "not induced"
                }
            ),
        ));
    } else if chamber == 2 {
        out.push((
            El::F12Twin,
            Rect::new(30.0, 202.0, 374.0, 34.0),
            format!(
                "Exhibit the caching twin: {}",
                if w.twin_failed {
                    "FAILED"
                } else {
                    "not exhibited"
                }
            ),
        ));
        for (i, (label, _)) in content::DOOR_OPS.iter().enumerate() {
            out.push((
                El::F12Op(i as u8),
                Rect::new(808.0, 182.0 + i as f32 * 36.0, 440.0, 32.0),
                format!(
                    "Touch {} — {}: {}",
                    i + 1,
                    label,
                    if w.ops[i] { "WALKED" } else { "not walked" }
                ),
            ));
        }
        for (i, class) in content::DOOR_CLASSES.iter().enumerate() {
            out.push((
                El::F12NameClass(i as u8),
                Rect::new(808.0, 338.0 + i as f32 * 36.0, 440.0, 32.0),
                format!("Name the frozen class — {}", class),
            ));
        }
        out.push((
            El::F12Judge,
            Rect::new(808.0, 458.0, 440.0, 32.0),
            "Judge the door".into(),
        ));
    } else if chamber == 3 {
        for (i, beat) in content::STORM_BEATS.iter().enumerate() {
            out.push((
                El::F12Beat(i as u8),
                Rect::new(808.0, 182.0 + i as f32 * 36.0, 440.0, 32.0),
                format!(
                    "Beat {} — {}: {}",
                    i + 1,
                    beat,
                    if w.storm[i] { "WALKED" } else { "not walked" }
                ),
            ));
        }
        out.push((
            El::F12Judge,
            Rect::new(808.0, 410.0, 440.0, 34.0),
            "Judge the storm".into(),
        ));
    } else if chamber == 4 {
        for (i, road) in content::ROAD_NAMES.iter().enumerate() {
            out.push((
                El::F12Road(i as u8),
                Rect::new(808.0, 182.0 + i as f32 * 38.0, 440.0, 34.0),
                format!(
                    "Run the driver on {}: {}",
                    road,
                    if w.roads[i] { "RUN" } else { "not run" }
                ),
            ));
        }
        out.push((
            El::F12Compare,
            Rect::new(808.0, 266.0, 440.0, 34.0),
            format!(
                "Compare the readings: {}",
                if w.readings_match {
                    "EQUAL"
                } else {
                    "not compared"
                }
            ),
        ));
    }
    out
}

#[cfg(test)]
mod floor11_step2_gui_tests {
    use super::*;
    use crate::{content, puzzles};
    fn click(g: &mut Game, el: El) {
        // Shell UI rung: the tabs and verb chips live in the
        // pop-up menu now — a pointer player opens it first.
        if matches!(
            el,
            El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
        ) && g.overlay == Overlay::None
        {
            click(g, El::TabMenu);
        }
        let r = layout(g)
            .into_iter()
            .find(|(e, _)| *e == el)
            .unwrap_or_else(|| panic!("missing {el:?} on {:?} / {:?}", g.screen, g.overlay))
            .1;
        assert_eq!(hit_test(g, r.cx(), r.cy()), Some(el));
        g.pointer_down(r.cx(), r.cy());
        g.pointer_up(r.cx(), r.cy());
    }
    fn ready() -> Game {
        let mut g = Game::new();
        // Normal shell load callback for the existing earned upstream fixture.
        // No screen, expedition, or new-floor progress assignment.
        g.continue_expedition();
        g.on_load_result(Expedition::load_json(include_str!(
            "../tests/fixtures/floor7-earned.json"
        )));
        assert_eq!(g.expedition.floor11, crate::state::Floor11Progress::new());
        click(&mut g, El::DoorFloor2);
        click(&mut g, El::DoorFloor11);
        assert_eq!(g.screen, Screen::Floor11Hub);
        g
    }
    fn close(g: &mut Game) {
        click(g, El::OverlayClose);
    }
    fn counts(g: &mut Game) {
        for (row, total) in puzzles::rune_hashmark_totals().iter().enumerate() {
            for _ in 0..*total {
                click(g, El::F11Prediction(row as u8));
            }
        }
    }
    fn judge(g: &mut Game) {
        click(g, El::F11Judge);
        close(g);
    }
    fn repair(g: &mut Game) {
        click(g, El::Chip(Verb::Prove));
        click(g, El::Seal);
        assert!(g.seal_armed(), "{}", g.status);
        click(g, El::SealConfirm);
        assert!(!g.seal_armed());
    }
    fn first(g: &mut Game) {
        click(g, El::Floor11Door(0));
        click(g, El::F11Watch);
        close(g);
        counts(g);
        judge(g);
        repair(g);
        click(g, El::F11Return);
    }
    fn read_page(g: &mut Game, page: u8) {
        click(g, El::F11ReadPage(page));
        let text = g.reading_text(ReadingKind::Inscription);
        assert!(text.contains(content::RUNE_PAGES[usize::from(page)].0));
        close(g);
    }
    fn names(g: &mut Game) {
        for (page, key) in content::RUNE_MARKS_KEY.iter().enumerate() {
            read_page(g, page as u8);
            for name in 0..4 {
                if key & (1 << name) != 0 {
                    click(g, El::F11Mark(page as u8, name));
                }
            }
        }
    }
    fn hints(g: &mut Game, rungs: u8) {
        click(g, El::Chip(Verb::Hint));
        for rung in 1..=rungs {
            assert!(
                g.reading_text(ReadingKind::Hint)
                    .contains(&format!("Rung {rung} of 4"))
            );
            if rung < rungs {
                click(g, El::HintDeeper);
            }
        }
        close(g);
    }
    fn loadable(g: &Game) {
        let save = g.expedition.save_json().unwrap();
        assert_eq!(Expedition::load_json(&save).unwrap(), g.expedition);
    }
    #[test]
    fn both_chambers_are_pointer_earned_with_exact_tables_and_facets() {
        let mut g = ready();
        first(&mut g);
        click(&mut g, El::Floor11Door(1));
        names(&mut g);
        click(&mut g, El::F11Capture(content::RUNE_CAPTURE_PAGE));
        repair(&mut g);
        assert_eq!(g.expedition.floor11_chambers_repaired(), 2);
        assert!(g.expedition.floor11.chambers[..2].iter().all(|p| p.facet));
        assert!(
            g.expedition.floor11.chambers[2..]
                .iter()
                .all(|p| p.state == ChamberState::Unworked)
        );
        assert!(!g.expedition.floor11_complete());
        loadable(&g);
    }
    #[test]
    fn first_three_hint_rungs_preserve_facet_and_fourth_forfeits_only_one() {
        let mut g = ready();
        click(&mut g, El::Floor11Door(0));
        hints(&mut g, 3);
        counts(&mut g);
        judge(&mut g);
        repair(&mut g);
        assert!(g.expedition.floor11.chambers[0].facet);
        click(&mut g, El::F11Return);
        click(&mut g, El::Floor11Door(1));
        hints(&mut g, 4);
        names(&mut g);
        click(&mut g, El::F11Capture(content::RUNE_CAPTURE_PAGE));
        repair(&mut g);
        assert!(!g.expedition.floor11.chambers[1].facet);
        assert_eq!(g.expedition.floor11.chambers[1].hints_used, 4);
        loadable(&g);
    }
    #[test]
    fn partial_work_survives_normal_reload_then_earns_proof() {
        let mut g = ready();
        click(&mut g, El::Floor11Door(0));
        counts(&mut g);
        let saved = g.expedition.save_json().unwrap();
        g.on_load_result(Expedition::load_json(&saved));
        click(&mut g, El::DoorFloor2);
        click(&mut g, El::DoorFloor11);
        click(&mut g, El::Floor11Door(0));
        assert_eq!(
            g.expedition.floor11.chambers[0].work.predictions,
            puzzles::rune_hashmark_totals()
        );
        assert!(!g.expedition.floor11.chambers[0].work.judged);
        judge(&mut g);
        repair(&mut g);
        loadable(&g);
    }
    #[test]
    fn every_control_has_clear_geometry_and_every_page_is_readable() {
        let mut g = ready();
        for chamber in 0..2 {
            if chamber == 0 {
                click(&mut g, El::Floor11Door(0));
            } else {
                click(&mut g, El::Floor11Door(1));
            }
            for page in 0..4 {
                if chamber == 1 {
                    read_page(&mut g, page);
                }
                for (el, r, _) in floor11_controls(&g, chamber) {
                    assert_eq!(hit_test(&g, r.cx(), r.cy()), Some(el));
                    assert!(r.x >= 16.0 && r.x + r.w <= 1264.0 && r.y >= 76.0 && r.y + r.h < 664.0);
                    for (other, o) in layout(&g) {
                        if other == el {
                            continue;
                        }
                        assert!(
                            !(r.x < o.x + o.w
                                && o.x < r.x + r.w
                                && r.y < o.y + o.h
                                && o.y < r.y + r.h),
                            "{el:?} overlaps {other:?}"
                        );
                    }
                }
            }
            if chamber == 0 {
                counts(&mut g);
                judge(&mut g);
                repair(&mut g);
                click(&mut g, El::F11Return);
            }
        }
    }
    #[test]
    fn unjudged_and_both_wrong_edge_counts_cannot_file_or_strike() {
        let mut g = ready();
        click(&mut g, El::Floor11Door(0));
        counts(&mut g);
        click(&mut g, El::Chip(Verb::Prove));
        click(&mut g, El::Seal);
        assert!(!g.seal_armed());
        for row in [3, 4] {
            click(&mut g, El::F11Prediction(row));
            judge(&mut g);
            click(&mut g, El::Chip(Verb::Prove));
            click(&mut g, El::Seal);
            assert!(!g.seal_armed());
            assert_eq!(
                g.expedition.floor11.chambers[0].state,
                ChamberState::Unworked
            );
            for _ in 0..content::RUNE_COUNT_MAX {
                click(&mut g, El::F11Prediction(row));
            }
        }
        judge(&mut g);
        repair(&mut g);
        loadable(&g);
    }
    #[test]
    fn default_capture_wrong_page_and_one_wrong_name_are_each_refused() {
        let mut g = ready();
        first(&mut g);
        click(&mut g, El::Floor11Door(1));
        names(&mut g);
        assert_eq!(
            g.expedition.floor11.chambers[1].work.capture_found,
            content::RUNE_CAPTURE_NOT_YET
        );
        for page in [None, Some(0), Some(1), Some(3)] {
            if let Some(page) = page {
                click(&mut g, El::F11Capture(page));
            }
            click(&mut g, El::Chip(Verb::Prove));
            click(&mut g, El::Seal);
            assert!(!g.seal_armed());
        }
        click(&mut g, El::F11Capture(content::RUNE_CAPTURE_PAGE));
        read_page(&mut g, 2);
        click(&mut g, El::F11Mark(2, 3));
        click(&mut g, El::Chip(Verb::Prove));
        click(&mut g, El::Seal);
        assert!(!g.seal_armed());
        click(&mut g, El::F11Mark(2, 3));
        repair(&mut g);
        loadable(&g);
    }
    #[test]
    fn out_of_order_doors_and_edits_after_diagnosis_cannot_keep_an_armed_seal() {
        let mut g = ready();
        for door in [1, 2, 3, 4] {
            click(&mut g, El::Floor11Door(door));
            assert_eq!(g.screen, Screen::Floor11Hub);
        }
        click(&mut g, El::Floor11Door(0));
        counts(&mut g);
        judge(&mut g);
        click(&mut g, El::Chip(Verb::Prove));
        click(&mut g, El::Seal);
        assert!(g.seal_armed());
        click(&mut g, El::SealCancel);
        assert!(!g.seal_armed());
        click(&mut g, El::Seal);
        click(&mut g, El::F11Prediction(0));
        assert!(!g.seal_armed());
        assert!(!g.expedition.floor11.chambers[0].work.judged);
        assert_eq!(
            g.expedition.floor11.chambers[0].state,
            ChamberState::Unworked
        );
        click(&mut g, El::Seal);
        assert!(!g.seal_armed());
        loadable(&g);
    }
    #[test]
    fn reset_cascades_without_erasing_hints_or_leaving_stale_repairs() {
        let mut g = ready();
        first(&mut g);
        click(&mut g, El::Floor11Door(1));
        hints(&mut g, 4);
        names(&mut g);
        click(&mut g, El::F11Capture(content::RUNE_CAPTURE_PAGE));
        repair(&mut g);
        let work = g.expedition.floor11.chambers[1].work.clone();
        read_page(&mut g, 0);
        click(&mut g, El::F11Mark(0, 0));
        click(&mut g, El::F11Capture(0));
        assert_eq!(
            g.expedition.floor11.chambers[1].work, work,
            "repaired work is immutable"
        );
        click(&mut g, El::F11Return);
        click(&mut g, El::Floor11Door(0));
        // Reading rung four after repair must also leave a valid facet record.
        hints(&mut g, 4);
        assert!(!g.expedition.floor11.chambers[0].facet);
        loadable(&g);
        click(&mut g, El::ResetChamber);
        assert_eq!(g.expedition.floor11_chambers_repaired(), 0);
        assert_eq!(g.expedition.floor11.chambers[1].hints_used, 4);
        assert_eq!(
            g.expedition.floor11.chambers[1].work.capture_found,
            content::RUNE_CAPTURE_NOT_YET
        );
        loadable(&g);
        counts(&mut g);
        judge(&mut g);
        repair(&mut g);
        assert!(
            !g.expedition.floor11.chambers[0].facet,
            "reset cannot wash hint history"
        );
        loadable(&g);
    }
}

#[cfg(test)]
mod floor11_step3_gui_tests {
    use super::*;
    use crate::{content, puzzles};
    fn click(g: &mut Game, el: El) {
        // Shell UI rung: the tabs and verb chips live in the
        // pop-up menu now — a pointer player opens it first.
        if matches!(
            el,
            El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
        ) && g.overlay == Overlay::None
        {
            click(g, El::TabMenu);
        }
        let r = layout(g)
            .into_iter()
            .find(|(e, _)| *e == el)
            .unwrap_or_else(|| panic!("missing {el:?} on {:?} / {:?}", g.screen, g.overlay))
            .1;
        assert_eq!(hit_test(g, r.cx(), r.cy()), Some(el));
        g.pointer_down(r.cx(), r.cy());
        g.pointer_up(r.cx(), r.cy());
    }
    fn ready() -> Game {
        let mut g = Game::new();
        g.continue_expedition();
        g.on_load_result(Expedition::load_json(include_str!(
            "../tests/fixtures/floor7-earned.json"
        )));
        assert_eq!(g.expedition.floor11, crate::state::Floor11Progress::new());
        click(&mut g, El::DoorFloor2);
        click(&mut g, El::DoorFloor11);
        assert_eq!(g.screen, Screen::Floor11Hub);
        g
    }
    fn close(g: &mut Game) {
        click(g, El::OverlayClose);
    }
    fn repair(g: &mut Game) {
        click(g, El::Chip(Verb::Prove));
        click(g, El::Seal);
        assert!(g.seal_armed(), "{}", g.status);
        click(g, El::SealConfirm);
        assert!(!g.seal_armed());
    }
    fn loadable(g: &Game) {
        let save = g.expedition.save_json().unwrap();
        assert_eq!(Expedition::load_json(&save).unwrap(), g.expedition);
    }
    fn die(g: &mut Game) {
        click(g, El::Floor11Door(0));
        click(g, El::F11Watch);
        close(g);
        for (row, total) in puzzles::rune_hashmark_totals().iter().enumerate() {
            for _ in 0..*total {
                click(g, El::F11Prediction(row as u8));
            }
        }
        click(g, El::F11Judge);
        close(g);
        repair(g);
        click(g, El::F11Return);
    }
    fn read_page(g: &mut Game, page: u8) {
        click(g, El::F11ReadPage(page));
        let text = g.reading_text(ReadingKind::Inscription);
        assert!(text.contains(content::RUNE_PAGES[usize::from(page)].0));
        close(g);
    }
    fn scriptorium(g: &mut Game) {
        click(g, El::Floor11Door(1));
        for (page, key) in content::RUNE_MARKS_KEY.iter().enumerate() {
            read_page(g, page as u8);
            for name in 0..4 {
                if key & (1 << name) != 0 {
                    click(g, El::F11Mark(page as u8, name));
                }
            }
        }
        click(g, El::F11Capture(content::RUNE_CAPTURE_PAGE));
        repair(g);
        click(g, El::F11Return);
    }
    fn press(g: &mut Game) {
        click(g, El::Floor11Door(2));
        click(g, El::F11Watch);
        assert!(
            g.reading_text(ReadingKind::Inscription)
                .contains(content::PRESS_BRIEFS[4])
        );
        close(g);
        // The key is [0, 0, 1, 1, 0]: refuse briefs 3 and 4 (rows 2 and 3).
        click(g, El::F11Verdict(2));
        click(g, El::F11Verdict(3));
        click(g, El::F11Judge);
        assert!(
            g.reading_text(ReadingKind::Inscription)
                .contains("the press rules Refused: exact")
        );
        close(g);
        repair(g);
        click(g, El::F11Return);
    }
    fn derive(g: &mut Game) {
        click(g, El::Floor11Door(3));
        click(g, El::F11Watch);
        assert!(
            g.reading_text(ReadingKind::Inscription)
                .contains("warp: thread")
        );
        close(g);
        click(g, El::F11Derive(0));
        click(g, El::F11Derive(1));
        // The loom refuses at its second line (index 1), for reason 1.
        click(g, El::F11ErrorLine);
        click(g, El::F11ErrorReason);
        click(g, El::F11Judge);
        assert!(
            !g.reading_text(ReadingKind::Inscription)
                .contains("mismatch")
        );
        close(g);
        repair(g);
        click(g, El::F11Return);
    }
    #[test]
    fn press_chamber_is_pointer_earned_after_the_first_two() {
        let mut g = ready();
        die(&mut g);
        scriptorium(&mut g);
        press(&mut g);
        assert_eq!(g.expedition.floor11_chambers_repaired(), 3);
        assert!(g.expedition.floor11.chambers[2].facet);
        assert!(
            g.expedition.floor11.chambers[3..]
                .iter()
                .all(|p| p.state == ChamberState::Unworked)
        );
        assert!(!g.expedition.floor11_complete());
        loadable(&g);
    }
    #[test]
    fn press_controls_have_clear_geometry() {
        let mut g = ready();
        die(&mut g);
        scriptorium(&mut g);
        click(&mut g, El::Floor11Door(2));
        for (el, r, _) in floor11_controls(&g, 2) {
            assert_eq!(hit_test(&g, r.cx(), r.cy()), Some(el));
            assert!(r.x >= 16.0 && r.x + r.w <= 1264.0 && r.y >= 76.0 && r.y + r.h < 664.0);
            for (other, o) in layout(&g) {
                if other == el {
                    continue;
                }
                assert!(
                    !(r.x < o.x + o.w && o.x < r.x + r.w && r.y < o.y + o.h && o.y < r.y + r.h),
                    "{el:?} overlaps {other:?}"
                );
            }
        }
    }
    #[test]
    fn unjudged_press_verdicts_cannot_file_or_strike() {
        let mut g = ready();
        die(&mut g);
        scriptorium(&mut g);
        click(&mut g, El::Floor11Door(2));
        click(&mut g, El::F11Verdict(2));
        click(&mut g, El::F11Verdict(3));
        click(&mut g, El::Chip(Verb::Prove));
        click(&mut g, El::Seal);
        assert!(!g.seal_armed());
        assert_eq!(
            g.expedition.floor11.chambers[2].state,
            ChamberState::Unworked
        );
    }
    #[test]
    fn derive_chamber_is_pointer_earned_after_the_first_three() {
        let mut g = ready();
        die(&mut g);
        scriptorium(&mut g);
        press(&mut g);
        derive(&mut g);
        assert_eq!(g.expedition.floor11_chambers_repaired(), 4);
        assert!(g.expedition.floor11.chambers[3].facet);
        assert_eq!(
            g.expedition.floor11.chambers[4].state,
            ChamberState::Unworked
        );
        assert!(!g.expedition.floor11_complete());
        loadable(&g);
    }
    #[test]
    fn derive_controls_have_clear_geometry() {
        let mut g = ready();
        die(&mut g);
        scriptorium(&mut g);
        press(&mut g);
        click(&mut g, El::Floor11Door(3));
        for (el, r, _) in floor11_controls(&g, 3) {
            assert_eq!(hit_test(&g, r.cx(), r.cy()), Some(el));
            assert!(r.x >= 16.0 && r.x + r.w <= 1264.0 && r.y >= 76.0 && r.y + r.h < 664.0);
            for (other, o) in layout(&g) {
                if other == el {
                    continue;
                }
                assert!(
                    !(r.x < o.x + o.w && o.x < r.x + r.w && r.y < o.y + o.h && o.y < r.y + r.h),
                    "{el:?} overlaps {other:?}"
                );
            }
        }
        assert!(floor11_controls(&g, 5).is_empty());
    }
    #[test]
    fn unlocated_derive_error_cannot_file_or_strike() {
        let mut g = ready();
        die(&mut g);
        scriptorium(&mut g);
        press(&mut g);
        click(&mut g, El::Floor11Door(3));
        click(&mut g, El::F11Derive(0));
        click(&mut g, El::F11Derive(1));
        click(&mut g, El::Chip(Verb::Prove));
        click(&mut g, El::Seal);
        assert!(!g.seal_armed());
        assert_eq!(
            g.expedition.floor11.chambers[3].state,
            ChamberState::Unworked
        );
    }
}

#[cfg(test)]
mod floor11_gallery_gui_tests {
    use super::*;
    use crate::{content, puzzles};
    fn click(g: &mut Game, el: El) {
        // Shell UI rung: the tabs and verb chips live in the
        // pop-up menu now — a pointer player opens it first.
        if matches!(
            el,
            El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
        ) && g.overlay == Overlay::None
        {
            click(g, El::TabMenu);
        }
        let r = layout(g)
            .into_iter()
            .find(|(e, _)| *e == el)
            .unwrap_or_else(|| panic!("missing {el:?} on {:?} / {:?}", g.screen, g.overlay))
            .1;
        assert_eq!(hit_test(g, r.cx(), r.cy()), Some(el));
        g.pointer_down(r.cx(), r.cy());
        g.pointer_up(r.cx(), r.cy());
    }
    fn ready() -> Game {
        let mut g = Game::new();
        g.continue_expedition();
        g.on_load_result(Expedition::load_json(include_str!(
            "../tests/fixtures/floor7-earned.json"
        )));
        assert_eq!(g.expedition.floor11, crate::state::Floor11Progress::new());
        click(&mut g, El::DoorFloor2);
        click(&mut g, El::DoorFloor11);
        assert_eq!(g.screen, Screen::Floor11Hub);
        g
    }
    fn close(g: &mut Game) {
        click(g, El::OverlayClose);
    }
    fn repair(g: &mut Game) {
        click(g, El::Chip(Verb::Prove));
        click(g, El::Seal);
        assert!(g.seal_armed(), "{}", g.status);
        click(g, El::SealConfirm);
        assert!(!g.seal_armed());
    }
    fn loadable(g: &Game) {
        let save = g.expedition.save_json().unwrap();
        assert_eq!(Expedition::load_json(&save).unwrap(), g.expedition);
    }
    fn die(g: &mut Game) {
        click(g, El::Floor11Door(0));
        click(g, El::F11Watch);
        close(g);
        for (row, total) in puzzles::rune_hashmark_totals().iter().enumerate() {
            for _ in 0..*total {
                click(g, El::F11Prediction(row as u8));
            }
        }
        click(g, El::F11Judge);
        close(g);
        repair(g);
        click(g, El::F11Return);
    }
    fn read_page(g: &mut Game, page: u8) {
        click(g, El::F11ReadPage(page));
        let text = g.reading_text(ReadingKind::Inscription);
        assert!(text.contains(content::RUNE_PAGES[usize::from(page)].0));
        close(g);
    }
    fn scriptorium(g: &mut Game) {
        click(g, El::Floor11Door(1));
        for (page, key) in content::RUNE_MARKS_KEY.iter().enumerate() {
            read_page(g, page as u8);
            for name in 0..4 {
                if key & (1 << name) != 0 {
                    click(g, El::F11Mark(page as u8, name));
                }
            }
        }
        click(g, El::F11Capture(content::RUNE_CAPTURE_PAGE));
        repair(g);
        click(g, El::F11Return);
    }
    fn press(g: &mut Game) {
        click(g, El::Floor11Door(2));
        click(g, El::F11Watch);
        close(g);
        click(g, El::F11Verdict(2));
        click(g, El::F11Verdict(3));
        click(g, El::F11Judge);
        close(g);
        repair(g);
        click(g, El::F11Return);
    }
    fn derive(g: &mut Game) {
        click(g, El::Floor11Door(3));
        click(g, El::F11Watch);
        close(g);
        click(g, El::F11Derive(0));
        click(g, El::F11Derive(1));
        click(g, El::F11ErrorLine);
        click(g, El::F11ErrorReason);
        click(g, El::F11Judge);
        assert!(
            !g.reading_text(ReadingKind::Inscription)
                .contains("mismatch")
        );
        close(g);
        repair(g);
        click(g, El::F11Return);
    }
    fn gallery(g: &mut Game) {
        click(g, El::Floor11Door(4));
        click(g, El::F11Watch);
        assert!(
            g.reading_text(ReadingKind::Inscription)
                .contains("Gentle Total")
        );
        close(g);
        // The key is [1, 3, 2, 0], cycled from the default [0, 0, 0, 0].
        click(g, El::F11Match(0));
        for _ in 0..3 {
            click(g, El::F11Match(1));
        }
        for _ in 0..2 {
            click(g, El::F11Match(2));
        }
        click(g, El::F11Gentle);
        click(g, El::F11Panic);
        click(g, El::F11Judge);
        let text = g.reading_text(ReadingKind::Inscription);
        assert!(text.contains("the gallery rules flagged: exact"), "{text}");
        assert!(!text.contains("mismatch"), "{text}");
        close(g);
        repair(g);
        click(g, El::F11Return);
    }
    #[test]
    fn gallery_is_pointer_earned_after_the_first_four() {
        let mut g = ready();
        die(&mut g);
        scriptorium(&mut g);
        press(&mut g);
        derive(&mut g);
        gallery(&mut g);
        assert_eq!(g.expedition.floor11_chambers_repaired(), 5);
        assert!(g.expedition.floor11.chambers[4].facet);
        assert!(!g.expedition.floor11_complete(), "the FOE still stands");
        loadable(&g);
    }
    #[test]
    fn gallery_controls_have_clear_geometry() {
        let mut g = ready();
        die(&mut g);
        scriptorium(&mut g);
        press(&mut g);
        derive(&mut g);
        click(&mut g, El::Floor11Door(4));
        let controls = floor11_controls(&g, 4);
        assert_eq!(controls.len(), 8, "watch + 4 matches + 2 flags + judge");
        for (el, r, _) in &controls {
            assert_eq!(hit_test(&g, r.cx(), r.cy()), Some(*el));
            assert!(r.x >= 16.0 && r.x + r.w <= 1264.0 && r.y >= 76.0 && r.y + r.h < 664.0);
            for (other, o) in layout(&g) {
                if other == *el {
                    continue;
                }
                assert!(
                    !(r.x < o.x + o.w && o.x < r.x + r.w && r.y < o.y + o.h && o.y < r.y + r.h),
                    "{el:?} overlaps {other:?}"
                );
            }
        }
    }
    #[test]
    fn default_gallery_slate_cannot_file_or_strike() {
        let mut g = ready();
        die(&mut g);
        scriptorium(&mut g);
        press(&mut g);
        derive(&mut g);
        click(&mut g, El::Floor11Door(4));
        click(&mut g, El::Chip(Verb::Prove));
        assert_eq!(
            g.expedition.floor11.chambers[4].state,
            ChamberState::Unworked
        );
        assert!(!g.seal_armed());
        // Matching without flagging still cannot file.
        click(&mut g, El::F11Match(0));
        for _ in 0..3 {
            click(&mut g, El::F11Match(1));
        }
        for _ in 0..2 {
            click(&mut g, El::F11Match(2));
        }
        click(&mut g, El::Chip(Verb::Prove));
        assert_eq!(
            g.expedition.floor11.chambers[4].state,
            ChamberState::Unworked
        );
        assert!(!g.seal_armed());
    }
}
#[cfg(test)]
mod floor11_foe_gui_tests {
    use super::*;

    fn click(g: &mut Game, el: El) {
        // Shell UI rung: the tabs and verb chips live in the
        // pop-up menu now — a pointer player opens it first.
        if matches!(
            el,
            El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
        ) && g.overlay == Overlay::None
        {
            click(g, El::TabMenu);
        }
        let r = layout(g).into_iter().find(|(e, _)| *e == el).unwrap().1;
        assert_eq!(hit_test(g, r.cx(), r.cy()), Some(el));
        g.pointer_down(r.cx(), r.cy());
        g.pointer_up(r.cx(), r.cy());
    }

    fn foe_ready_game() -> Game {
        let mut g = Game::new();
        g.expedition.floor2.foe.state = FoeState::Fallen;
        g.expedition.floor4.foe.state = FoeState::Fallen;
        g.expedition.floor5.foe.state = FoeState::Fallen;
        g.expedition.floor6.foe.state = FoeState::Fallen;
        g.expedition.floor7.foe.state = FoeState::Fallen;
        let e = &mut g.expedition;
        e.floor11.chambers[0].work.predictions = puzzles::rune_hashmark_totals();
        e.floor11.chambers[0].work.judged = true;
        e.floor11.chambers[1].work.marks = content::RUNE_MARKS_KEY;
        e.floor11.chambers[1].work.capture_found = content::RUNE_CAPTURE_PAGE;
        e.floor11.chambers[2].work.verdicts = content::PRESS_VERDICTS;
        e.floor11.chambers[2].work.judged = true;
        e.floor11.chambers[3].work.derived = [true, true];
        e.floor11.chambers[3].work.error_line = content::DERIVE_ERROR_LINE;
        e.floor11.chambers[3].work.error_reason = content::DERIVE_ERROR_REASON;
        e.floor11.chambers[4].work.matches = content::GALLERY_MATCHES;
        e.floor11.chambers[4].work.gentle_flagged = true;
        e.floor11.chambers[4].work.panic_flagged = true;
        for index in 0..5 {
            e.floor11_file_proof(index).unwrap();
            e.floor11_repair_chamber(index).unwrap();
        }
        g.screen = Screen::Floor11Hub;
        g
    }

    fn file_everything(g: &mut Game, complete_table: bool) {
        use RuneAction::*;
        click(g, El::F11Foe(Exhibit(0)));
        for _ in 0..content::FOE_CENSUS_COUNT {
            click(g, El::F11Foe(CensusCount));
        }
        for i in [0u8, 1, 3] {
            click(g, El::F11Foe(CensusName(i)));
        }
        click(g, El::F11Foe(Exhibit(1)));
        for _ in 0..content::FOE_CLASS_SIZE {
            click(g, El::F11Foe(ClassSize));
        }
        click(g, El::F11Foe(Exhibit(2)));
        for _ in 0..content::FOE_ARRIVAL {
            click(g, El::F11Foe(Arrival));
        }
        for (i, total) in puzzles::rune_hashmark_totals().iter().enumerate() {
            for _ in 0..*total {
                click(g, El::F11Foe(Trial(i as u8)));
            }
        }
        // Table cells start UNSET (4) and cycle 4 -> 0 -> 1 -> 2 -> 3,
        // so reaching value v takes v + 1 clicks.
        let cells = if complete_table {
            content::FOE_TABLE
        } else {
            [content::FOE_TABLE[0], content::FOE_TABLE[1], 0]
        };
        for (i, v) in cells.iter().enumerate() {
            let clicks = if complete_table || i < 2 {
                usize::from(*v) + 1
            } else {
                0
            };
            for _ in 0..clicks {
                click(g, El::F11Foe(Table(i as u8)));
            }
        }
    }

    // validation: the foe door opens after five repairs and every
    // foe control hit-tests to itself.
    #[test]
    fn foe_door_opens_and_controls_are_clean() {
        let mut g = foe_ready_game();
        click(&mut g, El::DoorFoe11);
        assert_eq!(g.screen, Screen::Floor11Foe);
        for (el, r) in layout(&g) {
            if matches!(el, El::F11Foe(_) | El::F11Return) {
                assert_eq!(hit_test(&g, r.cx(), r.cy()), Some(el), "{el:?}");
            }
        }
    }

    // validation: the full encounter click-through — exhibits,
    // census, class, arrival, trials, table, prove, seal, confirm —
    // fells the Second Tongue and completes Floor 11.
    #[test]
    fn foe_click_through_fells_the_second_tongue() {
        let mut g = foe_ready_game();
        click(&mut g, El::DoorFoe11);
        file_everything(&mut g, true);
        click(&mut g, El::Chip(Verb::Prove));
        assert_eq!(g.expedition.floor11.foe.state, FoeState::Exposed);
        click(&mut g, El::Seal);
        assert!(g.seal_armed());
        click(&mut g, El::SealConfirm);
        assert!(g.expedition.floor11_complete());
        assert!(
            g.expedition
                .codex
                .iter()
                .any(|s| s == content::RUNESTONE_TEXT)
        );
        assert!(g.expedition.pack.iter().any(|s| s == "The Runesmith's Die"));
    }

    // adversarial: the foe door refuses before five repairs, and
    // census filing refuses before the first exhibit.
    #[test]
    fn foe_door_and_premature_filing_refuse() {
        let mut g = Game::new();
        g.expedition.floor2.foe.state = FoeState::Fallen;
        g.expedition.floor4.foe.state = FoeState::Fallen;
        g.expedition.floor5.foe.state = FoeState::Fallen;
        g.expedition.floor6.foe.state = FoeState::Fallen;
        g.expedition.floor7.foe.state = FoeState::Fallen;
        g.screen = Screen::Floor11Hub;
        click(&mut g, El::DoorFoe11);
        assert_eq!(g.screen, Screen::Floor11Hub);

        let mut g = foe_ready_game();
        click(&mut g, El::DoorFoe11);
        click(&mut g, El::F11Foe(RuneAction::CensusCount));
        assert_eq!(g.expedition.floor11.foe.census_count, 0);
    }

    // adversarial: with one table cell left unnamed, Prove refuses
    // and the FOE stands.
    #[test]
    fn foe_incomplete_table_refuses_prove() {
        let mut g = foe_ready_game();
        click(&mut g, El::DoorFoe11);
        file_everything(&mut g, false);
        assert_eq!(g.expedition.floor11.foe.table[2], content::FOE_TABLE_UNSET);
        click(&mut g, El::Chip(Verb::Prove));
        assert_eq!(g.expedition.floor11.foe.state, FoeState::Standing);
        assert!(!g.expedition.floor11_complete());
    }
}

#[cfg(test)]
mod floor12_step3_gui_tests {
    use super::*;
    fn click(g: &mut Game, el: El) {
        // Shell UI rung: the tabs and verb chips live in the
        // pop-up menu now — a pointer player opens it first.
        if matches!(
            el,
            El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
        ) && g.overlay == Overlay::None
        {
            click(g, El::TabMenu);
        }
        let r = layout(g)
            .into_iter()
            .find(|(e, _)| *e == el)
            .unwrap_or_else(|| panic!("element not laid out: {el:?}"))
            .1;
        assert_eq!(hit_test(g, r.cx(), r.cy()), Some(el));
        g.pointer_down(r.cx(), r.cy());
        g.pointer_up(r.cx(), r.cy());
    }
    fn ready() -> Game {
        let mut g = Game::new();
        g.continue_expedition();
        g.on_load_result(Expedition::load_json(include_str!(
            "../tests/fixtures/floor7-earned.json"
        )));
        click(&mut g, El::DoorFloor4);
        click(&mut g, El::DoorFloor5);
        click(&mut g, El::DoorFloor12);
        assert_eq!(g.screen, Screen::Floor12Hub);
        g
    }
    fn earn_quarry(g: &mut Game) {
        click(g, El::Floor12Door(0));
        for i in 0..6u8 {
            if crate::content::CELL_AUDIT_KEY[usize::from(i)] == 1 {
                click(g, El::F12Audit(i));
            }
        }
        click(g, El::F12Port);
        click(g, El::Chip(Verb::Prove));
        click(g, El::Seal);
        click(g, El::SealConfirm);
        assert_eq!(
            g.expedition.floor12.chambers[0].state,
            ChamberState::Repaired
        );
        click(g, El::F12Return);
    }
    fn earn_panic(g: &mut Game) {
        click(g, El::Floor12Door(1));
        for step in 0..3u8 {
            click(g, El::F12Boot(step));
        }
        click(g, El::F12Panic);
        click(g, El::Chip(Verb::Prove));
        click(g, El::Seal);
        click(g, El::SealConfirm);
        assert_eq!(
            g.expedition.floor12.chambers[1].state,
            ChamberState::Repaired
        );
        click(g, El::F12Return);
    }
    fn earn_door(g: &mut Game) {
        click(g, El::Floor12Door(2));
        click(g, El::F12Watch);
        click(g, El::OverlayClose);
        for touch in 0..4u8 {
            click(g, El::F12Op(touch));
        }
        click(g, El::F12Twin);
        click(g, El::F12NameClass(crate::content::DOOR_CLASS_INDEX));
        click(g, El::F12Judge);
        click(g, El::OverlayClose);
        click(g, El::Chip(Verb::Prove));
        click(g, El::Seal);
        click(g, El::SealConfirm);
        assert_eq!(
            g.expedition.floor12.chambers[2].state,
            ChamberState::Repaired
        );
    }
    // validation: the Volatile Door is earned by pointer
    // alone and the repair survives a save/load roundtrip.
    #[test]
    fn volatile_door_pointer_earn_repairs_and_roundtrips() {
        let mut g = ready();
        earn_quarry(&mut g);
        earn_panic(&mut g);
        earn_door(&mut g);
        let w = &g.expedition.floor12.chambers[2].work;
        assert_eq!(w.ops, [true; 4]);
        assert!(w.twin_failed && w.class_named);
        let saved = g.expedition.save_json().unwrap();
        assert_eq!(Expedition::load_json(&saved).unwrap(), g.expedition);
    }
    // adversarial: the touches refuse out of order, a wrong
    // class name files nothing, and an early filing names
    // the missing proof kinds.
    #[test]
    fn volatile_door_refusals() {
        let mut g = ready();
        earn_quarry(&mut g);
        earn_panic(&mut g);
        click(&mut g, El::Floor12Door(2));
        click(&mut g, El::F12Op(2));
        assert!(!g.expedition.floor12.chambers[2].work.ops[2]);
        assert!(g.status.contains("in order"), "order refusal: {}", g.status);
        click(&mut g, El::F12NameClass(0));
        assert!(!g.expedition.floor12.chambers[2].work.class_named);
        assert!(g.status.contains("does not name that class"));
        click(&mut g, El::Chip(Verb::Prove));
        assert_eq!(
            g.expedition.floor12.chambers[2].state,
            ChamberState::Unworked
        );
        assert!(
            g.status.contains("CLASS NAMED"),
            "kind-naming refusal: {}",
            g.status
        );
    }
    // validation: the Storm Bell is walked beat by beat,
    // judged, repaired, and roundtrips.
    #[test]
    fn storm_bell_pointer_earn_repairs_and_roundtrips() {
        let mut g = ready();
        earn_quarry(&mut g);
        earn_panic(&mut g);
        earn_door(&mut g);
        click(&mut g, El::F12Return);
        click(&mut g, El::Floor12Door(3));
        click(&mut g, El::F12Watch);
        click(&mut g, El::OverlayClose);
        for beat in 0..6u8 {
            click(&mut g, El::F12Beat(beat));
        }
        click(&mut g, El::F12Judge);
        click(&mut g, El::OverlayClose);
        assert!(g.expedition.floor12.chambers[3].work.judged);
        click(&mut g, El::Chip(Verb::Prove));
        click(&mut g, El::Seal);
        click(&mut g, El::SealConfirm);
        assert_eq!(
            g.expedition.floor12.chambers[3].state,
            ChamberState::Repaired
        );
        assert_eq!(g.expedition.floor12_chambers_repaired(), 4);
        let saved = g.expedition.save_json().unwrap();
        assert_eq!(Expedition::load_json(&saved).unwrap(), g.expedition);
    }
    // adversarial: beats refuse out of order, and an
    // unjudged storm's filing is refused.
    #[test]
    fn storm_bell_refusals() {
        let mut g = ready();
        earn_quarry(&mut g);
        earn_panic(&mut g);
        earn_door(&mut g);
        click(&mut g, El::F12Return);
        click(&mut g, El::Floor12Door(3));
        click(&mut g, El::F12Beat(3));
        assert!(!g.expedition.floor12.chambers[3].work.storm[3]);
        assert!(g.status.contains("in order"), "order refusal: {}", g.status);
        for beat in 0..6u8 {
            click(&mut g, El::F12Beat(beat));
        }
        click(&mut g, El::Chip(Verb::Prove));
        assert_eq!(
            g.expedition.floor12.chambers[3].state,
            ChamberState::Unworked
        );
        assert!(
            g.status.contains("ONE PRODUCER"),
            "kind-naming refusal: {}",
            g.status
        );
    }
}

#[cfg(test)]
mod floor12_step4_gui_tests {
    use super::*;
    fn click(g: &mut Game, el: El) {
        // Shell UI rung: the tabs and verb chips live in the
        // pop-up menu now — a pointer player opens it first.
        if matches!(
            el,
            El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
        ) && g.overlay == Overlay::None
        {
            click(g, El::TabMenu);
        }
        let r = layout(g)
            .into_iter()
            .find(|(e, _)| *e == el)
            .unwrap_or_else(|| panic!("element not laid out: {el:?}"))
            .1;
        assert_eq!(hit_test(g, r.cx(), r.cy()), Some(el));
        g.pointer_down(r.cx(), r.cy());
        g.pointer_up(r.cx(), r.cy());
    }
    fn ready() -> Game {
        let mut g = Game::new();
        g.continue_expedition();
        g.on_load_result(Expedition::load_json(include_str!(
            "../tests/fixtures/floor7-earned.json"
        )));
        click(&mut g, El::DoorFloor4);
        click(&mut g, El::DoorFloor5);
        click(&mut g, El::DoorFloor12);
        assert_eq!(g.screen, Screen::Floor12Hub);
        g
    }
    fn repair(g: &mut Game) {
        click(g, El::Chip(Verb::Prove));
        click(g, El::Seal);
        click(g, El::SealConfirm);
    }
    fn earn_quarry(g: &mut Game) {
        click(g, El::Floor12Door(0));
        for i in 0..6u8 {
            if crate::content::CELL_AUDIT_KEY[usize::from(i)] == 1 {
                click(g, El::F12Audit(i));
            }
        }
        click(g, El::F12Port);
        repair(g);
        click(g, El::F12Return);
    }
    fn earn_panic(g: &mut Game) {
        click(g, El::Floor12Door(1));
        for step in 0..3u8 {
            click(g, El::F12Boot(step));
        }
        click(g, El::F12Panic);
        repair(g);
        click(g, El::F12Return);
    }
    fn earn_door(g: &mut Game) {
        click(g, El::Floor12Door(2));
        for touch in 0..4u8 {
            click(g, El::F12Op(touch));
        }
        click(g, El::F12Twin);
        click(g, El::F12NameClass(crate::content::DOOR_CLASS_INDEX));
        repair(g);
        click(g, El::F12Return);
    }
    fn earn_storm(g: &mut Game) {
        click(g, El::Floor12Door(3));
        for beat in 0..6u8 {
            click(g, El::F12Beat(beat));
        }
        click(g, El::F12Judge);
        click(g, El::OverlayClose);
        repair(g);
        click(g, El::F12Return);
    }
    fn earn_roads(g: &mut Game) {
        click(g, El::Floor12Door(4));
        click(g, El::F12Watch);
        click(g, El::OverlayClose);
        click(g, El::F12Road(0));
        click(g, El::F12Road(1));
        click(g, El::F12Compare);
        click(g, El::OverlayClose);
        repair(g);
        click(g, El::F12Return);
    }
    fn earn_all(g: &mut Game) {
        earn_quarry(g);
        earn_panic(g);
        earn_door(g);
        earn_storm(g);
        earn_roads(g);
        assert_eq!(g.expedition.floor12_chambers_repaired(), 5);
    }
    // validation: the Two Roads Driver is earned by pointer
    // alone and roundtrips.
    #[test]
    fn two_roads_pointer_earn_repairs_and_roundtrips() {
        let mut g = ready();
        earn_quarry(&mut g);
        earn_panic(&mut g);
        earn_door(&mut g);
        earn_storm(&mut g);
        earn_roads(&mut g);
        let w = &g.expedition.floor12.chambers[4].work;
        assert_eq!(w.roads, [true; 2]);
        assert!(w.readings_match);
        let saved = g.expedition.save_json().unwrap();
        assert_eq!(Expedition::load_json(&saved).unwrap(), g.expedition);
    }
    // adversarial: comparing with fewer than two readings
    // refuses, and filing before comparing names the kinds.
    #[test]
    fn two_roads_refusals() {
        let mut g = ready();
        earn_quarry(&mut g);
        earn_panic(&mut g);
        earn_door(&mut g);
        earn_storm(&mut g);
        click(&mut g, El::Floor12Door(4));
        click(&mut g, El::F12Compare);
        assert!(!g.expedition.floor12.chambers[4].work.readings_match);
        assert!(
            g.status.contains("both roads"),
            "compare refusal: {}",
            g.status
        );
        click(&mut g, El::F12Road(0));
        click(&mut g, El::F12Road(1));
        click(&mut g, El::Chip(Verb::Prove));
        assert_eq!(
            g.expedition.floor12.chambers[4].state,
            ChamberState::Unworked
        );
        assert!(
            g.status.contains("EQUAL READINGS"),
            "kind-naming refusal: {}",
            g.status
        );
    }
    // validation: the FOE falls by pointer alone — exhibits,
    // log, refusal, parts, prove, seal — and the floor
    // completes with stone and loot recorded.
    #[test]
    fn foe_pointer_fall_completes_the_floor() {
        let mut g = ready();
        earn_all(&mut g);
        click(&mut g, El::DoorFoe12);
        assert_eq!(g.screen, Screen::Floor12Foe);
        for i in 0..3u8 {
            click(&mut g, El::F12Foe(CellAction::Exhibit(i)));
        }
        for i in 0..5u8 {
            click(&mut g, El::F12Foe(CellAction::LogLine(i)));
        }
        click(&mut g, El::F12Foe(CellAction::OfferHalf));
        assert!(g.expedition.floor12.foe.half_refused);
        assert!(
            g.status.contains("wholes only"),
            "half refusal exhibited: {}",
            g.status
        );
        for i in 0..4u8 {
            click(&mut g, El::F12Foe(CellAction::Part(i)));
        }
        assert!(g.expedition.floor12.foe.gate_passed);
        click(&mut g, El::Chip(Verb::Prove));
        assert_eq!(g.expedition.floor12.foe.state, FoeState::Exposed);
        click(&mut g, El::Seal);
        click(&mut g, El::SealConfirm);
        assert_eq!(g.expedition.floor12.foe.state, FoeState::Fallen);
        assert!(g.expedition.floor12_complete());
        assert!(
            g.expedition
                .codex
                .iter()
                .any(|s| s == crate::content::CELLSTONE_TEXT)
        );
        assert!(
            g.expedition
                .pack
                .iter()
                .any(|s| s == "The Anchorite's Cell")
        );
        let saved = g.expedition.save_json().unwrap();
        assert_eq!(Expedition::load_json(&saved).unwrap(), g.expedition);
    }
    // adversarial: the foe's filings refuse out of order —
    // log before exhibits, parts before the log, prove
    // before the gate.
    #[test]
    fn foe_filings_refuse_out_of_order() {
        let mut g = ready();
        earn_all(&mut g);
        click(&mut g, El::DoorFoe12);
        click(&mut g, El::F12Foe(CellAction::Exhibit(1)));
        assert!(!g.expedition.floor12.foe.exhibits[1]);
        assert!(g.status.contains("First exhibit"), "sequence: {}", g.status);
        click(&mut g, El::F12Foe(CellAction::LogLine(0)));
        assert!(!g.expedition.floor12.foe.log[0]);
        click(&mut g, El::F12Foe(CellAction::Exhibit(0)));
        click(&mut g, El::F12Foe(CellAction::Exhibit(1)));
        click(&mut g, El::F12Foe(CellAction::Exhibit(2)));
        click(&mut g, El::F12Foe(CellAction::Part(0)));
        assert!(!g.expedition.floor12.foe.parts[0]);
        click(&mut g, El::F12Foe(CellAction::LogLine(2)));
        assert!(!g.expedition.floor12.foe.log[2]);
        assert!(g.status.contains("in order"), "log order: {}", g.status);
        click(&mut g, El::Chip(Verb::Prove));
        assert_eq!(g.expedition.floor12.foe.state, FoeState::Standing);
    }
}

#[cfg(test)]
mod menu_tests {
    //! Scene R3-S6 (D-1672) made the Lending Vaults' panel the
    //! Guide overlay; the shell UI rung (2026-11-18) generalised
    //! it into the pop-up menu: the cream header band and
    //! bottom bar came down, and everything they carried — the
    //! tabs, the verb chips, and on the hub the guide — moved
    //! into one menu the player triggers from a dark chip or
    //! the G key. The menu owns input while it stands and is
    //! closed by Close or Esc.

    use super::*;

    fn hub() -> Game {
        let mut game = Game::new();
        game.activate(El::Begin);
        assert_eq!(game.screen, Screen::Hub);
        game.overlay = Overlay::None;
        game
    }

    fn click(game: &mut Game, el: El) {
        // Shell UI rung: the tabs and verb chips live in the
        // pop-up menu now — a pointer player opens it first.
        if matches!(
            el,
            El::TabFloor | El::TabMap | El::TabLog | El::TabCodex | El::PauseBtn | El::Chip(_)
        ) && game.overlay == Overlay::None
        {
            click(game, El::TabMenu);
        }
        let rect = layout(game)
            .iter()
            .find(|(found, _)| *found == el)
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| panic!("{el:?} not laid out on {:?}", game.screen));
        game.pointer_down(rect.cx(), rect.cy());
        game.pointer_up(rect.cx(), rect.cy());
    }

    fn els(game: &Game) -> Vec<El> {
        layout(game).into_iter().map(|(el, _)| el).collect()
    }

    /// Validation: the room lays out no header tabs and no
    /// verb chips any more — only the menu trigger stands
    /// where the cream bars stood.
    #[test]
    fn room_carries_no_bars_only_the_trigger() {
        let game = hub();
        let laid = els(&game);
        assert!(laid.contains(&El::TabMenu), "the trigger stands");
        for gone in [
            El::TabFloor,
            El::TabMap,
            El::TabLog,
            El::TabCodex,
            El::PauseBtn,
            El::Chip(Verb::Read),
            El::Chip(Verb::Map),
        ] {
            assert!(!laid.contains(&gone), "{gone:?} left the room");
        }
    }

    /// Validation: the trigger opens the menu; the menu
    /// carries every item the census found on the hub — the
    /// five ways on, the hub's verb, Close — and nothing else;
    /// Close returns to the room.
    #[test]
    fn menu_trigger_opens_and_close_returns() {
        let mut game = hub();
        click(&mut game, El::TabMenu);
        assert_eq!(game.overlay, Overlay::Menu);
        assert_eq!(
            els(&game),
            vec![
                El::TabFloor,
                El::TabMap,
                El::TabLog,
                El::TabCodex,
                El::PauseBtn,
                El::Chip(Verb::Read),
                El::OverlayClose,
            ]
        );
        click(&mut game, El::OverlayClose);
        assert_eq!(game.overlay, Overlay::None);
        assert_eq!(game.screen, Screen::Hub);
    }

    /// Validation: G opens the menu and Esc closes it — Esc
    /// does not fall through to the pause overlay.
    #[test]
    fn menu_key_opens_and_escape_closes() {
        let mut game = hub();
        game.key(Key::Menu);
        assert_eq!(game.overlay, Overlay::Menu);
        game.key(Key::Cancel);
        assert_eq!(
            game.overlay,
            Overlay::None,
            "Esc closes the menu, not pause"
        );
    }

    /// Adversarial: while the menu stands, a click at a
    /// chamber door's place does not enter the chamber.
    #[test]
    fn menu_blocks_the_doors_beneath() {
        let mut game = hub();
        let door = geom::door_chamber(0);
        game.key(Key::Menu);
        assert!(!els(&game).contains(&El::DoorChamber(0)));
        game.pointer_down(door.cx(), door.cy());
        game.pointer_up(door.cx(), door.cy());
        assert_eq!(game.screen, Screen::Hub, "the door stayed shut");
        assert_eq!(game.overlay, Overlay::Menu);
    }

    /// Validation: the menu is the shell's, not the hub's —
    /// in the battle the trigger and the key both work, and
    /// the menu carries the battle's verbs: none as chips
    /// (the battle's only verb is the map, which the menu
    /// carries as its Map row — the proof verbs are barred
    /// while the room is held).
    #[test]
    fn menu_is_the_shells_not_the_hubs() {
        let mut game = hub();
        click(&mut game, El::DoorChamber(0));
        assert_eq!(game.screen, Screen::Battle);
        assert!(els(&game).contains(&El::TabMenu));
        game.key(Key::Menu);
        assert_eq!(game.overlay, Overlay::Menu);
        assert_eq!(
            els(&game),
            vec![
                El::TabFloor,
                El::TabMap,
                El::TabLog,
                El::TabCodex,
                El::PauseBtn,
                El::OverlayClose,
            ]
        );
    }

    /// Validation: a verb chosen in the menu fires as the
    /// menu closes — Read opens the reading the chip opened
    /// from the bottom bar before.
    #[test]
    fn menu_verb_fires_on_the_way_out() {
        let mut game = hub();
        game.key(Key::Menu);
        click(&mut game, El::Chip(Verb::Read));
        assert!(
            matches!(game.overlay, Overlay::Reading(_)),
            "Read fired: {:?}",
            game.overlay
        );
    }

    /// Validation: the menu's rows keep the tabs' meanings —
    /// Floor returns to the hub from a chamber.
    #[test]
    fn menu_floor_row_returns_to_the_hub() {
        let mut game = hub();
        click(&mut game, El::DoorChamber(0));
        game.key(Key::Menu);
        click(&mut game, El::TabFloor);
        assert_eq!(game.screen, Screen::Hub);
        assert_eq!(game.overlay, Overlay::None);
    }

    /// Adversarial: the menu changes no game state — opening
    /// and closing it leaves the save bytes as they were.
    #[test]
    fn menu_is_pure_presentation() {
        let mut game = hub();
        let before = game.expedition.save_json().expect("save");
        game.key(Key::Menu);
        game.key(Key::Cancel);
        click(&mut game, El::TabMenu);
        click(&mut game, El::OverlayClose);
        assert_eq!(game.expedition.save_json().expect("save"), before);
    }

    /// A game standing in Floor 1 Chamber 1.
    fn chamber_one() -> Game {
        let mut game = Game::new();
        game.activate(El::Begin);
        game.activate(El::DoorChamber(0));
        // The held room's door opens the battle scene
        // (chamber battle programme v2.1, PROGRAMME.md §13).
        assert_eq!(game.screen, Screen::Battle);
        game
    }

    /// A synthetic Full-tier snippet verdict for the battle
    /// flow tests: the report's discrete fields are all the
    /// turn reads.
    fn full_snippet_report() -> GateReport {
        GateReport {
            tests_passed: true,
            tests_run: 7,
            tests_failed: 0,
            clippy_passed: true,
            timed_out: false,
            fmt_checked: true,
            fmt_passed: true,
            summary: "The gate stands open.".to_string(),
            detail: String::new(),
        }
    }

    /// File the pending snippet action and deliver a
    /// Full-tier verdict, as the shell's thread would.
    fn file_and_pass(game: &mut Game) {
        game.activate(El::FileSnippet);
        assert!(
            matches!(game.io, Some(IoRequest::RunSnippet { .. })),
            "filing a snippet issues its gate run"
        );
        game.io = None;
        game.on_snippet_result(full_snippet_report(), None);
    }

    /// Validation (chamber battle programme v2.1): while
    /// the encounter stands, the door opens the battle
    /// scene and its layout is the fight's — figures and
    /// action decks at scene geometry, no station and no
    /// seal, and nothing over the core probe's click point
    /// (400, 300) — and once the room clears, the chamber's
    /// layout is the stations again. Chamber 2's layout
    /// still stands on the panel, unconverted.
    #[test]
    fn battle_layout_stands_in_the_scene() {
        let game = chamber_one();
        assert_eq!(game.screen, Screen::Battle);
        let els = layout(&game);
        for (el, rect) in &els {
            assert!(
                rect.x + rect.w <= DESIGN_W && rect.y + rect.h <= DESIGN_H,
                "{el:?} at {rect:?} reaches past the scene's edge"
            );
            assert!(
                !rect.contains(400.0, 300.0),
                "{el:?} at {rect:?} covers the core probe's click point"
            );
        }
        assert!(els.contains(&(El::BattleWithdraw, geom::battle_withdraw())));
        assert!(els.contains(&(El::BattleTarget(0), geom::battle_monster(0))));
        assert!(els.contains(&(El::BattleTarget(1), geom::battle_monster(1))));
        assert!(els.contains(&(El::BattleAction(0, 0), geom::battle_action(0, 0))));
        assert!(els.contains(&(El::BattleAction(1, 3), geom::battle_action(1, 3))));
        assert!(
            !els.iter()
                .any(|(el, _)| matches!(el, El::HolderToggle(..) | El::Seal)),
            "the stations are barred while the room is held"
        );
        // The room cleared: back in the chamber, the
        // stations stand again.
        let mut game = chamber_one();
        game.expedition
            .battles
            .battle_mut(1, 0)
            .expect("encounter")
            .won = true;
        game.screen = Screen::Chamber(0);
        let els = layout(&game);
        assert!(els.contains(&(El::Seal, geom::case_seal())));
        assert!(els.contains(&(El::ResetChamber, geom::case_reset())));
        assert!(els.contains(&(El::HolderToggle(0, 0), geom::case_holder_btn(0, 0))));
        assert!(
            !els.iter().any(|(el, _)| matches!(el, El::BattleAction(..))),
            "the battle rows stand down once the room clears"
        );
        // Chamber 2, unconverted: the panel geometry stands.
        let mut game = Game::new();
        game.activate(El::Begin);
        game.expedition.chambers[0].state = ChamberState::Repaired;
        game.activate(El::DoorChamber(1));
        let els = layout(&game);
        assert!(els.contains(&(El::PickToggle(0), geom::pick_btn(0))));
        assert!(els.contains(&(El::ResetChamber, rects::RESET_BTN)));
    }

    /// Adversarial (chamber battle programme v2): while the
    /// room is held, the stations refuse — a toggle changes
    /// nothing, the Prove verb is refused, and idle time
    /// moves nothing at all (the fight is turn-based: a
    /// still chamber is a still chamber).
    #[test]
    fn battle_stations_barred_while_held() {
        let mut game = chamber_one();
        let before = game.expedition.chambers[0].work.assignments.clone();
        game.activate(El::HolderToggle(0, 1));
        assert_eq!(game.expedition.chambers[0].work.assignments, before);
        assert_eq!(game.status_kind, StatusKind::Refusal);
        game.activate(El::Chip(Verb::Prove));
        assert_eq!(game.expedition.chambers[0].state, ChamberState::Unworked);
        assert_eq!(game.status_kind, StatusKind::Refusal);
        game.update(2.0);
        let encounter = game.expedition.battle_state(1, 0).expect("encounter");
        assert_eq!(encounter.monsters, [60, 40, 0]);
        assert_eq!(encounter.round, 0);
    }

    /// Validation (chamber battle programme v2): the whole
    /// arc — fight the room clear through filed snippets,
    /// then perform the proof at the stations and seal the
    /// repair, all through the Game API.
    #[test]
    fn battle_arc_fight_then_proof() {
        let mut game = chamber_one();
        // Round 1: the delver's strike, aimed at the Echo,
        // files and lands Full with the clean bonus (55) —
        // the Echo falls. The keeper's Audit, its target
        // already fallen, retargets to the Holder (30).
        game.activate(El::BattleTarget(1));
        game.activate(El::BattleAction(0, 0));
        assert_eq!(game.fight_edit(), Some((0, 0)));
        file_and_pass(&mut game);
        assert_eq!(game.fight_edit(), None, "the filing resolves the turn");
        game.activate(El::BattleAction(1, 0));
        file_and_pass(&mut game);
        let encounter = game.expedition.battle_state(1, 0).expect("encounter");
        assert_eq!(encounter.monsters, [30, 0, 0]);
        // Round 2: the delver strikes again — the room clears.
        game.activate(El::BattleAction(0, 0));
        file_and_pass(&mut game);
        assert!(!game.expedition.battle_standing(1, 0), "the room is clear");
        assert_eq!(
            game.screen,
            Screen::Chamber(0),
            "victory returns to the room (PROGRAMME.md §13)"
        );
        // The proof, performed at the stations as ever.
        for item in 0..content::PACK_ITEMS.len() {
            for _ in 0..4 {
                if game.expedition.c1_item_satisfied(item) {
                    break;
                }
                let mask = game.expedition.chambers[0].work.assignments[item];
                let porter = if mask == 0 {
                    0
                } else {
                    (0..3)
                        .rev()
                        .find(|p| mask & (1 << p) != 0)
                        .expect("a set porter")
                };
                game.activate(El::HolderToggle(item as u8, porter as u8));
            }
            assert!(
                game.expedition.c1_item_satisfied(item),
                "item {item} solved"
            );
        }
        game.activate(El::PanelTab(1));
        game.activate(El::TollChoice(1));
        game.activate(El::Chip(Verb::Prove));
        assert_eq!(game.expedition.chambers[0].state, ChamberState::Diagnosed);
        game.activate(El::Seal);
        let els = layout(&game);
        assert!(els.contains(&(El::SealConfirm, geom::case_seal_confirm())));
        game.activate(El::SealConfirm);
        assert_eq!(game.expedition.chambers[0].state, ChamberState::Repaired);
    }

    /// Validation (chamber battle programme v2): the
    /// write-in opens on its scaffold, files under the
    /// write-in's own id, and pays its read value — a
    /// fourfold filing fells the Holder in one turn.
    #[test]
    fn battle_write_in_flow() {
        let mut game = chamber_one();
        game.activate(El::BattleAction(0, 2));
        assert_eq!(game.fight_edit(), Some((0, 2)));
        assert_eq!(game.editor_text(), content::WRITE_IN_SCAFFOLD);
        game.activate(El::FileSnippet);
        match &game.io {
            Some(IoRequest::RunSnippet { spec, .. }) => {
                assert_eq!(*spec, crate::gate::SNIPPET_ID_WRITE_IN)
            }
            other => panic!("the write-in files its own gate run, got {other:?}"),
        }
        game.io = None;
        game.on_snippet_result(full_snippet_report(), Some(400));
        let encounter = game.expedition.battle_state(1, 0).expect("encounter");
        assert_eq!(
            encounter.monsters,
            [0, 40, 0],
            "200 damage fells the Holder"
        );
        assert_eq!(encounter.write_ins, [true, false]);
        // The delver's write-in is spent for this fight.
        game.activate(El::BattleAction(0, 2));
        assert_eq!(game.fight_edit(), None);
        assert_eq!(game.status_kind, StatusKind::Refusal);
    }
}
