//! The scene composer (D-1538, scene presentation R1): the
//! Floor 1 hub drawn as an explorable room — a top-down oblique
//! scene composed from core data — instead of the panel
//! composition it replaces.
//!
//! The composer (`compose`) is pure: it reads the hub's elements
//! from `game::layout`, their states from the expedition, and the
//! floor's names from `content`, and produces a [`SceneSpec`] the
//! drawing half renders without further game queries. The
//! dressing table is shell-side presentation data keyed by
//! floor, per the design: the core neither knows nor checks it.
//!
//! R1 scope (the design's rung 1, with the DP rulings): the
//! Floor 1 hub scene and the dialogue overlay for its two
//! readings (the camp-stone inscription and the stairs clauses).
//!
//! R2 scope (animation first, the reshaped rung): the scene
//! shell gains its animation layer — the builders below attach
//! the `anim` markers (motes, glow, sway, door leaves, the
//! Hoard's breath) and the shell's animation system brings
//! them to life from the folded tick — and the composer
//! extends to Floor 1's chambers and the FOE room: the
//! mechanism on its ground, the inscription stone, the keeper
//! at her post. The battle view is R3; other floors keep the
//! panel shell.
//!
//! R3-S scope (the STAGE idiom, D-1548): R2's rooms were
//! convicted at the Owner's eye — right data, dead idiom. The
//! builders below recompose the same rooms as performed
//! scenes: figures at stage scale driven by the `stage`
//! evaluator (authored part sets, jobs, a performed gait), a
//! living camera inside a clipped world node, doorways on the
//! back wall, the vista as the room's far wall instead of a
//! framed picture. The composer, the margin and the dialogue
//! stand unchanged; the R2 room builders are superseded.
//!
//! R3-S4 scope (the setting, D-1639): the Owner's verdict walk
//! ruled the idiom must carry the game's actual setting at
//! every point — the figures were performed in a place that
//! wasn't there. The builders below now dress every stage
//! room as the floor's real setting: the vista held in the
//! room's stone frame, doorways as stone-surrounded vault
//! doors, a board floor with seams and joints over a stone
//! sill, contact shadows at every ground point, and the
//! mechanism standing in a stone alcove on a plinth, the
//! same architecture in the chamber and the FOE's audit
//! chamber. Existing estate art and composition only — the
//! canon vista, the room's stone, the palette; no generated
//! art, no new drawn frames.
//!
//! R3-S5 scope (this rung, Owner verdict D-1655): the R3-S4
//! setting is sent back — S0 FAIL at the Owner's eye, "the
//! setting isn't there." The composition was spatially
//! incoherent: the town vista filled the wall band as a
//! backdrop while the vault's doors stood in the same plane,
//! so an exterior and an interior occupied one surface and
//! the room never resolved into a room. The cure is
//! compositional, in `build_stage_base`: the vista leaves
//! the three interiors entirely (no aperture in these rooms
//! can carry it honestly — the hub wall is a door wall, the
//! chamber and foe walls are alcove walls, and the painting
//! depicts the vault building's own exterior, so even a
//! framed window of it would show the room's own building
//! standing outside itself); the wall becomes the vault's
//! own stone — a coursed ashlar field a shade step below
//! the door surrounds and alcove piers, so the doors read
//! as openings set INTO a wall and the architecture stands
//! proud of it. The vista keeps its one honest use, the
//! title screen's framed plate (shell). One volume language
//! across hub, chamber, and foe room (S13 stands); no image
//! generator is used.
//!
//! One derivation worth naming: `Game::cell_blocked` is private,
//! so the floor plan is derived the way the TUI derives its
//! room — an element stands where its layout rect puts it — and
//! the north row is drawn as the room's wall architecture, the
//! band the chamber doors stand in (design §0). No core data is
//! widened and no level is hand-authored: move a door in the
//! core and the scene moves it too.

use bevy::prelude::*;

use crate::anim::{DoorKey, DoorLeafNode, GlowPulse, MOTE_COUNT, MOTE_FAR_COUNT, MoteNode};
use crate::content;
use crate::game::{self, El, Game, ReadingKind, Rect};
use crate::shell::{
    ArtAssets, Fonts, Pal, build_bottom, build_header, build_panel_header, spawn_box, spawn_button,
    spawn_plate, spawn_sheet_image, spawn_text, spawn_text_centered, spawn_text_right,
};
use crate::stage::{
    self, FigureKind, FigureRoot, FigureSlot, PartNode, PartRole, SheetFigure, SheetNode,
    SheetRole, WorldNode,
};
use crate::state::{ChamberState, FoeState};

// ---------------------------------------------------------------------------
// The dressing table: shell-side presentation data, keyed by floor.
// ---------------------------------------------------------------------------

/// How a floor's room is dressed: stratum, kit, motif, and the
/// lines the scene inscribes. Presentation only — the core's
/// tables carry the fiction's facts; this carries its clothes.
#[derive(Clone, Copy, Debug)]
pub struct Dressing {
    /// The stratum the floor belongs to ("Stratum I").
    pub stratum: &'static str,
    /// The environment kit the room is dressed from.
    pub kit: &'static str,
    /// The floor's signature motif.
    pub motif: &'static str,
    /// The caption inscribed along the room's south edge.
    pub caption: &'static str,
    /// The margin header's title.
    pub floor_title: &'static str,
    /// The margin header's keeper line.
    pub keeper_line: &'static str,
    /// The keeper's name, spoken under the camp stone and over
    /// the dialogue bust.
    pub keeper_name: &'static str,
}

const DRESSINGS: &[(u8, Dressing)] = &[(
    1,
    Dressing {
        stratum: "Stratum I",
        kit: "the vaults kit",
        motif: "the lending vaults",
        caption: "The Vaults — five chambers, the Hoard, and the stairs",
        floor_title: "The Lending Vaults",
        keeper_line: "Keeper: the Oathwarden · Domain 1 — Ownership",
        keeper_name: "THE OATHWARDEN",
    },
)];

/// The dressing for a floor. R1 dresses Floor 1; an undressed
/// floor falls back to the first entry, and never reaches the
/// composer in R1 (only the Floor 1 hub is scene-drawn).
pub(crate) fn dressing(floor: u8) -> Dressing {
    DRESSINGS
        .iter()
        .find(|(f, _)| *f == floor)
        .map(|(_, d)| *d)
        .unwrap_or(DRESSINGS[0].1)
}

// ---------------------------------------------------------------------------
// The composed scene.
// ---------------------------------------------------------------------------

/// A door tag's tone, resolved to palette colours at draw time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tone {
    Good,
    Accent,
    Bad,
    Wax,
    Dim,
}

impl Tone {
    fn color(self, pal: &Pal) -> Color {
        match self {
            Tone::Good => pal.good,
            Tone::Accent => pal.accent,
            Tone::Bad => pal.bad,
            Tone::Wax => pal.wax,
            Tone::Dim => pal.ink_dim,
        }
    }
}

/// One element standing in the room: its layout rect and the
/// text the scene inscribes on it and under it.
#[derive(Clone, Debug)]
pub struct DoorSpec {
    /// The core element this door serves (its click target).
    pub el: El,
    /// The door's leaf key, for the animation layer.
    pub key: DoorKey,
    /// The element's rect, from `game::layout`.
    pub rect: Rect,
    /// The door's title line.
    pub title: String,
    /// The door's name line (may be empty).
    pub sub: String,
    /// The state tag, when the door has one to show.
    pub tag: Option<(String, Tone)>,
    /// The FOE's door carries the wax edge.
    pub wax_edge: bool,
}

/// A chart-dock square's proof fill.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChartMark {
    /// No proof seen.
    Blank,
    /// Proof filed, not yet repaired / the FOE exposed.
    Marked,
    /// Repaired / the FOE fallen.
    Filled,
}

/// The chart dock's data: one square per chamber plus the FOE,
/// filled by proof state exactly as the full chart derives the
/// floor's status.
#[derive(Clone, Debug)]
pub struct ChartSpec {
    pub squares: Vec<(String, ChartMark)>,
    pub status: String,
    pub complete: Option<String>,
}

/// Everything the drawing half needs for the Floor 1 hub scene.
#[derive(Clone, Debug)]
pub struct SceneSpec {
    pub dressing: Dressing,
    pub doors: Vec<DoorSpec>,
    /// The camp stone's rect, from `game::layout`.
    pub camp: Rect,
    pub chart: ChartSpec,
}

/// A floor door's spec (Floors 2 and 4 stand on Floor 1's hub).
fn floor_door(el: El, rect: Rect, number: u8, name: &str, reachable: bool) -> DoorSpec {
    DoorSpec {
        el,
        key: DoorKey::Floor(number),
        rect,
        title: format!("FLOOR {number}"),
        sub: name.to_string(),
        tag: Some(if reachable {
            ("OPEN".to_string(), Tone::Good)
        } else {
            ("BARRED".to_string(), Tone::Bad)
        }),
        wax_edge: false,
    }
}

/// Compose the Floor 1 hub scene from core data.
pub(crate) fn compose(game: &Game) -> SceneSpec {
    let exp = &game.expedition;
    let mut doors = Vec::new();
    let mut camp = game::geom::camp_stone();
    for (el, rect) in game::layout(game) {
        match el {
            El::CampStone => camp = rect,
            El::DoorChamber(index) => {
                let i = usize::from(index);
                let state = exp.chambers[i].state;
                let locked = i > 0 && exp.chambers[i - 1].state != ChamberState::Repaired;
                let tag = match state {
                    ChamberState::Repaired => Some(("REPAIRED".to_string(), Tone::Good)),
                    ChamberState::Diagnosed => Some(("PROOF FILED".to_string(), Tone::Accent)),
                    ChamberState::Unworked if locked => Some(("BARRED".to_string(), Tone::Dim)),
                    ChamberState::Unworked => None,
                };
                doors.push(DoorSpec {
                    el,
                    key: DoorKey::Chamber(index),
                    rect,
                    title: format!("CHAMBER {}", i + 1),
                    sub: content::CHAMBERS[i].name.to_string(),
                    tag,
                    wax_edge: false,
                });
            }
            El::DoorFoe => {
                let tag = match exp.foe.state {
                    FoeState::Standing => ("FOE · standing", Tone::Wax),
                    FoeState::Exposed => ("FOE · EXPOSED", Tone::Accent),
                    FoeState::Fallen => ("FOE · FALLEN", Tone::Good),
                };
                doors.push(DoorSpec {
                    el,
                    key: DoorKey::Foe,
                    rect,
                    title: "THE BORROWED HOARD".to_string(),
                    sub: String::new(),
                    tag: Some((tag.0.to_string(), tag.1)),
                    wax_edge: true,
                });
            }
            El::DoorStairs => {
                // The panel drew SHUT unconditionally; the scene
                // reads the gate's own clauses — all lit is open.
                let open = exp.stairs_clauses().iter().all(|(lit, _)| *lit);
                doors.push(DoorSpec {
                    el,
                    key: DoorKey::Stairs,
                    rect,
                    title: "STAIRS".to_string(),
                    sub: "to Stratum II".to_string(),
                    tag: Some(if open {
                        ("OPEN".to_string(), Tone::Good)
                    } else {
                        ("SHUT".to_string(), Tone::Bad)
                    }),
                    wax_edge: false,
                });
            }
            El::DoorFloor2 => doors.push(floor_door(
                el,
                rect,
                2,
                content::FLOOR2_NAME,
                exp.floor2_reachable(),
            )),
            El::DoorFloor4 => doors.push(floor_door(
                el,
                rect,
                4,
                content::FLOOR4_NAME,
                exp.floor4_reachable(),
            )),
            _ => {}
        }
    }
    let mut squares: Vec<(String, ChartMark)> = exp
        .chambers
        .iter()
        .enumerate()
        .map(|(i, c)| {
            (
                format!("{}", i + 1),
                match c.state {
                    ChamberState::Repaired => ChartMark::Filled,
                    ChamberState::Diagnosed => ChartMark::Marked,
                    ChamberState::Unworked => ChartMark::Blank,
                },
            )
        })
        .collect();
    squares.push((
        "F".to_string(),
        match exp.foe.state {
            FoeState::Fallen => ChartMark::Filled,
            FoeState::Exposed => ChartMark::Marked,
            FoeState::Standing => ChartMark::Blank,
        },
    ));
    let repaired = exp.chambers_repaired();
    let status = match exp.foe.state {
        FoeState::Fallen => format!(
            "FOE FALLEN — {}",
            exp.foe.fallen_date.clone().unwrap_or_default()
        ),
        _ if repaired > 0
            || exp
                .chambers
                .iter()
                .any(|c| c.state == ChamberState::Diagnosed) =>
        {
            format!("CHARTING ({repaired}/5)")
        }
        _ => "UNCHARTED".to_string(),
    };
    let complete = exp.floor_complete().then(|| {
        "FLOOR 1 CHARTED — every chamber repaired, the Hoard fallen, the chart drawn.".to_string()
    });
    SceneSpec {
        dressing: dressing(1),
        doors,
        camp,
        chart: ChartSpec {
            squares,
            status,
            complete,
        },
    }
}

/// Whether a door stands open, by the same clauses `compose`
/// inscribes on its tag: a chamber door is open unless the
/// chain bars it, the stairs are open when every clause is
/// lit, a floor door follows its reachability, and the FOE's
/// door never bars. The animation layer reads this per frame
/// so a leaf starts its run the moment the state turns.
pub(crate) fn door_open(game: &Game, key: DoorKey) -> bool {
    let exp = &game.expedition;
    match key {
        DoorKey::Chamber(index) => {
            let i = usize::from(index);
            !(i > 0 && exp.chambers[i - 1].state != ChamberState::Repaired)
        }
        DoorKey::Foe => true,
        DoorKey::Stairs => exp.stairs_clauses().iter().all(|(lit, _)| *lit),
        DoorKey::Floor(2) => exp.floor2_reachable(),
        DoorKey::Floor(4) => exp.floor4_reachable(),
        DoorKey::Floor(_) => true,
    }
}

// ---------------------------------------------------------------------------
// Drawing.
// ---------------------------------------------------------------------------

/// The room's dust: mote nodes the animation system drifts
/// through the light. Spawned at rest; the field function
/// places them on the first animated frame.
fn spawn_motes(commands: &mut Commands, stage: Entity) {
    for i in 0..MOTE_COUNT {
        // The near layer (R3-S2) wears a larger grain; the
        // field function gives it the slower, brighter drift.
        let size = if i >= MOTE_FAR_COUNT { 6.0 } else { 4.0 };
        let mote = spawn_box(
            commands,
            stage,
            Rect::new(32.0, 92.0, size, size),
            Some(Color::srgba_u8(255, 240, 200, 80)),
            None,
            2.0,
        );
        commands.entity(mote).insert(MoteNode(i));
    }
}

/// The Floor 1 hub as a scene: header, the room, the margin
/// (floor progress and the chart dock), the bottom bar.
pub(crate) fn build_scene_hub(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    art: &ArtAssets,
    stage: Entity,
) {
    let spec = compose(game);
    build_header(commands, game, pal, fonts, stage);
    build_stage_hub_room(commands, game, pal, fonts, art, &spec, stage);
    build_margin(commands, game, pal, fonts, &spec, stage);
    build_bottom(commands, game, pal, fonts, stage);
}

/// The margin: the floor's header, its chamber and FOE lines,
/// the stairs gate's clauses, and the chart dock — the full
/// chart's companion view, one square per chamber plus the
/// FOE, filled by proof state.
fn build_margin(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    spec: &SceneSpec,
    stage: Entity,
) {
    build_panel_header(
        commands,
        pal,
        fonts,
        stage,
        spec.dressing.floor_title,
        spec.dressing.keeper_line,
    );
    let exp = &game.expedition;
    let mut y = 150.0;
    for (index, meta) in content::CHAMBERS.iter().enumerate() {
        let chamber = &exp.chambers[index];
        let (mark, color) = match chamber.state {
            ChamberState::Repaired => ("■", pal.good),
            ChamberState::Diagnosed => ("●", pal.accent),
            ChamberState::Unworked => ("○", pal.ink_dim),
        };
        spawn_text(
            commands,
            stage,
            808.0,
            y,
            None,
            mark,
            14.0,
            true,
            color,
            Justify::Left,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            834.0,
            y,
            None,
            &format!("Chamber {} — {}", index + 1, meta.name),
            13.5,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        if chamber.facet {
            spawn_text_right(
                commands, stage, 1240.0, y, 120.0, "facet", 12.0, true, pal.accent, fonts,
            );
        }
        y += 30.0;
    }
    let (foe_mark, foe_color) = match exp.foe.state {
        FoeState::Fallen => ("■", pal.good),
        FoeState::Exposed => ("●", pal.accent),
        FoeState::Standing => ("○", pal.ink_dim),
    };
    spawn_text(
        commands,
        stage,
        808.0,
        y,
        None,
        foe_mark,
        14.0,
        true,
        foe_color,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        834.0,
        y,
        None,
        "The Borrowed Hoard — FOE",
        13.5,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    y += 44.0;
    spawn_text(
        commands,
        stage,
        808.0,
        y,
        None,
        "THE STAIRS GATE",
        12.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    y += 24.0;
    for (lit, text) in exp.stairs_clauses() {
        spawn_text(
            commands,
            stage,
            808.0,
            y,
            Some(432.0),
            &format!("{} {}", if lit { "[lit]" } else { "[unlit]" }, text),
            11.5,
            false,
            if lit { pal.good } else { pal.ink_dim },
            Justify::Left,
            fonts,
        );
        y += 34.0;
    }
    // The chart dock.
    y += 26.0;
    spawn_text(
        commands,
        stage,
        808.0,
        y,
        None,
        "THE FERRONIA CHART — FLOOR 1",
        11.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    y += 22.0;
    for (i, (label, mark)) in spec.chart.squares.iter().enumerate() {
        let x = 808.0 + i as f32 * 48.0;
        spawn_box(
            commands,
            stage,
            Rect::new(x, y, 40.0, 40.0),
            Some(pal.panel),
            Some((1.5, pal.edge)),
            0.0,
        );
        match mark {
            ChartMark::Filled => {
                spawn_box(
                    commands,
                    stage,
                    Rect::new(x + 5.0, y + 5.0, 30.0, 30.0),
                    Some(pal.good),
                    None,
                    0.0,
                );
            }
            ChartMark::Marked => {
                spawn_box(
                    commands,
                    stage,
                    Rect::new(x + 10.0, y + 10.0, 20.0, 20.0),
                    Some(pal.accent),
                    None,
                    0.0,
                );
            }
            ChartMark::Blank => {}
        }
        spawn_text_centered(
            commands,
            stage,
            x + 20.0,
            y + 44.0,
            40.0,
            label,
            10.0,
            true,
            pal.ink_dim,
            fonts,
        );
    }
    y += 62.0;
    spawn_text(
        commands,
        stage,
        808.0,
        y,
        Some(432.0),
        &spec.chart.status,
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
    if let Some(complete) = &spec.chart.complete {
        spawn_text(
            commands,
            stage,
            808.0,
            y + 22.0,
            Some(432.0),
            complete,
            12.5,
            true,
            pal.good,
            Justify::Left,
            fonts,
        );
    }
}

// ---------------------------------------------------------------------------
// Floor 1's chambers and the FOE room (R2): the same composer
// discipline — mechanism on its ground, the inscription
// stone, the keeper at her post — over the panel rooms they
// replace. The chambers' and the encounter's working panels
// (the shell's build_c1..c5, the proof slot, the seal) are
// untouched; only the room changes.
// ---------------------------------------------------------------------------

/// The mechanism's inscribed name in each chamber workroom
/// (the panel's desk-block subjects).
const SUBJECTS: [&str; 5] = [
    "ISSUE DESK",
    "THE CHART",
    "THE CHARTER",
    "STEWARD'S DESK",
    "THE YARD GATE",
];

/// Everything the drawing half needs for one chamber room.
#[derive(Clone, Debug)]
pub struct ChamberSpec {
    pub index: usize,
    /// The mechanism's inscribed subject.
    pub subject: &'static str,
    /// The inscription stone's title, from the chamber's meta.
    pub inscription_title: &'static str,
    pub state: ChamberState,
    /// The mechanism's ground, from `game::geom`.
    pub ground: Rect,
    /// The inscription stone, from `game::geom`.
    pub stone: Rect,
    pub caption: String,
}

/// Compose one Floor 1 chamber room from core data.
pub(crate) fn compose_chamber(game: &Game, index: usize) -> ChamberSpec {
    let meta = &content::CHAMBERS[index];
    ChamberSpec {
        index,
        subject: SUBJECTS[index],
        inscription_title: meta.inscription_title,
        state: game.expedition.chambers[index].state,
        ground: game::geom::desk(),
        stone: game::geom::stone(),
        caption: format!("Chamber {} — {} · {}", index + 1, meta.name, meta.room),
    }
}

/// Everything the drawing half needs for the FOE room.
#[derive(Clone, Debug)]
pub struct FoeRoomSpec {
    pub state: FoeState,
    /// The Hoard's ground, from `game::geom`.
    pub ground: Rect,
    /// The inscription stone, from `game::geom`.
    pub stone: Rect,
}

/// Compose the FOE room from core data.
pub(crate) fn compose_foe_room(game: &Game) -> FoeRoomSpec {
    FoeRoomSpec {
        state: game.expedition.foe.state,
        ground: game::geom::desk(),
        stone: game::geom::stone(),
    }
}

/// A chamber's state plate tone (the seal's own language:
/// dim sleeping, accent awake, good repaired).
fn state_tone(state: ChamberState) -> Tone {
    match state {
        ChamberState::Unworked => Tone::Dim,
        ChamberState::Diagnosed => Tone::Accent,
        ChamberState::Repaired => Tone::Good,
    }
}

// ---------------------------------------------------------------------------
// The dialogue overlay: a reading spoken in the room.
// ---------------------------------------------------------------------------

/// Whether a reading kind is one of the hub's two spoken
/// readings, drawn as dialogue over the scene: the camp stone's
/// inscription (the keeper speaks) and the stairs gate's
/// clauses (the gate's own inscription, no speaker).
pub(crate) fn is_dialogue(kind: ReadingKind) -> bool {
    matches!(kind, ReadingKind::FloorIntro | ReadingKind::Stairs)
}

/// A reading as dialogue over the hub scene: the room dims
/// behind the plate, the keeper's bust (canon N1a, D-840)
/// attends the inscription, and the plate's working geometry —
/// the text-scale and close buttons — is exactly the reading
/// overlay's, so the core's hit-testing never moves.
pub(crate) fn build_dialogue(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    art: &ArtAssets,
    stage: Entity,
    kind: ReadingKind,
) {
    use game::rects;
    spawn_box(
        commands,
        stage,
        Rect::new(0.0, 0.0, game::DESIGN_W, game::DESIGN_H),
        Some(pal.dim),
        None,
        0.0,
    );
    spawn_box(
        commands,
        stage,
        rects::READING,
        Some(pal.panel),
        Some((3.0, pal.edge)),
        0.0,
    );
    spawn_button(
        commands,
        stage,
        rects::READING_SCALE,
        &format!("Text: {}", game.expedition.settings.text_scale.label()),
        pal,
        false,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        rects::OVERLAY_CLOSE,
        "Close",
        pal,
        false,
        fonts,
    );
    let factor = game.expedition.settings.text_scale.factor();
    let body = game.reading_text(kind);
    if kind == ReadingKind::FloorIntro {
        // The keeper speaks: bust at the plate's left, her name
        // beneath it, the words beside her.
        spawn_plate(
            commands,
            stage,
            Rect::new(246.0, 100.0, 144.0, 180.0),
            art.portrait.clone(),
            pal,
        );
        spawn_text_centered(
            commands,
            stage,
            318.0,
            292.0,
            144.0,
            dressing(1).keeper_name,
            11.0,
            true,
            pal.ink_dim,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            406.0,
            106.0,
            Some(268.0),
            &game.reading_title(kind),
            20.0,
            true,
            pal.ink,
            Justify::Left,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            406.0,
            168.0,
            Some(612.0),
            &body,
            16.0 * factor,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
    } else {
        spawn_text(
            commands,
            stage,
            262.0,
            106.0,
            None,
            &game.reading_title(kind),
            20.0,
            true,
            pal.ink,
            Justify::Left,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            262.0,
            168.0,
            Some(756.0),
            &body,
            16.0 * factor,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
    }
}

// ---------------------------------------------------------------------------
// The STAGE idiom (Scene R3-S): the Floor 1 rooms recomposed as
// performed scenes. One projection serves drawing, framing and
// clicking: `stage` owns the layout constants, the camera and
// the hit map; these builders only draw what it says.
// ---------------------------------------------------------------------------

/// A part role's placeholder colour, from the room's palette.
fn role_color(role: PartRole, pal: &Pal) -> Color {
    match role {
        PartRole::Robe => pal.panel,
        PartRole::RobeDark => pal.floor_b,
        PartRole::Skin => Color::srgb_u8(232, 201, 175),
        PartRole::Hair => pal.ink,
        PartRole::Accent => pal.accent,
        PartRole::Wax => pal.wax,
        PartRole::Ink => pal.ink,
        PartRole::Cloth => pal.card,
        PartRole::ClothDark => pal.ink_dim,
        PartRole::Metal => Color::srgb_u8(120, 124, 134),
        PartRole::Housing => Color::srgb_u8(88, 82, 76),
        PartRole::Glow => Color::srgb_u8(120, 84, 96),
        PartRole::Lamp => pal.accent,
    }
}

/// The stage world: the room as a clipped container holding
/// the camera node the shell's camera system rides on.
/// Everything scenic lives inside the camera node, in
/// room-local coordinates; header, margin and bottom bar stay
/// outside, in UI space, unscaled. The clip belongs to the
/// wrapper, whose transform is identity, so the camera can
/// scale and drift the world without ever painting over the
/// margin: the room's frame is the proscenium.
fn build_stage_world(commands: &mut Commands, stage_box: Entity, pal: &Pal) -> Entity {
    let room = game::rects::ROOM;
    let clip = spawn_box(
        commands,
        stage_box,
        room,
        Some(pal.panel),
        Some((2.0, pal.edge)),
        0.0,
    );
    commands.entity(clip).insert(Node {
        position_type: PositionType::Absolute,
        left: Val::Px(room.x),
        top: Val::Px(room.y),
        width: Val::Px(room.w),
        height: Val::Px(room.h),
        border: UiRect::all(Val::Px(2.0)),
        overflow: Overflow::clip(),
        ..default()
    });
    let world = spawn_box(
        commands,
        clip,
        Rect::new(0.0, 0.0, room.w, room.h),
        None,
        None,
        0.0,
    );
    commands
        .entity(world)
        .insert((WorldNode, UiTransform::IDENTITY));
    world
}

/// The vault stone the room's architecture is cut from: the
/// same grey the camp stone and the inscription stone already
/// wear, so the old furniture and the new architecture agree.
const STONE: Color = Color::srgb_u8(140, 140, 148);

/// A colour scaled toward black by `factor` (1.0 is the
/// colour itself). Pure arithmetic on the sRGB channels —
/// the setting's shading is scene data, identical every run.
fn shade(color: Color, factor: f32) -> Color {
    let c = color.to_srgba();
    Color::srgba(
        (c.red * factor).clamp(0.0, 1.0),
        (c.green * factor).clamp(0.0, 1.0),
        (c.blue * factor).clamp(0.0, 1.0),
        c.alpha,
    )
}

/// A standing figure's contact shadow: a low dark pool on
/// the floor at its ground point, so the figure stands IN
/// the room instead of floating over it. Spawned in the
/// world before the figure's root is placed on it.
fn spawn_ground_shadow(commands: &mut Commands, world: Entity, ground: (f32, f32), width: f32) {
    spawn_box(
        commands,
        world,
        Rect::new(ground.0 - width / 2.0, ground.1 - 5.0, width, 11.0),
        Some(Color::srgba_u8(26, 20, 14, 84)),
        None,
        5.0,
    );
}

/// The mechanism alcove: two stone piers and the lintel they
/// carry, framing whatever stands at the mechanism ground —
/// the chamber's housing, the Hoard in its audit chamber.
/// One helper for both rooms, so the place persists.
fn build_alcove(commands: &mut Commands, world: Entity, mx: f32, my: f32) {
    for x in [mx - 228.0, mx + 206.0] {
        spawn_box(
            commands,
            world,
            Rect::new(x, my - 326.0, 22.0, 332.0),
            Some(STONE),
            None,
            0.0,
        );
    }
    spawn_box(
        commands,
        world,
        Rect::new(mx - 228.0, my - 326.0, 456.0, 18.0),
        Some(shade(STONE, 0.9)),
        None,
        0.0,
    );
    spawn_box(
        commands,
        world,
        Rect::new(mx - 228.0, my - 308.0, 456.0, 3.0),
        Some(shade(STONE, 0.7)),
        None,
        0.0,
    );
}

/// The stone step at the mechanism ground's base, shared by
/// the chamber's housing and the Hoard's plate.
fn build_plinth(commands: &mut Commands, world: Entity, mx: f32, my: f32) {
    spawn_box(
        commands,
        world,
        Rect::new(mx - 220.0, my + 2.0, 440.0, 12.0),
        Some(shade(STONE, 0.82)),
        None,
        0.0,
    );
}

/// The world's set: the vault's own stone wall — a coursed
/// ashlar field under a deep architrave beam, piers at the
/// sides — and a boarded floor in horizontal bands from the
/// back lane to the fore lip. Boards, not a checkerboard:
/// the floor plan is a stage, not a game board.
///
/// R3-S4 dressed this base with the vista held in a stone
/// frame; the Owner's verdict on that rung (D-1655) is that
/// the composition was spatially incoherent — an exterior
/// backdrop and the room's interior architecture on one
/// plane — and the setting never resolved. R3-S5: the wall
/// IS the setting. The vista appears in no interior frame:
/// no aperture in these rooms carries it honestly (the hub
/// wall is a door wall, the chamber and foe walls are
/// alcove walls, and the painting depicts this building's
/// own exterior, so even a framed window of it would show
/// the room's own building standing outside itself); its
/// honest place is the title screen's framed plate. The
/// doors and the alcove are set INTO this wall plane at its
/// own depth, their stone a shade step proud of the field,
/// and the boards are given their seams and staggered
/// joints, deepening toward the fore lip, so the floor
/// reads as a surface in a place and not as striping behind
/// the figures.
fn build_stage_base(commands: &mut Commands, world: Entity, pal: &Pal) {
    // The wall field: ashlar courses of 26 units, a seam
    // line between courses and three staggered joints per
    // course, placed by the same fixed hash discipline as
    // the floor boards below (different multipliers, so the
    // wall's joints never mirror the floor's). The field
    // sits a shade step below the beam and two below the
    // door surrounds and alcove piers, so the architecture
    // reads proud of the wall it is set in.
    let mut cy = 0.0;
    let mut course = 0;
    while cy < stage::BACK_Y {
        let h = (stage::BACK_Y - cy).min(26.0);
        let tint = if course % 2 == 0 { 0.88 } else { 0.845 };
        spawn_box(
            commands,
            world,
            Rect::new(0.0, cy, 760.0, h),
            Some(shade(STONE, tint)),
            None,
            0.0,
        );
        if course > 0 {
            spawn_box(
                commands,
                world,
                Rect::new(0.0, cy, 760.0, 2.0),
                Some(shade(STONE, 0.7)),
                None,
                0.0,
            );
        }
        if h >= 12.0 {
            for k in 0..3 {
                let jx = 40.0 + ((course * 173 + k * 281) % 660) as f32;
                spawn_box(
                    commands,
                    world,
                    Rect::new(jx, cy + 2.0, 2.0, h - 2.0),
                    Some(shade(STONE, 0.74)),
                    None,
                    0.0,
                );
            }
        }
        cy += h;
        course += 1;
    }
    // The architrave the wall carries: a beam course across
    // its top and a pier down each side. The beam is cut
    // deep — the stage camera's framing crops the room's
    // top edge at the hub's foci (some 41 units, measured
    // on the first R3-S4 captures against the door frames),
    // and a shallow beam never entered the frame there; at
    // this depth its lower course and shadow line show at
    // every focus, and in the chamber and the foe room,
    // whose foci sit higher, it reads as the vault's deep
    // architrave.
    spawn_box(
        commands,
        world,
        Rect::new(0.0, 0.0, 760.0, 52.0),
        Some(shade(STONE, 0.92)),
        None,
        0.0,
    );
    spawn_box(
        commands,
        world,
        Rect::new(0.0, 52.0, 760.0, 3.0),
        Some(shade(STONE, 0.7)),
        None,
        0.0,
    );
    for x in [0.0, 744.0] {
        spawn_box(
            commands,
            world,
            Rect::new(x, 0.0, 16.0, stage::BACK_Y + 8.0),
            Some(STONE),
            None,
            0.0,
        );
    }
    // The wall's base line, where wall meets floor.
    spawn_box(
        commands,
        world,
        Rect::new(8.0, stage::BACK_Y - 2.0, 744.0, 3.0),
        Some(pal.edge),
        None,
        0.0,
    );
    let mut y = stage::BACK_Y + 1.0;
    let mut band = 0;
    while y < 547.0 {
        let base = if band % 2 == 0 {
            pal.floor_a
        } else {
            pal.floor_b
        };
        // The first band is the wall's stone sill; the boards
        // below it deepen toward the fore lip, a fixed shade
        // per band.
        let depth = 1.0 - 0.028 * band as f32;
        let fill = if band == 0 {
            shade(STONE, 0.95)
        } else {
            shade(base, depth)
        };
        spawn_box(
            commands,
            world,
            Rect::new(8.0, y, 744.0, 47.0),
            Some(fill),
            None,
            0.0,
        );
        if band > 0 {
            // The seam along the band's top edge and the
            // joints staggered along it, placed by a fixed
            // hash of the band index: the boards' structure.
            let seam = shade(base, depth * 0.78);
            spawn_box(
                commands,
                world,
                Rect::new(8.0, y, 744.0, 2.0),
                Some(seam),
                None,
                0.0,
            );
            for k in 0..3 {
                let jx = 40.0 + ((band * 271 + k * 239) % 660) as f32;
                spawn_box(
                    commands,
                    world,
                    Rect::new(jx, y + 2.0, 2.0, 45.0),
                    Some(seam),
                    None,
                    0.0,
                );
            }
        }
        y += 47.0;
        band += 1;
    }
    // The fore lip: the stage's near edge.
    spawn_box(
        commands,
        world,
        Rect::new(0.0, 547.0, 760.0, 41.0),
        Some(pal.dim),
        None,
        0.0,
    );
}

/// One figure on the stage: a root at its ground point and its
/// authored part set as boxes in figure space. The shell's
/// stage system performs it from the folded tick; the builders
/// only place the rest pose.
fn build_figure(
    commands: &mut Commands,
    world: Entity,
    kind: FigureKind,
    slot: FigureSlot,
    ground: (f32, f32),
    pal: &Pal,
    art: &ArtAssets,
) -> Entity {
    if kind != FigureKind::Hoard {
        // The Hoard stands on its plate; the sheet figures
        // get a contact shadow at their ground point, so
        // they stand in the room (R3-S4).
        let (cell_w, _) = stage::sheet_cell_size(kind);
        spawn_ground_shadow(commands, world, ground, cell_w * 0.92);
    }
    let root = spawn_box(
        commands,
        world,
        Rect::new(ground.0, ground.1, 0.0, 0.0),
        None,
        None,
        0.0,
    );
    commands
        .entity(root)
        .insert((FigureRoot { kind, slot, ground }, UiTransform::IDENTITY));
    if kind == FigureKind::Hoard {
        // The Hoard has no sheet: it stays a part figure, an
        // engine assembled from boxes, performed as before.
        for (index, def) in stage::part_defs(kind).iter().enumerate() {
            let color = role_color(def.role, pal);
            let part = spawn_box(
                commands,
                root,
                Rect::new(def.rect.0, def.rect.1, def.rect.2, def.rect.3),
                Some(color),
                None,
                def.radius,
            );
            commands.entity(part).insert((
                PartNode {
                    slot,
                    index,
                    base: color,
                },
                UiTransform::IDENTITY,
            ));
        }
    } else {
        build_sheet_figure(commands, root, kind, slot, art, pal);
    }
    root
}

/// One sheet figure (scene R3-S2; banded in R3-S3): the
/// cell centred on the ground point, feet on the ground
/// line, drawn as one image node per in-figure band — each
/// band is a slice of the cell the sheet system can offset
/// inside the figure — and, for the delver, the lantern
/// overlay cell registered to the same rect, swung by the
/// sheet system about the hand pivot. The builders place
/// the rest pose; the shell performs it.
fn build_sheet_figure(
    commands: &mut Commands,
    root: Entity,
    kind: FigureKind,
    slot: FigureSlot,
    art: &ArtAssets,
    pal: &Pal,
) {
    let (w, h) = stage::sheet_cell_size(kind);
    let cell = Rect::new(-w / 2.0, -h, w, h);
    let (image, layout) = match kind {
        FigureKind::Keeper => (art.oathwarden.clone(), art.oathwarden_atlas.clone()),
        _ => (art.delver.clone(), art.delver_atlas.clone()),
    };
    let upx = w / crate::sprites::CELL_W as f32;
    let upy = h / crate::sprites::CELL_H as f32;
    for ix in 0..stage::band_defs(kind).len() {
        // The node's rect follows stage::band_rect — with
        // the one-row seam overlap where a band sits below —
        // so node and atlas slice always agree.
        let (rx0, rx1, ry0, ry1) = stage::band_rect(kind, ix);
        let rect = Rect::new(
            -w / 2.0 + rx0 as f32 * upx,
            -h + ry0 as f32 * upy,
            (rx1 - rx0) as f32 * upx,
            (ry1 - ry0) as f32 * upy,
        );
        let band_node = spawn_sheet_image(
            commands,
            root,
            rect,
            image.clone(),
            Some(layout.clone()),
            pal,
        );
        commands.entity(band_node).insert((
            SheetNode {
                slot,
                role: SheetRole::Band(ix),
            },
            UiTransform::IDENTITY,
        ));
    }
    commands.entity(root).insert(SheetFigure);
    if kind == FigureKind::Delver {
        let lantern = spawn_sheet_image(commands, root, cell, art.lantern.clone(), None, pal);
        commands.entity(lantern).insert((
            SheetNode {
                slot,
                role: SheetRole::Lantern,
            },
            UiTransform::IDENTITY,
        ));
    }
}

/// One doorway on the back wall: a framed opening with its
/// leaf (the animation layer still runs the leaves from core
/// door truth), its title and its state tag on the leaf's
/// face. The doorway's rect is `stage::doorway_rect` — the
/// same rect the hit map inverts.
fn build_doorway(
    commands: &mut Commands,
    world: Entity,
    door: &DoorSpec,
    pal: &Pal,
    fonts: &Fonts,
) {
    let frame = stage::doorway_rect(door.rect, game::rects::ROOM);
    let edge = if door.wax_edge {
        (2.5, pal.wax)
    } else {
        (2.0, pal.edge)
    };
    // R3-S4: the doorway is a vault door set in the wall —
    // a stone surround with its lintel, the leaf recessed
    // deeper behind it, and a stone threshold at its foot.
    spawn_box(commands, world, frame, Some(STONE), Some(edge), 0.0);
    spawn_box(
        commands,
        world,
        Rect::new(frame.x + 5.0, frame.y + 5.0, frame.w - 10.0, 9.0),
        Some(shade(STONE, 0.78)),
        None,
        0.0,
    );
    let recess = Rect::new(
        frame.x + 11.0,
        frame.y + 11.0,
        frame.w - 22.0,
        frame.h - 22.0,
    );
    spawn_box(commands, world, recess, Some(pal.floor_b), None, 0.0);
    let leaf = spawn_box(commands, world, recess, Some(pal.panel), None, 0.0);
    commands.entity(leaf).insert(DoorLeafNode {
        key: door.key,
        base: recess,
    });
    spawn_box(
        commands,
        world,
        Rect::new(frame.x - 3.0, frame.y + frame.h - 5.0, frame.w + 6.0, 7.0),
        Some(shade(STONE, 0.8)),
        None,
        0.0,
    );
    spawn_text_centered(
        commands,
        world,
        frame.cx(),
        frame.y + 28.0,
        frame.w - 8.0,
        &door.title,
        12.5,
        true,
        pal.ink,
        fonts,
    );
    if !door.sub.is_empty() {
        spawn_text_centered(
            commands,
            world,
            frame.cx(),
            frame.y + 50.0,
            frame.w - 10.0,
            &door.sub,
            10.0,
            false,
            pal.ink,
            fonts,
        );
    }
    if let Some((tag, tone)) = &door.tag {
        spawn_text_centered(
            commands,
            world,
            frame.cx(),
            frame.y + 84.0,
            frame.w,
            tag,
            11.0,
            true,
            tone.color(pal),
            fonts,
        );
    }
}

/// The camp stone on the stage: its pulsing halo, the keeper
/// performing her job west of it, and the dais she stands
/// behind.
fn build_stage_camp(
    commands: &mut Commands,
    world: Entity,
    spec: &SceneSpec,
    pal: &Pal,
    fonts: &Fonts,
    art: &ArtAssets,
) {
    let room = game::rects::ROOM;
    let (sx, sy) = stage::stone_ground(room);
    let halo = spawn_box(
        commands,
        world,
        Rect::new(sx - 62.0, sy - 26.0, 124.0, 40.0),
        Some(pal.wax),
        None,
        10.0,
    );
    commands.entity(halo).insert(GlowPulse {
        phase: 0,
        color: pal.wax,
    });
    build_figure(
        commands,
        world,
        FigureKind::Keeper,
        FigureSlot::Keeper,
        stage::keeper_ground(room),
        pal,
        art,
    );
    // The dais's stone apron: the step the camp stands on
    // (R3-S4), wider than the dais so the stone meets the
    // boards as a step, not a slab dropped on them.
    spawn_box(
        commands,
        world,
        Rect::new(sx - 70.0, sy + 12.0, 140.0, 10.0),
        Some(shade(STONE, 0.85)),
        None,
        0.0,
    );
    spawn_box(
        commands,
        world,
        Rect::new(sx - 55.0, sy - 14.0, 110.0, 28.0),
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        13.0,
    );
    spawn_text_centered(
        commands,
        world,
        sx,
        sy + 24.0,
        160.0,
        spec.dressing.keeper_name,
        10.0,
        true,
        pal.ink_dim,
        fonts,
    );
}

/// The inscription stone as stage architecture: a standing
/// stone at figure scale with the rule's title beneath.
fn build_inscription_stage(
    commands: &mut Commands,
    world: Entity,
    pal: &Pal,
    fonts: &Fonts,
    title: &str,
) {
    let (sx, sy) = stage::inscription_ground(game::rects::ROOM);
    let rect = Rect::new(
        sx - stage::INSCRIPTION_W / 2.0,
        sy - stage::INSCRIPTION_H,
        stage::INSCRIPTION_W,
        stage::INSCRIPTION_H,
    );
    // The stone's base slab (R3-S4): it stands on the floor,
    // it does not hover over the boards.
    spawn_box(
        commands,
        world,
        Rect::new(
            sx - stage::INSCRIPTION_W / 2.0 - 10.0,
            sy - 3.0,
            stage::INSCRIPTION_W + 20.0,
            9.0,
        ),
        Some(shade(STONE, 0.8)),
        None,
        0.0,
    );
    spawn_box(
        commands,
        world,
        rect,
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        4.0,
    );
    spawn_text_centered(
        commands,
        world,
        rect.cx(),
        rect.y + 14.0,
        rect.w,
        "THE",
        12.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        world,
        rect.cx(),
        rect.y + 32.0,
        rect.w,
        "RULE",
        12.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        world,
        rect.cx(),
        sy + 8.0,
        220.0,
        title,
        10.5,
        false,
        pal.ink_dim,
        fonts,
    );
}

/// The keyboard focus ring, drawn in world space around the
/// focused element's stage rect (the shell's UI-space ring
/// steps aside on stage screens; see `rebuild_now`).
fn build_stage_focus(commands: &mut Commands, world: Entity, game: &Game, pal: &Pal) {
    let Some(focused) = game.focused_element() else {
        return;
    };
    let room = game::rects::ROOM;
    for hit in stage::hit_map(game) {
        if hit.el == focused {
            let r = hit.stage_rect;
            spawn_box(
                commands,
                world,
                Rect::new(r.x - room.x - 3.0, r.y - room.y - 3.0, r.w + 6.0, r.h + 6.0),
                None,
                Some((3.0, pal.accent)),
                0.0,
            );
            return;
        }
    }
}

/// The hub as a stage: world, doorways, the camp, the keeper
/// at her job, the delver, motes in the stage-box air, the
/// caption on the boards.
fn build_stage_hub_room(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    art: &ArtAssets,
    spec: &SceneSpec,
    stage_box: Entity,
) {
    let world = build_stage_world(commands, stage_box, pal);
    build_stage_base(commands, world, pal);
    for door in &spec.doors {
        build_doorway(commands, world, door, pal, fonts);
    }
    build_stage_camp(commands, world, spec, pal, fonts, art);
    build_figure(
        commands,
        world,
        FigureKind::Delver,
        FigureSlot::Delver,
        stage::delver_ground(game.player_px(), game::rects::ROOM).0,
        pal,
        art,
    );
    spawn_motes(commands, stage_box);
    spawn_text(
        commands,
        world,
        16.0,
        520.0,
        None,
        spec.dressing.caption,
        12.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    build_stage_focus(commands, world, game, pal);
}

/// A chamber's mechanism at stage scale: a housing the keeper
/// can stand beside, its state plate wide across the top (the
/// pulse while Diagnosed rides the R2 glow marker), the
/// subject inscribed on its face.
fn build_stage_mechanism(
    commands: &mut Commands,
    world: Entity,
    pal: &Pal,
    fonts: &Fonts,
    spec: &ChamberSpec,
) {
    let (mx, my) = stage::mechanism_ground(game::rects::ROOM);
    // The housing stands in the vault's stone alcove (R3-S4).
    build_alcove(commands, world, mx, my);
    let housing = Rect::new(mx - 190.0, my - 300.0, 380.0, 300.0);
    spawn_box(
        commands,
        world,
        housing,
        Some(pal.card),
        Some((2.5, pal.edge)),
        6.0,
    );
    let inner = Rect::new(
        housing.x + 12.0,
        housing.y + 12.0,
        housing.w - 24.0,
        housing.h - 24.0,
    );
    spawn_box(
        commands,
        world,
        inner,
        Some(pal.panel),
        Some((1.5, pal.edge)),
        4.0,
    );
    let plate = Rect::new(housing.cx() - 60.0, housing.y + 16.0, 120.0, 16.0);
    let plate_entity = spawn_box(
        commands,
        world,
        plate,
        Some(state_tone(spec.state).color(pal)),
        None,
        6.0,
    );
    if spec.state == ChamberState::Diagnosed {
        commands.entity(plate_entity).insert(GlowPulse {
            phase: 25,
            color: pal.accent,
        });
    }
    spawn_text_centered(
        commands,
        world,
        housing.cx(),
        housing.y + 52.0,
        housing.w - 16.0,
        spec.subject,
        15.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        world,
        housing.cx(),
        housing.y + 78.0,
        housing.w - 16.0,
        "the demonstration",
        11.0,
        false,
        pal.ink_dim,
        fonts,
    );
    // The housing's stone step (R3-S4).
    build_plinth(commands, world, mx, my);
}

/// One Floor 1 chamber as a stage: the mechanism, the keeper
/// at her chamber job west of it, the inscription stone, the
/// delver. The chamber's working panels stand as they were.
pub(crate) fn build_stage_chamber_room(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    art: &ArtAssets,
    spec: &ChamberSpec,
    stage_box: Entity,
) {
    let world = build_stage_world(commands, stage_box, pal);
    build_stage_base(commands, world, pal);
    build_stage_mechanism(commands, world, pal, fonts, spec);
    let (mx, my) = stage::mechanism_ground(game::rects::ROOM);
    build_figure(
        commands,
        world,
        FigureKind::Keeper,
        FigureSlot::ChamberKeeper,
        (mx - 218.0, my + 2.0),
        pal,
        art,
    );
    build_inscription_stage(commands, world, pal, fonts, spec.inscription_title);
    build_figure(
        commands,
        world,
        FigureKind::Delver,
        FigureSlot::Delver,
        stage::delver_ground(game.player_px(), game::rects::ROOM).0,
        pal,
        art,
    );
    spawn_motes(commands, stage_box);
    spawn_text(
        commands,
        world,
        16.0,
        520.0,
        None,
        &spec.caption,
        12.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    build_stage_focus(commands, world, game, pal);
}

/// The FOE room as a stage: the Borrowed Hoard as a mechanism
/// figure at stage scale — breathing, lamp blinking, seam and
/// slump all in the evaluator now — the inscription stone,
/// the delver small against it. The encounter's panels stand
/// as they were; the battle view is a later rung.
pub(crate) fn build_stage_foe_room(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    art: &ArtAssets,
    spec: &FoeRoomSpec,
    stage_box: Entity,
) {
    let world = build_stage_world(commands, stage_box, pal);
    build_stage_base(commands, world, pal);
    let (mx, my) = stage::mechanism_ground(game::rects::ROOM);
    // The audit chamber is the same vault (R3-S4): the
    // Hoard stands in the stone alcove, on the shared step.
    build_alcove(commands, world, mx, my);
    build_plinth(commands, world, mx, my);
    // The ground plate the Hoard stands on.
    spawn_box(
        commands,
        world,
        Rect::new(mx - 200.0, my - 10.0, 400.0, 22.0),
        Some(pal.floor_b),
        Some((2.0, pal.wax)),
        8.0,
    );
    build_figure(
        commands,
        world,
        FigureKind::Hoard,
        FigureSlot::Hoard,
        (mx, my),
        pal,
        art,
    );
    spawn_text_centered(
        commands,
        world,
        mx,
        my + 22.0,
        300.0,
        "HOARD-ENGINE",
        13.0,
        true,
        pal.ink,
        fonts,
    );
    let (word, tone) = match spec.state {
        FoeState::Standing => ("STANDING", Tone::Wax),
        FoeState::Exposed => ("EXPOSED", Tone::Accent),
        FoeState::Fallen => ("FALLEN", Tone::Good),
    };
    spawn_text_centered(
        commands,
        world,
        mx,
        my + 42.0,
        300.0,
        word,
        12.0,
        true,
        tone.color(pal),
        fonts,
    );
    build_inscription_stage(commands, world, pal, fonts, "The Hoard's Inscription");
    build_figure(
        commands,
        world,
        FigureKind::Delver,
        FigureSlot::Delver,
        stage::delver_ground(game.player_px(), game::rects::ROOM).0,
        pal,
        art,
    );
    spawn_motes(commands, stage_box);
    spawn_text(
        commands,
        world,
        16.0,
        520.0,
        None,
        "The Borrowed Hoard — the audit chamber",
        12.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    build_stage_focus(commands, world, game, pal);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Screen;

    fn hub_game() -> Game {
        let mut game = Game::new();
        game.activate(El::Begin);
        assert_eq!(game.screen, Screen::Hub);
        game
    }

    /// Validation: a fresh hub composes every element the core
    /// offers — five chamber doors, the FOE, the stairs, both
    /// floor doors (the panel drew only Floor 2's; the scene
    /// takes the layout as it finds it) — and the camp stone.
    #[test]
    fn fresh_hub_composes_every_offered_door() {
        let spec = compose(&hub_game());
        assert_eq!(spec.doors.len(), 9);
        assert!(spec.doors.iter().any(|d| d.el == El::DoorFloor4));
        assert_eq!(spec.camp, game::geom::camp_stone());
    }

    /// Validation: a fresh chart is blank and uncharted.
    #[test]
    fn fresh_chart_is_blank_and_uncharted() {
        let spec = compose(&hub_game());
        assert_eq!(spec.chart.squares.len(), 6);
        assert!(
            spec.chart
                .squares
                .iter()
                .all(|(_, m)| *m == ChartMark::Blank)
        );
        assert_eq!(spec.chart.status, "UNCHARTED");
        assert!(spec.chart.complete.is_none());
    }

    /// Validation: a repair fills its square, advances the
    /// chart's status, tags its own door REPAIRED, and leaves
    /// the third door BARRED behind the unworked second.
    #[test]
    fn a_repair_fills_the_square_and_tags_the_doors() {
        let mut game = hub_game();
        game.expedition.chambers[0].state = ChamberState::Repaired;
        let spec = compose(&game);
        assert_eq!(spec.chart.squares[0].1, ChartMark::Filled);
        assert_eq!(spec.chart.status, "CHARTING (1/5)");
        let door0 = spec
            .doors
            .iter()
            .find(|d| d.el == El::DoorChamber(0))
            .expect("chamber 1 door");
        assert_eq!(door0.tag, Some(("REPAIRED".to_string(), Tone::Good)));
        let door2 = spec
            .doors
            .iter()
            .find(|d| d.el == El::DoorChamber(2))
            .expect("chamber 3 door");
        assert_eq!(door2.tag, Some(("BARRED".to_string(), Tone::Dim)));
    }

    /// Adversarial: with no clause lit, the stairs read SHUT —
    /// the tag follows the clauses, never a hardcoded face.
    #[test]
    fn stairs_tag_follows_the_clauses() {
        let spec = compose(&hub_game());
        let stairs = spec
            .doors
            .iter()
            .find(|d| d.el == El::DoorStairs)
            .expect("stairs door");
        assert_eq!(stairs.tag, Some(("SHUT".to_string(), Tone::Bad)));
    }

    /// Validation: the dialogue kinds are exactly the hub's two
    /// spoken readings.
    #[test]
    fn dialogue_kinds_are_the_hubs_two_readings() {
        assert!(is_dialogue(ReadingKind::FloorIntro));
        assert!(is_dialogue(ReadingKind::Stairs));
        assert!(!is_dialogue(ReadingKind::Inscription));
        assert!(!is_dialogue(ReadingKind::MasterPlan));
    }

    /// Validation: Floor 1 dresses in Stratum I, kept by the
    /// Oathwarden.
    #[test]
    fn dressing_is_stratum_i_for_floor_1() {
        assert_eq!(dressing(1).stratum, "Stratum I");
        assert_eq!(dressing(1).keeper_name, "THE OATHWARDEN");
    }

    /// Validation (R2): a chamber composes on the core's own
    /// geometry — the mechanism on `geom::desk()`'s ground,
    /// the stone on `geom::stone()` — with its meta's title
    /// and its state read from the expedition.
    #[test]
    fn chamber_composes_on_core_geometry() {
        let mut game = hub_game();
        let spec = compose_chamber(&game, 0);
        assert_eq!(spec.ground, game::geom::desk());
        assert_eq!(spec.stone, game::geom::stone());
        assert_eq!(spec.inscription_title, "The Vault Rule");
        assert_eq!(spec.state, ChamberState::Unworked);
        game.expedition.chambers[0].state = ChamberState::Diagnosed;
        assert_eq!(compose_chamber(&game, 0).state, ChamberState::Diagnosed);
    }

    /// Validation (R2): the FOE room composes Standing on a
    /// fresh expedition, on the same core geometry.
    #[test]
    fn foe_room_composes_standing_on_core_geometry() {
        let game = hub_game();
        let spec = compose_foe_room(&game);
        assert_eq!(spec.state, FoeState::Standing);
        assert_eq!(spec.ground, game::geom::desk());
        assert_eq!(spec.stone, game::geom::stone());
    }

    /// Validation (R2): door openness follows the same
    /// clauses the tags inscribe — the first chamber open,
    /// the second barred behind it, the stairs shut, the
    /// FOE's door never barred; a repair opens the chain.
    #[test]
    fn door_openness_follows_the_tags_clauses() {
        let mut game = hub_game();
        assert!(door_open(&game, DoorKey::Chamber(0)));
        assert!(
            !door_open(&game, DoorKey::Chamber(1)),
            "barred behind chamber 1"
        );
        assert!(!door_open(&game, DoorKey::Stairs));
        assert!(door_open(&game, DoorKey::Foe));
        game.expedition.chambers[0].state = ChamberState::Repaired;
        assert!(door_open(&game, DoorKey::Chamber(1)), "the chain opens");
    }

    /// Validation (R3-S): every hub doorway stands inside the
    /// room on the back wall, and the stage hit map covers the
    /// same doors the composer offers.
    #[test]
    fn stage_doorways_stand_inside_the_room() {
        let game = hub_game();
        let spec = compose(&game);
        let room = game::rects::ROOM;
        for door in &spec.doors {
            let r = stage::doorway_rect(door.rect, room);
            assert!(
                r.x >= 0.0 && r.x + r.w <= room.w,
                "{:?} escapes the room",
                door.el
            );
            assert!(r.y >= 0.0 && r.y + r.h <= room.h + 8.0);
        }
        let hits = stage::hit_map(&game);
        for door in &spec.doors {
            if matches!(door.el, El::DoorChamber(_) | El::DoorFoe | El::DoorStairs) {
                assert!(
                    hits.iter().any(|h| h.el == door.el),
                    "hit map misses {:?}",
                    door.el
                );
            }
        }
    }

    /// Validation (R3-S4): the setting's shading is pure
    /// scene data — a factor of 1.0 is the colour itself, a
    /// smaller factor scales every channel and keeps the
    /// alpha, and the same inputs give the same colour on
    /// every run.
    #[test]
    fn shade_scales_channels_and_keeps_alpha() {
        let c = Color::srgba(0.8, 0.6, 0.4, 0.5);
        assert_eq!(shade(c, 1.0).to_srgba(), c.to_srgba());
        let half = shade(c, 0.5).to_srgba();
        assert!((half.red - 0.4).abs() < 1e-6);
        assert!((half.green - 0.3).abs() < 1e-6);
        assert!((half.blue - 0.2).abs() < 1e-6);
        assert!((half.alpha - 0.5).abs() < 1e-6);
        assert_eq!(shade(c, 0.78).to_srgba(), shade(c, 0.78).to_srgba());
    }

    /// Adversarial (R3-S4): an over-unity factor clamps at
    /// the channel ceiling instead of wrapping, and a zero
    /// factor gives black with the alpha intact — the
    /// setting's arithmetic can never produce an invalid
    /// colour.
    #[test]
    fn shade_clamps_and_zeroes_safely() {
        let c = Color::srgba(0.9, 0.5, 0.1, 0.25);
        let over = shade(c, 1.5).to_srgba();
        assert!((over.red - 1.0).abs() < 1e-6);
        assert!((over.green - 0.75).abs() < 1e-6);
        assert!((over.alpha - 0.25).abs() < 1e-6);
        let zero = shade(c, 0.0).to_srgba();
        assert_eq!(zero.red, 0.0);
        assert_eq!(zero.green, 0.0);
        assert_eq!(zero.blue, 0.0);
        assert!((zero.alpha - 0.25).abs() < 1e-6);
    }
}
