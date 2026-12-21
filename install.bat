@echo off
rem Startar installationswizarden. Extra argument skickas vidare (t.ex. --silent).
cd /d "%~dp0"
where pyw >nul 2>nul && (start "" pyw -3 installer.py %* & exit /b 0)
where pythonw >nul 2>nul && (start "" pythonw installer.py %* & exit /b 0)
echo Python hittades inte. Installera det med:
echo   winget install Python.Python.3.12
pause
