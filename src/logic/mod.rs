pub mod advert;
pub mod airpods;
pub mod cli;
pub mod icon;
pub mod lang;
pub mod logo;
pub mod low_battery;
pub mod packet;
pub mod paths;
pub mod pnp;
pub mod record;
pub mod screens;
pub mod text;
pub mod update;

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
    pub charging: bool,
    /// Modell-ID för parade AirPods, samma som i deras annonser.
    pub model: Option<u16>,
}

/// Vad Windows säger om Bluetooth just nu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Ready,
    Off,
    NoAdapter,
    /// Enheterna gick inte att läsa.
    ReadFailed,
}

/// Resultatet av en läsning.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    pub status: Status,
    pub devices: Vec<Device>,
}

impl Device {
    pub fn new(id: impl Into<String>, name: impl Into<String>, battery: Option<u8>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            battery,
            kind: Kind::Device,
            charging: false,
            model: None,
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
