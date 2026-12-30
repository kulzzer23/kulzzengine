use clap::Parser;
use serde::Serialize;
use std::path::PathBuf;
use std::process::ExitCode;
use vfs_parser::{DiagnosticReport, VfsChecksums, VfsRoot};

#[derive(Debug, Parser)]
#[command(name = "sim_observer", about = "Headless simulation observer and validator")]
struct Cli {
    #[arg(long)]
    validate: bool,
    #[arg(long)]
    soak: bool,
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
    checksums: VfsChecksums,
    diagnostics: DiagnosticReport,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if cli.validate {
        let mut report = DiagnosticReport::new();
        let vfs = VfsRoot::from_project_dir(&cli.project, &cli.mods, &mut report);
        let (files, checksums) = match vfs {
            Some(root) => (root.len(), root.checksums(&mut report)),
            None => (0, VfsChecksums::default()),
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
                checksums,
                diagnostics: report,
            };
            if let Ok(json) = serde_json::to_string_pretty(&out) {
                println!("{}", json);
            }
        } else {
            println!(
                "sim_observer: files={} simulation_checksum={:#018x} client_assets_checksum={:#018x}",
                files, checksums.simulation, checksums.client_assets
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