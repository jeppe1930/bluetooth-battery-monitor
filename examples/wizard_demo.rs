//! Wizarden utan riktig installation, för att granska utseendet.
//! Argument: install | update | uninstall | nothing | fail, valfri skala (t.ex. 1.5) och `dark`.

#[cfg(windows)]
fn main() {
    use std::path::{Path, PathBuf};
    use std::thread::sleep;
    use std::time::Duration;

    use btbattery::win::{Result, files};
    use btbattery::wizard::{self, Backend, Mode, Options};

    const DIR: &str = "C:\\Users\\Test\\AppData\\Local\\Programs\\BluetoothBatteryMonitor";

    struct Demo {
        existing: bool,
        fail: bool,
    }

    impl Demo {
        fn work(&self, step: &dyn Fn(&str)) -> Result<()> {
            for name in ["Stänger körande instans", "Kopierar filer", "Aktiverar autostart"] {
                step(name);
                sleep(Duration::from_millis(50));
            }
            sleep(Duration::from_secs(2));
            if self.fail {
                return Err("Kunde inte skapa genväg X.lnk: åtkomst nekad\n\nÄndringarna har ångrats.".into());
            }
            Ok(())
        }
    }

    impl Backend for Demo {
        fn installed_dir(&self) -> Option<String> {
            self.existing.then(|| DIR.into())
        }
        fn default_dir(&self) -> String {
            DIR.into()
        }
        fn choices(&self) -> (bool, bool) {
            (true, true)
        }
        fn validate(&self, dir: &str) -> std::result::Result<String, String> {
            if dir == DIR {
                Ok("Mappen är OK. Appen behöver cirka 4 MB och du har 123.4 GB ledigt.".into())
            } else {
                Err("Mappen innehåller andra filer. Välj en tom mapp eller en ny undermapp.".into())
            }
        }
        fn is_app_dir(&self, _: &Path) -> bool {
            false
        }
        fn log_file(&self) -> PathBuf {
            "C:\\Temp\\BluetoothBatteryMonitor.log".into()
        }
        fn install(&self, _: &Options, step: &dyn Fn(&str)) -> Result<()> {
            self.work(step)
        }
        fn uninstall(&self, step: &dyn Fn(&str)) -> Result<()> {
            self.work(step)
        }
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    let kind = args.first().map_or("install", String::as_str);
    let scale = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let mode = if matches!(kind, "uninstall" | "nothing") {
        Mode::Uninstall
    } else {
        Mode::Install
    };
    let demo = Demo {
        existing: matches!(kind, "update" | "uninstall" | "fail"),
        fail: kind == "fail",
    };
    files::init_com();
    std::process::exit(wizard::run_with(mode, demo, scale, args.iter().any(|a| a == "dark")).unwrap());
}

#[cfg(not(windows))]
fn main() {}
