//! Autostart vid inloggning (HKEY_CURRENT_USER). Windows kräver att den står i registret.

use std::path::Path;

use windows_registry::CURRENT_USER;

use super::Result;
use crate::installer::APP_ID;

pub struct Autostart {
    run: String,
    /// Här sparar Windows om användaren stängt av autostarten i Inställningar eller Aktivitetshanteraren.
    approved: String,
    /// Här minns Windows att användaren har fått veta att appen startar automatiskt.
    notification: String,
    command: String,
}

impl Autostart {
    pub fn app(exe: &Path) -> Self {
        Self::at("Software\\Microsoft\\Windows\\CurrentVersion", exe)
    }

    /// Under en annan nyckel, för tester och demon.
    pub fn at(key: &str, exe: &Path) -> Self {
        Self {
            run: format!("{key}\\Run"),
            approved: format!("{key}\\Explorer\\StartupApproved\\Run"),
            notification: format!("{key}\\RunNotification"),
            command: format!("\"{}\"", exe.display()),
        }
    }

    /// Det som står i registret, även om det gäller en annan mapp.
    pub fn value(&self) -> Option<String> {
        CURRENT_USER.open(&self.run).ok()?.get_string(APP_ID).ok()
    }

    /// None tar bort autostarten.
    pub fn set_value(&self, command: Option<&str>) -> Result<()> {
        match command {
            Some(command) => CURRENT_USER.create(&self.run)?.set_string(APP_ID, command)?,
            None if self.value().is_some() => CURRENT_USER.create(&self.run)?.remove_value(APP_ID)?,
            None => {}
        }
        Ok(())
    }

    /// Om det här programmet verkligen startas av Windows.
    pub fn is_on(&self) -> bool {
        // Första byten är udda när användaren har stängt av den.
        let blocked = CURRENT_USER
            .open(&self.approved)
            .and_then(|key| key.get_value(APP_ID))
            .is_ok_and(|value| value.first().is_some_and(|byte| byte & 1 == 1));
        !blocked
            && self
                .value()
                .is_some_and(|value| value.eq_ignore_ascii_case(&self.command))
    }

    pub fn turn_on(&self) -> Result<()> {
        self.set_value(Some(&self.command))?;
        self.allow();
        Ok(())
    }

    pub fn turn_off(&self) -> Result<()> {
        self.set_value(None)
    }

    /// Glömmer om användaren stängt av autostarten i Windows.
    fn allow(&self) {
        remove_value(&self.approved, APP_ID);
    }

    /// Tar bort allt, även det som Windows själv har sparat.
    pub fn remove(&self) -> Result<()> {
        self.turn_off()?;
        self.allow();
        remove_value(&self.notification, &format!("StartupTNoti{APP_ID}"));
        Ok(())
    }
}

fn remove_value(key: &str, name: &str) {
    if let Ok(key) = CURRENT_USER.options().read().write().open(key) {
        let _ = key.remove_value(name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_choice_in_windows() {
        let key = format!(
            "Software\\BluetoothBatteryMonitor-test-autostart-{}",
            std::process::id()
        );
        let autostart = Autostart::at(&key, Path::new("C:\\En mapp\\app.exe"));
        assert!(!autostart.is_on());
        autostart.turn_off().unwrap();
        autostart.turn_on().unwrap();
        assert!(autostart.is_on());
        assert_eq!(autostart.value().as_deref(), Some("\"C:\\En mapp\\app.exe\""));
        assert!(!Autostart::at(&key, Path::new("C:\\Annan\\app.exe")).is_on());

        let approved = CURRENT_USER.create(&autostart.approved).unwrap();
        let set = |first: u8| {
            let value = [first, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];
            approved
                .set_bytes(APP_ID, windows_registry::Type::Bytes, &value)
                .unwrap();
        };
        set(2);
        assert!(autostart.is_on());
        set(3);
        assert!(!autostart.is_on(), "avstängd i Aktivitetshanteraren");
        autostart.turn_on().unwrap();
        assert!(autostart.is_on());

        set(3);
        autostart.remove().unwrap();
        assert!(autostart.value().is_none());
        assert!(approved.get_value(APP_ID).is_err());
        CURRENT_USER.remove_tree(&key).unwrap();
    }
}
