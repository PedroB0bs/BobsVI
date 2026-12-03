@echo off
title Leonida - Setup
rem Double-click to check this PC for what the game needs and install what is missing, asking before each step:
rem Visual Studio C++ build tools, Rust, NVIDIA's DLSS files, Windows 10's newer Direct3D 12 and the runtime build.
rem   Setup.bat -CheckOnly        only check and report
rem   Setup.bat -Game "D:\copy"   also check your copy's folder
rem It never touches the game package. scripts\setup-pc.ps1 has every option.
cd /d "%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\setup-pc.ps1" %*
set "RC=%ERRORLEVEL%"
echo.
pause
exit /b %RC%
