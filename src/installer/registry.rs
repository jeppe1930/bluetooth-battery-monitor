//! Autostart och posten i "Appar och funktioner" (HKEY_CURRENT_USER).

use std::path::{Path, PathBuf};

use windows_registry::{CURRENT_USER, Value};

use super::{APP_ID, APP_NAME, APP_VERSION};
use crate::win::Result;

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
pub const UNINSTALL_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\BluetoothBatteryMonitor";

pub type Values = Vec<(String, Value)>;

pub fn autostart() -> Option<String> {
    CURRENT_USER.open(RUN_KEY).ok()?.get_string(APP_ID).ok()
}

/// None tar bort autostarten.
pub fn set_autostart(command: Option<&str>) -> Result<()> {
    match command {
        Some(command) => CURRENT_USER.create(RUN_KEY)?.set_string(APP_ID, command)?,
        None if autostart().is_some() => CURRENT_USER.create(RUN_KEY)?.remove_value(APP_ID)?,
        None => {}
    }
    Ok(())
}

pub fn install_location() -> Option<PathBuf> {
    let location = CURRENT_USER
        .open(UNINSTALL_KEY)
        .ok()?
        .get_string("InstallLocation")
        .ok()?;
    Some(location.into())
}

pub fn registration() -> Option<Values> {
    Some(CURRENT_USER.open(UNINSTALL_KEY).ok()?.values().ok()?.collect())
}

/// `app` ger posten dess ikon och `size` är programmens storlek i byte.
pub fn register(dir: &Path, app: &Path, uninstall_command: &str, size: u64) -> Result<()> {
    let key = CURRENT_USER.create(UNINSTALL_KEY)?;
    key.set_string("DisplayName", APP_NAME)?;
    key.set_string("DisplayVersion", APP_VERSION)?;
    key.set_string("Publisher", "jeppe1930")?;
    key.set_string("InstallLocation", dir.to_string_lossy())?;
    key.set_string("DisplayIcon", app.to_string_lossy())?;
    key.set_string("UninstallString", uninstall_command)?;
    key.set_string("QuietUninstallString", format!("{uninstall_command} --silent"))?;
    key.set_u32("EstimatedSize", u32::try_from(size.div_ceil(1024)).unwrap_or(u32::MAX))?; // i kB
    key.set_u32("NoModify", 1)?;
    key.set_u32("NoRepair", 1)?;
    Ok(())
}

/// Återställer posten till `old`. None tar bort den.
pub fn restore_registration(old: Option<Values>) -> Result<()> {
    if CURRENT_USER.open(UNINSTALL_KEY).is_ok() {
        CURRENT_USER.remove_tree(UNINSTALL_KEY)?;
    }
    if let Some(values) = old {
        let key = CURRENT_USER.create(UNINSTALL_KEY)?;
        for (name, value) in &values {
            key.set_value(name, value)?;
        }
    }
    Ok(())
}
