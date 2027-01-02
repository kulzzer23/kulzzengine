use core_sim::{
    ArmyId, CombatPhase, Command, CommandError, CommandOutcome, CountryId, CsrGraph, EconLedger,
    Fixed64, Fort, TacticId, TacticRule, UnitCategory, UnitTypeId, UnitTypeRule, WorldState,
};

fn base_unit_rules() -> Vec<UnitTypeRule> {
    vec![
        UnitTypeRule {
            id: UnitTypeId(0),
            category: UnitCategory::Frontline,
            cost_treasury: Fixed64::from_int(10),
            monthly_upkeep: Fixed64::from_int(1),
            max_manpower: Fixed64::from_int(1000),
            attack: Fixed64::from_int(10),
            defense: Fixed64::from_int(5),
            morale_damage: Fixed64::from_int(2),
            max_morale: Fixed64::from_int(10),
            speed: Fixed64::ONE,
            supply_weight: Fixed64::from_int(2),
            siege_power: Fixed64::from_int(2),
        },
        UnitTypeRule {
            id: UnitTypeId(1),
            category: UnitCategory::Flank,
            cost_treasury: Fixed64::from_int(15),
            monthly_upkeep: Fixed64::from_int(2),
            max_manpower: Fixed64::from_int(1000),
            attack: Fixed64::from_int(12),
            defense: Fixed64::from_int(4),
            morale_damage: Fixed64::from_int(3),
            max_morale: Fixed64::from_int(10),
            speed: Fixed64::from_int(2),
            supply_weight: Fixed64::from_int(3),
            siege_power: Fixed64::ONE,
        },
        UnitTypeRule {
            id: UnitTypeId(2),
            category: UnitCategory::Support,
            cost_treasury: Fixed64::from_int(20),
            monthly_upkeep: Fixed64::from_int(2),
            max_manpower: Fixed64::from_int(500),
            attack: Fixed64::from_int(14),
            defense: Fixed64::from_int(2),
            morale_damage: Fixed64::from_int(3),
            max_morale: Fixed64::from_int(10),
            speed: Fixed64::ONE,
            supply_weight: Fixed64::from_int(2),
            siege_power: Fixed64::from_int(6),
        },
    ]
}

fn base_tactics() -> Vec<TacticRule> {
    vec![
        TacticRule {
            id: TacticId(0),
            phase: CombatPhase::Skirmish,
            damage: Fixed64::from_raw(11_000),
            defense: Fixed64::ONE,
            morale: Fixed64::ONE,
        },
        TacticRule {
            id: TacticId(1),
            phase: CombatPhase::Shock,
            damage: Fixed64::from_raw(12_500),
            defense: Fixed64::from_raw(9_000),
            morale: Fixed64::from_raw(12_000),
        },
        TacticRule {
            id: TacticId(2),
            phase: CombatPhase::Pursuit,
            damage: Fixed64::from_raw(11_500),
            defense: Fixed64::ONE,
            morale: Fixed64::from_raw(13_000),
        },
    ]
}

fn make_world(w: u32, h: u32, owners: Vec<u16>, seed: u64) -> WorldState {
    let n = (w * h) as usize;
    let graph = CsrGraph::generate_grid(w, h);
    let mut world = WorldState::from_map_data(n, 4, owners, vec![Fixed64::ONE; n], graph, seed);
    world.country_treasuries = vec![Fixed64::from_int(1_000); 4];
    world.ledger = EconLedger::from_treasuries(&world.country_treasuries);
    world.rules.unit_types = base_unit_rules();
    world.rules.tactics = base_tactics();
    world
}

#[test]
fn pathfinding_hpa_astar_zoc_and_access_version() {
    // 4x3 сетка:
    //  0  1  2  3
    //  4  5  6  7
    //  8  9 10 11
    // Страна 0: провы 0,4,8; Страна 1: остальные, кроме моря 9.
    let mut owners = vec![1u16; 12];
    owners[0] = 0;
    owners[4] = 0;
    owners[8] = 0;
    let mut world = make_world(4, 3, owners, 42);
    world.military.sea.insert(9);

    // В мирное время маршрут на чужую территорию (1) невозможен.
    assert_eq!(world.route(CountryId(0), 0, None, 1), None);
    // В море (9) нельзя.
    assert_eq!(world.route(CountryId(0), 8, None, 9), None);

    let v0 = world.military.access_version;
    assert_eq!(
        world
            .apply_command(&Command::DeclareWar {
                attacker: CountryId(0),
                defender: CountryId(1),
            })
            .unwrap(),
        CommandOutcome::Applied
    );
    assert!(world.military.access_version > v0);

    // Ставим вражеский форт в провинции 5 (сосед 1, 4, 6, 9).
    // Армия идёт 0 -> 1 (рядом с фортом 5, т.е. в ZoC форта 5).
    // Из 1 нельзя обойти форт в 2, можно только назад в 0 или на сам форт 5!
    world.military.set_fort(
        5,
        Fort {
            fort_level: 2,
            wall_integrity: Fixed64::from_int(10),
            fort_supply: Fixed64::from_int(10),
            garrison: Fixed64::from_int(500),
            occupier: None,
        },
    );
    let v1 = world.military.access_version;
    let path_to_2 = world.route(CountryId(0), 0, None, 2);
    assert_eq!(path_to_2, None);

    // На сам форт 5 маршрут есть (0 -> 1 -> 5 или 0 -> 4 -> 5, детерминированный тайбрейк по ProvinceId: 1 < 4).
    let path_to_fort = world.route(CountryId(0), 0, None, 5).unwrap();
    assert_eq!(path_to_fort, vec![1, 5]);

    // После оккупации форта 5 страной 0 обход в 2 открывается, а access_version растёт.
    world.military.set_fort(
        5,
        Fort {
            fort_level: 2,
            wall_integrity: Fixed64::ZERO,
            fort_supply: Fixed64::ZERO,
            garrison: Fixed64::ZERO,
            occupier: Some(CountryId(0)),
        },
    );
    assert!(world.military.access_version > v1);
    let path_after_cap = world.route(CountryId(0), 0, None, 2).unwrap();
    assert_eq!(path_after_cap, vec![1, 2]);

    // Проверка HPA* на крупном графе (> 64 провинций, 10x10 = 100 провинций).
    let big_owners = vec![0u16; 100];
    let mut big_world = make_world(10, 10, big_owners, 7);
    let big_path = big_world.route(CountryId(0), 0, None, 99).unwrap();
    assert_eq!(big_path.last().copied(), Some(99));
    assert_eq!(big_path.len(), 18); // Манхэттенское расстояние 9 + 9 = 18
}

#[test]
fn supply_flow_field_and_attrition() {
    // Цепочка 6x1: 0 (своя, страна 0) -> 1..=5 (чужая, страна 1).
    let owners = vec![0, 1, 1, 1, 1, 1];
    let mut world = make_world(6, 1, owners, 11);
    world
        .apply_command(&Command::DeclareWar {
            attacker: CountryId(0),
            defender: CountryId(1),
        })
        .unwrap();
    world
        .apply_command(&Command::RecruitArmy {
            country_id: CountryId(0),
            province_id: 0,
            composition: vec![(UnitTypeId(0), 1)],
        })
        .unwrap();
    let aid = ArmyId(0);

    // Перемещаем армию на дистанцию 5 от своей провинции 0 (за пределы Flow-Field радиуса 3).
    world
        .apply_command(&Command::MoveArmy {
            army_id: aid,
            target: 5,
        })
        .unwrap();
    for _ in 0..5 {
        world.step_day();
    }
    assert_eq!(world.military.armies[&aid].location, 5);

    // На провинции 5 нет снабжения (далеко от своей базы 0, и 5 ещё оккупируется...
    // стоп: без форта 5 оккупируется, но owner[5] == 1 и fort_level == 0 -> не источник снабжения).
    let start_men = world.military.armies[&aid].regiments[0].manpower;
    for _ in 0..10 {
        world.step_day();
    }
    let army_after = &world.military.armies[&aid];
    assert_eq!(army_after.supply_days, Fixed64::ZERO);
    assert!(army_after.regiments[0].manpower < start_men);
    assert!(army_after.regiments[0].morale < Fixed64::from_int(10));
}

#[test]
fn combat_phases_reserves_and_retreat_without_ping_pong() {
    // 3x1: 0 (страна 0), 1 (страна 0), 2 (страна 1).
    let owners = vec![0, 0, 1];
    let mut world = make_world(3, 1, owners, 99);
    world
        .apply_command(&Command::DeclareWar {
            attacker: CountryId(0),
            defender: CountryId(1),
        })
        .unwrap();

    // Армия 0: 1 фланг, 5 фронта (1 в резерве), 1 поддержка (вторая линия).
    world
        .apply_command(&Command::RecruitArmy {
            country_id: CountryId(0),
            province_id: 0,
            composition: vec![
                (UnitTypeId(1), 1),
                (UnitTypeId(0), 5),
                (UnitTypeId(2), 1),
            ],
        })
        .unwrap();
    // Армия 1 (слабее): 1 фронт в провинции 2.
    world
        .apply_command(&Command::RecruitArmy {
            country_id: CountryId(1),
            province_id: 2,
            composition: vec![(UnitTypeId(0), 1)],
        })
        .unwrap();

    // Отправляем армию 0 в провинцию 2 (2 дня пути).
    world
        .apply_command(&Command::MoveArmy {
            army_id: ArmyId(0),
            target: 2,
        })
        .unwrap();
    world.step_day();
    world.step_day();

    // Бой должен начаться или уже завершиться отступлением/уничтожением слабой армии.
    // Запустим несколько дней и проверим, что бесконечного пинг-понга нет.
    let mut saw_combat_or_finish = !world.military.combats.is_empty()
        || !world.military.armies.contains_key(&ArmyId(1));
    for _ in 0..10 {
        world.step_day();
        if !world.military.combats.is_empty() || !world.military.armies.contains_key(&ArmyId(1)) {
            saw_combat_or_finish = true;
        }
    }
    assert!(saw_combat_or_finish);
    assert!(world.military.combats.is_empty());
    assert!(world.military.armies.contains_key(&ArmyId(0)));
    // У окружённой в провинции 2 армии 1 нет безопасного соседа -> стеквайп (удалена).
    assert!(!world.military.armies.contains_key(&ArmyId(1)));
}

#[test]
fn siege_capture_changes_occupier_and_make_peace_resets() {
    let owners = vec![0, 1];
    let mut world = make_world(2, 1, owners, 55);
    world.military.set_fort(
        1,
        Fort {
            fort_level: 1,
            wall_integrity: Fixed64::from_int(8),
            fort_supply: Fixed64::from_int(5),
            garrison: Fixed64::from_int(200),
            occupier: None,
        },
    );
    world
        .apply_command(&Command::DeclareWar {
            attacker: CountryId(0),
            defender: CountryId(1),
        })
        .unwrap();
    world
        .apply_command(&Command::RecruitArmy {
            country_id: CountryId(0),
            province_id: 0,
            composition: vec![(UnitTypeId(2), 1)], // siege_power = 6
        })
        .unwrap();
    world
        .apply_command(&Command::MoveArmy {
            army_id: ArmyId(0),
            target: 1,
        })
        .unwrap();

    // 1 день пути + 2 дня осады (6 + 6 >= 8 стен).
    for _ in 0..3 {
        world.step_day();
    }
    assert_eq!(world.military.forts[&1].occupier, Some(CountryId(0)));

    let v_before_peace = world.military.access_version;
    world
        .apply_command(&Command::MakePeace {
            a: CountryId(0),
            b: CountryId(1),
        })
        .unwrap();
    assert_eq!(world.military.forts[&1].occupier, None);
    assert_eq!(world.military.armies[&ArmyId(0)].location, 0);
    assert!(world.military.access_version > v_before_peace);
}

#[test]
fn determinism_hashes_match_across_identical_runs() {
    let run = || {
        let mut world = make_world(4, 2, vec![0, 0, 0, 0, 1, 1, 1, 1], 12345);
        world
            .apply_command(&Command::DeclareWar {
                attacker: CountryId(0),
                defender: CountryId(1),
            })
            .unwrap();
        world
            .apply_command(&Command::RecruitArmy {
                country_id: CountryId(0),
                province_id: 0,
                composition: vec![(UnitTypeId(0), 2), (UnitTypeId(2), 1)],
            })
            .unwrap();
        world
            .apply_command(&Command::RecruitArmy {
                country_id: CountryId(1),
                province_id: 7,
                composition: vec![(UnitTypeId(0), 2)],
            })
            .unwrap();
        world
            .apply_command(&Command::MoveArmy {
                army_id: ArmyId(0),
                target: 7,
            })
            .unwrap();
        for _ in 0..35 {
            world.step_day();
        }
        world.hashes()
    };

    let h1 = run();
    let h2 = run();
    assert_eq!(h1.military, h2.military);
    assert_eq!(h1.diplomacy, h2.diplomacy);
    assert_eq!(h1.combined, h2.combined);
}

#[test]
fn invalid_military_commands_are_rejected_atomically() {
    let mut world = make_world(3, 1, vec![0, 1, 2], 77);
    world.military.sea.insert(2);
    let seq_before = world.command_seq;

    assert_eq!(
        world.apply_command(&Command::DeclareWar {
            attacker: CountryId(0),
            defender: CountryId(0),
        }),
        Err(CommandError::InvalidCountry)
    );
    assert_eq!(
        world.apply_command(&Command::RecruitArmy {
            country_id: CountryId(0),
            province_id: 2,
            composition: vec![(UnitTypeId(0), 1)],
        }),
        Err(CommandError::SeaProvince)
    );
    assert_eq!(
        world.apply_command(&Command::RecruitArmy {
            country_id: CountryId(0),
            province_id: 1,
            composition: vec![(UnitTypeId(0), 1)],
        }),
        Err(CommandError::NotProvinceOwner)
    );
    assert_eq!(
        world.apply_command(&Command::RecruitArmy {
            country_id: CountryId(0),
            province_id: 0,
            composition: vec![(UnitTypeId(99), 1)],
        }),
        Err(CommandError::InvalidUnit)
    );
    assert_eq!(
        world.apply_command(&Command::MoveArmy {
            army_id: ArmyId(42),
            target: 0,
        }),
        Err(CommandError::InvalidArmy)
    );
    assert_eq!(
        world.apply_command(&Command::StopArmy {
            army_id: ArmyId(42),
        }),
        Err(CommandError::InvalidArmy)
    );
    assert_eq!(world.command_seq, seq_before);
}
