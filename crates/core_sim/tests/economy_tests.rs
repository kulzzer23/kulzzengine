use core_sim::{
    BuildingId, BuildingRule, BuildingStallReason, Command, CommandError, CommandOutcome, CsrGraph,
    EconLedger, Fixed64, GoodId, GoodRule, PopCohortInit, PopStore, PopTypeId, PopTypeRule,
    SimDefines, SimRules, WorldState,
};

fn build_test_world() -> WorldState {
    let graph = CsrGraph::generate_grid(2, 1);
    let mut world = WorldState::from_map_data(
        2,
        3,
        vec![1, 2],
        vec![Fixed64::from_int(1), Fixed64::from_int(1)],
        graph,
        42,
    );
    world.country_treasuries[1] = Fixed64::from_int(100);
    world.country_treasuries[2] = Fixed64::from_int(5);
    world.ledger = EconLedger::from_treasuries(&world.country_treasuries);

    let rules = SimRules {
        catalog_rev: 1,
        defines: SimDefines::default(),
        goods: vec![
            GoodRule {
                id: GoodId(0),
                base_price: Fixed64::ONE,
                depletable: false,
            },
            GoodRule {
                id: GoodId(1),
                base_price: Fixed64::from_int(2),
                depletable: false,
            },
        ],
        pop_types: vec![PopTypeRule {
            id: PopTypeId(0),
            political_weight: Fixed64::ONE,
            literacy_base: Fixed64::from_raw(5_000),
            tax_efficiency: Fixed64::ONE,
            modifier_when_happy: None,
            needs: vec![(GoodId(0), Fixed64::from_int(1))],
        }],
        modifiers: Vec::new(),
        mechanics: Vec::new(),
        buildings: vec![BuildingRule {
            id: BuildingId(0),
            build_cost_treasury: Fixed64::from_int(20),
            build_cost_goods: vec![(GoodId(0), Fixed64::from_int(2))],
            inputs: vec![(GoodId(0), Fixed64::from_int(3))],
            outputs: vec![(GoodId(1), Fixed64::from_int(4))],
            upkeep_treasury: Fixed64::from_int(5),
            max_level: 2,
        }],
        dynamic_vars: Vec::new(),
        events: Vec::new(),
        unit_types: Vec::new(),
        tactics: Vec::new(),
    };

    let pops = PopStore::from_cohorts_grouped(
        2,
        vec![
            PopCohortInit {
                province_id: 0,
                type_id: PopTypeId(0),
                size: 1_000,
                wealth: Fixed64::from_int(10),
                happiness: Fixed64::from_raw(5_000),
                literacy: Fixed64::from_raw(5_000),
            },
            PopCohortInit {
                province_id: 1,
                type_id: PopTypeId(0),
                size: 1_000,
                wealth: Fixed64::from_int(10),
                happiness: Fixed64::from_raw(5_000),
                literacy: Fixed64::from_raw(5_000),
            },
        ],
    )
    .expect("pops");

    world.configure_simulation(rules, pops);
    world
}

#[test]
fn rgo_replaces_stub_production() {
    let mut world = build_test_world();
    // Провинция 0 имеет RGO good 0 = 5.0000, провинция 1 без RGO.
    world.set_province_rgos(
        vec![Some(GoodId(0)), None],
        vec![Fixed64::from_int(5), Fixed64::ZERO],
    );

    world.step_month();

    // Страна 1: +5 RGO, -0.1001 потребление Попов (1001 * 1.0 / 10000) = 4.8999.
    let f1 = world.good_flows.get(1, 0);
    assert_eq!(f1.from_rgo, Fixed64::from_int(5));
    assert_eq!(f1.to_pops, Fixed64::from_raw(1_001));
    assert_eq!(f1.net_delta, Fixed64::from_raw(48_999));
    assert_eq!(world.mechanics.good_amount(1, 0), Fixed64::from_raw(48_999));

    // Страна 2 без RGO ничего не произвела.
    let f2 = world.good_flows.get(2, 0);
    assert_eq!(f2.from_rgo, Fixed64::ZERO);
    assert_eq!(world.mechanics.good_amount(2, 0), Fixed64::ZERO);
    assert!(world.ledger.last_mismatch.is_none());
    assert!(world.pops.wealth_ledger.last_mismatch.is_none());
    assert!(world.pops.last_cross_ledger_mismatch.is_none());
}

#[test]
fn build_and_demolish_are_atomic() {
    let mut world = build_test_world();
    // Недостаточно товаров для постройки -> отказ без списания казны.
    let err = world.apply_command(&Command::BuildOrUpgradeBuilding {
        country_id: 1,
        province_id: 0,
        building_id: 0,
    });
    assert_eq!(err, Err(CommandError::InsufficientGoods));
    assert_eq!(world.country_treasuries[1], Fixed64::from_int(100));
    assert_eq!(world.command_seq, 0);

    // Чужая провинция.
    let err = world.apply_command(&Command::BuildOrUpgradeBuilding {
        country_id: 1,
        province_id: 1,
        building_id: 0,
    });
    assert_eq!(err, Err(CommandError::NotProvinceOwner));

    // Выдаём запас товаров и строим 2 уровня (max_level = 2).
    if let Some(slot) = world.mechanics.good_slot_mut(1, 0) {
        *slot = Fixed64::from_int(10);
    }
    assert_eq!(
        world.apply_command(&Command::BuildOrUpgradeBuilding {
            country_id: 1,
            province_id: 0,
            building_id: 0,
        }),
        Ok(CommandOutcome::Applied)
    );
    assert_eq!(world.country_treasuries[1], Fixed64::from_int(80));
    assert_eq!(world.mechanics.good_amount(1, 0), Fixed64::from_int(8));
    assert_eq!(world.buildings.level_of(0, BuildingId(0)), 1);

    assert_eq!(
        world.apply_command(&Command::BuildOrUpgradeBuilding {
            country_id: 1,
            province_id: 0,
            building_id: 0,
        }),
        Ok(CommandOutcome::Applied)
    );
    assert_eq!(
        world.apply_command(&Command::BuildOrUpgradeBuilding {
            country_id: 1,
            province_id: 0,
            building_id: 0,
        }),
        Err(CommandError::BuildingMaxLevel)
    );

    // Снос работает.
    assert_eq!(
        world.apply_command(&Command::DemolishBuilding {
            country_id: 1,
            province_id: 0,
            building_id: 0,
        }),
        Ok(CommandOutcome::Applied)
    );
    assert_eq!(world.buildings.level_of(0, BuildingId(0)), 1);
    assert_eq!(
        world.apply_command(&Command::DemolishBuilding {
            country_id: 1,
            province_id: 0,
            building_id: 0,
        }),
        Ok(CommandOutcome::Applied)
    );
    assert_eq!(
        world.apply_command(&Command::DemolishBuilding {
            country_id: 1,
            province_id: 0,
            building_id: 0,
        }),
        Err(CommandError::BuildingNotFound)
    );
}

#[test]
fn building_cycle_active_and_stalled() {
    let mut world = build_test_world();
    world.buildings.set_level(0, BuildingId(0), 1);

    // Без сырья -> простой MissingInput.
    world.step_month();
    let b = world.buildings.get(0, BuildingId(0)).expect("building");
    assert!(!b.active_last_month);
    assert_eq!(
        b.stall_reason,
        BuildingStallReason::MissingInput { good_id: 0 }
    );
    assert_eq!(world.mechanics.good_amount(1, 1), Fixed64::ZERO);

    // С сырьём, но без денег на содержание -> NoTreasuryUpkeep.
    world.country_treasuries[1] = Fixed64::ZERO;
    world.ledger = EconLedger::from_treasuries(&world.country_treasuries);
    if let Some(slot) = world.mechanics.good_slot_mut(1, 0) {
        *slot = Fixed64::from_int(5);
    }
    world.step_month();
    let b = world.buildings.get(0, BuildingId(0)).expect("building");
    assert!(!b.active_last_month);
    assert_eq!(b.stall_reason, BuildingStallReason::NoTreasuryUpkeep);
    assert_eq!(world.mechanics.good_amount(1, 1), Fixed64::ZERO);

    // С сырьём и деньгами -> работает!
    world.country_treasuries[1] = Fixed64::from_int(10);
    world.ledger = EconLedger::from_treasuries(&world.country_treasuries);
    world.step_month();
    let b = world.buildings.get(0, BuildingId(0)).expect("building");
    assert!(b.active_last_month);
    assert_eq!(b.stall_reason, BuildingStallReason::None);
    let f_in = world.good_flows.get(1, 0);
    let f_out = world.good_flows.get(1, 1);
    assert_eq!(f_in.to_buildings, Fixed64::from_int(3));
    assert_eq!(f_out.from_buildings, Fixed64::from_int(4));
    assert_eq!(world.mechanics.good_amount(1, 1), Fixed64::from_int(4));
    assert!(world.ledger.last_mismatch.is_none());
    assert!(world.pops.wealth_ledger.last_mismatch.is_none());
    assert!(world.pops.last_cross_ledger_mismatch.is_none());
}
