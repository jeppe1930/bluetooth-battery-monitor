@echo off
rem Startar installationswizarden. Extra argument skickas vidare (t.ex. --silent).
for %%d in (. dist) do if exist "%~dp0%%d\installer.exe" (start "" "%~dp0%%d\installer.exe" %* & exit /b 0)
echo installer.exe hittades inte. Packa upp hela zip-filen, eller bygg med scripts/build.sh i WSL.
echo installer.exe was not found. Extract the whole zip file, or build with scripts/build.sh in WSL.
pause
exit /b 1
