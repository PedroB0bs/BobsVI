@echo off
rem The same launcher as BobsVI.bat (d3d12\apps\bobsvi), without BobsVI's profile (profiles\bobsvi.txt): a start takes
rem the runtime's own defaults and the F1 menu's saved values. It never touches the game package.
setlocal
set "LEONIDA_BRAND=leonida"
call "%~dp0BobsVI.bat" %*
exit /b %ERRORLEVEL%
