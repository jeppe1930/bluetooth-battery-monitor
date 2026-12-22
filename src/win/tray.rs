//! Ikonen i aktivitetsfältet.
//!
//! Arbetstråden läser enheterna och skickar färdiga uppdateringar till fönstertråden, som äger ikon och meny.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFY_ICON_DATA_FLAGS,
    NOTIFY_ICON_MESSAGE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR, w};

use super::{Result, logger};
use crate::logic::low_battery::LowBattery;
use crate::logic::record::Log;
use crate::logic::{Device, icon, lowest, text};

/// Installern hittar en körande app via fönsterklassen.
pub const WINDOW_CLASS: PCWSTR = w!("BluetoothBatteryMonitorTray");
const REFRESH: Duration = Duration::from_secs(60);
const WM_TRAY: u32 = WM_APP + 1;
const WM_UPDATE: u32 = WM_APP + 2;
const ID_REFRESH: usize = 1;
const ID_QUIT: usize = 2;

/// Allt som fönstertråden behöver efter en läsning.
struct Update {
    level: Option<u8>,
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
    updates: Receiver<Update>,
    refresh: Sender<()>,
}

thread_local! {
    static TRAY: RefCell<Option<&'static Tray>> = const { RefCell::new(None) };
}

/// Kör tills användaren väljer "Avsluta". `source` läser enheterna och anropas på en egen tråd;
/// argumentet är sant när användaren själv bett om en uppdatering.
pub fn run(source: impl FnMut(bool) -> Result<Vec<Device>> + Send + 'static) -> Result<()> {
    let log = logger::get();
    log.info(
        "app_start",
        &[("refresh_seconds", REFRESH.as_secs().to_owned().cast_signed().into())],
    );

    let window = create_window()?;
    let (update_tx, updates) = mpsc::channel();
    let (refresh, refresh_rx) = mpsc::channel();
    // SAFETY: strängen är statisk.
    let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    // Lever lika länge som processen, så att fönsterproceduren kan hålla en referens.
    let tray: &'static Tray = Box::leak(Box::new(Tray {
        window,
        taskbar_created,
        icon: Cell::new(create_icon(None)?),
        tooltip: RefCell::new("Bluetooth Battery Monitor".into()),
        menu: RefCell::new(text::menu_lines(&[])),
        updates,
        refresh,
    }));
    TRAY.set(Some(tray));
    // SAFETY: fönstret är vårt. Behövs för att få meddelandet även om appen körs med högre behörighet.
    let _ = unsafe { ChangeWindowMessageFilterEx(window, taskbar_created, MSGFLT_ALLOW, None) };
    tray.show();

    // HWND får inte flyttas mellan trådar som typ, men PostMessage får anropas från vilken tråd som helst.
    let target = window.0 as usize;
    thread::Builder::new().name("poller".into()).spawn(move || {
        poll(source, &refresh_rx, |update| {
            if update_tx.send(update).is_ok() {
                // SAFETY: ett ogiltigt fönster ger bara ett fel.
                let _ = unsafe { PostMessageW(Some(HWND(target as *mut c_void)), WM_UPDATE, WPARAM(0), LPARAM(0)) };
            }
        });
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

fn poll(mut source: impl FnMut(bool) -> Result<Vec<Device>>, refresh: &Receiver<()>, mut publish: impl FnMut(Update)) {
    let log = logger::get();
    let mut low = LowBattery::default();
    let mut force = false;
    loop {
        match source(force) {
            Ok(devices) => publish(summarize(&devices, &mut low)),
            Err(error) => log.error("refresh_failed", &[("error", error.to_string().into())]),
        }
        force = match refresh.recv_timeout(REFRESH) {
            Ok(()) => {
                while refresh.try_recv().is_ok() {} // flera klick ger en uppdatering
                true
            }
            Err(RecvTimeoutError::Timeout) => false,
            Err(RecvTimeoutError::Disconnected) => return,
        };
    }
}

fn summarize(devices: &[Device], low: &mut LowBattery) -> Update {
    let log = logger::get();
    let level = lowest(devices);
    log.info(
        "refresh_done",
        &[
            ("devices", devices.len().into()),
            (
                "with_battery",
                devices.iter().filter(|d| d.battery.is_some()).count().into(),
            ),
            ("lowest", level.into()),
        ],
    );
    let notes = low
        .update(devices)
        .into_iter()
        .map(|(device, battery)| {
            log.warning(
                "low_battery",
                &[("device", device.name.as_str().into()), ("battery", battery.into())],
            );
            (device.name.clone(), text::notification(&device.name, battery))
        })
        .collect();
    Update {
        level,
        tooltip: text::tooltip(devices),
        menu: text::menu_lines(devices),
        notes,
    }
}

impl Tray {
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
        match create_icon(update.level) {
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

        for (device, message) in update.notes {
            let sent = self.notify_icon(NIM_MODIFY, NIF_INFO, |data| {
                data.szInfo = text::fixed_utf16(&message);
                data.szInfoTitle = text::fixed_utf16(text::NOTIFY_TITLE);
            });
            if !sent {
                log.error("notify_failed", &[("device", device.into())]);
            }
        }
    }

    fn open_menu(&self) -> Result<()> {
        let lines = self.menu.borrow().clone();
        let menu = Menu::new()?;
        for line in &lines {
            menu.add(line, 0, false)?;
        }
        menu.add_separator()?;
        menu.add(text::MENU_REFRESH, ID_REFRESH, true)?;
        menu.add(text::MENU_QUIT, ID_QUIT, true)?;

        let mut point = POINT::default();
        // SAFETY: fönstret och menyn är våra och lever under anropen. Fönstret måste ligga överst,
        // annars stängs inte menyn när användaren klickar utanför.
        let chosen = unsafe {
            let _ = SetForegroundWindow(self.window);
            GetCursorPos(&mut point)?;
            let flags = TPM_RIGHTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD;
            TrackPopupMenuEx(menu.0, flags.0, point.x, point.y, self.window, None).0
        };
        match usize::try_from(chosen) {
            Ok(ID_REFRESH) => {
                logger::get().info("manual_refresh", &[]);
                let _ = self.refresh.send(());
            }
            Ok(ID_QUIT) => {
                logger::get().info("quit_requested", &[]);
                // SAFETY: körs på fönstertråden.
                unsafe { PostQuitMessage(0) };
            }
            _ => {}
        }
        Ok(())
    }
}

extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Referensen kopieras ut, så inget lån är aktivt medan meddelandet hanteras.
    if let Some(tray) = TRAY.with_borrow(|t| *t) {
        match message {
            WM_TRAY => {
                if lparam.0 as u32 == WM_RBUTTONUP
                    && let Err(error) = tray.open_menu()
                {
                    logger::get().error("menu_failed", &[("error", error.to_string().into())]);
                }
                return LRESULT(0);
            }
            WM_UPDATE => {
                while let Ok(update) = tray.updates.try_recv() {
                    tray.apply(update);
                }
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
                return LRESULT(0);
            }
            m if m == tray.taskbar_created => {
                tray.show();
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
        if RegisterClassExW(&class) == 0 {
            return Err(windows::core::Error::from_thread().into());
        }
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

fn create_icon(level: Option<u8>) -> Result<HICON> {
    // SAFETY: anropet saknar förkrav.
    let size = usize::try_from(unsafe { GetSystemMetrics(SM_CXICON) }).unwrap_or(32);
    let image = icon::draw_scaled(level, size);
    let side = image.size as i32;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            biHeight: -side, // uppifrån och ned
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: DIB-sektionen är side*side*4 byte, precis som bilden. CreateIconIndirect kopierar
    // bitmapparna, så de kan frigöras direkt efteråt.
    unsafe {
        let mut bits: *mut c_void = std::ptr::null_mut();
        let color = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let target = std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), image.size * image.size);
        for (out, [r, g, b, a]) in target.iter_mut().zip(image.rgba.as_chunks::<4>().0) {
            *out = [*b, *g, *r, *a];
        }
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
