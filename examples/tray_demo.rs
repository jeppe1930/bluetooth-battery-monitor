//! Trayen med påhittade enheter, för att prova notiser, färger och lång hover-text.
//! "Uppdatera nu" går till nästa läge: låg nivå, över 127 tecken i hover-texten, medel, hög, fel, inga enheter.

#[cfg(windows)]
fn main() {
    use btbattery::logic::Device;
    use btbattery::win::{logger, tray};

    logger::setup();
    let many = (1..=8)
        .map(|i| Device::new(i.to_string(), format!("Högtalare & mikrofon {i}"), Some(90 + i)))
        .collect();
    let one = |level| vec![Device::new("A", "Demomus", level)];
    let steps: Vec<Option<Vec<Device>>> = vec![
        Some(one(Some(15))),
        Some(many),
        Some(one(Some(50))),
        Some(one(Some(100))),
        None,
        Some(Vec::new()),
    ];
    let mut steps = steps.into_iter().cycle();
    tray::run(move |_| steps.next().flatten().ok_or_else(|| "simulerat läsfel".into())).unwrap();
}

#[cfg(not(windows))]
fn main() {}
