@echo off
rem Runs BoardBrowser from source (debug build). Needs Rust: https://rustup.rs
setlocal
cd /d "%~dp0"
where cargo >nul 2>nul
if errorlevel 1 (
  echo Rust is not installed. Get it from https://rustup.rs and run this again.
  pause
  exit /b 1
)
for /f "tokens=2" %%h in ('rustc -vV ^| findstr /b "host:"') do set HOST=%%h
echo %HOST% | findstr /c:"windows-gnu" >nul
if not errorlevel 1 (
  for /f "delims=" %%s in ('rustc --print sysroot') do set "PATH=%%s\lib\rustlib\%HOST%\bin\self-contained;%PATH%"
)
cargo run
if errorlevel 1 (
  echo.
  echo BoardBrowser stopped with an error.
  pause
  exit /b 1
)
