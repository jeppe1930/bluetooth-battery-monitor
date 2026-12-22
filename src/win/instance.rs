//! En instans per Windows-session.

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::w;

use super::logger;
use crate::logic::record::Log;

/// Mutexen släpps när värdet försvinner.
pub struct Instance(Option<HANDLE>);

impl Instance {
    /// None om en annan instans redan körs.
    pub fn acquire() -> Option<Self> {
        // SAFETY: namnet är en statisk nollavslutad sträng, och GetLastError läses direkt efter anropet.
        let (created, last_error) = unsafe {
            let created = CreateMutexW(None, false, w!("Local\\BluetoothBatteryMonitor.SingleInstance"));
            (created, GetLastError())
        };
        match created {
            Ok(handle) => {
                let instance = Self(Some(handle));
                (last_error != ERROR_ALREADY_EXISTS).then_some(instance)
            }
            Err(error) => {
                // Kan inte avgöra, så hellre starta än att blockera appen.
                logger::get().warning(
                    "mutex_create_failed",
                    &[("winerror", i64::from(error.code().0 & 0xFFFF).into())],
                );
                Some(Self(None))
            }
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        if let Some(handle) = self.0 {
            // SAFETY: handtaget ägs av oss och stängs en gång.
            let _ = unsafe { CloseHandle(handle) };
        }
    }
}
