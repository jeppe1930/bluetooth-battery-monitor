# Bluetooth Battery Monitor

Liten Windows-app som visar batterinivå för parade Bluetooth-enheter i aktivitetsfältet.

- Ikonen visar lägsta nivå bland alla enheter (grön/gul/röd). Fodralet till AirPods räknas inte med.
- Hovra för alla nivåer. Klicka (vänster eller höger) för enhetslistan och menyn.
- Uppdaterar var 60:e sekund och direkt när Bluetooth slås av eller på.
- Notis när en enhet når 20 %. Gränsen ändras i menyn under "Varna vid": Av, 10, 15, 20 eller 30 %. Ikonen blir
  röd vid samma gräns (vid 20 % när notiserna är av).
- AirPods som laddar visas med ⚡ i hover-texten och "laddar" i menyn, och ger ingen notis under tiden.
- Är Bluetooth avstängt, saknas adapter eller går enheterna inte att läsa står det i menyn och hover-texten.
- Enheter som inte rapporterar nivå visas som "okänt".

## Installera

Kräver Windows 10 eller 11 (64-bitars). Inget annat behöver installeras.

- **Färdig version:** ladda ner zip-filen från Releases, packa upp den och dubbelklicka `install.bat`.
  Programmen är inte signerade, så Windows kan visa en SmartScreen-varning.
- **Från källkod (WSL):** `scripts/build.sh` och sedan `./install.sh`.

Wizarden har fyra steg (Välkommen, Alternativ, Installerar, Klart). Under Alternativ väljer du installationsmapp
(med live-kontroll av sökvägen, ledigt utrymme och rättigheter), autostart, Startmeny-genvägar och om appen ska
startas direkt. Wizarden går att använda med bara tangentbord och med skärmläsare, och följer Windows ljusa eller
mörka läge. Standardmapp: `%LOCALAPPDATA%\Programs\BluetoothBatteryMonitor`. Ingen administratör behövs.

Avinstallationen använder alltid den mapp som registrerades vid installationen, så den fungerar även med
egen sökväg. Väljer du en ny mapp när appen redan är installerad flyttas den: den gamla mappen tas bort.

Tyst installation: `install.bat --silent` eller `./install.sh --silent`
(flaggor: `--dir`, `--no-autostart`, `--no-shortcuts`, `--no-start`).

Att köra installern igen på en befintlig installation uppdaterar den.

## Avinstallera

Något av följande tar bort allt (program, autostart, genvägar, inställningar, registerpost och loggar):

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
  Protokollet är odokumenterat; paket med oväntad struktur ignoreras hellre än att ge fel nivåer.
- **Andras AirPods:** bara AirPods som är parade med datorn visas, och bara annonser från samma modell med stark
  signal (minst -75 dBm) används. Adressen i annonserna är slumpad, så någon annans AirPods av exakt samma modell
  kan inte skiljas från dina om de är närmare än dina egna.
- **Uppdateringar:** en gång per dygn frågar appen GitHub om det finns en nyare version. Då visas en notis (en gång per
  version) och en rad i menyn, som öppnar nedladdningssidan. Ingenting hämtas eller installeras automatiskt, och
  inget om dig eller dina enheter skickas. Stäng av med "Sök efter uppdateringar" i menyn.
- **En instans:** en andra start avslutas direkt (named mutex), så du får aldrig två ikoner.
- **Installationen är atomisk:** vid fel ångras allt som ändrats (mapp, autostart, registerpost, genvägar).
  Vid en uppdatering kopieras de nya filerna först och byts sedan in tillsammans, och en gammal mapp tas bort
  först när den nya installationen är klar.

## Loggar

JSON-rader i `<installmapp>\logs\app.log`. Sätt miljövariabeln `BTBATTERY_LOG_LEVEL=DEBUG` för mer detalj.

## Utveckla

Rust, byggt från WSL eller Linux för Windows:

    sudo apt install mingw-w64 zip
    scripts/build.sh                                  # kontroller, bygge och zip i dist/
    cargo test --target x86_64-pc-windows-gnu         # testerna på riktig Windows (från WSL)

Testerna på Windows öppnar wizarden och en tray-ikon en kort stund. De installerar inget. GitHub kör alla
tester, även på Windows, vid push till `main`, för taggar och för pull requests. Dependabot föreslår uppdateringar av beroenden varje vecka.

- `src/logic`: ren logik, testas överallt mot facit i `tests/fixtures`.
- `src/win`: enheter, BLE, tray-ikon, logg och processer.
- `assets/level_text.png`: ikonens siffror, som `build.rs` packar in i programmet.
- `src/installer` och `src/wizard`: installationen och dess fönster.
- `examples/tray_demo.rs` och `examples/wizard_demo.rs` visar gränssnittet med påhittade data.

Ny version: höj `version` i `Cargo.toml`, bygg, committa och pusha en tagg `vX.Y.Z` med samma nummer. När testerna gått
igenom skapar GitHub en release, och installerade appar säger till inom ett dygn.
