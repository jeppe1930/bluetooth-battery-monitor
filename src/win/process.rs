//! Sökvägar och hjälpprocesser utan konsolfönster.

use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS, HWND, LPARAM, SetHandleInformation, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE};
use windows::core::PWSTR;

use super::{Result, files, tray};
use crate::logic::lang::tr;

const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Mappen som programmet ligger i.
pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_default()
}

/// Kör ett PowerShell-skript dolt och returnerar dess stdout. Fel vid timeout eller felkod.
pub fn powershell(script: &str, timeout: Duration) -> Result<String> {
    let mut child = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("powershell kunde inte köras: {e}"))?;
    // Läs båda strömmarna samtidigt, annars kan en full pipe låsa PowerShell.
    let stdout = read_all(child.stdout.take());
    let stderr = read_all(child.stderr.take());

    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!(
                "powershell kunde inte köras: ingen respons efter {} s",
                timeout.as_secs()
            )
            .into());
        }
        thread::sleep(Duration::from_millis(20));
    };
    let (stdout, stderr) = (stdout.join().unwrap_or_default(), stderr.join().unwrap_or_default());
    if !status.success() {
        return Err(format!("powershell exit {}: {}", status.code().unwrap_or(-1), stderr.trim()).into());
    }
    Ok(stdout)
}

/// Startar ett program som ska leva vidare efter oss.
pub fn start_detached(program: &Path, working_dir: &Path) -> Result<()> {
    keep_std_handles();
    Command::new(program)
        .current_dir(working_dir)
        .creation_flags(DETACHED_PROCESS)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}

/// Kör ett PowerShell-skript som lever vidare efter oss.
pub fn powershell_detached(script: &str) -> Result<()> {
    keep_std_handles();
    let start = |extra: u32| {
        Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            // Inte appmappen: en process låser sin arbetskatalog, och skriptet kan vara till för att radera den.
            .current_dir(std::env::temp_dir())
            // DETACHED_PROCESS fungerar inte med PowerShell.
            .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | extra)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    };
    // Alla jobb tillåter inte att en process bryter sig ur.
    start(CREATE_BREAKAWAY_FROM_JOB).or_else(|_| start(0))?;
    Ok(())
}

/// Hindrar att våra egna std-handtag ärvs. Annars väntar t.ex. `install.sh | tee` tills appen avslutas.
fn keep_std_handles() {
    for id in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: ändrar bara arvsflaggan. Saknas handtaget ger anropet ett fel.
        unsafe {
            if let Ok(handle) = GetStdHandle(id) {
                let _ = SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0));
            }
        }
    }
}

/// Avslutar alla andra körande instanser av just den här exe-filen och väntar tills de är borta.
pub fn stop(exe: &Path) -> Result<()> {
    let name = exe.file_name().unwrap_or_default().to_string_lossy().into_owned();
    for pid in pids_named(&name)?.into_iter().filter(|&pid| pid != std::process::id()) {
        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
        // SAFETY: handtaget ägs av `Handle` och stängs där.
        let Ok(process) = (unsafe { OpenProcess(access, false, pid) }).map(Handle) else {
            continue; // avslutad under tiden, eller någon annans
        };
        if !process.image().is_some_and(|image| files::same(&image, exe)) {
            continue;
        }
        close_tray(pid);
        if process.wait(Duration::from_secs(3)) {
            continue;
        }
        // SAFETY: handtaget är giltigt och har rätt behörighet.
        unsafe { TerminateProcess(process.0, 1) }?;
        if !process.wait(Duration::from_secs(5)) {
            return Err(tr!("{name} (pid {pid}) avslutades inte", "{name} (pid {pid}) did not exit").into());
        }
    }
    Ok(())
}

fn close_tray(pid: u32) {
    let mut window: Option<HWND> = None;
    // SAFETY: fönsterhandtagen används bara för frågor och ett postat meddelande.
    unsafe {
        while let Ok(next) = FindWindowExW(None, window, tray::WINDOW_CLASS, None) {
            let mut owner = 0;
            GetWindowThreadProcessId(next, Some(&mut owner));
            if owner == pid {
                let _ = PostMessageW(Some(next), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            window = Some(next);
        }
    }
}

fn pids_named(name: &str) -> Result<Vec<u32>> {
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut pids = Vec::new();
    // SAFETY: `entry` har rätt storlek angiven och lever under anropen.
    unsafe {
        let snapshot = Handle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?);
        let mut more = Process32FirstW(snapshot.0, &mut entry);
        while more.is_ok() {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            if String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case(name) {
                pids.push(entry.th32ProcessID);
            }
            more = Process32NextW(snapshot.0, &mut entry);
        }
    }
    Ok(pids)
}

struct Handle(HANDLE);

impl Handle {
    fn image(&self) -> Option<PathBuf> {
        let mut buffer = vec![0u16; 32_768];
        let mut len = buffer.len() as u32;
        // SAFETY: `len` är buffertens längd.
        unsafe { QueryFullProcessImageNameW(self.0, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len) }.ok()?;
        Some(String::from_utf16_lossy(&buffer[..len as usize]).into())
    }

    /// Sant om processen avslutades i tid.
    fn wait(&self, timeout: Duration) -> bool {
        // SAFETY: handtaget är giltigt.
        unsafe { WaitForSingleObject(self.0, timeout.as_millis() as u32) == WAIT_OBJECT_0 }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: handtaget ägs av oss och stängs en gång.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn read_all(stream: Option<impl Read + Send + 'static>) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut stream) = stream {
            let _ = stream.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    })
}
