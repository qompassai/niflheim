//! Element labels: what the TUI calls each interactive element
//! the core's layout produces. Labels derive from core data —
//! the content tables (chamber and floor names), the expedition
//! (door states, settings values), and, on Floors 8–12, the
//! label-carrying control lists `game` itself publishes. A
//! humanised fallback covers the long tail, so every element the
//! core can focus also has a name on screen.

use crate::content;
use crate::game::{El, Game, Verb};
use crate::state::ChamberState;

/// The label-carrying control lists for the current screen, where
/// `game` publishes them (Floors 8–12 chambers and FOEs). Empty
/// elsewhere: those floors' labels derive from the tables below.
/// A plain list, not a map: `El` is `Eq` but not `Hash`, and the
/// lists are short enough that a linear lookup is nothing.
pub fn authored_labels(game: &Game) -> Vec<(El, String)> {
    use crate::game::Screen;
    match game.screen {
        Screen::Floor8Chamber(i) => crate::game::floor8_controls(game, i),
        Screen::Floor8Foe => crate::game::floor8_foe_controls(game),
        Screen::Floor9Chamber(i) => crate::game::floor9_controls(game, i),
        Screen::Floor9Foe => crate::game::floor9_foe_controls(game),
        Screen::Floor10Chamber(i) => crate::game::floor10_controls(game, i),
        Screen::Floor10Foe => crate::game::floor10_foe_controls(game),
        Screen::Floor11Chamber(i) => crate::game::floor11_controls(game, i),
        Screen::Floor11Foe => crate::game::floor11_foe_controls(game),
        Screen::Floor12Chamber(i) => crate::game::floor12_controls(game, i),
        Screen::Floor12Foe => crate::game::floor12_foe_controls(game),
        _ => Vec::new(),
    }
    .into_iter()
    .map(|(el, _rect, label)| (el, label))
    .collect()
}

/// A chamber door's state suffix: repaired fills the square.
fn chamber_suffix(state: ChamberState) -> &'static str {
    match state {
        ChamberState::Repaired => " ✓",
        ChamberState::Diagnosed => " …",
        ChamberState::Unworked => "",
    }
}

/// A FOE door's state suffix.
fn foe_suffix(state: crate::state::FoeState) -> &'static str {
    match state {
        crate::state::FoeState::Fallen => " — fallen ✓",
        crate::state::FoeState::Exposed => " — exposed",
        crate::state::FoeState::Standing => "",
    }
}

/// "Floor N — name", with a barred note when the way is shut.
fn floor_door(n: usize, name: &str, reachable: bool) -> String {
    if reachable {
        format!("Floor {n} — {name}")
    } else {
        format!("Floor {n} — {name} (barred)")
    }
}

/// The label for one element, in the player's language.
pub fn el_label(game: &Game, el: El, authored: &[(El, String)]) -> String {
    if let Some((_, label)) = authored.iter().find(|(candidate, _)| *candidate == el) {
        return label.clone();
    }
    let exp = &game.expedition;
    let settings = &exp.settings;
    match el {
        El::Begin => "Begin the descent".to_string(),
        El::Continue => "Continue the expedition".to_string(),
        El::Setting(0) => format!("Text size: {}", settings.text_scale.label()),
        El::Setting(1) => format!(
            "High contrast: {}",
            if settings.high_contrast { "On" } else { "Off" }
        ),
        El::Setting(2) => format!(
            "Reduced motion: {}",
            if settings.reduced_motion { "On" } else { "Off" }
        ),
        El::ReadingScale => format!("Text: {}", settings.text_scale.label()),
        El::Export => "Export the save file".to_string(),
        El::Import => "Import a save file".to_string(),
        El::Resume => "Resume".to_string(),
        El::OverlayClose => "Close".to_string(),
        El::TabFloor => "Floor".to_string(),
        El::TabMap => "Map".to_string(),
        El::TabLog => "Log".to_string(),
        El::TabCodex => "Codex".to_string(),
        El::TabGuide => "Guide".to_string(),
        El::PauseBtn => "Pause".to_string(),
        El::Chip(verb) => verb_chip(verb),
        El::Seal => "Press the seal".to_string(),
        El::SealConfirm => "Confirm the strike".to_string(),
        El::SealCancel => "Stand the seal down".to_string(),
        El::EditorOpen => "Open the draft editor".to_string(),
        El::RunGate => "Run the gate".to_string(),
        El::GateRecordBtn => "The gate record".to_string(),
        El::F3Lantern(0) => "Lantern: format".to_string(),
        El::F3Lantern(_) => "Lantern: lint".to_string(),
        El::DoorStairs => "The stairs".to_string(),
        // Chamber doors, one per floor, named from the tables.
        El::DoorChamber(i) => door_label(content::CHAMBERS, i, exp.chambers.get(usize::from(i))),
        El::Floor2Door(i) => door_label(
            content::MENAGERIE_CHAMBERS,
            i,
            exp.floor2.chambers.get(usize::from(i)),
        ),
        El::Floor3Door(i) => door_label(
            content::GATEHOUSE_CHAMBERS,
            i,
            exp.floor3.chambers.get(usize::from(i)),
        ),
        El::Floor4Door(i) => door_label(
            content::FOUNDATION_CHAMBERS,
            i,
            exp.floor4.chambers.get(usize::from(i)),
        ),
        El::Floor5Door(i) => door_label(
            content::VEIL_CHAMBERS,
            i,
            exp.floor5.chambers.get(usize::from(i)),
        ),
        El::Floor6Door(i) => door_label(
            content::LOCK_CHAMBERS,
            i,
            exp.floor6.chambers.get(usize::from(i)),
        ),
        El::Floor7Door(i) => door_label(
            content::LOOM_CHAMBERS,
            i,
            exp.floor7.chambers.get(usize::from(i)),
        ),
        El::Floor8Door(i) => door_label(
            content::HOUR_CHAMBERS,
            i,
            exp.floor8.chambers.get(usize::from(i)),
        ),
        El::Floor9Door(i) => door_label(
            content::HOARD_CHAMBERS,
            i,
            exp.floor9.chambers.get(usize::from(i)),
        ),
        El::Floor10Door(i) => door_label(
            content::TREATY_CHAMBERS,
            i,
            exp.floor10.chambers.get(usize::from(i)),
        ),
        El::Floor11Door(i) => door_label(
            content::RUNE_CHAMBERS,
            i,
            exp.floor11.chambers.get(usize::from(i)),
        ),
        El::Floor12Door(i) => door_label(
            content::CELL_CHAMBERS,
            i,
            exp.floor12.chambers.get(usize::from(i)),
        ),
        // FOE doors, named where the content tables name them.
        El::DoorFoe => format!("{}{}", content::FOE_NAME, foe_suffix(exp.foe.state)),
        El::DoorFoe2 => format!("{}{}", content::FOE2_NAME, foe_suffix(exp.floor2.foe.state)),
        El::DoorFoe6 => format!("{}{}", content::FOE6_NAME, foe_suffix(exp.floor6.foe.state)),
        El::DoorFoe7 => format!("{}{}", content::FOE7_NAME, foe_suffix(exp.floor7.foe.state)),
        El::DoorFoe8 => format!(
            "The FOE of the Suspended Hour{}",
            foe_suffix(exp.floor8.foe.state)
        ),
        El::DoorFoe9 => format!(
            "The FOE of the Hoard Beneath{}",
            foe_suffix(exp.floor9.foe.state)
        ),
        El::DoorFoe10 => {
            format!("The FOE of the Treaty{}", foe_suffix(exp.floor10.foe.state))
        }
        El::DoorFoe11 => {
            format!(
                "The FOE of the Second Tongue{}",
                foe_suffix(exp.floor11.foe.state)
            )
        }
        El::DoorFoe12 => {
            format!(
                "The FOE of the Cell Without Windows{}",
                foe_suffix(exp.floor12.foe.state)
            )
        }
        // Inter-floor doors.
        El::DoorFloor2 => floor_door(2, content::FLOOR2_NAME, exp.floor2_reachable()),
        El::DoorFloor3 => floor_door(3, content::FLOOR3_NAME, exp.floor3_reachable()),
        El::DoorFloor4 => floor_door(4, content::FLOOR4_NAME, exp.floor4_reachable()),
        El::DoorFloor5 => floor_door(5, content::FLOOR5_NAME, exp.floor5_reachable()),
        El::DoorFloor6 => floor_door(6, content::FLOOR6_NAME, exp.floor6_reachable()),
        El::DoorFloor7 => floor_door(7, content::FLOOR7_NAME, exp.floor7_reachable()),
        El::DoorFloor8 => floor_door(8, content::FLOOR8_NAME, exp.floor8_reachable()),
        El::DoorFloor9 => floor_door(9, content::FLOOR9_NAME, exp.floor9_reachable()),
        El::DoorFloor10 => floor_door(10, content::FLOOR10_NAME, exp.floor10_reachable()),
        El::DoorFloor11 => floor_door(11, content::FLOOR11_NAME, exp.floor11_reachable()),
        El::DoorFloor12 => floor_door(12, content::FLOOR12_NAME, exp.floor12_reachable()),
        // Watches and returns recur on every floor.
        El::F2Watch
        | El::F3Watch
        | El::F4Watch
        | El::F5Watch
        | El::F6Watch
        | El::F7Watch
        | El::F8Watch
        | El::F10Watch
        | El::F11Watch
        | El::F12Watch => "Watch the demonstration".to_string(),
        El::F8Return | El::F9Return | El::F10Return | El::F11Return | El::F12Return => {
            "Return to the hub".to_string()
        }
        El::RosterToggle(i) => format!("Roster group {}", i + 1),
        El::F2HeraldAct(i) => format!("The Herald's letter {}", i + 1),
        _ => humanize(el),
    }
}

/// A chamber door's label: the chamber's name plus its state.
fn door_label(
    table: [content::ChamberMeta; 5],
    index: u8,
    progress: Option<&impl ChamberProgress>,
) -> String {
    let meta = table.get(usize::from(index));
    let name = meta.map_or("Chamber", |m| m.name);
    let suffix = progress.map_or("", |p| chamber_suffix(p.state()));
    format!("{name}{suffix}")
}

/// The chamber-progress shapes differ per floor; this trait is
/// the TUI's own adapter over their common `state` field.
pub trait ChamberProgress {
    /// The chamber's resolution state.
    fn state(&self) -> ChamberState;
}

impl ChamberProgress for crate::state::ChamberProgress {
    fn state(&self) -> ChamberState {
        self.state
    }
}

macro_rules! chamber_progress_impl {
    ($ty:ty) => {
        impl ChamberProgress for $ty {
            fn state(&self) -> ChamberState {
                self.state
            }
        }
    };
}

chamber_progress_impl!(crate::state::Floor2ChamberProgress);
chamber_progress_impl!(crate::state::Floor3ChamberProgress);
chamber_progress_impl!(crate::state::Floor4ChamberProgress);
chamber_progress_impl!(crate::state::Floor5ChamberProgress);
chamber_progress_impl!(crate::state::Floor6ChamberProgress);
chamber_progress_impl!(crate::state::Floor7ChamberProgress);
chamber_progress_impl!(crate::state::Floor8ChamberProgress);
chamber_progress_impl!(crate::state::Floor9ChamberProgress);
chamber_progress_impl!(crate::state::Floor10ChamberProgress);
chamber_progress_impl!(crate::state::Floor11ChamberProgress);
chamber_progress_impl!(crate::state::Floor12ChamberProgress);

/// The verb chips keep the core's own labels.
fn verb_chip(verb: Verb) -> String {
    verb.label().to_string()
}

/// Fallback: turn an element's Debug form into words —
/// `F11Prediction(2)` becomes "F11 Prediction 3". Bare number
/// tokens are index arguments and are shown one-based, as a
/// player counts them; digits inside a name (F11) stay put.
pub fn humanize(el: El) -> String {
    let dbg = format!("{el:?}");
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut prev: Option<char> = None;
    for c in dbg.chars() {
        match c {
            '(' | ')' | ',' | ' ' => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                prev = None;
            }
            c if c.is_ascii_uppercase() => {
                if !word.is_empty()
                    && matches!(prev, Some(p) if p.is_ascii_lowercase() || p.is_ascii_digit())
                {
                    words.push(std::mem::take(&mut word));
                }
                word.push(c);
                prev = Some(c);
            }
            c => {
                word.push(c);
                prev = Some(c);
            }
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
        .iter()
        .map(|w| {
            if !w.is_empty() && w.chars().all(|c| c.is_ascii_digit()) {
                match w.parse::<u32>() {
                    Ok(n) => (n + 1).to_string(),
                    Err(_) => w.clone(),
                }
            } else {
                w.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Game;

    /// Validation: title elements carry their GUI names.
    #[test]
    fn title_labels_match_the_gui() {
        let game = Game::new();
        let authored = Vec::new();
        assert_eq!(el_label(&game, El::Begin, &authored), "Begin the descent");
        assert_eq!(
            el_label(&game, El::Continue, &authored),
            "Continue the expedition"
        );
        assert_eq!(
            el_label(&game, El::Setting(1), &authored),
            "High contrast: Off"
        );
    }

    /// Validation: a Floor 1 chamber door names its chamber from
    /// the content table.
    #[test]
    fn chamber_doors_name_their_chambers() {
        let game = Game::new();
        let authored = Vec::new();
        let label = el_label(&game, El::DoorChamber(0), &authored);
        assert_eq!(label, content::CHAMBERS[0].name);
        let label2 = el_label(&game, El::Floor2Door(1), &authored);
        assert_eq!(label2, content::MENAGERIE_CHAMBERS[1].name);
    }

    /// Validation: a barred floor door says so.
    #[test]
    fn barred_floor_doors_say_so() {
        let game = Game::new();
        let authored = Vec::new();
        let label = el_label(&game, El::DoorFloor2, &authored);
        assert!(label.contains("barred"), "fresh expedition: {label}");
    }

    /// Validation: the humanised fallback reads as words and
    /// never leaks Debug punctuation.
    #[test]
    fn humanize_reads_as_words() {
        let label = humanize(El::F11Prediction(2));
        assert!(!label.contains('(') && !label.contains(')'), "{label}");
        assert!(label.contains("Prediction"), "{label}");
        assert_eq!(humanize(El::F9Judge), "F9 Judge");
    }

    /// Validation: authored labels (Floors 8–11) win over the
    /// fallback when the screen publishes them.
    #[test]
    fn authored_labels_take_precedence() {
        let game = Game::new();
        let authored = vec![(El::Begin, "Authored".to_string())];
        assert_eq!(el_label(&game, El::Begin, &authored), "Authored");
    }
}
