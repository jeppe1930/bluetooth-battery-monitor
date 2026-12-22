# Bluetooth Battery Monitor

Liten Windows-app som visar batterinivå för parade Bluetooth-enheter i aktivitetsfältet.

- Ikonen visar lägsta nivå bland alla enheter (grön/gul/röd). Fodralet till AirPods räknas inte med.
- Hovra för alla nivåer. Högerklicka för enhetslistan, "Uppdatera nu" och "Avsluta".
- Uppdaterar var 60:e sekund. Notis när en enhet går under 20 %.
- Enheter som inte rapporterar nivå visas som "okänt".

## Installera

Appen installeras alltid på **Windows**, oavsett var du startar installern. Kräver Windows-Python 3.10+
med tkinter (ingår i standardinstallationen).

- **Från Windows:** dubbelklicka `install.bat`.
- **Från WSL:** `./install.sh`

Wizarden har fyra steg (Välkommen, Alternativ, Installerar, Klart). Under Alternativ väljer du installationsmapp
(med live-kontroll av sökvägen, ledigt utrymme och rättigheter), autostart, Startmeny-genvägar och om appen ska
startas direkt. Standardmapp: `%LOCALAPPDATA%\Programs\BluetoothBatteryMonitor`. Ingen administratör behövs.

Avinstallationen använder alltid den mapp som registrerades vid installationen, så den fungerar även med
egen sökväg. Väljer du en ny mapp när appen redan är installerad flyttas den: den gamla mappen tas bort.

Tyst installation: `install.bat --silent` eller `./install.sh --silent`
(flaggor: `--dir`, `--no-autostart`, `--no-shortcuts`, `--no-start`).

Att köra installern igen på en befintlig installation uppdaterar den.

## Avinstallera

Något av följande tar bort allt (program, venv, autostart, genvägar, registerpost och loggar):

- Windows: Inställningar > Appar > Bluetooth Battery Monitor > Avinstallera
- Startmenyn: "Avinstallera Bluetooth Battery Monitor"
- `uninstall.bat` (Windows) eller `./install.sh --uninstall` (WSL). Lägg till `--silent` för utan wizard.

## Hur det fungerar

- **Vanliga enheter:** PowerShell läser PnP-egenskapen `{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2`, som
  Windows fyller för klassisk Bluetooth (HFP) och BLE (GATT Battery Service).
- **AirPods:** Windows exponerar inget batteri för dem. Appen lyssnar i stället efter Apples BLE-annonser
  (`bleak`) och läser vänster, höger och fodral ur paketet. Kräver att AirPods är parade och att de
  sänder, alltså i öronen eller med fodralet öppet. Om inget paket hörs visas senaste kända värde i upp till
  15 minuter. Bara annonser med stark signal (> -75 dBm) används, så andras AirPods ignoreras.

## Loggar

JSON-rader i `<installmapp>\logs\app.log`. Sätt miljövariabeln `BTBATTERY_LOG_LEVEL=DEBUG` för mer detalj.
(Loggarna ligger i installmappen eftersom Microsoft Store-Python annars döljer nya mappar under AppData.)
