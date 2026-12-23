//! Skärmarna och deras aktivitetsfält.

use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFOEXW, MonitorFromWindow};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_AutomationIdPropertyId,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowRect, MONITORINFOF_PRIMARY};
use windows::core::{BSTR, PCWSTR, w};
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

use super::Result;
use crate::logic::screens::{Area, Screen, scaled};

/// Ett aktivitetsfält och skärmen det ligger på.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bar {
    pub screen: Screen,
    /// Fönstret, som ett tal så att det kan skickas mellan trådar.
    window: usize,
    /// Fönstret med ikonerna och klockan. Finns bara på huvudskärmen.
    tray: Option<usize>,
    /// Klockans avstånd från högerkanten när `tray` saknas.
    clock: i32,
    /// Om Windows redan visar appens vanliga ikon här, för att användaren har dragit fram den.
    pub has_icon: bool,
}

fn area(window: HWND) -> Option<Area> {
    let mut rect = RECT::default();
    // SAFETY: ett ogiltigt fönster ger bara ett fel.
    unsafe { GetWindowRect(window, &mut rect) }.ok()?;
    Some(Area {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    })
}

impl Bar {
    /// Ett aktivitetsfält som inte finns, för tester av menyn.
    #[cfg(test)]
    pub fn fake(id: &str, primary: bool) -> Self {
        Self {
            screen: Screen {
                id: id.into(),
                name: format!("Skärm & {id}"),
                primary,
            },
            window: 0,
            tray: None,
            clock: 0,
            has_icon: false,
        }
    }

    pub fn window(&self) -> HWND {
        HWND(self.window as *mut _)
    }

    pub fn dpi(&self) -> u32 {
        // SAFETY: ett ogiltigt fönster ger 0.
        unsafe { GetDpiForWindow(self.window()) }.max(96)
    }

    /// Fältet och klockans vänsterkant just nu. None om fältet inte finns längre.
    pub fn position(&self) -> Option<(Area, i32)> {
        let bar = area(self.window())?;
        let clock = match self.tray {
            Some(tray) => area(HWND(tray as *mut _))?.left,
            None => bar.right - self.clock,
        };
        Some((bar, clock))
    }
}

/// Gör att tråden får riktiga pixlar på skärmar med olika skalning.
pub fn use_real_pixels() {
    // SAFETY: anropet saknar förkrav och gäller bara den här tråden.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// Alla aktivitetsfält, från vänster till höger. Tråden ska vara initierad för COM och använda `use_real_pixels`.
/// Kan ta en stund om Utforskaren är upptagen.
pub fn read() -> Vec<Bar> {
    let displays = displays().unwrap_or_default();
    let has_icon = has_icon();
    let mut bars: Vec<(i32, Bar)> = Vec::new();
    for (class, primary) in [(w!("Shell_TrayWnd"), true), (w!("Shell_SecondaryTrayWnd"), false)] {
        for window in windows_of(class) {
            let (Some(bar), Some((device, on_primary))) = (area(window), monitor(window)) else {
                continue;
            };
            let Some(display) = displays.iter().find(|d| d.device == device) else {
                continue;
            };
            // SAFETY: fönstret kom nyss från Windows. Är det borta ges ett fel.
            let tray = unsafe { FindWindowExW(Some(window), None, w!("TrayNotifyWnd"), None) }.ok();
            // SAFETY: ett ogiltigt fönster ger 0.
            let dpi = unsafe { GetDpiForWindow(window) }.max(96);
            let clock = match tray {
                Some(_) => 0,
                None => clock_left(window, bar).map_or(scaled(90, dpi), |left| bar.right - left),
            };
            bars.push((
                bar.left,
                Bar {
                    screen: Screen {
                        id: display.id.clone(),
                        name: display.name.clone(),
                        primary: on_primary,
                    },
                    window: window.0 as usize,
                    tray: tray.map(|tray| tray.0 as usize),
                    clock,
                    has_icon: primary && has_icon,
                },
            ));
        }
    }
    bars.sort_by_key(|(left, _)| *left);
    bars.into_iter().map(|(_, bar)| bar).collect()
}

fn windows_of(class: PCWSTR) -> Vec<HWND> {
    let mut found = Vec::new();
    // SAFETY: klassnamnet är en statisk sträng.
    while let Ok(window) = unsafe { FindWindowExW(None, found.last().copied(), class, None) } {
        found.push(window);
    }
    found
}

/// Skärmens tillfälliga namn (\\.\DISPLAY1) och om den är huvudskärm.
fn monitor(window: HWND) -> Option<(String, bool)> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: strukturen är komplett och börjar med MONITORINFO.
    unsafe {
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, (&raw mut info).cast()).ok().ok()?;
    }
    Some((
        text(&info.szDevice),
        info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
    ))
}

fn text(buffer: &[u16]) -> String {
    let length = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..length])
}

struct Display {
    device: String,
    id: String,
    name: String,
}

fn displays() -> Result<Vec<Display>> {
    let mut out = Vec::new();
    // SAFETY: vektorerna är så långa som Windows begär, och varje struktur anger sin egen storlek och typ.
    unsafe {
        let (mut path_count, mut mode_count) = (0, 0);
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count).ok()?;
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            None,
        )
        .ok()?;
        for path in &paths[..path_count as usize] {
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: path.sourceInfo.adapterId,
                    id: path.sourceInfo.id,
                },
                ..Default::default()
            };
            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                    adapterId: path.targetInfo.adapterId,
                    id: path.targetInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut source.header) == 0
                && DisplayConfigGetDeviceInfo(&mut target.header) == 0
            {
                out.push(Display {
                    device: text(&source.viewGdiDeviceName),
                    id: text(&target.monitorDevicePath),
                    name: text(&target.monitorFriendlyDeviceName),
                });
            }
        }
    }
    Ok(out)
}

/// Vänsterkanten på klockan och det som ligger bredvid den. De ritas av Utforskaren och är inte egna fönster.
fn clock_left(window: HWND, bar: Area) -> Option<i32> {
    // SAFETY: COM är initierat på tråden.
    unsafe {
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let id = VARIANT::from(BSTR::from("SystemTrayIcon"));
        let condition = automation
            .CreatePropertyCondition(UIA_AutomationIdPropertyId, &id)
            .ok()?;
        let found = automation.ElementFromHandle(window).ok()?;
        let found = found.FindAll(TreeScope_Descendants, &condition).ok()?;
        (0..found.Length().ok()?)
            .filter_map(|i| found.GetElement(i).ok()?.CurrentBoundingRectangle().ok())
            .filter(|rect| rect.right > rect.left && rect.left > bar.left && rect.right <= bar.right)
            .map(|rect| rect.left)
            .min()
    }
}

/// Om appens vanliga ikon syns bredvid klockan i stället för bakom pilen. Före Windows 11 går det inte att veta, så då
/// antas den synas.
fn has_icon() -> bool {
    let build = LOCAL_MACHINE
        .open("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion")
        .and_then(|key| key.get_string("CurrentBuildNumber"));
    if build.is_ok_and(|build| build.parse::<u32>().is_ok_and(|build| build < 22000)) {
        return true;
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Ok(icons) = CURRENT_USER.open("Control Panel\\NotifyIconSettings") else {
        return false;
    };
    let Ok(names) = icons.keys() else { return false };
    names
        .filter_map(|name| icons.open(name).ok())
        .filter(|icon| {
            let path = icon.get_string("ExecutablePath");
            path.is_ok_and(|path| path.eq_ignore_ascii_case(&exe.to_string_lossy()))
        })
        .any(|icon| icon.get_u32("IsPromoted").is_ok_and(|on| on != 0))
}
