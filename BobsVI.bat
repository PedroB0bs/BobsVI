@echo off
rem BobsVI: the launcher under this PC's own name. Same runtime, settings, shader caches and saves as Launcher.bat.
rem Open it with a plain double-click, not as administrator: NVIDIA's driver keeps an elevated program's shader cache
rem in another folder, and the game then compiles its shaders again while it runs.
setlocal
set "LEONIDA_BRAND=bobsvi"
call "%~dp0Launcher.bat" %*
exit /b %ERRORLEVEL%
