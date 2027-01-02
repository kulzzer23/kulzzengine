mod map_gen;
mod terrain_gen;

use clap::Parser;
use core_sim::sdk::ModuleHost;
use core_sim::{CsrGraph, Fixed64, MechanicKindRule, WorldState};
use serde::Serialize;
use std::path::PathBuf;
use std::process::ExitCode;
use vfs_parser::{
    DiagnosticReport, MechanicArchetype, SchemaRegistry, VfsChecksums, VfsRoot, build_sim_rules,
    compile_catalog_from_vfs, configure_world_from_catalog, load_map_from_vfs,
};

#[derive(Debug, Parser)]
#[command(
    name = "sim_observer",
    about = "Headless simulation observer and validator"
)]
struct Cli {
    #[arg(long)]
    validate: bool,
    #[arg(long)]
    soak: bool,
    #[arg(long = "smoke-sim")]
    smoke_sim: Option<u64>,
    #[arg(long = "dump-schema")]
    dump_schema: bool,
    #[arg(long = "gen-starter-map")]
    gen_starter_map: Option<PathBuf>,
    #[arg(long = "gen-terrain-textures")]
    gen_terrain_textures: Option<PathBuf>,
    #[arg(long, default_value = ".")]
    project: PathBuf,
    #[arg(long = "mod")]
    mods: Vec<String>,
    #[arg(long)]
    strict: bool,
    #[arg(long)]
    json: bool,
}

#[derive(Serialize)]
struct ValidateOutput {
    ok: bool,
    files: usize,
    provinces: usize,
    land_provinces: usize,
    sea_provinces: usize,
    edges: usize,
    countries: usize,
    goods: usize,
    pop_types: usize,
    modifiers: usize,
    mechanics: usize,
    buildings: usize,
    catalog_rev: String,
    rules_hash: String,
    checksums: VfsChecksums,
    diagnostics: DiagnosticReport,
}

#[derive(Default)]
struct ValidateSummary {
    files: usize,
    provinces: usize,
    land_provinces: usize,
    sea_provinces: usize,
    edges: usize,
    countries: usize,
    goods: usize,
    pop_types: usize,
    modifiers: usize,
    mechanics: usize,
    buildings: usize,
    catalog_rev: u64,
    rules_hash: u64,
    checksums: VfsChecksums,
}

fn simulation_checksum_with_modules(vfs_checksum: u64) -> u64 {
    let mut modules = ModuleHost::default();
    if crate::register_modules_for_observer(&mut modules).is_ok() {
        vfs_checksum ^ modules.combined_hash()
    } else {
        vfs_checksum
    }
}

fn register_modules_for_observer(
    host: &mut ModuleHost,
) -> Result<(), core_sim::sdk::ModuleInitError> {
    core_sim::modules::register_all_modules(host)
}

fn validate_live_modules(
    map: &vfs_parser::LoadedMap,
    catalog: &vfs_parser::CompiledCatalog,
    rules: core_sim::SimRules,
) -> Vec<(String, core_sim::sdk::ModuleDiag)> {
    let edges: Vec<(u32, u32, Fixed64, u32)> = map
        .adjacency_edges
        .iter()
        .map(|edge| (edge.a, edge.b, Fixed64::from_raw(edge.cost_raw), edge.flags))
        .collect();
    let province_count = map.definitions.len();
    let graph = CsrGraph::from_edges(province_count, &edges);
    let mut owners = Vec::with_capacity(province_count);
    let mut taxes = Vec::with_capacity(province_count);
    let mut max_owner: u16 = 0;
    for def in &map.definitions {
        owners.push(def.owner_id);
        taxes.push(Fixed64::from_raw(def.base_tax));
        if def.owner_id > max_owner {
            max_owner = def.owner_id;
        }
    }
    let country_count = usize::from(max_owner) + 1;
    let mut world =
        WorldState::from_map_data(province_count, country_count, owners, taxes, graph, 42);
    if vfs_parser::configure_world_from_catalog(&mut world, map, catalog, rules).is_err() {
        return Vec::new();
    }
    let read = core_sim::sdk::WorldRead::from_core(&world.core);
    world
        .modules
        .validate_all(&read)
        .into_iter()
        .map(|(id, diag)| {
            let slug = world
                .modules
                .manifests()
                .find(|manifest| manifest.id == id)
                .map(|manifest| manifest.slug.to_string())
                .unwrap_or_else(|| format!("module#{}", id.0));
            (slug, diag)
        })
        .collect()
}

fn fmt_fixed(raw: i64) -> String {
    let sign = if raw < 0 { "-" } else { "" };
    let abs = (raw as i128).abs();
    format!("{}{}.{:04}", sign, abs / 10_000, abs % 10_000)
}

fn run_smoke_sim(cli: &Cli, months: u64) -> ExitCode {
    let mut report = DiagnosticReport::new();
    let Some(vfs) = VfsRoot::from_project_dir(&cli.project, &cli.mods, &mut report) else {
        for d in &report.items {
            eprintln!("  {}", d);
        }
        return ExitCode::FAILURE;
    };
    let entry_map = vfs.manifest.simulation.entry_map.clone();
    let Some(map) = load_map_from_vfs(&vfs, &entry_map, &mut report) else {
        for d in &report.items {
            eprintln!("  {}", d);
        }
        return ExitCode::FAILURE;
    };
    let catalog = compile_catalog_from_vfs(&vfs, Some(&map), &mut report);
    let rules = build_sim_rules(&catalog, &mut report);
    if report.has_errors() {
        for d in &report.items {
            eprintln!("  {}", d);
        }
        return ExitCode::FAILURE;
    }

    let edges: Vec<(u32, u32, Fixed64, u32)> = map
        .adjacency_edges
        .iter()
        .map(|e| (e.a, e.b, Fixed64::from_raw(e.cost_raw), e.flags))
        .collect();
    let province_count = map.definitions.len();
    let graph = CsrGraph::from_edges(province_count, &edges);

    let mut owners = Vec::with_capacity(province_count);
    let mut taxes = Vec::with_capacity(province_count);
    let mut max_owner: u16 = 0;
    for def in &map.definitions {
        owners.push(def.owner_id);
        taxes.push(Fixed64::from_raw(def.base_tax));
        if def.owner_id > max_owner {
            max_owner = def.owner_id;
        }
    }
    for c in &catalog.countries {
        if c.map_owner_id > max_owner {
            max_owner = c.map_owner_id;
        }
    }
    let country_count = (max_owner as usize) + 1;
    let mut world =
        WorldState::from_map_data(province_count, country_count, owners, taxes, graph, 42);

    if let Err(err) = configure_world_from_catalog(&mut world, &map, &catalog, rules) {
        eprintln!("sim_observer: configure_world_from_catalog failed: {}", err);
        return ExitCode::FAILURE;
    }

    let start_pop: i64 = world.pops.size.iter().copied().sum();
    let start_treasury_total: i128 = world
        .country_treasuries
        .iter()
        .skip(1)
        .map(|t| t.raw() as i128)
        .sum();
    let dpm = world.rules.defines.days_per_month.max(1) as u64;
    let total_days = months.saturating_mul(dpm);
    for _ in 0..total_days {
        world.step_day();
    }

    let end_pop: i64 = world.pops.size.iter().copied().sum();
    let end_treasury_total: i128 = world
        .country_treasuries
        .iter()
        .skip(1)
        .map(|t| t.raw() as i128)
        .sum();
    let hashes = world.hashes();
    let mut checksums = vfs.checksums(&mut report);
    checksums.simulation = simulation_checksum_with_modules(checksums.simulation);

    println!(
        "sim_observer smoke-sim: months={} days={} cohorts={} pop={}->{} total_treasury={}->{} goods={} rules_hash={:#018x} combined_hash={:#018x} client_assets_checksum={:#018x}",
        months,
        world.day,
        world.pops.cohort_count(),
        start_pop,
        end_pop,
        fmt_fixed(start_treasury_total.clamp(i64::MIN as i128, i64::MAX as i128) as i64),
        fmt_fixed(end_treasury_total.clamp(i64::MIN as i128, i64::MAX as i128) as i64),
        world.rules.goods.len(),
        hashes.rules,
        hashes.combined,
        checksums.client_assets,
    );

    for g in &world.mechanics.gauges {
        if g.country_id == 0 {
            continue;
        }
        let mech_def = catalog.mechanics.get(g.mechanic_id.0 as usize);
        let mech_name = mech_def.map(|m| m.id.as_str()).unwrap_or("gauge");
        let thresh_label = match (mech_def, g.active_threshold) {
            (Some(md), Some(t_idx)) => match &md.archetype {
                MechanicArchetype::Gauge { thresholds, .. } => thresholds
                    .get(t_idx as usize)
                    .map(|t| t.id.as_str())
                    .unwrap_or("none"),
                MechanicArchetype::Pool { .. } | MechanicArchetype::ButtonSet { .. } => "none",
                MechanicArchetype::Council { .. } | MechanicArchetype::Situation { .. } => "none",
            },
            _ => "none",
        };
        let range = world
            .rules
            .mechanic_rule(g.mechanic_id)
            .and_then(|r| match r.kind {
                MechanicKindRule::Gauge { min, max, .. } => Some((min.raw(), max.raw())),
                MechanicKindRule::Pool { .. } | MechanicKindRule::ButtonSet { .. } => None,
                MechanicKindRule::Council { .. } => None,
                MechanicKindRule::Situation { min, max, .. } => Some((min.raw(), max.raw())),
            })
            .unwrap_or((0, 0));
        println!(
            "  country={} {}={} [{}..{}] threshold={} treasury={}",
            g.country_id,
            mech_name,
            fmt_fixed(g.value.raw()),
            fmt_fixed(range.0),
            fmt_fixed(range.1),
            thresh_label,
            fmt_fixed(
                world
                    .country_treasuries
                    .get(g.country_id as usize)
                    .map(|t| t.raw())
                    .unwrap_or(0)
            )
        );
    }

    let mut total_rgo: i128 = 0;
    let mut total_bld_out: i128 = 0;
    let mut total_bld_in: i128 = 0;
    let mut total_pop_in: i128 = 0;
    for entry in &world.good_flows.entries {
        total_rgo += entry.from_rgo.raw() as i128;
        total_bld_out += entry.from_buildings.raw() as i128;
        total_bld_in += entry.to_buildings.raw() as i128;
        total_pop_in += entry.to_pops.raw() as i128;
    }
    println!(
        "  goods_flow_last_month: rgo={} bld_out={} bld_in={} pop_in={}",
        fmt_fixed(total_rgo.clamp(i64::MIN as i128, i64::MAX as i128) as i64),
        fmt_fixed(total_bld_out.clamp(i64::MIN as i128, i64::MAX as i128) as i64),
        fmt_fixed(total_bld_in.clamp(i64::MIN as i128, i64::MAX as i128) as i64),
        fmt_fixed(total_pop_in.clamp(i64::MIN as i128, i64::MAX as i128) as i64),
    );

    let ledger_ok = world.ledger.last_mismatch.is_none()
        && world.pops.wealth_ledger.last_mismatch.is_none()
        && world.pops.last_cross_ledger_mismatch.is_none();
    println!(
        "  ledgers: treasury_mismatch={:?} pop_wealth_mismatch={:?} cross_mismatch={:?}",
        world.ledger.last_mismatch,
        world.pops.wealth_ledger.last_mismatch,
        world.pops.last_cross_ledger_mismatch,
    );

    if ledger_ok && !report.has_errors() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if cli.dump_schema {
        let schema = SchemaRegistry::builtin();
        return match serde_json::to_string_pretty(&schema) {
            Ok(json) => {
                println!("{}", json);
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("sim_observer: failed to serialize schema: {}", err);
                ExitCode::FAILURE
            }
        };
    }

    if let Some(out_dir) = cli.gen_starter_map {
        return match map_gen::generate_starter_map(&out_dir) {
            Ok(summary) => {
                println!("{}", summary);
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("sim_observer: {}", err);
                ExitCode::FAILURE
            }
        };
    }

    if let Some(out_dir) = cli.gen_terrain_textures {
        return match terrain_gen::generate_terrain_textures(&out_dir) {
            Ok(summary) => {
                println!("{}", summary);
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("sim_observer: {}", err);
                ExitCode::FAILURE
            }
        };
    }

    if let Some(months) = cli.smoke_sim {
        return run_smoke_sim(&cli, months);
    }

    if cli.validate {
        let mut report = DiagnosticReport::new();
        let vfs = VfsRoot::from_project_dir(&cli.project, &cli.mods, &mut report);
        let summary = match vfs {
            Some(root) => {
                let entry_map = root.manifest.simulation.entry_map.clone();
                let loaded_map = load_map_from_vfs(&root, &entry_map, &mut report);
                let catalog = compile_catalog_from_vfs(&root, loaded_map.as_ref(), &mut report);
                let rules = build_sim_rules(&catalog, &mut report);
                let rules_hash = rules.compute_hash();
                if let Some(map) = loaded_map.as_ref() {
                    for (slug, diag) in validate_live_modules(map, &catalog, rules.clone()) {
                        if !diag.ok || !diag.messages.is_empty() {
                            println!(
                                "module_diag: slug={} ok={} messages={}",
                                slug,
                                diag.ok,
                                diag.messages.join("; ")
                            );
                        }
                    }
                }
                let (provinces, land_provinces, sea_provinces, edges) = match loaded_map {
                    Some(m) => (
                        m.definitions.len(),
                        m.land_province_count(),
                        m.sea_province_count(),
                        m.adjacency_edges.len(),
                    ),
                    None => (0, 0, 0, 0),
                };
                let mut checksums = root.checksums(&mut report);
                checksums.simulation = simulation_checksum_with_modules(checksums.simulation);
                ValidateSummary {
                    files: root.len(),
                    provinces,
                    land_provinces,
                    sea_provinces,
                    edges,
                    countries: catalog.countries.len(),
                    goods: catalog.goods.len(),
                    pop_types: catalog.pop_types.len(),
                    modifiers: catalog.modifiers.len(),
                    mechanics: catalog.mechanics.len(),
                    buildings: catalog.buildings.len(),
                    catalog_rev: catalog.revision.0,
                    rules_hash,
                    checksums,
                }
            }
            None => ValidateSummary::default(),
        };

        let ok = if cli.strict {
            report.is_ok_strict()
        } else {
            !report.has_errors()
        };

        if cli.json {
            let out = ValidateOutput {
                ok,
                files: summary.files,
                provinces: summary.provinces,
                land_provinces: summary.land_provinces,
                sea_provinces: summary.sea_provinces,
                edges: summary.edges,
                countries: summary.countries,
                goods: summary.goods,
                pop_types: summary.pop_types,
                modifiers: summary.modifiers,
                mechanics: summary.mechanics,
                buildings: summary.buildings,
                catalog_rev: format!("{:#018x}", summary.catalog_rev),
                rules_hash: format!("{:#018x}", summary.rules_hash),
                checksums: summary.checksums,
                diagnostics: report,
            };
            if let Ok(json) = serde_json::to_string_pretty(&out) {
                println!("{}", json);
            }
        } else {
            println!(
                "sim_observer: files={} provinces={} (land={}, sea={}) edges={} countries={} goods={} pop_types={} modifiers={} mechanics={} buildings={} catalog_rev={:#018x} rules_hash={:#018x} simulation_checksum={:#018x} client_assets_checksum={:#018x}",
                summary.files,
                summary.provinces,
                summary.land_provinces,
                summary.sea_provinces,
                summary.edges,
                summary.countries,
                summary.goods,
                summary.pop_types,
                summary.modifiers,
                summary.mechanics,
                summary.buildings,
                summary.catalog_rev,
                summary.rules_hash,
                summary.checksums.simulation,
                summary.checksums.client_assets
            );
            for d in &report.items {
                println!("  {}", d);
            }
        }

        if ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    } else if cli.soak {
        println!("sim_observer: soak stub");
        ExitCode::SUCCESS
    } else {
        println!("sim_observer: ready");
        ExitCode::SUCCESS
    }
}
