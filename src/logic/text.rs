//! Texter i tray-ikonen, menyn och notiserna.

use super::lang::{pick, tr};
use super::{Device, Reading, Status};

pub fn low_battery_title() -> &'static str {
    pick("Lågt batteri", "Low battery")
}

pub fn low_battery(name: &str, battery: u8) -> String {
    tr!("{name} har {battery} % kvar", "{name} has {battery}% left")
}

pub fn update_title() -> &'static str {
    pick("Ny version", "New version")
}

pub fn update_available(version: &str) -> String {
    tr!(
        "Bluetooth Battery Monitor {version} finns. Klicka här för att hämta den.",
        "Bluetooth Battery Monitor {version} is available. Click here to download it."
    )
}

pub fn no_devices() -> &'static str {
    pick("Inga enheter hittades", "No devices found")
}

pub fn menu_refresh() -> &'static str {
    pick("Uppdatera nu", "Refresh now")
}

pub fn menu_quit() -> &'static str {
    pick("Avsluta", "Quit")
}

pub fn menu_threshold() -> &'static str {
    pick("Varna vid", "Notify at")
}

pub fn menu_bluetooth_settings() -> &'static str {
    pick("Öppna Bluetooth-inställningar", "Open Bluetooth settings")
}

pub fn menu_autostart() -> &'static str {
    pick("Starta med Windows", "Start with Windows")
}

pub fn menu_show_on() -> &'static str {
    pick("Visa på", "Show on")
}

pub fn menu_all_screens() -> &'static str {
    pick("Alla skärmar", "All displays")
}

pub fn menu_update_check() -> &'static str {
    pick("Sök efter uppdateringar", "Check for updates")
}

pub fn menu_new_version(version: &str) -> String {
    tr!("Ny version {version} – hämta", "New version {version} – download")
}

/// Språket man byter till, på det språket.
pub fn menu_language() -> &'static str {
    pick("English", "Svenska")
}

/// Förklaringen som visas när allt inte fungerar.
pub fn status(status: Status) -> Option<&'static str> {
    match status {
        Status::Ready => None,
        Status::Off => Some(pick("Bluetooth är avstängt", "Bluetooth is off")),
        Status::NoAdapter => Some(pick("Ingen Bluetooth-adapter hittades", "No Bluetooth adapter found")),
        Status::ReadFailed => Some(pick("Enheterna kunde inte läsas", "Could not read the devices")),
    }
}

pub fn percent(value: u8) -> String {
    tr!("{value} %", "{value}%")
}

pub fn threshold(value: u8) -> String {
    match value {
        0 => pick("Av", "Off").into(),
        _ => percent(value),
    }
}

/// Utrymmet är 127 tecken, så laddning visas med en symbol och en förklaring står först.
pub fn tooltip(reading: &Reading) -> String {
    let line = |d: &Device| {
        let charging = if d.charging { " ⚡" } else { "" };
        d.battery.map(|b| format!("{}: {}{charging}", d.name, percent(b)))
    };
    let mut lines: Vec<String> = status(reading.status).map(str::to_owned).into_iter().collect();
    lines.extend(reading.devices.iter().filter_map(line));
    if lines.is_empty() {
        pick("Inga batterinivåer tillgängliga", "No battery levels available").to_owned()
    } else {
        lines.join("\n")
    }
}

/// Raderna överst i menyn.
pub fn menu_lines(reading: &Reading) -> Vec<String> {
    let mut lines: Vec<String> = status(reading.status).map(str::to_owned).into_iter().collect();
    lines.extend(reading.devices.iter().map(|d| {
        let level = match d.battery {
            Some(b) if d.charging => format!("{}, {}", percent(b), pick("laddar", "charging")),
            Some(b) => percent(b),
            None => pick("okänt", "unknown").into(),
        };
        format!("{}: {level}", d.name)
    }));
    if lines.is_empty() {
        lines.push(no_devices().to_owned());
    }
    lines
}

/// Nollavslutad UTF-16 som ryms i ett fast Win32-fält med `N` enheter. Delar aldrig ett surrogatpar.
pub fn fixed_utf16<const N: usize>(text: &str) -> [u16; N] {
    let mut out = [0; N];
    let mut used = 0;
    for c in text.chars() {
        let len = c.len_utf16();
        if used + len >= N {
            break;
        }
        c.encode_utf16(&mut out[used..used + len]);
        used += len;
    }
    out
}
