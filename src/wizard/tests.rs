//! Styr wizarden som en användare med tangentbord. Fönstren syns en kort stund.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_ESCAPE, VK_RETURN, VK_SPACE, VK_TAB};
use windows::core::BOOL;

use super::controls::{ID_BUTTON, ID_CHECK};
use super::*;

const DIR: &str = "C:\\Appar\\Test";
/// Ett fönster i taget, annars tar de fokus från varandra.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

#[derive(Clone, Default)]
struct Demo {
    existing: bool,
    fail: bool,
    /// Användaren har valt bort autostart och genväg.
    without_extras: bool,
    installed: Arc<Mutex<Option<Options>>>,
}

impl Backend for Demo {
    fn installed_dir(&self) -> Option<String> {
        self.existing.then(|| DIR.into())
    }
    fn default_dir(&self) -> String {
        DIR.into()
    }
    fn choices(&self) -> (bool, bool) {
        (!self.without_extras, !self.without_extras)
    }
    fn validate(&self, dir: &str) -> std::result::Result<String, String> {
        if dir == DIR {
            Ok("Mappen är OK.".into())
        } else {
            Err("Ange en mapp.".into())
        }
    }
    fn is_app_dir(&self, _: &Path) -> bool {
        false
    }
    fn log_file(&self) -> PathBuf {
        "C:\\Logg".into()
    }
    fn install(&self, options: &Options, step: &dyn Fn(&str)) -> Result<()> {
        step("Kopierar filer");
        *self.installed.lock().unwrap() = Some(options.clone());
        Ok(())
    }
    fn uninstall(&self, step: &dyn Fn(&str)) -> Result<()> {
        step("Tar bort autostart");
        if self.fail {
            Err("Åtkomst nekad".into())
        } else {
            Ok(())
        }
    }
}

struct Ui {
    thread: JoinHandle<i32>,
    id: u32,
    window: HWND,
    _turn: MutexGuard<'static, ()>,
}

fn wait_for<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(Instant::now() < deadline, "väntade förgäves på: {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// Trådens synliga toppfönster av en viss klass.
fn find_window(thread: u32, class: &str) -> Option<HWND> {
    extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` är vektorn nedan, som lever under uppräkningen.
        unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) };
        BOOL(1)
    }
    let mut windows: Vec<HWND> = Vec::new();
    // SAFETY: återanropet körs bara under anropet.
    let _ = unsafe { EnumThreadWindows(thread, Some(collect), LPARAM(&raw mut windows as isize)) };
    windows.into_iter().find(|&window| {
        let mut name = [0; 64];
        // SAFETY: bufferten följer med som slice.
        let length = unsafe { GetClassNameW(window, &mut name) } as usize;
        // SAFETY: anropet saknar förkrav.
        String::from_utf16_lossy(&name[..length]) == class && unsafe { IsWindowVisible(window) }.as_bool()
    })
}

fn text(control: HWND) -> String {
    let mut buffer = vec![0; 2000];
    // SAFETY: bufferten är lika lång som wparam anger.
    let length = unsafe {
        SendMessageW(
            control,
            WM_GETTEXT,
            Some(WPARAM(buffer.len())),
            Some(LPARAM(buffer.as_mut_ptr() as isize)),
        )
    };
    String::from_utf16_lossy(&buffer[..length.0 as usize])
}

impl Ui {
    fn open(mode: Mode, demo: Demo, dark: bool) -> Self {
        let turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let (sender, receiver) = mpsc::channel();
        let thread = thread::spawn(move || {
            // SAFETY: anropet saknar förkrav.
            sender.send(unsafe { GetCurrentThreadId() }).unwrap();
            run_with(mode, demo, 1.0, dark).unwrap()
        });
        let id = receiver.recv().unwrap();
        let window = wait_for("fönstret", || find_window(id, "BluetoothBatteryMonitorInstaller"));
        Self {
            thread,
            id,
            window,
            _turn: turn,
        }
    }

    fn control(&self, id: usize) -> HWND {
        // SAFETY: fönstret är vårt.
        unsafe { GetDlgItem(Some(self.window), id as i32) }.unwrap()
    }

    fn button(&self, action: Action) -> usize {
        ID_BUTTON + action as usize
    }

    /// Rubriken, som är första kontrollen och har hela sidans text.
    fn page(&self) -> String {
        // SAFETY: fönstret är vårt.
        unsafe { GetWindow(self.window, GW_CHILD) }
            .map(text)
            .unwrap_or_default()
    }

    fn wait_page(&self, title: &str) {
        wait_for(title, || self.page().starts_with(title).then_some(()));
    }

    /// Kontrollen med fokus. Har användaren klickat i ett annat fönster under testet lämnas fokus tillbaka först.
    fn focus(&self) -> usize {
        wait_for("fokus", || {
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            // SAFETY: strukturen är komplett.
            unsafe {
                GetGUIThreadInfo(self.id, &mut info).unwrap();
                if info.hwndFocus.is_invalid() {
                    SendMessageW(self.window, WM_SETFOCUS, None, None);
                    return None;
                }
                Some(GetDlgCtrlID(info.hwndFocus) as usize)
            }
        })
    }

    fn wait_focus(&self, id: usize) {
        wait_for(&format!("fokus på {id}"), || (self.focus() == id).then_some(()));
    }

    fn press(&self, key: VIRTUAL_KEY) {
        let target = match self.focus() {
            0 => self.window,
            id => self.control(id),
        };
        for message in [WM_KEYDOWN, WM_KEYUP] {
            // SAFETY: anropet saknar förkrav.
            unsafe { PostMessageW(Some(target), message, WPARAM(key.0.into()), LPARAM(1)) }.unwrap();
        }
    }

    /// Svarar på frågan "Vill du avbryta?".
    fn answer(&self, answer: MESSAGEBOX_RESULT) {
        let dialog = wait_for("frågan", || find_window(self.id, "#32770"));
        // SAFETY: anropet saknar förkrav.
        unsafe { PostMessageW(Some(dialog), WM_COMMAND, WPARAM(answer.0 as usize), LPARAM(0)) }.unwrap();
        wait_for("att frågan stängs", || {
            find_window(self.id, "#32770").is_none().then_some(())
        });
    }

    fn exit_code(self) -> i32 {
        wait_for("att fönstret stängs", || self.thread.is_finished().then_some(()));
        self.thread.join().unwrap()
    }
}

#[test]
fn install_with_the_keyboard() {
    let demo = Demo::default();
    let ui = Ui::open(Mode::Install, demo.clone(), false);
    ui.wait_page("Välkommen");
    ui.wait_focus(ui.button(Action::Primary));
    ui.press(VK_RETURN);
    ui.wait_page("Alternativ");
    ui.wait_focus(ID_FIELD);
    let order = [
        ui.button(Action::Browse),
        ID_CHECK,
        ID_CHECK + 1,
        ID_CHECK + 2,
        ui.button(Action::Back),
        ui.button(Action::Primary),
        ui.button(Action::Cancel),
        ui.button(Action::Language),
        ID_FIELD,
    ];
    for id in order {
        ui.press(VK_TAB);
        ui.wait_focus(id);
    }
    ui.press(VK_TAB);
    ui.wait_focus(ui.button(Action::Browse));
    ui.press(VK_TAB);
    ui.wait_focus(ID_CHECK);
    ui.press(VK_SPACE);
    ui.press(VK_RETURN); // från en kryssruta gäller Enter sidans huvudknapp
    ui.wait_page("Installationen är klar");
    ui.press(VK_SPACE);
    assert_eq!(ui.exit_code(), 0);
    let options = demo.installed.lock().unwrap().clone().unwrap();
    assert_eq!(
        (
            options.dir.as_str(),
            options.autostart,
            options.shortcuts,
            options.start_now
        ),
        (DIR, false, true, true)
    );
}

#[test]
fn enter_on_cancel_asks_instead_of_installing() {
    let demo = Demo::default();
    let ui = Ui::open(Mode::Install, demo.clone(), true);
    ui.wait_page("Välkommen");
    ui.press(VK_TAB);
    ui.wait_focus(ui.button(Action::Cancel));
    ui.press(VK_RETURN);
    ui.answer(IDNO);
    ui.wait_focus(ui.button(Action::Cancel));
    assert!(ui.page().starts_with("Välkommen"));
    ui.press(VK_ESCAPE);
    ui.answer(IDYES);
    assert_eq!(ui.exit_code(), 0);
    assert!(demo.installed.lock().unwrap().is_none());
}

#[test]
fn invalid_folder_blocks_installation() {
    let demo = Demo::default();
    let ui = Ui::open(Mode::Install, demo.clone(), true);
    ui.press(VK_RETURN);
    ui.wait_page("Alternativ");
    let set = |value: &str| {
        let value = HSTRING::from(value);
        // SAFETY: strängen lever under anropet.
        unsafe {
            SendMessageW(
                ui.control(ID_FIELD),
                WM_SETTEXT,
                None,
                Some(LPARAM(value.as_ptr() as isize)),
            )
        };
    };
    // SAFETY: kontrollen är vår.
    let enabled = || unsafe { IsWindowEnabled(ui.control(ui.button(Action::Primary))) }.as_bool();
    assert!(enabled());
    set("");
    assert!(!enabled());
    assert!(ui.page().contains("Ange en mapp."));
    ui.press(VK_RETURN);
    ui.press(VK_TAB); // kommer fram efter Enter
    ui.wait_focus(ui.button(Action::Browse));
    assert!(ui.page().starts_with("Alternativ") && demo.installed.lock().unwrap().is_none());
    set(DIR);
    assert!(enabled());
    ui.press(VK_ESCAPE);
    ui.answer(IDYES);
    ui.exit_code();
}

#[test]
fn failed_uninstall_shows_the_error() {
    let demo = Demo {
        existing: true,
        fail: true,
        ..Demo::default()
    };
    let ui = Ui::open(Mode::Uninstall, demo, false);
    ui.wait_page("Avinstallera");
    assert!(ui.page().contains(DIR));
    ui.press(VK_RETURN);
    ui.wait_page("Något gick fel");
    assert!(ui.page().contains("Åtkomst nekad\nLoggen finns i C:\\Logg"));
    ui.press(VK_ESCAPE);
    assert_eq!(ui.exit_code(), 1);
}

#[test]
fn update_can_switch_to_uninstall() {
    let demo = Demo {
        existing: true,
        ..Demo::default()
    };
    let ui = Ui::open(Mode::Install, demo, true);
    ui.wait_page("Välkommen");
    // Huvudknappen har fokus; därefter Avbryt och sedan runt till länken.
    ui.press(VK_TAB);
    ui.wait_focus(ui.button(Action::Cancel));
    ui.press(VK_TAB);
    ui.wait_focus(ui.button(Action::Language));
    ui.press(VK_TAB);
    ui.wait_focus(ui.button(Action::UninstallInstead));
    ui.press(VK_RETURN);
    ui.wait_page("Avinstallera");
    ui.wait_focus(ui.button(Action::Primary));
    ui.press(VK_RETURN);
    ui.wait_page("Avinstallationen är klar");
    ui.press(VK_RETURN);
    assert_eq!(ui.exit_code(), 0);
}

#[test]
fn update_keeps_earlier_choices() {
    let demo = Demo {
        existing: true,
        without_extras: true,
        ..Demo::default()
    };
    let ui = Ui::open(Mode::Install, demo.clone(), false);
    ui.press(VK_RETURN);
    ui.wait_page("Alternativ");
    ui.press(VK_RETURN);
    ui.wait_page("Installationen är klar");
    ui.press(VK_RETURN);
    assert_eq!(ui.exit_code(), 0);
    let options = demo.installed.lock().unwrap().clone().unwrap();
    assert_eq!(
        (options.autostart, options.shortcuts, options.start_now),
        (false, false, true)
    );
}

#[test]
fn language_changes_everything_and_reaches_the_installation() {
    let demo = Demo::default();
    let ui = Ui::open(Mode::Install, demo.clone(), true);
    ui.press(VK_RETURN);
    ui.wait_page("Alternativ");
    let press_language = || {
        let id = ui.button(Action::Language);
        // SAFETY: fönstret är vårt.
        unsafe {
            SendMessageW(
                ui.window,
                WM_COMMAND,
                Some(WPARAM(id)),
                Some(LPARAM(ui.control(id).0 as isize)),
            )
        };
    };
    press_language();
    ui.wait_page("Options\nChoose where to install");
    assert_eq!(text(ui.window), "Bluetooth Battery Monitor – Setup");
    assert_eq!(text(ui.control(ID_CHECK + 1)), "Create a Start menu shortcut");
    assert_eq!(text(ui.control(ui.button(Action::Primary))), "Install");
    press_language();
    ui.wait_page("Alternativ");
    press_language();
    ui.wait_page("Options");
    ui.press(VK_RETURN);
    ui.wait_page("The installation is complete");
    ui.press(VK_RETURN);
    assert_eq!(ui.exit_code(), 0);
    assert_eq!(demo.installed.lock().unwrap().as_ref().unwrap().language, Lang::English);
}

/// Namnen som skärmläsare får genom UI Automation.
#[test]
fn screen_reader_names() {
    let ui = Ui::open(Mode::Install, Demo::default(), true);
    ui.press(VK_RETURN);
    ui.wait_page("Alternativ");
    // SAFETY: COM initieras på testtråden innan objektet skapas.
    let automation: IUIAutomation = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap()
    };
    // SAFETY: handtagen är giltiga så länge wizarden är öppen.
    let name = |control| unsafe {
        String::from_utf16_lossy(&automation.ElementFromHandle(control).unwrap().CurrentName().unwrap())
    };
    assert_eq!(name(ui.control(ID_FIELD)), "Installationsmapp");
    for (i, expected) in layout::checkboxes().iter().enumerate() {
        assert_eq!(name(ui.control(ID_CHECK + i)), *expected);
    }
    for (action, expected) in [
        (Action::Browse, "Bläddra…"),
        (Action::Back, "Tillbaka"),
        (Action::Primary, "Installera"),
        (Action::Cancel, "Avbryt"),
        (Action::Language, "Switch to English"),
    ] {
        assert_eq!(name(ui.control(ui.button(action))), expected);
    }
    ui.press(VK_ESCAPE);
    ui.answer(IDYES);
    ui.exit_code();
}

/// Allt ryms i fönstret och inga knappar överlappar, på varje sida och i vanliga skalor.
#[test]
fn every_page_fits() {
    let long_dir = format!("C:\\{}", "lång mapp\\".repeat(15));
    let steps: Vec<String> = (1..=6).map(|i| format!("Steg nummer {i}")).collect();
    let scales = [1.0, 1.25, 1.5, 1.75, 2.0, 3.0];
    for (scale, language) in scales
        .into_iter()
        .flat_map(|s| [(s, Lang::Swedish), (s, Lang::English)])
    {
        lang::set(language);
        let fonts = Fonts::new(scale);
        for (page, mode, error) in [
            (Page::Welcome, Mode::Install, None),
            (Page::Options, Mode::Install, None),
            (Page::Working, Mode::Install, None),
            (Page::Done, Mode::Install, None),
            (
                Page::Done,
                Mode::Install,
                Some("Kunde inte kopiera filen.\n\nÄndringarna har ångrats."),
            ),
            (Page::Confirm, Mode::Uninstall, None),
            (Page::Nothing, Mode::Uninstall, None),
            (Page::Done, Mode::Uninstall, None),
        ] {
            let view = View {
                palette: &layout::LIGHT,
                mode,
                page,
                existing: Some(&long_dir),
                dir: &long_dir,
                validation: &Err("Mappen innehåller andra filer. Välj en tom mapp eller en ny undermapp.".into()),
                done_steps: &steps,
                current_step: Some("Startar appen"),
                error,
                log_file: &long_dir,
            };
            let built = layout::build(&view, scale, &|font, text, wrap| {
                canvas::measure(HWND::default(), &fonts, font, text, wrap)
            });
            let (width, height) = ((layout::SIZE.0 * scale) as i32, (layout::SIZE.1 * scale) as i32);
            let footer = height - (64.0 * scale) as i32 - 1;
            let mut buttons: Vec<Rect> = Vec::new();
            for item in &built.items {
                let (rect, bottom) = match item {
                    Item::Text(rect, ..) if rect.x < (100.0 * scale) as i32 => (*rect, height), // sidopanelen
                    Item::Text(rect, ..) | Item::Label(_, rect, ..) | Item::Link(rect, ..) | Item::Progress(rect) => {
                        (*rect, footer)
                    }
                    Item::Button { rect, .. } => {
                        assert!(
                            buttons
                                .iter()
                                .all(|b| b.right() <= rect.x || rect.right() <= b.x || b.bottom() <= rect.y),
                            "{page:?} {scale}: knappar överlappar"
                        );
                        buttons.push(*rect);
                        (*rect, height)
                    }
                    _ => continue,
                };
                assert!(
                    rect.x >= 0 && rect.y >= 0 && rect.right() <= width && rect.bottom() <= bottom,
                    "{page:?} {scale}: {item:?} ryms inte"
                );
            }
        }
    }
}
