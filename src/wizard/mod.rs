//! Installationswizarden: ett fönster som ritas av `layout` och `canvas`, med riktiga Windows-kontroller för allt
//! som går att använda (`controls`).

mod canvas;
mod controls;
mod layout;
#[cfg(test)]
mod tests;
mod theme;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, EndPaint, GetStockObject, HBRUSH, HDC, InvalidateRect, PAINTSTRUCT, SetBkColor,
    SetTextColor, WHITE_BRUSH,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    BST_CHECKED, CDDS_PREPAINT, CDRF_DODEFAULT, CDRF_SKIPDEFAULT, DRAWITEMSTRUCT, NM_CUSTOMDRAW, NMCUSTOMDRAW,
};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, IsWindowEnabled, SetFocus};
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName,
    SIGDN_FILESYSPATH, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

use crate::installer::{APP_ID, APP_NAME};
use crate::logic::icon::Image;
use crate::logic::lang::{self, Lang, pick};
use crate::logic::logo;
use crate::logic::record::Log;
use crate::win::{Result, files, logger, register_class};
use canvas::{Canvas, Font, Fonts, Rect, colorref};
use controls::{Handles, ID_FIELD, Placed};
use layout::{Action, Controls, Item, Palette, View};

/// Övre uppskattning av antalet steg, för förloppsindikatorn.
const INSTALL_STEPS: usize = 6;
const UNINSTALL_STEPS: usize = 5;

/// Kontroller med text är lite större än texten, så att överhäng och fokusmarkering får plats.
const LABEL_MARGIN: i32 = 2;

const TIMER_WORK: usize = 1;
const TIMER_DONE: usize = 2;
const TIMER_HOVER: usize = 3;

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
    pub language: Lang,
}

/// Det som wizarden styr. `install` och `uninstall` körs på en egen tråd och rapporterar steg.
pub trait Backend: Send + Sync + 'static {
    fn installed_dir(&self) -> Option<String>;
    fn default_dir(&self) -> String;
    /// Om autostart och genväg ska vara ikryssade från början.
    fn choices(&self) -> (bool, bool);
    fn validate(&self, dir: &str) -> std::result::Result<String, String>;
    fn is_app_dir(&self, dir: &Path) -> bool;
    /// Dit loggen sparas om något går fel.
    fn log_file(&self) -> PathBuf;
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
    handles: Handles,
    backend: Arc<dyn Backend>,
    scale: f64,
    palette: &'static Palette,
    dark: bool,
    /// Bakom textfältet och kryssrutorna i mörkt läge.
    page_brush: HBRUSH,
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
    /// Det som visas av `handles.all()`, i samma ordning.
    placed: RefCell<Vec<Option<Placed>>>,
    /// Kontrollen som har fokus, eller får det när fönstret blir aktivt igen.
    focus: Cell<HWND>,
    hover: Cell<Option<Action>>,
}

thread_local! {
    static WIZARD: Cell<Option<&'static Wizard>> = const { Cell::new(None) };
}

/// Visar wizarden och returnerar exitkoden: 1 om något gick fel, annars 0. Kräver `files::init_com`.
pub fn run(mode: Mode, backend: impl Backend) -> Result<i32> {
    // SAFETY: anropet saknar förkrav.
    let scale = f64::from(unsafe { GetDpiForSystem() }) / 96.0;
    run_with(mode, backend, scale, theme::is_dark())
}

/// Som `run`, men med vald skala (1.0 = 96 DPI) och valt läge.
pub fn run_with(mode: Mode, backend: impl Backend, scale: f64, dark: bool) -> Result<i32> {
    let window = create_window(scale)?;
    let existing = backend.installed_dir();
    let dir = existing.clone().unwrap_or_else(|| backend.default_dir());
    let (autostart, shortcuts) = backend.choices();
    let palette = if dark { &layout::DARK } else { &layout::LIGHT };
    if dark {
        theme::use_dark_title_bar(window);
    }
    let fonts = Fonts::new(scale);
    let wizard: &'static Wizard = Box::leak(Box::new(Wizard {
        window,
        handles: Handles::create(window, &fonts, &dir, [autostart, shortcuts, true])?,
        validation: RefCell::new(backend.validate(&dir)),
        backend: Arc::new(backend),
        scale,
        palette,
        dark,
        // SAFETY: anropet saknar förkrav. Penseln lever lika länge som processen.
        page_brush: unsafe { CreateSolidBrush(colorref(palette.page)) },
        fonts,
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
        placed: RefCell::default(),
        focus: Cell::default(),
        hover: Cell::default(),
    }));
    WIZARD.set(Some(wizard));
    wizard.start(mode);
    // SAFETY: fönstret är vårt. Fokusmarkeringen visas först när tangentbordet används.
    unsafe {
        SendMessageW(window, WM_CHANGEUISTATE, Some(WPARAM(UIS_INITIALIZE as usize)), None);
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
        self.set_title();
        self.go(match mode {
            Mode::Install => Page::Welcome,
            Mode::Uninstall if self.existing.is_some() => Page::Confirm,
            Mode::Uninstall => Page::Nothing,
        });
    }

    fn set_title(&self) {
        let kind = match self.mode.get() {
            Mode::Install => pick("Installation", "Setup"),
            Mode::Uninstall => pick("Avinstallation", "Uninstall"),
        };
        // SAFETY: strängen lever under anropet.
        let _ = unsafe { SetWindowTextW(self.window, &HSTRING::from(format!("{APP_NAME} – {kind}"))) };
    }

    /// Byter språk på sidan som visas. Valet sparas när appen installeras.
    fn switch_language(&self) {
        lang::set(lang::get().other());
        self.set_title();
        self.validate();
        let spoken = self.refresh();
        // SAFETY: kontrollen är vår. Bara markeringen har ändrats, så den ritas inte om av sig själv.
        let _ = unsafe { InvalidateRect(Some(self.handles.button(Action::Language)), None, false) };
        self.handles.announce(&spoken);
    }

    fn go(&self, page: Page) {
        self.page.set(page);
        self.hover.set(None);
        if page == Page::Options {
            self.validate();
        }
        self.focus.set(HWND::default());
        let spoken = self.refresh();
        let button = self.handles.button(Action::Primary);
        self.focus.set(match page {
            Page::Options => self.handles.field,
            Page::Working => self.window,
            _ => button,
        });
        // SAFETY: handtagen är våra. Fokus flyttas innan kontrollen som hade det döljs.
        let _ = unsafe { SetFocus(Some(self.focus.get())) };
        self.hide_unused();
        self.handles.announce(&spoken);
    }

    /// Räknar om layouten och ritar om fönstret. Returnerar sidans text.
    fn refresh(&self) -> String {
        let built = {
            let (dir, validation) = (self.dir.borrow(), self.validation.borrow());
            let (error, done, current) = (
                self.error.borrow(),
                self.done_steps.borrow(),
                self.current_step.borrow(),
            );
            let log_file = self.backend.log_file();
            let view = View {
                palette: self.palette,
                mode: self.mode.get(),
                page: self.page.get(),
                existing: self.existing.as_deref(),
                dir: &dir,
                validation: &validation,
                done_steps: &done,
                current_step: current.as_deref(),
                error: error.as_deref(),
                log_file: &log_file.to_string_lossy(),
            };
            layout::build(&view, self.scale, &|font, text, wrap| {
                canvas::measure(self.window, &self.fonts, font, text, wrap)
            })
        };
        self.items.replace(built.items);
        self.controls.set(built.controls);
        self.show_controls(&built.spoken);
        self.redraw();
        built.spoken
    }

    fn redraw(&self) {
        // SAFETY: fönstret är vårt.
        let _ = unsafe { InvalidateRect(Some(self.window), None, false) };
    }

    // ---- kontroller

    /// Vad som ska visas av `handles.all()`, i samma ordning.
    fn wanted(&self, spoken: &str) -> Vec<Option<Placed>> {
        let handles = self.handles.all();
        let mut wanted = vec![None; handles.len()];
        let mut place = |control: HWND, rect: Rect, text: Option<&str>, enabled: bool| {
            if let Some(i) = handles.iter().position(|&h| h == control) {
                wanted[i] = Some(Placed {
                    rect,
                    text: text.map(str::to_owned),
                    enabled,
                });
            }
        };
        for item in &*self.items.borrow() {
            match item {
                Item::Label(label, rect, _, text, _) => {
                    let text = match label {
                        layout::Label::Heading => spoken,
                        layout::Label::Field => text,
                    };
                    place(self.handles.label(*label), rect.inset(-LABEL_MARGIN), Some(text), true);
                }
                Item::Button {
                    rect,
                    text,
                    action,
                    enabled,
                    ..
                } => place(self.handles.button(*action), *rect, Some(text), *enabled),
                Item::Link(rect, text, action) => {
                    place(
                        self.handles.button(*action),
                        rect.inset(-LABEL_MARGIN),
                        Some(text),
                        true,
                    );
                }
                Item::Language(rect) => {
                    let name = pick("Switch to English", "Byt till svenska");
                    let button = self.handles.button(Action::Language);
                    place(button, rect.inset(-LABEL_MARGIN), Some(name), true);
                }
                _ => {}
            }
        }
        if let Some(c) = self.controls.get() {
            // Textfältet är en rad högt och ligger mitt i ramen som ritas runt det.
            let line = canvas::measure(self.window, &self.fonts, Font::Body, "X", 1000).1;
            let field = Rect::new(c.field.x + 3, c.field.y + (c.field.h - line) / 2, c.field.w - 6, line);
            place(self.handles.field, field, None, true);
            for ((check, rect), text) in self.handles.checks.into_iter().zip(c.checks).zip(layout::checkboxes()) {
                place(check, rect, Some(text), true);
            }
        }
        wanted
    }

    /// Visar det som hör till sidan. Det som inte längre behövs döljs av `hide_unused`.
    fn show_controls(&self, spoken: &str) {
        let wanted = self.wanted(spoken);
        let old = self.placed.replace(wanted.clone());
        for (i, control) in self.handles.all().into_iter().enumerate() {
            let old = old.get(i).and_then(Option::as_ref);
            if let Some(new) = &wanted[i]
                && old != Some(new)
            {
                controls::show(control, old, new);
                // SAFETY: kontrollen är vår.
                let _ = unsafe { InvalidateRect(Some(control), None, false) };
            }
        }
    }

    fn hide_unused(&self) {
        let unused: Vec<HWND> = {
            let placed = self.placed.borrow();
            let all = self.handles.all().into_iter().zip(&*placed);
            all.filter(|(_, p)| p.is_none()).map(|(h, _)| h).collect()
        };
        unused.into_iter().for_each(controls::hide);
    }

    fn checked(&self, index: usize) -> bool {
        // SAFETY: kontrollen är vår.
        let state = unsafe { SendMessageW(self.handles.checks[index], BM_GETCHECK, None, None) };
        state.0 == BST_CHECKED.0 as isize
    }

    fn field_changed(&self) {
        let field = self.handles.field;
        // SAFETY: bufferten rymmer texten och avslutande nolla.
        let text = unsafe {
            let mut buffer = vec![0; GetWindowTextLengthW(field) as usize + 1];
            let len = GetWindowTextW(field, &mut buffer) as usize;
            String::from_utf16_lossy(&buffer[..len])
        };
        self.dir.replace(text);
        let old = self.validation.borrow().clone();
        self.validate();
        self.refresh();
        let new = self.validation.borrow().clone();
        if new != old {
            self.handles.announce(&new.unwrap_or_else(|error| error));
        }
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
        let _ = unsafe { SetWindowTextW(self.handles.field, &HSTRING::from(path.as_path())) };
    }

    // ---- knappar

    fn act(&self, action: Action) {
        match (action, self.page.get()) {
            (Action::Primary, Page::Welcome) => self.go(Page::Options),
            (Action::Primary, Page::Options) if self.validation.borrow().is_ok() => self.work(),
            (Action::Primary, Page::Confirm) => self.work(),
            (Action::Primary, Page::Nothing | Page::Done) => self.close(),
            (Action::Back, Page::Options) => self.go(Page::Welcome),
            (Action::Back, Page::Done) => open(&self.backend.log_file()),
            (Action::Browse, Page::Options) => self.browse(),
            (Action::UninstallInstead, Page::Welcome) => self.start(Mode::Uninstall),
            (Action::Cancel, _) => self.cancel(),
            (Action::Language, page) if !matches!(page, Page::Working | Page::Done) => self.switch_language(),
            _ => {}
        }
    }

    fn cancel(&self) {
        match self.page.get() {
            Page::Working => {
                self.message(
                    pick("Vänta tills åtgärden är klar.", "Please wait until this is done."),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
            Page::Nothing | Page::Done => self.close(),
            _ => {
                if self.message(
                    pick("Vill du avbryta?", "Do you want to cancel?"),
                    MB_YESNO | MB_ICONQUESTION,
                ) == IDYES
                {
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
            language: lang::get(),
        };
        let mode = self.mode.get();
        let (sender, receiver) = mpsc::channel();
        self.progress.replace(Some(receiver));
        self.go(Page::Working);

        let backend = Arc::clone(&self.backend);
        // Avbryts tråden av en panik stängs kanalen, och `poll` visar det som ett fel.
        std::thread::spawn(move || {
            files::init_com();
            lang::set(options.language);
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
                    self.handles.announce(&step);
                    self.current_step.replace(Some(step));
                    let total = match self.mode.get() {
                        Mode::Install => INSTALL_STEPS,
                        Mode::Uninstall => UNINSTALL_STEPS,
                    };
                    let fraction = self.done_steps.borrow().len() as f64 / total as f64;
                    self.bar_target.set(fraction.min(0.97));
                }
                Ok(Progress::Finished(error)) => self.finish(error),
                Err(TryRecvError::Disconnected) => self.finish(Some(
                    pick("Ett oväntat fel inträffade.", "An unexpected error occurred.").into(),
                )),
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
        if id == TIMER_HOVER {
            self.check_hover();
            return;
        }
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
            canvas.fill(Rect::new(0, 0, width, height), self.palette.page);
            for item in &*self.items.borrow() {
                self.draw(&canvas, item);
            }
            if let Some(controls) = self.controls.get() {
                let focused = GetFocus() == self.handles.field;
                let border = if focused {
                    self.palette.link
                } else {
                    self.palette.border
                };
                canvas.framed(controls.field, self.palette.page, border);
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
            Item::Logo(x, y) => canvas.image(*x, *y, &self.logo, layout::SIDEBAR),
            Item::Progress(rect) => {
                canvas.pill(*rect, self.palette.track);
                let shown = self.bar_shown.get();
                if shown > 0.0 {
                    let w = (f64::from(rect.w) * shown) as i32;
                    canvas.pill(
                        Rect {
                            w: w.max(rect.h),
                            ..*rect
                        },
                        self.palette.accent,
                    );
                }
            }
            // Egna kontroller, som ritas av `draw_control`.
            Item::Label(..) | Item::Button { .. } | Item::Link(..) | Item::Language(_) => {}
        }
    }

    /// Ritar en knapp, länk eller text som är en egen kontroll, i dess egna koordinater.
    fn draw_control(&self, draw: &DRAWITEMSTRUCT) {
        let area = Rect::new(0, 0, draw.rcItem.right, draw.rcItem.bottom);
        if area.w <= 0 || area.h <= 0 {
            return;
        }
        let canvas = Canvas::new(draw.hDC, area.w, area.h);
        canvas.fill(area, self.palette.page);
        let control = draw.hwndItem;
        let focused = self.shows_focus(control);
        let p = self.palette;
        for item in &*self.items.borrow() {
            match item {
                Item::Label(label, _, font, text, color) if self.handles.label(*label) == control => {
                    canvas.text(&self.fonts, *font, area.inset(LABEL_MARGIN), text, *color);
                }
                Item::Link(_, text, action) if self.handles.button(*action) == control => {
                    canvas.text(&self.fonts, Font::Small, area.inset(LABEL_MARGIN), text, p.link);
                    if focused {
                        canvas.outline(area, 1, p.link);
                    }
                }
                Item::Language(_) if self.handles.button(Action::Language) == control => {
                    canvas.fill(area, layout::SIDEBAR);
                    let mut place = area.inset(LABEL_MARGIN);
                    for (text, color) in layout::language_parts() {
                        canvas.text(&self.fonts, Font::Small, place, text, color);
                        place.x += canvas::measure(self.window, &self.fonts, Font::Small, text, i32::MAX / 2).0;
                    }
                    if focused {
                        canvas.outline(area, 1, layout::WHITE);
                    }
                }
                Item::Button {
                    text,
                    action,
                    primary,
                    enabled,
                    ..
                } if self.handles.button(*action) == control => {
                    let hover = self.hover.get() == Some(*action);
                    let (fill, color, border) = match (*primary, *enabled) {
                        (true, false) => (p.disabled, p.disabled_text, p.disabled),
                        (true, true) if hover => (p.accent_hover, layout::WHITE, p.accent_hover),
                        (true, true) => (p.accent, layout::WHITE, p.accent),
                        (false, _) if hover => (p.footer, p.text, p.border),
                        (false, _) => (p.page, p.text, p.border),
                    };
                    canvas.framed(area, fill, border);
                    if focused {
                        let ring = if *primary { layout::WHITE } else { p.link };
                        canvas.outline(area.inset(self.s(2.0)), self.s(2.0), ring);
                    }
                    let (w, h) = canvas::measure(self.window, &self.fonts, Font::Body, text, i32::MAX / 2);
                    let inner = Rect::new((area.w - w) / 2, (area.h - h) / 2, w, h);
                    canvas.text(&self.fonts, Font::Body, inner, text, color);
                }
                _ => {}
            }
        }
        canvas.present(draw.hDC);
    }

    /// Windows egna kryssrutor har svart text även i mörkt läge, så där ritas de här.
    fn draw_check(&self, draw: &NMCUSTOMDRAW) {
        let Some(index) = self.handles.checks.iter().position(|&c| c == draw.hdr.hwndFrom) else {
            return;
        };
        let area = Rect::new(0, 0, draw.rc.right, draw.rc.bottom);
        let canvas = Canvas::new(draw.hdc, area.w, area.h);
        let p = self.palette;
        canvas.fill(area, p.page);
        let side = self.s(13.0);
        let check = Rect::new(0, (area.h - side) / 2, side, side);
        if self.checked(index) {
            canvas.fill(check, p.accent);
            let (w, h) = canvas::measure(self.window, &self.fonts, Font::Small, "✓", side * 2);
            let mark = Rect::new(check.x + (side - w) / 2, check.y + (side - h) / 2, w, h);
            canvas.text(&self.fonts, Font::Small, mark, "✓", layout::WHITE);
        } else {
            canvas.framed(check, p.page, p.border);
        }
        let text = layout::checkboxes()[index];
        let (w, h) = canvas::measure(self.window, &self.fonts, Font::Body, text, i32::MAX / 2);
        let label = Rect::new(side + self.s(4.0), (area.h - h) / 2, w, h);
        canvas.text(&self.fonts, Font::Body, label, text, p.text);
        if self.shows_focus(draw.hdr.hwndFrom) {
            canvas.outline(label.inset(-1), 1, p.link);
        }
        canvas.present(draw.hdc);
    }

    /// Om kontrollen har fokus och tangentbordet används, så att det ska synas.
    fn shows_focus(&self, control: HWND) -> bool {
        // SAFETY: kontrollen är vår.
        unsafe {
            GetFocus() == control && SendMessageW(control, WM_QUERYUISTATE, None, None).0 as u32 & UISF_HIDEFOCUS == 0
        }
    }

    fn set_hover(&self, action: Option<Action>) {
        let old = self.hover.replace(action);
        if old == action {
            return;
        }
        for changed in [old, action].into_iter().flatten() {
            // SAFETY: kontrollen är vår.
            let _ = unsafe { InvalidateRect(Some(self.handles.button(changed)), None, false) };
        }
        // SAFETY: fönstret är vårt. Kontrollerna säger inte till när muspekaren lämnar dem, så det kontrolleras.
        unsafe {
            if action.is_some() {
                SetTimer(Some(self.window), TIMER_HOVER, 50, None);
            } else {
                let _ = KillTimer(Some(self.window), TIMER_HOVER);
            }
        }
    }

    fn check_hover(&self) {
        let mut point = POINT::default();
        // SAFETY: utparametern lever under anropet.
        let under = unsafe {
            let _ = GetCursorPos(&mut point);
            WindowFromPoint(point)
        };
        self.set_hover(self.handles.action(under));
    }

    /// Ramen runt textfältet hör till fältet för användaren.
    fn click(&self, x: i32, y: i32) {
        if self.controls.get().is_some_and(|c| c.field.contains(x, y)) {
            // SAFETY: kontrollen är vår.
            let _ = unsafe { SetFocus(Some(self.handles.field)) };
        }
    }

    /// Hand över knappar och länkar. Falskt = standardmarkören.
    fn set_cursor(&self, under: HWND) -> bool {
        let action = self.handles.action(under);
        self.set_hover(action);
        if action.is_none() {
            return false;
        }
        // SAFETY: standardmarkörer behöver inte frigöras.
        unsafe {
            let Ok(cursor) = LoadCursorW(None, IDC_HAND) else {
                return false;
            };
            SetCursor(Some(cursor));
        }
        true
    }

    /// Kommer ihåg fokus när fönstret blir inaktivt.
    fn save_focus(&self) {
        // SAFETY: anropen saknar förkrav.
        unsafe {
            let focus = GetFocus();
            if IsChild(self.window, focus).as_bool() {
                self.focus.set(focus);
            }
        }
    }

    /// Fönstret självt har inget att styra, så fokus lämnas vidare till kontrollen som hade det.
    fn restore_focus(&self) {
        let focus = self.focus.get();
        // SAFETY: handtaget är vårt eller tomt.
        unsafe {
            if IsChild(self.window, focus).as_bool() && IsWindowEnabled(focus).as_bool() {
                let _ = SetFocus(Some(focus));
            }
        }
    }

    fn command(&self, wparam: WPARAM, lparam: LPARAM) {
        let (id, code) = (wparam.0 & 0xFFFF, (wparam.0 >> 16) as u32);
        match id {
            // Enter gäller knappen som har fokus, annars sidans huvudknapp.
            id if id == IDOK.0 as usize => {
                // SAFETY: anropet saknar förkrav.
                let focused = self.handles.action(unsafe { GetFocus() });
                self.act(focused.unwrap_or(Action::Primary));
            }
            id if id == IDCANCEL.0 as usize => self.cancel(),
            ID_FIELD if code == EN_CHANGE => self.field_changed(),
            ID_FIELD if code == EN_SETFOCUS || code == EN_KILLFOCUS => self.redraw(),
            _ if code == BN_CLICKED => {
                if let Some(action) = self.handles.action(HWND(lparam.0 as *mut _)) {
                    self.act(action);
                }
            }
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
            WM_COMMAND => wizard.command(wparam, lparam),
            WM_CLOSE => wizard.cancel(),
            WM_LBUTTONDOWN => {
                let (x, y) = point();
                wizard.click(x, y);
            }
            WM_SETCURSOR if wizard.set_cursor(HWND(wparam.0 as *mut _)) => return LRESULT(1),
            WM_ACTIVATE if wparam.0 as u32 & 0xFFFF == WA_INACTIVE => wizard.save_focus(),
            WM_SETFOCUS => wizard.restore_focus(),
            WM_DRAWITEM => {
                // SAFETY: Windows skickar en giltig struktur som lever under meddelandet.
                wizard.draw_control(unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) });
                return LRESULT(1);
            }
            WM_NOTIFY if wizard.dark => {
                // SAFETY: strukturen börjar alltid med NMHDR, och vid NM_CUSTOMDRAW från en knapp är den NMCUSTOMDRAW.
                unsafe {
                    let draw = lparam.0 as *const NMCUSTOMDRAW;
                    if (*draw).hdr.code != NM_CUSTOMDRAW || (*draw).dwDrawStage != CDDS_PREPAINT {
                        return LRESULT(CDRF_DODEFAULT as isize);
                    }
                    wizard.draw_check(&*draw);
                }
                return LRESULT(CDRF_SKIPDEFAULT as isize);
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT if wizard.dark => {
                let dc = HDC(wparam.0 as *mut _);
                // SAFETY: enhetskontexten kommer från Windows.
                unsafe {
                    SetTextColor(dc, colorref(wizard.palette.text));
                    SetBkColor(dc, colorref(wizard.palette.page));
                }
                return LRESULT(wizard.page_brush.0 as isize);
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
        register_class(&class)?;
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

fn open(file: &Path) {
    // SAFETY: strängarna lever under anropet.
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(file), None, None, SW_SHOWNORMAL) };
}
