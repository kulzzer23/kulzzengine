use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let mut project_dir = PathBuf::from(".");
    let mut start_in_player_mode = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--project"
            && let Some(p) = args.next()
        {
            project_dir = PathBuf::from(p);
        } else if arg == "--player" {
            start_in_player_mode = true;
        }
    }

    if let Err(err) = render_client::run_with_options(project_dir, start_in_player_mode) {
        eprintln!("{err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}