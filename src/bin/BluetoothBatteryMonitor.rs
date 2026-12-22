//! Tray-appen.
#![windows_subsystem = "windows"]
#![allow(non_snake_case)] // namnet blir exe-filens namn

#[cfg(windows)]
fn main() {
    use std::time::{SystemTime, UNIX_EPOCH};

    use btbattery::logic::airpods::AirPods;
    use btbattery::logic::record::Log;
    use btbattery::win::{ble, devices, instance::Instance, logger, tray};

    let log = logger::setup();
    let Some(_instance) = Instance::acquire() else {
        log.warning("already_running_exit", &[]);
        return;
    };

    let mut airpods = AirPods::default();
    let mut thread_ready = false;
    let source = move |force| {
        if !thread_ready {
            ble::init_thread();
            thread_ready = true;
        }
        let devices = devices::read_devices()?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64());
        Ok(airpods.expand(devices, force, now, log, ble::scan_airpods))
    };
    if let Err(error) = tray::run(source) {
        log.error("tray_failed", &[("error", error.to_string().into())]);
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Appen körs bara på Windows. Bygg med scripts/build.sh.");
    std::process::exit(1);
}
