use core_sim::WorldState;
use criterion::{Criterion, criterion_group, criterion_main};

fn bench_sim_10_years(c: &mut Criterion) {
    c.bench_function("sim_3650_days_10k_provinces", |b| {
        b.iter(|| {
            let mut world = WorldState::new_grid(100, 100, 42);
            for _ in 0..3_650 {
                world.step_day();
            }
            world.hashes()
        });
    });
}

criterion_group!(benches, bench_sim_10_years);
criterion_main!(benches);
