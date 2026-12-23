//! Batterinivån bredvid klockan på valda skärmar.
//!
//! Windows visar bara appars ikoner på huvudskärmen, och gömmer dem ofta bakom en pil. Därför ligger ett litet eget
//! fönster ovanpå aktivitetsfältet. Det är inte en del av Utforskaren och kan inte påverka den.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetMonitorInfoW, HBITMAP, HGDIOBJ,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Controls::{
    NMHDR, SetWindowTheme, TOOLTIPS_CLASSW, TTF_IDISHWND, TTF_SUBCLASS, TTM_ADDTOOLW, TTM_SETMAXTIPWIDTH,
    TTM_UPDATETIPTEXTW, TTN_SHOW, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PWSTR, w};

use super::screens::Bar;
use super::{Result, register_class};
use crate::logic::icon;
use crate::logic::screens::{Area, place, scaled};

pub struct Badge {
    bar: Bar,
    window: HWND,
    tooltip: HWND,
    /// Platsen där fönstret syns just nu.
    shown: Cell<Option<Area>>,
    level: Cell<(Option<u8>, u8)>,
    /// Texten som tooltipen pekar på.
    text: RefCell<HSTRING>,
}

impl Badge {
    /// Klick skickas till `owner` som meddelandet `callback`, på samma sätt som från den vanliga ikonen.
    pub fn new(bar: Bar, owner: HWND, callback: u32) -> Result<Self> {
        let style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        // SAFETY: klassen och namnen är giltiga under anropen. Fönstren förstörs i Drop.
        unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: w!("BluetoothBatteryMonitorBadge"),
                cbWndExtra: size_of::<usize>() as i32,
                ..Default::default()
            };
            register_class(&class)?;
            let window = CreateWindowExW(
                style,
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
            )?;
            SetWindowLongPtrW(window, GWLP_USERDATA, owner.0 as isize);
            SetWindowLongPtrW(window, WINDOW_LONG_PTR_INDEX(0), callback as isize);
            let tooltip = CreateWindowExW(
                WS_EX_TOPMOST,
                TOOLTIPS_CLASSW,
                None,
                WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX),
                0,
                0,
                0,
                0,
                Some(window),
                None,
                Some(instance),
                None,
            )
            .unwrap_or_default();
            let badge = Self {
                bar,
                window,
                tooltip,
                shown: Cell::default(),
                level: Cell::new((None, 0)),
                text: RefCell::default(),
            };
            let _ = SetWindowTheme(tooltip, w!("DarkMode_Explorer"), None);
            badge.tell_tooltip(TTM_ADDTOOLW);
            // Krävs för att radbrytningar ska gälla.
            SendMessageW(tooltip, TTM_SETMAXTIPWIDTH, None, Some(LPARAM(1000)));
            Ok(badge)
        }
    }

    fn tell_tooltip(&self, message: u32) {
        let text = self.text.borrow().clone();
        let info = TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_IDISHWND | TTF_SUBCLASS,
            hwnd: self.window,
            uId: self.window.0 as usize,
            lpszText: PWSTR(text.as_ptr().cast_mut()),
            ..Default::default()
        };
        // SAFETY: strukturen och texten lever under anropet, och kontrollen kopierar texten.
        unsafe { SendMessageW(self.tooltip, message, None, Some(LPARAM(&raw const info as isize))) };
    }

    pub fn set(&self, level: Option<u8>, red_limit: u8, text: &str) {
        let text = HSTRING::from(text);
        if *self.text.borrow() != text {
            self.text.replace(text.clone());
            self.tell_tooltip(TTM_UPDATETIPTEXTW);
            // SAFETY: strängen lever under anropet. Namnet läses av skärmläsare.
            let _ = unsafe { SetWindowTextW(self.window, &text) };
        }
        if self.level.replace((level, red_limit)) != (level, red_limit)
            && let Some(area) = self.shown.get()
        {
            self.draw(area);
        }
    }

    /// Följer aktivitetsfältet: flyttar med det, håller sig överst, och döljs när något annat täcker fältet, som en
    /// film i helskärm. Falskt om fältet inte finns längre.
    pub fn follow(&self) -> bool {
        let Some((bar, clock)) = self.bar.position() else {
            self.hide();
            return false;
        };
        let dpi = self.bar.dpi();
        let Some(area) = place(bar, clock, dpi) else {
            self.hide();
            return true;
        };
        let y = i32::midpoint(area.top, area.bottom);
        let beside = [area.left - scaled(4, dpi), area.right + scaled(4, dpi)].map(|x| at(x, y));
        if beside.iter().any(|over| *over == self.bar.window()) {
            if self.shown.replace(Some(area)) != Some(area) {
                self.draw(area);
            }
            let center = at(i32::midpoint(area.left, area.right), y);
            if center != self.window && !is_ours(center) {
                self.raise();
            }
        } else if !beside.into_iter().any(is_ours) {
            self.hide();
        }
        true
    }

    fn raise(&self) {
        // SAFETY: fönstret är vårt.
        let _ = unsafe {
            SetWindowPos(
                self.window,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        };
    }

    fn hide(&self) {
        if self.shown.take().is_some() {
            // SAFETY: fönstret är vårt.
            let _ = unsafe { ShowWindow(self.window, SW_HIDE) };
        }
    }

    fn draw(&self, area: Area) {
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let (level, red_limit) = self.level.get();
        let image = icon::draw_scaled(level, red_limit, scaled(24, self.bar.dpi()) as usize);
        let side = image.size as i32;
        // Nästan genomskinligt, men inte helt: då går klick på kanten till fönstret under.
        let mut pixels = vec![[0, 0, 0, 1]; (width * height) as usize];
        let (left, top) = ((width - side) / 2, (height - side) / 2);
        for (i, &[r, g, b, a]) in image.rgba.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (left + i as i32 % side, top + i as i32 / side);
            if a > 0 && (0..width).contains(&x) && (0..height).contains(&y) {
                let dimmed = |c: u8| (u16::from(c) * u16::from(a) / 255) as u8;
                pixels[(y * width + x) as usize] = [dimmed(b), dimmed(g), dimmed(r), a];
            }
        }
        // SAFETY: allt som skapas frigörs här, och bitmappen väljs bort först. Windows kopierar innehållet.
        unsafe {
            let Ok(bitmap) = create_bitmap(width, height, &pixels) else {
                return;
            };
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, HGDIOBJ(bitmap.0));
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
                ..Default::default()
            };
            let _ = UpdateLayeredWindow(
                self.window,
                None,
                Some(&POINT {
                    x: area.left,
                    y: area.top,
                }),
                Some(&SIZE { cx: width, cy: height }),
                Some(dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            SelectObject(dc, old);
            let _ = DeleteDC(dc);
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
        }
    }
}

impl Drop for Badge {
    fn drop(&mut self) {
        // SAFETY: fönstren är våra och används inte längre.
        unsafe {
            let _ = DestroyWindow(self.tooltip);
            let _ = DestroyWindow(self.window);
        }
    }
}

/// Toppfönstret som syns i en punkt på skärmen.
fn at(x: i32, y: i32) -> HWND {
    // SAFETY: anropen saknar förkrav.
    unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) }
}

fn is_ours(window: HWND) -> bool {
    let mut process = 0;
    // SAFETY: utparametern lever under anropet.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut process));
        process == GetCurrentProcessId()
    }
}

/// Bild rad för rad uppifrån, med färgerna i ordningen blå, grön, röd, täckning. Anroparen frigör den.
pub fn create_bitmap(width: i32, height: i32, pixels: &[[u8; 4]]) -> Result<HBITMAP> {
    assert_eq!(pixels.len(), (width * height) as usize);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // uppifrån och ned
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: DIB-sektionen är width*height*4 byte, precis som bilden.
    unsafe {
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), pixels.len()).copy_from_slice(pixels);
        Ok(bitmap)
    }
}

/// Lägger förklaringen mitt över nivån, ovanför aktivitetsfältet (eller under, om fältet ligger överst på skärmen).
fn place_tooltip(badge: HWND, tooltip: HWND) -> Result<()> {
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut below, mut tip) = (RECT::default(), RECT::default());
    // SAFETY: fönstren är våra och strukturerna lever under anropen.
    unsafe {
        GetWindowRect(badge, &mut below)?;
        GetWindowRect(tooltip, &mut tip)?;
        GetMonitorInfoW(MonitorFromWindow(badge, MONITOR_DEFAULTTONEAREST), &mut monitor).ok()?;
        let screen = monitor.rcMonitor;
        let (width, height) = (tip.right - tip.left, tip.bottom - tip.top);
        let gap = scaled(8, GetDpiForWindow(badge));
        let x = (i32::midpoint(below.left, below.right) - width / 2)
            .min(screen.right - gap - width)
            .max(screen.left + gap);
        let above = below.top - gap - height;
        let y = if above < screen.top { below.bottom + gap } else { above };
        SetWindowPos(tooltip, Some(HWND_TOPMOST), x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE)?;
    }
    Ok(())
}

extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: argumenten kommer direkt från Windows, och värdena sattes när fönstret skapades.
    unsafe {
        match message {
            WM_LBUTTONUP | WM_RBUTTONUP => {
                let owner = HWND(GetWindowLongPtrW(window, GWLP_USERDATA) as *mut _);
                let callback = GetWindowLongPtrW(window, WINDOW_LONG_PTR_INDEX(0)) as u32;
                let _ = PostMessageW(Some(owner), callback, WPARAM(0), LPARAM(message as isize));
                LRESULT(0)
            }
            WM_NOTIFY => {
                let header = &*(lparam.0 as *const NMHDR);
                if header.code == TTN_SHOW && place_tooltip(window, header.hwndFrom).is_ok() {
                    LRESULT(1) // annars flyttar Windows den till muspekaren
                } else {
                    DefWindowProcW(window, message, wparam, lparam)
                }
            }
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            _ => DefWindowProcW(window, message, wparam, lparam),
        }
    }
}
