use core_sim::{
    Command, CommandError, CommandOutcome, CouncilSeatRule, CsrGraph, DynamicVarRule, EffectRule,
    EventId, EventOptionRule, EventRule, Fixed64, GaugeThresholdRule, MechanicActionRule,
    MechanicId, MechanicKindRule, MechanicRule, ModifierBundle, ModifierId, ModifierRule, PopStore,
    ReasonCode, SimRules, SituationPhaseRule, VarKeyId, WorldState,
};

fn make_rules() -> SimRules {
    let mut rules = SimRules::empty();
    rules.catalog_rev = 42;

    rules.modifiers = vec![
        ModifierRule {
            id: ModifierId(0),
            bundle: ModifierBundle {
                stability_drift: Fixed64::from_raw(100),
                ..ModifierBundle::default()
            },
        },
        ModifierRule {
            id: ModifierId(1),
            bundle: ModifierBundle {
                stability_drift: Fixed64::from_raw(-100),
                ..ModifierBundle::default()
            },
        },
    ];

    rules.dynamic_vars = vec![DynamicVarRule {
        id: VarKeyId(0),
        scope: 0,
        default_value: Fixed64::from_int(2),
    }];

    rules.mechanics = vec![
        MechanicRule {
            id: MechanicId(0),
            enabled_for_all: true,
            enabled_countries: Vec::new(),
            kind: MechanicKindRule::Pool {
                min: Fixed64::ZERO,
                max: Fixed64::from_int(100),
                initial: Fixed64::from_int(2),
                monthly_income: Fixed64::from_int(3),
                actions: vec![MechanicActionRule {
                    cooldown_days: 5,
                    treasury_cost: Fixed64::from_int(1),
                    pool_cost: Fixed64::from_int(2),
                    good_costs: Vec::new(),
                    effects: vec![EffectRule::AddVar {
                        var_id: VarKeyId(0),
                        delta: Fixed64::from_int(1),
                    }],
                }],
            },
        },
        MechanicRule {
            id: MechanicId(1),
            enabled_for_all: true,
            enabled_countries: Vec::new(),
            kind: MechanicKindRule::Gauge {
                min: Fixed64::ZERO,
                max: Fixed64::from_int(100),
                initial: Fixed64::from_int(10),
                monthly_drift: Fixed64::from_int(50),
                thresholds: vec![
                    GaugeThresholdRule {
                        min: Fixed64::ZERO,
                        max: Fixed64::from_int(40),
                        modifier: None,
                        on_enter_event: None,
                    },
                    GaugeThresholdRule {
                        min: Fixed64::from_int(41),
                        max: Fixed64::from_int(100),
                        modifier: None,
                        on_enter_event: Some(EventId(1)),
                    },
                ],
                actions: Vec::new(),
            },
        },
        MechanicRule {
            id: MechanicId(2),
            enabled_for_all: true,
            enabled_countries: Vec::new(),
            kind: MechanicKindRule::Council {
                seats: vec![CouncilSeatRule {
                    id: "nobles".to_string(),
                    name_ru: "Дворяне".to_string(),
                    initial_influence: Fixed64::from_int(5),
                    initial_loyalty: Fixed64::from_raw(8_000),
                    high_loyalty_modifier: Some(ModifierId(0)),
                    low_loyalty_modifier: Some(ModifierId(1)),
                    high_loyalty_threshold: Fixed64::from_raw(7_000),
                    low_loyalty_threshold: Fixed64::from_raw(3_000),
                }],
                initial_influence: Fixed64::from_int(5),
                initial_loyalty: Fixed64::from_raw(8_000),
                actions: Vec::new(),
            },
        },
        MechanicRule {
            id: MechanicId(3),
            enabled_for_all: true,
            enabled_countries: Vec::new(),
            kind: MechanicKindRule::Situation {
                min: Fixed64::ZERO,
                max: Fixed64::from_int(100),
                initial: Fixed64::from_int(10),
                monthly_drift: Fixed64::from_int(30),
                phases: vec![
                    SituationPhaseRule {
                        range: [Fixed64::ZERO, Fixed64::from_int(34)],
                        name_ru: "Стабильно".to_string(),
                        modifier: None,
                        on_enter_event: None,
                    },
                    SituationPhaseRule {
                        range: [Fixed64::from_int(35), Fixed64::from_int(100)],
                        name_ru: "Кризис".to_string(),
                        modifier: None,
                        on_enter_event: Some(EventId(0)),
                    },
                ],
                actions: Vec::new(),
                auto_complete: true,
                auto_complete_at: Some(Fixed64::from_int(100)),
            },
        },
    ];

    rules.events = vec![
        EventRule {
            id: EventId(0),
            title: "Кризис".to_string(),
            desc: "Началась новая фаза".to_string(),
            options: vec![
                EventOptionRule {
                    label: "Принять меры".to_string(),
                    effects: vec![
                        EffectRule::AddTreasury {
                            amount: Fixed64::from_int(10),
                        },
                        EffectRule::AddVar {
                            var_id: VarKeyId(0),
                            delta: Fixed64::from_int(3),
                        },
                        EffectRule::AddPool {
                            target: MechanicId(0),
                            delta: Fixed64::from_int(1),
                        },
                        EffectRule::AddCouncil {
                            target: MechanicId(2),
                            seat_idx: 0,
                            influence_delta: Fixed64::from_int(1),
                            loyalty_delta: Fixed64::from_raw(2_000),
                        },
                        EffectRule::AddModifier {
                            modifier: ModifierId(0),
                            duration_days: 60,
                        },
                    ],
                },
                EventOptionRule {
                    label: "Дорогое решение".to_string(),
                    effects: vec![EffectRule::AddTreasury {
                        amount: Fixed64::from_int(-1000),
                    }],
                },
                EventOptionRule {
                    label: "Сбросить переменную".to_string(),
                    effects: vec![EffectRule::SetVar {
                        var_id: VarKeyId(0),
                        value: Fixed64::from_int(42),
                    }],
                },
            ],
        },
        EventRule {
            id: EventId(1),
            title: "Новый порог".to_string(),
            desc: "Шкала пересекла порог".to_string(),
            options: vec![EventOptionRule {
                label: "Учесть".to_string(),
                effects: vec![EffectRule::AddVar {
                    var_id: VarKeyId(0),
                    delta: Fixed64::from_int(1),
                }],
            }],
        },
        EventRule {
            id: EventId(2),
            title: "Недовольство".to_string(),
            desc: "Лояльность упала".to_string(),
            options: vec![EventOptionRule {
                label: "Узнать".to_string(),
                effects: vec![
                    EffectRule::AddCouncil {
                        target: MechanicId(2),
                        seat_idx: 0,
                        influence_delta: Fixed64::ZERO,
                        loyalty_delta: Fixed64::from_raw(-6_000),
                    },
                    EffectRule::AddSituation {
                        target: MechanicId(3),
                        delta: Fixed64::from_int(-10),
                    },
                ],
            }],
        },
    ];

    rules
}

fn configured_world(rules: SimRules) -> WorldState {
    let mut world = WorldState::new_grid(4, 4, 777);
    world.configure_simulation(rules, PopStore::default());
    world
}

fn pool_value(world: &WorldState, country_id: u16) -> Fixed64 {
    world
        .mechanics
        .pool_value(country_id, MechanicId(0))
        .unwrap_or(Fixed64::ZERO)
}

#[test]
fn pool_monthly_tick_clamps_and_pool_action_charges_pool_and_treasury() {
    let mut clamp_rules = make_rules();
    if let Some(mech) = clamp_rules
        .mechanics
        .iter_mut()
        .find(|m| m.id == MechanicId(0))
        && let MechanicKindRule::Pool {
            max,
            initial,
            monthly_income,
            ..
        } = &mut mech.kind
    {
        *max = Fixed64::from_int(10);
        *initial = Fixed64::from_int(8);
        *monthly_income = Fixed64::from_int(3);
    }
    let mut upper = configured_world(clamp_rules.clone());
    upper.step_month();
    assert_eq!(pool_value(&upper, 1), Fixed64::from_int(10));
    upper.step_month();
    assert_eq!(pool_value(&upper, 1), Fixed64::from_int(10));

    if let Some(mech) = clamp_rules
        .mechanics
        .iter_mut()
        .find(|m| m.id == MechanicId(0))
        && let MechanicKindRule::Pool {
            initial,
            monthly_income,
            ..
        } = &mut mech.kind
    {
        *initial = Fixed64::from_int(2);
        *monthly_income = Fixed64::from_int(-10);
    }
    let mut lower = configured_world(clamp_rules);
    lower.step_month();
    assert_eq!(pool_value(&lower, 1), Fixed64::ZERO);

    let mut world = configured_world(make_rules());
    world
        .apply_command(&Command::AdjustCountryTreasury {
            country_id: 1,
            delta: Fixed64::from_int(100),
            reason: ReasonCode::InitialTreasury,
        })
        .expect("treasury setup should succeed");
    assert_eq!(pool_value(&world, 1), Fixed64::from_int(2));
    assert_eq!(
        world.mechanics.country_var_value(1, VarKeyId(0)),
        Fixed64::from_int(2)
    );

    assert_eq!(
        world.apply_command(&Command::TriggerMechanicAction {
            country_id: 1,
            mechanic_id: 0,
            action_idx: 0,
        }),
        Ok(CommandOutcome::Applied)
    );
    assert_eq!(pool_value(&world, 1), Fixed64::ZERO);
    assert_eq!(world.country_treasuries[1], Fixed64::from_int(99));
    assert_eq!(
        world.mechanics.country_var_value(1, VarKeyId(0)),
        Fixed64::from_int(3)
    );
    assert!(
        world
            .ledger
            .check_conservation(&world.country_treasuries)
            .is_ok()
    );

    let snapshot = world.clone();
    assert_eq!(
        world.apply_command(&Command::TriggerMechanicAction {
            country_id: 1,
            mechanic_id: 0,
            action_idx: 0,
        }),
        Err(CommandError::ActionOnCooldown)
    );
    assert_eq!(world, snapshot);
}

#[test]
fn situation_phase_change_enqueues_event_once_and_resolve_event_is_atomic() {
    let mut world = configured_world(make_rules());
    let s_idx = world
        .mechanics
        .situation_index(1, MechanicId(3))
        .expect("situation state");
    assert_eq!(world.mechanics.situations[s_idx].active_phase_idx, Some(0));
    assert!(world.mechanics.situations[s_idx].active);

    for _ in 0..30 {
        world.step_day();
    }
    let s_idx = world
        .mechanics
        .situation_index(1, MechanicId(3))
        .expect("situation state");
    assert_eq!(
        world.mechanics.situations[s_idx].value,
        Fixed64::from_int(40)
    );
    assert_eq!(world.mechanics.situations[s_idx].active_phase_idx, Some(1));
    let pending = world
        .mechanics
        .pending_event_index(1, EventId(0))
        .expect("phase event must be pending");
    assert_eq!(world.mechanics.pending_events[pending].triggered_day, 30);
    assert!(world.mechanics.pending_event_index(1, EventId(1)).is_some());
    let pending_count = world.mechanics.pending_events.len();

    // Повторный месяц в той же фазе не должен ставить событие заново.
    for _ in 0..30 {
        world.step_day();
    }
    assert_eq!(world.mechanics.pending_events.len(), pending_count);
    assert!(world.mechanics.pending_event_index(1, EventId(0)).is_some());

    let before_invalid = world.clone();
    assert_eq!(
        world.apply_command(&Command::ResolveEvent {
            country_id: 1,
            event_id: 0,
            option_idx: 99,
        }),
        Err(CommandError::InvalidEventOption)
    );
    assert_eq!(world, before_invalid);
    assert_eq!(
        world.apply_command(&Command::ResolveEvent {
            country_id: 1,
            event_id: 0,
            option_idx: 1,
        }),
        Err(CommandError::InsufficientFunds)
    );
    assert_eq!(world, before_invalid);
    assert_eq!(
        world.apply_command(&Command::ResolveEvent {
            country_id: 1,
            event_id: 777,
            option_idx: 0,
        }),
        Err(CommandError::InvalidEvent)
    );
    assert_eq!(world, before_invalid);

    let pool_before = pool_value(&world, 1);
    let treasury_before = world.country_treasuries[1];
    let var_before = world.mechanics.country_var_value(1, VarKeyId(0));
    let seat_idx = world
        .mechanics
        .council_seat_index(1, MechanicId(2), 0)
        .expect("council seat");
    let influence_before = world.mechanics.council_seats[seat_idx].influence;
    let loyalty_before = world.mechanics.council_seats[seat_idx].loyalty;

    assert_eq!(
        world.apply_command(&Command::ResolveEvent {
            country_id: 1,
            event_id: 0,
            option_idx: 0,
        }),
        Ok(CommandOutcome::Applied)
    );
    assert!(world.mechanics.pending_event_index(1, EventId(0)).is_none());
    assert_eq!(
        world.country_treasuries[1],
        treasury_before + Fixed64::from_int(10)
    );
    assert_eq!(
        pool_value(&world, 1),
        (pool_before + Fixed64::from_int(1)).min(Fixed64::from_int(100))
    );
    assert_eq!(
        world.mechanics.country_var_value(1, VarKeyId(0)),
        var_before + Fixed64::from_int(3)
    );
    let seat_idx = world
        .mechanics
        .council_seat_index(1, MechanicId(2), 0)
        .expect("council seat");
    assert_eq!(
        world.mechanics.council_seats[seat_idx].influence,
        influence_before + Fixed64::from_int(1)
    );
    assert_eq!(
        world.mechanics.council_seats[seat_idx].loyalty,
        loyalty_before + Fixed64::from_raw(2_000)
    );
    assert!(
        world
            .ledger
            .check_conservation(&world.country_treasuries)
            .is_ok()
    );
    assert_eq!(
        world.ledger.sources_by_reason[ReasonCode::ScriptEffect.as_index()],
        Fixed64::from_int(10).raw() as i128
    );

    let after_resolve = world.clone();
    assert_eq!(
        world.apply_command(&Command::ResolveEvent {
            country_id: 1,
            event_id: 0,
            option_idx: 0,
        }),
        Err(CommandError::EventNotPending)
    );
    assert_eq!(world, after_resolve);
}

#[test]
fn council_loyalty_modifier_and_set_var_effects_apply() {
    let mut world = configured_world(make_rules());
    assert_eq!(
        world.mechanics.country_modifiers[1].stability_drift,
        Fixed64::from_raw(100)
    );
    let day = world.core.day;
    assert!(world.mechanics.enqueue_event(1, EventId(2), day));
    assert_eq!(
        world.apply_command(&Command::ResolveEvent {
            country_id: 1,
            event_id: 2,
            option_idx: 0,
        }),
        Ok(CommandOutcome::Applied)
    );
    let seat_idx = world
        .mechanics
        .council_seat_index(1, MechanicId(2), 0)
        .expect("council seat");
    assert_eq!(
        world.mechanics.council_seats[seat_idx].loyalty,
        Fixed64::from_raw(2_000)
    );
    assert_eq!(
        world.mechanics.country_modifiers[1].stability_drift,
        Fixed64::from_raw(-100)
    );
    let s_idx = world
        .mechanics
        .situation_index(1, MechanicId(3))
        .expect("situation state");
    assert_eq!(world.mechanics.situations[s_idx].value, Fixed64::ZERO);

    let day = world.core.day;
    assert!(world.mechanics.enqueue_event(1, EventId(0), day));
    assert_eq!(
        world.apply_command(&Command::ResolveEvent {
            country_id: 1,
            event_id: 0,
            option_idx: 2,
        }),
        Ok(CommandOutcome::Applied)
    );
    assert_eq!(
        world.mechanics.country_var_value(1, VarKeyId(0)),
        Fixed64::from_int(42)
    );
}

#[test]
fn identical_runs_produce_identical_subsystem_hashes() {
    let run = || {
        let mut world = configured_world(make_rules());
        for _ in 0..30 {
            world.step_day();
        }
        let _ = world.apply_command(&Command::ResolveEvent {
            country_id: 1,
            event_id: 0,
            option_idx: 0,
        });
        let _ = world.apply_command(&Command::ResolveEvent {
            country_id: 1,
            event_id: 1,
            option_idx: 0,
        });
        let _ = world.apply_command(&Command::TriggerMechanicAction {
            country_id: 1,
            mechanic_id: 0,
            action_idx: 0,
        });
        for _ in 0..45 {
            world.step_day();
        }
        world
    };

    let first = run();
    let second = run();
    assert_eq!(first.hashes(), second.hashes());
    assert_eq!(first.hashes().combined, second.hashes().combined);

    // Проверяем, что серверный граф используется в сборке хешей без паники.
    let graph = CsrGraph::from_edges(2, &[(0, 1, Fixed64::ONE, 1)]);
    let mut small = WorldState::from_map_data(
        2,
        2,
        vec![0, 1],
        vec![Fixed64::ZERO, Fixed64::ZERO],
        graph,
        99,
    );
    small.configure_simulation(make_rules(), PopStore::default());
    let before = small.hashes();
    small.step_month();
    assert_ne!(before.mechanics, small.hashes().mechanics);
}
