@echo off
rem Called by build.bat and run.bat (no setlocal here, so PATH changes stay).
rem Rust's MSVC toolchain needs Visual Studio Build Tools. Rust's GNU toolchain
rem needs MinGW-w64 (gcc, as, dlltool): this puts it on PATH if it is installed.
for /f "tokens=2" %%h in ('rustc -vV ^| findstr /b "host:"') do set "BB_HOST=%%h"
echo Rust host: %BB_HOST%
echo %BB_HOST% | findstr /c:"windows-gnu" >nul
if errorlevel 1 exit /b 0

where as >nul 2>nul
if not errorlevel 1 (
  where dlltool >nul 2>nul
  if not errorlevel 1 exit /b 0
)
for /d %%d in ("%LOCALAPPDATA%\Microsoft\WinGet\Packages\BrechtSanders.WinLibs*") do (
  if exist "%%~d\mingw64\bin\as.exe" (
    set "PATH=%%~d\mingw64\bin;%PATH%"
    echo Using MinGW-w64 from %%~d\mingw64\bin
    exit /b 0
  )
)
for %%d in ("C:\mingw64\bin" "C:\msys64\mingw64\bin" "C:\winlibs\mingw64\bin" "%ProgramFiles%\mingw64\bin") do (
  if exist "%%~d\as.exe" (
    set "PATH=%%~d;%PATH%"
    echo Using MinGW-w64 from %%~d
    exit /b 0
  )
)
echo [error] Rust's GNU toolchain needs MinGW-w64 ^(gcc, as, dlltool^). Install it with
echo           winget install -e --id BrechtSanders.WinLibs.POSIX.MSVCRT
echo         then open a new terminal and run this again.
exit /b 1
