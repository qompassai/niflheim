//! Keyboard translation: crossterm events become intents — the
//! game's own abstract keys, editor edits, text scrolling, or
//! quit. The mapping mirrors the Bevy shell's two channels
//! (abstract keys outside the editor, real text inside it), with
//! the TUI's additions the commission names: hjkl movement and
//! `q` to quit. Pure and unit-tested; the app loop only executes
//! what this module decides.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::game::Key as GameKey;

/// Which input channel a key event belongs to, decided by the
/// game's overlay state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputMode {
    /// No overlay (or a non-text overlay): abstract game keys.
    Normal,
    /// The code editor stands open. `text` says the draft area
    /// holds the focus: text keys edit there, while on one of the
    /// editor's buttons the same keys drive the focus instead —
    /// the split the core's two channels (abstract keys, editor
    /// text) need when one keyboard carries both. The GUI gives
    /// the buttons to the mouse; the TUI must reach them by key,
    /// so Tab cycles the editor's controls like everywhere else
    /// and the draft takes its indent in spaces.
    Editor { text: bool },
    /// A scrollable text overlay (reading, log, codex, record):
    /// abstract keys plus TUI-side scrolling.
    TextScroll,
}

/// One decided action from one key event.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Intent {
    /// Feed the game's abstract key handler.
    GameKey(GameKey),
    /// Insert text into the editor draft.
    EditorInsert(String),
    /// Delete the character before the editor cursor.
    EditorBackspace,
    /// Delete the character after the editor cursor.
    EditorDelete,
    /// Move the editor cursor (direction, extend selection).
    EditorMove(GameKey, bool),
    /// Move the editor cursor to a line edge (end when true).
    EditorLineEdge(bool),
    /// Select the whole draft.
    EditorSelectAll,
    /// Scroll a text overlay up by `n` lines.
    ScrollUp(u16),
    /// Scroll a text overlay down by `n` lines.
    ScrollDown(u16),
    /// Leave the front end.
    Quit,
    /// The event decides nothing (releases, unmapped keys).
    None,
}

/// Translate one crossterm key event under `mode`. Key releases
/// are ignored, as the shell's polled input ignores them; presses
/// and repeats both act, so held keys keep walking and deleting.
pub fn map_key(event: KeyEvent, mode: InputMode) -> Intent {
    if event.kind == KeyEventKind::Release {
        return Intent::None;
    }
    match mode {
        InputMode::Editor { text } => map_editor_key(event, text),
        InputMode::Normal => map_normal_key(event, false),
        InputMode::TextScroll => map_normal_key(event, true),
    }
}

/// The editor's two channels in one key stream. Escape always
/// routes to the game's cancel (which closes the editor) and
/// Tab always cycles the editor's controls, as the core's
/// abstract keyboard has it. With the draft focused, the rest
/// edits text, mirroring the Bevy shell's editor input; with a
/// button focused, Enter confirms it and text keys stay silent,
/// as the shell's abstract channel is silent there.
fn map_editor_key(event: KeyEvent, text: bool) -> Intent {
    let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
    let shift = event.modifiers.contains(KeyModifiers::SHIFT);
    if event.code == KeyCode::Esc {
        return Intent::GameKey(GameKey::Cancel);
    }
    if event.code == KeyCode::Tab {
        return Intent::GameKey(GameKey::Tab);
    }
    if !text {
        return match event.code {
            KeyCode::Enter => Intent::GameKey(GameKey::Confirm),
            KeyCode::Up => Intent::GameKey(GameKey::Up),
            KeyCode::Down => Intent::GameKey(GameKey::Down),
            KeyCode::Left => Intent::GameKey(GameKey::Left),
            KeyCode::Right => Intent::GameKey(GameKey::Right),
            _ => Intent::None,
        };
    }
    match event.code {
        KeyCode::Backspace => Intent::EditorBackspace,
        KeyCode::Delete => Intent::EditorDelete,
        KeyCode::Left => Intent::EditorMove(GameKey::Left, shift),
        KeyCode::Right => Intent::EditorMove(GameKey::Right, shift),
        KeyCode::Up => Intent::EditorMove(GameKey::Up, shift),
        KeyCode::Down => Intent::EditorMove(GameKey::Down, shift),
        KeyCode::Home => Intent::EditorLineEdge(false),
        KeyCode::End => Intent::EditorLineEdge(true),
        KeyCode::Enter => Intent::EditorInsert("\n".to_string()),
        KeyCode::Char('a') | KeyCode::Char('A') if ctrl => Intent::EditorSelectAll,
        KeyCode::Char(c) if !ctrl && !c.is_control() => Intent::EditorInsert(c.to_string()),
        _ => Intent::None,
    }
}

/// The abstract-key channel. `scroll` adds the text-overlay
/// scrolling keys (arrows and page keys) on top.
fn map_normal_key(event: KeyEvent, scroll: bool) -> Intent {
    let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
    match event.code {
        KeyCode::Char('c') if ctrl => Intent::Quit,
        KeyCode::Char('q') if !ctrl => Intent::Quit,
        KeyCode::Esc => Intent::GameKey(GameKey::Cancel),
        KeyCode::Enter => Intent::GameKey(GameKey::Confirm),
        KeyCode::Tab => Intent::GameKey(GameKey::Tab),
        KeyCode::PageUp if scroll => Intent::ScrollUp(10),
        KeyCode::PageDown if scroll => Intent::ScrollDown(10),
        KeyCode::Up => {
            if scroll {
                Intent::ScrollUp(1)
            } else {
                Intent::GameKey(GameKey::Up)
            }
        }
        KeyCode::Down => {
            if scroll {
                Intent::ScrollDown(1)
            } else {
                Intent::GameKey(GameKey::Down)
            }
        }
        KeyCode::Left => Intent::GameKey(GameKey::Left),
        KeyCode::Right => Intent::GameKey(GameKey::Right),
        KeyCode::Char('w') => Intent::GameKey(GameKey::Up),
        KeyCode::Char('s') => Intent::GameKey(GameKey::Down),
        KeyCode::Char('a') => Intent::GameKey(GameKey::Left),
        KeyCode::Char('d') => Intent::GameKey(GameKey::Right),
        KeyCode::Char('k') => {
            if scroll {
                Intent::ScrollUp(1)
            } else {
                Intent::GameKey(GameKey::Up)
            }
        }
        KeyCode::Char('j') => {
            if scroll {
                Intent::ScrollDown(1)
            } else {
                Intent::GameKey(GameKey::Down)
            }
        }
        KeyCode::Char('h') => Intent::GameKey(GameKey::Left),
        KeyCode::Char('l') => Intent::GameKey(GameKey::Right),
        KeyCode::Char('e') => Intent::GameKey(GameKey::Examine),
        KeyCode::Char('r') => Intent::GameKey(GameKey::Read),
        KeyCode::Char('n') => Intent::GameKey(GameKey::Enumerate),
        KeyCode::Char('x') => Intent::GameKey(GameKey::Exhibit),
        KeyCode::Char('?') | KeyCode::Char('H') => Intent::GameKey(GameKey::Hint),
        KeyCode::Char('m') => Intent::GameKey(GameKey::Map),
        KeyCode::Char('L') => Intent::GameKey(GameKey::Log),
        KeyCode::Char('c') => Intent::GameKey(GameKey::Codex),
        KeyCode::Char('g') => Intent::GameKey(GameKey::Guide),
        _ => Intent::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn press_mods(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, mods)
    }

    /// Validation: movement arrives by arrows, WASD, and hjkl.
    #[test]
    fn movement_keys_map_in_all_three_schemes() {
        for (code, want) in [
            (KeyCode::Up, GameKey::Up),
            (KeyCode::Down, GameKey::Down),
            (KeyCode::Left, GameKey::Left),
            (KeyCode::Right, GameKey::Right),
        ] {
            assert_eq!(
                map_key(press(code), InputMode::Normal),
                Intent::GameKey(want)
            );
        }
        for (c, want) in [
            ('w', GameKey::Up),
            ('s', GameKey::Down),
            ('a', GameKey::Left),
            ('d', GameKey::Right),
            ('k', GameKey::Up),
            ('j', GameKey::Down),
            ('h', GameKey::Left),
            ('l', GameKey::Right),
        ] {
            assert_eq!(
                map_key(press(KeyCode::Char(c)), InputMode::Normal),
                Intent::GameKey(want),
                "char {c}"
            );
        }
    }

    /// Validation: verbs and overlays ride their shell letters;
    /// the two collisions hjkl creates (h, l) resolve to movement,
    /// with the overlays moved to the shifted letters.
    #[test]
    fn verbs_and_overlays_map() {
        for (c, want) in [
            ('e', GameKey::Examine),
            ('r', GameKey::Read),
            ('n', GameKey::Enumerate),
            ('x', GameKey::Exhibit),
            ('m', GameKey::Map),
            ('c', GameKey::Codex),
            ('g', GameKey::Guide),
            ('?', GameKey::Hint),
            ('H', GameKey::Hint),
            ('L', GameKey::Log),
        ] {
            assert_eq!(
                map_key(press(KeyCode::Char(c)), InputMode::Normal),
                Intent::GameKey(want),
                "char {c}"
            );
        }
        assert_eq!(
            map_key(press(KeyCode::Enter), InputMode::Normal),
            Intent::GameKey(GameKey::Confirm)
        );
        assert_eq!(
            map_key(press(KeyCode::Tab), InputMode::Normal),
            Intent::GameKey(GameKey::Tab)
        );
        assert_eq!(
            map_key(press(KeyCode::Esc), InputMode::Normal),
            Intent::GameKey(GameKey::Cancel)
        );
    }

    /// Validation: quit is `q` or Ctrl-C outside the editor, and
    /// never a bare letter inside it.
    #[test]
    fn quit_mapping_respects_the_editor() {
        assert_eq!(
            map_key(press(KeyCode::Char('q')), InputMode::Normal),
            Intent::Quit
        );
        assert_eq!(
            map_key(
                press_mods(KeyCode::Char('c'), KeyModifiers::CONTROL),
                InputMode::Normal
            ),
            Intent::Quit
        );
        assert_eq!(
            map_key(press(KeyCode::Char('q')), InputMode::Editor { text: true }),
            Intent::EditorInsert("q".to_string())
        );
        // On a button, q is not text and not quit either.
        assert_eq!(
            map_key(press(KeyCode::Char('q')), InputMode::Editor { text: false }),
            Intent::None
        );
    }

    /// Validation: with the draft focused, the editor channel
    /// edits — text inserts, the editing keys move and delete,
    /// Ctrl-A selects all, and Escape routes to the game's
    /// cancel (which closes it). Tab is the exception: it cycles
    /// the editor's controls, so the gate button stays reachable
    /// by keyboard alone.
    #[test]
    fn editor_keys_edit() {
        let mode = InputMode::Editor { text: true };
        assert_eq!(
            map_key(press(KeyCode::Char('x')), mode),
            Intent::EditorInsert("x".to_string())
        );
        assert_eq!(
            map_key(press(KeyCode::Backspace), mode),
            Intent::EditorBackspace
        );
        assert_eq!(map_key(press(KeyCode::Delete), mode), Intent::EditorDelete);
        assert_eq!(
            map_key(press(KeyCode::Enter), mode),
            Intent::EditorInsert("\n".to_string())
        );
        assert_eq!(
            map_key(press(KeyCode::Tab), mode),
            Intent::GameKey(GameKey::Tab)
        );
        assert_eq!(
            map_key(press_mods(KeyCode::Left, KeyModifiers::SHIFT), mode),
            Intent::EditorMove(GameKey::Left, true)
        );
        assert_eq!(
            map_key(press_mods(KeyCode::Char('a'), KeyModifiers::CONTROL), mode),
            Intent::EditorSelectAll
        );
        assert_eq!(
            map_key(press(KeyCode::Esc), mode),
            Intent::GameKey(GameKey::Cancel)
        );
        // Ctrl chords never leak into the draft as text.
        assert_eq!(
            map_key(press_mods(KeyCode::Char('x'), KeyModifiers::CONTROL), mode),
            Intent::None
        );
    }

    /// Validation: with one of the editor's buttons focused, Tab
    /// keeps cycling and Enter confirms the button — the path
    /// that runs the gate by keyboard alone — while text keys
    /// stay silent instead of leaking into the draft.
    #[test]
    fn editor_buttons_take_tab_and_enter() {
        let mode = InputMode::Editor { text: false };
        assert_eq!(
            map_key(press(KeyCode::Tab), mode),
            Intent::GameKey(GameKey::Tab)
        );
        assert_eq!(
            map_key(press(KeyCode::Enter), mode),
            Intent::GameKey(GameKey::Confirm)
        );
        assert_eq!(map_key(press(KeyCode::Char('x')), mode), Intent::None);
        assert_eq!(map_key(press(KeyCode::Backspace), mode), Intent::None);
        assert_eq!(
            map_key(press(KeyCode::Up), mode),
            Intent::GameKey(GameKey::Up)
        );
        assert_eq!(
            map_key(press(KeyCode::Esc), mode),
            Intent::GameKey(GameKey::Cancel)
        );
    }

    /// Validation: text overlays scroll with arrows, j/k, and page
    /// keys, while Tab/Enter/Esc keep their game meanings.
    #[test]
    fn text_scroll_mode_scrolls() {
        assert_eq!(
            map_key(press(KeyCode::Up), InputMode::TextScroll),
            Intent::ScrollUp(1)
        );
        assert_eq!(
            map_key(press(KeyCode::Char('j')), InputMode::TextScroll),
            Intent::ScrollDown(1)
        );
        assert_eq!(
            map_key(press(KeyCode::PageDown), InputMode::TextScroll),
            Intent::ScrollDown(10)
        );
        assert_eq!(
            map_key(press(KeyCode::Esc), InputMode::TextScroll),
            Intent::GameKey(GameKey::Cancel)
        );
        assert_eq!(
            map_key(press(KeyCode::Char('h')), InputMode::TextScroll),
            Intent::GameKey(GameKey::Left)
        );
    }

    /// Adversarial: releases decide nothing in any mode.
    #[test]
    fn releases_are_ignored() {
        let release = KeyEvent::new_with_kind(
            KeyCode::Char('q'),
            KeyModifiers::NONE,
            KeyEventKind::Release,
        );
        assert_eq!(map_key(release, InputMode::Normal), Intent::None);
        assert_eq!(
            map_key(release, InputMode::Editor { text: true }),
            Intent::None
        );
    }
}
