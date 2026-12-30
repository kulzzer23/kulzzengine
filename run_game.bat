@echo off
cd /d "%~dp0"
if not exist "target\debug\render_client.exe" (
    echo Building render_client...
    cargo build -p render_client
    if errorlevel 1 (
        echo Build failed!
        pause
        exit /b 1
    )
)
"target\debug\render_client.exe" --project .
if errorlevel 1 (
    echo.
    echo render_client exited with error %errorlevel%.
    pause
)
