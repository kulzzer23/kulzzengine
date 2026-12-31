@echo off
cd /d "%~dp0"
echo Building render_client (release)...
cargo build --release -p render_client
if errorlevel 1 (
    echo Build failed!
    pause
    exit /b 1
)
"target\release\render_client.exe" --project .
if errorlevel 1 (
    echo.
    echo render_client exited with error %errorlevel%.
    pause
)
