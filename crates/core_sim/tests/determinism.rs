use core_sim::WorldState;

#[test]
fn det_1_vs_8_threads() {
    let pool_1 = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();
    let pool_8 = rayon::ThreadPoolBuilder::new()
        .num_threads(8)
        .build()
        .unwrap();

    let mut world_1 = WorldState::new_grid(100, 100, 12345);
    let mut world_8 = WorldState::new_grid(100, 100, 12345);

    pool_1.install(|| {
        for _ in 0..1_000 {
            world_1.step_day();
        }
    });

    pool_8.install(|| {
        for _ in 0..1_000 {
            world_8.step_day();
        }
    });

    assert_eq!(world_1.hashes(), world_8.hashes());
}

#[test]
fn save_reload_invariant() {
    let mut continuous = WorldState::new_grid(100, 100, 98765);
    for _ in 0..500 {
        continuous.step_day();
    }

    let mut split = WorldState::new_grid(100, 100, 98765);
    for _ in 0..250 {
        split.step_day();
    }

    let bytes = postcard::to_allocvec(&split).unwrap();
    let mut reloaded: WorldState = postcard::from_bytes(&bytes).unwrap();

    for _ in 0..250 {
        reloaded.step_day();
    }

    assert_eq!(continuous.hashes(), reloaded.hashes());
}