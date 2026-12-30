use core_sim::{
    Command, CommandEnvelope, CommandError, CommandOutcome, EconError, Fixed64, GoodId, MechanicId,
    ModifierId, PopTypeId, ReasonCode, VarKeyId, WorldState,
};

#[test]
fn ids_and_envelope_roundtrip() {
    let env = CommandEnvelope {
        tick: 42,
        issuer_peer: 1,
        country_id: 2,
        seq: 7,
        payload: Command::SetCountryTaxRate {
            country_id: 2,
            rate: Fixed64::from_raw(5_000),
        },
    };
    let bytes = postcard::to_allocvec(&env).unwrap();
    let decoded: CommandEnvelope = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(env, decoded);

    // Проверка размеров компактных ID.
    assert_eq!(core::mem::size_of::<GoodId>(), 2);
    assert_eq!(core::mem::size_of::<PopTypeId>(), 2);
    assert_eq!(core::mem::size_of::<ModifierId>(), 2);
    assert_eq!(core::mem::size_of::<MechanicId>(), 2);
    assert_eq!(core::mem::size_of::<VarKeyId>(), 4);
}

#[test]
fn all_four_commands_and_noop() {
    let mut w = WorldState::new_grid(4, 4, 101);
    assert_eq!(w.command_seq, 0);

    // 1. SetProvinceOwner
    let old_owner = w.owners[0];
    let new_owner = (old_owner + 1) % 16;
    assert_eq!(
        w.apply_command(&Command::SetProvinceOwner {
            province_id: 0,
            new_owner
        }),
        Ok(CommandOutcome::Applied)
    );
    assert_eq!(w.owners[0], new_owner);
    assert_eq!(w.command_seq, 1);
    assert_eq!(
        w.apply_command(&Command::SetProvinceOwner {
            province_id: 0,
            new_owner
        }),
        Ok(CommandOutcome::NoOp)
    );
    assert_eq!(w.command_seq, 1);

    // 2. SetProvinceTaxBase
    let new_tax = Fixed64::from_raw(25_000);
    assert_eq!(
        w.apply_command(&Command::SetProvinceTaxBase {
            province_id: 3,
            new_tax_base: new_tax
        }),
        Ok(CommandOutcome::Applied)
    );
    assert_eq!(w.tax_income[3], new_tax);
    assert_eq!(w.command_seq, 2);
    assert_eq!(
        w.apply_command(&Command::SetProvinceTaxBase {
            province_id: 3,
            new_tax_base: new_tax
        }),
        Ok(CommandOutcome::NoOp)
    );
    assert_eq!(w.command_seq, 2);

    // 3. SetCountryTaxRate
    let half = Fixed64::from_raw(5_000);
    assert_eq!(
        w.apply_command(&Command::SetCountryTaxRate {
            country_id: 1,
            rate: half
        }),
        Ok(CommandOutcome::Applied)
    );
    assert_eq!(w.country_tax_rates[1], half);
    assert_eq!(w.command_seq, 3);
    assert_eq!(
        w.apply_command(&Command::SetCountryTaxRate {
            country_id: 1,
            rate: half
        }),
        Ok(CommandOutcome::NoOp)
    );
    assert_eq!(w.command_seq, 3);

    // 4. AdjustCountryTreasury (+, -, 0)
    assert_eq!(
        w.apply_command(&Command::AdjustCountryTreasury {
            country_id: 2,
            delta: Fixed64::from_int(50),
            reason: ReasonCode::Subsidy,
        }),
        Ok(CommandOutcome::Applied)
    );
    assert_eq!(w.country_treasuries[2], Fixed64::from_int(50));
    assert_eq!(w.command_seq, 4);

    assert_eq!(
        w.apply_command(&Command::AdjustCountryTreasury {
            country_id: 2,
            delta: Fixed64::from_int(-20),
            reason: ReasonCode::ScriptEffect,
        }),
        Ok(CommandOutcome::Applied)
    );
    assert_eq!(w.country_treasuries[2], Fixed64::from_int(30));
    assert_eq!(w.command_seq, 5);

    assert_eq!(
        w.apply_command(&Command::AdjustCountryTreasury {
            country_id: 2,
            delta: Fixed64::ZERO,
            reason: ReasonCode::ScriptEffect,
        }),
        Ok(CommandOutcome::NoOp)
    );
    assert_eq!(w.command_seq, 5);
    assert!(w.ledger.check_conservation(&w.country_treasuries).is_ok());
}

#[test]
fn command_errors_are_strictly_atomic() {
    let mut w = WorldState::new_grid(4, 4, 202);
    w.apply_command(&Command::AdjustCountryTreasury {
        country_id: 0,
        delta: Fixed64::from_raw(i64::MAX - 10),
        reason: ReasonCode::InitialTreasury,
    })
    .unwrap();

    let snapshot = w.clone();
    let hashes_before = w.hashes();

    assert_eq!(
        w.apply_command(&Command::SetProvinceOwner {
            province_id: 999,
            new_owner: 1
        }),
        Err(CommandError::InvalidProvince)
    );
    assert_eq!(
        w.apply_command(&Command::SetProvinceOwner {
            province_id: 0,
            new_owner: 99
        }),
        Err(CommandError::InvalidCountry)
    );
    assert_eq!(
        w.apply_command(&Command::SetProvinceTaxBase {
            province_id: 0,
            new_tax_base: Fixed64::from_raw(-1)
        }),
        Err(CommandError::NegativeTaxBase)
    );
    assert_eq!(
        w.apply_command(&Command::SetCountryTaxRate {
            country_id: 0,
            rate: Fixed64::from_raw(-1)
        }),
        Err(CommandError::TaxRateOutOfRange)
    );
    assert_eq!(
        w.apply_command(&Command::SetCountryTaxRate {
            country_id: 0,
            rate: Fixed64::from_raw(Fixed64::SCALE + 1)
        }),
        Err(CommandError::TaxRateOutOfRange)
    );
    assert_eq!(
        w.apply_command(&Command::AdjustCountryTreasury {
            country_id: 0,
            delta: Fixed64::from_raw(i64::MIN),
            reason: ReasonCode::ScriptEffect,
        }),
        Err(CommandError::Overflow)
    );
    assert_eq!(
        w.apply_command(&Command::AdjustCountryTreasury {
            country_id: 0,
            delta: Fixed64::from_raw(20),
            reason: ReasonCode::Subsidy,
        }),
        Err(CommandError::Econ(EconError::Overflow))
    );

    assert_eq!(w, snapshot);
    assert_eq!(w.hashes(), hashes_before);
}

#[test]
fn tax_rate_half_halves_monthly_tax_with_conservation() {
    let mut full = WorldState::new_grid(8, 8, 303);
    let mut half = WorldState::new_grid(8, 8, 303);

    half.apply_command(&Command::SetCountryTaxRate {
        country_id: 3,
        rate: Fixed64::from_raw(5_000),
    })
    .unwrap();

    for _ in 0..30 {
        full.step_day();
        half.step_day();
    }

    assert!(full.ledger.last_mismatch.is_none());
    assert!(half.ledger.last_mismatch.is_none());
    assert_eq!(
        half.country_treasuries[3].raw(),
        full.country_treasuries[3].raw() / 2
    );
    assert_eq!(half.country_treasuries[4], full.country_treasuries[4]);
}

#[test]
fn commands_preserve_determinism_and_save_reload() {
    let pool_1 = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();
    let pool_8 = rayon::ThreadPoolBuilder::new()
        .num_threads(8)
        .build()
        .unwrap();

    let cmds = [
        Command::SetProvinceOwner {
            province_id: 5,
            new_owner: 2,
        },
        Command::SetProvinceTaxBase {
            province_id: 12,
            new_tax_base: Fixed64::from_raw(30_000),
        },
        Command::SetCountryTaxRate {
            country_id: 2,
            rate: Fixed64::from_raw(7_500),
        },
        Command::AdjustCountryTreasury {
            country_id: 2,
            delta: Fixed64::from_int(100),
            reason: ReasonCode::Subsidy,
        },
        Command::AdjustCountryTreasury {
            country_id: 2,
            delta: Fixed64::from_int(-25),
            reason: ReasonCode::ConstructionCost,
        },
    ];

    let mut w1 = WorldState::new_grid(16, 16, 404);
    let mut w8 = WorldState::new_grid(16, 16, 404);

    for cmd in &cmds {
        w1.apply_command(cmd).unwrap();
        w8.apply_command(cmd).unwrap();
    }

    pool_1.install(|| {
        for _ in 0..60 {
            w1.step_day();
        }
    });
    pool_8.install(|| {
        for _ in 0..60 {
            w8.step_day();
        }
    });

    assert_eq!(w1.hashes(), w8.hashes());

    // Save/Reload mid-run after commands
    let mut split = WorldState::new_grid(16, 16, 404);
    for cmd in &cmds {
        split.apply_command(cmd).unwrap();
    }
    for _ in 0..25 {
        split.step_day();
    }
    let bytes = postcard::to_allocvec(&split).unwrap();
    let mut reloaded: WorldState = postcard::from_bytes(&bytes).unwrap();
    for _ in 0..35 {
        reloaded.step_day();
    }
    assert_eq!(w1.hashes(), reloaded.hashes());
}
