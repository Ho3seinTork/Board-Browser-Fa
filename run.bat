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
call scripts\toolchain.bat
if errorlevel 1 (
  pause
  exit /b 1
)
cargo run
if errorlevel 1 (
  echo.
  echo BoardBrowser stopped with an error.
  pause
  exit /b 1
)
