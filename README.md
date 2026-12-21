# Bluetooth Battery Monitor

Liten Windows-app som visar batterinivå för parade Bluetooth-enheter i aktivitetsfältet.

- Ikonen visar lägsta nivå bland alla enheter (grön/gul/röd).
- Hovra för alla nivåer, högerklicka för enhetslistan, "Uppdatera nu" och "Avsluta".
- Uppdaterar var 60:e sekund. Notis när en enhet går under 20 %.
- Enheter som inte rapporterar nivå till Windows (t.ex. vissa AirPods-lägen) visas som "okänt".

## Hur det fungerar

PowerShell läser PnP-egenskapen `{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2` för enheter under
`BTHENUM`/`BTHLE`. Windows fyller den för klassisk Bluetooth (HFP) och BLE (GATT Battery Service).

## Kör

Kräver Windows och Python 3.10+.

```bat
start.bat
```

Första körningen skapar `.venv` och installerar beroenden. Kör `shell:startup` i Utforskaren och
lägg en genväg till `start.bat` där för autostart.

## Loggar

JSON-rader i `%LOCALAPPDATA%\bluetooth-battery-monitor\app.log`. Sätt `BTBATTERY_LOG_LEVEL=DEBUG` för mer detalj.
