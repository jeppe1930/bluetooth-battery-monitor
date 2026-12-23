//! Ikonen i aktivitetsfältet.
//!
//! Arbetstråden läser enheterna och skickar färdiga uppdateringar till fönstertråden, som äger ikon och meny.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject, HGDIOBJ};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFY_ICON_DATA_FLAGS,
    NOTIFY_ICON_MESSAGE, NOTIFYICONDATAW, Shell_NotifyIconW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR, w};

use super::autostart::Autostart;
use super::badge::{Badge, create_bitmap};
use super::screens::{self, Bar};
use super::settings::Settings;
use super::{Result, ble, dark, logger, register_class, update};
use crate::logic::lang::{self, Lang};
use crate::logic::low_battery::{self, LowBattery, THRESHOLDS};
use crate::logic::record::Log;
use crate::logic::screens::{Choice, Screen, labels};
use crate::logic::{Reading, Status, icon, lowest, text};

/// Installern hittar en körande app via fönsterklassen.
pub const WINDOW_CLASS: PCWSTR = w!("BluetoothBatteryMonitorTray");
const REFRESH: Duration = Duration::from_secs(60);
const WM_TRAY: u32 = WM_APP + 1;
const WM_UPDATE: u32 = WM_APP + 2;
const ID_REFRESH: usize = 1;
const ID_QUIT: usize = 2;
const ID_BLUETOOTH_SETTINGS: usize = 3;
const ID_NEW_VERSION: usize = 4;
const ID_UPDATE_CHECK: usize = 5;
const ID_LANGUAGE: usize = 6;
const ID_AUTOSTART: usize = 7;
const ID_ALL_SCREENS: usize = 200;
/// Plus skärmens plats i listan.
const ID_SCREEN: usize = 201;
/// Plus gränsen i procent.
const ID_THRESHOLD: usize = 100;

/// Varför arbetstråden ska göra något innan nästa ordinarie läsning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wake {
    User,
    Radio,
    /// Kräver ingen ny läsning.
    Settings,
    /// Enheternas namn kan vara översatta, så de läses på nytt, men utan att radion skannar.
    Language,
}

/// Inställningarna som arbetstråden också behöver.
struct Shared {
    threshold: AtomicU8,
    english: AtomicBool,
}

impl Shared {
    fn new(settings: &Settings) -> Self {
        Self {
            threshold: AtomicU8::new(settings.threshold()),
            english: AtomicBool::new(settings.language() == Lang::English),
        }
    }

    fn language(&self) -> Lang {
        if self.english.load(Ordering::Relaxed) {
            Lang::English
        } else {
            Lang::Swedish
        }
    }
}

/// Låter läsningen av enheter be om en ny läsning från en annan tråd.
#[derive(Clone)]
pub struct Waker(Sender<Wake>);

impl Waker {
    pub fn radio_changed(&self) {
        let _ = self.0.send(Wake::Radio);
    }
}

/// Hur ofta det kontrolleras om ett dygn har gått, och hur snart ett misslyckat försök görs om.
const UPDATE_INTERVAL: Duration = Duration::from_secs(60 * 60);
/// Hur ofta skärmarna läses om ingenting har hänt. Klockan blir bredare när Windows visar en symbol bredvid den.
const SCREENS_INTERVAL: Duration = Duration::from_secs(15);
/// Efter en ändring dröjer det innan alla aktivitetsfält finns, så då läses de några gånger tätt.
const SCREENS_RETRY: Duration = Duration::from_secs(1);
const SCREENS_RETRIES: u32 = 6;
/// Hur ofta nivåerna på aktivitetsfälten kontrollerar att de syns.
const FOLLOW_MS: u32 = 500;
const TIMER_FOLLOW: usize = 1;
/// Klick på en notis (NIN_BALLOONUSERCLICK).
const NOTE_CLICKED: u32 = WM_USER + 5;

/// Hur appen letar efter nya versioner.
pub struct UpdateCheck {
    /// Väntan efter start, så att inloggningen inte störs.
    pub delay: Duration,
    /// Taggen för den senaste versionen. Anropas på en egen tråd.
    pub latest: Box<dyn FnMut() -> Result<Option<String>> + Send>,
}

enum Message {
    Reading(Update),
    NewVersion(String),
    Screens(Vec<Bar>),
}

/// Allt som fönstertråden behöver efter en läsning.
struct Update {
    level: Option<u8>,
    red_limit: u8,
    status: Status,
    tooltip: String,
    menu: Vec<String>,
    /// (enhet, notistext)
    notes: Vec<(String, String)>,
}

/// Fönstertrådens tillstånd. Inget lån får vara aktivt under ett anrop som kan pumpa meddelanden
/// (meny, Shell_NotifyIcon), eftersom fönsterproceduren då kan anropas på nytt.
struct Tray {
    window: HWND,
    taskbar_created: u32,
    icon: Cell<HICON>,
    tooltip: RefCell<String>,
    menu: RefCell<Vec<String>>,
    messages: Receiver<Message>,
    waker: Waker,
    status: Cell<Status>,
    settings: Settings,
    autostart: Autostart,
    shared: Arc<Shared>,
    new_version: RefCell<Option<String>>,
    /// Om den senaste notisen gällde en ny version, så att ett klick på den öppnar nedladdningen.
    update_note: Cell<bool>,
    menu_open: Cell<bool>,
    bars: RefCell<Vec<Bar>>,
    badges: RefCell<Vec<Badge>>,
    /// Nivån och gränsen för rött, som i ikonen.
    level: Cell<(Option<u8>, u8)>,
    /// Ber om en ny läsning av skärmarna.
    screens_changed: Sender<()>,
}

thread_local! {
    static TRAY: RefCell<Option<&'static Tray>> = const { RefCell::new(None) };
}

/// Kör tills användaren väljer "Avsluta". `source` läser enheterna och anropas på en egen tråd. Dess andra
/// argument är sant när användaren bett om en uppdatering eller när Bluetooth slagits av eller på.
pub fn run(
    settings: Settings,
    autostart: Autostart,
    mut updates: UpdateCheck,
    source: impl FnMut(&Waker, bool) -> Result<Reading> + Send + 'static,
) -> Result<()> {
    dark::use_for_app();
    let log = logger::get();
    log.info(
        "app_start",
        &[("refresh_seconds", REFRESH.as_secs().to_owned().cast_signed().into())],
    );

    let (message_tx, messages) = mpsc::channel();
    let (wake_tx, wakes) = mpsc::channel();
    let waker = Waker(wake_tx);
    let (screens_changed, changes) = mpsc::channel();
    screens::use_real_pixels();
    // Lever lika länge som processen, så att fönsterproceduren kan hålla en referens.
    let tray: &'static Tray = Box::leak(Box::new(Tray::new(
        settings.clone(),
        autostart,
        messages,
        waker.clone(),
        screens_changed,
    )?));
    let window = tray.window;
    TRAY.set(Some(tray));
    // SAFETY: fönstret är vårt. Behövs för att få meddelandet även om appen körs med högre behörighet.
    let _ = unsafe { ChangeWindowMessageFilterEx(window, tray.taskbar_created, MSGFLT_ALLOW, None) };
    tray.show();

    // HWND får inte flyttas mellan trådar som typ, men PostMessage får anropas från vilken tråd som helst.
    let target = window.0 as usize;
    let shared = Arc::clone(&tray.shared);
    let reading_tx = message_tx.clone();
    thread::Builder::new().name("poller".into()).spawn(move || {
        poll(source, &wakes, &waker, &shared, |update| {
            post(&reading_tx, target, Message::Reading(update));
        });
    })?;
    let screens_tx = message_tx.clone();
    thread::Builder::new().name("screens".into()).spawn(move || {
        ble::init_thread();
        screens::use_real_pixels();
        watch_screens(&changes, |bars| post(&screens_tx, target, Message::Screens(bars)));
    })?;
    // SAFETY: funktionen är vanlig, och körs på den här tråden av meddelandeloopen. Haken försvinner med tråden.
    unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(foreground_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };
    thread::Builder::new().name("updates".into()).spawn(move || {
        ble::init_thread();
        thread::sleep(updates.delay);
        loop {
            if let Some(version) = update::check(&settings, &mut updates.latest) {
                post(&message_tx, target, Message::NewVersion(version));
            }
            thread::sleep(UPDATE_INTERVAL);
        }
    })?;

    let mut message = MSG::default();
    // SAFETY: standardloop för meddelanden på tråden som äger fönstret. Fel (-1) avslutar loopen.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    tray.notify_icon(NIM_DELETE, NOTIFY_ICON_DATA_FLAGS(0), |_| {});
    log.info("app_stop", &[]);
    Ok(()) // arbetstråden inväntas inte; den kan vara mitt i en skanning
}

fn watch_screens(changes: &Receiver<()>, mut publish: impl FnMut(Vec<Bar>)) {
    let mut last = Vec::new();
    let mut retries = SCREENS_RETRIES;
    loop {
        let bars = screens::read();
        if bars != last {
            last.clone_from(&bars);
            publish(bars);
        }
        let wait = if retries > 0 { SCREENS_RETRY } else { SCREENS_INTERVAL };
        retries = match changes.recv_timeout(wait) {
            Ok(()) => {
                changes.try_iter().for_each(drop);
                SCREENS_RETRIES
            }
            Err(RecvTimeoutError::Timeout) => retries.saturating_sub(1),
            Err(RecvTimeoutError::Disconnected) => return,
        };
    }
}

extern "system" fn foreground_changed(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    if let Some(tray) = TRAY.with_borrow(|t| *t) {
        tray.follow_bars();
    }
}

/// Lämnar över till fönstertråden.
fn post(sender: &Sender<Message>, window: usize, message: Message) {
    if sender.send(message).is_ok() {
        // SAFETY: ett ogiltigt fönster ger bara ett fel.
        let _ = unsafe { PostMessageW(Some(HWND(window as *mut c_void)), WM_UPDATE, WPARAM(0), LPARAM(0)) };
    }
}

fn poll(
    mut source: impl FnMut(&Waker, bool) -> Result<Reading>,
    wakes: &Receiver<Wake>,
    waker: &Waker,
    shared: &Shared,
    mut publish: impl FnMut(Update),
) {
    let log = logger::get();
    let mut low = LowBattery::default();
    let mut latest = Reading::default();
    let (mut read, mut force) = (true, false);
    loop {
        lang::set(shared.language());
        if read {
            match source(waker, force) {
                Ok(reading) => {
                    latest = reading;
                    log_reading(&latest);
                }
                Err(error) => {
                    log.error("refresh_failed", &[("error", error.to_string().into())]);
                    latest.status = Status::ReadFailed; // de senaste nivåerna visas fortfarande
                }
            }
        }
        publish(summarize(&latest, &mut low, shared.threshold.load(Ordering::Relaxed)));
        (read, force) = match wakes.recv_timeout(REFRESH) {
            Ok(first) => {
                // Flera klick ger en uppdatering.
                let all: Vec<Wake> = std::iter::once(first).chain(wakes.try_iter()).collect();
                let force = all.iter().any(|w| matches!(w, Wake::User | Wake::Radio));
                (force || all.contains(&Wake::Language), force)
            }
            Err(RecvTimeoutError::Timeout) => (true, false),
            Err(RecvTimeoutError::Disconnected) => return,
        };
    }
}

fn log_reading(reading: &Reading) {
    let devices = &reading.devices;
    logger::get().info(
        "refresh_done",
        &[
            ("devices", devices.len().into()),
            (
                "with_battery",
                devices.iter().filter(|d| d.battery.is_some()).count().into(),
            ),
            ("lowest", lowest(devices).into()),
            ("bluetooth", format!("{:?}", reading.status).into()),
        ],
    );
}

fn summarize(reading: &Reading, low: &mut LowBattery, threshold: u8) -> Update {
    let notes = low
        .update(&reading.devices, threshold)
        .into_iter()
        .map(|(device, battery)| {
            logger::get().warning(
                "low_battery",
                &[("device", device.name.as_str().into()), ("battery", battery.into())],
            );
            (device.name.clone(), text::low_battery(&device.name, battery))
        })
        .collect();
    Update {
        level: lowest(&reading.devices),
        red_limit: low_battery::red_limit(threshold),
        status: reading.status,
        tooltip: text::tooltip(reading),
        menu: text::menu_lines(reading),
        notes,
    }
}

impl Tray {
    fn new(
        settings: Settings,
        autostart: Autostart,
        messages: Receiver<Message>,
        waker: Waker,
        screens_changed: Sender<()>,
    ) -> Result<Self> {
        let shared = Shared::new(&settings);
        lang::set(shared.language());
        let threshold = shared.threshold.load(Ordering::Relaxed);
        Ok(Self {
            window: create_window()?,
            // SAFETY: strängen är statisk.
            taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
            icon: Cell::new(create_icon(None, low_battery::red_limit(threshold))?),
            tooltip: RefCell::new("Bluetooth Battery Monitor".into()),
            menu: RefCell::new(text::menu_lines(&Reading::default())),
            messages,
            waker,
            status: Cell::default(),
            new_version: RefCell::new(update::known(&settings)),
            update_note: Cell::default(),
            settings,
            autostart,
            shared: Arc::new(shared),
            menu_open: Cell::default(),
            bars: RefCell::default(),
            badges: RefCell::default(),
            level: Cell::new((None, low_battery::red_limit(threshold))),
            screens_changed,
        })
    }

    fn notify_icon(
        &self,
        action: NOTIFY_ICON_MESSAGE,
        flags: NOTIFY_ICON_DATA_FLAGS,
        fill: impl FnOnce(&mut NOTIFYICONDATAW),
    ) -> bool {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uFlags: flags,
            ..Default::default()
        };
        fill(&mut data);
        // SAFETY: strukturen är komplett och dess strängar är nollavslutade.
        unsafe { Shell_NotifyIconW(action, &data) }.as_bool()
    }

    fn show(&self) {
        let tip = text::fixed_utf16(&self.tooltip.borrow());
        // Misslyckas om Utforskaren inte startat än. Då kommer TaskbarCreated senare.
        self.notify_icon(NIM_ADD, NIF_MESSAGE | NIF_ICON | NIF_TIP, |data| {
            data.uCallbackMessage = WM_TRAY;
            data.hIcon = self.icon.get();
            data.szTip = tip;
        });
    }

    fn hide(&self) {
        self.notify_icon(NIM_DELETE, NOTIFY_ICON_DATA_FLAGS(0), |_| {});
    }

    fn apply(&self, update: Update) {
        let log = logger::get();
        match create_icon(update.level, update.red_limit) {
            Ok(icon) => {
                let old = self.icon.replace(icon);
                self.notify_icon(NIM_MODIFY, NIF_ICON, |data| data.hIcon = icon);
                // SAFETY: den gamla ikonen skapades av oss och används inte längre.
                let _ = unsafe { DestroyIcon(old) };
            }
            Err(error) => log.error("icon_failed", &[("error", error.to_string().into())]),
        }
        let tip = text::fixed_utf16(&update.tooltip);
        self.tooltip.replace(update.tooltip);
        self.notify_icon(NIM_MODIFY, NIF_TIP, |data| data.szTip = tip);
        self.menu.replace(update.menu);
        self.level.set((update.level, update.red_limit));
        self.update_badges();
        self.status.set(update.status);

        for (device, message) in update.notes {
            self.update_note.set(false);
            if !self.notify(text::low_battery_title(), &message) {
                log.error("notify_failed", &[("device", device.into())]);
            }
        }
    }

    /// Skapar nivåerna på de valda skärmarnas aktivitetsfält.
    fn show_on_screens(&self) {
        let chosen = self.settings.show_on().shown_on(&self.screens());
        let bars = self.bars.borrow().clone();
        let new = bars
            .into_iter()
            .zip(chosen)
            .filter(|(bar, chosen)| *chosen && !bar.has_icon)
            .filter_map(|(bar, _)| match Badge::new(bar, self.window, WM_TRAY) {
                Ok(badge) => Some(badge),
                Err(error) => {
                    logger::get().error("badge_failed", &[("error", error.to_string().into())]);
                    None
                }
            })
            .collect::<Vec<_>>();
        // SAFETY: fönstret är vårt.
        unsafe {
            if new.is_empty() {
                let _ = KillTimer(Some(self.window), TIMER_FOLLOW);
            } else {
                SetTimer(Some(self.window), TIMER_FOLLOW, FOLLOW_MS, None);
            }
        }
        drop(self.badges.replace(new));
        self.update_badges();
        self.follow_bars();
    }

    fn screens(&self) -> Vec<Screen> {
        self.bars.borrow().iter().map(|bar| bar.screen.clone()).collect()
    }

    fn update_badges(&self) {
        let (level, red_limit) = self.level.get();
        for badge in &*self.badges.borrow() {
            badge.set(level, red_limit, &self.tooltip.borrow());
        }
    }

    fn follow_bars(&self) {
        // Körs igen om en halv sekund, så det gör inget om listan är upptagen.
        let Ok(badges) = self.badges.try_borrow() else { return };
        let missing = badges.iter().filter(|badge| !badge.follow()).count();
        if missing > 0 {
            let _ = self.screens_changed.send(());
        }
    }

    fn choose_screens(&self, choice: &Choice) {
        let log = logger::get();
        log.info("screens_changed", &[("all", (*choice == Choice::All).into())]);
        if let Err(error) = self.settings.set_show_on(choice) {
            log.error("settings_save_failed", &[("error", error.to_string().into())]);
        }
        self.show_on_screens();
    }

    fn notify(&self, title: &str, message: &str) -> bool {
        self.notify_icon(NIM_MODIFY, NIF_INFO, |data| {
            data.szInfo = text::fixed_utf16(message);
            data.szInfoTitle = text::fixed_utf16(title);
        })
    }

    /// Visar den nya versionen i menyn, och en notis första gången.
    fn show_new_version(&self, version: String) {
        let notified = self.settings.notified_version().as_deref() == Some(&*version);
        if !notified && self.notify(text::update_title(), &text::update_available(&version)) {
            self.update_note.set(true);
            if let Err(error) = self.settings.set_notified_version(&version) {
                logger::get().error("settings_save_failed", &[("error", error.to_string().into())]);
            }
        }
        self.new_version.replace(Some(version));
    }

    fn build_menu(&self) -> Result<Menu> {
        let lines = self.menu.borrow().clone();
        let menu = Menu::new()?;
        for line in &lines {
            menu.add(line, 0, false)?;
        }
        if matches!(self.status.get(), Status::Off | Status::NoAdapter) {
            menu.add(text::menu_bluetooth_settings(), ID_BLUETOOTH_SETTINGS, true)?;
        }
        menu.add_separator()?;
        let update_check = self.settings.update_check();
        if update_check && let Some(version) = &*self.new_version.borrow() {
            menu.add(&text::menu_new_version(version), ID_NEW_VERSION, true)?;
        }
        let current = self.shared.threshold.load(Ordering::Relaxed);
        let thresholds = Menu::new()?;
        for percent in THRESHOLDS {
            let id = ID_THRESHOLD + usize::from(percent);
            thresholds.add_choice(&text::threshold(percent), id, MFT_RADIOCHECK, percent == current)?;
        }
        menu.add_submenu(text::menu_threshold(), thresholds)?;
        let screens = self.screens();
        if screens.len() > 1 {
            let choice = self.settings.show_on();
            let all = choice == Choice::All;
            let submenu = Menu::new()?;
            submenu.add_choice(text::menu_all_screens(), ID_ALL_SCREENS, MFT_RADIOCHECK, all)?;
            for (i, (label, shown)) in labels(&screens).iter().zip(choice.shown_on(&screens)).enumerate() {
                let label = label.replace('&', "&&");
                submenu.add_choice(&label, ID_SCREEN + i, MFT_RADIOCHECK, shown && !all)?;
            }
            menu.add_submenu(text::menu_show_on(), submenu)?;
        }
        menu.add_choice(text::menu_autostart(), ID_AUTOSTART, MFT_STRING, self.autostart.is_on())?;
        menu.add_choice(text::menu_update_check(), ID_UPDATE_CHECK, MFT_STRING, update_check)?;
        menu.add(text::menu_language(), ID_LANGUAGE, true)?;
        menu.add(text::menu_refresh(), ID_REFRESH, true)?;
        menu.add(text::menu_quit(), ID_QUIT, true)?;
        Ok(menu)
    }

    fn open_menu(&self) -> Result<()> {
        // Menyn pumpar meddelanden, så ett nytt klick kan komma medan den är öppen.
        if self.menu_open.replace(true) {
            return Ok(());
        }
        let chosen = self.choose_from_menu();
        self.menu_open.set(false);
        self.command(chosen?);
        Ok(())
    }

    fn choose_from_menu(&self) -> Result<usize> {
        let menu = self.build_menu()?;

        let mut point = POINT::default();
        // SAFETY: fönstret och menyn är våra och lever under anropen. Fönstret måste ligga överst,
        // annars stängs inte menyn när användaren klickar utanför.
        let chosen = unsafe {
            let _ = SetForegroundWindow(self.window);
            GetCursorPos(&mut point)?;
            let flags = TPM_RIGHTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD;
            TrackPopupMenuEx(menu.0, flags.0, point.x, point.y, self.window, None).0
        };
        Ok(usize::try_from(chosen).unwrap_or(0))
    }

    fn command(&self, id: usize) {
        let log = logger::get();
        match id {
            ID_REFRESH => {
                log.info("manual_refresh", &[]);
                let _ = self.waker.0.send(Wake::User);
            }
            ID_QUIT => {
                log.info("quit_requested", &[]);
                // SAFETY: körs på fönstertråden.
                unsafe { PostQuitMessage(0) };
            }
            ID_BLUETOOTH_SETTINGS => open("ms-settings:bluetooth"),
            ID_NEW_VERSION => open_download(),
            ID_LANGUAGE => {
                let language = lang::get().other();
                log.info("language_changed", &[("language", language.code().into())]);
                if let Err(error) = self.settings.set_language(language) {
                    log.error("settings_save_failed", &[("error", error.to_string().into())]);
                }
                lang::set(language);
                self.shared.english.store(language == Lang::English, Ordering::Relaxed);
                let _ = self.waker.0.send(Wake::Language);
            }
            ID_ALL_SCREENS => self.choose_screens(&Choice::All),
            id if id >= ID_SCREEN => {
                if let Some(screen) = self.screens().get(id - ID_SCREEN) {
                    self.choose_screens(&Choice::One(screen.id.clone()));
                }
            }
            ID_AUTOSTART => {
                let on = !self.autostart.is_on();
                log.info("autostart_changed", &[("on", on.into())]);
                let result = if on {
                    self.autostart.turn_on()
                } else {
                    self.autostart.turn_off()
                };
                if let Err(error) = result {
                    log.error("autostart_failed", &[("error", error.to_string().into())]);
                }
            }
            ID_UPDATE_CHECK => {
                let on = !self.settings.update_check();
                log.info("update_check_changed", &[("on", on.into())]);
                if let Err(error) = self.settings.set_update_check(on) {
                    log.error("settings_save_failed", &[("error", error.to_string().into())]);
                }
            }
            _ => {
                let chosen = THRESHOLDS.iter().find(|&&t| ID_THRESHOLD + usize::from(t) == id);
                if let Some(&percent) = chosen {
                    self.set_threshold(percent);
                }
            }
        }
    }

    fn set_threshold(&self, percent: u8) {
        let log = logger::get();
        log.info("threshold_changed", &[("percent", percent.into())]);
        if let Err(error) = self.settings.set_threshold(percent) {
            log.error("settings_save_failed", &[("error", error.to_string().into())]);
        }
        self.shared.threshold.store(percent, Ordering::Relaxed);
        let _ = self.waker.0.send(Wake::Settings);
    }
}

fn open(address: &str) {
    // SAFETY: strängarna lever under anropet.
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(address), None, None, SW_SHOWNORMAL) };
}

fn open_download() {
    open(&format!("https://github.com/{}/releases/latest", update::REPOSITORY));
}

extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Referensen kopieras ut, så inget lån är aktivt medan meddelandet hanteras.
    if let Some(tray) = TRAY.with_borrow(|t| *t) {
        match message {
            WM_TRAY if lparam.0 as u32 == NOTE_CLICKED => {
                if tray.update_note.get() {
                    open_download();
                }
                return LRESULT(0);
            }
            WM_TRAY => {
                if matches!(lparam.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP)
                    && let Err(error) = tray.open_menu()
                {
                    logger::get().error("menu_failed", &[("error", error.to_string().into())]);
                }
                return LRESULT(0);
            }
            WM_UPDATE => {
                while let Ok(message) = tray.messages.try_recv() {
                    match message {
                        Message::Reading(update) => tray.apply(update),
                        Message::NewVersion(version) => tray.show_new_version(version),
                        Message::Screens(bars) => {
                            tray.bars.replace(bars);
                            tray.show_on_screens();
                        }
                    }
                }
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_FOLLOW => {
                tray.follow_bars();
                return LRESULT(0);
            }
            WM_CLOSE => {
                // SAFETY: körs på fönstertråden.
                unsafe { PostQuitMessage(0) };
                return LRESULT(0);
            }
            // Läggs till på nytt så att ikonen inte blir suddig i den nya upplösningen.
            WM_DISPLAYCHANGE => {
                tray.hide();
                tray.show();
                let _ = tray.screens_changed.send(());
                return LRESULT(0);
            }
            m if m == tray.taskbar_created => {
                tray.show();
                let _ = tray.screens_changed.send(());
                return LRESULT(0);
            }
            _ => {}
        }
    }
    // SAFETY: argumenten kommer direkt från Windows.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// Ett osynligt toppfönster. Ett rent meddelandefönster får inte TaskbarCreated.
fn create_window() -> Result<HWND> {
    // SAFETY: klassen och namnen är giltiga under anropen, och fönsterproceduren är en vanlig funktion.
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: WINDOW_CLASS,
            ..Default::default()
        };
        register_class(&class)?;
        Ok(CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class.lpszClassName,
            None,
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?)
    }
}

struct Menu(HMENU);

impl Menu {
    fn new() -> Result<Self> {
        // SAFETY: menyn förstörs i Drop.
        Ok(Self(unsafe { CreatePopupMenu() }?))
    }

    fn insert(&self, item: MENUITEMINFOW) -> Result<()> {
        // SAFETY: `item` och dess text lever under anropet, som kopierar dem. Positionen u32::MAX lägger sist.
        Ok(unsafe { InsertMenuItemW(self.0, u32::MAX, true, &item) }?)
    }

    fn add(&self, label: &str, id: usize, enabled: bool) -> Result<()> {
        let label = HSTRING::from(label);
        self.insert(MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_ID | MIIM_STRING | MIIM_STATE,
            fState: if enabled { MFS_ENABLED } else { MFS_DISABLED },
            wID: id as u32,
            dwTypeData: PWSTR(label.as_ptr().cast_mut()),
            ..Default::default()
        })
    }

    /// En rad som kan vara markerad, med en bock (MFT_STRING) eller punkt (MFT_RADIOCHECK).
    fn add_choice(&self, label: &str, id: usize, kind: MENU_ITEM_TYPE, chosen: bool) -> Result<()> {
        let label = HSTRING::from(label);
        self.insert(MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_ID | MIIM_STRING | MIIM_STATE | MIIM_FTYPE,
            fType: kind,
            fState: if chosen { MFS_CHECKED } else { MFS_ENABLED },
            wID: id as u32,
            dwTypeData: PWSTR(label.as_ptr().cast_mut()),
            ..Default::default()
        })
    }

    fn add_submenu(&self, label: &str, submenu: Menu) -> Result<()> {
        let label = HSTRING::from(label);
        self.insert(MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_STRING | MIIM_SUBMENU,
            hSubMenu: submenu.0,
            dwTypeData: PWSTR(label.as_ptr().cast_mut()),
            ..Default::default()
        })?;
        std::mem::forget(submenu); // förstörs nu tillsammans med den här menyn
        Ok(())
    }

    fn add_separator(&self) -> Result<()> {
        self.insert(MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE,
            fType: MFT_SEPARATOR,
            ..Default::default()
        })
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: menyn är vår och används inte längre.
        let _ = unsafe { DestroyMenu(self.0) };
    }
}

fn create_icon(level: Option<u8>, red_limit: u8) -> Result<HICON> {
    // SAFETY: anropet saknar förkrav.
    let size = usize::try_from(unsafe { GetSystemMetrics(SM_CXICON) }).unwrap_or(32);
    let image = icon::draw_scaled(level, red_limit, size);
    let side = image.size as i32;
    let pixels: Vec<[u8; 4]> = image
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[r, g, b, a]| [b, g, r, a])
        .collect();
    // SAFETY: CreateIconIndirect kopierar bitmapparna, så de kan frigöras direkt efteråt.
    unsafe {
        let color = create_bitmap(side, side, &pixels)?;
        let mask_bits = vec![0u8; image.size.div_ceil(16) * 2 * image.size];
        let mask = CreateBitmap(side, side, 1, 1, Some(mask_bits.as_ptr().cast()));
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: BOOL(1),
            hbmMask: mask,
            hbmColor: color,
            ..Default::default()
        });
        let _ = DeleteObject(HGDIOBJ(color.0));
        let _ = DeleteObject(HGDIOBJ(mask.0));
        Ok(icon?)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use windows::Win32::System::Threading::GetCurrentProcessId;

    use super::*;
    use crate::logic::Device;
    use crate::win::test_dir::TempDir;

    fn autostart(name: &str) -> (String, Autostart) {
        let key = format!("Software\\BluetoothBatteryMonitor-test-{name}-{}", std::process::id());
        let autostart = Autostart::at(&key, std::path::Path::new("C:\\app.exe"));
        (key, autostart)
    }

    /// Radernas text och om de är markerade. Undermenyns rader är indragna, avskiljare tomma.
    fn rows(menu: HMENU, indent: &str) -> Vec<String> {
        let mut out = Vec::new();
        // SAFETY: menyn lever under anropen, och bufferten följer med som slice.
        unsafe {
            for i in 0..GetMenuItemCount(Some(menu)) {
                let mut buffer = [0; 200];
                let length = GetMenuStringW(menu, i as u32, Some(&mut buffer), MF_BYPOSITION) as usize;
                let text = String::from_utf16_lossy(&buffer[..length]);
                let submenu = GetSubMenu(menu, i);
                let state = if submenu.is_invalid() {
                    GetMenuState(menu, i as u32, MF_BYPOSITION)
                } else {
                    0
                };
                let mark = if state & MF_CHECKED.0 != 0 { " (vald)" } else { "" };
                out.push(format!("{indent}{text}{mark}"));
                if !submenu.is_invalid() {
                    out.extend(rows(submenu, "  "));
                }
            }
        }
        out
    }

    #[test]
    fn menu_shows_status_and_saves_the_threshold() {
        let temp = TempDir::new("menu");
        let settings = Settings::in_dir(&temp.0);
        let (key, autostart) = autostart("menu");
        let (_messages, messages) = mpsc::channel();
        let (waker, wakes) = mpsc::channel();
        let tray = Tray::new(settings.clone(), autostart, messages, Waker(waker), mpsc::channel().0).unwrap();
        let off = Reading {
            status: Status::Off,
            devices: Vec::new(),
        };
        tray.apply(summarize(&off, &mut LowBattery::default(), 20));
        let expected = |chosen: &str| {
            let mut rows = vec![
                "Bluetooth är avstängt",
                text::menu_bluetooth_settings(),
                "",
                "Varna vid",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
            for choice in ["Av", "10 %", "15 %", "20 %", "30 %"] {
                let mark = if choice == chosen { " (vald)" } else { "" };
                rows.push(format!("  {choice}{mark}"));
            }
            let update_check = "Sök efter uppdateringar (vald)";
            rows.extend(["Starta med Windows", update_check, "English", "Uppdatera nu", "Avsluta"].map(str::to_owned));
            rows
        };
        assert_eq!(rows(tray.build_menu().unwrap().0, ""), expected("20 %"));

        tray.command(ID_THRESHOLD + 30);
        assert_eq!(settings.threshold(), 30);
        assert_eq!(wakes.try_recv(), Ok(Wake::Settings));
        assert_eq!(rows(tray.build_menu().unwrap().0, ""), expected("30 %"));

        // Redan meddelad, så att testet inte visar en notis.
        settings.set_notified_version("99.0.0").unwrap();
        tray.show_new_version("99.0.0".into());
        let menu = || rows(tray.build_menu().unwrap().0, "");
        assert!(!tray.update_note.get());
        assert!(menu().contains(&"Ny version 99.0.0 – hämta".to_owned()));
        tray.command(ID_UPDATE_CHECK);
        assert!(!settings.update_check());
        assert!(menu().contains(&text::menu_update_check().to_owned()));
        assert!(!menu().iter().any(|row| row.starts_with("Ny version")));

        assert!(!menu().contains(&"Visa på".to_owned()), "bara en skärm");
        tray.bars.replace(vec![Bar::fake("a", true), Bar::fake("b", false)]);
        let screens = || {
            let rows = menu();
            let start = rows.iter().position(|row| row == "Visa på").unwrap();
            rows[start + 1..start + 4].to_vec()
        };
        let (all, first, second) = ("  Alla skärmar", "  Skärm && a (huvudskärm)", "  Skärm && b");
        let chosen = |row: &str| format!("{row} (vald)");
        assert_eq!(screens(), [all, &chosen(first), second]);
        tray.command(ID_SCREEN + 1);
        assert_eq!(settings.show_on(), Choice::One("b".into()));
        assert_eq!(screens(), [all, first, &chosen(second)]);
        assert_eq!(tray.badges.borrow().len(), 1);
        tray.bars.borrow_mut().pop();
        tray.show_on_screens();
        assert_eq!(
            tray.badges.borrow().len(),
            1,
            "huvudskärmen tills den valda är tillbaka"
        );
        tray.bars.borrow_mut().push(Bar::fake("b", false));
        tray.command(ID_ALL_SCREENS);
        assert_eq!(settings.show_on(), Choice::All);
        assert_eq!(screens(), [&chosen(all), first, second]);
        assert_eq!(tray.badges.borrow().len(), 2);
        tray.bars.borrow_mut().clear();
        tray.show_on_screens();
        assert!(tray.badges.borrow().is_empty());

        for on in [true, false, true] {
            tray.command(ID_AUTOSTART);
            assert_eq!(tray.autostart.is_on(), on);
        }
        assert!(menu().contains(&"Starta med Windows (vald)".to_owned()));

        tray.command(ID_LANGUAGE);
        assert_eq!(settings.language(), Lang::English);
        assert_eq!(wakes.try_recv(), Ok(Wake::Language));
        tray.apply(summarize(&off, &mut LowBattery::default(), 20));
        let english = [
            "Bluetooth is off",
            "Open Bluetooth settings",
            "",
            "Notify at",
            "  Off",
            "  10%",
            "  15%",
            "  20%",
            "  30% (vald)",
            "Start with Windows (vald)",
            "Check for updates",
            "Svenska",
            "Refresh now",
            "Quit",
        ];
        assert_eq!(menu(), english);
        assert_eq!(Shared::new(&settings).language(), Lang::English, "minns valet");
        windows_registry::CURRENT_USER.remove_tree(&key).unwrap();
        // SAFETY: fönstret skapades på den här tråden.
        unsafe { DestroyWindow(tray.window) }.unwrap();
    }

    #[test]
    fn failed_read_keeps_levels_and_settings_do_not_read_again() {
        let (sender, wakes) = mpsc::channel();
        let waker = Waker(sender);
        let shared = Shared {
            threshold: AtomicU8::new(20),
            english: AtomicBool::new(false),
        };
        let mut reads = Vec::new();
        let mut updates = Vec::new();
        let source = |_: &Waker, force| {
            reads.push(force);
            match reads.len() {
                1 => Ok(Reading {
                    status: Status::Ready,
                    devices: vec![Device::new("A", "Mus", Some(25))],
                }),
                _ => Err("fel".into()),
            }
        };
        let stop = std::panic::AssertUnwindSafe(|| {
            poll(source, &wakes, &waker, &shared, |update| {
                updates.push((update.tooltip, update.notes.len()));
                match updates.len() {
                    1 => waker.radio_changed(),
                    2 => {
                        shared.threshold.store(30, Ordering::Relaxed);
                        waker.0.send(Wake::Settings).unwrap();
                    }
                    3 => {
                        shared.english.store(true, Ordering::Relaxed);
                        waker.0.send(Wake::Language).unwrap();
                    }
                    _ => std::panic::resume_unwind(Box::new(())),
                }
            });
        });
        assert!(std::panic::catch_unwind(stop).is_err());
        assert_eq!(
            reads,
            [false, true, false],
            "språkbytet läser om utan att tvinga en skanning"
        );
        let failed = "Enheterna kunde inte läsas\nMus: 25 %";
        let english = "Could not read the devices\nMus: 25%";
        let expected = [("Mus: 25 %", 0), (failed, 0), (failed, 1), (english, 0)];
        assert_eq!(updates, expected.map(|(tooltip, notes)| (tooltip.to_owned(), notes)));
    }

    /// Hela kedjan med en riktig ikon, som syns en kort stund.
    #[test]
    fn runs_until_closed() {
        let (read_tx, read_rx) = mpsc::channel();
        let app = thread::spawn(move || {
            let source = move |_: &Waker, force| {
                read_tx.send(force).unwrap();
                Ok(Reading {
                    status: Status::Ready,
                    devices: vec![Device::new("A", "Test", Some(80))],
                })
            };
            let updates = UpdateCheck {
                delay: Duration::from_secs(60),
                latest: Box::new(|| Ok(None)),
            };
            let temp = TempDir::new("run");
            run(Settings::in_dir(&temp.0), autostart("run").1, updates, source).map_err(|e| e.to_string())
        });
        assert!(!read_rx.recv_timeout(Duration::from_secs(10)).unwrap());

        let deadline = Instant::now() + Duration::from_secs(10);
        let id = {
            use std::os::windows::io::AsRawHandle;
            use windows::Win32::System::Threading::GetThreadId;
            // SAFETY: tråden lever, den inväntas längre ned.
            unsafe { GetThreadId(windows::Win32::Foundation::HANDLE(app.as_raw_handle())) }
        };
        while !app.is_finished() && Instant::now() < deadline {
            let mut window = None;
            // SAFETY: sökningen har inga förkrav, och utparametrar behövs inte.
            unsafe {
                while let Ok(found) = FindWindowExW(None, window, WINDOW_CLASS, None) {
                    window = Some(found);
                    let mut process = 0;
                    if GetWindowThreadProcessId(found, Some(&mut process)) == id && process == GetCurrentProcessId() {
                        let _ = PostMessageW(Some(found), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
            }
            thread::sleep(Duration::from_millis(50));
        }
        assert!(app.is_finished(), "avslutades inte");
        assert_eq!(app.join().unwrap(), Ok(()));
    }
}
