@echo off
title BobsVI - Setup
rem Double-click to check this PC for what the game needs and install what is missing, asking before each step:
rem Visual Studio C++ build tools, Rust, NVIDIA's DLSS files, Windows 10's newer Direct3D 12 and the runtime build.
rem   Setup.bat --check-only        only check and report
rem   Setup.bat --game "D:\copy"    also check your copy's folder
rem It never touches the game package. It is BobsVI.bat setup (d3d12\crates\bobsvi-setup); "--help" lists every option.
setlocal
call "%~dp0BobsVI.bat" setup %*
set "RC=%ERRORLEVEL%"
echo.
pause
exit /b %RC%
