@echo off
chcp 65001 >nul
setlocal EnableExtensions
cd /d "%~dp0"

set "NO_PAUSE=0"
set "BUILD_PLAYER_ONLY=0"
for %%A in (%*) do (
    if /I "%%~A"=="--no-pause" set "NO_PAUSE=1"
    if /I "%%~A"=="/nopause" set "NO_PAUSE=1"
    if /I "%%~A"=="player" set "BUILD_PLAYER_ONLY=1"
)

where cargo >nul 2>nul
if errorlevel 1 (
    echo [ОШИБКА] Не найден cargo в PATH. Установите Rust toolchain ^(rustup^) и повторите попытку.
    if "%NO_PAUSE%"=="0" pause
    exit /b 1
)

echo === Сборка релизной версии KulzzEngine ===
if "%BUILD_PLAYER_ONLY%"=="1" (
    echo Режим сборки: только Режим игрока ^(--no-default-features^)
    cargo build --release -p render_client --no-default-features
) else (
    echo Режим сборки: полный билд ^(Режим игрока + Редактор F10^)
    cargo build --release -p render_client
)
if errorlevel 1 (
    echo [ОШИБКА] Сборка cargo build --release завершилась с ошибкой.
    if "%NO_PAUSE%"=="0" pause
    exit /b 1
)

set "DIST_ROOT=dist\KulzzEngine"
set "ZIP_PATH=dist\KulzzEngine-win64.zip"

if exist "%DIST_ROOT%" rmdir /s /q "%DIST_ROOT%"
mkdir "%DIST_ROOT%"
if errorlevel 1 (
    echo [ОШИБКА] Не удалось создать каталог %DIST_ROOT%.
    if "%NO_PAUSE%"=="0" pause
    exit /b 1
)

copy /Y "target\release\render_client.exe" "%DIST_ROOT%\KulzzEngine.exe" >nul
if errorlevel 1 (
    echo [ОШИБКА] Не удалось скопировать target\release\render_client.exe.
    if "%NO_PAUSE%"=="0" pause
    exit /b 1
)
if exist "project.toml" copy /Y "project.toml" "%DIST_ROOT%\project.toml" >nul

echo Копирование game\ ...
robocopy "game" "%DIST_ROOT%\game" /E /XD raw /NFL /NDL /NJH /NJS /NC /NS /NP >nul
if errorlevel 8 (
    echo [ОШИБКА] Ошибка robocopy при копировании game\.
    if "%NO_PAUSE%"=="0" pause
    exit /b 1
)

if exist "mods" (
    echo Копирование mods\ ...
    robocopy "mods" "%DIST_ROOT%\mods" /E /NFL /NDL /NJH /NJS /NC /NS /NP >nul
    if errorlevel 8 (
        echo [ОШИБКА] Ошибка robocopy при копировании mods\.
        if "%NO_PAUSE%"=="0" pause
        exit /b 1
    )
)

> "%DIST_ROOT%\Play.bat" (
    echo @echo off
    echo start "" "%%~dp0KulzzEngine.exe" --player
)
> "%DIST_ROOT%\Editor.bat" (
    echo @echo off
    echo start "" "%%~dp0KulzzEngine.exe"
)
> "%DIST_ROOT%\README.txt" (
    echo KulzzEngine ^(4X Sandbox^) — Портативная сборка
    echo ============================================
    echo Запуск:
    echo   Play.bat   — запуск сразу в Режиме игрока
    echo   Editor.bat — запуск в Режиме редактора
    echo.
    echo Управление:
    echo   WASD / Стрелки / СКМ / ПКМ — перемещение камеры
    echo   Колесо мыши                — масштаб карты
    echo   ЛКМ                        — выбор провинции
    echo   Space                      — пауза / пуск
    echo   1..5                       — скорость симуляции
    echo   F10                        — переключение Редактор / Игрок
    echo   Ctrl+= / Ctrl+- / Ctrl+0   — масштаб интерфейса HUD
    echo.
    echo Примечание: на чистой Windows при отсутствии vcruntime140.dll
    echo установите Microsoft Visual C++ Redistributable ^(x64^).
)

echo Упаковка %ZIP_PATH% ...
if exist "%ZIP_PATH%" del /f /q "%ZIP_PATH%"
tar.exe -a -cf "%ZIP_PATH%" -C "%DIST_ROOT%" .
if errorlevel 1 (
    echo [ОШИБКА] Не удалось создать архив %ZIP_PATH%.
    if "%NO_PAUSE%"=="0" pause
    exit /b 1
)

echo.
echo === Готово ===
for %%F in ("%DIST_ROOT%\KulzzEngine.exe") do echo EXE: %%~fF ^(%%~zF байт^)
for %%F in ("%ZIP_PATH%") do echo ZIP: %%~fF ^(%%~zF байт^)

if "%NO_PAUSE%"=="0" pause
exit /b 0
