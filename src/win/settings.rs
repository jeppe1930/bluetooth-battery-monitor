//! Användarens inställningar i registret (HKEY_CURRENT_USER).

use windows_registry::CURRENT_USER;

use super::Result;
use crate::logic::lang::Lang;
use crate::logic::low_battery::DEFAULT_THRESHOLD;

const THRESHOLD: &str = "LowBatteryThreshold";
const LANGUAGE: &str = "Language";
const UPDATE_CHECK: &str = "CheckForUpdates";
const LAST_UPDATE_CHECK: &str = "LastUpdateCheck";
const LATEST_VERSION: &str = "LatestVersion";
const NOTIFIED_VERSION: &str = "NotifiedVersion";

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

    pub fn language(&self) -> Lang {
        let key = CURRENT_USER.open(&self.key);
        Lang::from_code(&key.and_then(|key| key.get_string(LANGUAGE)).unwrap_or_default())
    }

    pub fn set_language(&self, lang: Lang) -> Result<()> {
        Ok(CURRENT_USER.create(&self.key)?.set_string(LANGUAGE, lang.code())?)
    }

    /// Om appen får leta efter nya versioner. På från början.
    pub fn update_check(&self) -> bool {
        let key = CURRENT_USER.open(&self.key);
        key.and_then(|key| key.get_u32(UPDATE_CHECK)).unwrap_or(1) != 0
    }

    pub fn set_update_check(&self, on: bool) -> Result<()> {
        Ok(CURRENT_USER.create(&self.key)?.set_u32(UPDATE_CHECK, on.into())?)
    }

    /// Senaste lyckade kontrollen, i sekunder sedan 1970.
    pub fn last_update_check(&self) -> Option<u64> {
        CURRENT_USER.open(&self.key).ok()?.get_u64(LAST_UPDATE_CHECK).ok()
    }

    pub fn latest_version(&self) -> Option<String> {
        CURRENT_USER.open(&self.key).ok()?.get_string(LATEST_VERSION).ok()
    }

    pub fn set_update_checked(&self, now: u64, latest: Option<&str>) -> Result<()> {
        let key = CURRENT_USER.create(&self.key)?;
        key.set_string(LATEST_VERSION, latest.unwrap_or_default())?;
        Ok(key.set_u64(LAST_UPDATE_CHECK, now)?)
    }

    /// Versionen som användaren redan fått en notis om.
    pub fn notified_version(&self) -> Option<String> {
        CURRENT_USER.open(&self.key).ok()?.get_string(NOTIFIED_VERSION).ok()
    }

    pub fn set_notified_version(&self, version: &str) -> Result<()> {
        Ok(CURRENT_USER.create(&self.key)?.set_string(NOTIFIED_VERSION, version)?)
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
        assert_eq!(settings.language(), Lang::Swedish);
        settings.set_language(Lang::English).unwrap();
        assert_eq!(settings.language(), Lang::English);
        settings.remove().unwrap();
        assert!(CURRENT_USER.open(&settings.key).is_err());
        settings.remove().unwrap();
    }
}
