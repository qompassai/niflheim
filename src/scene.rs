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
//! One derivation worth naming: `Game::cell_blocked` is private,
//! so the floor plan is derived the way the TUI derives its
//! room — an element stands where its layout rect puts it — and
//! the north row is drawn as the room's wall architecture, the
//! band the chamber doors stand in (design §0). No core data is
//! widened and no level is hand-authored: move a door in the
//! core and the scene moves it too.

use bevy::prelude::*;

use crate::anim::{DoorKey, DoorLeafNode, GlowPulse, HoardNode, MOTE_COUNT, MoteNode, SwayNode};
use crate::content;
use crate::game::{self, El, Game, ReadingKind, Rect};
use crate::shell::{
    ArtAssets, Fonts, Pal, build_bottom, build_header, build_panel_header, spawn_box, spawn_button,
    spawn_plate, spawn_text, spawn_text_centered, spawn_text_right,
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
        let mote = spawn_box(
            commands,
            stage,
            Rect::new(32.0, 92.0, 4.0, 4.0),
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
    build_header(commands, game, pal, fonts, stage);
    build_room(commands, pal, fonts, art, &spec, stage);
    build_margin(commands, game, pal, fonts, &spec, stage);
    build_bottom(commands, game, pal, fonts, stage);
}

/// The room itself: floor plan, the north wall and its mural,
/// the doors standing at their core rects, the camp stone with
/// its keeper, and the caption along the south edge.
fn build_room(
    commands: &mut Commands,
    pal: &Pal,
    fonts: &Fonts,
    art: &ArtAssets,
    spec: &SceneSpec,
    stage: Entity,
) {
    build_room_base(commands, pal, stage);
    // The mural: canon N2b (D-841), the stratum's back plate,
    // hung on the north wall below the door row at its native
    // 5:4, above the camp stone.
    spawn_plate(
        commands,
        stage,
        Rect::new(286.0, 160.0, 220.0, 176.0),
        art.vista.clone(),
        pal,
    );
    spawn_motes(commands, stage);
    for door in &spec.doors {
        build_door(commands, stage, door, pal, fonts);
    }
    build_camp(commands, stage, spec, pal, fonts);
    spawn_text(
        commands,
        stage,
        32.0,
        646.0,
        None,
        spec.dressing.caption,
        12.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
}

/// One door standing in the room: a recessed slab with its
/// title and name inscribed, and its state tag — inside the
/// slab for the tall standing stones, beneath it for the
/// chamber doors along the wall.
fn build_door(commands: &mut Commands, stage: Entity, door: &DoorSpec, pal: &Pal, fonts: &Fonts) {
    let rect = door.rect;
    let edge = if door.wax_edge {
        (2.5, pal.wax)
    } else {
        (2.0, pal.edge)
    };
    spawn_box(commands, stage, rect, Some(pal.card), Some(edge), 0.0);
    let recess = Rect::new(rect.x + 6.0, rect.y + 6.0, rect.w - 12.0, rect.h - 12.0);
    spawn_box(commands, stage, recess, Some(pal.floor_b), None, 0.0);
    // The leaf: the slab standing in the doorway while the
    // door is shut. The animation layer raises and lowers it
    // as the door's state turns; the inscriptions are drawn
    // after it, so they ride on its face.
    let leaf = spawn_box(commands, stage, recess, Some(pal.panel), None, 0.0);
    commands.entity(leaf).insert(DoorLeafNode {
        key: door.key,
        base: recess,
    });
    if rect.h > 100.0 {
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 26.0,
            rect.w - 8.0,
            &door.title,
            14.0,
            true,
            pal.ink,
            fonts,
        );
        if !door.sub.is_empty() {
            spawn_text_centered(
                commands,
                stage,
                rect.cx(),
                rect.y + 48.0,
                rect.w - 16.0,
                &door.sub,
                11.0,
                false,
                pal.ink,
                fonts,
            );
        }
        if let Some((tag, tone)) = &door.tag {
            spawn_text_centered(
                commands,
                stage,
                rect.cx(),
                rect.y + 82.0,
                rect.w,
                tag,
                12.0,
                true,
                tone.color(pal),
                fonts,
            );
        }
    } else {
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 6.0,
            rect.w,
            &door.title,
            10.5,
            true,
            pal.ink,
            fonts,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 24.0,
            rect.w - 8.0,
            &door.sub,
            10.5,
            false,
            pal.ink,
            fonts,
        );
        if let Some((tag, tone)) = &door.tag {
            spawn_text_centered(
                commands,
                stage,
                rect.cx(),
                rect.y + 64.0,
                rect.w,
                tag,
                10.5,
                true,
                tone.color(pal),
                fonts,
            );
        }
    }
}

/// The camp stone and its keeper: a round dais on the floor,
/// the keeper standing at its north edge — a hooded figure
/// drawn from boxes, a code-drawn placeholder whose canon art
/// is the dialogue bust (N1a serves faces, not field figures).
fn build_camp(commands: &mut Commands, stage: Entity, spec: &SceneSpec, pal: &Pal, fonts: &Fonts) {
    let stone = spec.camp;
    let cx = stone.cx();
    // The stone's glow: a halo the animation layer pulses.
    let halo = spawn_box(
        commands,
        stage,
        Rect::new(stone.x - 7.0, stone.y - 7.0, stone.w + 14.0, stone.h + 14.0),
        Some(pal.wax),
        None,
        8.0,
    );
    commands.entity(halo).insert(GlowPulse {
        phase: 0,
        color: pal.wax,
    });
    // The keeper's figure, hem on the stone's south edge.
    build_keeper_figure(commands, stage, pal, cx, stone.y + 18.0);
    // The dais over the robe's hem: the keeper stands behind
    // the stone.
    spawn_box(
        commands,
        stage,
        stone,
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        31.0,
    );
    spawn_text_centered(
        commands,
        stage,
        cx,
        stone.y + 68.0,
        160.0,
        spec.dressing.keeper_name,
        10.0,
        true,
        pal.ink_dim,
        fonts,
    );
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
}
