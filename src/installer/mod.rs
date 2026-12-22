//! Installation och avinstallation per användare (ingen administratör behövs).
//!
//! Installationen kopierar programmen, lägger till autostart (HKCU Run), Startmeny-genvägar och en post i
//! "Appar och funktioner". Misslyckas något återställs allt som hunnit ändras.

mod registry;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::logic::cli::{self, Args};
use crate::logic::lang::{self, pick, tr};
use crate::logic::paths;
use crate::logic::record::{Log, Value};
use crate::win::autostart::Autostart;
use crate::win::settings::{self, Settings};
use crate::win::{Result, files, logger, process};
use crate::wizard::{self, Backend, Mode, Options};

pub const APP_ID: &str = "BluetoothBatteryMonitor";
pub const APP_NAME: &str = "Bluetooth Battery Monitor";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

const APP_EXE: &str = "BluetoothBatteryMonitor.exe";
/// Installern får ett eget namn i installationsmappen. Då kan mappen som den distribueras i aldrig tas för en
/// installation, vilket annars skulle göra att avinstallationen raderade t.ex. Hämtade filer.
const UNINSTALL_EXE: &str = "uninstall.exe";
/// Båda programmen och fyra fulla loggfiler.
const APP_MB: u64 = 4;
const MIN_FREE_MB: u64 = 20;

/// Installerns ingång. Returnerar processens exitkod.
pub fn main() -> i32 {
    if let Some(dir) = installed_dir() {
        lang::set(Settings::in_dir(&dir).language());
    }
    let args = match cli::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            let _ = writeln!(std::io::stderr(), "{message}\n\n{}", cli::help());
            return 2;
        }
    };
    if args.help {
        let _ = write!(std::io::stdout(), "{}", cli::help());
        return 0;
    }
    let log = logger::setup_in_memory();
    log.info(
        "installer_start",
        &[("uninstall", args.uninstall.into()), ("silent", args.silent.into())],
    );
    files::init_com();

    if !args.silent {
        let mode = if args.uninstall { Mode::Uninstall } else { Mode::Install };
        return match wizard::run(mode, Installer) {
            Ok(code) => code,
            Err(error) => {
                log.error("wizard_failed", &[("error", error.to_string().into())]);
                logger::save_failure();
                1
            }
        };
    }
    match run_silent(args) {
        Ok(()) => 0,
        Err(error) => {
            log.error("silent_failed", &[("error", error.to_string().into())]);
            let _ = writeln!(std::io::stderr(), "{error}");
            1
        }
    }
}

fn run_silent(args: Args) -> Result<()> {
    let step = |message: &str| {
        logger::get().info("step", &[("step", message.into())]);
        let _ = writeln!(std::io::stdout(), "{message}");
    };
    let chosen = args.dir.as_deref().map(normalize_dir);
    if args.uninstall {
        let Some(dir) = installed_dir().or(chosen) else {
            step(pick("Ingen installation hittades", "No installation found"));
            return Ok(());
        };
        return uninstall(&dir, &step);
    }
    let (autostart, shortcuts) = current_choices();
    let options = Options {
        dir: chosen
            .or_else(installed_dir)
            .unwrap_or_else(default_dir)
            .to_string_lossy()
            .into_owned(),
        autostart: autostart && !args.no_autostart,
        shortcuts: shortcuts && !args.no_shortcuts,
        start_now: !args.no_start,
        language: lang::get(),
    };
    install(&options, &step)
}

/// Kopplar wizarden till den riktiga installationen.
struct Installer;

impl Backend for Installer {
    fn installed_dir(&self) -> Option<String> {
        installed_dir().map(|d| d.to_string_lossy().into_owned())
    }
    fn default_dir(&self) -> String {
        default_dir().to_string_lossy().into_owned()
    }
    fn choices(&self) -> (bool, bool) {
        current_choices()
    }
    fn validate(&self, dir: &str) -> std::result::Result<String, String> {
        validate_dir(dir)
    }
    fn is_app_dir(&self, dir: &Path) -> bool {
        is_app_dir(dir)
    }
    fn log_file(&self) -> PathBuf {
        logger::failure_log()
    }
    fn install(&self, options: &Options, step: &dyn Fn(&str)) -> Result<()> {
        install(options, step)
    }
    fn uninstall(&self, step: &dyn Fn(&str)) -> Result<()> {
        let dir = installed_dir().ok_or(pick("Ingen installation hittades", "No installation found"))?;
        uninstall(&dir, step)
    }
}

// ---------------------------------------------------------------- mappar

fn env_dir(name: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_default()
}

fn default_dir() -> PathBuf {
    env_dir("LOCALAPPDATA").join("Programs").join(APP_ID)
}

fn start_menu() -> PathBuf {
    env_dir("APPDATA").join("Microsoft\\Windows\\Start Menu\\Programs")
}

fn shortcut() -> PathBuf {
    start_menu().join(format!("{APP_NAME}.lnk"))
}

fn has_shortcut() -> bool {
    shortcut().exists() || start_menu().join(APP_NAME).exists()
}

fn remove_shortcut() {
    let _ = fs::remove_file(shortcut());
    remove_old_shortcuts();
}

/// Version 1.0.0 hade en egen mapp i Startmenyn.
fn remove_old_shortcuts() {
    let _ = fs::remove_dir_all(start_menu().join(APP_NAME));
}

/// Om autostart och genväg ska vara förvalda. En uppdatering behåller det användaren har valt.
fn current_choices() -> (bool, bool) {
    installed_dir().map_or((true, true), |dir| {
        (Autostart::app(&dir.join(APP_EXE)).is_on(), has_shortcut())
    })
}

fn is_app_dir(dir: &Path) -> bool {
    dir.join(APP_EXE).is_file() && dir.join(UNINSTALL_EXE).is_file()
}

/// Om mappen bara innehåller rester av appen, t.ex. efter en avbruten radering. Den går bra att installera i.
fn is_leftover(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else { return false };
    let names: Vec<_> = entries
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let is_program = |name: &str| [APP_EXE, UNINSTALL_EXE].iter().any(|exe| is_version_of(name, exe));
    names.iter().any(|n| is_program(n))
        && names
            .iter()
            .all(|n| is_program(n) || n == "logs" || is_version_of(n, settings::FILE_NAME))
}

fn installed_dir() -> Option<PathBuf> {
    registry::install_location().filter(|dir| is_app_dir(dir))
}

fn normalize_dir(text: &str) -> PathBuf {
    paths::normalize_dir(text, |name| std::env::var(name).ok())
        .to_string()
        .into()
}

/// Kontrollerar vald installationsmapp. Både Ok och Err är ett meddelande till användaren.
fn validate_dir(text: &str) -> std::result::Result<String, String> {
    if text.trim().is_empty() {
        return Err(pick("Ange en mapp.", "Enter a folder.").into());
    }
    let parsed = paths::normalize_dir(text, |name| std::env::var(name).ok());
    if !parsed.is_absolute() {
        return Err(pick(
            "Ange en fullständig sökväg, t.ex. C:\\Appar\\BluetoothBatteryMonitor.",
            "Enter a full path, such as C:\\Apps\\BluetoothBatteryMonitor.",
        )
        .into());
    }
    if !Path::new(&format!("{}\\", parsed.drive)).exists() {
        return Err(tr!("Enheten {} finns inte.", "Drive {} does not exist.", parsed.drive));
    }
    let no_access = pick(
        "Du saknar skrivrättighet till den här platsen.",
        "You do not have write access to this location.",
    );
    let dir = PathBuf::from(parsed.to_string());
    let exists = dir.exists();
    if exists {
        if !dir.is_dir() {
            return Err(pick("Sökvägen pekar på en fil.", "The path points to a file.").into());
        }
        let mut entries = fs::read_dir(&dir).map_err(|_| no_access)?;
        if entries.next().is_some() && !is_app_dir(&dir) && !is_leftover(&dir) {
            return Err(pick(
                "Mappen innehåller andra filer. Välj en tom mapp eller en ny undermapp.",
                "The folder contains other files. Choose an empty folder or a new subfolder.",
            )
            .into());
        }
    }
    let anchor = dir.ancestors().find(|d| d.exists()).unwrap_or(&dir);
    if !files::can_create_in(anchor, !exists) {
        return Err(no_access.into());
    }
    let free = files::free_bytes(anchor).map_err(|_| no_access)?;
    if free < MIN_FREE_MB << 20 {
        return Err(tr!(
            "För lite ledigt diskutrymme (minst {MIN_FREE_MB} MB behövs).",
            "Not enough free disk space (at least {MIN_FREE_MB} MB is needed)."
        ));
    }
    if is_app_dir(&dir) {
        return Ok(pick(
            "Befintlig installation hittad. Den uppdateras.",
            "Existing installation found. It will be updated.",
        )
        .into());
    }
    let free_gb = free as f64 / f64::from(1 << 30);
    Ok(tr!(
        "Mappen är OK. Appen behöver cirka {APP_MB} MB och du har {free_gb:.1} GB ledigt.",
        "The folder is OK. The app needs about {APP_MB} MB and you have {free_gb:.1} GB free."
    ))
}

// ---------------------------------------------------------------- installation

/// Vad installationen ändrat och vad som gällde innan, så att allt kan återställas.
#[derive(Default)]
struct Changes {
    /// Tidigare autostart-värde (None = fanns inte).
    autostart: Option<Option<String>>,
    /// Tidigare innehåll i avinstallationsposten (None = fanns inte).
    registration: Option<Option<registry::Values>>,
    /// Om genvägen fanns innan (None = orörd).
    shortcut: Option<bool>,
    /// Tidigare installation i en annan mapp, när appen flyttas.
    previous: Option<PathBuf>,
}

impl Changes {
    fn names(&self) -> Value {
        let mut names = Vec::new();
        for (changed, name) in [
            (self.registration.is_some(), "key"),
            (self.shortcut.is_some(), "menu"),
            (self.autostart.is_some(), "run"),
        ] {
            if changed {
                names.push(name);
            }
        }
        names.into()
    }
}

fn install(options: &Options, step: &dyn Fn(&str)) -> Result<()> {
    let log = logger::get();
    let dir = normalize_dir(&options.dir);
    log.info(
        "install_start",
        &[
            ("dir", dir.to_string_lossy().as_ref().into()),
            ("autostart", options.autostart.into()),
            ("shortcuts", options.shortcuts.into()),
        ],
    );
    validate_dir(&options.dir)?;

    let fresh = !is_app_dir(&dir);
    let mut changes = Changes::default();
    let Err(error) = install_steps(&dir, options, step, &mut changes) else {
        log.info("install_done", &[("dir", dir.to_string_lossy().as_ref().into())]);
        logger::save(&dir.join("logs").join("app.log"));
        return Ok(());
    };
    log.error(
        "install_failed",
        &[
            ("fresh", fresh.into()),
            ("changes", changes.names()),
            ("error", error.to_string().into()),
        ],
    );
    if !fresh {
        logger::save_failure();
        return Err(error); // programfilerna byts allt eller inget, så den tidigare versionen fungerar
    }
    rollback(&dir, changes);
    logger::save_failure();
    Err(tr!(
        "{error}\n\nÄndringarna har ångrats.",
        "{error}\n\nThe changes have been undone."
    )
    .into())
}

fn install_steps(dir: &Path, options: &Options, step: &dyn Fn(&str), changes: &mut Changes) -> Result<()> {
    let app = dir.join(APP_EXE);
    let uninstaller = dir.join(UNINSTALL_EXE);

    step(pick("Stänger körande instans", "Closing the running app"));
    process::stop(&app)?;
    changes.previous = installed_dir().filter(|previous| !files::same(previous, dir));

    step(pick("Kopierar filer", "Copying files"));
    fs::create_dir_all(dir).map_err(|e| tr!("Kunde inte skapa {}: {e}", "Could not create {}: {e}", dir.display()))?;
    let source = process::exe_dir();
    if !files::same(&source, dir) {
        replace_files(&[
            (source.join(APP_EXE), app.clone()),
            (std::env::current_exe()?, uninstaller.clone()),
        ])?;
    }

    let autostart = Autostart::app(&app);
    changes.autostart = Some(autostart.value());
    if options.autostart {
        step(pick("Aktiverar autostart", "Turning on autostart"));
        autostart.turn_on()?;
    } else {
        autostart.turn_off()?;
    }

    if options.shortcuts {
        step(pick("Skapar genväg i Startmenyn", "Creating the Start menu shortcut"));
        changes.shortcut = Some(has_shortcut());
        create_shortcut(dir)?;
        remove_old_shortcuts();
    } else if has_shortcut() {
        step(pick("Tar bort genvägen", "Removing the shortcut"));
        changes.shortcut = Some(true);
        remove_shortcut();
    }

    step(pick(
        "Registrerar i Appar och funktioner",
        "Registering in Installed apps",
    ));
    changes.registration = Some(registry::registration());
    let size = [&app, &uninstaller]
        .iter()
        .flat_map(fs::metadata)
        .map(|m| m.len())
        .sum();
    registry::register(dir, &app, &format!("{} --uninstall", quoted(&uninstaller)), size)?;

    let settings = Settings::in_dir(dir);
    let warn_settings = |result: Result<()>| {
        if let Err(error) = result {
            logger::get().warning("settings_save_failed", &[("error", error.to_string().into())]);
        }
    };
    if let Some(previous) = &changes.previous {
        warn_settings(settings.copy_from(previous));
    }
    warn_settings(settings.move_from_registry());
    if settings.language() != options.language {
        warn_settings(settings.set_language(options.language));
    }

    if let Some(previous) = &changes.previous {
        // Den gamla installationen rörs först nu, när den nya är klar.
        step(pick(
            "Tar bort tidigare installation",
            "Removing the previous installation",
        ));
        if let Err(error) = process::stop(&previous.join(APP_EXE)).and_then(|()| {
            registry::forget_icon(&previous.join(APP_EXE));
            schedule_delete(previous)
        }) {
            logger::get().warning("remove_previous_failed", &[("error", error.to_string().into())]);
        }
    }

    if options.start_now {
        step(pick("Startar appen", "Starting the app"));
        if let Err(error) = process::start_detached(&app, dir) {
            // Installationen är klar även om appen inte gick att starta just nu.
            logger::get().error("start_failed", &[("error", error.to_string().into())]);
        }
    }
    Ok(())
}

fn quoted(path: &Path) -> String {
    format!("\"{}\"", path.display())
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// Kopierar alla filer först och byter sedan in dem. Vid fel ligger de gamla filerna kvar.
fn replace_files(copies: &[(PathBuf, PathBuf)]) -> Result<()> {
    let result = copy_and_swap(copies);
    for (_, target) in copies {
        remove_leftovers_of(target);
    }
    result
}

/// Tar bort `<fil>.new` och alla `<fil>.<nummer>.old`. En fil som körs går inte att radera, utan tas nästa gång.
fn remove_leftovers_of(target: &Path) {
    let (Some(dir), Some(exe)) = (target.parent(), target.file_name()) else {
        return;
    };
    let exe = exe.to_string_lossy();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name != exe && is_version_of(&name, &exe) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Om namnet är programmet självt eller en tillfällig kopia av det.
fn is_version_of(name: &str, exe: &str) -> bool {
    let Some(suffix) = name.strip_prefix(exe) else {
        return false;
    };
    let number = suffix.strip_prefix('.').and_then(|s| s.strip_suffix(".old"));
    suffix.is_empty() || suffix == ".new" || number.is_some_and(|n| n.parse::<u32>().is_ok())
}

fn copy_and_swap(copies: &[(PathBuf, PathBuf)]) -> Result<()> {
    for (source, target) in copies {
        // Bara innehållet: fs::copy tar även med märkningen "nedladdad från internet", och då varnar Windows
        // varje gång den installerade appen startas.
        fs::read(source)
            .and_then(|content| fs::write(with_suffix(target, ".new"), content))
            .map_err(|e| tr!("Kunde inte kopiera {}: {e}", "Could not copy {}: {e}", source.display()))?;
    }
    // Ett ledigt namn: en tidigare undanflyttad fil kan fortfarande vara igång.
    let old_suffix = (1u32..)
        .map(|n| format!(".{n}.old"))
        .find(|suffix| copies.iter().all(|(_, target)| !with_suffix(target, suffix).exists()))
        .unwrap_or_default();
    let mut done = Vec::new();
    for (_, target) in copies {
        let old = with_suffix(target, &old_suffix);
        if let Err(error) = swap(target, &old) {
            for (target, had_old) in done.into_iter().rev() {
                let _ = if had_old {
                    fs::rename(with_suffix(target, &old_suffix), target)
                } else {
                    fs::remove_file(target)
                };
            }
            return Err(tr!(
                "Kunde inte ersätta {}: {error}",
                "Could not replace {}: {error}",
                target.display()
            )
            .into());
        }
        done.push((target, old.exists()));
    }
    Ok(())
}

/// Flyttar undan `target` till `old` och byter in den nya filen. Ändrar ingenting vid fel.
fn swap(target: &Path, old: &Path) -> std::io::Result<()> {
    let had_old = target.exists();
    if had_old {
        fs::rename(target, old)?;
    }
    fs::rename(with_suffix(target, ".new"), target).inspect_err(|_| {
        if had_old {
            let _ = fs::rename(old, target);
        }
    })
}

fn create_shortcut(dir: &Path) -> Result<()> {
    files::create_shortcut(&shortcut(), &dir.join(APP_EXE), dir)
        .map_err(|e| tr!("Kunde inte skapa genvägen: {e}", "Could not create the shortcut: {e}").into())
}

fn rollback(dir: &Path, changes: Changes) {
    let log = logger::get();
    log.warning(
        "rollback_start",
        &[
            ("dir", dir.to_string_lossy().as_ref().into()),
            ("changes", changes.names()),
        ],
    );
    let warn = |msg: &str, result: Result<()>| {
        if let Err(error) = result {
            log.warning(msg, &[("error", error.to_string().into())]);
        }
    };
    warn("rollback_stop_failed", process::stop(&dir.join(APP_EXE)));
    if let Some(old) = changes.autostart {
        let autostart = Autostart::app(&dir.join(APP_EXE));
        warn("rollback_run_value_failed", autostart.set_value(old.as_deref()));
    }
    if let Some(old) = changes.registration {
        warn("rollback_uninstall_key_failed", registry::restore_registration(old));
    }
    if let Some(existed) = changes.shortcut {
        match &changes.previous {
            // Genvägen tillhör den äldre installationen, som finns kvar.
            Some(previous) if existed => warn("rollback_shortcut_failed", create_shortcut(previous)),
            _ => {
                let _ = fs::remove_file(shortcut());
            }
        }
    }
    if fs::remove_dir_all(dir).is_err() && dir.exists() {
        warn("rollback_delete_failed", schedule_remove(dir));
    }
    log.info("rollback_done", &[]);
}

// ---------------------------------------------------------------- avinstallation

fn uninstall(dir: &Path, step: &dyn Fn(&str)) -> Result<()> {
    uninstall_steps(dir, step).inspect_err(|error| {
        logger::get().error("uninstall_failed", &[("error", error.to_string().into())]);
        logger::save_failure();
    })
}

fn uninstall_steps(dir: &Path, step: &dyn Fn(&str)) -> Result<()> {
    let log = logger::get();
    log.info("uninstall_start", &[("dir", dir.to_string_lossy().as_ref().into())]);
    step(pick("Stänger körande instans", "Closing the running app"));
    process::stop(&dir.join(APP_EXE))?;

    step(pick("Tar bort autostart", "Removing autostart"));
    Autostart::app(&dir.join(APP_EXE)).remove()?;

    step(pick("Tar bort genvägen", "Removing the shortcut"));
    remove_shortcut();

    step(pick("Tar bort registerpost", "Removing the registry entry"));
    registry::restore_registration(None)?;
    registry::forget_icon(&dir.join(APP_EXE));
    settings::remove_from_registry();

    step(pick("Tar bort programfiler", "Removing program files"));
    schedule_delete(dir)?;
    log.info("uninstall_done", &[]);
    Ok(())
}

/// Raderar en installationsmapp, men aldrig en mapp som inte är vår.
fn schedule_delete(dir: &Path) -> Result<()> {
    if !is_app_dir(dir) {
        logger::get().warning(
            "skip_remove_dir",
            &[
                ("dir", dir.to_string_lossy().as_ref().into()),
                ("reason", "inte en appmapp".into()),
            ],
        );
        return Ok(());
    }
    schedule_remove(dir)
}

/// Raderar mappen i en egen process med omförsök, eftersom filer kan vara låsta.
fn schedule_remove(dir: &Path) -> Result<()> {
    // Ett annat öppet avinstallationsfönster skulle annars låsa sin egen fil.
    if let Err(error) = process::stop(&dir.join(UNINSTALL_EXE)) {
        logger::get().warning("stop_uninstaller_failed", &[("error", error.to_string().into())]);
    }
    // Körs vi själva inifrån mappen måste vi avslutas först, hur länge fönstret än är öppet.
    let wait_for = files::same(&process::exe_dir(), dir).then(std::process::id);
    process::powershell_detached(&delete_script(dir, wait_for))?;
    logger::get().info("delete_scheduled", &[("dir", dir.to_string_lossy().as_ref().into())]);
    Ok(())
}

fn delete_script(dir: &Path, wait_for: Option<u32>) -> String {
    let wait = wait_for.map_or(String::new(), |pid| {
        format!("Wait-Process -Id {pid} -ErrorAction SilentlyContinue;")
    });
    format!(
        "$d='{dir}';{wait}for($i=0;$i -lt 15;$i++){{\
         if((Get-ItemProperty 'HKCU:\\{key}' -ErrorAction SilentlyContinue).InstallLocation -eq $d){{break}};\
         Remove-Item -LiteralPath $d -Recurse -Force -ErrorAction SilentlyContinue;\
         if(-not(Test-Path -LiteralPath $d)){{break}};Start-Sleep 2}}",
        dir = dir.display().to_string().replace('\'', "''"),
        key = registry::UNINSTALL_KEY, // installerad på nytt under tiden? Då rörs mappen inte
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::test_dir::TempDir;

    fn validate(path: &Path) -> std::result::Result<String, String> {
        validate_dir(&path.display().to_string())
    }

    #[test]
    fn validation() {
        let temp = TempDir::new("validate");
        let dir = &temp.0;
        assert_eq!(validate_dir("  ").unwrap_err(), "Ange en mapp.");
        assert!(
            validate_dir("relativ\\mapp")
                .unwrap_err()
                .starts_with("Ange en fullständig sökväg")
        );
        assert!(
            validate(dir)
                .unwrap()
                .starts_with("Mappen är OK. Appen behöver cirka 4 MB")
        );
        assert!(
            validate(&dir.join("ny\\undermapp"))
                .unwrap()
                .starts_with("Mappen är OK.")
        );
        fs::write(dir.join("annat.txt"), "x").unwrap();
        assert!(validate(dir).unwrap_err().starts_with("Mappen innehåller andra filer."));
        assert_eq!(
            validate(&dir.join("annat.txt")).unwrap_err(),
            "Sökvägen pekar på en fil."
        );
        // En administratör får skriva där, t.ex. på byggservern.
        if !files::can_create_in(Path::new("C:\\Windows\\System32"), true) {
            assert!(
                validate_dir("C:\\Windows\\System32\\btbattery")
                    .unwrap_err()
                    .starts_with("Du saknar skrivrättighet")
            );
        }

        let rest = dir.join("rest");
        fs::create_dir_all(rest.join("logs")).unwrap();
        assert!(validate(&rest).is_err(), "en mapp med bara logs kan vara någon annans");
        fs::write(rest.join("uninstall.exe.42.old"), "x").unwrap();
        fs::write(rest.join("settings.json"), "{}").unwrap();
        assert!(validate(&rest).unwrap().starts_with("Mappen är OK."));
        fs::write(rest.join("installer.exe"), "x").unwrap();
        assert!(validate(&rest).is_err(), "en uppackad zip");

        fs::write(dir.join(APP_EXE), "x").unwrap();
        assert!(
            validate(dir).is_err(),
            "bara appen räcker inte, det kan vara en uppackad zip"
        );
        fs::write(dir.join(UNINSTALL_EXE), "x").unwrap();
        assert_eq!(validate(dir).unwrap(), "Befintlig installation hittad. Den uppdateras.");
    }

    #[test]
    fn failed_replacement_keeps_the_old_files() {
        let temp = TempDir::new("replace");
        let path = |name: &str| temp.0.join(name);
        for name in ["ny1", "ny2", "a", "b"] {
            fs::write(path(name), name).unwrap();
        }
        let copies = [(path("ny1"), path("a")), (path("ny2"), path("b"))];

        // Andra filen är öppen utan delning och går varken att byta namn på eller ersätta.
        use std::os::windows::fs::OpenOptionsExt;
        let locked = fs::OpenOptions::new().read(true).share_mode(0).open(path("b")).unwrap();
        assert!(replace_files(&copies).is_err());
        drop(locked);
        assert_eq!(fs::read(path("a")).unwrap(), b"a");
        assert_eq!(fs::read(path("b")).unwrap(), b"b");

        // Märkningen från en nedladdad zip ska inte följa med.
        fs::write(path("ny1:Zone.Identifier"), "[ZoneTransfer]\r\nZoneId=3").unwrap();
        replace_files(&copies).unwrap();
        assert_eq!(fs::read(path("a")).unwrap(), b"ny1");
        assert!(fs::read(path("a:Zone.Identifier")).is_err());
        assert_eq!(fs::read(path("b")).unwrap(), b"ny2");
        assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 4, "inga rester");
    }

    #[test]
    fn files_in_use_can_be_replaced_repeatedly() {
        let temp = TempDir::new("running");
        let target = temp.0.join(UNINSTALL_EXE);
        // Ett riktigt program som körs, som ett öppet avinstallationsfönster.
        fs::copy("C:\\Windows\\System32\\ping.exe", &target).unwrap();
        let mut running = std::process::Command::new(&target)
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut results = Vec::new();
        for content in ["ett", "två", "tre"] {
            fs::write(temp.0.join("ny"), content).unwrap();
            let result = replace_files(&[(temp.0.join("ny"), target.clone())]).map_err(|e| e.to_string());
            results.push((result, fs::read_to_string(&target).unwrap() == content));
        }
        running.kill().unwrap();
        running.wait().unwrap();
        assert_eq!(results, vec![(Ok(()), true); 3]);
        remove_leftovers_of(&target);
        assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 2, "bara ny och uninstall.exe");
    }

    #[test]
    fn delete_script_escapes_and_waits() {
        let script = delete_script(Path::new("C:\\Jespers' app"), Some(42));
        assert!(script.starts_with("$d='C:\\Jespers'' app';Wait-Process -Id 42 "));
        assert!(!delete_script(Path::new("C:\\x"), None).contains("Wait-Process"));
    }
}
