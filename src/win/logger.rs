//! JSON-rader till `<exe-mappen>\logs\app.log`, och till stderr när det finns.
//!
//! Installern loggar i minnet, så att den inte lämnar filer där den körs. Loggen sparas i installationsmappen när
//! den är klar, eller i %TEMP% om något gick fel.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use windows::Win32::System::SystemInformation::GetLocalTime;

use crate::logic::record::{Field, Level, Log, format_line};

const MAX_BYTES: u64 = 512_000;
const BACKUPS: u32 = 3;

pub struct Logger {
    level: Level,
    output: Mutex<Output>,
}

enum Output {
    File(Option<RotatingFile>),
    Memory(Vec<String>),
}

static LOGGER: OnceLock<Logger> = OnceLock::new();

/// Den gemensamma loggern. Skapas vid första anropet.
pub fn get() -> &'static Logger {
    LOGGER.get_or_init(|| Logger {
        level: level_from_env(),
        output: Mutex::new(Output::File(RotatingFile::open(log_dir().join("app.log")).ok())),
    })
}

/// Startar loggern och ser till att en panik hamnar i loggen (programmen har ingen konsol).
pub fn setup() -> &'static Logger {
    let logger = get();
    std::panic::set_hook(Box::new(|info| {
        get().error("panic", &[("error", info.to_string().into())])
    }));
    logger
}

/// Som `setup`, men inget skrivs till disk förrän `save` eller `save_failure` anropas.
pub fn setup_in_memory() -> &'static Logger {
    let _ = LOGGER.set(Logger {
        level: level_from_env(),
        output: Mutex::new(Output::Memory(Vec::new())),
    });
    std::panic::set_hook(Box::new(|info| {
        get().error("panic", &[("error", info.to_string().into())]);
        save_failure();
    }));
    get()
}

/// Lägger det som loggats i minnet sist i en fil och tömmer minnet.
pub fn save(path: &Path) {
    let lines = match &mut *get().output.lock().unwrap_or_else(PoisonError::into_inner) {
        Output::Memory(lines) => std::mem::take(lines),
        Output::File(_) => return,
    };
    let _ = RotatingFile::open(path.to_owned()).and_then(|mut log| log.file.write_all(lines.concat().as_bytes()));
}

/// Installerns logg när något gått fel. Ersätts varje gång.
pub fn failure_log() -> PathBuf {
    std::env::temp_dir().join("BluetoothBatteryMonitor.log")
}

pub fn save_failure() {
    let _ = fs::remove_file(failure_log());
    save(&failure_log());
}

fn log_dir() -> PathBuf {
    match std::env::var_os("BTBATTERY_LOG_DIR") {
        Some(dir) if !dir.is_empty() => dir.into(),
        _ => super::process::exe_dir().join("logs"),
    }
}

fn level_from_env() -> Level {
    match std::env::var("BTBATTERY_LOG_LEVEL")
        .unwrap_or_default()
        .to_uppercase()
        .as_str()
    {
        "DEBUG" | "NOTSET" => Level::Debug,
        "WARNING" | "WARN" => Level::Warning,
        "ERROR" | "CRITICAL" | "FATAL" => Level::Error,
        _ => Level::Info,
    }
}

fn timestamp() -> String {
    // SAFETY: anropet saknar förkrav.
    let t = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

impl Log for Logger {
    fn log(&self, level: Level, msg: &str, fields: &[Field]) {
        if level < self.level {
            return;
        }
        let line = format_line(&timestamp(), level, msg, fields);
        match &mut *self.output.lock().unwrap_or_else(PoisonError::into_inner) {
            Output::File(Some(file)) => {
                let _ = file.write_line(&line);
            }
            Output::File(None) => {}
            Output::Memory(lines) => lines.push(format!("{line}\r\n")),
        }
        let _ = writeln!(std::io::stderr(), "{line}");
    }
}

struct RotatingFile {
    path: PathBuf,
    file: File,
}

impl RotatingFile {
    fn open(path: PathBuf) -> std::io::Result<Self> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        Ok(Self { path, file })
    }

    fn write_line(&mut self, line: &str) -> std::io::Result<()> {
        let size = self.file.metadata()?.len();
        if size > 0 && size + line.chars().count() as u64 + 1 >= MAX_BYTES {
            self.rotate()?;
        }
        self.file.write_all(format!("{line}\r\n").as_bytes())
    }

    fn rotate(&mut self) -> std::io::Result<()> {
        let backup = |n: u32| PathBuf::from(format!("{}.{n}", self.path.display()));
        for n in (1..BACKUPS).rev() {
            rename_if_exists(&backup(n), &backup(n + 1))?;
        }
        rename_if_exists(&self.path, &backup(1))?;
        *self = Self::open(self.path.clone())?;
        Ok(())
    }
}

/// `fs::rename` ersätter en befintlig målfil.
fn rename_if_exists(from: &Path, to: &Path) -> std::io::Result<()> {
    match fs::rename(from, to) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_and_keeps_three_backups() {
        let dir = std::env::temp_dir().join(format!("btbattery-log-{}", std::process::id()));
        let mut log = RotatingFile::open(dir.join("app.log")).unwrap();
        let line = "x".repeat(200_000); // två rader per fil
        for _ in 0..12 {
            log.write_line(&line).unwrap();
        }
        let mut names: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        let newest = fs::read(dir.join("app.log")).unwrap();
        drop(log);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(names, ["app.log", "app.log.1", "app.log.2", "app.log.3"]);
        assert!(newest.ends_with(b"\r\n") && (newest.len() as u64) < MAX_BYTES);
    }
}
