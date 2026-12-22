//! Tray-appen.
#![windows_subsystem = "windows"]
#![allow(non_snake_case)] // namnet blir exe-filens namn

#[cfg(windows)]
fn main() {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use btbattery::logic::airpods::AirPods;
    use btbattery::logic::record::Log;
    use btbattery::logic::{Reading, Status};
    use btbattery::win::{
        autostart::Autostart, ble, devices, instance::Instance, logger, settings::Settings, tray, update,
    };

    let log = logger::setup();
    let Some(_instance) = Instance::acquire() else {
        log.warning("already_running_exit", &[]);
        return;
    };

    let mut airpods = AirPods::default();
    let mut bluetooth = None;
    let source = move |waker: &tray::Waker, force| {
        let bluetooth = bluetooth.get_or_insert_with(|| {
            ble::init_thread();
            let waker = waker.clone();
            ble::Monitor::new(move || waker.radio_changed())
        });
        let status = bluetooth.status();
        if status != Status::Ready {
            return Ok(Reading {
                status,
                devices: Vec::new(), // Windows sparar gamla nivåer, men de säger inget nu
            });
        }
        let devices = devices::read_devices()?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64());
        let devices = airpods.expand(devices, force, now, log, ble::scan_airpods);
        Ok(Reading { status, devices })
    };
    let updates = tray::UpdateCheck {
        delay: Duration::from_secs(3 * 60),
        latest: Box::new(|| update::latest_tag(update::REPOSITORY)),
    };
    let autostart = Autostart::app(&std::env::current_exe().unwrap_or_default());
    if let Err(error) = tray::run(Settings::app(), autostart, updates, source) {
        log.error("tray_failed", &[("error", error.to_string().into())]);
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Appen körs bara på Windows. Bygg med scripts/build.sh.");
    std::process::exit(1);
}
