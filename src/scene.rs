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

use crate::anim::{
    DoorKey, DoorLeafNode, GlowPulse, HoardNode, MOTE_COUNT, MOTE_FAR_COUNT, MoteNode, SwayNode,
};
use crate::content;
use crate::game::{self, El, Game, ReadingKind, Rect};
use crate::shell::{
    ArtAssets, Fonts, Pal, build_menu_trigger, build_status_line, place_title, spawn_box,
    spawn_button, spawn_menu_row, spawn_plate, spawn_sheet_image, spawn_text, spawn_text_centered,
    spawn_text_serif, spawn_text_serif_centered, spawn_text_serif_right, status_glyph_color,
};
use crate::stage::{
    self, FigureKind, FigureRoot, FigureSlot, PartNode, PartRole, SheetFigure, SheetNode,
    SheetRole, WorldNode,
};
use crate::state::{ChamberState, Expedition, FoeState};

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

/// A drawn boundary a barred way wears instead of a state word
/// (boundaries rung, Owner 2026-11-18): its form is the kind of
/// problem that gates the way, derived from the gate data the
/// presentation layer already reads — never invented state. A
/// satisfied clause's mark is drawn broken or absent, so the
/// boundary thins as its gate is satisfied and vanishes when the
/// way opens.
#[derive(Clone, Debug, PartialEq)]
pub enum Boundary {
    /// A predecessor chamber stands unrepaired: an iron chain
    /// whose medallion bears the predecessor's numeral (1-based).
    Chain(u8),
    /// Unfallen FOE wardens: one wax seal per standing FOE.
    Ward(u8),
    /// Stairs-gate clauses: one stone seal per clause; a lit
    /// clause's seal is drawn split. The tally clause (the
    /// stairs_23 third clause: at least `need` of the group
    /// fallen) carries its count as ticks.
    Seals {
        lit: Vec<bool>,
        tally: Option<(u8, u8)>,
    },
    /// A predecessor floor stands incomplete: a foundation slab
    /// whose medallion bears the required floor's numeral.
    Slab(u8),
    /// The gauze door (Floor 5): gauze hangings across the way,
    /// worn with its `Slab`.
    Gauze,
    /// The heart door (Floor 6): a wax heart, with one tick per
    /// chamber of the gating run (Floor 5 chambers 1–3), filled
    /// as each is repaired.
    Heart([bool; 3]),
    /// The loom door (Floor 7): warp threads strung across the
    /// way, worn with its `Slab`.
    LoomWarp,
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
    /// The state tag, when the door has one to show. A barred
    /// door carries no state word — it wears its `boundary`.
    pub tag: Option<(String, Tone)>,
    /// The drawn boundary a barred door wears (empty when the
    /// way stands open).
    pub boundary: Vec<Boundary>,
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

/// The stairs gate's clauses as a seal boundary: one seal per
/// clause, lit clauses drawn split.
fn stairs_seals(exp: &Expedition) -> Boundary {
    Boundary::Seals {
        lit: exp.stairs_clauses().iter().map(|(lit, _)| *lit).collect(),
        tally: None,
    }
}

/// A floor door's spec (Floors 2 and 4 stand on Floor 1's hub).
/// An open door keeps its OPEN tag; a barred door drops the
/// state word and wears its boundary instead — Floor 2 is held
/// by the Borrowed Hoard's ward, Floor 4 by the stairs gate's
/// own seals.
fn floor_door(el: El, rect: Rect, number: u8, name: &str, exp: &Expedition) -> DoorSpec {
    let boundary = match number {
        2 if !exp.floor2_reachable() => vec![Boundary::Ward(1)],
        4 if !exp.floor4_reachable() => vec![stairs_seals(exp)],
        _ => Vec::new(),
    };
    DoorSpec {
        el,
        key: DoorKey::Floor(number),
        rect,
        title: format!("FLOOR {number}"),
        sub: name.to_string(),
        tag: if boundary.is_empty() {
            Some(("OPEN".to_string(), Tone::Good))
        } else {
            None
        },
        boundary,
        wax_edge: false,
    }
}

/// The stairs' spec. The scene reads the gate's own clauses —
/// all lit is open; otherwise the hatch wears the clauses as
/// seals, not the word SHUT.
fn stairs_door(rect: Rect, exp: &Expedition) -> DoorSpec {
    let open = exp.stairs_clauses().iter().all(|(lit, _)| *lit);
    DoorSpec {
        el: El::DoorStairs,
        key: DoorKey::Stairs,
        rect,
        title: "STAIRS".to_string(),
        sub: "to Stratum II".to_string(),
        tag: if open {
            Some(("OPEN".to_string(), Tone::Good))
        } else {
            None
        },
        boundary: if open {
            Vec::new()
        } else {
            vec![stairs_seals(exp)]
        },
        wax_edge: false,
    }
}

/// The hub's three ways on (stairs, Floor 2, Floor 4), from the
/// core's own door geometry — not from `game::layout`, which
/// while an overlay stands returns only the overlay's elements
/// (R3-S6: the Guide reads these while it is open).
fn hub_exits(exp: &Expedition) -> [DoorSpec; 3] {
    [
        stairs_door(game::geom::door_stairs(), exp),
        floor_door(
            El::DoorFloor2,
            game::geom::door_floor2(),
            2,
            content::FLOOR2_NAME,
            exp,
        ),
        floor_door(
            El::DoorFloor4,
            game::geom::door_floor4(),
            4,
            content::FLOOR4_NAME,
            exp,
        ),
    ]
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
                    ChamberState::Unworked => None,
                };
                doors.push(DoorSpec {
                    el,
                    key: DoorKey::Chamber(index),
                    rect,
                    title: format!("CHAMBER {}", i + 1),
                    sub: content::CHAMBERS[i].name.to_string(),
                    tag,
                    boundary: if locked {
                        vec![Boundary::Chain(i as u8)]
                    } else {
                        Vec::new()
                    },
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
                    boundary: Vec::new(),
                    wax_edge: true,
                });
            }
            El::DoorStairs => doors.push(stairs_door(rect, exp)),
            El::DoorFloor2 => doors.push(floor_door(el, rect, 2, content::FLOOR2_NAME, exp)),
            El::DoorFloor4 => doors.push(floor_door(el, rect, 4, content::FLOOR4_NAME, exp)),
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

/// The room's shell, shared by every scene room: the panel,
/// the floor plan in the stratum's two tones (the north row
/// is the wall's face), the wall's base line, and the fore
/// lip along the south edge.
fn build_room_base(commands: &mut Commands, pal: &Pal, stage: Entity) {
    use game::rects;
    spawn_box(
        commands,
        stage,
        rects::ROOM,
        Some(pal.panel),
        Some((2.0, pal.edge)),
        0.0,
    );
    for cy in 0..game::ROOM_ROWS {
        for cx in 0..game::ROOM_COLS {
            let cell = game::cell_rect(cx, cy);
            if cy == 0 {
                spawn_box(commands, stage, cell, Some(pal.card), None, 0.0);
            } else {
                let fill = if (cx + cy) % 2 == 0 {
                    pal.floor_a
                } else {
                    pal.floor_b
                };
                spawn_box(commands, stage, cell, Some(fill), None, 0.0);
            }
        }
    }
    // The wall's base line, where wall meets floor.
    spawn_box(
        commands,
        stage,
        Rect::new(24.0, 144.0, 744.0, 3.0),
        Some(pal.edge),
        None,
        0.0,
    );
    // Fore framing: a shadow strip along the south edge, the
    // room's near lip.
    spawn_box(
        commands,
        stage,
        Rect::new(24.0, 626.0, 744.0, 16.0),
        Some(pal.dim),
        None,
        0.0,
    );
}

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

/// The keeper's figure, standing with her hem at `hem_y`,
/// centred on `cx`: robe, head, and the wax seal at the
/// breast — a code-drawn PLACEHOLDER figure (canon art is the
/// dialogue bust, N1a; the field sprite is the media lane's),
/// given an idle sway by the animation layer.
fn build_keeper_figure(commands: &mut Commands, stage: Entity, pal: &Pal, cx: f32, hem_y: f32) {
    let robe = Rect::new(cx - 17.0, hem_y - 48.0, 34.0, 48.0);
    let head = Rect::new(cx - 9.0, hem_y - 68.0, 18.0, 18.0);
    let seal = Rect::new(cx - 4.0, hem_y - 32.0, 8.0, 8.0);
    for (rect, fill, border, radius) in [
        (robe, Some(pal.panel), Some((1.5, pal.edge)), 6.0),
        (
            head,
            Some(Color::srgb_u8(232, 201, 175)),
            Some((1.0, pal.ink_dim)),
            7.0,
        ),
        (seal, Some(pal.wax), None, 3.0),
    ] {
        let part = spawn_box(commands, stage, rect, fill, border, radius);
        commands.entity(part).insert(SwayNode {
            base_left: rect.x,
            base_top: rect.y,
            phase: 0,
        });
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
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_stage_hub_room(commands, game, pal, fonts, art, &spec, stage);
    build_status_line(commands, game, pal, fonts, stage);
}

/// The guide's plate column x positions (design units).
const GUIDE_L: f32 = 254.0;
const GUIDE_R: f32 = 664.0;

/// A guide line's ink, resolved to the palette at draw time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GuideInk {
    Ink,
    Dim,
    Good,
    Accent,
    Tone(Tone),
}

/// One line the guide writes: where, what, how.
#[derive(Clone, Debug, PartialEq)]
pub struct GuideText {
    pub x: f32,
    pub y: f32,
    pub width: Option<f32>,
    pub text: String,
    pub size: f32,
    pub bold: bool,
    pub ink: GuideInk,
    /// Right-aligned in a 80-unit box ending at `x`.
    pub right: bool,
}

/// The chart dock's top edge on the guide plate.
fn guide_chart_y(game: &Game) -> f32 {
    196.0 + 24.0 + 44.0 * game.expedition.stairs_clauses().len() as f32 + 18.0 + 22.0
}

/// Every line the Guide overlay writes (R3-S6, D-1672), pure in
/// the game: the Lending Vaults' standing panel in its new
/// medium — the floor's title and keeper line, each chamber
/// with its state mark and facet tag, the Hoard, the stairs
/// gate's clauses, the chart dock's status and completion line
/// — plus the words that left the room's surfaces: the floor
/// caption, the doors' names, the ways on and their states.
pub(crate) fn guide_texts(game: &Game) -> Vec<GuideText> {
    let spec = compose(game);
    let exp = &game.expedition;
    let mut out = Vec::new();
    let mut put =
        |x: f32, y: f32, width: Option<f32>, text: &str, size: f32, bold: bool, ink: GuideInk| {
            out.push(GuideText {
                x,
                y,
                width,
                text: text.to_string(),
                size,
                bold,
                ink,
                right: false,
            });
        };
    put(
        GUIDE_L,
        104.0,
        None,
        spec.dressing.floor_title,
        22.0,
        true,
        GuideInk::Ink,
    );
    put(
        GUIDE_L,
        136.0,
        None,
        spec.dressing.keeper_line,
        13.0,
        false,
        GuideInk::Dim,
    );
    put(
        GUIDE_L,
        158.0,
        Some(780.0),
        spec.dressing.caption,
        12.5,
        false,
        GuideInk::Dim,
    );
    // Left column: the chambers, the Hoard, the ways on.
    let mut y = 196.0;
    put(GUIDE_L, y, None, "THE CHAMBERS", 12.0, true, GuideInk::Dim);
    y += 24.0;
    let mut facets = Vec::new();
    for (index, meta) in content::CHAMBERS.iter().enumerate() {
        let chamber = &exp.chambers[index];
        let (mark, ink) = match chamber.state {
            ChamberState::Repaired => ("■", GuideInk::Good),
            ChamberState::Diagnosed => ("●", GuideInk::Accent),
            ChamberState::Unworked => ("○", GuideInk::Dim),
        };
        put(GUIDE_L, y, None, mark, 14.0, true, ink);
        put(
            GUIDE_L + 24.0,
            y,
            Some(330.0),
            &format!("Chamber {} — {}", index + 1, meta.name),
            13.5,
            false,
            GuideInk::Ink,
        );
        if chamber.facet {
            facets.push(y);
        }
        y += 28.0;
    }
    let (foe_mark, foe_ink) = match exp.foe.state {
        FoeState::Fallen => ("■", GuideInk::Good),
        FoeState::Exposed => ("●", GuideInk::Accent),
        FoeState::Standing => ("○", GuideInk::Dim),
    };
    put(GUIDE_L, y, None, foe_mark, 14.0, true, foe_ink);
    put(
        GUIDE_L + 24.0,
        y,
        None,
        "The Borrowed Hoard — FOE",
        13.5,
        true,
        GuideInk::Ink,
    );
    y += 44.0;
    put(GUIDE_L, y, None, "THE WAYS ON", 12.0, true, GuideInk::Dim);
    y += 24.0;
    let mut tags = Vec::new();
    for door in &hub_exits(exp) {
        let name = if door.el == El::DoorStairs {
            format!("The Stairs — {}", door.sub)
        } else {
            format!("{} — {}", title_case(&door.title), door.sub)
        };
        put(GUIDE_L, y, Some(300.0), &name, 13.0, false, GuideInk::Ink);
        if let Some((tag, tone)) = &door.tag {
            tags.push((y, tag.clone(), *tone));
        }
        y += 26.0;
    }
    // Right column: the stairs gate and the chart dock.
    let mut y = 196.0;
    put(
        GUIDE_R,
        y,
        None,
        "THE STAIRS GATE",
        12.0,
        true,
        GuideInk::Dim,
    );
    y += 24.0;
    for (lit, clause) in exp.stairs_clauses() {
        put(
            GUIDE_R,
            y,
            Some(360.0),
            &format!("{} {}", if lit { "[lit]" } else { "[unlit]" }, clause),
            11.5,
            false,
            if lit { GuideInk::Good } else { GuideInk::Dim },
        );
        y += 44.0;
    }
    y += 18.0;
    put(
        GUIDE_R,
        y,
        None,
        "THE FERRONIA CHART — FLOOR 1",
        11.0,
        true,
        GuideInk::Dim,
    );
    let y = guide_chart_y(game) + 62.0;
    put(
        GUIDE_R,
        y,
        Some(360.0),
        &spec.chart.status,
        12.0,
        false,
        GuideInk::Ink,
    );
    if let Some(complete) = &spec.chart.complete {
        put(
            GUIDE_R,
            y + 22.0,
            Some(360.0),
            complete,
            12.5,
            true,
            GuideInk::Good,
        );
    }
    put(
        GUIDE_L,
        684.0,
        None,
        "Menu · G — the floor at a glance. Esc or Close returns to the vault.",
        11.5,
        false,
        GuideInk::Dim,
    );
    for fy in facets {
        out.push(GuideText {
            x: GUIDE_R - 16.0,
            y: fy,
            width: Some(80.0),
            text: "facet".to_string(),
            size: 12.0,
            bold: true,
            ink: GuideInk::Accent,
            right: true,
        });
    }
    for (ty, tag, tone) in tags {
        out.push(GuideText {
            x: GUIDE_R - 16.0,
            y: ty,
            width: Some(80.0),
            text: tag,
            size: 12.0,
            bold: true,
            ink: GuideInk::Tone(tone),
            right: true,
        });
    }
    out
}

/// The Guide's ways-on boundaries (boundaries rung): for each
/// barred way on, the (x, row y, boundary) the menu draws as a
/// miniature boundary where the state word used to sit — the
/// same rows `guide_texts` walks, recomputed from `hub_exits`.
pub(crate) fn guide_boundaries(game: &Game) -> Vec<(f32, f32, Vec<Boundary>)> {
    let exp = &game.expedition;
    let mut y = 196.0 + 24.0 + 28.0 * content::CHAMBERS.len() as f32 + 44.0 + 24.0;
    let mut out = Vec::new();
    for door in hub_exits(exp) {
        if !door.boundary.is_empty() {
            out.push((GUIDE_R - 96.0, y, door.boundary));
        }
        y += 26.0;
    }
    out
}

/// A menu item's row label: the old header tabs' names, the
/// verbs' own labels (which carry their keys), Close.
fn menu_label(el: El) -> String {
    match el {
        El::TabFloor => "Floor".to_string(),
        El::TabMap => "Map · M".to_string(),
        El::TabLog => "Log · L".to_string(),
        El::TabCodex => "Codex · C".to_string(),
        El::PauseBtn => "Pause · Esc".to_string(),
        El::Chip(verb) => verb.label().to_string(),
        El::OverlayClose => "Close · Esc".to_string(),
        _ => String::new(),
    }
}

/// How far the hub's guide content moves down inside the
/// menu, to clear the strip of rows and the status line.
const GUIDE_DY: f32 = 36.0;

/// The pop-up menu (shell UI rung, 2026-11-18; R3-S6's Guide
/// generalised): the player-triggered surface that replaced
/// the cream header band, bottom bar and guide plate. No
/// plate — bracketed serif rows over the dimmed room
/// (D-1677). On the Floor 1 hub the menu also carries the
/// guide's content (`guide_texts` and the chart dock's
/// squares), shifted below the strip of rows.
pub(crate) fn build_menu(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
) {
    spawn_box(
        commands,
        stage,
        Rect::new(0.0, 0.0, game::DESIGN_W, game::DESIGN_H),
        Some(pal.menu_dim),
        None,
        0.0,
    );
    for (el, rect) in game::layout(game) {
        spawn_menu_row(commands, stage, rect, &menu_label(el), None, pal, fonts);
    }
    let (glyph, status_color) = status_glyph_color(game, pal);
    if game.screen == game::Screen::Hub {
        spawn_text_serif(
            commands,
            stage,
            254.0,
            84.0,
            Some(760.0),
            &format!("{glyph}{}", game.status),
            13.5,
            false,
            status_color,
            Justify::Left,
            fonts,
        );
        build_menu_guide(commands, game, pal, fonts, stage);
    } else {
        // The place and the status stand in the frame's top
        // margin, left-aligned: centred, they collided with a
        // chamber panel's own title (first capture).
        spawn_text_serif(
            commands,
            stage,
            28.0,
            58.0,
            None,
            &place_title(game),
            26.0,
            true,
            pal.paper_ink,
            Justify::Left,
            fonts,
        );
        spawn_text_serif(
            commands,
            stage,
            28.0,
            100.0,
            Some(900.0),
            &format!("{glyph}{}", game.status),
            14.0,
            false,
            status_color,
            Justify::Left,
            fonts,
        );
    }
}

/// The hub menu's guide content: `guide_texts` in the menu's
/// light serif inks, and the chart dock's squares restyled
/// on the dark plate tone.
fn build_menu_guide(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let spec = compose(game);
    for line in guide_texts(game) {
        let color = match line.ink {
            GuideInk::Ink => pal.paper_ink,
            GuideInk::Dim => pal.paper_dim,
            GuideInk::Good => pal.paper_good,
            GuideInk::Accent => pal.paper_accent,
            GuideInk::Tone(tone) => tone.color(pal),
        };
        if line.right {
            spawn_text_serif_right(
                commands,
                stage,
                line.x,
                line.y + GUIDE_DY,
                line.width.unwrap_or(80.0),
                &line.text,
                line.size,
                line.bold,
                color,
                fonts,
            );
        } else {
            spawn_text_serif(
                commands,
                stage,
                line.x,
                line.y + GUIDE_DY,
                line.width,
                &line.text,
                line.size,
                line.bold,
                color,
                Justify::Left,
                fonts,
            );
        }
    }
    // The ways-on boundaries, drawn where the state words sat
    // (boundaries rung).
    for (x, y, boundary) in guide_boundaries(game) {
        draw_boundary_mini(
            commands,
            stage,
            Rect::new(x, y + GUIDE_DY + 1.0, 80.0, 15.0),
            &boundary,
        );
    }
    // The chart dock's squares.
    let y = guide_chart_y(game) + GUIDE_DY;
    for (i, (label, mark)) in spec.chart.squares.iter().enumerate() {
        let x = GUIDE_R + i as f32 * 48.0;
        spawn_box(
            commands,
            stage,
            Rect::new(x, y, 40.0, 40.0),
            Some(pal.plate),
            Some((1.5, pal.plate_edge)),
            0.0,
        );
        match mark {
            ChartMark::Filled => {
                spawn_box(
                    commands,
                    stage,
                    Rect::new(x + 5.0, y + 5.0, 30.0, 30.0),
                    Some(pal.paper_good),
                    None,
                    0.0,
                );
            }
            ChartMark::Marked => {
                spawn_box(
                    commands,
                    stage,
                    Rect::new(x + 10.0, y + 10.0, 20.0, 20.0),
                    Some(pal.paper_accent),
                    None,
                    0.0,
                );
            }
            ChartMark::Blank => {}
        }
        spawn_text_serif_centered(
            commands,
            stage,
            x + 20.0,
            y + 44.0,
            40.0,
            label,
            10.0,
            true,
            pal.paper_dim,
            fonts,
        );
    }
}

/// "FLOOR 2" -> "Floor 2": a door's carved title in running
/// text.
fn title_case(title: &str) -> String {
    title
        .split(' ')
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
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

/// The inscription stone, shared by the chamber and FOE
/// rooms: the rule stone with its title inscribed beneath.
fn build_inscription_stone(
    commands: &mut Commands,
    stage: Entity,
    pal: &Pal,
    fonts: &Fonts,
    stone: Rect,
    title: &str,
) {
    spawn_box(
        commands,
        stage,
        stone,
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 12.0,
        stone.w,
        "THE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 26.0,
        stone.w,
        "RULE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + stone.h + 6.0,
        220.0,
        title,
        10.0,
        false,
        pal.ink_dim,
        fonts,
    );
}

/// The mechanism standing on its ground: housing, the state
/// plate (which pulses while the seal wakes — a Diagnosed
/// chamber), and the subject inscribed on its face.
fn build_mechanism(
    commands: &mut Commands,
    stage: Entity,
    pal: &Pal,
    fonts: &Fonts,
    spec: &ChamberSpec,
) {
    let ground = spec.ground;
    spawn_box(
        commands,
        stage,
        ground,
        Some(pal.card),
        Some((2.0, pal.edge)),
        0.0,
    );
    let housing = Rect::new(
        ground.x + 10.0,
        ground.y + 10.0,
        ground.w - 20.0,
        ground.h - 20.0,
    );
    spawn_box(
        commands,
        stage,
        housing,
        Some(pal.panel),
        Some((1.5, pal.edge)),
        0.0,
    );
    let plate = Rect::new(housing.cx() - 27.0, housing.y + 12.0, 54.0, 10.0);
    let plate_entity = spawn_box(
        commands,
        stage,
        plate,
        Some(state_tone(spec.state).color(pal)),
        None,
        3.0,
    );
    if spec.state == ChamberState::Diagnosed {
        commands.entity(plate_entity).insert(GlowPulse {
            phase: 25,
            color: pal.accent,
        });
    }
    spawn_text_centered(
        commands,
        stage,
        housing.cx(),
        housing.y + 44.0,
        housing.w - 8.0,
        spec.subject,
        12.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        housing.cx(),
        housing.y + 64.0,
        housing.w - 8.0,
        "the demonstration",
        10.5,
        false,
        pal.ink_dim,
        fonts,
    );
}

/// One Floor 1 chamber as a scene: the room, the mechanism,
/// the keeper at the mechanism, the inscription stone.
pub(crate) fn build_chamber_room(
    commands: &mut Commands,
    pal: &Pal,
    fonts: &Fonts,
    spec: &ChamberSpec,
    stage: Entity,
) {
    build_room_base(commands, pal, stage);
    spawn_motes(commands, stage);
    build_mechanism(commands, stage, pal, fonts, spec);
    // The keeper at her post, west of the mechanism's ground.
    build_keeper_figure(
        commands,
        stage,
        pal,
        spec.ground.x - 26.0,
        spec.ground.y + spec.ground.h + 2.0,
    );
    build_inscription_stone(
        commands,
        stage,
        pal,
        fonts,
        spec.stone,
        spec.inscription_title,
    );
    spawn_text(
        commands,
        stage,
        32.0,
        646.0,
        None,
        &spec.caption,
        12.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
}

/// The FOE room as a scene: the room, and the Borrowed Hoard
/// standing on its ground — breathing on its Standing state
/// (the animation layer's HoardNode), the seam open when
/// Exposed, slumped and stilled when Fallen. The encounter's
/// panels stand as they were; the battle view is R3.
pub(crate) fn build_foe_room(
    commands: &mut Commands,
    pal: &Pal,
    fonts: &Fonts,
    spec: &FoeRoomSpec,
    stage: Entity,
) {
    build_room_base(commands, pal, stage);
    spawn_motes(commands, stage);
    let ground = spec.ground;
    spawn_box(
        commands,
        stage,
        ground,
        Some(pal.card),
        Some((2.5, pal.wax)),
        0.0,
    );
    match spec.state {
        FoeState::Standing => {
            let housing = Rect::new(
                ground.x + 12.0,
                ground.y + 12.0,
                ground.w - 24.0,
                ground.h - 24.0,
            );
            spawn_box(
                commands,
                stage,
                housing,
                Some(pal.panel),
                Some((1.5, pal.edge)),
                0.0,
            );
            spawn_text_centered(
                commands,
                stage,
                housing.cx(),
                housing.y + 8.0,
                housing.w - 8.0,
                "HOARD-ENGINE",
                11.0,
                true,
                pal.ink,
                fonts,
            );
            // The core: the Hoard's heart, breathing.
            let core = Rect::new(housing.cx() - 22.0, housing.y + 34.0, 44.0, 56.0);
            let core_entity = spawn_box(
                commands,
                stage,
                core,
                Some(Color::srgb_u8(120, 84, 96)),
                Some((2.0, pal.wax)),
                4.0,
            );
            commands
                .entity(core_entity)
                .insert(HoardNode { base: core });
            spawn_box(
                commands,
                stage,
                Rect::new(housing.cx() - 4.0, core.y + 24.0, 8.0, 8.0),
                Some(pal.wax),
                None,
                3.0,
            );
        }
        FoeState::Exposed => {
            let housing = Rect::new(
                ground.x + 12.0,
                ground.y + 12.0,
                ground.w - 24.0,
                ground.h - 24.0,
            );
            spawn_box(
                commands,
                stage,
                housing,
                Some(pal.panel),
                Some((1.5, pal.edge)),
                0.0,
            );
            // The seam, open: a bright line across the housing,
            // the two halves of the core parted around it.
            spawn_box(
                commands,
                stage,
                Rect::new(housing.x + 8.0, housing.cy() - 20.0, housing.w - 16.0, 30.0),
                Some(Color::srgb_u8(120, 84, 96)),
                Some((1.5, pal.wax)),
                4.0,
            );
            spawn_box(
                commands,
                stage,
                Rect::new(housing.x + 8.0, housing.cy() + 13.0, housing.w - 16.0, 30.0),
                Some(Color::srgb_u8(120, 84, 96)),
                Some((1.5, pal.wax)),
                4.0,
            );
            spawn_box(
                commands,
                stage,
                Rect::new(housing.x + 4.0, housing.cy() - 1.5, housing.w - 8.0, 3.0),
                Some(pal.accent),
                None,
                0.0,
            );
            spawn_text_centered(
                commands,
                stage,
                housing.cx(),
                housing.y + 8.0,
                housing.w - 8.0,
                "EXPOSED",
                11.0,
                true,
                pal.accent,
                fonts,
            );
        }
        FoeState::Fallen => {
            // Slumped open and stilled: a low, wide housing on
            // the ground, its core flat. No animation markers —
            // a fallen mechanism does not breathe.
            let housing = Rect::new(
                ground.x + 10.0,
                ground.y + ground.h - 54.0,
                ground.w - 20.0,
                42.0,
            );
            spawn_box(
                commands,
                stage,
                housing,
                Some(pal.floor_b),
                Some((1.5, pal.ink_dim)),
                0.0,
            );
            spawn_box(
                commands,
                stage,
                Rect::new(housing.x + 14.0, housing.y + 14.0, housing.w - 28.0, 14.0),
                Some(Color::srgb_u8(120, 84, 96)),
                None,
                3.0,
            );
            spawn_text_centered(
                commands,
                stage,
                ground.cx(),
                ground.y + 16.0,
                ground.w - 8.0,
                "FALLEN",
                11.0,
                true,
                pal.good,
                fonts,
            );
        }
    }
    build_inscription_stone(
        commands,
        stage,
        pal,
        fonts,
        spec.stone,
        "The Hoard's Inscription",
    );
    spawn_text(
        commands,
        stage,
        32.0,
        646.0,
        None,
        "The Borrowed Hoard — the audit chamber",
        12.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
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
fn build_stage_world(commands: &mut Commands, stage_box: Entity, pal: &Pal, room: Rect) -> Entity {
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
fn spawn_ground_shadow(
    commands: &mut Commands,
    world: Entity,
    ground: (f32, f32),
    width: f32,
    k: f32,
) {
    spawn_box(
        commands,
        world,
        Rect::new(ground.0 - width / 2.0, ground.1 - 5.0 * k, width, 11.0 * k),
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
#[allow(clippy::too_many_arguments)]
fn build_figure(
    commands: &mut Commands,
    world: Entity,
    room: Rect,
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
        // R3-S6: the shadow obeys the room's scale law (1.0
        // in flat rooms, as before).
        let (cell_w, _) = stage::sheet_cell_size(kind);
        let k = stage::depth_scale(room, ground.1);
        spawn_ground_shadow(commands, world, ground, cell_w * 0.92 * k, k);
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
    let room = stage::stage_room(game.screen);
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

/// The hub as a stage (R3-S6): one projected vault — the
/// rasterised set (floor, walls, door surrounds, the well),
/// then what moves or changes over it: door leaves, the
/// carved plaques, the camp at its true depth with the keeper
/// at her post, the delver, the dust. No UI text and no
/// parchment stand inside the room; the guide carries them.
fn build_stage_hub_room(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    art: &ArtAssets,
    spec: &SceneSpec,
    stage_box: Entity,
) {
    let room = stage::HUB_ROOM;
    let world = build_stage_world(commands, stage_box, pal, room);
    spawn_sheet_image(
        commands,
        world,
        Rect::new(0.0, 0.0, room.w, room.h),
        art.hub_backdrop.clone(),
        None,
        pal,
    );
    for door in &spec.doors {
        build_hub_door(commands, world, door, fonts);
    }
    build_hub_camp(commands, world, pal, art);
    build_figure(
        commands,
        world,
        room,
        FigureKind::Delver,
        FigureSlot::Delver,
        stage::delver_ground(game.player_px(), room).0,
        pal,
        art,
    );
    spawn_motes(commands, stage_box);
    build_stage_focus(commands, world, game, pal);
}

// ---------------------------------------------------------------------------
// The hub's vault (R3-S6): one projection, one light. The set
// is rasterised once at setup — a pure function of the
// projection constants and the core's door geometry, so it is
// identical on every run — and the builders above it shade
// their boxes by the same light, so leaf, plaque and stone
// agree with the wall they stand in.
// ---------------------------------------------------------------------------

/// World depth Z = HUB_FOCAL / s(y), in core units: the room
/// grid's 558 units of depth span the two lanes.
const HUB_FOCAL: f32 = 1500.0;
/// The light: one warm source at the camp stone, at its core
/// position, a little above the floor (core units).
const LAMP_X: f32 = 365.0;
const LAMP_GROUND_Y: f32 = 415.0;
const LAMP_H: f32 = 32.0;
/// The light's reach (core units) and strength, and the
/// ambient that lets the dark keep its shapes.
const LAMP_REACH: f32 = 230.0;
const LAMP_GAIN: f32 = 1.25;
const AMBIENT: f32 = 0.16;

/// Which surface of the vault a room-local point lies on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Surface {
    Floor,
    BackWall,
    LeftWall,
    RightWall,
}

/// A room-local point's surface and its world position:
/// (core x, depth Z, height above the floor in core units).
fn hub_point(lx: f32, ly: f32) -> (Surface, f32, f32, f32) {
    let cx = stage::HUB_ROOM.w / 2.0;
    let dx = lx - cx;
    let s_back = stage::hub_scale(stage::BACK_Y);
    if ly > stage::BACK_Y {
        let s = stage::hub_scale(ly);
        if dx.abs() <= stage::HUB_HALF * s {
            return (Surface::Floor, stage::CORE_CX + dx / s, HUB_FOCAL / s, 0.0);
        }
    } else if dx.abs() <= stage::HUB_HALF * s_back {
        return (
            Surface::BackWall,
            stage::CORE_CX + dx / s_back,
            HUB_FOCAL / s_back,
            (stage::BACK_Y - ly) / s_back,
        );
    }
    // A side wall: the wall plane x = ±HUB_HALF, seen at the
    // lateral scale that puts it under this pixel.
    let s = dx.abs() / stage::HUB_HALF;
    let floor_y = stage::HUB_VP_Y + s * (stage::FRONT_Y - stage::HUB_VP_Y) / stage::HUB_S_FRONT;
    let side = if dx < 0.0 {
        Surface::LeftWall
    } else {
        Surface::RightWall
    };
    (
        side,
        stage::CORE_CX + dx.signum() * stage::HUB_HALF,
        HUB_FOCAL / s,
        ((floor_y - ly) / s).max(0.0),
    )
}

/// The light at a world point: the lamp's falloff plus an
/// ambient, both fading with height above the floor, so the
/// vault rises into dark (D-1658: the figures are valued into
/// the scene's darkness, not set against a lit wall).
fn hub_light(x: f32, z: f32, h: f32) -> f32 {
    let lamp_z = HUB_FOCAL / stage::hub_scale(LAMP_GROUND_Y);
    let (dx, dz, dh) = (x - LAMP_X, z - lamp_z, h - LAMP_H);
    let d2 = dx * dx + dz * dz + dh * dh;
    let lamp = LAMP_GAIN / (1.0 + d2 / (LAMP_REACH * LAMP_REACH));
    (lamp + AMBIENT) * (0.35 + 0.65 * (-h / 220.0).exp())
}

/// The light at a room-local point (for shading the boxes the
/// builders lay over the raster).
fn hub_light_at(lx: f32, ly: f32) -> f32 {
    let (_, x, z, h) = hub_point(lx, ly);
    hub_light(x, z, h)
}

/// A colour lit by `light`: scaled toward black, warmed by the
/// lamp's share. Pure arithmetic — identical every run.
fn lit(rgb: (f32, f32, f32), light: f32) -> (f32, f32, f32) {
    let warm = (light - AMBIENT).clamp(0.0, 1.0);
    (
        (rgb.0 * light * (1.0 + 0.16 * warm)).clamp(0.0, 255.0),
        (rgb.1 * light * (1.0 + 0.02 * warm)).clamp(0.0, 255.0),
        (rgb.2 * light * (1.0 - 0.2 * warm)).clamp(0.0, 255.0),
    )
}

fn lit_color(rgb: (f32, f32, f32), light: f32) -> Color {
    let (r, g, b) = lit(rgb, light);
    Color::srgb_u8(r as u8, g as u8, b as u8)
}

/// A small fixed hash in [0, 1): the stones' tint and joint
/// stagger, never random.
fn hash01(a: i32, b: i32) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h % 1000) as f32 / 1000.0
}

/// How near a coordinate sits to a seam of period `period`,
/// in pixels, given `px_per_unit` pixels per world unit.
fn seam_px(v: f32, period: f32, px_per_unit: f32) -> f32 {
    let f = v.rem_euclid(period);
    f.min(period - f) * px_per_unit
}

/// Darkening for a seam `px` pixels away: a 1-pixel mortar
/// line.
fn seam_shade(px: f32) -> f32 {
    if px < 0.75 { 0.55 } else { 1.0 }
}

/// Ambient occlusion where two planes meet, `dist` core units
/// from the corner.
fn corner_shade(dist: f32) -> f32 {
    0.55 + 0.45 * (dist / 40.0).clamp(0.0, 1.0)
}

/// The stone of the vault, before light.
const WALL_RGB: (f32, f32, f32) = (124.0, 122.0, 128.0);
const FLAG_RGB: (f32, f32, f32) = (116.0, 106.0, 96.0);
const DRESSED_RGB: (f32, f32, f32) = (156.0, 150.0, 150.0);
const OPENING_RGB: (f32, f32, f32) = (22.0, 18.0, 16.0);
const WAX_RGB: (f32, f32, f32) = (176.0, 64.0, 44.0);
/// Door leaves: iron-bound timber, not parchment (C4).
const LEAF_RGB: (f32, f32, f32) = (86.0, 66.0, 50.0);
/// The camp fire's glow (its alpha is the glow pulse's).
const EMBER: Color = Color::srgb(0.95, 0.55, 0.22);
/// The carved plaques' slate and their lettering.
const PLAQUE_RGB: (f32, f32, f32) = (64.0, 62.0, 66.0);
const LETTERING: Color = Color::srgb_u8(232, 222, 200);

/// A hub door's frame in wall coordinates: (along, height)
/// half-width and height, in core units, for the back wall's
/// x axis or a side wall's z axis.
struct WallDoor {
    surface: Surface,
    /// Centre along the wall (core x on the back wall, depth Z
    /// on a side wall) and half-extent along it.
    centre: f32,
    half: f32,
    height: f32,
    wax: bool,
}

/// The hub's doors as wall openings, from the core's layout
/// (fixed: the hub's nine doors stand where `game::geom` says).
fn hub_wall_doors() -> Vec<WallDoor> {
    let mut doors = Vec::new();
    let back = |r: Rect| WallDoor {
        surface: Surface::BackWall,
        centre: r.cx(),
        half: stage::HUB_DOOR_W / stage::HUB_S_UNIT / 2.0,
        height: stage::HUB_DOOR_H / stage::HUB_S_UNIT,
        wax: false,
    };
    for i in 0..5 {
        doors.push(back(game::geom::door_chamber(i)));
    }
    doors.push(back(game::geom::door_floor4()));
    for (rect, surface) in [
        (game::geom::door_floor2(), Surface::LeftWall),
        (game::geom::door_foe(), Surface::RightWall),
    ] {
        let place = stage::hub_place(rect);
        let (far, near, h) = stage::hub_side_span(place);
        let (zf, zn) = (
            HUB_FOCAL / stage::hub_scale(far),
            HUB_FOCAL / stage::hub_scale(near),
        );
        doors.push(WallDoor {
            surface,
            centre: (zf + zn) / 2.0,
            half: (zf - zn) / 2.0,
            height: h / stage::HUB_S_UNIT,
            wax: surface == Surface::RightWall,
        });
    }
    doors
}

/// The stairwell's world extent: core x span and depth span.
fn well_extent() -> (f32, f32, f32, f32) {
    let r = game::geom::door_stairs();
    (
        r.x,
        r.x + r.w,
        HUB_FOCAL / stage::hub_scale(stage::WELL_Y1),
        HUB_FOCAL / stage::hub_scale(stage::WELL_Y0),
    )
}

/// One pixel of the vault, before light: its base colour and
/// any multiplier the architecture adds (mortar, corners,
/// openings). Openings return a fixed dark that light barely
/// reaches.
fn hub_texel(
    surface: Surface,
    x: f32,
    z: f32,
    h: f32,
    doors: &[WallDoor],
) -> ((f32, f32, f32), f32) {
    let s = HUB_FOCAL / z;
    let half = stage::HUB_HALF;
    match surface {
        Surface::Floor => {
            let (wx0, wx1, wz0, wz1) = well_extent();
            if x >= wx0 && x <= wx1 && z >= wz0 && z <= wz1 {
                // The well: a kerb, then treads and risers
                // falling away toward the viewer, each step
                // deeper and darker.
                let kerb = 8.0;
                if x - wx0 < kerb || wx1 - x < kerb || wz1 - z < kerb {
                    return (DRESSED_RGB, 0.95);
                }
                let step = ((wz1 - kerb - z) / 13.0).floor();
                let riser = (wz1 - kerb - z).rem_euclid(13.0) > 9.0;
                let deep = 0.78_f32.powf(step + 1.0);
                return (FLAG_RGB, deep * if riser { 0.6 } else { 1.0 });
            }
            // Flagstones: rows of 58 along Z, joints every 90
            // along x with a per-row stagger, a fixed tint per
            // stone; mortar lines a pixel wide on screen.
            let row = (z / 58.0).floor() as i32;
            let off = hash01(row, 7) * 90.0;
            let col = ((x + off) / 90.0).floor() as i32;
            let px_per_z =
                s * s / (HUB_FOCAL * stage::HUB_S_FRONT / (stage::FRONT_Y - stage::HUB_VP_Y));
            let mortar =
                seam_shade(seam_px(z, 58.0, px_per_z)) * seam_shade(seam_px(x + off, 90.0, s));
            let tint = 0.9 + 0.16 * hash01(row, col);
            let wall_dist = (half - (x - stage::CORE_CX).abs())
                .min(HUB_FOCAL / stage::hub_scale(stage::BACK_Y) - z);
            (FLAG_RGB, mortar * tint * corner_shade(wall_dist))
        }
        _ => {
            let along = if surface == Surface::BackWall { x } else { z };
            let px_along = if surface == Surface::BackWall {
                s
            } else {
                half * s * s / HUB_FOCAL
            };
            for door in doors.iter().filter(|d| d.surface == surface) {
                let d_along = (along - door.centre).abs();
                if d_along <= door.half && h <= door.height {
                    let frame = 9.0_f32.min(door.half * 0.3);
                    let inner = d_along <= door.half - frame && h <= door.height - frame;
                    if inner {
                        return (OPENING_RGB, 1.0);
                    }
                    if door.wax && (door.half - d_along < 3.0 || door.height - h < 3.0) {
                        return (WAX_RGB, 1.2);
                    }
                    // Dressed stone; the lintel's soffit a
                    // shade under, the jambs' inner edges too.
                    let soffit = if h > door.height - frame { 0.82 } else { 1.0 };
                    return (DRESSED_RGB, soffit);
                }
            }
            // Ashlar: courses of 30, blocks of 72 with a
            // per-course stagger; corners occluded.
            let course = (h / 30.0).floor() as i32;
            let off = hash01(course, 3) * 72.0;
            let block = ((along + off) / 72.0).floor() as i32;
            let mortar =
                seam_shade(seam_px(h, 30.0, s)) * seam_shade(seam_px(along + off, 72.0, px_along));
            let tint = 0.9 + 0.14 * hash01(course + 101, block);
            let corner = if surface == Surface::BackWall {
                half - (x - stage::CORE_CX).abs()
            } else {
                HUB_FOCAL / stage::hub_scale(stage::BACK_Y) - z
            };
            let side = if surface == Surface::BackWall {
                1.0
            } else {
                0.9
            };
            (
                WALL_RGB,
                mortar * tint * side * corner_shade(corner) * corner_shade(h),
            )
        }
    }
}

/// The hub's vault, rasterised: (width, height, sRGB RGBA8).
/// One pixel per room unit. Pure: the same bytes every run.
pub(crate) fn hub_backdrop_raster() -> (u32, u32, Vec<u8>) {
    let (w, h) = (stage::HUB_ROOM.w as u32, stage::HUB_ROOM.h as u32);
    let doors = hub_wall_doors();
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for py in 0..h {
        for px in 0..w {
            let (lx, ly) = (px as f32 + 0.5, py as f32 + 0.5);
            let (surface, x, z, hh) = hub_point(lx, ly);
            let (base, mul) = hub_texel(surface, x, z, hh, &doors);
            let light = if base == OPENING_RGB {
                0.6 * hub_light(x, z, hh).min(1.0)
            } else {
                hub_light(x, z, hh)
            };
            let (r, g, b) = lit((base.0 * mul, base.1 * mul, base.2 * mul), light);
            rgba.extend_from_slice(&[r as u8, g as u8, b as u8, 255]);
        }
    }
    (w, h, rgba)
}

/// The hub's vault as a Bevy image (built once at setup).
pub(crate) fn hub_backdrop_image() -> Image {
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    let (w, h, rgba) = hub_backdrop_raster();
    Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// A plaque's state-tag colour: the seal's tones, lifted for
/// lettering on dark slate.
fn plaque_tone(tone: Tone) -> Color {
    match tone {
        Tone::Good => Color::srgb_u8(150, 206, 128),
        Tone::Accent => Color::srgb_u8(232, 184, 96),
        Tone::Bad => Color::srgb_u8(236, 128, 106),
        Tone::Wax => Color::srgb_u8(236, 132, 100),
        Tone::Dim => Color::srgb_u8(176, 170, 162),
    }
}

/// A carved plaque: a slate tablet lit where it hangs, the
/// door's title and its state tag in light lettering.
fn spawn_plaque(
    commands: &mut Commands,
    world: Entity,
    cx: f32,
    top: f32,
    width: f32,
    door: &DoorSpec,
    fonts: &Fonts,
) {
    let h = if door.tag.is_some() { 34.0 } else { 20.0 };
    let rect = Rect::new(cx - width / 2.0, top, width, h);
    let light = hub_light_at(cx, top + h / 2.0).max(0.45);
    spawn_box(
        commands,
        world,
        rect,
        Some(lit_color(PLAQUE_RGB, light)),
        Some((1.0, lit_color(DRESSED_RGB, light))),
        2.0,
    );
    spawn_text_centered(
        commands,
        world,
        cx,
        top + 3.0,
        width - 6.0,
        &door.title,
        10.5,
        true,
        LETTERING,
        fonts,
    );
    if let Some((tag, tone)) = &door.tag {
        spawn_text_centered(
            commands,
            world,
            cx,
            top + 18.0,
            width - 6.0,
            tag,
            9.5,
            true,
            plaque_tone(*tone),
            fonts,
        );
    }
}

/// The iron of chains and seal furniture, before light.
const IRON_RGB: (f32, f32, f32) = (112.0, 118.0, 128.0);
/// Wax pressed deep: a seal's inner ring.
const WAX_DEEP_RGB: (f32, f32, f32) = (122.0, 42.0, 28.0);

/// One paint a boundary span can wear, resolved under the hub
/// light at draw time.
#[derive(Clone, Copy, PartialEq)]
enum BoundaryPaint {
    Iron,
    Wax,
    WaxDeep,
    Stone,
    StoneDark,
    Gauze,
}

fn boundary_paint_rgb(paint: BoundaryPaint) -> (f32, f32, f32) {
    match paint {
        BoundaryPaint::Iron => IRON_RGB,
        BoundaryPaint::Wax => WAX_RGB,
        BoundaryPaint::WaxDeep => WAX_DEEP_RGB,
        BoundaryPaint::Stone => DRESSED_RGB,
        BoundaryPaint::StoneDark => WALL_RGB,
        BoundaryPaint::Gauze => (226.0, 230.0, 234.0),
    }
}

/// The vertical spans (door-local v, 0 at the leaf's top) one
/// boundary lays down at horizontal position u (0..1 across the
/// leaf). Both door placements rasterize through this: flat
/// leaves by columns, side-wall leaves by their slices — so a
/// boundary reads the same on every wall.
fn boundary_spans(boundary: &Boundary, u: f32) -> Vec<(f32, f32, BoundaryPaint)> {
    let mut spans = Vec::new();
    match boundary {
        Boundary::Chain(_) => {
            // Alternating links: full-height links and pinched
            // links across the band.
            let link = (u * 9.0) as i32;
            if link % 2 == 0 {
                spans.push((0.44, 0.56, BoundaryPaint::Iron));
            } else {
                spans.push((0.465, 0.535, BoundaryPaint::Iron));
            }
        }
        Boundary::Ward(count) => {
            let n = (*count).max(1) as f32;
            for k in 0..*count {
                let cu = (k as f32 + 0.5) / n;
                let ru = 0.34 / n;
                let du = (u - cu) / ru;
                if du.abs() < 1.0 {
                    let half = 0.17 * (1.0 - du * du).sqrt();
                    spans.push((0.5 - half, 0.5 + half, BoundaryPaint::Wax));
                    if du.abs() < 0.45 {
                        spans.push((0.5 - half * 0.5, 0.5 + half * 0.5, BoundaryPaint::WaxDeep));
                    }
                }
            }
        }
        Boundary::Seals { lit, .. } => {
            let n = lit.len().max(1) as f32;
            for (k, is_lit) in lit.iter().enumerate() {
                let a = (k as f32 + 0.12) / n;
                let b = (k as f32 + 0.88) / n;
                if (a..=b).contains(&u) {
                    if *is_lit {
                        // A lit clause's seal stands split.
                        spans.push((0.40, 0.4875, BoundaryPaint::Stone));
                        spans.push((0.5125, 0.60, BoundaryPaint::Stone));
                    } else {
                        spans.push((0.40, 0.60, BoundaryPaint::Stone));
                        let mid = (a + b) / 2.0;
                        if (u - mid).abs() < (b - a) * 0.2 {
                            spans.push((0.465, 0.535, BoundaryPaint::Wax));
                        }
                    }
                }
            }
        }
        Boundary::Slab(_) => {
            spans.push((0.80, 1.0, BoundaryPaint::Stone));
            spans.push((0.80, 0.835, BoundaryPaint::StoneDark));
        }
        // The named-material boundaries are panel-hub doors —
        // the scene hub never wears them — but the chart and
        // guide minis share this rasterizer, so they carry
        // simplified spans: gauze as hanging strips, the heart
        // as a wax mass over its chamber ticks, the loom as
        // warp stripes behind a shuttle bar.
        Boundary::Gauze => {
            spans.push((0.12, 0.26, BoundaryPaint::Gauze));
            spans.push((0.36, 0.50, BoundaryPaint::Gauze));
            spans.push((0.60, 0.74, BoundaryPaint::Gauze));
        }
        Boundary::Heart(ticks) => {
            if (0.35..=0.65).contains(&u) {
                spans.push((0.10, 0.44, BoundaryPaint::Wax));
            }
            for (k, repaired) in ticks.iter().enumerate() {
                let a = 0.14 + k as f32 * 0.26;
                let b = a + 0.18;
                if (a..=b).contains(&u) {
                    if *repaired {
                        spans.push((0.58, 0.88, BoundaryPaint::Stone));
                    } else {
                        spans.push((0.58, 0.65, BoundaryPaint::Stone));
                        spans.push((0.81, 0.88, BoundaryPaint::Stone));
                    }
                }
            }
        }
        Boundary::LoomWarp => {
            if (u * 14.0) as i32 % 2 == 0 {
                spans.push((0.08, 0.92, BoundaryPaint::Iron));
            }
            spans.push((0.46, 0.54, BoundaryPaint::StoneDark));
        }
    }
    spans
}

/// A boundary's medallion: the plaque-slated square that names
/// what holds the way — the predecessor chamber's numeral on a
/// chain, the required floor's numeral on a slab.
fn draw_boundary_medallions(
    commands: &mut Commands,
    world: Entity,
    rect: Rect,
    boundary: &[Boundary],
    fonts: &Fonts,
    size: f32,
) {
    let light = hub_light_at(rect.cx(), rect.cy()).max(0.45);
    for b in boundary {
        let (numeral, cy) = match b {
            Boundary::Chain(n) => (n.to_string(), rect.cy()),
            Boundary::Slab(n) => (n.to_string(), rect.y + rect.h * 0.90),
            _ => continue,
        };
        let m = Rect::new(rect.cx() - size / 2.0, cy - size / 2.0, size, size);
        spawn_box(
            commands,
            world,
            m,
            Some(lit_color(PLAQUE_RGB, light)),
            Some((1.0, lit_color(DRESSED_RGB, light))),
            2.0,
        );
        spawn_text_centered(
            commands,
            world,
            rect.cx(),
            cy - size * 0.32,
            size,
            &numeral,
            size * 0.62,
            true,
            LETTERING,
            fonts,
        );
    }
}

/// A miniature boundary for text-adjacent surfaces — the
/// Guide's ways-on rows and the Ferronia chart's squares: the
/// same (u, v) shapes at 16 columns, no medallions (the row's
/// own words name the place; the form alone carries the bar).
pub(crate) fn draw_boundary_mini(
    commands: &mut Commands,
    world: Entity,
    rect: Rect,
    boundary: &[Boundary],
) {
    if boundary.is_empty() {
        return;
    }
    const COLS: usize = 16;
    for i in 0..COLS {
        let u = (i as f32 + 0.5) / COLS as f32;
        let x0 = rect.x + rect.w * i as f32 / COLS as f32;
        let x1 = rect.x + rect.w * (i + 1) as f32 / COLS as f32;
        for b in boundary {
            for (v0, v1, paint) in boundary_spans(b, u) {
                spawn_box(
                    commands,
                    world,
                    Rect::new(x0, rect.y + rect.h * v0, x1 - x0 + 0.6, rect.h * (v1 - v0)),
                    Some(lit_color(boundary_paint_rgb(paint), 1.0)),
                    None,
                    0.0,
                );
            }
        }
    }
}

/// A barred door's boundary over a flat leaf or hatch: the
/// (u, v) rasterizer at 28 columns, then its medallions.
fn draw_boundary_flat(
    commands: &mut Commands,
    world: Entity,
    rect: Rect,
    boundary: &[Boundary],
    fonts: &Fonts,
) {
    if boundary.is_empty() {
        return;
    }
    let light = hub_light_at(rect.cx(), rect.cy()).max(0.45);
    const COLS: usize = 28;
    for i in 0..COLS {
        let u = (i as f32 + 0.5) / COLS as f32;
        let x0 = rect.x + rect.w * i as f32 / COLS as f32;
        let x1 = rect.x + rect.w * (i + 1) as f32 / COLS as f32;
        for b in boundary {
            for (v0, v1, paint) in boundary_spans(b, u) {
                spawn_box(
                    commands,
                    world,
                    Rect::new(x0, rect.y + rect.h * v0, x1 - x0 + 0.6, rect.h * (v1 - v0)),
                    Some(lit_color(boundary_paint_rgb(paint), light)),
                    None,
                    0.0,
                );
            }
        }
    }
    draw_boundary_medallions(commands, world, rect, boundary, fonts, 24.0);
}

/// One leaf slab: a door-leaf node over `rect`, the animation
/// layer's portcullis (top pinned, rising as the door opens).
fn spawn_leaf(commands: &mut Commands, world: Entity, key: DoorKey, rect: Rect) {
    let light = hub_light_at(rect.cx(), rect.cy());
    let leaf = spawn_box(
        commands,
        world,
        rect,
        Some(lit_color(LEAF_RGB, light)),
        None,
        0.0,
    );
    commands
        .entity(leaf)
        .insert(DoorLeafNode { key, base: rect });
}

/// One hub door over the raster: its leaf (or leaves) and its
/// plaque, placed by the projection (`stage::doorway_rect`
/// gives the same rect the hit map inverts).
fn build_hub_door(commands: &mut Commands, world: Entity, door: &DoorSpec, fonts: &Fonts) {
    let room = stage::HUB_ROOM;
    let frame = stage::doorway_rect(door.rect, room);
    match stage::hub_place(door.rect) {
        stage::HubPlace::BackWall => {
            let k = stage::depth_scale(room, stage::BACK_Y);
            let inset = 9.0 * k * stage::HUB_S_UNIT;
            let leaf = Rect::new(
                frame.x + inset,
                frame.y + inset,
                frame.w - 2.0 * inset,
                stage::BACK_Y - frame.y - inset,
            );
            spawn_leaf(commands, world, door.key, leaf);
            spawn_plaque(
                commands,
                world,
                frame.cx(),
                frame.y - 40.0,
                frame.w + 18.0,
                door,
                fonts,
            );
            draw_boundary_flat(commands, world, leaf, &door.boundary, fonts);
        }
        stage::HubPlace::Well => {
            // The hatch over the stairwell: an iron plate on
            // the well's inner span, sliding back as the way
            // down opens.
            let x0 = stage::project_x(room, door.rect.x, stage::WELL_Y0) + 10.0;
            let x1 = stage::project_x(room, door.rect.x + door.rect.w, stage::WELL_Y1) - 10.0;
            let hatch = Rect::new(
                x0,
                stage::WELL_Y0 + 10.0,
                x1 - x0,
                stage::WELL_Y1 - stage::WELL_Y0 - 10.0,
            );
            spawn_leaf(commands, world, door.key, hatch);
            spawn_plaque(
                commands,
                world,
                frame.cx() + 20.0,
                stage::WELL_Y0 - 40.0,
                118.0,
                door,
                fonts,
            );
            draw_boundary_flat(commands, world, hatch, &door.boundary, fonts);
        }
        place => {
            // A side-wall door, foreshortened: its leaf as
            // vertical slices, each the opening's height at
            // that depth, so the slab is a true trapezoid and
            // still rises as one.
            let left = place == stage::HubPlace::LeftWall;
            let (far, near, h) = stage::hub_side_span(place);
            const SLICES: usize = 24;
            let zf = HUB_FOCAL / stage::hub_scale(far);
            let zn = HUB_FOCAL / stage::hub_scale(near);
            let frame_z = 9.0_f32.min((zf - zn) * 0.15);
            let (za, zb) = (zn + frame_z, zf - frame_z);
            let height = h / stage::HUB_S_UNIT - 9.0;
            let mut mid_rect = Rect::new(0.0, 0.0, 0.0, 0.0);
            for i in 0..SLICES {
                let z0 = za + (zb - za) * i as f32 / SLICES as f32;
                let z1 = za + (zb - za) * (i + 1) as f32 / SLICES as f32;
                let (s0, s1) = (HUB_FOCAL / z0, HUB_FOCAL / z1);
                let x0 = room.w / 2.0 + (if left { -1.0 } else { 1.0 }) * stage::HUB_HALF * s0;
                let x1 = room.w / 2.0 + (if left { -1.0 } else { 1.0 }) * stage::HUB_HALF * s1;
                let s_mid = (s0 + s1) / 2.0;
                let ground = stage::HUB_VP_Y
                    + s_mid * (stage::FRONT_Y - stage::HUB_VP_Y) / stage::HUB_S_FRONT;
                let top = ground - height * s_mid;
                let rect = Rect::new(x0.min(x1), top, (x1 - x0).abs() + 0.6, ground - top);
                spawn_leaf(commands, world, door.key, rect);
                if i == SLICES / 2 {
                    mid_rect = rect;
                }
                // The boundary rasterized per slice, in the
                // same (u, v) door space as the flat leaves.
                if !door.boundary.is_empty() {
                    let u = (i as f32 + 0.5) / SLICES as f32;
                    let light = hub_light_at(rect.cx(), rect.cy()).max(0.45);
                    for b in &door.boundary {
                        for (v0, v1, paint) in boundary_spans(b, u) {
                            spawn_box(
                                commands,
                                world,
                                Rect::new(
                                    rect.x,
                                    top + (ground - top) * v0,
                                    rect.w,
                                    (ground - top) * (v1 - v0),
                                ),
                                Some(lit_color(boundary_paint_rgb(paint), light)),
                                None,
                                0.0,
                            );
                        }
                    }
                }
            }
            if !door.boundary.is_empty() {
                let size = (mid_rect.h * 0.2).clamp(14.0, 26.0);
                draw_boundary_medallions(commands, world, mid_rect, &door.boundary, fonts, size);
            }
            let width = if door.wax_edge { 150.0 } else { 118.0 };
            let cx = (frame.cx()).clamp(width / 2.0 + 6.0, room.w - width / 2.0 - 6.0);
            spawn_plaque(commands, world, cx, frame.y - 42.0, width, door, fonts);
        }
    }
}

/// The camp at its true depth (R3-S6, C6): the halo's pulse,
/// the keeper at her post west of it, the stone on its step —
/// all at the projection's scale on the stone's ground line,
/// lit by the light they hold.
fn build_hub_camp(commands: &mut Commands, world: Entity, pal: &Pal, art: &ArtAssets) {
    let room = stage::HUB_ROOM;
    let (sx, sy) = stage::stone_ground(room);
    let k = stage::depth_scale(room, sy);
    // The camp's glow is fire, not the UI's wax (C4: no UI
    // material inside the room — the R3-S6 capture showed
    // `pal.wax` reading as a pale pill at the lamp's peak).
    let halo = spawn_box(
        commands,
        world,
        Rect::new(sx - 62.0 * k, sy - 26.0 * k, 124.0 * k, 40.0 * k),
        Some(EMBER),
        None,
        10.0 * k,
    );
    commands.entity(halo).insert(GlowPulse {
        phase: 0,
        color: EMBER,
    });
    build_figure(
        commands,
        world,
        room,
        FigureKind::Keeper,
        FigureSlot::Keeper,
        stage::keeper_ground(room),
        pal,
        art,
    );
    // Capped below the lamp's peak so the stone sits in the
    // pool instead of out-shining it.
    let light = hub_light_at(sx, sy - 4.0).min(0.85);
    spawn_box(
        commands,
        world,
        Rect::new(sx - 70.0 * k, sy + 12.0 * k, 140.0 * k, 10.0 * k),
        Some(lit_color(DRESSED_RGB, light * 0.8)),
        None,
        0.0,
    );
    spawn_box(
        commands,
        world,
        Rect::new(sx - 55.0 * k, sy - 14.0 * k, 110.0 * k, 28.0 * k),
        Some(lit_color(DRESSED_RGB, light)),
        Some((2.0, lit_color(WALL_RGB, light * 0.5))),
        13.0 * k,
    );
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
    let world = build_stage_world(commands, stage_box, pal, game::rects::ROOM);
    build_stage_base(commands, world, pal);
    build_stage_mechanism(commands, world, pal, fonts, spec);
    let (mx, my) = stage::mechanism_ground(game::rects::ROOM);
    build_figure(
        commands,
        world,
        game::rects::ROOM,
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
        game::rects::ROOM,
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
    let world = build_stage_world(commands, stage_box, pal, game::rects::ROOM);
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
        game::rects::ROOM,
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
        game::rects::ROOM,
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
    /// the third door wearing its chain — the predecessor's
    /// numeral, no state word.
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
        assert!(door0.boundary.is_empty());
        let door2 = spec
            .doors
            .iter()
            .find(|d| d.el == El::DoorChamber(2))
            .expect("chamber 3 door");
        assert_eq!(door2.tag, None);
        assert_eq!(door2.boundary, vec![Boundary::Chain(2)]);
    }

    /// Adversarial: with no clause lit, the stairs wear all
    /// three clause seals unlit and no state word — the
    /// boundary follows the clauses, never a hardcoded face.
    #[test]
    fn stairs_tag_follows_the_clauses() {
        let spec = compose(&hub_game());
        let stairs = spec
            .doors
            .iter()
            .find(|d| d.el == El::DoorStairs)
            .expect("stairs door");
        assert_eq!(stairs.tag, None);
        assert_eq!(
            stairs.boundary,
            vec![Boundary::Seals {
                lit: vec![false, false, false],
                tally: None
            }]
        );
    }

    /// Adversarial: the Floor 2 door's ward counts standing
    /// wardens only — the Hoard fallen, the boundary is gone
    /// and the OPEN tag returns.
    #[test]
    fn floor2_door_wears_the_hoards_ward_until_it_falls() {
        let mut game = hub_game();
        let spec = compose(&game);
        let door = spec
            .doors
            .iter()
            .find(|d| d.el == El::DoorFloor2)
            .expect("floor 2 door");
        assert_eq!(door.tag, None);
        assert_eq!(door.boundary, vec![Boundary::Ward(1)]);
        game.expedition.foe.state = FoeState::Fallen;
        let spec = compose(&game);
        let door = spec
            .doors
            .iter()
            .find(|d| d.el == El::DoorFloor2)
            .expect("floor 2 door");
        assert_eq!(door.tag, Some(("OPEN".to_string(), Tone::Good)));
        assert!(door.boundary.is_empty());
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
        let room = stage::stage_room(game.screen);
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

    // ------------------------------------------------------------
    // R3-S6: the projected vault and the guide.
    // ------------------------------------------------------------

    fn luma(rgba: &[u8], w: u32, x: u32, y: u32) -> f32 {
        let i = ((y * w + x) * 4) as usize;
        0.2126 * rgba[i] as f32 + 0.7152 * rgba[i + 1] as f32 + 0.0722 * rgba[i + 2] as f32
    }

    /// Validation: the vault raster is the hub room's size and
    /// byte-identical across runs (twin-render discipline).
    #[test]
    fn hub_raster_is_deterministic_and_room_sized() {
        let (w, h, a) = hub_backdrop_raster();
        assert_eq!((w, h), (1248, 588));
        assert_eq!(a.len(), (w * h * 4) as usize);
        let (_, _, b) = hub_backdrop_raster();
        assert!(a == b, "two rasterisations differ");
    }

    /// Validation: one light lives in the room — the floor by
    /// the camp stone is brighter than the floor at the far
    /// corners and the near edge, and the back wall darkens
    /// upward (the vault rises into dark).
    #[test]
    fn hub_light_lives_at_the_camp_stone() {
        let (w, _, a) = hub_backdrop_raster();
        let (sx, sy) = stage::stone_ground(stage::HUB_ROOM);
        let pool = luma(&a, w, sx as u32, sy as u32 + 30);
        let near_left = luma(&a, w, 40, 586);
        let far_right = luma(&a, w, 990, 330);
        assert!(pool > near_left * 1.8, "pool {pool} vs near {near_left}");
        assert!(pool > far_right * 1.5, "pool {pool} vs far {far_right}");
        // Mean over back-wall stone only (doorway openings
        // excluded: the room's centre line is Chamber 3's
        // opening, which a single pixel sample would read).
        let doors = hub_wall_doors();
        let wall_band = |y0: u32, y1: u32| {
            let (mut sum, mut n) = (0.0_f32, 0_u32);
            for y in y0..y1 {
                for x in 0..w {
                    let (surface, cx, z, hh) = hub_point(x as f32 + 0.5, y as f32 + 0.5);
                    if surface != Surface::BackWall {
                        continue;
                    }
                    if hub_texel(surface, cx, z, hh, &doors).0 == OPENING_RGB {
                        continue;
                    }
                    sum += luma(&a, w, x, y);
                    n += 1;
                }
            }
            assert!(n > 500, "band {y0}..{y1} holds only {n} wall pixels");
            sum / n as f32
        };
        let wall_low = wall_band(290, 310);
        let wall_high = wall_band(4, 24);
        assert!(
            wall_low > wall_high * 1.5,
            "wall {wall_low} vs high {wall_high}"
        );
    }

    /// Adversarial (C4/C5): nothing inside the room is the UI's
    /// parchment value — R3-S5's door leaves sat at L 232.4,
    /// the panel's value. The vault is low-key everywhere.
    #[test]
    fn hub_raster_holds_no_parchment() {
        let (w, h, a) = hub_backdrop_raster();
        let mut max = 0.0_f32;
        for y in 0..h {
            for x in 0..w {
                max = max.max(luma(&a, w, x, y));
            }
        }
        assert!(
            max < 200.0,
            "brightest vault pixel {max} reads as parchment"
        );
    }

    /// Adversarial: every back-wall door's opening is darker
    /// than its stone surround — an opening, not a card.
    #[test]
    fn hub_openings_are_dark() {
        let (w, _, a) = hub_backdrop_raster();
        let room = stage::HUB_ROOM;
        for i in 0..5 {
            let r = stage::doorway_rect(game::geom::door_chamber(i), room);
            let inner = luma(&a, w, r.cx() as u32, (r.y + r.h * 0.6) as u32);
            let jamb = luma(&a, w, (r.x + 2.0) as u32, (r.y + r.h * 0.6) as u32);
            assert!(
                inner * 2.0 < jamb,
                "door {i}: opening {inner} vs jamb {jamb}"
            );
        }
    }

    /// Validation (D-1672): the guide carries everything the
    /// standing panel said — title, keeper line, all five
    /// chambers, the Hoard, every stairs clause, the chart
    /// status — and the words that left the room's surfaces.
    #[test]
    fn guide_carries_the_whole_panel() {
        // Judged with the Guide OPEN, as the player sees it: the
        // R3-S6 capture showed "THE WAYS ON" empty because the
        // open overlay hides the hub's doors from `game::layout`.
        let mut game = hub_game();
        game.activate(El::TabMenu);
        assert_eq!(game.overlay, game::Overlay::Menu);
        let texts: Vec<String> = guide_texts(&game).into_iter().map(|t| t.text).collect();
        let has = |want: &str| texts.iter().any(|t| t.contains(want));
        assert!(has("The Lending Vaults"));
        assert!(has("Keeper: the Oathwarden · Domain 1 — Ownership"));
        for (i, meta) in content::CHAMBERS.iter().enumerate() {
            assert!(
                has(&format!("Chamber {} — {}", i + 1, meta.name)),
                "chamber {i}"
            );
        }
        assert!(has("The Borrowed Hoard — FOE"));
        assert!(has("THE STAIRS GATE"));
        for (_, clause) in game.expedition.stairs_clauses() {
            assert!(has(&format!("[unlit] {clause}")), "clause {clause}");
        }
        assert!(has("THE FERRONIA CHART — FLOOR 1"));
        assert!(has("UNCHARTED"));
        assert!(has(dressing(1).caption));
        assert!(has("The Stairs — to Stratum II"));
        assert!(has(&format!("Floor 2 — {}", content::FLOOR2_NAME)));
        assert!(has(&format!("Floor 4 — {}", content::FLOOR4_NAME)));
    }

    /// Adversarial: the guide follows state, not a frozen face —
    /// a repaired chamber turns its mark Good, a facet shows its
    /// tag, a fallen FOE fills its line and the chart's status.
    #[test]
    fn guide_follows_state() {
        let mut game = hub_game();
        game.expedition.chambers[0].state = ChamberState::Repaired;
        game.expedition.chambers[1].facet = true;
        let texts = guide_texts(&game);
        let mark_row = texts
            .iter()
            .find(|t| t.text == "■")
            .expect("a repaired chamber shows the filled mark");
        assert_eq!(mark_row.ink, GuideInk::Good);
        assert!(texts.iter().any(|t| t.text == "facet" && t.right));
        assert!(texts.iter().any(|t| t.text == "CHARTING (1/5)"));
        assert!(!texts.iter().any(|t| t.text == "UNCHARTED"));
    }
}
