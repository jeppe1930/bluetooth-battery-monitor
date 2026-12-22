//! Trayen med påhittade enheter, för att prova notiser, färger, laddning och lång hover-text.
//! "Uppdatera nu" går till nästa läge: låg nivå, laddar, över 127 tecken i hover-texten, medel, hög, läsfel,
//! Bluetooth av, ingen adapter, inga enheter. Efter 5 sekunder "finns" en ny version.
//! Inställningarna sparas i en tillfällig mapp, och autostarten i en egen nyckel i registret.

#[cfg(windows)]
fn main() {
    use std::time::Duration;

    use btbattery::logic::{Device, Reading, Status};
    use btbattery::win::{autostart::Autostart, logger, settings::Settings, tray};

    logger::setup();
    let one = |battery, charging| {
        vec![Device {
            charging,
            ..Device::new("A", "Demomus", Some(battery))
        }]
    };
    let many = (1..=8)
        .map(|i| Device::new(i.to_string(), format!("Högtalare & mikrofon {i}"), Some(90 + i)))
        .collect();
    let steps = [
        Some((Status::Ready, one(15, false))),
        Some((Status::Ready, one(18, true))),
        Some((Status::Ready, many)),
        Some((Status::Ready, one(50, false))),
        Some((Status::Ready, one(100, false))),
        None,
        Some((Status::Off, Vec::new())),
        Some((Status::NoAdapter, Vec::new())),
        Some((Status::Ready, Vec::new())),
    ];
    let mut steps = steps.into_iter().cycle();
    let dir = std::env::temp_dir().join("BluetoothBatteryMonitorDemo");
    std::fs::create_dir_all(&dir).unwrap();
    let autostart = Autostart::at(
        "Software\\BluetoothBatteryMonitorDemo",
        &std::env::current_exe().unwrap(),
    );
    let updates = tray::UpdateCheck {
        delay: Duration::from_secs(5),
        latest: Box::new(|| Ok(Some("v99.0.0".into()))),
    };
    let run = tray::run(Settings::in_dir(&dir), autostart, updates, move |_, _| {
        let (status, devices) = steps.next().flatten().ok_or("simulerat läsfel")?;
        Ok(Reading { status, devices })
    });
    std::fs::remove_dir_all(&dir).unwrap();
    let _ = windows_registry::CURRENT_USER.remove_tree("Software\\BluetoothBatteryMonitorDemo");
    run.unwrap();
}

#[cfg(not(windows))]
fn main() {}
