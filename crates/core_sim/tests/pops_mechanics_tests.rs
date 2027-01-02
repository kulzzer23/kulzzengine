use core_sim::{
    Command, CommandError, CommandOutcome, CsrGraph, EffectRule, Fixed64, GaugeThresholdRule,
    GoodId, GoodRule, MechanicActionRule, MechanicId, MechanicKindRule, MechanicRule,
    ModifierBundle, ModifierId, ModifierRule, PopCohortInit, PopStore, PopTypeId, PopTypeRule,
    ReasonCode, SimDefines, SimRules, WorldState, allocate_largest_remainder_with_scratch,
};

fn test_rules() -> SimRules {
    let goods = vec![
        GoodRule {
            id: GoodId(0),
            base_price: Fixed64::from_int(1),
            depletable: false,
        },
        GoodRule {
            id: GoodId(1),
            base_price: Fixed64::from_int(4),
            depletable: false,
        },
    ];
    let modifiers = vec![
        // 0: low stability
        ModifierRule {
            id: ModifierId(0),
            bundle: ModifierBundle {
                tax_income_mult: Fixed64::from_raw(-1_500), // -0.15
                pop_growth_mult: Fixed64::from_raw(-1_000), // -0.10
                stability_drift: Fixed64::from_raw(-5_000), // -0.50
            },
        },
        // 1: high stability
        ModifierRule {
            id: ModifierId(1),
            bundle: ModifierBundle {
                tax_income_mult: Fixed64::from_raw(1_000), // +0.10
                pop_growth_mult: Fixed64::from_raw(500),   // +0.05
                stability_drift: Fixed64::from_raw(2_500), // +0.25
            },
        },
        // 2: productivity
        ModifierRule {
            id: ModifierId(2),
            bundle: ModifierBundle {
                tax_income_mult: Fixed64::from_raw(800), // +0.08
                pop_growth_mult: Fixed64::from_raw(200), // +0.02
                stability_drift: Fixed64::ZERO,
            },
        },
    ];
    let pop_types = vec![
        PopTypeRule {
            id: PopTypeId(0),
            political_weight: Fixed64::from_int(1),
            literacy_base: Fixed64::from_raw(2_500),
            tax_efficiency: Fixed64::from_raw(9_000),
            modifier_when_happy: Some(ModifierId(2)),
            needs: Vec::new(),
        },
        PopTypeRule {
            id: PopTypeId(1),
            political_weight: Fixed64::from_int(2),
            literacy_base: Fixed64::from_raw(5_500),
            tax_efficiency: Fixed64::from_raw(11_500),
            modifier_when_happy: None,
            needs: Vec::new(),
        },
    ];
    let mechanics = vec![
        // 0: stability gauge
        MechanicRule {
            id: MechanicId(0),
            enabled_for_all: true,
            enabled_countries: Vec::new(),
            kind: MechanicKindRule::Gauge {
                min: Fixed64::ZERO,
                max: Fixed64::from_int(100),
                initial: Fixed64::from_int(69),
                monthly_drift: Fixed64::from_int(2),
                thresholds: vec![
                    GaugeThresholdRule {
                        min: Fixed64::ZERO,
                        max: Fixed64::from_int(29),
                        modifier: Some(ModifierId(0)),
                        on_enter_event: None,
                    },
                    GaugeThresholdRule {
                        min: Fixed64::from_int(70),
                        max: Fixed64::from_int(100),
                        modifier: Some(ModifierId(1)),
                        on_enter_event: None,
                    },
                ],
                actions: Vec::new(),
            },
        },
        // 1: decrees (only enabled for country 1)
        MechanicRule {
            id: MechanicId(1),
            enabled_for_all: false,
            enabled_countries: vec![1],
            kind: MechanicKindRule::ButtonSet {
                actions: vec![
                    // action 0: grant treasury, shift stability, add timed modifier
                    MechanicActionRule {
                        cooldown_days: 10,
                        treasury_cost: Fixed64::from_int(5),
                        pool_cost: Fixed64::ZERO,
                        good_costs: vec![(GoodId(1), Fixed64::from_int(2))],
                        effects: vec![
                            EffectRule::AddTreasury {
                                amount: Fixed64::from_int(50),
                            },
                            EffectRule::AddMechanicValue {
                                target: MechanicId(0),
                                delta: Fixed64::from_int(-8),
                            },
                            EffectRule::AddModifier {
                                modifier: ModifierId(2),
                                duration_days: 30,
                            },
                        ],
                    },
                    // action 1: broken target for atomic error check
                    MechanicActionRule {
                        cooldown_days: 5,
                        treasury_cost: Fixed64::ZERO,
                        pool_cost: Fixed64::ZERO,
                        good_costs: Vec::new(),
                        effects: vec![EffectRule::AddMechanicValue {
                            target: MechanicId(99),
                            delta: Fixed64::from_int(5),
                        }],
                    },
                    // action 2: expensive action for InsufficientFunds check
                    MechanicActionRule {
                        cooldown_days: 5,
                        treasury_cost: Fixed64::from_int(99_999),
                        pool_cost: Fixed64::ZERO,
                        good_costs: Vec::new(),
                        effects: Vec::new(),
                    },
                ],
            },
        },
    ];

    SimRules {
        catalog_rev: 0x1234_5678,
        defines: SimDefines {
            days_per_month: 30,
            default_tax_rate: Fixed64::from_raw(3_000),
            max_tax_rate: Fixed64::ONE,
            starting_treasury: Fixed64::from_int(100),
        },
        goods,
        pop_types,
        modifiers,
        mechanics,
        buildings: Vec::new(),
        dynamic_vars: Vec::new(),
        events: Vec::new(),
        unit_types: Vec::new(),
        tactics: Vec::new(),
    }
}

fn make_test_world(rules: SimRules) -> WorldState {
    // Province 0 = sea (no pops), 1..=2 = country 1, 3..=4 = country 2
    let edges = vec![
        (0, 1, Fixed64::ONE, 1),
        (1, 2, Fixed64::ONE, 1),
        (2, 3, Fixed64::ONE, 1),
        (3, 4, Fixed64::ONE, 1),
    ];
    let graph = CsrGraph::from_edges(5, &edges);
    let owners = vec![0, 1, 1, 2, 2];
    let taxes = vec![
        Fixed64::ZERO,
        Fixed64::from_int(100),
        Fixed64::from_int(80),
        Fixed64::from_int(90),
        Fixed64::from_int(60),
    ];
    let mut world = WorldState::from_map_data(5, 3, owners, taxes, graph, 42);
    let cohorts = vec![
        // Intentionally unsorted to verify CSR sorting by (province_id, type_id)
        PopCohortInit {
            province_id: 2,
            type_id: PopTypeId(1),
            size: 500,
            wealth: Fixed64::from_int(20),
            happiness: Fixed64::from_raw(6_000),
            literacy: Fixed64::from_raw(5_500),
        },
        PopCohortInit {
            province_id: 1,
            type_id: PopTypeId(1),
            size: 1_000,
            wealth: Fixed64::from_int(30),
            happiness: Fixed64::from_raw(6_500),
            literacy: Fixed64::from_raw(5_500),
        },
        PopCohortInit {
            province_id: 1,
            type_id: PopTypeId(0),
            size: 2_000,
            wealth: Fixed64::from_int(25),
            happiness: Fixed64::from_raw(6_000),
            literacy: Fixed64::from_raw(2_500),
        },
        PopCohortInit {
            province_id: 3,
            type_id: PopTypeId(0),
            size: 1_500,
            wealth: Fixed64::from_int(15),
            happiness: Fixed64::from_raw(6_000),
            literacy: Fixed64::from_raw(2_500),
        },
        PopCohortInit {
            province_id: 4,
            type_id: PopTypeId(1),
            size: 1_000,
            wealth: Fixed64::from_int(20),
            happiness: Fixed64::from_raw(6_000),
            literacy: Fixed64::from_raw(5_500),
        },
    ];
    let pops = PopStore::from_cohorts_grouped(5, cohorts).unwrap();
    world.configure_simulation(rules, pops);
    world.set_province_rgos(
        vec![None, Some(GoodId(0)), None, None, None],
        vec![
            Fixed64::ZERO,
            Fixed64::from_int(1),
            Fixed64::ZERO,
            Fixed64::ZERO,
            Fixed64::ZERO,
        ],
    );
    world
        .apply_command(&Command::SetCountryTaxRate {
            country_id: 1,
            rate: Fixed64::from_raw(3_000),
        })
        .unwrap();
    world
        .apply_command(&Command::SetCountryTaxRate {
            country_id: 2,
            rate: Fixed64::from_raw(3_000),
        })
        .unwrap();
    world
        .apply_command(&Command::AdjustCountryTreasury {
            country_id: 1,
            delta: Fixed64::from_int(100),
            reason: ReasonCode::InitialTreasury,
        })
        .unwrap();
    world
        .apply_command(&Command::AdjustCountryTreasury {
            country_id: 2,
            delta: Fixed64::from_int(100),
            reason: ReasonCode::InitialTreasury,
        })
        .unwrap();
    if let Some(slot) = world.mechanics.good_slot_mut(1, 1) {
        *slot = Fixed64::from_int(5);
    }
    world
}

#[test]
fn pop_store_csr_offsets_and_distribution_conservation() {
    let world = make_test_world(test_rules());
    assert_eq!(world.pops.offsets, vec![0, 0, 2, 3, 4, 5]);
    assert_eq!(world.pops.province_slice(0), 0..0); // sea
    assert_eq!(world.pops.province_slice(1), 0..2);
    assert_eq!(world.pops.type_id[0], PopTypeId(0));
    assert_eq!(world.pops.type_id[1], PopTypeId(1));
    assert_eq!(world.pops.total_population_for_province(0), 0);
    assert_eq!(world.pops.total_population_for_province(1), 3_000);
    assert_eq!(
        world.pops.total_population_for_country(&world.owners, 1),
        3_500
    );

    let total = Fixed64::from_raw(100_003);
    let weights = [
        Fixed64::from_int(1),
        Fixed64::from_int(1),
        Fixed64::from_int(1),
    ];
    let mut out = Vec::new();
    let mut scratch = Vec::new();
    allocate_largest_remainder_with_scratch(total, &weights, &mut out, &mut scratch).unwrap();
    let sum: i128 = out.iter().map(|v| v.raw() as i128).sum();
    assert_eq!(sum, total.raw() as i128);
}

#[test]
fn pops_12_months_conservation_and_growth() {
    let mut world = make_test_world(test_rules());
    let start_pop: i64 = world.pops.size.iter().copied().sum();
    for _ in 0..360 {
        world.step_day();
    }
    let end_pop: i64 = world.pops.size.iter().copied().sum();
    assert!(end_pop > start_pop, "population should grow over 12 months");
    assert_eq!(world.ledger.last_mismatch, None);
    assert_eq!(world.pops.wealth_ledger.last_mismatch, None);
    assert_eq!(world.pops.last_cross_ledger_mismatch, None);
    assert!(world.mechanics.good_amount(1, 0).raw() > 0);
    assert!(world.country_treasuries[1].raw() > Fixed64::from_int(100).raw());
}

#[test]
fn gauge_drift_threshold_switch_and_modifier_bundle_effect() {
    let mut world = make_test_world(test_rules());
    let g_idx = world.mechanics.gauge_index(1, MechanicId(0)).unwrap();
    assert_eq!(world.mechanics.gauges[g_idx].value, Fixed64::from_int(69));
    assert_eq!(world.mechanics.gauges[g_idx].active_threshold, None);
    assert_eq!(
        world.mechanics.country_modifiers[1].tax_income_mult,
        Fixed64::ZERO
    );

    // Month 1: 69 + 2 = 71 -> crosses into high threshold (mod_stability_high: +0.10 tax, +0.25 drift)
    let before_m1 = world.country_treasuries[1];
    world.step_month();
    let tax_m1 = world.country_treasuries[1] - before_m1;
    assert_eq!(world.mechanics.gauges[g_idx].value, Fixed64::from_int(71));
    assert_eq!(world.mechanics.gauges[g_idx].active_threshold, Some(1));
    assert_eq!(
        world.mechanics.country_modifiers[1].tax_income_mult,
        Fixed64::from_raw(1_000)
    );

    // Month 2: drift is now 2.0 + 0.25 = 2.25 -> 73.25; tax must be higher due to +10% modifier
    let before_m2 = world.country_treasuries[1];
    world.step_month();
    let tax_m2 = world.country_treasuries[1] - before_m2;
    assert_eq!(
        world.mechanics.gauges[g_idx].value,
        Fixed64::from_raw(732_500)
    );
    assert!(
        tax_m2.raw() > tax_m1.raw(),
        "tax_m2 ({}) should exceed tax_m1 ({})",
        tax_m2.raw(),
        tax_m1.raw()
    );
}

#[test]
fn button_set_trigger_action_and_atomic_errors() {
    let mut world = make_test_world(test_rules());

    // Atomic error: mechanic not enabled for country 2
    let before = world.hashes();
    let seq = world.command_seq;
    assert_eq!(
        world.apply_command(&Command::TriggerMechanicAction {
            country_id: 2,
            mechanic_id: 1,
            action_idx: 0,
        }),
        Err(CommandError::MechanicNotEnabled)
    );
    assert_eq!(world.hashes(), before);
    assert_eq!(world.command_seq, seq);

    // Atomic error: invalid effect target
    assert_eq!(
        world.apply_command(&Command::TriggerMechanicAction {
            country_id: 1,
            mechanic_id: 1,
            action_idx: 1,
        }),
        Err(CommandError::InvalidEffectTarget)
    );
    assert_eq!(world.hashes(), before);
    assert_eq!(world.command_seq, seq);

    // Atomic error: insufficient funds
    assert_eq!(
        world.apply_command(&Command::TriggerMechanicAction {
            country_id: 1,
            mechanic_id: 1,
            action_idx: 2,
        }),
        Err(CommandError::InsufficientFunds)
    );
    assert_eq!(world.hashes(), before);
    assert_eq!(world.command_seq, seq);

    // Atomic error: invalid ids
    assert_eq!(
        world.apply_command(&Command::TriggerMechanicAction {
            country_id: 99,
            mechanic_id: 1,
            action_idx: 0,
        }),
        Err(CommandError::InvalidCountry)
    );
    assert_eq!(
        world.apply_command(&Command::TriggerMechanicAction {
            country_id: 1,
            mechanic_id: 99,
            action_idx: 0,
        }),
        Err(CommandError::InvalidMechanic)
    );
    assert_eq!(
        world.apply_command(&Command::TriggerMechanicAction {
            country_id: 1,
            mechanic_id: 1,
            action_idx: 99,
        }),
        Err(CommandError::InvalidAction)
    );
    assert_eq!(world.hashes(), before);
    assert_eq!(world.command_seq, seq);

    // Valid trigger: costs 5 treasury + 2 good_1, grants 50 treasury, gauge 69->61, modifier 30d, cooldown 10d
    assert_eq!(
        world.apply_command(&Command::TriggerMechanicAction {
            country_id: 1,
            mechanic_id: 1,
            action_idx: 0,
        }),
        Ok(CommandOutcome::Applied)
    );
    assert_eq!(world.country_treasuries[1], Fixed64::from_int(145));
    assert_eq!(world.mechanics.good_amount(1, 1), Fixed64::from_int(3));
    let g_idx = world.mechanics.gauge_index(1, MechanicId(0)).unwrap();
    assert_eq!(world.mechanics.gauges[g_idx].value, Fixed64::from_int(61));
    assert_eq!(world.mechanics.cooldown_remaining(1, MechanicId(1), 0), 10);
    assert_eq!(world.mechanics.timed_modifiers.len(), 1);
    assert_eq!(world.mechanics.timed_modifiers[0].days_remaining, 30);
    assert_eq!(
        world.mechanics.country_modifiers[1].tax_income_mult,
        Fixed64::from_raw(800)
    );
    assert_eq!(world.command_seq, seq + 1);

    // Atomic error: cooldown
    let after_ok = world.hashes();
    assert_eq!(
        world.apply_command(&Command::TriggerMechanicAction {
            country_id: 1,
            mechanic_id: 1,
            action_idx: 0,
        }),
        Err(CommandError::ActionOnCooldown)
    );
    assert_eq!(world.hashes(), after_ok);

    // Tick 10 days: cooldown expires, modifier drops from 30 to 20 (no infinite stack on re-trigger)
    for _ in 0..10 {
        world.step_day();
    }
    assert_eq!(world.mechanics.cooldown_remaining(1, MechanicId(1), 0), 0);
    assert_eq!(world.mechanics.timed_modifiers[0].days_remaining, 20);

    // Second trigger succeeds (good_1: 3 -> 1), modifier refreshed to max(20, 30) = 30
    assert_eq!(
        world.apply_command(&Command::TriggerMechanicAction {
            country_id: 1,
            mechanic_id: 1,
            action_idx: 0,
        }),
        Ok(CommandOutcome::Applied)
    );
    assert_eq!(world.mechanics.good_amount(1, 1), Fixed64::from_int(1));
    assert_eq!(world.mechanics.timed_modifiers.len(), 1);
    assert_eq!(world.mechanics.timed_modifiers[0].days_remaining, 30);

    // Wait out cooldown -> third trigger must fail atomically due to InsufficientGoods (1 < 2)
    for _ in 0..10 {
        world.step_day();
    }
    let before_no_goods = world.hashes();
    assert_eq!(
        world.apply_command(&Command::TriggerMechanicAction {
            country_id: 1,
            mechanic_id: 1,
            action_idx: 0,
        }),
        Err(CommandError::InsufficientGoods)
    );
    assert_eq!(world.hashes(), before_no_goods);
}

#[test]
fn det_1_vs_8_threads_and_save_reload_with_pops_and_mechanics() {
    let pool_1 = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();
    let pool_8 = rayon::ThreadPoolBuilder::new()
        .num_threads(8)
        .build()
        .unwrap();

    let mut w1 = make_test_world(test_rules());
    let mut w8 = make_test_world(test_rules());

    w1.apply_command(&Command::TriggerMechanicAction {
        country_id: 1,
        mechanic_id: 1,
        action_idx: 0,
    })
    .unwrap();
    w8.apply_command(&Command::TriggerMechanicAction {
        country_id: 1,
        mechanic_id: 1,
        action_idx: 0,
    })
    .unwrap();

    pool_1.install(|| {
        for _ in 0..250 {
            w1.step_day();
        }
    });
    pool_8.install(|| {
        for _ in 0..250 {
            w8.step_day();
        }
    });
    assert_eq!(w1.hashes(), w8.hashes());

    // Save/reload: 125 + postcard + 125 == 250
    let mut split = make_test_world(test_rules());
    split
        .apply_command(&Command::TriggerMechanicAction {
            country_id: 1,
            mechanic_id: 1,
            action_idx: 0,
        })
        .unwrap();
    for _ in 0..125 {
        split.step_day();
    }
    let bytes = postcard::to_allocvec(&split).unwrap();
    let mut reloaded: WorldState = postcard::from_bytes(&bytes).unwrap();
    for _ in 0..125 {
        reloaded.step_day();
    }
    assert_eq!(w1.hashes(), reloaded.hashes());
}
