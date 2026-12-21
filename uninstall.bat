@echo off
rem Startar avinstallationswizarden.
cd /d "%~dp0"
where pyw >nul 2>nul && (start "" pyw -3 installer.py --uninstall %* & exit /b 0)
where pythonw >nul 2>nul && (start "" pythonw installer.py --uninstall %* & exit /b 0)
echo Python hittades inte.
pause
