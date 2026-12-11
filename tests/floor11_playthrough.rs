//! Floor 11 whole-floor GUI playthrough (Commission 3 evidence):
//! pointer-earns all five chambers and the FOE through the real
//! layout/hit-test/pointer path, from the floor7-earned fixture.
use niflheim::game::*;
use niflheim::state::{Expedition, FoeState};
use niflheim::{content, puzzles};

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
        "fixtures/floor7-earned.json"
    )));
    assert_eq!(
        g.expedition.floor11,
        niflheim::state::Floor11Progress::new()
    );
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
fn scriptorium(g: &mut Game) {
    click(g, El::Floor11Door(1));
    for (page, key) in content::RUNE_MARKS_KEY.iter().enumerate() {
        click(g, El::F11ReadPage(page as u8));
        close(g);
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
    close(g);
    repair(g);
    click(g, El::F11Return);
}
fn gallery(g: &mut Game) {
    click(g, El::Floor11Door(4));
    click(g, El::F11Watch);
    close(g);
    for (exhibit, target) in content::GALLERY_MATCHES.iter().enumerate() {
        for _ in 0..*target {
            click(g, El::F11Match(exhibit as u8));
        }
    }
    click(g, El::F11Gentle);
    click(g, El::F11Panic);
    click(g, El::F11Judge);
    close(g);
    repair(g);
    click(g, El::F11Return);
}
fn foe(g: &mut Game) {
    use RuneAction::*;
    click(g, El::DoorFoe11);
    assert_eq!(g.screen, Screen::Floor11Foe);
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
    for (i, v) in content::FOE_TABLE.iter().enumerate() {
        for _ in 0..usize::from(*v) + 1 {
            click(g, El::F11Foe(Table(i as u8)));
        }
    }
    click(g, El::Chip(Verb::Prove));
    assert_eq!(g.expedition.floor11.foe.state, FoeState::Exposed);
    click(g, El::Seal);
    assert!(g.seal_armed(), "{}", g.status);
    click(g, El::SealConfirm);
}

#[test]
fn floor11_whole_floor_playthrough() {
    let mut g = ready();
    die(&mut g);
    scriptorium(&mut g);
    press(&mut g);
    derive(&mut g);
    gallery(&mut g);
    assert_eq!(g.expedition.floor11_chambers_repaired(), 5);
    assert!(!g.expedition.floor11_complete());
    foe(&mut g);
    assert!(g.expedition.floor11_complete());
    assert_eq!(g.expedition.floor11.foe.state, FoeState::Fallen);
    assert!(
        g.expedition
            .codex
            .iter()
            .any(|s| s == content::RUNESTONE_TEXT),
        "the Runestone enters the codex"
    );
    assert!(
        g.expedition.pack.iter().any(|s| s == "The Runesmith's Die"),
        "the loot enters the pack"
    );
    let json = g.expedition.save_json().unwrap();
    let loaded = Expedition::load_json(&json).unwrap();
    assert_eq!(loaded, g.expedition);
    assert_eq!(loaded.save_json().unwrap(), json);
}

#[test]
fn floor11_foe_door_is_barred_before_the_five_repairs() {
    let mut g = ready();
    click(&mut g, El::DoorFoe11);
    assert_eq!(g.screen, Screen::Floor11Hub);
    assert!(
        g.status.contains("Repair all five chambers"),
        "the refusal names its condition: {}",
        g.status
    );
}
