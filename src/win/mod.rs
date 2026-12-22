//! Windows-lagret.

pub mod ble;
pub mod devices;
pub mod files;
pub mod instance;
pub mod logger;
pub mod process;
pub mod settings;
pub mod tray;
pub mod update;

use windows::Win32::Foundation::ERROR_CLASS_ALREADY_EXISTS;
use windows::Win32::UI::WindowsAndMessaging::{RegisterClassExW, WNDCLASSEXW};

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;

/// Registrerar en fönsterklass. Att den redan finns är inget fel, då är det vår egen.
///
/// # Safety
/// Pekarna i `class` måste vara giltiga.
pub unsafe fn register_class(class: &WNDCLASSEXW) -> Result<()> {
    // SAFETY: anroparen ansvarar för pekarna.
    if unsafe { RegisterClassExW(class) } == 0 {
        let error = windows::core::Error::from_thread();
        if error.code() != ERROR_CLASS_ALREADY_EXISTS.to_hresult() {
            return Err(error.into());
        }
    }
    Ok(())
}
