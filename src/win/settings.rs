//! Användarens inställningar i `settings.json` i appens mapp.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde_json::{Map, Value};
use windows_registry::CURRENT_USER;

use super::Result;
use crate::logic::lang::Lang;
use crate::logic::low_battery::DEFAULT_THRESHOLD;
use crate::logic::screens::Choice;

pub const FILE_NAME: &str = "settings.json";
/// Version 1.0.0 sparade inställningarna i registret.
const OLD_KEY: &str = "Software\\BluetoothBatteryMonitor";

const THRESHOLD: &str = "low_battery_threshold";
const LANGUAGE: &str = "language";
const UPDATE_CHECK: &str = "check_for_updates";
const SHOW_ON: &str = "show_on";
const LAST_UPDATE_CHECK: &str = "last_update_check";
const LATEST_VERSION: &str = "latest_version";
const NOTIFIED_VERSION: &str = "notified_version";

/// Menyn och uppdateringskollen kan spara samtidigt från varsin tråd.
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone)]
pub struct Settings {
    file: PathBuf,
}

impl Settings {
    /// Inställningarna för programmet som körs.
    pub fn app() -> Self {
        Self::in_dir(&super::process::exe_dir())
    }

    pub fn in_dir(dir: &Path) -> Self {
        Self {
            file: dir.join(FILE_NAME),
        }
    }

    /// En trasig fil ger standardvärden, men går den inte att läsa just nu är det ett fel, så att den inte skrivs över.
    fn read(&self) -> Result<Map<String, Value>> {
        match fs::read(&self.file) {
            Ok(content) => Ok(serde_json::from_slice(&content).unwrap_or_default()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Map::new()),
            Err(error) => Err(error.into()),
        }
    }

    fn get(&self, name: &str) -> Option<Value> {
        let _lock = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        self.read().ok()?.remove(name)
    }

    fn get_text(&self, name: &str) -> Option<String> {
        Some(self.get(name)?.as_str()?.to_owned())
    }

    /// Skriver en ny fil och byter in den, så att den gamla finns kvar om något avbryts.
    fn set(&self, values: impl IntoIterator<Item = (&'static str, Value)>) -> Result<()> {
        let _lock = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let mut all = self.read()?;
        all.extend(values.into_iter().map(|(name, value)| (name.to_owned(), value)));
        let new = self.file.with_added_extension("new");
        fs::write(&new, serde_json::to_string_pretty(&all)?)?;
        Ok(fs::rename(&new, &self.file)?)
    }

    /// Nivån då en notis visas. 0 = inga notiser.
    pub fn threshold(&self) -> u8 {
        self.get(THRESHOLD)
            .and_then(|value| u8::try_from(value.as_u64()?).ok())
            .filter(|&value| value <= 100)
            .unwrap_or(DEFAULT_THRESHOLD)
    }

    pub fn set_threshold(&self, value: u8) -> Result<()> {
        self.set([(THRESHOLD, value.into())])
    }

    pub fn language(&self) -> Lang {
        Lang::from_code(&self.get_text(LANGUAGE).unwrap_or_default())
    }

    pub fn set_language(&self, lang: Lang) -> Result<()> {
        self.set([(LANGUAGE, lang.code().into())])
    }

    /// Skärmarna där nivån visas.
    pub fn show_on(&self) -> Choice {
        Choice::from_setting(self.get_text(SHOW_ON))
    }

    pub fn set_show_on(&self, choice: &Choice) -> Result<()> {
        self.set([(SHOW_ON, choice.setting().into())])
    }

    /// Om appen får leta efter nya versioner. På från början.
    pub fn update_check(&self) -> bool {
        self.get(UPDATE_CHECK).and_then(|value| value.as_bool()).unwrap_or(true)
    }

    pub fn set_update_check(&self, on: bool) -> Result<()> {
        self.set([(UPDATE_CHECK, on.into())])
    }

    /// Senaste lyckade kontrollen, i sekunder sedan 1970.
    pub fn last_update_check(&self) -> Option<u64> {
        self.get(LAST_UPDATE_CHECK)?.as_u64()
    }

    pub fn latest_version(&self) -> Option<String> {
        self.get_text(LATEST_VERSION)
    }

    pub fn set_update_checked(&self, now: u64, latest: Option<&str>) -> Result<()> {
        self.set([(LATEST_VERSION, latest.into()), (LAST_UPDATE_CHECK, now.into())])
    }

    /// Versionen som användaren redan fått en notis om.
    pub fn notified_version(&self) -> Option<String> {
        self.get_text(NOTIFIED_VERSION)
    }

    pub fn set_notified_version(&self, version: &str) -> Result<()> {
        self.set([(NOTIFIED_VERSION, version.into())])
    }

    /// Tar över inställningarna när appen flyttas från en annan mapp.
    pub fn copy_from(&self, dir: &Path) -> Result<()> {
        let old = dir.join(FILE_NAME);
        if old.exists() {
            fs::copy(old, &self.file)?;
        }
        Ok(())
    }

    /// Flyttar hit inställningarna från version 1.0.0, om de finns.
    pub fn move_from_registry(&self) -> Result<()> {
        self.move_from_key(OLD_KEY)
    }

    fn move_from_key(&self, key: &str) -> Result<()> {
        let Ok(old) = CURRENT_USER.open(key) else {
            return Ok(());
        };
        if !self.file.exists() {
            let text = |name| old.get_string(name).ok().map(Value::from);
            let values = [
                (THRESHOLD, old.get_u32("LowBatteryThreshold").ok().map(Value::from)),
                (
                    UPDATE_CHECK,
                    old.get_u32("CheckForUpdates").ok().map(|on| (on != 0).into()),
                ),
                (LAST_UPDATE_CHECK, old.get_u64("LastUpdateCheck").ok().map(Value::from)),
                (LATEST_VERSION, text("LatestVersion")),
                (NOTIFIED_VERSION, text("NotifiedVersion")),
            ];
            self.set(values.into_iter().filter_map(|(name, value)| Some((name, value?))))?;
        }
        Ok(CURRENT_USER.remove_tree(key)?)
    }
}

/// Tar bort inställningarna från version 1.0.0.
pub fn remove_from_registry() {
    let _ = CURRENT_USER.remove_tree(OLD_KEY);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::test_dir::TempDir;

    #[test]
    fn values_are_saved_and_invalid_ones_ignored() {
        let temp = TempDir::new("settings");
        let settings = Settings::in_dir(&temp.0);
        assert_eq!(settings.threshold(), 20);
        assert_eq!(settings.language(), Lang::Swedish);
        assert!(settings.update_check());
        assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 0, "läsning skapar ingen fil");

        settings.set_threshold(0).unwrap();
        settings.set_language(Lang::English).unwrap();
        assert_eq!((settings.threshold(), settings.language()), (0, Lang::English));
        assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 1, "bara settings.json");

        settings.set([(THRESHOLD, 300.into())]).unwrap();
        assert_eq!(settings.threshold(), 20);
        fs::write(&settings.file, "trasig").unwrap();
        assert_eq!(settings.threshold(), 20);
        settings.set_threshold(30).unwrap();
        assert_eq!(settings.threshold(), 30);
    }

    #[test]
    fn threads_do_not_lose_each_others_changes() {
        let temp = TempDir::new("settings-threads");
        let settings = Settings::in_dir(&temp.0);
        std::thread::scope(|scope| {
            scope.spawn(|| (0..50).for_each(|i| settings.set_threshold(i).unwrap()));
            scope.spawn(|| (0..50).for_each(|i| settings.set_update_checked(i, None).unwrap()));
        });
        assert_eq!((settings.threshold(), settings.last_update_check()), (49, Some(49)));
    }

    #[test]
    fn settings_from_the_registry_are_moved_once() {
        let temp = TempDir::new("settings-registry");
        let settings = Settings::in_dir(&temp.0);
        let key = format!("Software\\BluetoothBatteryMonitor-test-{}", std::process::id());
        settings.move_from_key(&key).unwrap();
        assert!(!settings.file.exists());

        let old = CURRENT_USER.create(&key).unwrap();
        old.set_u32("LowBatteryThreshold", 15).unwrap();
        old.set_u32("CheckForUpdates", 0).unwrap();
        old.set_string("NotifiedVersion", "1.1.0").unwrap();
        settings.move_from_key(&key).unwrap();
        assert!(CURRENT_USER.open(&key).is_err());
        assert_eq!((settings.threshold(), settings.update_check()), (15, false));
        assert_eq!(settings.notified_version().as_deref(), Some("1.1.0"));
        assert_eq!(settings.last_update_check(), None);
    }
}
