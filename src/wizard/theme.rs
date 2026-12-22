//! Ljust eller mörkt läge, efter användarens val i Windows.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::core::BOOL;
use windows_registry::CURRENT_USER;

pub fn is_dark() -> bool {
    CURRENT_USER
        .open("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
        .and_then(|key| key.get_u32("AppsUseLightTheme"))
        .is_ok_and(|light| light == 0)
}

/// Saknas i äldre Windows 10. Då förblir namnlisten ljus.
pub fn use_dark_title_bar(window: HWND) {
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
