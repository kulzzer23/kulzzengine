mod map_gen;
mod terrain_gen;

use clap::Parser;
use serde::Serialize;
use std::path::PathBuf;
use std::process::ExitCode;
use vfs_parser::{DiagnosticReport, VfsChecksums, VfsRoot, load_map_from_vfs};

#[derive(Debug, Parser)]
#[command(name = "sim_observer", about = "Headless simulation observer and validator")]
struct Cli {
    #[arg(long)]
    validate: bool,
    #[arg(long)]
    soak: bool,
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
    checksums: VfsChecksums,
    diagnostics: DiagnosticReport,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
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
        let (files, checksums, provinces, land_provinces, sea_provinces, edges) = match vfs {
            Some(root) => {
                let entry_map = root.manifest.simulation.entry_map.clone();
                let loaded_map = load_map_from_vfs(&root, &entry_map, &mut report);
                let (p, lp, sp, e) = match loaded_map {
                    Some(m) => (
                        m.definitions.len(),
                        m.land_province_count(),
                        m.sea_province_count(),
                        m.adjacency_edges.len(),
                    ),
                    None => (0, 0, 0, 0),
                };
                (root.len(), root.checksums(&mut report), p, lp, sp, e)
            }
            None => (0, VfsChecksums::default(), 0, 0, 0, 0),
        };

        let ok = if cli.strict {
            report.is_ok_strict()
        } else {
            !report.has_errors()
        };

        if cli.json {
            let out = ValidateOutput {
                ok,
                files,
                provinces,
                land_provinces,
                sea_provinces,
                edges,
                checksums,
                diagnostics: report,
            };
            if let Ok(json) = serde_json::to_string_pretty(&out) {
                println!("{}", json);
            }
        } else {
            println!(
                "sim_observer: files={} provinces={} (land={}, sea={}) edges={} simulation_checksum={:#018x} client_assets_checksum={:#018x}",
                files,
                provinces,
                land_provinces,
                sea_provinces,
                edges,
                checksums.simulation,
                checksums.client_assets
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