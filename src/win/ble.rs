//! Skannar efter AirPods via Windows BLE-API.

use std::sync::{Arc, Mutex, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Devices::Bluetooth::Advertisement::{
    BluetoothLEAdvertisementReceivedEventArgs, BluetoothLEAdvertisementType, BluetoothLEAdvertisementWatcher,
    BluetoothLEAdvertisementWatcherStatus as Status, BluetoothLEScanningMode,
};
use windows::Devices::Bluetooth::BluetoothAdapter;
use windows::Devices::Radios::RadioState;
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::DataReader;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};

use super::{Result, logger};
use crate::logic::advert::{APPLE_ID, Adverts, Summary};
use crate::logic::packet::PodLevels;
use crate::logic::record::Log;

const SCAN_TIME: Duration = Duration::from_secs(4);
const STOP_TIMEOUT: Duration = Duration::from_secs(2);

/// Ska anropas en gång på tråden som skannar.
pub fn init_thread() {
    // SAFETY: tråden är ny och har ingen annan COM-modell. Anropet balanseras inte, tråden lever lika länge som appen.
    if let Err(error) = unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
        logger::get().warning("winrt_init_failed", &[("error", error.to_string().into())]);
    }
}

pub fn scan_airpods() -> Option<PodLevels> {
    let log = logger::get();
    match scan() {
        Ok(summary) => {
            log.debug(
                "ble_scan_done",
                &[
                    ("advertisers", summary.advertisers.into()),
                    ("apple_packets", summary.apple_packets.into()),
                    ("proximity_packets", summary.proximity_packets.into()),
                    ("too_weak", summary.too_weak.into()),
                    ("model", summary.best.map(|l| format!("0x{:04X}", l.model)).into()),
                ],
            );
            summary.best
        }
        Err(error) => {
            log.error("ble_scan_failed", &[("error", error.to_string().into())]);
            None
        }
    }
}

pub fn scan() -> Result<Summary> {
    let adapter = BluetoothAdapter::GetDefaultAsync()?
        .join()
        .map_err(|e| format!("No Bluetooth adapter found: {e}"))?;
    if !adapter.IsCentralRoleSupported()? {
        return Err("BLE 'central' role not supported on this adapter".into());
    }
    if adapter.GetRadioAsync()?.join()?.State()? != RadioState::On {
        return Err("Bluetooth radio is not powered on".into());
    }

    let watcher = BluetoothLEAdvertisementWatcher::new()?;
    watcher.SetScanningMode(BluetoothLEScanningMode::Active)?;
    let _ = watcher.SetAllowExtendedAdvertisements(true); // saknas i äldre Windows 10

    let adverts = Arc::new(Mutex::new(Adverts::default()));
    let sink = Arc::clone(&adverts);
    let token = watcher.Received(&TypedEventHandler::new(
        move |_, args: windows::core::Ref<BluetoothLEAdvertisementReceivedEventArgs>| {
            if let Some(args) = args.as_ref() {
                record(&sink, args)?;
            }
            Ok(())
        },
    ))?;

    watcher.Start()?;
    let result = listen(&watcher);
    let _ = watcher.Stop();
    let deadline = Instant::now() + STOP_TIMEOUT;
    while watcher.Status()? == Status::Stopping && Instant::now() < deadline {
        sleep(Duration::from_millis(10));
    }
    let _ = watcher.RemoveReceived(token);
    result?;
    Ok(adverts.lock().unwrap_or_else(PoisonError::into_inner).summary())
}

fn listen(watcher: &BluetoothLEAdvertisementWatcher) -> Result<()> {
    while watcher.Status()? == Status::Created {
        sleep(Duration::from_millis(10));
    }
    match watcher.Status()? {
        Status::Started => {}
        Status::Aborted => return Err("Failed to start scanner. Is Bluetooth turned on?".into()),
        other => return Err(format!("Unexpected watcher status: {}", other.0).into()),
    }
    sleep(SCAN_TIME);
    Ok(())
}

fn record(sink: &Mutex<Adverts>, args: &BluetoothLEAdvertisementReceivedEventArgs) -> windows::core::Result<()> {
    let mut apple_data = None;
    for item in args.Advertisement()?.ManufacturerData()? {
        if item.CompanyId()? == APPLE_ID {
            let buffer = item.Data()?;
            let mut bytes = vec![0; buffer.Length()? as usize];
            DataReader::FromBuffer(&buffer)?.ReadBytes(&mut bytes)?;
            apple_data = Some(bytes);
        }
    }
    sink.lock().unwrap_or_else(PoisonError::into_inner).received(
        args.BluetoothAddress()?,
        args.AdvertisementType()? == BluetoothLEAdvertisementType::ScanResponse,
        args.RawSignalStrengthInDBm()?,
        apple_data,
    );
    Ok(())
}
