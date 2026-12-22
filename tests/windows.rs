//! Körs på riktig Windows (från WSL: cargo test --target x86_64-pc-windows-gnu).
#![cfg(windows)]

use btbattery::win::{ble, devices};

#[test]
fn native_and_powershell_read_the_same_devices() {
    let sorted = |mut list: Vec<btbattery::logic::Device>| {
        list.iter_mut().for_each(|d| d.id = d.id.to_uppercase());
        list.sort_by(|a, b| a.id.cmp(&b.id));
        list
    };
    // PowerShell listar även frånkopplade enheter, så varje enhet i den snabba läsningen ska finnas där.
    let native = sorted(devices::read_native().unwrap());
    let powershell = sorted(devices::read_powershell().unwrap());
    for device in &native {
        println!("{device:?}");
        let other = powershell.iter().find(|d| d.id == device.id);
        let other = other.unwrap_or_else(|| panic!("saknas i PowerShell: {device:?}"));
        assert_eq!(other.name, device.name);
    }
}

#[test]
fn bluetooth_status_and_scan() {
    ble::init_thread();
    let mut monitor = ble::Monitor::new(|| println!("radion ändrades"));
    let status = monitor.status();
    println!("{status:?}");
    assert_eq!(monitor.status(), status);
    match ble::scan(&[]) {
        Ok(summary) => println!("{summary:?}"),
        Err(error) => println!("skanning ej möjlig: {error}"),
    }
}
