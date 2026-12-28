@echo off
setlocal
cd /d "%~dp0" || exit /b 1
set "CARGO_TARGET_DIR=%CD%\target"
set "THERMO_APP=%CARGO_TARGET_DIR%\x86_64-pc-windows-msvc\release\Thermo.exe"
set "THERMO_DEMO="
if /I "%~1"=="--demo" set "THERMO_DEMO=1"
cargo build --frozen --release --bin Thermo --target x86_64-pc-windows-msvc || exit /b 1
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -Command "$ErrorActionPreference='Stop'; $p=@{FilePath=$env:THERMO_APP; Verb='RunAs'}; if ($env:THERMO_DEMO) { $p.ArgumentList='--demo' }; Start-Process @p"
exit /b %errorlevel%
