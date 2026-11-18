//! Differential tests for FOE simulation (S4 rung 1), written
//! against `etrian/specs/foe-simulation.md`. The numbers the spec
//! carries as PROXY (sight 4 tiles, patience 3 phases, 6 steps per
//! game hour — `proxies.md` rows 8-10) are asserted as proxies:
//! they pin the model's chosen values, not measured originals.
//!
//! Two driving levels: the kernel ([`Sim`]) on the placeholder
//! world, which proves the sim/save/transcript wiring, and the
//! FOE system directly against authored worlds, which proves the
//! behaviour contract. Roughly half validation, half adversarial.

use etrian_core::{
    ChaseChange, ContactKind, Direction, DoorClass, FoeError, FoeSpec, FoeSpeed, Foes, Grid,
    HoldReason, Input, InputOutcome, SaveError, Sim, SleepChange, SleepSchedule, Transcript,
    TranscriptError, Traversal, Turn,
};

/// A perimeter-walled 8 x 8 room with extra interior walls.
fn room(extra_walls: &[(i32, i32)]) -> Grid {
    let mut walls: Vec<(i32, i32)> = extra_walls.to_vec();
    for x in 0..8 {
        walls.push((x, 0));
        walls.push((x, 7));
    }
    for y in 0..8 {
        walls.push((0, y));
        walls.push((7, y));
    }
    Grid::new(8, 8, &walls).expect("room is valid")
}

/// One full party step through the kernel: the issuing tick plus
/// the 32 ticks that carry the cycle back to rest.
fn party_step(sim: &mut Sim, dir: Direction) {
    sim.step(Input::Step(dir));
    for _ in 0..32 {
        sim.step(Input::Wait);
    }
    assert!(!sim.traversal().is_busy(), "step cycle back at rest");
}

/// One full party step on a bare traversal (the FOE-level driver).
fn drive_step(traversal: &mut Traversal, dir: Direction) {
    assert_eq!(traversal.try_step(dir), InputOutcome::Accepted);
    for _ in 0..33 {
        traversal.advance_tick();
    }
    assert!(!traversal.is_busy(), "step cycle back at rest");
}

/// The tick-expanded input script for a sequence of party steps.
fn script_steps(dirs: &[Direction]) -> Vec<Input> {
    let mut inputs = Vec::new();
    for &dir in dirs {
        inputs.push(Input::Step(dir));
        inputs.extend(std::iter::repeat_n(Input::Wait, 32));
    }
    inputs
}

// ----------------------------------------------------------------
// Validation
// ----------------------------------------------------------------

/// A routing FOE's exact cells after N party steps on the
/// placeholder world (the spec's route contract, loop wrap
/// included), while the asleep FOE never moves but counts turns.
#[test]
fn routing_foe_follows_its_loop_on_the_step_clock() {
    let mut sim = Sim::new(1);
    let expected = [(2, 5), (2, 6), (1, 6), (1, 5), (2, 5)];
    for (step, &cell) in expected.iter().enumerate() {
        // The party oscillates in the north, never sharing a row
        // or column with the router's corner.
        let dir = if step % 2 == 0 {
            Direction::South
        } else {
            Direction::North
        };
        party_step(&mut sim, dir);
        let router = sim.foes().by_id(1).expect("router exists");
        assert_eq!(router.cell(), cell, "router cell after phase {}", step + 1);
        assert_eq!(sim.foes().phase_count() as usize, step + 1);
        let sleeper = sim.foes().by_id(2).expect("sleeper exists");
        assert_eq!(sleeper.cell(), (6, 1), "asleep FOE is immobile");
        assert_eq!(sleeper.total_turn() as usize, step + 1);
    }
}

/// A waypoint that is not adjacent is reached by A*: the FOE
/// takes the path's first step each phase (first-found
/// tie-break), arrives, and then holds on its post.
#[test]
fn route_leg_paths_by_astar_to_a_distant_waypoint() {
    let grid = room(&[]);
    let party = Traversal::new(grid.clone(), 6, 6, Direction::North);
    let spec = FoeSpec {
        route: vec![(3, 3)],
        ..FoeSpec::new(1, (1, 1))
    };
    let mut foes = Foes::new(&[spec], &party).expect("spec validates");
    let expected = [(2, 1), (3, 1), (3, 2), (3, 3)];
    for (phase, &cell) in expected.iter().enumerate() {
        foes.resolve_phase(&party, phase as u64);
        assert_eq!(
            foes.by_id(1).expect("foe").cell(),
            cell,
            "phase {}",
            phase + 1
        );
    }
    let report = foes.resolve_phase(&party, 4);
    assert_eq!(report.turns[0].hold, Some(HoldReason::Arrived));
    assert_eq!(foes.by_id(1).expect("foe").cell(), (3, 3));
}

/// Chase engages on the spec's sight rule and the FOE's cells
/// track the party's over a scripted walk — here, around the
/// south end of a wall column (A* over chips).
#[test]
fn chase_engages_and_paths_around_a_wall() {
    let walls = [(3, 1), (3, 2), (3, 3), (3, 4), (3, 5)];
    let grid = room(&walls);
    let mut party = Traversal::new(grid.clone(), 4, 6, Direction::North);
    let mut foes = Foes::new(&[FoeSpec::new(1, (2, 6))], &party).expect("spec validates");

    let report = foes.resolve_phase(&party, 0);
    assert_eq!(report.turns[0].chase_change, Some(ChaseChange::Started));
    assert_eq!(foes.by_id(1).expect("foe").cell(), (3, 6));

    drive_step(&mut party, Direction::North);
    foes.resolve_phase(&party, 33);
    assert_eq!(foes.by_id(1).expect("foe").cell(), (4, 6));

    drive_step(&mut party, Direction::North);
    foes.resolve_phase(&party, 66);
    assert_eq!(foes.by_id(1).expect("foe").cell(), (4, 5));

    drive_step(&mut party, Direction::North);
    foes.resolve_phase(&party, 99);
    let foe = foes.by_id(1).expect("foe");
    assert_eq!(foe.cell(), (4, 4));
    assert!(foe.is_chasing());
}

/// A chase abandoned after the PROXY patience (3 phases without
/// sight): the FOE clears its chase, re-aims at its nearest route
/// point, and moves per the route rule in the same phase.
#[test]
fn chase_abandoned_after_patience_and_route_resumes() {
    let grid = room(&[]);
    let mut party = Traversal::new(grid.clone(), 1, 4, Direction::North);
    let spec = FoeSpec {
        route: vec![(1, 1), (6, 1)],
        ..FoeSpec::new(1, (1, 1))
    };
    let mut foes = Foes::new(&[spec], &party).expect("spec validates");

    foes.resolve_phase(&party, 0);
    assert!(foes.by_id(1).expect("foe").is_chasing());

    for tick in [33u64, 66] {
        drive_step(&mut party, Direction::East);
        foes.resolve_phase(&party, tick);
        let foe = foes.by_id(1).expect("foe");
        assert!(foe.is_chasing(), "still chasing before patience runs out");
    }

    drive_step(&mut party, Direction::East);
    let report = foes.resolve_phase(&party, 99);
    assert_eq!(report.turns[0].chase_change, Some(ChaseChange::Abandoned));
    assert_eq!(
        report.turns[0].tiles_moved, 1,
        "route move in the same phase"
    );
    let foe = foes.by_id(1).expect("foe");
    assert!(!foe.is_chasing());
    assert_eq!(foe.ai_mode_turn(), 0);
    assert_eq!(foe.route_index(), 0, "nearest route point from (3, 2)");
}

/// A double-speed FOE moves two tiles per phase along its path.
#[test]
fn double_speed_foe_moves_two_tiles_per_phase() {
    let grid = room(&[]);
    let party = Traversal::new(grid.clone(), 1, 5, Direction::North);
    let spec = FoeSpec {
        speed: FoeSpeed::Double,
        ..FoeSpec::new(1, (1, 1))
    };
    let mut foes = Foes::new(&[spec], &party).expect("spec validates");
    let report = foes.resolve_phase(&party, 0);
    assert_eq!(report.turns[0].tiles_moved, 2);
    assert_eq!(foes.by_id(1).expect("foe").cell(), (1, 3));
    assert_eq!(report.encounter, None);
}

/// A sleeping FOE is immobile across steps; its wake transition
/// fires when the step clock enters its wake hour (PROXY rate:
/// 6 steps per game hour), and it acts in the waking phase.
#[test]
fn sleeping_foe_is_immobile_and_wakes_on_schedule() {
    let grid = room(&[]);
    let party = Traversal::new(grid.clone(), 6, 6, Direction::North);
    let spec = FoeSpec {
        route: vec![(5, 2)],
        asleep: true,
        sleep_schedule: Some(SleepSchedule {
            sleep_hour: 2,
            wake_hour: 1,
        }),
        ..FoeSpec::new(7, (2, 2))
    };
    let mut foes = Foes::new(&[spec], &party).expect("spec validates");
    for phase in 0..5u64 {
        let report = foes.resolve_phase(&party, phase);
        assert_eq!(report.turns[0].hold, Some(HoldReason::Asleep));
        assert_eq!(foes.by_id(7).expect("foe").cell(), (2, 2));
    }
    let report = foes.resolve_phase(&party, 5);
    assert_eq!(report.sleep_changes, vec![(7, SleepChange::Woke)]);
    let foe = foes.by_id(7).expect("foe");
    assert!(!foe.is_asleep());
    assert_eq!(foe.cell(), (3, 2), "acts in the waking phase");
}

/// Encounter on contact, party-stepped-in direction: the typed
/// outcome names the FOE, the FOE engages, and the phase stops —
/// the remaining FOE does not move or count a turn. The FOE here
/// is asleep: contact with a sleeping FOE still triggers
/// (spec, INFERENCE).
#[test]
fn encounter_when_party_steps_in_stops_the_phase() {
    let grid = room(&[]);
    let party = Traversal::new(grid.clone(), 3, 3, Direction::North);
    let sleeper = FoeSpec {
        asleep: true,
        ..FoeSpec::new(10, (3, 4))
    };
    let router = FoeSpec {
        route: vec![(5, 1)],
        ..FoeSpec::new(11, (1, 1))
    };
    let mut foes = Foes::new(&[sleeper, router], &party).expect("specs validate");
    let landed = Traversal::new(grid, 3, 4, Direction::North);
    let report = foes.resolve_phase(&landed, 40);
    let encounter = report.encounter.expect("contact triggers");
    assert_eq!(encounter.foe_id, 10);
    assert_eq!(encounter.cell, (3, 4));
    assert_eq!(encounter.tick, 40);
    assert_eq!(encounter.contact, ContactKind::PartySteppedIn);
    assert!(foes.by_id(10).expect("foe").is_engaged());
    assert!(report.turns.is_empty(), "phase stopped before any turn");
    let other = foes.by_id(11).expect("foe");
    assert_eq!(other.cell(), (1, 1));
    assert_eq!(other.total_turn(), 0);
}

/// Encounter on contact, FOE-stepped-on direction.
#[test]
fn encounter_when_foe_steps_on() {
    let grid = room(&[]);
    let party = Traversal::new(grid.clone(), 3, 3, Direction::North);
    let mut foes = Foes::new(&[FoeSpec::new(5, (3, 4))], &party).expect("spec validates");
    let report = foes.resolve_phase(&party, 7);
    let encounter = report.encounter.expect("contact triggers");
    assert_eq!(encounter.foe_id, 5);
    assert_eq!(encounter.contact, ContactKind::FoeSteppedOn);
    assert_eq!(report.turns[0].tiles_moved, 1);
    let foe = foes.by_id(5).expect("foe");
    assert_eq!(foe.cell(), (3, 3));
    assert!(foe.is_engaged());
}

/// Turns in place and blocked steps do not advance the FOE clock.
#[test]
fn turns_and_blocked_steps_do_not_advance_foes() {
    let mut sim = Sim::new(1);
    sim.step(Input::Turn(Turn::Right));
    for _ in 0..29 {
        sim.step(Input::Wait);
    }
    assert!(!sim.traversal().is_busy());
    assert_eq!(sim.foes().phase_count(), 0);
    assert_eq!(sim.foes().by_id(1).expect("router").cell(), (1, 5));

    party_step(&mut sim, Direction::West);
    party_step(&mut sim, Direction::West);
    assert_eq!(sim.traversal().cell(), (1, 3));
    assert_eq!(sim.foes().phase_count(), 2);
    let outcome = sim.step(Input::Step(Direction::West));
    assert_eq!(outcome, InputOutcome::Blocked);
    for _ in 0..5 {
        sim.step(Input::Wait);
    }
    assert_eq!(sim.foes().phase_count(), 2, "blocked step advanced nothing");
    assert_eq!(sim.foes().by_id(1).expect("router").cell(), (2, 6));
}

/// The FOE phase during a door step resolves exactly once, at
/// the step's completion — never during the wait or the glide.
#[test]
fn foe_phase_during_door_wait_resolves_exactly_once() {
    let mut sim = Sim::new(1);
    for dir in [
        Direction::East,
        Direction::East,
        Direction::North,
        Direction::North,
    ] {
        party_step(&mut sim, dir);
    }
    assert_eq!(sim.traversal().cell(), (5, 1));
    assert_eq!(sim.foes().phase_count(), 4);

    let outcome = sim.step(Input::Step(Direction::North));
    assert_eq!(outcome, InputOutcome::Accepted);
    // 21 door-wait ticks + 32 glide ticks: still short of rest.
    for _ in 0..52 {
        sim.step(Input::Wait);
        assert_eq!(sim.foes().phase_count(), 4, "no phase mid-step");
    }
    assert!(sim.traversal().is_busy());
    sim.step(Input::Wait);
    assert_eq!(sim.foes().phase_count(), 5, "one phase at completion");
    assert_eq!(sim.traversal().cell(), (5, 0));
    assert!(sim.traversal().is_door_open(5, 0));
}

/// FOE state survives a save round-trip mid-route, and the
/// restored simulation continues in lockstep with the original.
#[test]
fn save_round_trip_mid_route() {
    let mut sim = Sim::new(9);
    party_step(&mut sim, Direction::South);
    party_step(&mut sim, Direction::North);
    let router = sim.foes().by_id(1).expect("router");
    assert_eq!(router.cell(), (2, 6));
    assert_eq!(router.route_index(), 1);

    let json = serde_json::to_string(&sim.to_save()).expect("save serializes");
    let envelope: etrian_core::SaveEnvelope =
        serde_json::from_str(&json).expect("save deserializes");
    let mut restored = Sim::from_save(&envelope).expect("own save restores");
    assert_eq!(restored.state_hash(), sim.state_hash());
    assert_eq!(restored.foes().phase_count(), 2);
    assert_eq!(restored.foes().clock().step(), 2);

    party_step(&mut sim, Direction::South);
    party_step(&mut restored, Direction::South);
    assert_eq!(restored.state_hash(), sim.state_hash());
    assert_eq!(restored.foes().by_id(1).expect("router").cell(), (1, 6));
}

/// FOE state survives a save round-trip mid-chase.
#[test]
fn save_round_trip_mid_chase() {
    let mut sim = Sim::new(9);
    for dir in [
        Direction::East,
        Direction::South,
        Direction::South,
        Direction::West,
        Direction::East,
    ] {
        party_step(&mut sim, dir);
    }
    let router = sim.foes().by_id(1).expect("router");
    assert_eq!(router.cell(), (2, 5));
    assert!(router.is_chasing(), "fixture ends mid-chase");

    let envelope = sim.to_save();
    let mut restored = Sim::from_save(&envelope).expect("own save restores");
    assert_eq!(restored.state_hash(), sim.state_hash());
    assert!(restored.foes().by_id(1).expect("router").is_chasing());

    party_step(&mut sim, Direction::West);
    party_step(&mut restored, Direction::West);
    assert_eq!(restored.state_hash(), sim.state_hash());
    assert_eq!(sim.encounters().len(), 1);
    assert_eq!(restored.encounters().len(), 1);
    assert_eq!(sim.encounters()[0].contact, ContactKind::FoeSteppedOn);
}

/// A door-era save (traversal section present, no FOE section)
/// restores as a world without FOEs — exactly the world it was
/// written in (the S3 rung-2 vintage precedent).
#[test]
fn door_era_save_without_foe_section_restores_without_foes() {
    let original = Sim::new(0xD00D);
    let mut envelope = original.to_save();
    envelope.core.foes = etrian_core::FoesSave::default();
    let restored = Sim::from_save(&envelope).expect("door-era save restores");
    assert!(restored.foes().is_empty());
    assert_eq!(restored.foes().phase_count(), 0);
    assert_eq!(restored.traversal().cell(), (3, 3));
    assert_ne!(restored.state_hash(), original.state_hash());
}

/// A transcript over routing + chasing + sleeping FOEs is
/// byte-identical across twin runs, verifies, and records the
/// run's encounter with its tick.
#[test]
fn transcript_with_foes_is_byte_identical_and_verifies() {
    let script = script_steps(&[
        Direction::East,
        Direction::South,
        Direction::South,
        Direction::West,
        Direction::East,
        Direction::West,
    ]);
    let a = Transcript::record(42, &script).expect("within bound");
    let b = Transcript::record(42, &script).expect("within bound");
    assert_eq!(a.final_hash, b.final_hash);
    assert_eq!(
        serde_json::to_string(&a).expect("serializes"),
        serde_json::to_string(&b).expect("serializes"),
        "twin runs are byte-identical"
    );
    assert_eq!(a.verify(), Ok(a.final_hash));
    assert_eq!(a.encounters.len(), 1);
    assert_eq!(a.encounters[0].foe_id, 1);
    assert_eq!(a.encounters[0].contact, ContactKind::FoeSteppedOn);
    assert_eq!(a.encounters[0].cell, (3, 5));
    assert_eq!(a.encounters[0].tick, 197);
}

// ----------------------------------------------------------------
// Adversarial
// ----------------------------------------------------------------

/// An unreachable waypoint: the FOE holds with a typed outcome
/// and the phase completes — bounded ticks, no hang, no panic.
#[test]
fn unreachable_waypoint_holds_with_typed_outcome() {
    let walls = [(4, 5), (6, 5), (5, 4), (5, 6)];
    let grid = room(&walls);
    let party = Traversal::new(grid.clone(), 1, 6, Direction::North);
    let spec = FoeSpec {
        route: vec![(5, 5)],
        ..FoeSpec::new(1, (1, 1))
    };
    let mut foes = Foes::new(&[spec], &party).expect("spec validates");
    for tick in 0..3u64 {
        let report = foes.resolve_phase(&party, tick);
        assert_eq!(
            report.turns[0].hold,
            Some(HoldReason::Unreachable { target: (5, 5) })
        );
        assert_eq!(report.turns[0].tiles_moved, 0);
        assert_eq!(foes.by_id(1).expect("foe").cell(), (1, 1));
    }
    assert_eq!(foes.phase_count(), 3);
}

/// A chasing FOE whose path's first cell holds another active
/// FOE holds with a typed outcome (chips are the only A*
/// obstacles; FOEs block movement, not search).
#[test]
fn chase_holds_when_next_cell_is_occupied() {
    let grid = room(&[]);
    let party = Traversal::new(grid.clone(), 5, 3, Direction::North);
    let blocker = FoeSpec {
        asleep: true,
        ..FoeSpec::new(2, (3, 3))
    };
    let mut foes = Foes::new(&[FoeSpec::new(1, (2, 3)), blocker], &party).expect("specs validate");
    let report = foes.resolve_phase(&party, 0);
    assert_eq!(
        report.turns[0].hold,
        Some(HoldReason::BlockedByFoe { cell: (3, 3) })
    );
    assert_eq!(report.turns[0].tiles_moved, 0);
    let foe = foes.by_id(1).expect("foe");
    assert_eq!(foe.cell(), (2, 3));
    assert!(foe.is_chasing());
    assert_eq!(report.encounter, None);
}

/// Adjacency is not contact: a party beside a FOE triggers no
/// encounter.
#[test]
fn adjacency_is_not_contact() {
    let grid = room(&[]);
    let party = Traversal::new(grid.clone(), 3, 3, Direction::North);
    let spec = FoeSpec {
        asleep: true,
        ..FoeSpec::new(1, (3, 4))
    };
    let mut foes = Foes::new(&[spec], &party).expect("spec validates");
    let report = foes.resolve_phase(&party, 0);
    assert_eq!(report.encounter, None);
    assert!(!foes.by_id(1).expect("foe").is_engaged());
}

/// Construction validation: every violation is a typed error,
/// never a panic (the S3 door precedent).
#[test]
fn construction_violations_are_typed_errors() {
    let grid = room(&[]);
    let party = Traversal::new(grid.clone(), 3, 3, Direction::North);
    let build = |specs: &[FoeSpec]| Foes::new(specs, &party);

    assert_eq!(
        build(&[FoeSpec::new(1, (0, 0))]),
        Err(FoeError::SpawnOnWall {
            id: 1,
            cell: (0, 0)
        })
    );
    assert_eq!(
        build(&[FoeSpec::new(1, (-1, 0))]),
        Err(FoeError::SpawnOutOfBounds {
            id: 1,
            cell: (-1, 0)
        })
    );
    assert_eq!(
        build(&[FoeSpec::new(1, (3, 3))]),
        Err(FoeError::SpawnOnParty {
            id: 1,
            cell: (3, 3)
        })
    );
    assert_eq!(
        build(&[FoeSpec::new(1, (2, 2)), FoeSpec::new(1, (4, 4))]),
        Err(FoeError::DuplicateId { id: 1 })
    );
    assert_eq!(
        build(&[FoeSpec::new(1, (2, 2)), FoeSpec::new(2, (2, 2))]),
        Err(FoeError::DuplicateSpawn {
            id: 2,
            cell: (2, 2)
        })
    );
    let wall_route = FoeSpec {
        route: vec![(0, 0)],
        ..FoeSpec::new(1, (2, 2))
    };
    assert_eq!(
        build(&[wall_route]),
        Err(FoeError::WaypointOnWall {
            id: 1,
            index: 0,
            cell: (0, 0)
        })
    );
    let off_route = FoeSpec {
        route: vec![(9, 9)],
        ..FoeSpec::new(1, (2, 2))
    };
    assert_eq!(
        build(&[off_route]),
        Err(FoeError::WaypointOutOfBounds {
            id: 1,
            index: 0,
            cell: (9, 9)
        })
    );
    let long_route = FoeSpec {
        route: vec![(2, 2); 33],
        ..FoeSpec::new(1, (1, 1))
    };
    assert_eq!(
        build(&[long_route]),
        Err(FoeError::RouteTooLong {
            id: 1,
            len: 33,
            max: 32
        })
    );
    let bad_schedule = FoeSpec {
        sleep_schedule: Some(SleepSchedule {
            sleep_hour: 4,
            wake_hour: 4,
        }),
        ..FoeSpec::new(1, (2, 2))
    };
    assert_eq!(
        build(&[bad_schedule]),
        Err(FoeError::InvalidSleepSchedule { id: 1 })
    );
    let bad_born = FoeSpec {
        born_min: 60,
        ..FoeSpec::new(1, (2, 2))
    };
    assert_eq!(build(&[bad_born]), Err(FoeError::InvalidBornTime { id: 1 }));

    // More FOEs than the serialized template's 16 slots.
    let many: Vec<FoeSpec> = (0..17)
        .map(|i| {
            let idx = i as i32;
            FoeSpec::new(i + 1, (1 + idx % 6, 1 + idx / 6))
        })
        .collect();
    assert_eq!(
        build(&many),
        Err(FoeError::TooManyFoes { count: 17, max: 16 })
    );

    // A spawn on a door cell.
    let door_grid = Grid::with_doors(8, 8, &[], &[(3, 3, DoorClass::A)]).expect("grid valid");
    let door_party = Traversal::new(door_grid, 1, 1, Direction::North);
    assert_eq!(
        Foes::new(&[FoeSpec::new(1, (3, 3))], &door_party),
        Err(FoeError::SpawnOnDoor {
            id: 1,
            cell: (3, 3)
        })
    );
}

/// Corrupt FOE words in a save are typed `SaveError`s, never
/// panics and never half-restored simulations.
#[test]
fn corrupt_foe_words_in_save_are_typed_errors() {
    let sim = Sim::new(9);
    let base = sim.to_save();

    let mut on_wall = base.clone();
    on_wall.core.foes.foes[0].cell_x = 0;
    on_wall.core.foes.foes[0].cell_y = 5;
    assert_eq!(
        Sim::from_save(&on_wall).err(),
        Some(SaveError::InvalidFoeState)
    );

    let mut bad_index = base.clone();
    bad_index.core.foes.foes[0].route_idx = 99;
    assert_eq!(
        Sim::from_save(&bad_index).err(),
        Some(SaveError::InvalidFoeState)
    );

    let mut bad_clock = base.clone();
    bad_clock.core.foes.clock_hour = 24;
    assert_eq!(
        Sim::from_save(&bad_clock).err(),
        Some(SaveError::InvalidFoeState)
    );

    let mut bad_born = base.clone();
    bad_born.core.foes.foes[0].born_min = 60;
    assert_eq!(
        Sim::from_save(&bad_born).err(),
        Some(SaveError::InvalidFoeState)
    );

    let mut stacked = base.clone();
    stacked.core.foes.foes[1].cell_x = stacked.core.foes.foes[0].cell_x;
    stacked.core.foes.foes[1].cell_y = stacked.core.foes.foes[0].cell_y;
    assert_eq!(
        Sim::from_save(&stacked).err(),
        Some(SaveError::InvalidFoeState)
    );
}

/// A transcript whose encounter log was tampered with is
/// rejected on verify, even though its hash still matches.
#[test]
fn tampered_encounter_log_is_rejected() {
    let script = script_steps(&[
        Direction::East,
        Direction::South,
        Direction::South,
        Direction::West,
        Direction::East,
        Direction::West,
    ]);
    let mut tampered = Transcript::record(42, &script).expect("within bound");
    assert_eq!(tampered.encounters.len(), 1);
    tampered.encounters[0].foe_id = 99;
    assert!(matches!(
        tampered.verify(),
        Err(TranscriptError::EncounterMismatch { .. })
    ));
}
