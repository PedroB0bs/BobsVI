@echo off
rem Downloads the NVIDIA files that DLSS and DLSS frame generation need (about 70 MB) from NVIDIA's own
rem GitHub and puts them where the launcher looks for them (nvidia-sdk\ in this folder). Run it once.
rem They are NVIDIA's files under NVIDIA's licences, which are saved beside them; this repository does
rem not contain them. Without them the game still runs: its picture is stretched instead of going
rem through DLSS, and there is no DLSS frame generation.
rem   Get-NVIDIA-DLSS.cmd                   DLSS and frame generation
rem   Get-NVIDIA-DLSS.cmd --no-streamline   DLSS only (about 60 MB)
rem It is BobsVI.bat get-dlss (d3d12\crates\bobsvi-setup).
setlocal
call "%~dp0..\BobsVI.bat" get-dlss %*
set "RC=%ERRORLEVEL%"
echo.
pause
exit /b %RC%
