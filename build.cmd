@echo off
setlocal
cd /d "%~dp0" || exit /b 1
set "OUT=dist\Thermo"
set "CARGO_TARGET_DIR=%CD%\target"
set "BIN=target\x86_64-pc-windows-msvc\release"
for %%F in ("LICENSE" "README.txt" "THIRD_PARTY_NOTICES.md" "licenses\COMPONENTS.txt" "licenses\rust.json" "licenses\dotnet.json" "licenses\Rust-dependencies.txt" "licenses\sources\PawnIO.Modules-0.2.2.zip" "licenses\sources\LibreHardwareMonitorLib-0.9.6.zip") do (
    if not exist "%%~F" (
        echo Missing release file: %%~F
        exit /b 1
    )
)
cargo test --frozen --target x86_64-pc-windows-msvc || exit /b 1
cargo build --frozen --release --target x86_64-pc-windows-msvc || exit /b 1
"%BIN%\sensors\Probe.exe" --check || exit /b 1
if not exist "%OUT%\sensors" mkdir "%OUT%\sensors" || exit /b 1
for %%F in ("LICENSE" "README.txt" "THIRD_PARTY_NOTICES.md" "%BIN%\Thermo.exe") do (
    copy /B /Y "%%~F" "%OUT%\" >nul || exit /b 1
)
for %%F in ("%BIN%\sensors\Probe.exe" "%BIN%\sensors\Probe.exe.config" "bridge\lib\*.dll") do (
    copy /B /Y "%%~F" "%OUT%\sensors\" >nul || exit /b 1
)
xcopy "licenses" "%OUT%\licenses\" /E /I /H /Y /Q >nul || exit /b 1
echo Ready: %OUT%\Thermo.exe
