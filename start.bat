@echo off
rem Startar appen utan konsolfönster. Lägg en genväg till denna fil i shell:startup för autostart.
cd /d "%~dp0"
if not exist .venv (
  python -m venv .venv
  .venv\Scripts\python -m pip install -r requirements.txt
)
set PYTHONPATH=%~dp0src
start "" .venv\Scripts\pythonw.exe -m btbattery
