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
    echo [РћРЁРР‘РљРђ] РќРµ РЅР°Р№РґРµРЅ cargo РІ PATH. РЈСЃС‚Р°РЅРѕРІРёС‚Рµ Rust toolchain ^(rustup^) Рё РїРѕРІС‚РѕСЂРёС‚Рµ РїРѕРїС‹С‚РєСѓ.
    if "%NO_PAUSE%"=="0" pause
    exit /b 1
)

echo === РЎР±РѕСЂРєР° СЂРµР»РёР·РЅРѕР№ РІРµСЂСЃРёРё KulzzEngine ===
if "%BUILD_PLAYER_ONLY%"=="1" (
    echo Р РµР¶РёРј СЃР±РѕСЂРєРё: С‚РѕР»СЊРєРѕ Р РµР¶РёРј РёРіСЂРѕРєР° ^(--no-default-features^)
    cargo build --release -p render_client --no-default-features
) else (
    echo Р РµР¶РёРј СЃР±РѕСЂРєРё: РїРѕР»РЅС‹Р№ Р±РёР»Рґ ^(Р РµР¶РёРј РёРіСЂРѕРєР° + Р РµРґР°РєС‚РѕСЂ F10^)
    cargo build --release -p render_client
)
if errorlevel 1 (
    echo [РћРЁРР‘РљРђ] РЎР±РѕСЂРєР° cargo build --release Р·Р°РІРµСЂС€РёР»Р°СЃСЊ СЃ РѕС€РёР±РєРѕР№.
    if "%NO_PAUSE%"=="0" pause
    exit /b 1
)

set "DIST_ROOT=dist\KulzzEngine"
set "ZIP_PATH=dist\KulzzEngine-win64.zip"

if exist "%DIST_ROOT%" rmdir /s /q "%DIST_ROOT%"
mkdir "%DIST_ROOT%"
if errorlevel 1 (
    echo [РћРЁРР‘РљРђ] РќРµ СѓРґР°Р»РѕСЃСЊ СЃРѕР·РґР°С‚СЊ РєР°С‚Р°Р»РѕРі %DIST_ROOT%.
    if "%NO_PAUSE%"=="0" pause
    exit /b 1
)

copy /Y "target\release\render_client.exe" "%DIST_ROOT%\KulzzEngine.exe" >nul
if errorlevel 1 (
    echo [РћРЁРР‘РљРђ] РќРµ СѓРґР°Р»РѕСЃСЊ СЃРєРѕРїРёСЂРѕРІР°С‚СЊ target\release\render_client.exe.
    if "%NO_PAUSE%"=="0" pause
    exit /b 1
)
if exist "project.toml" copy /Y "project.toml" "%DIST_ROOT%\project.toml" >nul

echo РљРѕРїРёСЂРѕРІР°РЅРёРµ game\ ...
robocopy "game" "%DIST_ROOT%\game" /E /XD raw /NFL /NDL /NJH /NJS /NC /NS /NP >nul
if errorlevel 8 (
    echo [РћРЁРР‘РљРђ] РћС€РёР±РєР° robocopy РїСЂРё РєРѕРїРёСЂРѕРІР°РЅРёРё game\.
    if "%NO_PAUSE%"=="0" pause
    exit /b 1
)

if exist "mods" (
    echo РљРѕРїРёСЂРѕРІР°РЅРёРµ mods\ ...
    robocopy "mods" "%DIST_ROOT%\mods" /E /NFL /NDL /NJH /NJS /NC /NS /NP >nul
    if errorlevel 8 (
        echo [РћРЁРР‘РљРђ] РћС€РёР±РєР° robocopy РїСЂРё РєРѕРїРёСЂРѕРІР°РЅРёРё mods\.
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
    echo KulzzEngine ^(4X Sandbox^) вЂ” РџРѕСЂС‚Р°С‚РёРІРЅР°СЏ СЃР±РѕСЂРєР°
    echo ============================================
    echo Р—Р°РїСѓСЃРє:
    echo   Play.bat   вЂ” Р·Р°РїСѓСЃРє СЃСЂР°Р·Сѓ РІ Р РµР¶РёРјРµ РёРіСЂРѕРєР°
    echo   Editor.bat вЂ” Р·Р°РїСѓСЃРє РІ Р РµР¶РёРјРµ СЂРµРґР°РєС‚РѕСЂР°
    echo.
    echo РЈРїСЂР°РІР»РµРЅРёРµ:
    echo   WASD / РЎС‚СЂРµР»РєРё / РЎРљРњ / РџРљРњ вЂ” РїРµСЂРµРјРµС‰РµРЅРёРµ РєР°РјРµСЂС‹
    echo   РљРѕР»РµСЃРѕ РјС‹С€Рё                вЂ” РјР°СЃС€С‚Р°Р± РєР°СЂС‚С‹
    echo   Р›РљРњ                        вЂ” РІС‹Р±РѕСЂ РїСЂРѕРІРёРЅС†РёРё
    echo   Space                      вЂ” РїР°СѓР·Р° / РїСѓСЃРє
    echo   1..5                       вЂ” СЃРєРѕСЂРѕСЃС‚СЊ СЃРёРјСѓР»СЏС†РёРё
    echo   F10                        вЂ” РїРµСЂРµРєР»СЋС‡РµРЅРёРµ Р РµРґР°РєС‚РѕСЂ / РРіСЂРѕРє
    echo   Ctrl+= / Ctrl+- / Ctrl+0   вЂ” РјР°СЃС€С‚Р°Р± РёРЅС‚РµСЂС„РµР№СЃР° HUD
    echo.
    echo РџСЂРёРјРµС‡Р°РЅРёРµ: РЅР° С‡РёСЃС‚РѕР№ Windows РїСЂРё РѕС‚СЃСѓС‚СЃС‚РІРёРё vcruntime140.dll
    echo СѓСЃС‚Р°РЅРѕРІРёС‚Рµ Microsoft Visual C++ Redistributable ^(x64^).
)

echo РЈРїР°РєРѕРІРєР° %ZIP_PATH% ...
if exist "%ZIP_PATH%" del /f /q "%ZIP_PATH%"
powershell -NoLogo -NoProfile -Command "Compress-Archive -Path '%DIST_ROOT%\*' -DestinationPath '%ZIP_PATH%' -Force"
if errorlevel 1 (
    echo [РћРЁРР‘РљРђ] РќРµ СѓРґР°Р»РѕСЃСЊ СЃРѕР·РґР°С‚СЊ Р°СЂС…РёРІ %ZIP_PATH%.
    if "%NO_PAUSE%"=="0" pause
    exit /b 1
)

echo.
echo === Р“РѕС‚РѕРІРѕ ===
for %%F in ("%DIST_ROOT%\KulzzEngine.exe") do echo EXE: %%~fF ^(%%~zF Р±Р°Р№С‚^)
for %%F in ("%ZIP_PATH%") do echo ZIP: %%~fF ^(%%~zF Р±Р°Р№С‚^)

if "%NO_PAUSE%"=="0" pause
exit /b 0
