//! Rendering: every screen drawn from core data. Rooms render
//! the core's own layout — elements placed by their design
//! rectangles onto the 12×9 cell grid — so a floor the core gains
//! appears here without a line of TUI code changing. Overlays
//! render the same texts the GUI panels show, from the same
//! fields. Decoration (particles, ambience, the fall dissolve)
//! comes from `anim` and never touches game state.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};

use crate::content;
use crate::game::{
    CELL, EDITOR_VISIBLE_LINES, El, GRID_X, GRID_Y, Game, Overlay, ROOM_COLS, ROOM_ROWS, Screen,
    StatusKind, layout,
};
use crate::state::{ChamberState, Expedition, FoeState};

use super::App;
use super::anim;
use super::art::Piece;
use super::labels;

/// The TUI's two palettes: standard and high-contrast, mirroring
/// the setting the core carries.
#[derive(Clone, Copy)]
pub struct Pal {
    /// Body text.
    pub ink: Color,
    /// Quiet text.
    pub dim: Color,
    /// Headings, focus, the token.
    pub accent: Color,
    /// Good news: repairs, falls, passes.
    pub good: Color,
    /// Refusals and barred ways.
    pub refusal: Color,
    /// Panel edges.
    pub edge: Color,
    /// The RGB backdrop art composites over.
    pub backdrop: (u8, u8, u8),
}

/// The palette for the expedition's contrast setting.
pub fn palette(high_contrast: bool) -> Pal {
    if high_contrast {
        Pal {
            ink: Color::White,
            dim: Color::Gray,
            accent: Color::Rgb(255, 255, 0),
            good: Color::Rgb(0, 255, 0),
            refusal: Color::Rgb(255, 80, 80),
            edge: Color::White,
            backdrop: (0, 0, 0),
        }
    } else {
        Pal {
            ink: Color::Rgb(216, 214, 200),
            dim: Color::Rgb(130, 128, 118),
            accent: Color::Rgb(232, 184, 96),
            good: Color::Rgb(120, 200, 130),
            refusal: Color::Rgb(224, 110, 100),
            edge: Color::Rgb(96, 94, 86),
            backdrop: (12, 12, 18),
        }
    }
}

/// The animation tick the renderers see: frozen at zero under
/// reduced motion, so every animated layer holds its first frame.
fn etick(app: &App) -> u64 {
    if app.game.expedition.settings.reduced_motion {
        0
    } else {
        app.tick
    }
}

/// Draw one frame of the front end.
pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    let pal = palette(app.game.expedition.settings.high_contrast);
    if area.width < 60 || area.height < 20 {
        let msg = Paragraph::new("Niflheim needs a terminal of at least 60×20.")
            .style(Style::default().fg(pal.ink));
        frame.render_widget(msg, area);
        return;
    }
    // No standing header row (shell UI rung, 2026-11-18):
    // the place and the date the header carried live in the
    // pop-up menu's view now, as the GUI's do.
    let chunks = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(3),
        Constraint::Length(1),
    ])
    .split(area);
    if app.game.overlay != Overlay::None {
        draw_overlay(frame, chunks[0], app, pal);
    } else if app.game.screen == Screen::Title {
        draw_title(frame, chunks[0], app, pal);
    } else if app.game.screen == Screen::Battle {
        draw_battle(frame, chunks[0], app, pal);
    } else {
        draw_room(frame, chunks[0], app, pal);
    }
    draw_status(frame, chunks[1], app, pal);
    draw_help(frame, chunks[2], app, pal);
}

/// Where the player stands, in words.
pub fn screen_title(game: &Game) -> String {
    let screen = game.screen;
    if screen == Screen::Title {
        return "the title".to_string();
    }
    let floor = floor_of(screen);
    match chamber_index(screen) {
        Some(index) => {
            let meta = &chamber_table(floor)[index.min(4)];
            format!("Floor {floor} — {}", meta.name)
        }
        None if is_foe(screen) => format!("Floor {floor} — {}", foe_name(floor)),
        None => format!("Floor {floor} — {}", floor_name(floor)),
    }
}

/// The floor a screen belongs to (0 = the title).
pub fn floor_of(screen: Screen) -> usize {
    match screen {
        Screen::Title => 0,
        Screen::Hub | Screen::Chamber(_) | Screen::Foe | Screen::Battle => 1,
        Screen::Floor2Hub | Screen::Floor2Chamber(_) | Screen::Floor2Foe => 2,
        Screen::Floor3Hub | Screen::Floor3Chamber(_) | Screen::Floor3Foe => 3,
        Screen::Floor4Hub | Screen::Floor4Chamber(_) | Screen::Floor4Foe => 4,
        Screen::Floor5Hub | Screen::Floor5Chamber(_) | Screen::Floor5Foe => 5,
        Screen::Floor6Hub | Screen::Floor6Chamber(_) | Screen::Floor6Foe => 6,
        Screen::Floor7Hub | Screen::Floor7Chamber(_) | Screen::Floor7Foe => 7,
        Screen::Floor8Hub | Screen::Floor8Chamber(_) | Screen::Floor8Foe => 8,
        Screen::Floor9Hub | Screen::Floor9Chamber(_) | Screen::Floor9Foe => 9,
        Screen::Floor10Hub | Screen::Floor10Chamber(_) | Screen::Floor10Foe => 10,
        Screen::Floor11Hub | Screen::Floor11Chamber(_) | Screen::Floor11Foe => 11,
        Screen::Floor12Hub | Screen::Floor12Chamber(_) | Screen::Floor12Foe => 12,
    }
}

/// Whether a screen is a FOE chamber.
pub fn is_foe(screen: Screen) -> bool {
    matches!(
        screen,
        Screen::Foe
            | Screen::Floor2Foe
            | Screen::Floor3Foe
            | Screen::Floor4Foe
            | Screen::Floor5Foe
            | Screen::Floor6Foe
            | Screen::Floor7Foe
            | Screen::Floor8Foe
            | Screen::Floor9Foe
            | Screen::Floor10Foe
            | Screen::Floor11Foe
            | Screen::Floor12Foe
    )
}

/// The chamber index a chamber screen shows.
pub fn chamber_index(screen: Screen) -> Option<usize> {
    match screen {
        Screen::Chamber(i)
        | Screen::Floor2Chamber(i)
        | Screen::Floor3Chamber(i)
        | Screen::Floor4Chamber(i)
        | Screen::Floor5Chamber(i)
        | Screen::Floor6Chamber(i)
        | Screen::Floor7Chamber(i)
        | Screen::Floor8Chamber(i)
        | Screen::Floor9Chamber(i)
        | Screen::Floor10Chamber(i)
        | Screen::Floor11Chamber(i)
        | Screen::Floor12Chamber(i) => Some(i),
        // The battle scene belongs to Floor 1's first
        // chamber (chamber battle programme v2.1).
        Screen::Battle => Some(0),
        _ => None,
    }
}

/// A floor's name from the content tables.
pub fn floor_name(floor: usize) -> &'static str {
    match floor {
        1 => content::FLOOR_NAME,
        2 => content::FLOOR2_NAME,
        3 => content::FLOOR3_NAME,
        4 => content::FLOOR4_NAME,
        5 => content::FLOOR5_NAME,
        6 => content::FLOOR6_NAME,
        7 => content::FLOOR7_NAME,
        8 => content::FLOOR8_NAME,
        9 => content::FLOOR9_NAME,
        10 => content::FLOOR10_NAME,
        11 => content::FLOOR11_NAME,
        12 => content::FLOOR12_NAME,
        _ => "The Depths",
    }
}

/// A floor's chamber table from the content tables.
pub fn chamber_table(floor: usize) -> [content::ChamberMeta; 5] {
    match floor {
        2 => content::MENAGERIE_CHAMBERS,
        3 => content::GATEHOUSE_CHAMBERS,
        4 => content::FOUNDATION_CHAMBERS,
        5 => content::VEIL_CHAMBERS,
        6 => content::LOCK_CHAMBERS,
        7 => content::LOOM_CHAMBERS,
        8 => content::HOUR_CHAMBERS,
        9 => content::HOARD_CHAMBERS,
        10 => content::TREATY_CHAMBERS,
        11 => content::RUNE_CHAMBERS,
        12 => content::CELL_CHAMBERS,
        _ => content::CHAMBERS,
    }
}

/// A floor's FOE name: the content tables name Floors 1–7; the
/// deeper FOEs are named by their floors here.
pub fn foe_name(floor: usize) -> String {
    match floor {
        1 => content::FOE_NAME.to_string(),
        2 => content::FOE2_NAME.to_string(),
        3 => content::FOE3_NAME.to_string(),
        4 => content::FOE4_NAME.to_string(),
        5 => content::FOE5_NAME.to_string(),
        6 => content::FOE6_NAME.to_string(),
        7 => content::FOE7_NAME.to_string(),
        _ => format!("The FOE of {}", floor_name(floor)),
    }
}

/// The status block: the game's narration, coloured by its kind,
/// with the working indicator while a gate runs.
fn draw_status(frame: &mut Frame, area: Rect, app: &App, pal: Pal) {
    let game = &app.game;
    let color = match game.status_kind {
        StatusKind::Info => pal.ink,
        StatusKind::Refusal => pal.refusal,
        StatusKind::Good => pal.good,
    };
    let mut text = game.status.clone();
    if game.gate_running {
        let mark = if game.expedition.settings.reduced_motion {
            '◌'
        } else {
            anim::spinner(app.tick)
        };
        text = format!("{mark} {text}");
    }
    let block = Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(pal.edge));
    let para = Paragraph::new(text)
        .style(Style::default().fg(color))
        .wrap(Wrap { trim: false })
        .block(block);
    frame.render_widget(para, area);
}

/// The bottom line: the shell's key hints — with the menu
/// first, since the verbs live there now (shell UI rung).
fn draw_help(frame: &mut Frame, area: Rect, app: &App, pal: Pal) {
    let game = &app.game;
    let text = match game.overlay {
        Overlay::Editor => {
            "Esc done · arrows move · Home/End line edges · Ctrl+A select all · Tab indent"
                .to_string()
        }
        Overlay::Reading(_)
        | Overlay::Log
        | Overlay::Codex
        | Overlay::GateRecord
        | Overlay::Menu => {
            "↑↓ scroll · PgUp/PgDn · Tab focus · Enter confirm · Esc close".to_string()
        }
        Overlay::Pause => "Tab focus · Enter change · Esc resume".to_string(),
        Overlay::Map => "Tab focus · Esc close".to_string(),
        // The verb bar left with the bottom bar (shell UI
        // rung): the verbs live in the pop-up menu now.
        Overlay::None => "g menu · Tab focus · Enter confirm · Esc pause · q quit".to_string(),
    };
    frame.render_widget(
        Paragraph::new(text).style(Style::default().fg(pal.dim)),
        area,
    );
}

// ---------------------------------------------------------------------------
// The title.
// ---------------------------------------------------------------------------

/// The title screen: vista, name, the descent in eighteen floors,
/// the Floor 1 brief, and the menu the core's layout offers —
/// over a field of drifting motes.
fn draw_title(frame: &mut Frame, area: Rect, app: &mut App, pal: Pal) {
    let tick = etick(app);
    // Ambient drift first; everything else paints over it.
    {
        let buf = frame.buffer_mut();
        for p in anim::particles(tick, 26, area.width, area.height) {
            let x = area.x + p.x;
            let y = area.y + p.y;
            if x < area.right() && y < area.bottom() {
                let cell = &mut buf[(x, y)];
                cell.set_char(p.glyph);
                cell.set_fg(pal.dim);
            }
        }
    }
    let has_vista = app.art.has(Piece::Vista);
    let art_h = if has_vista && area.height >= 26 {
        11
    } else if has_vista && area.height >= 21 {
        7
    } else {
        0
    };
    let mut y = area.y;
    if art_h > 0 {
        let w = area.width.saturating_sub(8).min(68);
        let x = area.x + (area.width - w) / 2;
        let rect = Rect::new(x, y, w, art_h);
        app.art
            .paint(frame.buffer_mut(), rect, Piece::Vista, pal.backdrop);
        y += art_h + 1;
    }
    // Name and subtitle.
    let name_area = Rect::new(area.x, y, area.width, 3);
    let name = Paragraph::new(vec![
        Line::from(Span::styled(
            "N I F L H E I M",
            Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "A descent in eighteen floors",
            Style::default().fg(pal.dim),
        )),
    ])
    .alignment(ratatui::layout::Alignment::Center);
    frame.render_widget(name, name_area);
    y += 3;
    // The brief, wrapped and clamped to the room left.
    let blurb_w = area.width.saturating_sub(6).min(80);
    let blurb_x = area.x + (area.width - blurb_w) / 2;
    let menu_h = 7;
    let blurb_h = (area.bottom().saturating_sub(y + menu_h)).min(6);
    if blurb_h > 0 {
        let blurb = Paragraph::new(content::FLOOR_INTRO)
            .style(Style::default().fg(pal.ink))
            .wrap(Wrap { trim: true })
            .alignment(ratatui::layout::Alignment::Center);
        frame.render_widget(blurb, Rect::new(blurb_x, y, blurb_w, blurb_h));
        y += blurb_h + 1;
    }
    // The menu: the title's layout elements, in core order.
    let game = &app.game;
    let authored = labels::authored_labels(game);
    let focused = game.focused_element();
    let mut lines: Vec<Line> = Vec::new();
    for (el, _rect) in layout(game) {
        if el == El::Continue && !game.save_present {
            continue;
        }
        let label = labels::el_label(game, el, &authored);
        if Some(el) == focused {
            lines.push(Line::from(Span::styled(
                format!("▶ {label}"),
                Style::default()
                    .fg(pal.accent)
                    .add_modifier(Modifier::BOLD | Modifier::REVERSED),
            )));
        } else {
            lines.push(Line::from(Span::styled(
                format!("  {label}"),
                Style::default().fg(pal.ink),
            )));
        }
    }
    let menu = Paragraph::new(lines).alignment(ratatui::layout::Alignment::Center);
    frame.render_widget(
        menu,
        Rect::new(area.x, y, area.width, area.bottom().saturating_sub(y)),
    );
}

// ---------------------------------------------------------------------------
// Rooms.
// ---------------------------------------------------------------------------

/// Map a design-space point to a room cell, when it lands on the
/// 12×9 grid.
fn design_to_cell(px: f32, py: f32) -> Option<(i32, i32)> {
    if px < GRID_X || py < GRID_Y {
        return None;
    }
    let cx = ((px - GRID_X) / CELL) as i32;
    let cy = ((py - GRID_Y) / CELL) as i32;
    if (0..ROOM_COLS).contains(&cx) && (0..ROOM_ROWS).contains(&cy) {
        Some((cx, cy))
    } else {
        None
    }
}

/// The two-glyph mark an element wears on the grid.
fn el_glyph(el: El) -> &'static str {
    match el {
        El::DoorChamber(_)
        | El::Floor2Door(_)
        | El::Floor3Door(_)
        | El::Floor4Door(_)
        | El::Floor5Door(_)
        | El::Floor6Door(_)
        | El::Floor7Door(_)
        | El::Floor8Door(_)
        | El::Floor9Door(_)
        | El::Floor10Door(_)
        | El::Floor11Door(_)
        | El::Floor12Door(_) => "[]",
        El::DoorFoe
        | El::DoorFoe2
        | El::DoorFoe6
        | El::DoorFoe7
        | El::DoorFoe8
        | El::DoorFoe9
        | El::DoorFoe10
        | El::DoorFoe11
        | El::DoorFoe12 => "!!",
        El::DoorFloor2
        | El::DoorFloor3
        | El::DoorFloor4
        | El::DoorFloor5
        | El::DoorFloor6
        | El::DoorFloor7
        | El::DoorFloor8
        | El::DoorFloor9
        | El::DoorFloor10
        | El::DoorFloor11
        | El::DoorFloor12 => ">>",
        El::DoorStairs => "==",
        El::Chip(_) => "<>",
        El::Seal | El::SealConfirm | El::SealCancel => "@@",
        El::EditorOpen => "Ed",
        El::RunGate => "▶ ",
        El::GateRecordBtn => "Rc",
        El::OverlayClose => "× ",
        _ => "• ",
    }
}

/// A room screen: the grid, the token, the side panel with the
/// room's context and the full controls list in focus order.
/// The battle scene (chamber battle programme v2.1,
/// PROGRAMME.md §13): the fight as a place on this surface
/// too — the creatures and the party painted in the field,
/// the room panel beside it carrying the battle block (the
/// monsters' intents, the party's poise, the fight's story),
/// the focus, and the action controls.
fn draw_battle(frame: &mut Frame, area: Rect, app: &mut App, pal: Pal) {
    let wide = area.width >= 109;
    let (field_area, panel_area) = if wide {
        let cols = Layout::horizontal([Constraint::Min(0), Constraint::Length(45)]).split(area);
        (cols[0], cols[1])
    } else {
        let rows = Layout::vertical([Constraint::Length(20), Constraint::Min(0)]).split(area);
        (rows[0], rows[1])
    };
    draw_battle_field(frame, field_area, app, pal);
    draw_room_panel(frame, panel_area, app, pal, wide);
}

/// The battle field: the party at the west, the monsters
/// at the east, standing on one ground line — the same
/// sheets the GUI scene stands, painted as half-blocks.
fn draw_battle_field(frame: &mut Frame, area: Rect, app: &mut App, pal: Pal) {
    let game = &app.game;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(pal.edge))
        .title(format!("{} — the battle ground", screen_title(game)));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 34 || inner.height < 9 {
        return;
    }
    let Some(def) = crate::content::chamber_encounter(1, 0) else {
        return;
    };
    let Some(encounter) = game.expedition.battle_state(1, 0) else {
        return;
    };
    // Figure rows: the monsters stand taller than the party.
    let rows = (inner.height.saturating_sub(4)).clamp(6, 12);
    let party_rows = rows.saturating_sub(2).max(4);
    let ground = inner.y + inner.height.saturating_sub(2);
    // A sheet cell is 3:4 (w:h); a terminal cell is 1:2, so
    // the column count is 1.5x the row count.
    let cols_of = |r: u16| (r * 3) / 2;
    let backdrop = pal.backdrop;
    let buf = frame.buffer_mut();
    // The ground line itself.
    for x in inner.x..inner.x + inner.width {
        buf[(x, ground)].set_char('─');
        buf[(x, ground)].set_fg(pal.dim);
    }
    // The party at the west: delver, then the keeper.
    let party = [
        (Piece::Token, crate::state::battle_actor_name(1, 0)),
        (Piece::Keeper, crate::state::battle_actor_name(1, 1)),
    ];
    let mut px = inner.x + 1;
    for (piece, name) in party {
        let w = cols_of(party_rows);
        if app.art.has(piece) {
            app.art.paint(
                buf,
                Rect::new(px, ground.saturating_sub(party_rows), w, party_rows),
                piece,
                backdrop,
            );
        }
        buf.set_stringn(
            px,
            ground + 1,
            name,
            usize::from(w + 4),
            Style::default().fg(pal.ink),
        );
        px += w + 3;
    }
    // The monsters at the east: the Echo further and
    // smaller, the Holder foremost — depth by placement.
    let pieces = [Piece::Holder, Piece::Echo];
    let mut mx = inner.x + inner.width.saturating_sub(1);
    for (index, piece) in pieces.iter().enumerate().rev() {
        let r = if index == 0 {
            rows
        } else {
            rows.saturating_sub(2).max(4)
        };
        let w = cols_of(r);
        mx = mx.saturating_sub(w);
        if app.art.has(*piece) {
            app.art.paint(
                buf,
                Rect::new(mx, ground.saturating_sub(r), w, r),
                *piece,
                backdrop,
            );
        }
        let name = def.monsters[index].name;
        let label = if encounter.monsters[index] == 0 {
            format!("{name} — fallen")
        } else {
            name.to_string()
        };
        buf.set_stringn(
            mx,
            ground + 1,
            label,
            usize::from(w + 6),
            Style::default().fg(pal.ink),
        );
        mx = mx.saturating_sub(3);
    }
}

fn draw_room(frame: &mut Frame, area: Rect, app: &mut App, pal: Pal) {
    let wide = area.width >= 109;
    let (grid_area, panel_area) = if wide {
        let cols = Layout::horizontal([Constraint::Min(0), Constraint::Length(45)]).split(area);
        (cols[0], cols[1])
    } else {
        let rows = Layout::vertical([Constraint::Length(20), Constraint::Min(0)]).split(area);
        (rows[0], rows[1])
    };
    draw_grid(frame, grid_area, app, pal);
    draw_room_panel(frame, panel_area, app, pal, wide);
}

/// The 12×9 room grid with its elements, ambience, and token.
fn draw_grid(frame: &mut Frame, area: Rect, app: &mut App, pal: Pal) {
    let game = &app.game;
    let tick = etick(app);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(pal.edge))
        .title(screen_title(game));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    // Cell geometry: as large as the inner area allows, capped.
    let cell_w = (inner.width / ROOM_COLS as u16).clamp(3, 8);
    let cell_h = if inner.height >= (ROOM_ROWS as u16) * 3 {
        3
    } else {
        2
    };
    let grid_w = cell_w * ROOM_COLS as u16;
    let grid_h = cell_h * ROOM_ROWS as u16;
    let ox = inner.x + (inner.width - grid_w) / 2;
    let oy = inner.y + (inner.height - grid_h) / 2;
    let cell_xy = |cx: i32, cy: i32| (ox + (cx as u16) * cell_w, oy + (cy as u16) * cell_h);

    // Elements by cell, in layout order (first wins the glyph).
    let els = layout(game);
    let mut cell_el: std::collections::HashMap<(i32, i32), El> = std::collections::HashMap::new();
    for (el, rect) in &els {
        if let Some(cell) = design_to_cell(rect.cx(), rect.cy()) {
            cell_el.entry(cell).or_insert(*el);
        }
    }
    let focused = game.focused_element();
    let player_cell = if game.token_visible() {
        let (px, py) = game.player_px();
        design_to_cell(px + CELL / 2.0, py + CELL / 2.0)
    } else {
        None
    };
    let buf = frame.buffer_mut();
    // Ambience on quiet cells.
    for cy in 0..ROOM_ROWS {
        for cx in 0..ROOM_COLS {
            if cell_el.contains_key(&(cx, cy)) || player_cell == Some((cx, cy)) {
                continue;
            }
            if let Some(glyph) = anim::ambience_glyph(tick, cx, cy) {
                let (x, y) = cell_xy(cx, cy);
                let cell = &mut buf[(x + 1, y)];
                cell.set_char(glyph);
                cell.set_fg(pal.dim);
            }
        }
    }
    // Element glyphs.
    for ((cx, cy), el) in &cell_el {
        let (x, y) = cell_xy(*cx, *cy);
        let gy = if cell_h == 3 { y + 1 } else { y };
        let mut style = Style::default().fg(pal.ink);
        if Some(*el) == focused {
            style = style
                .fg(pal.accent)
                .add_modifier(Modifier::BOLD | Modifier::REVERSED);
        }
        buf.set_stringn(x + 1, gy, el_glyph(*el), usize::from(cell_w), style);
    }
    // The fall dissolve, over the room but under the token.
    if let Some(progress) = anim::fall_progress(app.tick, app.fall_tick) {
        for cy in 0..ROOM_ROWS {
            for cx in 0..ROOM_COLS {
                if anim::dissolve_shown(cx, cy, progress) {
                    let (x, y) = cell_xy(cx, cy);
                    let gy = if cell_h == 3 { y + 1 } else { y };
                    let cell = &mut buf[(x + 1, gy)];
                    cell.set_char('✦');
                    cell.set_fg(pal.good);
                }
            }
        }
    }
    // The token: the canon piece in miniature, or a sigil.
    if let Some((cx, cy)) = player_cell {
        let (x, y) = cell_xy(cx, cy);
        if app.art.has(Piece::Token) && cell_w >= 5 {
            let w = (cell_w - 2).min(4);
            app.art.paint(
                frame.buffer_mut(),
                Rect::new(x + 1, y, w, cell_h),
                Piece::Token,
                pal.backdrop,
            );
        } else {
            let gy = if cell_h == 3 { y + 1 } else { y };
            let cell = &mut frame.buffer_mut()[(x + 1, gy)];
            cell.set_char('@');
            cell.set_fg(pal.accent);
            cell.set_style(Style::default().add_modifier(Modifier::BOLD));
        }
    }
}

/// The room's side panel: context, the keeper's portrait on
/// Floor 1's hub, the focused element, and the controls list.
fn draw_room_panel(frame: &mut Frame, area: Rect, app: &mut App, pal: Pal, wide: bool) {
    let game = &app.game;
    let authored = labels::authored_labels(game);
    let focused = game.focused_element();
    let els = layout(game);
    // Context lines.
    let mut lines: Vec<Line> = Vec::new();
    let floor = floor_of(game.screen);
    if let Some(index) = chamber_index(game.screen) {
        let meta = &chamber_table(floor)[index.min(4)];
        lines.push(Line::from(Span::styled(
            meta.name.to_string(),
            Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
        )));
        lines.push(Line::from(Span::styled(
            meta.room.to_string(),
            Style::default().fg(pal.dim),
        )));
        for line in battle_lines(game, floor, index) {
            lines.push(Line::from(Span::styled(line, Style::default().fg(pal.dim))));
        }
    } else if is_foe(game.screen) {
        lines.push(Line::from(Span::styled(
            foe_name(floor),
            Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
        )));
        lines.push(Line::from(Span::styled(
            foe_state_line(game),
            Style::default().fg(pal.dim),
        )));
    } else {
        lines.push(Line::from(Span::styled(
            floor_name(floor).to_string(),
            Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
        )));
        lines.push(Line::from(Span::styled(
            format!("Keeper: {}", keeper_name(floor)),
            Style::default().fg(pal.dim),
        )));
    }
    // The portrait placement: Floor 1's hub, as the GUI shows it.
    let portrait_h = if game.screen == Screen::Hub && area.height >= 22 {
        11
    } else {
        0
    };
    let ctx_h = lines.len() as u16 + portrait_h + u16::from(portrait_h > 0);
    let rows = Layout::vertical([
        Constraint::Length(ctx_h),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .split(area);
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), rows[0]);
    if portrait_h > 0 {
        // The portrait sits at the context block's tail.
        let rect = Rect::new(area.x, rows[0].y + 2, area.width.min(24), portrait_h);
        if app.art.has(Piece::Portrait) {
            app.art
                .paint(frame.buffer_mut(), rect, Piece::Portrait, pal.backdrop);
        }
    }
    // Focus line.
    let focus_text = match focused {
        Some(el) => format!("Focus: {}", labels::el_label(game, el, &authored)),
        None => "Focus: — (Tab cycles the controls)".to_string(),
    };
    frame.render_widget(
        Paragraph::new(focus_text).style(Style::default().fg(pal.accent)),
        rows[1],
    );
    // Controls list, windowed so the focus stays visible.
    let list_area = rows[2];
    let header = "Controls — Tab to focus, Enter to use";
    let list_h = list_area.height.saturating_sub(1) as usize;
    if list_h == 0 {
        return;
    }
    let focused_idx = focused.and_then(|f| els.iter().position(|(el, _)| *el == f));
    let start = match focused_idx {
        Some(idx) if idx >= list_h => idx + 1 - list_h,
        _ => 0,
    };
    let mut list_lines: Vec<Line> = vec![Line::from(Span::styled(
        header,
        Style::default().fg(pal.dim),
    ))];
    for (idx, (el, _)) in els.iter().enumerate().skip(start).take(list_h) {
        let label = labels::el_label(game, *el, &authored);
        if Some(idx) == focused_idx {
            list_lines.push(Line::from(Span::styled(
                format!("▶ {label}"),
                Style::default()
                    .fg(pal.accent)
                    .add_modifier(Modifier::BOLD | Modifier::REVERSED),
            )));
        } else {
            list_lines.push(Line::from(Span::styled(
                format!("  {label}"),
                Style::default().fg(pal.ink),
            )));
        }
    }
    if start + list_h < els.len() {
        list_lines.push(Line::from(Span::styled(
            format!("  … {} more", els.len() - (start + list_h)),
            Style::default().fg(pal.dim),
        )));
    }
    let _ = wide;
    frame.render_widget(Paragraph::new(list_lines), list_area);
}

/// A floor's keeper, as the chart names the class.
fn keeper_name(floor: usize) -> String {
    if floor == 1 {
        return content::KEEPER_NAME.to_string();
    }
    match content::FLOOR_CHART.get(floor - 1) {
        Some(entry) => format!("the {}", entry.class),
        None => "the Keeper".to_string(),
    }
}

/// The current FOE's state, in words.
/// A held chamber's battle lines (chamber battle
/// programme v2): the monsters with their telegraphed
/// intents, the party with their poise, and the fight
/// log's tail — where the chamber's encounter stands.
fn battle_lines(game: &Game, floor: usize, chamber: usize) -> Vec<String> {
    if !game.expedition.battle_standing(floor, chamber) {
        return Vec::new();
    }
    let Some(def) = crate::content::chamber_encounter(floor, chamber) else {
        return Vec::new();
    };
    let Some(encounter) = game.expedition.battle_state(floor, chamber) else {
        return Vec::new();
    };
    let judged = game.expedition.settings.combat_mode == crate::core::CombatMode::Judged;
    let intents = game.expedition.battle_intents(floor, chamber);
    let mut lines = vec![format!("The room is held — round {}.", encounter.round + 1)];
    for (index, monster) in def.monsters.iter().enumerate() {
        let hp = encounter.monsters[index];
        if hp == 0 {
            lines.push(format!("{} — fallen.", monster.name));
        } else {
            let (target, damage) = intents.get(index).copied().unwrap_or((0, 0));
            let target_name = crate::state::battle_actor_name(floor, target);
            if judged {
                lines.push(format!(
                    "{} — HP {hp}/{} · intent: {} on {target_name} (a verdict in Judged)",
                    monster.name, monster.hp, monster.attack_name
                ));
            } else {
                lines.push(format!(
                    "{} — HP {hp}/{} · intent: {} on {target_name} for {damage}",
                    monster.name, monster.hp, monster.attack_name
                ));
            }
        }
    }
    for actor in 0..crate::state::PARTY_SIZE {
        let state_word = if encounter.poise[actor] == 0 {
            "fallen"
        } else if encounter.acted[actor] {
            "has acted"
        } else {
            "to act"
        };
        lines.push(format!(
            "{} — poise {} · {state_word}",
            crate::state::battle_actor_name(floor, actor),
            encounter.poise[actor]
        ));
    }
    let tail: Vec<&String> = encounter.log.iter().rev().take(3).collect();
    for line in tail.iter().rev() {
        lines.push((*line).clone());
    }
    lines
}

fn foe_state_line(game: &Game) -> String {
    let exp = &game.expedition;
    let state = foe_state_of(exp, floor_of(game.screen));
    match state {
        FoeState::Standing => "The FOE stands.".to_string(),
        FoeState::Exposed => "The FOE is exposed: the seam is shown.".to_string(),
        FoeState::Fallen => "The FOE has fallen.".to_string(),
    }
}

/// One floor's FOE state from the expedition.
pub fn foe_state_of(exp: &Expedition, floor: usize) -> FoeState {
    match floor {
        2 => exp.floor2.foe.state,
        3 => exp.floor3.foe.state,
        4 => exp.floor4.foe.state,
        5 => exp.floor5.foe.state,
        6 => exp.floor6.foe.state,
        7 => exp.floor7.foe.state,
        8 => exp.floor8.foe.state,
        9 => exp.floor9.foe.state,
        10 => exp.floor10.foe.state,
        11 => exp.floor11.foe.state,
        _ => exp.foe.state,
    }
}

/// Every floor's FOE state, for the fall watcher.
pub fn foe_states(exp: &Expedition) -> [FoeState; 11] {
    [
        exp.foe.state,
        exp.floor2.foe.state,
        exp.floor3.foe.state,
        exp.floor4.foe.state,
        exp.floor5.foe.state,
        exp.floor6.foe.state,
        exp.floor7.foe.state,
        exp.floor8.foe.state,
        exp.floor9.foe.state,
        exp.floor10.foe.state,
        exp.floor11.foe.state,
    ]
}

// ---------------------------------------------------------------------------
// Overlays.
// ---------------------------------------------------------------------------

/// Draw the open overlay over the main area.
fn draw_overlay(frame: &mut Frame, area: Rect, app: &mut App, pal: Pal) {
    match app.game.overlay {
        Overlay::Reading(kind) => {
            let title = app.game.reading_title(kind).to_string();
            let body = app.game.reading_text(kind).to_string();
            text_panel(frame, area, app, pal, &title, &body);
        }
        Overlay::Map => draw_map(frame, area, app, pal),
        Overlay::Log => {
            let body = if app.game.expedition.log.is_empty() {
                "Nothing is written yet.".to_string()
            } else {
                app.game.expedition.log.join("\n")
            };
            text_panel(frame, area, app, pal, "The Expedition Log", &body);
        }
        Overlay::Pause => draw_pause(frame, area, app, pal),
        Overlay::Codex => {
            let body = codex_body(&app.game);
            text_panel(
                frame,
                area,
                app,
                pal,
                "The Principle Codex & the Pack",
                &body,
            );
        }
        Overlay::Editor => draw_editor(frame, area, app, pal),
        Overlay::GateRecord => draw_gate_record(frame, area, app, pal),
        Overlay::Menu => draw_menu(frame, area, app, pal),
        Overlay::None => {}
    }
}

/// The pop-up menu (shell UI rung, 2026-11-18): the TUI's
/// form of the GUI's menu — the place and the date the
/// header row used to carry, the menu's items as a focus
/// list (Tab moves, Enter uses), and on the Floor 1 hub
/// the guide's body below.
fn draw_menu(frame: &mut Frame, area: Rect, app: &App, pal: Pal) {
    let game = &app.game;
    let authored = labels::authored_labels(game);
    let focused = game.focused_element();
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        format!("NIFLHEIM — {}", screen_title(game)),
        Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        game.today.clone(),
        Style::default().fg(pal.dim),
    )));
    lines.push(Line::from(""));
    for (el, _rect) in layout(game) {
        let label = labels::el_label(game, el, &authored);
        if Some(el) == focused {
            lines.push(Line::from(Span::styled(
                format!("▶ {label}"),
                Style::default()
                    .fg(pal.accent)
                    .add_modifier(Modifier::BOLD | Modifier::REVERSED),
            )));
        } else {
            lines.push(Line::from(Span::styled(
                format!("  {label}"),
                Style::default().fg(pal.ink),
            )));
        }
    }
    if game.screen == Screen::Hub {
        lines.push(Line::from(""));
        for line in guide_body(game).lines() {
            lines.push(Line::from(Span::styled(
                line.to_string(),
                Style::default().fg(pal.ink),
            )));
        }
    }
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(pal.edge))
        .title("Menu");
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .scroll((app.scroll, 0))
            .block(block),
        area,
    );
}

/// The Floor 1 guide's text (scene R3-S6): the GUI's guide
/// plate in words — the chambers with their states, the
/// Hoard, the stairs gate's clauses, and the chart status.
fn guide_body(game: &Game) -> String {
    let exp = &game.expedition;
    let mut lines = vec![format!("Keeper: {}", keeper_name(1)), String::new()];
    for (index, meta) in content::CHAMBERS.iter().enumerate() {
        let chamber = &exp.chambers[index];
        let mark = match chamber.state {
            ChamberState::Repaired => "■",
            ChamberState::Diagnosed => "●",
            ChamberState::Unworked => "○",
        };
        let facet = if chamber.facet { "  (facet)" } else { "" };
        lines.push(format!(
            "{mark} Chamber {} — {}{facet}",
            index + 1,
            meta.name
        ));
    }
    let foe_mark = match exp.foe.state {
        FoeState::Fallen => "■",
        FoeState::Exposed => "●",
        FoeState::Standing => "○",
    };
    lines.push(format!("{foe_mark} The Borrowed Hoard — FOE"));
    lines.push(String::new());
    lines.push("THE STAIRS GATE".to_string());
    for (lit, clause) in exp.stairs_clauses() {
        lines.push(format!(
            "{} {clause}",
            if lit { "[lit]" } else { "[unlit]" }
        ));
    }
    lines.push(String::new());
    lines.push(format!(
        "THE FERRONIA CHART — FLOOR 1: {}",
        floor_status(exp, 1)
    ));
    lines.join("\n")
}

/// A bordered, scrollable text panel with the overlay's controls
/// along its foot — the shared shape of the reading views.
fn text_panel(frame: &mut Frame, area: Rect, app: &App, pal: Pal, title: &str, body: &str) {
    let rows = Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).split(area);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(pal.edge))
        .title(title.to_string());
    let para = Paragraph::new(body)
        .style(Style::default().fg(pal.ink))
        .wrap(Wrap { trim: false })
        .scroll((app.scroll, 0))
        .block(block);
    frame.render_widget(para, rows[0]);
    frame.render_widget(
        Paragraph::new(overlay_controls_line(app, pal)).style(Style::default().fg(pal.dim)),
        rows[1],
    );
}

/// The overlay's own controls, from the core's layout, with the
/// focused one marked — Tab and Enter work in every overlay.
fn overlay_controls_line(app: &App, _pal: Pal) -> String {
    let game = &app.game;
    let authored = labels::authored_labels(game);
    let focused = game.focused_element();
    let mut parts: Vec<String> = Vec::new();
    for (el, _rect) in layout(game) {
        let label = labels::el_label(game, el, &authored);
        if Some(el) == focused {
            parts.push(format!("▶ {label}"));
        } else {
            parts.push(label);
        }
    }
    parts.join("  ·  ")
}

/// One floor's chart status, derived exactly as the GUI chart
/// derives it: fallen, barred, charting, or uncharted.
fn floor_status(exp: &Expedition, floor: usize) -> String {
    let (state, fallen_date, repaired, diagnosed, reachable) = match floor {
        1 => (
            exp.foe.state,
            exp.foe.fallen_date.clone(),
            exp.chambers_repaired(),
            exp.chambers
                .iter()
                .any(|c| c.state == ChamberState::Diagnosed),
            true,
        ),
        2 => (
            exp.floor2.foe.state,
            exp.floor2.foe.fallen_date.clone(),
            exp.floor2_chambers_repaired(),
            exp.floor2
                .chambers
                .iter()
                .any(|c| c.state == ChamberState::Diagnosed),
            exp.floor2_reachable(),
        ),
        3 => (
            exp.floor3.foe.state,
            exp.floor3.foe.fallen_date.clone(),
            exp.floor3_chambers_repaired(),
            exp.floor3
                .chambers
                .iter()
                .any(|c| c.state == ChamberState::Diagnosed),
            exp.floor3_reachable(),
        ),
        4 => (
            exp.floor4.foe.state,
            exp.floor4.foe.fallen_date.clone(),
            exp.floor4_chambers_repaired(),
            exp.floor4
                .chambers
                .iter()
                .any(|c| c.state == ChamberState::Diagnosed),
            exp.floor4_reachable(),
        ),
        5 => (
            exp.floor5.foe.state,
            exp.floor5.foe.fallen_date.clone(),
            exp.floor5_chambers_repaired(),
            exp.floor5
                .chambers
                .iter()
                .any(|c| c.state == ChamberState::Diagnosed),
            exp.floor5_reachable(),
        ),
        6 => (
            exp.floor6.foe.state,
            exp.floor6.foe.fallen_date.clone(),
            exp.floor6_chambers_repaired(),
            exp.floor6
                .chambers
                .iter()
                .any(|c| c.state == ChamberState::Diagnosed),
            exp.floor6_reachable(),
        ),
        7 => (
            exp.floor7.foe.state,
            exp.floor7.foe.fallen_date.clone(),
            exp.floor7_chambers_repaired(),
            exp.floor7
                .chambers
                .iter()
                .any(|c| c.state == ChamberState::Diagnosed),
            exp.floor7_reachable(),
        ),
        8 => (
            exp.floor8.foe.state,
            exp.floor8.foe.fallen_date.clone(),
            exp.floor8_chambers_repaired(),
            exp.floor8
                .chambers
                .iter()
                .any(|c| c.state == ChamberState::Diagnosed),
            exp.floor8_reachable(),
        ),
        9 => (
            exp.floor9.foe.state,
            exp.floor9.foe.fallen_date.clone(),
            exp.floor9_chambers_repaired(),
            exp.floor9
                .chambers
                .iter()
                .any(|c| c.state == ChamberState::Diagnosed),
            exp.floor9_reachable(),
        ),
        10 => (
            exp.floor10.foe.state,
            exp.floor10.foe.fallen_date.clone(),
            exp.floor10_chambers_repaired(),
            exp.floor10
                .chambers
                .iter()
                .any(|c| c.state == ChamberState::Diagnosed),
            exp.floor10_reachable(),
        ),
        11 => (
            exp.floor11.foe.state,
            exp.floor11.foe.fallen_date.clone(),
            exp.floor11_chambers_repaired(),
            exp.floor11
                .chambers
                .iter()
                .any(|c| c.state == ChamberState::Diagnosed),
            exp.floor11_reachable(),
        ),
        _ => return "UNCHARTED".to_string(),
    };
    match state {
        FoeState::Fallen => format!("FOE FALLEN — {}", fallen_date.unwrap_or_default()),
        _ if !reachable => labels::boundary_token(exp, floor).unwrap_or_default(),
        _ if repaired > 0 || diagnosed => format!("CHARTING ({repaired}/5)"),
        _ => "UNCHARTED".to_string(),
    }
}

/// The descent chart: the core's chart table and strata, each
/// floor's square filled only on proof seen.
fn draw_map(frame: &mut Frame, area: Rect, app: &App, pal: Pal) {
    let game = &app.game;
    let exp = &game.expedition;
    let current = floor_of(game.screen);
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        "The Ferronia Chart",
        Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(Span::styled(
        "A square fills only on proof seen. Blank parchment is honest: it claims nothing.",
        Style::default().fg(pal.dim),
    )));
    lines.push(Line::from(""));
    for (name, first, count) in content::STRATA {
        lines.push(Line::from(Span::styled(
            name.to_string(),
            Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
        )));
        for index in first..first + count {
            let Some(entry) = content::FLOOR_CHART.get(index) else {
                continue;
            };
            let floor = index + 1;
            let status = if floor <= 11 {
                floor_status(exp, floor)
            } else {
                "UNCHARTED".to_string()
            };
            let fallen = floor <= 11 && foe_state_of(exp, floor) == FoeState::Fallen;
            let square = if fallen { "■" } else { "□" };
            let mark = if floor == current { "▶" } else { " " };
            let style = if fallen {
                Style::default().fg(pal.good)
            } else if status.starts_with('[') {
                Style::default().fg(pal.refusal)
            } else {
                Style::default().fg(pal.ink)
            };
            lines.push(Line::from(Span::styled(
                format!(
                    "{mark} {square} Floor {floor:>2} — {} · kept by {} · {status}",
                    entry.domain, entry.class
                ),
                style,
            )));
        }
        lines.push(Line::from(""));
    }
    lines.push(Line::from(Span::styled(
        "NIFLHEL — SEALED · unseals when all four Stratum IV FOEs have fallen",
        Style::default().fg(pal.dim),
    )));
    let rows = Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).split(area);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(pal.edge))
        .title("The Ferronia Chart");
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .scroll((app.scroll, 0))
            .block(block),
        rows[0],
    );
    frame.render_widget(
        Paragraph::new(overlay_controls_line(app, pal)).style(Style::default().fg(pal.dim)),
        rows[1],
    );
}

/// Pause: the settings rows and the save actions, all focusable
/// layout elements, with the GUI's two notes at the foot.
fn draw_pause(frame: &mut Frame, area: Rect, app: &App, pal: Pal) {
    let game = &app.game;
    let authored = labels::authored_labels(game);
    let focused = game.focused_element();
    let mut lines: Vec<Line> = Vec::new();
    for (el, _rect) in layout(game) {
        let label = labels::el_label(game, el, &authored);
        if Some(el) == focused {
            lines.push(Line::from(Span::styled(
                format!("▶ {label}"),
                Style::default()
                    .fg(pal.accent)
                    .add_modifier(Modifier::BOLD | Modifier::REVERSED),
            )));
        } else {
            lines.push(Line::from(Span::styled(
                format!("  {label}"),
                Style::default().fg(pal.ink),
            )));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Settings travel with the expedition save.",
        Style::default().fg(pal.dim),
    )));
    lines.push(Line::from(Span::styled(
        "Reduced motion is offered here and at the title — demonstrations step, never flash.",
        Style::default().fg(pal.dim),
    )));
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(pal.edge))
        .title("Pause & Settings");
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .block(block),
        area,
    );
}

/// The codex body, composed exactly as the GUI composes it:
/// stones with their texts, facets, and the pack.
fn codex_body(game: &Game) -> String {
    let exp = &game.expedition;
    let mut out = String::new();
    out.push_str("PRINCIPLE STONES\n\n");
    if exp.codex.is_empty() {
        out.push_str("No stone yet. A floor's stone is its FOE's to give.\n");
    } else {
        for stone in &exp.codex {
            out.push_str(stone);
            out.push('\n');
            if stone == content::PLANK_STONE {
                out.push_str(content::PLANK_STONE_TEXT);
                out.push('\n');
            }
            if stone == content::LENS_STONE {
                out.push_str(content::LENS_STONE_TEXT);
                out.push('\n');
            }
        }
    }
    out.push_str("\nFACETS — chambers repaired at full standard\n\n");
    let facets: Vec<String> = exp
        .chambers
        .iter()
        .enumerate()
        .filter(|(_, chamber)| chamber.facet)
        .map(|(index, _)| content::CHAMBERS[index].name.to_string())
        .chain(
            exp.floor2
                .chambers
                .iter()
                .enumerate()
                .filter(|(_, chamber)| chamber.facet)
                .map(|(index, _)| content::MENAGERIE_CHAMBERS[index].name.to_string()),
        )
        .collect();
    if facets.is_empty() {
        out.push_str(
            "None yet — a facet is a chamber repaired without ever naming the seam (hint rung 4).\n",
        );
    } else {
        out.push_str(&facets.join(" · "));
        out.push('\n');
    }
    out.push_str("\nTHE PACK — loot, wielded by relevance\n\n");
    if exp.pack.is_empty() {
        out.push_str("The pack is empty. Loot is a FOE's other gift.\n");
    } else {
        for item in &exp.pack {
            out.push_str(item);
            out.push('\n');
            if item == content::INTERNERS_HOARD {
                out.push_str(content::INTERNERS_HOARD_TEXT);
                out.push('\n');
            }
        }
    }
    out
}

/// The gate record: the last verdict's summary, and its working
/// in the compiler's and the suite's own words — the FOE gate's
/// output pane.
fn draw_gate_record(frame: &mut Frame, area: Rect, app: &App, pal: Pal) {
    let game = &app.game;
    let summary = game.gate_record().map(str::to_string).unwrap_or_else(|| {
        if game.screen == Screen::Floor2Foe {
            "No gate has judged a Desk yet.".to_string()
        } else {
            "No gate has judged a Hoard yet.".to_string()
        }
    });
    let detail = if game.gate_detail.is_empty() {
        "No gate has run this session, so there is no working to show. Run the gate \
         from the editor and the record will hold the compiler's and the suite's \
         own words."
            .to_string()
    } else {
        game.gate_detail.clone()
    };
    let body = format!("{summary}\n\n{detail}");
    text_panel(frame, area, app, pal, "The Gate Record", &body);
}

/// The editor: the draft with its gutter and cursor, the verdict
/// line, and the gate controls — mirroring the GUI's editor.
fn draw_editor(frame: &mut Frame, area: Rect, app: &mut App, pal: Pal) {
    let game = &app.game;
    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .split(area);
    // Header: the draft's name, as the GUI names it.
    let title = if game.screen == Screen::Floor2Foe {
        "The Admission Desk — in your own hand"
    } else {
        "The Interner's Hoard — in your own hand"
    };
    frame.render_widget(
        Paragraph::new(title).style(Style::default().fg(pal.accent).add_modifier(Modifier::BOLD)),
        rows[0],
    );
    // Body: the visible window of the draft.
    let text = game.editor_text();
    let all_lines: Vec<&str> = text.split('\n').collect();
    let total = all_lines.len();
    let (cursor_line, cursor_char_col) = editor_cursor_pos(game, text);
    let visible = (rows[1].height as usize).min(EDITOR_VISIBLE_LINES);
    let mut start = game.editor_scroll.min(total.saturating_sub(1));
    if cursor_line < start {
        start = cursor_line;
    }
    if visible > 0 && cursor_line >= start + visible {
        start = cursor_line + 1 - visible;
    }
    // Horizontal offset keeps the cursor on screen for long lines.
    let text_w = rows[1].width.saturating_sub(6) as usize;
    let h_offset = if cursor_char_col >= text_w && text_w > 0 {
        cursor_char_col + 8 - text_w
    } else {
        0
    };
    let buf = frame.buffer_mut();
    let anchor = game.editor_anchor;
    let cursor_byte = game.editor_cursor;
    let line_starts: Vec<usize> = {
        let mut starts = Vec::with_capacity(total);
        let mut at = 0;
        for line in &all_lines {
            starts.push(at);
            at += line.len() + 1;
        }
        starts
    };
    for row in 0..visible {
        let li = start + row;
        if li >= total {
            break;
        }
        let y = rows[1].y + row as u16;
        let number = format!("{:>4} │ ", li + 1);
        buf.set_stringn(rows[1].x, y, &number, 6, Style::default().fg(pal.dim));
        let line_text: String = all_lines[li]
            .chars()
            .skip(h_offset)
            .collect::<String>()
            .replace('\t', "    ");
        buf.set_stringn(
            rows[1].x + 6,
            y,
            &line_text,
            text_w,
            Style::default().fg(pal.ink),
        );
        // Selection shading: bytes between anchor and cursor.
        if let Some(anchor_byte) = anchor {
            let (lo, hi) = if anchor_byte <= cursor_byte {
                (anchor_byte, cursor_byte)
            } else {
                (cursor_byte, anchor_byte)
            };
            let base = line_starts[li];
            for (ci, (boff, _ch)) in all_lines[li].char_indices().enumerate() {
                let byte = base + boff;
                if byte >= lo && byte < hi && ci >= h_offset {
                    let x = rows[1].x + 6 + (ci - h_offset) as u16;
                    if x < rows[1].right() {
                        buf[(x, y)].set_style(Style::default().add_modifier(Modifier::REVERSED));
                    }
                }
            }
        }
        // The cursor block.
        if li == cursor_line && cursor_char_col >= h_offset {
            let x = rows[1].x + 6 + (cursor_char_col - h_offset) as u16;
            if x < rows[1].right() {
                buf[(x, y)].set_style(Style::default().add_modifier(Modifier::REVERSED));
            }
        }
    }
    // Verdict line.
    let verdict = if game.gate_running {
        let mark = if game.expedition.settings.reduced_motion {
            '◌'
        } else {
            anim::spinner(app.tick)
        };
        format!("{mark} The gate is running: cargo test first, then the clippy lanterns…")
    } else if let Some(record) = game.gate_record() {
        record.to_string()
    } else if game.screen == Screen::Floor2Foe {
        "No verdict yet. The scaffold stands unfinished — re-post the bound, then run the gate."
            .to_string()
    } else {
        "No verdict yet. The scaffold stands unfinished — write the Hoard, then run the gate."
            .to_string()
    };
    frame.render_widget(
        Paragraph::new(format!(
            "line {} of {}   ·   {verdict}",
            cursor_line + 1,
            total
        ))
        .style(Style::default().fg(pal.dim)),
        rows[2],
    );
    // Controls line.
    frame.render_widget(
        Paragraph::new(overlay_controls_line(app, pal)).style(Style::default().fg(pal.dim)),
        rows[3],
    );
}

/// The editor cursor's (line, char column) in the draft.
fn editor_cursor_pos(game: &Game, text: &str) -> (usize, usize) {
    let cursor = game.editor_cursor.min(text.len());
    let before = &text[..cursor];
    let line = before.matches('\n').count();
    let col = before
        .rsplit('\n')
        .next()
        .map(|tail| tail.chars().count())
        .unwrap_or(0);
    (line, col)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{El, Game, Key};
    use crate::state::Expedition;
    use crate::tui::App;
    use crate::tui::art::Art;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    /// Render one frame at 120×40 and read the buffer as text.
    fn render_text(app: &mut App) -> String {
        let backend = TestBackend::new(120, 40);
        let mut terminal = Terminal::new(backend).expect("terminal");
        terminal.draw(|frame| draw(frame, app)).expect("draw");
        let buf = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..40 {
            for x in 0..120 {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    fn fresh_app() -> App {
        App::new(Game::new(), Art::none(false))
    }

    /// Validation (amendment gate): the title at a fixed tick —
    /// name, the eighteen floors, the menu — and the same tick
    /// paints the same frame twice.
    #[test]
    fn title_at_a_fixed_tick() {
        let mut app = fresh_app();
        app.tick = 120;
        let first = render_text(&mut app);
        assert!(first.contains("N I F L H E I M"), "the name stands");
        assert!(
            first.contains("eighteen floors"),
            "current canon on the title"
        );
        assert!(first.contains("Begin the descent"), "the menu offers Begin");
        assert!(
            !first.contains("Continue the expedition"),
            "no save, no Continue"
        );
        let second = render_text(&mut app);
        assert_eq!(first, second, "a fixed tick is a fixed frame");
    }

    /// Validation: a present save offers Continue on the title.
    #[test]
    fn title_with_a_save_offers_continue() {
        let mut app = fresh_app();
        app.game.save_present = true;
        let text = render_text(&mut app);
        assert!(text.contains("Continue the expedition"));
    }

    /// Validation (amendment gate): reduced motion freezes the
    /// animated field — frames at distant ticks are identical —
    /// while full motion lets it drift.
    #[test]
    fn reduced_motion_freezes_the_title() {
        let mut frozen = fresh_app();
        frozen.game.expedition.settings.reduced_motion = true;
        frozen.tick = 0;
        let a = render_text(&mut frozen);
        frozen.tick = 500;
        let b = render_text(&mut frozen);
        assert_eq!(a, b, "reduced motion holds the first frame");

        let mut live = fresh_app();
        live.tick = 0;
        let a = render_text(&mut live);
        live.tick = 500;
        let b = render_text(&mut live);
        assert_ne!(a, b, "full motion drifts between distant ticks");
    }

    /// Validation: the hub renders the floor, its chamber doors
    /// by name, the token, and the controls list.
    #[test]
    fn hub_shows_doors_token_and_controls() {
        let mut app = fresh_app();
        app.game.begin();
        app.game.io = None;
        let text = render_text(&mut app);
        assert!(text.contains(content::FLOOR_NAME), "the floor is named");
        assert!(
            text.contains(content::CHAMBERS[0].name),
            "the first chamber door is named"
        );
        assert!(text.contains('@'), "the token stands in the room");
        assert!(text.contains("Controls"), "the controls list stands");
    }

    /// Validation: a chamber screen names the chamber and its
    /// room, from the content table.
    #[test]
    fn battle_screen_names_the_chamber() {
        let mut app = fresh_app();
        app.game.begin();
        app.game.io = None;
        app.game.activate(El::DoorChamber(0));
        // The held chamber opens its battle (PROGRAMME.md
        // §13); the battle screen names the chamber still.
        assert_eq!(app.game.screen, Screen::Battle);
        let text = render_text(&mut app);
        assert!(text.contains(content::CHAMBERS[0].name));
        assert!(text.contains(content::CHAMBERS[0].room));
    }

    /// Validation: the codex renders the stones an earned
    /// expedition carries, with the Plank Stone's text.
    #[test]
    fn codex_lists_earned_stones() {
        let mut app = fresh_app();
        let fixture = include_str!("../../tests/fixtures/floor7-earned.json");
        let loaded = Expedition::load_json(fixture);
        assert!(loaded.is_ok(), "the fixture parses");
        app.game.on_load_result(loaded);
        app.game.key(Key::Codex);
        let text = render_text(&mut app);
        assert!(text.contains("PRINCIPLE STONES"));
        assert!(
            text.contains(content::PLANK_STONE),
            "the first stone stands"
        );
        assert!(text.contains(content::PLANK_STONE_TEXT), "with its text");
    }

    /// Validation: the chart renders every charted floor —
    /// Floor 12 included, straight from the core's table.
    #[test]
    fn map_charts_every_charted_floor() {
        let mut app = fresh_app();
        app.game.key(Key::Map);
        let text = render_text(&mut app);
        assert!(text.contains("The Ferronia Chart"));
        assert!(text.contains("UNCHARTED"), "a fresh descent is uncharted");
        assert!(text.contains("Floor 12"), "the chart table drives the rows");
        assert!(text.contains("no_std & embedded"), "Floor 12's domain");
    }

    /// Validation: pause lists the settings and the save actions.
    #[test]
    fn pause_lists_settings_and_save_actions() {
        let mut app = fresh_app();
        app.game.begin();
        app.game.io = None;
        app.game.key(Key::Cancel);
        assert_eq!(app.game.overlay, Overlay::Pause);
        let text = render_text(&mut app);
        assert!(text.contains("Text size:"));
        assert!(text.contains("Export the save file"));
        assert!(text.contains("Import a save file"));
        assert!(text.contains("Resume"));
    }

    /// Validation: the editor renders the draft, its position,
    /// and the no-verdict line.
    #[test]
    fn editor_shows_draft_and_verdict_line() {
        let mut app = fresh_app();
        app.game.begin();
        app.game.io = None;
        app.game.screen = Screen::Foe;
        app.game.overlay = Overlay::Editor;
        let text = render_text(&mut app);
        assert!(text.contains("in your own hand"), "the draft is named");
        assert!(text.contains("line 1 of"), "the position stands");
        assert!(text.contains("No verdict yet"), "the verdict line stands");
    }

    /// Validation: the gate record pane stands ready before any
    /// gate has run, in the GUI's own words.
    #[test]
    fn gate_record_before_any_run() {
        let mut app = fresh_app();
        app.game.begin();
        app.game.io = None;
        app.game.screen = Screen::Foe;
        app.game.overlay = Overlay::GateRecord;
        let text = render_text(&mut app);
        assert!(text.contains("The Gate Record"));
        assert!(text.contains("No gate has judged a Hoard yet."));
        assert!(text.contains("No gate has run this session"));
    }

    /// Validation (R3-S6): the TUI's guide carries the floor —
    /// every chamber, the Hoard, every stairs clause, the
    /// chart's status — as the GUI's guide plate does.
    #[test]
    fn guide_body_carries_the_floor() {
        let game = Game::new();
        let body = guide_body(&game);
        for meta in content::CHAMBERS.iter() {
            assert!(body.contains(meta.name), "missing {}", meta.name);
        }
        assert!(body.contains("The Borrowed Hoard — FOE"));
        for (_, clause) in game.expedition.stairs_clauses() {
            assert!(body.contains(&clause), "missing clause {clause}");
        }
        assert!(body.contains("THE FERRONIA CHART — FLOOR 1"));
    }

    /// Validation (shell UI rung): the menu view carries the
    /// place the header row carried, the menu's items, and —
    /// on the hub — the guide's body; and the room view no
    /// longer opens with the standing header line.
    #[test]
    fn menu_view_carries_place_items_and_guide() {
        let mut app = App::new(Game::new(), Art::none(false));
        app.game.activate(El::Begin);
        app.game.overlay = Overlay::None;
        let room = render_text(&mut app);
        assert!(
            !room.starts_with("NIFLHEIM"),
            "the standing header row is gone"
        );
        app.game.key(Key::Menu);
        assert_eq!(app.game.overlay, Overlay::Menu);
        let view = render_text(&mut app);
        assert!(view.contains("NIFLHEIM"), "the place rides the menu");
        for item in ["Floor", "Map", "Log", "Codex", "Pause", "Close"] {
            assert!(view.contains(item), "menu item {item}");
        }
        assert!(
            view.contains("The Borrowed Hoard — FOE"),
            "the guide's body rides the hub's menu"
        );
    }
}
