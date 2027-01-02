use core_sim::{
    EconError, EconLedger, Fixed64, ReasonCode, SimRng, WorldState, allocate_largest_remainder,
};

#[test]
fn largest_remainder_classic_100_by_3() {
    let total = Fixed64::from_int(100);
    let weights = [Fixed64::ONE, Fixed64::ONE, Fixed64::ONE];
    let mut out = Vec::new();
    allocate_largest_remainder(total, &weights, &mut out).unwrap();
    assert_eq!(out[0].raw(), 333_334);
    assert_eq!(out[1].raw(), 333_333);
    assert_eq!(out[2].raw(), 333_333);
    let sum: i128 = out.iter().map(|x| x.raw() as i128).sum();
    assert_eq!(sum, total.raw() as i128);
}

#[test]
fn largest_remainder_tie_breaking_and_edge_cases() {
    // Ничья: 3 сырых единицы на [1, 1] -> [2, 1] (меньший индекс получает остаток)
    let mut out = Vec::new();
    allocate_largest_remainder(
        Fixed64::from_raw(3),
        &[Fixed64::ONE, Fixed64::ONE],
        &mut out,
    )
    .unwrap();
    assert_eq!(out[0].raw(), 2);
    assert_eq!(out[1].raw(), 1);

    // Отрицательный total
    allocate_largest_remainder(
        Fixed64::from_raw(-5),
        &[Fixed64::ONE, Fixed64::ONE],
        &mut out,
    )
    .unwrap();
    assert_eq!(out[0].raw(), -3);
    assert_eq!(out[1].raw(), -2);

    // Нулевой total
    allocate_largest_remainder(Fixed64::ZERO, &[Fixed64::ZERO, Fixed64::ZERO], &mut out).unwrap();
    assert_eq!(out, vec![Fixed64::ZERO, Fixed64::ZERO]);

    // Ошибки
    assert_eq!(
        allocate_largest_remainder(Fixed64::ONE, &[Fixed64::from_raw(-1)], &mut out),
        Err(EconError::NegativeAmount)
    );
    assert_eq!(
        allocate_largest_remainder(Fixed64::ONE, &[Fixed64::ZERO], &mut out),
        Err(EconError::ZeroTotalWeight)
    );
    assert_eq!(
        allocate_largest_remainder(Fixed64::ONE, &[], &mut out),
        Err(EconError::EmptyWeights)
    );
}

#[test]
fn largest_remainder_stress_1000_cases() {
    let mut rng = SimRng::from_seed(777);
    let mut out = Vec::new();
    let mut weights = Vec::new();

    for _ in 0..1_000 {
        let len = (rng.next_range(16) + 1) as usize;
        weights.clear();
        let mut sum_w = 0i128;
        for _ in 0..len {
            let w = (rng.next_range(10_000) + 1) as i64;
            sum_w += w as i128;
            weights.push(Fixed64::from_raw(w));
        }
        assert!(sum_w > 0);
        let raw_total = (rng.next_range(1_000_000) as i64) - 500_000;
        let total = Fixed64::from_raw(raw_total);
        allocate_largest_remainder(total, &weights, &mut out).unwrap();
        let sum: i128 = out.iter().map(|x| x.raw() as i128).sum();
        assert_eq!(sum, total.raw() as i128);
    }
}

#[test]
fn ledger_transactions_and_atomicity() {
    let mut treasuries = vec![Fixed64::from_int(100), Fixed64::from_int(50)];
    let mut ledger = EconLedger::from_treasuries(&treasuries);

    ledger
        .apply_source(
            &mut treasuries,
            0,
            Fixed64::from_int(25),
            ReasonCode::TaxIncome,
        )
        .unwrap();
    ledger
        .apply_transfer(
            &mut treasuries,
            0,
            1,
            Fixed64::from_int(40),
            ReasonCode::EstateTransfer,
        )
        .unwrap();
    ledger
        .apply_sink(
            &mut treasuries,
            1,
            Fixed64::from_int(10),
            ReasonCode::ArmyUpkeep,
        )
        .unwrap();

    assert_eq!(treasuries[0], Fixed64::from_int(85));
    assert_eq!(treasuries[1], Fixed64::from_int(80));
    assert_eq!(
        ledger.sources_by_reason[ReasonCode::TaxIncome.as_index()],
        250_000
    );
    assert_eq!(
        ledger.transfers_by_reason[ReasonCode::EstateTransfer.as_index()],
        400_000
    );
    assert_eq!(
        ledger.sinks_by_reason[ReasonCode::ArmyUpkeep.as_index()],
        100_000
    );

    // Атомарный отказ при отрицательной сумме и неверном индексе
    assert_eq!(
        ledger.apply_source(
            &mut treasuries,
            0,
            Fixed64::from_raw(-1),
            ReasonCode::Subsidy
        ),
        Err(EconError::NegativeAmount)
    );
    assert_eq!(
        ledger.apply_transfer(&mut treasuries, 0, 99, Fixed64::ONE, ReasonCode::Subsidy),
        Err(EconError::InvalidAccount)
    );
    assert_eq!(treasuries[0], Fixed64::from_int(85));
    assert!(ledger.check_conservation(&treasuries).is_ok());
}

#[test]
fn ledger_detects_bypassed_treasury_mutation() {
    let mut treasuries = vec![Fixed64::from_int(100), Fixed64::from_int(100)];
    let ledger = EconLedger::from_treasuries(&treasuries);

    // Прямая правка в обход EconLedger
    treasuries[0] = treasuries[0] + Fixed64::from_int(5);
    let err = ledger.check_conservation(&treasuries).unwrap_err();
    assert_eq!(err.delta, 50_000);
}

#[test]
fn world_360_days_12_months_conservation_and_save_reload() {
    let mut world = WorldState::new_grid(100, 100, 42);
    for _ in 0..360 {
        world.step_day();
    }
    assert!(world.ledger.last_mismatch.is_none());
    let total_treasury: i128 = world
        .country_treasuries
        .iter()
        .map(|t| t.raw() as i128)
        .sum();
    assert!(total_treasury > 0);
    assert_eq!(world.ledger.period_start_total, total_treasury);

    // Save/Reload через границу месяца (125 + 125 vs 250)
    let mut continuous = WorldState::new_grid(100, 100, 555);
    for _ in 0..250 {
        continuous.step_day();
    }

    let mut split = WorldState::new_grid(100, 100, 555);
    for _ in 0..125 {
        split.step_day();
    }
    let bytes = postcard::to_allocvec(&split).unwrap();
    let mut reloaded: WorldState = postcard::from_bytes(&bytes).unwrap();
    for _ in 0..125 {
        reloaded.step_day();
    }
    assert_eq!(continuous.hashes(), reloaded.hashes());
}
