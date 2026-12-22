//! Användarens inställningar i registret (HKEY_CURRENT_USER).

use windows_registry::CURRENT_USER;

use super::Result;
use crate::logic::low_battery::DEFAULT_THRESHOLD;

const THRESHOLD: &str = "LowBatteryThreshold";

#[derive(Clone)]
pub struct Settings {
    key: String,
}

impl Settings {
    /// Appens egna inställningar.
    pub fn app() -> Self {
        Self::at("Software\\BluetoothBatteryMonitor")
    }

    /// Inställningar i en annan nyckel, för tester och demon.
    pub fn at(key: impl Into<String>) -> Self {
        Self { key: key.into() }
    }

    /// Nivån då en notis visas. 0 = inga notiser.
    pub fn threshold(&self) -> u8 {
        CURRENT_USER
            .open(&self.key)
            .and_then(|key| key.get_u32(THRESHOLD))
            .ok()
            .and_then(|value| u8::try_from(value).ok())
            .filter(|&value| value <= 100)
            .unwrap_or(DEFAULT_THRESHOLD)
    }

    pub fn set_threshold(&self, value: u8) -> Result<()> {
        Ok(CURRENT_USER.create(&self.key)?.set_u32(THRESHOLD, value.into())?)
    }

    pub fn remove(&self) -> Result<()> {
        if CURRENT_USER.open(&self.key).is_ok() {
            CURRENT_USER.remove_tree(&self.key)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_is_saved_and_invalid_values_ignored() {
        let settings = Settings::at(format!(
            "Software\\BluetoothBatteryMonitor-test-settings-{}",
            std::process::id()
        ));
        assert_eq!(settings.threshold(), 20);
        settings.set_threshold(0).unwrap();
        assert_eq!(settings.threshold(), 0);
        CURRENT_USER
            .create(&settings.key)
            .unwrap()
            .set_u32(THRESHOLD, 300)
            .unwrap();
        assert_eq!(settings.threshold(), 20);
        settings.remove().unwrap();
        assert!(CURRENT_USER.open(&settings.key).is_err());
        settings.remove().unwrap();
    }
}
