//! Mappar, diskutrymme, rättigheter och genvägar.

use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;

use windows::Win32::Storage::FileSystem::{
    FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_FLAG_BACKUP_SEMANTICS, GetDiskFreeSpaceExW,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface};

use super::Result;

/// Samma mapp? Löser upp länkar och kortnamn när båda finns, annars jämförs texten utan skiftläge.
pub fn same(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => folded(a) == folded(b),
    }
}

fn folded(path: &Path) -> String {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    path.to_string_lossy().trim_end_matches('\\').to_lowercase()
}

/// Om en fil (eller undermapp) får skapas i mappen. Frågar Windows utan att skriva något.
pub fn can_create_in(dir: &Path, subdirectory: bool) -> bool {
    let access = if subdirectory {
        FILE_ADD_SUBDIRECTORY
    } else {
        FILE_ADD_FILE
    };
    OpenOptions::new()
        .access_mode(access.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(dir)
        .is_ok()
}

pub fn free_bytes(dir: &Path) -> Result<u64> {
    let mut free = 0;
    // SAFETY: strängen och utparametern lever under anropet.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(dir), Some(&mut free), None, None) }?;
    Ok(free)
}

/// Förbereder tråden för COM (genvägar och mappväljaren).
pub fn init_com() {
    // SAFETY: anropas först på en egen tråd. Redan initierad är inget fel.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

/// Kräver `init_com` på tråden.
pub fn create_shortcut(link: &Path, target: &Path, arguments: &str, working_dir: &Path) -> Result<()> {
    if let Some(folder) = link.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // SAFETY: strängarna lever under anropen, som kopierar dem.
    unsafe {
        let shell_link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shell_link.SetPath(&HSTRING::from(target))?;
        shell_link.SetArguments(&HSTRING::from(arguments))?;
        shell_link.SetWorkingDirectory(&HSTRING::from(working_dir))?;
        shell_link.cast::<IPersistFile>()?.Save(&HSTRING::from(link), true)?;
    }
    Ok(())
}
