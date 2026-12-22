pub mod advert;
pub mod airpods;
pub mod cli;
pub mod icon;
pub mod logo;
pub mod low_battery;
pub mod packet;
pub mod paths;
pub mod record;
pub mod text;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Device,
    /// Ett öra. Räknas som en vanlig enhet.
    Pod,
    /// Fodralet räknas inte mot ikonen eller lågbatterinotis.
    Case,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// None = enheten rapporterar ingen nivå.
    pub battery: Option<u8>,
    pub kind: Kind,
}

impl Device {
    pub fn new(id: impl Into<String>, name: impl Into<String>, battery: Option<u8>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            battery,
            kind: Kind::Device,
        }
    }
}

/// Nivån som visas i ikonen.
pub fn lowest(devices: &[Device]) -> Option<u8> {
    devices
        .iter()
        .filter(|d| d.kind != Kind::Case)
        .filter_map(|d| d.battery)
        .min()
}
