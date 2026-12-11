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

/// The glyph boundary a barred way wears in the TUI
/// (boundaries rung): a bracketed token drawn from the same
/// gate data the GUI boundary is drawn from — `◆` per standing
/// warden FOE, `◇` per unlit stairs clause (the tally clause
/// carries its count), `■{floor}` for a predecessor floor's
/// slab, `≋` for the gauze, `╪` for the loom's warp, the heart
/// door's chambers as `●`/`○` ticks, `∞{n}` for a chamber's
/// predecessor chain. `None` when the way stands open.
pub fn boundary_token(exp: &crate::state::Expedition, floor: usize) -> Option<String> {
    use crate::state::{ChamberState, FoeState};
    let standing = |state: FoeState| state != FoeState::Fallen;
    let stairs23 = |exp: &crate::state::Expedition| {
        let fallen = [
            exp.floor6.foe.state,
            exp.floor7.foe.state,
            exp.floor8.foe.state,
        ]
        .iter()
        .filter(|s| **s == FoeState::Fallen)
        .count();
        let mut parts = Vec::new();
        if standing(exp.floor4.foe.state) {
            parts.push("◇".to_string());
        }
        if standing(exp.floor5.foe.state) {
            parts.push("◇".to_string());
        }
        if fallen < 2 {
            parts.push(format!("◇{fallen}/2"));
        }
        parts
    };
    let parts: Vec<String> = match floor {
        2 if !exp.floor2_reachable() => vec!["◆".to_string()],
        3 if !exp.floor3_reachable() => [exp.foe.state, exp.floor2.foe.state]
            .iter()
            .filter(|s| standing(**s))
            .map(|_| "◆".to_string())
            .collect(),
        4 if !exp.floor4_reachable() => exp
            .stairs_clauses()
            .iter()
            .filter(|(lit, _)| !lit)
            .map(|_| "◇".to_string())
            .collect(),
        5 if !exp.floor5_reachable() => vec!["≋".to_string(), "■4".to_string()],
        6 if !exp.floor6_reachable() => vec![
            [0, 1, 2]
                .iter()
                .map(|i| {
                    if exp.floor5.chambers[*i].state == ChamberState::Repaired {
                        "●"
                    } else {
                        "○"
                    }
                })
                .collect::<String>(),
        ],
        7 if !exp.floor7_reachable() => vec!["╪".to_string(), "■5".to_string()],
        8 if !exp.floor8_reachable() => {
            let mut v = Vec::new();
            if standing(exp.floor2.foe.state) {
                v.push("◆".to_string());
            }
            v.push("■6".to_string());
            v
        }
        9 if !exp.floor9_reachable() => vec!["■5".to_string()],
        10 if !exp.floor10_reachable() => stairs23(exp),
        11 if !exp.floor11_reachable() => {
            let mut v = stairs23(exp);
            if standing(exp.floor2.foe.state) {
                v.push("◆".to_string());
            }
            v
        }
        12 if !exp.floor12_reachable() => {
            let mut v = stairs23(exp);
            v.push("■5".to_string());
            v
        }
        _ => return None,
    };
    if parts.is_empty() {
        None
    } else {
        Some(format!("[{}]", parts.join("·")))
    }
}

/// "Floor N — name", wearing its glyph boundary when barred.
fn floor_door(exp: &crate::state::Expedition, n: usize, name: &str) -> String {
    match boundary_token(exp, n) {
        Some(token) => format!("Floor {n} — {name} {token}"),
        None => format!("Floor {n} — {name}"),
    }
}

/// Whether a chamber door is chain-locked: the core's own
/// rule, predecessor unrepaired (chain-locked floors only).
fn chain_locked<P: ChamberProgress>(chambers: &[P], index: u8) -> bool {
    let i = usize::from(index);
    i > 0
        && chambers
            .get(i - 1)
            .is_some_and(|p| p.state() != ChamberState::Repaired)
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
        El::TabMenu => "Menu".to_string(),
        El::PauseBtn => "Pause".to_string(),
        El::Chip(verb) => verb_chip(verb),
        El::Seal => "Press the seal".to_string(),
        El::SealConfirm => "Confirm the strike".to_string(),
        El::SealCancel => "Stand the seal down".to_string(),
        El::EditorOpen => "Open the draft editor".to_string(),
        El::RunGate => "Run the gate".to_string(),
        El::FileSnippet => "File the action".to_string(),
        El::BattleWithdraw => "Withdraw from the fight".to_string(),
        El::BattleTarget(index) => match crate::content::chamber_encounter(1, 0)
            .and_then(|def| def.monsters.get(usize::from(index)))
        {
            Some(monster) => format!("Target: {}", monster.name),
            None => "Target the monster".to_string(),
        },
        El::BattleAlly(actor) => {
            format!(
                "Mend target: {}",
                crate::state::battle_actor_name(1, usize::from(actor))
            )
        }
        El::BattleAction(actor, kind) => {
            let who = crate::state::battle_actor_name(1, usize::from(actor));
            match kind {
                0 | 1 => match crate::content::chamber_actions(1, 0) {
                    Some(actions) => {
                        let action = &actions[usize::from(actor) * 2 + usize::from(kind)];
                        format!("{who}: {} (base {})", action.name, action.base)
                    }
                    None => format!("{who}: act"),
                },
                2 => format!("{who}: Write in — high risk, high reward"),
                _ => format!("{who}: Hold (+{} poise)", crate::battle::HOLD_RECOVER),
            }
        }
        El::GateRecordBtn => "The gate record".to_string(),
        El::F3Lantern(0) => "Lantern: format".to_string(),
        El::F3Lantern(_) => "Lantern: lint".to_string(),
        El::DoorStairs => "The stairs".to_string(),
        // Chamber doors, one per floor, named from the tables.
        El::DoorChamber(i) => door_label(
            content::CHAMBERS,
            i,
            exp.chambers.get(usize::from(i)),
            chain_locked(&exp.chambers, i),
        ),
        El::Floor2Door(i) => door_label(
            content::MENAGERIE_CHAMBERS,
            i,
            exp.floor2.chambers.get(usize::from(i)),
            chain_locked(&exp.floor2.chambers, i),
        ),
        El::Floor3Door(i) => door_label(
            content::GATEHOUSE_CHAMBERS,
            i,
            exp.floor3.chambers.get(usize::from(i)),
            false,
        ),
        El::Floor4Door(i) => door_label(
            content::FOUNDATION_CHAMBERS,
            i,
            exp.floor4.chambers.get(usize::from(i)),
            false,
        ),
        El::Floor5Door(i) => door_label(
            content::VEIL_CHAMBERS,
            i,
            exp.floor5.chambers.get(usize::from(i)),
            false,
        ),
        El::Floor6Door(i) => door_label(
            content::LOCK_CHAMBERS,
            i,
            exp.floor6.chambers.get(usize::from(i)),
            false,
        ),
        El::Floor7Door(i) => door_label(
            content::LOOM_CHAMBERS,
            i,
            exp.floor7.chambers.get(usize::from(i)),
            false,
        ),
        El::Floor8Door(i) => door_label(
            content::HOUR_CHAMBERS,
            i,
            exp.floor8.chambers.get(usize::from(i)),
            chain_locked(&exp.floor8.chambers, i),
        ),
        El::Floor9Door(i) => door_label(
            content::HOARD_CHAMBERS,
            i,
            exp.floor9.chambers.get(usize::from(i)),
            chain_locked(&exp.floor9.chambers, i),
        ),
        El::Floor10Door(i) => door_label(
            content::TREATY_CHAMBERS,
            i,
            exp.floor10.chambers.get(usize::from(i)),
            chain_locked(&exp.floor10.chambers, i),
        ),
        El::Floor11Door(i) => door_label(
            content::RUNE_CHAMBERS,
            i,
            exp.floor11.chambers.get(usize::from(i)),
            chain_locked(&exp.floor11.chambers, i),
        ),
        El::Floor12Door(i) => door_label(
            content::CELL_CHAMBERS,
            i,
            exp.floor12.chambers.get(usize::from(i)),
            chain_locked(&exp.floor12.chambers, i),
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
        El::DoorFloor2 => floor_door(exp, 2, content::FLOOR2_NAME),
        El::DoorFloor3 => floor_door(exp, 3, content::FLOOR3_NAME),
        El::DoorFloor4 => floor_door(exp, 4, content::FLOOR4_NAME),
        El::DoorFloor5 => floor_door(exp, 5, content::FLOOR5_NAME),
        El::DoorFloor6 => floor_door(exp, 6, content::FLOOR6_NAME),
        El::DoorFloor7 => floor_door(exp, 7, content::FLOOR7_NAME),
        El::DoorFloor8 => floor_door(exp, 8, content::FLOOR8_NAME),
        El::DoorFloor9 => floor_door(exp, 9, content::FLOOR9_NAME),
        El::DoorFloor10 => floor_door(exp, 10, content::FLOOR10_NAME),
        El::DoorFloor11 => floor_door(exp, 11, content::FLOOR11_NAME),
        El::DoorFloor12 => floor_door(exp, 12, content::FLOOR12_NAME),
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
    locked: bool,
) -> String {
    let meta = table.get(usize::from(index));
    let name = meta.map_or("Chamber", |m| m.name);
    let suffix = progress.map_or("", |p| chamber_suffix(p.state()));
    // A chain-locked chamber wears its chain token: the
    // predecessor's numeral after the link glyph.
    let chain = if locked {
        format!(" [∞{index}]")
    } else {
        String::new()
    };
    format!("{name}{suffix}{chain}")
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
        // Floor 2's second chamber is chain-locked on a fresh
        // expedition: the label names its chamber and wears
        // its predecessor's chain token (boundaries rung).
        assert_eq!(
            label2,
            format!("{} [∞1]", content::MENAGERIE_CHAMBERS[1].name)
        );
    }

    /// Validation: a barred floor door says so.
    #[test]
    fn barred_floor_doors_say_so() {
        let game = Game::new();
        let authored = Vec::new();
        let label = el_label(&game, El::DoorFloor2, &authored);
        // The word is gone; the door wears its warden's seal.
        assert!(label.contains("[◆]"), "fresh expedition: {label}");
        assert!(!label.contains("barred"), "fresh expedition: {label}");
    }

    /// Adversarial: the token follows the gate data — Floor 3
    /// counts both standing wardens, and a fallen warden's seal
    /// leaves the token.
    #[test]
    fn boundary_tokens_follow_the_wardens() {
        let mut game = Game::new();
        let authored = Vec::new();
        let label = el_label(&game, El::DoorFloor3, &authored);
        assert!(label.contains("[◆·◆]"), "both standing: {label}");
        game.expedition.foe.state = crate::state::FoeState::Fallen;
        let label = el_label(&game, El::DoorFloor3, &authored);
        assert!(label.contains("[◆]"), "one fallen: {label}");
        game.expedition.floor2.foe.state = crate::state::FoeState::Fallen;
        let label = el_label(&game, El::DoorFloor3, &authored);
        assert!(!label.contains('['), "both fallen, door open: {label}");
    }

    /// Validation: a chain-locked chamber label carries its
    /// predecessor's numeral; an unlocked one does not.
    #[test]
    fn locked_chamber_labels_carry_the_chain() {
        let game = Game::new();
        let authored = Vec::new();
        let label = el_label(&game, El::DoorChamber(2), &authored);
        assert!(label.contains("[∞2]"), "chamber 3 fresh: {label}");
        let label = el_label(&game, El::DoorChamber(0), &authored);
        assert!(!label.contains('∞'), "chamber 1 is never chained: {label}");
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
