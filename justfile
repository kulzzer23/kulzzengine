set windows-shell := ["powershell.exe", "-NoLogo", "-Command"]

check:
    cargo check --workspace --all-targets

lint:
    cargo clippy --workspace --all-targets -- -D warnings

test:
    cargo test --workspace

verify: lint test
    cargo check --workspace --no-default-features
    cargo check -p core_sim --no-default-features

run:
    cargo run -p render_client

run-release:
    cargo run --release -p render_client

git-gui:
    powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File tools/git_gui.ps1 -RepoPath .

bench:
    cargo bench -p core_sim --bench sim_tick -- --quick

validate:
    cargo run -p sim_observer -- --validate

validate-mod:
    cargo run -p sim_observer -- --validate --strict --mod test_mod

soak:
    cargo run --release -p sim_observer -- --soak

context:
    $out = @("=== GIT LOG ===", (git log -n 5 --stat 2>$null | Out-String), "=== GIT DIFF ===", (git diff --stat 2>$null | Out-String), "=== STATUS.md ===", (Get-Content docs/STATUS.md -Raw), "=== active_task.md ===", (Get-Content docs/tasks/active_task.md -Raw)) -join "`n"; $out | Set-Clipboard; Write-Output "Context copied to clipboard."