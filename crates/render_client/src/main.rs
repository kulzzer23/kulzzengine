use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let mut project_dir: Option<PathBuf> = None;
    let mut start_in_player_mode = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--project"
            && let Some(p) = args.next()
        {
            project_dir = Some(PathBuf::from(p));
        } else if arg == "--player" {
            start_in_player_mode = true;
        }
    }

    let resolved_dir = project_dir.unwrap_or_else(detect_default_project_dir);

    if let Err(err) = render_client::run_with_options(resolved_dir, start_in_player_mode) {
        eprintln!("{err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn detect_default_project_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
        && (exe_dir.join("game").is_dir() || exe_dir.join("project.toml").is_file())
    {
        return exe_dir.to_path_buf();
    }
    if let Ok(cwd) = std::env::current_dir()
        && (cwd.join("game").is_dir() || cwd.join("project.toml").is_file())
    {
        return cwd;
    }
    PathBuf::from(".")
}
