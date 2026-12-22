//! Mörkt läge för det som Windows ritar: menyer, namnlister och meddelanderutor.

use std::cell::Cell;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, EndPaint, FillRect, HBRUSH, HDC, PAINTSTRUCT, SetBkColor, SetTextColor,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Controls::SetWindowTheme;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCSTR, w};
use windows_registry::LOCAL_MACHINE;

/// Första versionen (Windows 10 1903) där funktionen nedan finns med den här betydelsen.
const FIRST_BUILD: u32 = 18362;
const SET_PREFERRED_APP_MODE: usize = 135;
const FORCE_DARK: i32 = 2;

/// Gör programmets menyer mörka, oavsett läget i Windows. Anropas innan något fönster skapas.
///
/// Windows har ingen dokumenterad funktion för det. Den här används av bland annat Utforskaren. Saknas den blir
/// menyerna ljusa, men allt fungerar.
pub fn use_for_app() {
    let build = LOCAL_MACHINE
        .open("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion")
        .and_then(|key| key.get_string("CurrentBuildNumber"))
        .ok()
        .and_then(|build| build.parse::<u32>().ok());
    if build.is_none_or(|build| build < FIRST_BUILD) {
        return;
    }
    // SAFETY: från och med FIRST_BUILD är ordningstalet SetPreferredAppMode, som tar och returnerar ett heltal.
    unsafe {
        if let Ok(library) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
            && let Some(function) = GetProcAddress(library, PCSTR(std::ptr::without_provenance(SET_PREFERRED_APP_MODE)))
        {
            let set_mode: extern "system" fn(i32) -> i32 = std::mem::transmute(function);
            set_mode(FORCE_DARK);
        }
    }
}

/// Saknas i äldre Windows 10. Då förblir namnlisten ljus.
pub fn title_bar(window: HWND) {
    let on = BOOL(1);
    // SAFETY: attributet är en BOOL som lever under anropet.
    let _ = unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const on).cast(),
            size_of::<BOOL>() as u32,
        )
    };
}

#[derive(Clone, Copy)]
struct Colors {
    background: HBRUSH,
    page: COLORREF,
    text: COLORREF,
}

thread_local! {
    /// Gäller medan `message_box` visar en ruta.
    static COLORS: Cell<Option<Colors>> = const { Cell::new(None) };
}

/// En vanlig meddelanderuta, men i de här färgerna. Windows egen är alltid ljus.
pub fn message_box(
    owner: HWND,
    title: &str,
    text: &str,
    style: MESSAGEBOX_STYLE,
    page: COLORREF,
    foreground: COLORREF,
) -> MESSAGEBOX_RESULT {
    // SAFETY: haken gäller bara den här tråden och tas bort efteråt. Penseln lever lika länge som processen, och
    // strängarna under anropet.
    unsafe {
        COLORS.set(Some(Colors {
            background: CreateSolidBrush(page),
            page,
            text: foreground,
        }));
        let hook = SetWindowsHookExW(WH_CBT, Some(on_activate), None, GetCurrentThreadId());
        let answer = MessageBoxW(Some(owner), &HSTRING::from(text), &HSTRING::from(title), style);
        if let Ok(hook) = hook {
            let _ = UnhookWindowsHookEx(hook);
        }
        answer
    }
}

/// Rutan och dess knappar finns, men har inte visats än.
extern "system" fn on_activate(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let window = HWND(wparam.0 as *mut _);
    // SAFETY: vid HCBT_ACTIVATE skickar Windows ett giltigt fönster. Samma koppling två gånger ersätter bara den första.
    unsafe {
        let mut class = [0; 16];
        let length = if code == HCBT_ACTIVATE as i32 {
            GetClassNameW(window, &mut class) as usize
        } else {
            0
        };
        if String::from_utf16_lossy(&class[..length]) == "#32770" {
            title_bar(window);
            let mut button = None;
            while let Ok(found) = FindWindowExW(Some(window), button, w!("Button"), None) {
                let _ = SetWindowTheme(found, w!("DarkMode_Explorer"), None);
                button = Some(found);
            }
            let _ = SetWindowSubclass(window, Some(box_proc), 1, 0);
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

extern "system" fn box_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    // SAFETY: argumenten kommer direkt från Windows, och BeginPaint och EndPaint hör ihop.
    unsafe {
        let Some(colors) = COLORS.get() else {
            return DefSubclassProc(window, message, wparam, lparam);
        };
        match message {
            // Rutan ritar annars en vit yta och en grå list själv. Text och ikon är egna kontroller.
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(window, &mut paint);
                let mut area = RECT::default();
                let _ = GetClientRect(window, &mut area);
                FillRect(dc, &area, colors.background);
                let _ = EndPaint(window, &paint);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                let dc = HDC(wparam.0 as *mut _);
                SetTextColor(dc, colors.text);
                SetBkColor(dc, colors.page);
                LRESULT(colors.background.0 as isize)
            }
            _ => DefSubclassProc(window, message, wparam, lparam),
        }
    }
}
