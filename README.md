# Bluetooth Battery Monitor

Liten Windows-app som visar batterinivå för parade Bluetooth-enheter i aktivitetsfältet.

- Ikonen visar lägsta nivå bland alla enheter (grön/gul/röd). Fodralet till AirPods räknas inte med.
- Hovra för alla nivåer. Högerklicka för enhetslistan, "Uppdatera nu" och "Avsluta".
- Uppdaterar var 60:e sekund. Notis när en enhet går under 20 %.
- Enheter som inte rapporterar nivå visas som "okänt".

## Installera

Kräver Windows 10 eller 11 (64-bitars). Inget annat behöver installeras.

- **Färdig version:** ladda ner zip-filen från Releases, packa upp den och dubbelklicka `install.bat`.
  Programmen är inte signerade, så Windows kan visa en SmartScreen-varning.
- **Från källkod (WSL):** `scripts/build.sh` och sedan `./install.sh`.

Wizarden har fyra steg (Välkommen, Alternativ, Installerar, Klart). Under Alternativ väljer du installationsmapp
(med live-kontroll av sökvägen, ledigt utrymme och rättigheter), autostart, Startmeny-genvägar och om appen ska
startas direkt. Standardmapp: `%LOCALAPPDATA%\Programs\BluetoothBatteryMonitor`. Ingen administratör behövs.

Avinstallationen använder alltid den mapp som registrerades vid installationen, så den fungerar även med
egen sökväg. Väljer du en ny mapp när appen redan är installerad flyttas den: den gamla mappen tas bort.

Tyst installation: `install.bat --silent` eller `./install.sh --silent`
(flaggor: `--dir`, `--no-autostart`, `--no-shortcuts`, `--no-start`).

Att köra installern igen på en befintlig installation uppdaterar den.

## Avinstallera

Något av följande tar bort allt (program, autostart, genvägar, registerpost och loggar):

- Windows: Inställningar > Appar > Bluetooth Battery Monitor > Avinstallera
- Startmenyn: "Avinstallera Bluetooth Battery Monitor"
- `uninstall.bat` (Windows) eller `./install.sh --uninstall` (WSL). Lägg till `--silent` för utan wizard.

## Hur det fungerar

- **Vanliga enheter:** Windows PnP-egenskap `{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2`, som Windows fyller för
  klassisk Bluetooth (HFP) och BLE (GATT Battery Service). Den läses direkt via CfgMgr32 (ett par
  millisekunder). Om det skulle misslyckas används PowerShell som reserv.
- **AirPods:** Windows exponerar inget batteri för dem. Appen lyssnar i stället efter Apples BLE-annonser
  och läser vänster, höger och fodral ur paketet. Kräver att AirPods är parade och att de
  sänder, alltså i öronen eller med fodralet öppet. Skanningen (4 s) görs högst var 150:e sekund, och
  "Uppdatera nu" tvingar fram en ny. Om inget paket hörs visas senaste kända värde i upp till 15 minuter.
  Bara annonser med stark signal (> -75 dBm) används, så andras AirPods ignoreras. Protokollet är
  odokumenterat; paket med oväntad struktur ignoreras hellre än att ge fel nivåer.
- **En instans:** en andra start avslutas direkt (named mutex), så du får aldrig två ikoner.
- **Installationen är atomisk:** vid fel ångras allt som ändrats (mapp, autostart, registerpost, genvägar).
  Vid en uppdatering kopieras de nya filerna först och byts sedan in tillsammans, och en gammal mapp tas bort
  först när den nya installationen är klar.

## Loggar

JSON-rader i `<installmapp>\logs\app.log`. Sätt miljövariabeln `BTBATTERY_LOG_LEVEL=DEBUG` för mer detalj.

## Utveckla

Rust, byggt från WSL eller Linux för Windows:

    sudo apt install mingw-w64 zip
    rustup target add x86_64-pc-windows-gnu
    scripts/build.sh                                  # kontroller, bygge och zip i dist/
    cargo test --target x86_64-pc-windows-gnu         # testerna på riktig Windows (från WSL)

- `src/logic`: ren logik, testas överallt mot facit i `tests/fixtures`.
- `src/win`: enheter, BLE, tray-ikon, logg och processer.
- `src/installer` och `src/wizard`: installationen och dess fönster.
- `examples/tray_demo.rs` och `examples/wizard_demo.rs` visar gränssnittet med påhittade data.

En tagg `vX.Y.Z` som stämmer med versionen i `Cargo.toml` skapar en release på GitHub.
