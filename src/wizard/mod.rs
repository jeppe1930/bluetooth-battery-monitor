//! Installationswizarden: ett fönster som ritas av `layout` och `canvas`, med riktiga Windows-kontroller för
//! textfältet och kryssrutorna.

mod canvas;
mod layout;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetStockObject, HBRUSH, InvalidateRect, PAINTSTRUCT, ScreenToClient, WHITE_BRUSH,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{BST_CHECKED, EM_SETMARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName,
    SIGDN_FILESYSPATH, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

use crate::installer::{APP_ID, APP_NAME};
use crate::logic::icon::Image;
use crate::logic::logo;
use crate::logic::record::Log;
use crate::win::{Result, files, logger};
use canvas::{Canvas, Font, Fonts, Rect};
use layout::{Action, CHECKBOXES, Controls, Item, View};

/// Övre uppskattning av antalet steg, för förloppsindikatorn.
const INSTALL_STEPS: usize = 6;
const UNINSTALL_STEPS: usize = 5;

const TIMER_WORK: usize = 1;
const TIMER_DONE: usize = 2;
const ID_FIELD: usize = 100;
const ID_CHECK: usize = 101;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Install,
    Uninstall,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Welcome,
    Options,
    Confirm,
    Nothing,
    Working,
    Done,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub dir: String,
    pub autostart: bool,
    pub shortcuts: bool,
    pub start_now: bool,
}

/// Det som wizarden styr. `install` och `uninstall` körs på en egen tråd och rapporterar steg.
pub trait Backend: Send + Sync + 'static {
    fn installed_dir(&self) -> Option<String>;
    fn default_dir(&self) -> String;
    fn validate(&self, dir: &str) -> std::result::Result<String, String>;
    fn is_app_dir(&self, dir: &Path) -> bool;
    fn log_dir(&self) -> PathBuf;
    fn install(&self, options: &Options, step: &dyn Fn(&str)) -> Result<()>;
    fn uninstall(&self, step: &dyn Fn(&str)) -> Result<()>;
}

enum Progress {
    Step(String),
    Finished(Option<String>),
}

/// Inget `RefCell`-lån får vara aktivt under ett anrop som kan skicka meddelanden till fönstret
/// (t.ex. SetWindowText, MessageBox, SetFocus).
struct Wizard {
    window: HWND,
    field: Cell<HWND>,
    checks: Cell<[HWND; 3]>,
    backend: Arc<dyn Backend>,
    scale: f64,
    fonts: Fonts,
    logo: Image,

    mode: Cell<Mode>,
    page: Cell<Page>,
    existing: Option<String>,
    dir: RefCell<String>,
    validation: RefCell<std::result::Result<String, String>>,
    error: RefCell<Option<String>>,
    done_steps: RefCell<Vec<String>>,
    current_step: RefCell<Option<String>>,
    progress: RefCell<Option<Receiver<Progress>>>,
    bar_target: Cell<f64>,
    bar_shown: Cell<f64>,

    items: RefCell<Vec<Item>>,
    controls: Cell<Option<Controls>>,
    hover: Cell<Option<Action>>,
}

thread_local! {
    static WIZARD: Cell<Option<&'static Wizard>> = const { Cell::new(None) };
}

/// Visar wizarden och returnerar exitkoden: 1 om något gick fel, annars 0. Kräver `files::init_com`.
pub fn run(mode: Mode, backend: impl Backend) -> Result<i32> {
    // SAFETY: anropet saknar förkrav.
    let scale = f64::from(unsafe { GetDpiForSystem() }) / 96.0;
    run_scaled(mode, backend, scale)
}

/// Som `run`, men med vald skala (1.0 = 96 DPI).
pub fn run_scaled(mode: Mode, backend: impl Backend, scale: f64) -> Result<i32> {
    let window = create_window(scale)?;
    let existing = backend.installed_dir();
    let dir = existing.clone().unwrap_or_else(|| backend.default_dir());
    let wizard: &'static Wizard = Box::leak(Box::new(Wizard {
        window,
        field: Cell::default(),
        checks: Cell::default(),
        validation: RefCell::new(backend.validate(&dir)),
        backend: Arc::new(backend),
        scale,
        fonts: Fonts::new(scale),
        logo: logo::draw((44.0 * scale).round_ties_even() as usize),
        mode: Cell::new(mode),
        page: Cell::new(Page::Welcome),
        existing,
        dir: RefCell::new(dir),
        error: RefCell::default(),
        done_steps: RefCell::default(),
        current_step: RefCell::default(),
        progress: RefCell::default(),
        bar_target: Cell::default(),
        bar_shown: Cell::default(),
        items: RefCell::default(),
        controls: Cell::default(),
        hover: Cell::default(),
    }));
    wizard.create_controls()?;
    WIZARD.set(Some(wizard));
    wizard.start(mode);
    // SAFETY: fönstret är vårt.
    unsafe {
        let _ = ShowWindow(window, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(window);
    }

    let mut message = MSG::default();
    // SAFETY: standardloop på tråden som äger fönstret. IsDialogMessage sköter Tab, Enter och Escape.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            if !IsDialogMessageW(window, &message).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
    Ok(i32::from(wizard.error.borrow().is_some()))
}

impl Wizard {
    fn s(&self, px: f64) -> i32 {
        (px * self.scale).round_ties_even() as i32
    }

    // ---- sidor

    fn start(&self, mode: Mode) {
        self.mode.set(mode);
        let kind = match mode {
            Mode::Install => "Installation",
            Mode::Uninstall => "Avinstallation",
        };
        // SAFETY: strängen lever under anropet.
        let _ = unsafe { SetWindowTextW(self.window, &HSTRING::from(format!("{APP_NAME} – {kind}"))) };
        self.go(match mode {
            Mode::Install => Page::Welcome,
            Mode::Uninstall if self.existing.is_some() => Page::Confirm,
            Mode::Uninstall => Page::Nothing,
        });
    }

    fn go(&self, page: Page) {
        self.page.set(page);
        self.hover.set(None);
        if page == Page::Options {
            self.validate();
        }
        self.refresh();
        let focus = if page == Page::Options {
            self.field.get()
        } else {
            self.window
        };
        // SAFETY: handtagen är våra.
        let _ = unsafe { SetFocus(Some(focus)) };
    }

    /// Räknar om layouten och ritar om fönstret.
    fn refresh(&self) {
        let (items, controls) = {
            let (dir, validation) = (self.dir.borrow(), self.validation.borrow());
            let (error, done, current) = (
                self.error.borrow(),
                self.done_steps.borrow(),
                self.current_step.borrow(),
            );
            let log_dir = self.backend.log_dir();
            let view = View {
                mode: self.mode.get(),
                page: self.page.get(),
                existing: self.existing.as_deref(),
                dir: &dir,
                validation: &validation,
                done_steps: &done,
                current_step: current.as_deref(),
                error: error.as_deref(),
                log_dir: &log_dir.to_string_lossy(),
            };
            layout::build(&view, self.scale, &|font, text, wrap| {
                canvas::measure(self.window, &self.fonts, font, text, wrap)
            })
        };
        self.items.replace(items);
        if self.controls.replace(controls) != controls {
            self.place_controls(controls);
        }
        self.redraw();
    }

    fn redraw(&self) {
        // SAFETY: fönstret är vårt.
        let _ = unsafe { InvalidateRect(Some(self.window), None, false) };
    }

    // ---- kontroller

    fn create_controls(&self) -> Result<()> {
        let font = self.fonts.get(Font::Body);
        let create = |class: PCWSTR, text: &str, style: i32, id: usize| -> Result<HWND> {
            let style = WS_CHILD | WS_TABSTOP | WINDOW_STYLE(style as u32);
            let id = HMENU(id as *mut _);
            // SAFETY: klass och text lever under anropet, och föräldern är vårt fönster.
            unsafe {
                let text = HSTRING::from(text);
                let control = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    class,
                    &text,
                    style,
                    0,
                    0,
                    0,
                    0,
                    Some(self.window),
                    Some(id),
                    None,
                    None,
                )?;
                SendMessageW(control, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
                Ok(control)
            }
        };
        let field = create(w!("EDIT"), &self.dir.borrow(), ES_AUTOHSCROLL, ID_FIELD)?;
        let mut checks = [HWND::default(); 3];
        for (i, text) in CHECKBOXES.into_iter().enumerate() {
            checks[i] = create(w!("BUTTON"), text, BS_AUTOCHECKBOX, ID_CHECK + i)?;
            // SAFETY: kontrollen är vår.
            unsafe { SendMessageW(checks[i], BM_SETCHECK, Some(WPARAM(BST_CHECKED.0 as usize)), None) };
        }
        // SAFETY: kontrollen är vår. 3 = vänster och höger marginal, som sätts till 0.
        unsafe { SendMessageW(field, EM_SETMARGINS, Some(WPARAM(3)), Some(LPARAM(0))) };
        self.field.set(field);
        self.checks.set(checks);
        Ok(())
    }

    fn place_controls(&self, controls: Option<Controls>) {
        let place = |control: HWND, rect: Option<Rect>| {
            let (r, show) = match rect {
                Some(rect) => (rect, SWP_SHOWWINDOW),
                None => (Rect::new(0, 0, 0, 0), SWP_HIDEWINDOW),
            };
            // SAFETY: kontrollen är vår.
            let _ = unsafe { SetWindowPos(control, None, r.x, r.y, r.w, r.h, SWP_NOZORDER | SWP_NOACTIVATE | show) };
        };
        // Textfältet är en rad högt och ligger mitt i ramen som ritas runt det.
        let field = controls.map(|c| {
            let line = canvas::measure(self.window, &self.fonts, Font::Body, "X", 1000).1;
            Rect::new(c.field.x + 3, c.field.y + (c.field.h - line) / 2, c.field.w - 6, line)
        });
        place(self.field.get(), field);
        for (i, check) in self.checks.get().into_iter().enumerate() {
            place(check, controls.map(|c| c.checks[i]));
        }
    }

    fn checked(&self, index: usize) -> bool {
        // SAFETY: kontrollen är vår.
        let state = unsafe { SendMessageW(self.checks.get()[index], BM_GETCHECK, None, None) };
        state.0 == BST_CHECKED.0 as isize
    }

    fn field_changed(&self) {
        let field = self.field.get();
        // SAFETY: bufferten rymmer texten och avslutande nolla.
        let text = unsafe {
            let mut buffer = vec![0; GetWindowTextLengthW(field) as usize + 1];
            let len = GetWindowTextW(field, &mut buffer) as usize;
            String::from_utf16_lossy(&buffer[..len])
        };
        self.dir.replace(text);
        self.validate();
        self.refresh();
    }

    fn validate(&self) {
        let result = self.backend.validate(&self.dir.borrow());
        *self.validation.borrow_mut() = result;
    }

    fn browse(&self) {
        let start = PathBuf::from(&*self.dir.borrow());
        let start = if start.is_dir() {
            Some(start)
        } else {
            std::env::home_dir()
        };
        let Some(mut path) = pick_folder(self.window, start.as_deref()) else {
            return;
        };
        // En mapp med annat innehåll räknas som förälder: appen får en egen undermapp.
        let has_files = std::fs::read_dir(&path).is_ok_and(|mut entries| entries.next().is_some());
        if has_files && !self.backend.is_app_dir(&path) {
            path.push(APP_ID);
        }
        // SAFETY: strängen lever under anropet. Fältet svarar med EN_CHANGE, som validerar.
        let _ = unsafe { SetWindowTextW(self.field.get(), &HSTRING::from(path.as_path())) };
    }

    // ---- knappar

    fn act(&self, action: Action) {
        match (action, self.page.get()) {
            (Action::Primary, Page::Welcome) => self.go(Page::Options),
            (Action::Primary, Page::Options) if self.validation.borrow().is_ok() => self.work(),
            (Action::Primary, Page::Confirm) => self.work(),
            (Action::Primary, Page::Nothing | Page::Done) => self.close(),
            (Action::Back, Page::Options) => self.go(Page::Welcome),
            (Action::Back, Page::Done) => open_folder(&self.backend.log_dir()),
            (Action::Browse, Page::Options) => self.browse(),
            (Action::UninstallInstead, Page::Welcome) => self.start(Mode::Uninstall),
            (Action::Cancel, _) => self.cancel(),
            _ => {}
        }
    }

    fn cancel(&self) {
        match self.page.get() {
            Page::Working => {
                self.message("Vänta tills åtgärden är klar.", MB_OK | MB_ICONINFORMATION);
            }
            Page::Nothing | Page::Done => self.close(),
            _ => {
                if self.message("Vill du avbryta?", MB_YESNO | MB_ICONQUESTION) == IDYES {
                    logger::get().info("wizard_cancelled", &[]);
                    self.close();
                }
            }
        }
    }

    fn message(&self, text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
        // SAFETY: strängarna lever under anropet.
        unsafe { MessageBoxW(Some(self.window), &HSTRING::from(text), &HSTRING::from(APP_NAME), style) }
    }

    fn close(&self) {
        // SAFETY: fönstret är vårt. WM_DESTROY avslutar meddelandeloopen.
        let _ = unsafe { DestroyWindow(self.window) };
    }

    // ---- arbete

    fn work(&self) {
        let options = Options {
            dir: self.dir.borrow().clone(),
            autostart: self.checked(0),
            shortcuts: self.checked(1),
            start_now: self.checked(2),
        };
        let mode = self.mode.get();
        let (sender, receiver) = mpsc::channel();
        self.progress.replace(Some(receiver));
        self.go(Page::Working);

        let backend = Arc::clone(&self.backend);
        // Avbryts tråden av en panik stängs kanalen, och `poll` visar det som ett fel.
        std::thread::spawn(move || {
            files::init_com();
            let log = logger::get();
            let step = |message: &str| {
                log.info("step", &[("step", message.into())]);
                let _ = sender.send(Progress::Step(message.into()));
            };
            let result = match mode {
                Mode::Install => backend.install(&options, &step),
                Mode::Uninstall => backend.uninstall(&step),
            };
            let error = result.err().map(|e| e.to_string());
            if let Some(error) = &error {
                log.error("wizard_failed", &[("error", error.as_str().into())]);
            }
            let _ = sender.send(Progress::Finished(error));
        });
        // SAFETY: fönstret är vårt.
        unsafe { SetTimer(Some(self.window), TIMER_WORK, 30, None) };
    }

    /// Anropas var 30:e millisekund medan arbetet pågår.
    fn poll(&self) {
        let mut changed = false;
        loop {
            let next = match &*self.progress.borrow() {
                Some(receiver) => receiver.try_recv(),
                None => Err(TryRecvError::Empty),
            };
            match next {
                Ok(Progress::Step(step)) => {
                    self.finish_step();
                    self.current_step.replace(Some(step));
                    let total = match self.mode.get() {
                        Mode::Install => INSTALL_STEPS,
                        Mode::Uninstall => UNINSTALL_STEPS,
                    };
                    let fraction = self.done_steps.borrow().len() as f64 / total as f64;
                    self.bar_target.set(fraction.min(0.97));
                }
                Ok(Progress::Finished(error)) => self.finish(error),
                Err(TryRecvError::Disconnected) => self.finish(Some("Ett oväntat fel inträffade.".into())),
                Err(TryRecvError::Empty) => break,
            }
            changed = true;
        }
        let (shown, target) = (self.bar_shown.get(), self.bar_target.get());
        let next = shown + (target - shown) * 0.12;
        self.bar_shown
            .set(if (target - next).abs() < 0.002 { target } else { next });
        if changed {
            self.refresh();
        } else {
            self.redraw();
        }
    }

    fn finish_step(&self) {
        if let Some(step) = self.current_step.take() {
            self.done_steps.borrow_mut().push(step);
        }
    }

    fn finish(&self, error: Option<String>) {
        self.finish_step();
        self.bar_target.set(1.0);
        self.error.replace(error);
        self.progress.replace(None);
        // SAFETY: fönstret är vårt. Pausen låter förloppsindikatorn hinna fram.
        unsafe { SetTimer(Some(self.window), TIMER_DONE, 500, None) };
    }

    fn timer(&self, id: usize) {
        if id == TIMER_WORK {
            self.poll();
        } else if id == TIMER_DONE {
            // SAFETY: fönstret är vårt.
            unsafe {
                let _ = KillTimer(Some(self.window), TIMER_WORK);
                let _ = KillTimer(Some(self.window), TIMER_DONE);
            }
            self.go(Page::Done);
        }
    }

    // ---- ritning och mus

    fn paint(&self) {
        let mut paint = PAINTSTRUCT::default();
        // SAFETY: BeginPaint och EndPaint hör ihop, och `target` används bara däremellan.
        unsafe {
            let target = BeginPaint(self.window, &mut paint);
            let (width, height) = (self.s(layout::SIZE.0), self.s(layout::SIZE.1));
            let canvas = Canvas::new(target, width, height);
            canvas.fill(Rect::new(0, 0, width, height), layout::WHITE);
            for item in &*self.items.borrow() {
                self.draw(&canvas, item);
            }
            if let Some(controls) = self.controls.get() {
                let focused = GetFocus() == self.field.get();
                let border = if focused { layout::ACCENT } else { layout::BORDER };
                canvas.framed(controls.field, layout::WHITE, border);
            }
            canvas.present(target);
            let _ = EndPaint(self.window, &paint);
        }
    }

    fn draw(&self, canvas: &Canvas, item: &Item) {
        match item {
            Item::Fill(rect, color) => canvas.fill(*rect, *color),
            Item::Ellipse(rect, color) => canvas.ellipse(*rect, *color),
            Item::Text(rect, font, text, color) => canvas.text(&self.fonts, *font, *rect, text, *color),
            Item::Link(rect, text, _) => canvas.text(&self.fonts, Font::Small, *rect, text, layout::ACCENT),
            Item::Logo(x, y) => canvas.image(*x, *y, &self.logo, layout::SIDEBAR),
            Item::Progress(rect) => {
                canvas.pill(*rect, layout::TRACK);
                let shown = self.bar_shown.get();
                if shown > 0.0 {
                    let w = (f64::from(rect.w) * shown) as i32;
                    canvas.pill(
                        Rect {
                            w: w.max(rect.h),
                            ..*rect
                        },
                        layout::ACCENT,
                    );
                }
            }
            Item::Button {
                rect,
                text,
                action,
                primary,
                enabled,
            } => {
                let hover = self.hover.get() == Some(*action);
                let (fill, color, border) = match (*primary, *enabled) {
                    (true, false) => (layout::ACCENT_DISABLED, layout::WHITE, layout::ACCENT_DISABLED),
                    (true, true) if hover => (layout::ACCENT_HOVER, layout::WHITE, layout::ACCENT_HOVER),
                    (true, true) => (layout::ACCENT, layout::WHITE, layout::ACCENT),
                    (false, _) if hover => (layout::FOOTER, layout::TEXT, layout::BORDER),
                    (false, _) => (layout::WHITE, layout::TEXT, layout::BORDER),
                };
                canvas.framed(*rect, fill, border);
                let (w, h) = canvas::measure(self.window, &self.fonts, Font::Body, text, i32::MAX / 2);
                let inner = Rect::new(rect.x + (rect.w - w) / 2, rect.y + (rect.h - h) / 2, w, h);
                canvas.text(&self.fonts, Font::Body, inner, text, color);
            }
        }
    }

    fn hit(&self, x: i32, y: i32) -> Option<Action> {
        self.items.borrow().iter().find_map(|item| match item {
            Item::Button {
                rect,
                action,
                enabled: true,
                ..
            }
            | Item::Link(rect, _, action)
                if rect.contains(x, y) =>
            {
                Some(*action)
            }
            _ => None,
        })
    }

    fn mouse_move(&self, position: Option<(i32, i32)>) {
        let hover = position.and_then(|(x, y)| self.hit(x, y));
        if position.is_some() {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.window,
                dwHoverTime: 0,
            };
            // SAFETY: strukturen är komplett.
            let _ = unsafe { TrackMouseEvent(&mut track) };
        }
        if self.hover.replace(hover) != hover {
            self.redraw();
        }
    }

    fn click(&self, x: i32, y: i32) {
        if let Some(action) = self.hit(x, y) {
            self.act(action);
        } else if self.controls.get().is_some_and(|c| c.field.contains(x, y)) {
            // SAFETY: kontrollen är vår. Ramen runt textfältet hör till fältet för användaren.
            let _ = unsafe { SetFocus(Some(self.field.get())) };
        }
    }

    fn set_cursor(&self) -> bool {
        // SAFETY: standardmarkörer behöver inte frigöras.
        unsafe {
            let mut point = POINT::default();
            let _ = GetCursorPos(&mut point);
            let _ = ScreenToClient(self.window, &mut point);
            let shape = if self.hit(point.x, point.y).is_some() {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            let Ok(cursor) = LoadCursorW(None, shape) else {
                return false;
            };
            SetCursor(Some(cursor));
        }
        true
    }

    fn command(&self, wparam: WPARAM) {
        let (id, code) = (wparam.0 & 0xFFFF, (wparam.0 >> 16) as u32);
        match id {
            id if id == IDOK.0 as usize => self.act(Action::Primary),
            id if id == IDCANCEL.0 as usize => self.cancel(),
            ID_FIELD if code == EN_CHANGE => self.field_changed(),
            ID_FIELD if code == EN_SETFOCUS || code == EN_KILLFOCUS => self.redraw(),
            _ => {}
        }
    }
}

extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let point = || (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
    if let Some(wizard) = WIZARD.get() {
        match message {
            WM_PAINT => wizard.paint(),
            WM_ERASEBKGND => return LRESULT(1),
            WM_TIMER => wizard.timer(wparam.0),
            WM_COMMAND => wizard.command(wparam),
            WM_CLOSE => wizard.cancel(),
            WM_MOUSEMOVE => wizard.mouse_move(Some(point())),
            WM_MOUSELEAVE => wizard.mouse_move(None),
            WM_LBUTTONDOWN => {
                let (x, y) = point();
                wizard.click(x, y);
            }
            // Bara över vår egen yta; textfältet har sin egen markör.
            WM_SETCURSOR if wparam.0 == window.0 as usize && lparam.0 as u32 & 0xFFFF == HTCLIENT => {
                return LRESULT(isize::from(wizard.set_cursor()));
            }
            // När fönstret blir aktivt igen ska fältet få tillbaka fokus.
            WM_SETFOCUS if wizard.page.get() == Page::Options => {
                // SAFETY: kontrollen är vår.
                let _ = unsafe { SetFocus(Some(wizard.field.get())) };
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                // SAFETY: standardpenseln behöver inte frigöras.
                return LRESULT(unsafe { GetStockObject(WHITE_BRUSH) }.0 as isize);
            }
            // SAFETY: körs på fönstertråden.
            WM_DESTROY => unsafe { PostQuitMessage(0) },
            // SAFETY: argumenten kommer direkt från Windows.
            _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
        }
        return LRESULT(0);
    }
    // SAFETY: argumenten kommer direkt från Windows.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

fn create_window(scale: f64) -> Result<HWND> {
    let size = |px: f64| (px * scale).round_ties_even() as i32;
    let (width, height) = (size(layout::SIZE.0), size(layout::SIZE.1));
    let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
    // SAFETY: klassen och namnen är giltiga under anropen. Ikon 1 är den som winresource lägger in.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let icon = |metric| {
            let side = GetSystemMetrics(metric);
            let name = PCWSTR(std::ptr::without_provenance(1));
            let icon = LoadImageW(Some(instance.into()), name, IMAGE_ICON, side, side, LR_DEFAULTCOLOR);
            icon.map(|i| HICON(i.0)).unwrap_or_default()
        };
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            hIcon: icon(SM_CXICON),
            hIconSm: icon(SM_CXSMICON),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: HBRUSH(GetStockObject(WHITE_BRUSH).0),
            lpszClassName: w!("BluetoothBatteryMonitorInstaller"),
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return Err(windows::core::Error::from_thread().into());
        }
        let mut frame = RECT {
            right: width,
            bottom: height,
            ..Default::default()
        };
        AdjustWindowRectEx(&mut frame, style, false, WINDOW_EX_STYLE(0))?;
        Ok(CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class.lpszClassName,
            None,
            style,
            (GetSystemMetrics(SM_CXSCREEN) - width) / 2,
            (GetSystemMetrics(SM_CYSCREEN) - height) / 3,
            frame.right - frame.left,
            frame.bottom - frame.top,
            None,
            None,
            Some(instance.into()),
            None,
        )?)
    }
}

/// None om användaren avbryter.
fn pick_folder(owner: HWND, start: Option<&Path>) -> Option<PathBuf> {
    let pick = || -> windows::core::Result<PathBuf> {
        // SAFETY: COM är initierat på tråden, och strängen från GetDisplayName frigörs.
        unsafe {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
            if let Some(start) = start
                && let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(start), None)
            {
                let _ = dialog.SetFolder(&folder);
            }
            dialog.Show(Some(owner))?;
            let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_hstring().to_string_lossy();
            CoTaskMemFree(Some(name.0.cast_const().cast()));
            Ok(path.into())
        }
    };
    pick().ok()
}

fn open_folder(dir: &Path) {
    // SAFETY: strängarna lever under anropet.
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(dir), None, None, SW_SHOWNORMAL) };
}
