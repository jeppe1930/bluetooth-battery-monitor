//! Texter i tray-ikonen, menyn och notiserna.

use super::Device;

pub const NOTIFY_TITLE: &str = "Lågt batteri";
pub const NO_DEVICES: &str = "Inga enheter hittades";
pub const MENU_REFRESH: &str = "Uppdatera nu";
pub const MENU_QUIT: &str = "Avsluta";

pub fn tooltip(devices: &[Device]) -> String {
    let lines: Vec<String> = devices
        .iter()
        .filter_map(|d| d.battery.map(|b| format!("{}: {b} %", d.name)))
        .collect();
    if lines.is_empty() {
        "Inga batterinivåer tillgängliga".to_owned()
    } else {
        lines.join("\n")
    }
}

/// Enhetsraderna överst i menyn.
pub fn menu_lines(devices: &[Device]) -> Vec<String> {
    if devices.is_empty() {
        return vec![NO_DEVICES.to_owned()];
    }
    devices
        .iter()
        .map(|d| match d.battery {
            Some(b) => format!("{}: {b} %", d.name),
            None => format!("{}: okänt", d.name),
        })
        .collect()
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
