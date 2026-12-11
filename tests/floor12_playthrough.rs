//! Floor 12 whole-floor GUI playthrough (Part B evidence):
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
        g.expedition.floor12,
        niflheim::state::Floor12Progress::new()
    );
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
    for (i, verdict) in content::CELL_AUDIT_KEY.iter().enumerate() {
        if *verdict == 1 {
            click(g, El::F12Audit(i as u8));
        }
    }
    click(g, El::F12Port);
    click(g, El::F12Judge);
    close(g);
    repair(g);
    click(g, El::F12Return);
}
fn panic_doors(g: &mut Game) {
    click(g, El::Floor12Door(1));
    click(g, El::F12Watch);
    close(g);
    for step in 0..3u8 {
        click(g, El::F12Boot(step));
    }
    click(g, El::F12Panic);
    repair(g);
    click(g, El::F12Return);
}
fn volatile_door(g: &mut Game) {
    click(g, El::Floor12Door(2));
    click(g, El::F12Watch);
    close(g);
    for touch in 0..4u8 {
        click(g, El::F12Op(touch));
    }
    click(g, El::F12Twin);
    click(g, El::F12NameClass(content::DOOR_CLASS_INDEX));
    click(g, El::F12Judge);
    close(g);
    repair(g);
    click(g, El::F12Return);
}
fn storm_bell(g: &mut Game) {
    click(g, El::Floor12Door(3));
    click(g, El::F12Watch);
    close(g);
    for beat in 0..6u8 {
        click(g, El::F12Beat(beat));
    }
    click(g, El::F12Judge);
    close(g);
    repair(g);
    click(g, El::F12Return);
}
fn two_roads(g: &mut Game) {
    click(g, El::Floor12Door(4));
    click(g, El::F12Watch);
    close(g);
    click(g, El::F12Road(0));
    click(g, El::F12Road(1));
    // The comparison is driven, not typed: both readings are
    // the stream's total.
    assert_eq!(puzzles::road_readings(), [12, 12]);
    click(g, El::F12Compare);
    close(g);
    repair(g);
    click(g, El::F12Return);
}
fn foe(g: &mut Game) {
    use CellAction::*;
    click(g, El::DoorFoe12);
    assert_eq!(g.screen, Screen::Floor12Foe);
    for i in 0..3u8 {
        click(g, El::F12Foe(Exhibit(i)));
    }
    for i in 0..5u8 {
        click(g, El::F12Foe(LogLine(i)));
    }
    click(g, El::F12Foe(OfferHalf));
    assert!(g.expedition.floor12.foe.half_refused);
    for i in 0..4u8 {
        click(g, El::F12Foe(Part(i)));
    }
    assert!(g.expedition.floor12.foe.gate_passed);
    click(g, El::Chip(Verb::Prove));
    assert_eq!(g.expedition.floor12.foe.state, FoeState::Exposed);
    click(g, El::Seal);
    assert!(g.seal_armed(), "{}", g.status);
    click(g, El::SealConfirm);
}

#[test]
fn floor12_whole_floor_playthrough() {
    let mut g = ready();
    quarry(&mut g);
    panic_doors(&mut g);
    volatile_door(&mut g);
    storm_bell(&mut g);
    two_roads(&mut g);
    assert_eq!(g.expedition.floor12_chambers_repaired(), 5);
    assert!(!g.expedition.floor12_complete());
    foe(&mut g);
    assert!(g.expedition.floor12_complete());
    assert_eq!(g.expedition.floor12.foe.state, FoeState::Fallen);
    assert!(
        g.expedition
            .codex
            .iter()
            .any(|s| s == content::CELLSTONE_TEXT),
        "the Cellstone enters the codex"
    );
    assert!(
        g.expedition
            .pack
            .iter()
            .any(|s| s == "The Anchorite's Cell"),
        "the loot enters the pack"
    );
    let json = g.expedition.save_json().unwrap();
    let loaded = Expedition::load_json(&json).unwrap();
    assert_eq!(loaded, g.expedition);
    assert_eq!(loaded.save_json().unwrap(), json);
}

#[test]
fn floor12_foe_door_is_barred_before_the_five_repairs() {
    let mut g = ready();
    click(&mut g, El::DoorFoe12);
    assert_eq!(g.screen, Screen::Floor12Hub);
    assert!(
        g.status.contains("Repair all five chambers"),
        "the refusal names its condition: {}",
        g.status
    );
}
