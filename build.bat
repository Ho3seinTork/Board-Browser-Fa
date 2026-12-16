@echo off
rem Builds BoardBrowser.exe (one file, no console window) in this folder.
rem Works with the MSVC Rust toolchain and with the GNU one (no Visual Studio):
rem   rustup toolchain install stable-x86_64-pc-windows-gnu
rem   rustup default stable-x86_64-pc-windows-gnu
setlocal
cd /d "%~dp0"

where cargo >nul 2>nul
if errorlevel 1 (
  echo [error] Rust is not installed. Get it from https://rustup.rs
  exit /b 1
)

for /f "tokens=2" %%h in ('rustc -vV ^| findstr /b "host:"') do set HOST=%%h
echo Rust host: %HOST%

rem The GNU toolchain brings its own linker tools (gcc driver, ld, dlltool).
echo %HOST% | findstr /c:"windows-gnu" >nul
if not errorlevel 1 (
  for /f "delims=" %%s in ('rustc --print sysroot') do set "PATH=%%s\lib\rustlib\%HOST%\bin\self-contained;%PATH%"
)

echo Running the core tests...
cargo test -p bb-core --quiet
if errorlevel 1 (
  echo [error] Tests failed.
  exit /b 1
)

echo Building the release exe...
cargo build --release
if errorlevel 1 (
  echo [error] Build failed. With the MSVC toolchain, Visual Studio Build Tools must be installed;
  echo         without Visual Studio, use the GNU toolchain ^(see the top of this file^).
  exit /b 1
)

if exist "target\release\BoardBrowser.exe" (
  copy /y "target\release\BoardBrowser.exe" "BoardBrowser.exe" >nul
) else (
  echo [error] target\release\BoardBrowser.exe was not produced.
  exit /b 1
)
if errorlevel 1 (
  echo [error] Could not copy BoardBrowser.exe here. Is it still running?
  exit /b 1
)
for %%f in (BoardBrowser.exe) do echo Done: %%~ff  (%%~zf bytes)
exit /b 0
