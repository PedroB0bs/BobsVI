@echo off
rem BobsVI: the launcher window, or one of its commands.
rem   BobsVI.bat                          the window: play, settings, mods, tools
rem   BobsVI.bat play --dry-run ...       the start's settings, without starting (BobsVI.bat play --help for all)
rem   BobsVI.bat build --profile play     the faster runtime build
rem   BobsVI.bat setup, get-dlss, get-d3d12 or glyphs
rem The launcher is a Rust program (d3d12\apps\bobsvi), built here the first time and again after an update; when
rem nothing changed that takes a second or two. Without Rust it offers to install Rust and Visual Studio's C++ build
rem tools with winget, asking first. Open it with a plain double-click, not as administrator: NVIDIA's driver keeps an
rem elevated program's shader cache in another folder, and the game then compiles its shaders again while it runs.
setlocal
cd /d "%~dp0"
title BobsVI
set "BOBSVI=%~dp0d3d12\target\release\bobsvi.exe"
rem A release download comes built (PREBUILT.txt, from .github\workflows\release.yml): it opens as it is, Rust or not.
if exist "%~dp0PREBUILT.txt" if exist "%BOBSVI%" goto :run

call :find_cargo
if not errorlevel 1 goto :have_cargo
if exist "%BOBSVI%" goto :run
call :offer_tools
call :find_cargo
if errorlevel 1 goto :no_rust
:have_cargo
if exist "%BOBSVI%" goto :build
call :vc_tools
if errorlevel 1 call :offer_tools
:build
pushd "%~dp0d3d12"
cargo build --release --locked -p bobsvi
set "RC=%ERRORLEVEL%"
popd
if "%RC%"=="0" goto :run
if not exist "%BOBSVI%" goto :build_failed
echo.
echo The launcher did not build (the message above says why); the one built before is started.
pause

:run
if "%~1"=="" (
  start "" "%BOBSVI%"
  exit /b 0
)
"%BOBSVI%" %*
exit /b %ERRORLEVEL%

rem ---- Helpers (only reached by "call") ----

rem cargo on PATH, or where rustup puts it (a PATH a fresh install has not reached yet).
:find_cargo
where cargo >nul 2>nul && exit /b 0
if not exist "%USERPROFILE%\.cargo\bin\cargo.exe" exit /b 1
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
exit /b 0

rem Visual Studio's x64 C++ tools (the linker Rust uses), as vswhere finds them.
:vc_tools
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if not exist "%VSWHERE%" exit /b 1
"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath | findstr /r "." >nul
exit /b %ERRORLEVEL%

rem Ask first, then install what is missing with winget, from Microsoft's and the Rust project's own packages.
:offer_tools
where winget >nul 2>nul || exit /b 1
echo.
echo BobsVI is built on this PC from its Rust source. Missing:
call :vc_tools || echo   - Visual Studio 2022 Build Tools, with the C++ tools
call :find_cargo || echo   - Rust (rustup)
choice /c YN /m "Install what is missing with winget now"
if errorlevel 2 exit /b 1
call :vc_tools || winget install --id Microsoft.VisualStudio.2022.BuildTools --exact --source winget --accept-package-agreements --accept-source-agreements --override "--wait --passive --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
call :find_cargo || winget install --id Rustlang.Rustup --exact --source winget --accept-package-agreements --accept-source-agreements
exit /b 0

:no_rust
echo.
echo Rust is needed to build BobsVI: https://rustup.rs
echo with Visual Studio 2022 Build Tools and "Desktop development with C++":
echo https://visualstudio.microsoft.com/visual-cpp-build-tools/
echo Then open BobsVI.bat again.
pause
exit /b 1

:build_failed
echo.
echo The launcher did not build (the message above says why). If it says link.exe was not found, install
echo Visual Studio 2022 Build Tools with "Desktop development with C++":
echo https://visualstudio.microsoft.com/visual-cpp-build-tools/
pause
exit /b 1
