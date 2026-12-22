//! Posten i "Appar och funktioner" (HKEY_CURRENT_USER).

use std::path::{Path, PathBuf};

use windows_registry::{CURRENT_USER, Value};

use super::{APP_NAME, APP_VERSION};
use crate::win::Result;

const NOTIFY_ICONS: &str = "Control Panel\\NotifyIconSettings";
pub const UNINSTALL_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\BluetoothBatteryMonitor";

pub type Values = Vec<(String, Value)>;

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

/// Tar bort Windows 11:s post om ikonens plats i aktivitetsfältet, som annars blir kvar för alltid.
pub fn forget_icon(app: &Path) {
    let Ok(icons) = CURRENT_USER.options().read().write().open(NOTIFY_ICONS) else {
        return;
    };
    let names: Vec<String> = icons.keys().map(Iterator::collect).unwrap_or_default();
    for name in names {
        let path = icons.open(&name).and_then(|icon| icon.get_string("ExecutablePath"));
        if path.is_ok_and(|path| path.eq_ignore_ascii_case(&app.to_string_lossy())) {
            let _ = icons.remove_tree(&name);
        }
    }
}
