mod map_gen;
mod terrain_gen;

use clap::Parser;
use serde::Serialize;
use std::path::PathBuf;
use std::process::ExitCode;
use vfs_parser::{
    DiagnosticReport, SchemaRegistry, VfsChecksums, VfsRoot, compile_catalog_from_vfs,
    load_map_from_vfs,
};

#[derive(Debug, Parser)]
#[command(name = "sim_observer", about = "Headless simulation observer and validator")]
struct Cli {
    #[arg(long)]
    validate: bool,
    #[arg(long)]
    soak: bool,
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
    catalog_rev: String,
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
    catalog_rev: u64,
    checksums: VfsChecksums,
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

    if cli.validate {
        let mut report = DiagnosticReport::new();
        let vfs = VfsRoot::from_project_dir(&cli.project, &cli.mods, &mut report);
        let summary = match vfs {
            Some(root) => {
                let entry_map = root.manifest.simulation.entry_map.clone();
                let loaded_map = load_map_from_vfs(&root, &entry_map, &mut report);
                let catalog = compile_catalog_from_vfs(&root, loaded_map.as_ref(), &mut report);
                let (provinces, land_provinces, sea_provinces, edges) = match loaded_map {
                    Some(m) => (
                        m.definitions.len(),
                        m.land_province_count(),
                        m.sea_province_count(),
                        m.adjacency_edges.len(),
                    ),
                    None => (0, 0, 0, 0),
                };
                let checksums = root.checksums(&mut report);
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
                    catalog_rev: catalog.revision.0,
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
                catalog_rev: format!("{:#018x}", summary.catalog_rev),
                checksums: summary.checksums,
                diagnostics: report,
            };
            if let Ok(json) = serde_json::to_string_pretty(&out) {
                println!("{}", json);
            }
        } else {
            println!(
                "sim_observer: files={} provinces={} (land={}, sea={}) edges={} countries={} goods={} pop_types={} modifiers={} mechanics={} catalog_rev={:#018x} simulation_checksum={:#018x} client_assets_checksum={:#018x}",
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
                summary.catalog_rev,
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
