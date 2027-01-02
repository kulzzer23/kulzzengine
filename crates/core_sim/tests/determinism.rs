use core_sim::{CsrGraph, Fixed64, WorldState};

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

#[test]
fn from_map_data_det_1_vs_4_threads() {
    let pool_1 = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();
    let pool_4 = rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .unwrap();

    let edges = vec![
        (0, 1, Fixed64::from_raw(15_000), 2),
        (0, 2, Fixed64::from_raw(40_000), 4),
        (1, 3, Fixed64::from_raw(40_000), 4),
        (2, 3, Fixed64::from_raw(30_000), 9),
        (3, 4, Fixed64::from_raw(10_000), 1),
    ];
    let graph = CsrGraph::from_edges(5, &edges);
    let owners = vec![0, 0, 1, 2, 2];
    let taxes = vec![
        Fixed64::ZERO,
        Fixed64::ZERO,
        Fixed64::from_raw(12_000),
        Fixed64::from_raw(6_000),
        Fixed64::from_raw(14_000),
    ];

    let mut w1 = WorldState::from_map_data(5, 3, owners.clone(), taxes.clone(), graph.clone(), 777);
    let mut w4 = WorldState::from_map_data(5, 3, owners, taxes, graph, 777);

    pool_1.install(|| {
        for _ in 0..200 {
            w1.step_day();
        }
    });
    pool_4.install(|| {
        for _ in 0..200 {
            w4.step_day();
        }
    });

    assert_eq!(w1.hashes(), w4.hashes());
    assert_eq!(w1.country_treasuries[0], Fixed64::ZERO);
    // 200 days => 6 monthly tax ticks (days 30, 60, 90, 120, 150, 180)
    assert_eq!(w1.country_treasuries[1], Fixed64::from_raw(12_000 * 6));
    assert_eq!(w1.country_treasuries[2], Fixed64::from_raw(20_000 * 6));
}
