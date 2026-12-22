//! Texter i tray-ikonen, menyn och notiserna.

use super::{Device, Reading, Status};

pub const NOTIFY_TITLE: &str = "Lågt batteri";
pub const NO_DEVICES: &str = "Inga enheter hittades";
pub const MENU_REFRESH: &str = "Uppdatera nu";
pub const MENU_QUIT: &str = "Avsluta";
pub const MENU_THRESHOLD: &str = "Varna vid";
pub const MENU_SETTINGS: &str = "Öppna Bluetooth-inställningar";

pub const MENU_UPDATE_CHECK: &str = "Sök efter uppdateringar";
pub const UPDATE_TITLE: &str = "Ny version";

pub fn menu_new_version(version: &str) -> String {
    format!("Ny version {version} – hämta")
}

pub fn update_notification(version: &str) -> String {
    format!("Bluetooth Battery Monitor {version} finns. Klicka här för att hämta den.")
}

/// Förklaringen som visas när allt inte fungerar.
pub fn status(status: Status) -> Option<&'static str> {
    match status {
        Status::Ready => None,
        Status::Off => Some("Bluetooth är avstängt"),
        Status::NoAdapter => Some("Ingen Bluetooth-adapter hittades"),
        Status::ReadFailed => Some("Enheterna kunde inte läsas"),
    }
}

pub fn threshold(percent: u8) -> String {
    match percent {
        0 => "Av".into(),
        _ => format!("{percent} %"),
    }
}

/// Utrymmet är 127 tecken, så laddning visas med en symbol och en förklaring står först.
pub fn tooltip(reading: &Reading) -> String {
    let line = |d: &Device| {
        let charging = if d.charging { " ⚡" } else { "" };
        d.battery.map(|b| format!("{}: {b} %{charging}", d.name))
    };
    let mut lines: Vec<String> = status(reading.status).map(str::to_owned).into_iter().collect();
    lines.extend(reading.devices.iter().filter_map(line));
    if lines.is_empty() {
        "Inga batterinivåer tillgängliga".to_owned()
    } else {
        lines.join("\n")
    }
}

/// Raderna överst i menyn.
pub fn menu_lines(reading: &Reading) -> Vec<String> {
    let mut lines: Vec<String> = status(reading.status).map(str::to_owned).into_iter().collect();
    lines.extend(reading.devices.iter().map(|d| match d.battery {
        Some(b) if d.charging => format!("{}: {b} %, laddar", d.name),
        Some(b) => format!("{}: {b} %", d.name),
        None => format!("{}: okänt", d.name),
    }));
    if lines.is_empty() {
        lines.push(NO_DEVICES.to_owned());
    }
    lines
}

pub fn notification(name: &str, battery: u8) -> String {
    format!("{name} har {battery} % kvar")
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
