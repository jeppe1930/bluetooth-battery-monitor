//! Batterinivå för parade Bluetooth-enheter via Windows PnP.
//!
//! Primär väg: CfgMgr32 (millisekunder). Reservväg: PowerShell, om den inbyggda läsningen misslyckas.

use std::time::Duration;

use serde_json::Value;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT, CM_Get_DevNode_PropertyW, CM_Get_Device_ID_List_SizeW,
    CM_Get_Device_ID_ListW, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CR_BUFFER_SMALL, CR_SUCCESS,
};
use windows::Win32::Devices::Properties::{DEVPROP_TYPE_BYTE, DEVPROP_TYPE_STRING, DEVPROPTYPE};
use windows::Win32::Foundation::DEVPROPKEY;
use windows::core::{GUID, HSTRING};

use super::{Result, logger, process};
use crate::logic::lang::pick;
use crate::logic::record::Log;
use crate::logic::{Device, pnp};

fn unknown_name() -> &'static str {
    pick("Okänd enhet", "Unknown device")
}

/// Egenskapen som Windows fyller med batteri-% för klassisk Bluetooth och BLE.
const BATTERY: DEVPROPKEY = key(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5, 2);
const NAMES: [DEVPROPKEY; 2] = [
    key(0xA45C254E_DF1C_4EFD_8020_67D146A850E0, 14), // DEVPKEY_Device_FriendlyName
    key(0xB725F130_47EF_101A_A5F1_02608C9EEBAC, 10), // DEVPKEY_NAME
];

const PS_SCRIPT: &str = r"
$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$items = @(Get-PnpDevice -Class Bluetooth |
  Where-Object { $_.InstanceId -like 'BTHENUM\DEV_*' -or $_.InstanceId -like 'BTHLE\DEV_*' } |
  ForEach-Object {
    $b = (Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName '{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2').Data
    [pscustomobject]@{ id = $_.InstanceId; name = $_.FriendlyName; battery = $b }
  })
ConvertTo-Json -InputObject $items -Compress
";

const fn key(guid: u128, pid: u32) -> DEVPROPKEY {
    DEVPROPKEY {
        fmtid: GUID::from_u128(guid),
        pid,
    }
}

/// Parade enheter. Fel bara om båda vägarna misslyckas.
pub fn read_devices() -> Result<Vec<Device>> {
    let log = logger::get();
    let (devices, source) = match read_native() {
        Ok(devices) => (devices, "native"),
        Err(error) => {
            log.error(
                "native_read_failed_falling_back",
                &[("error", error.to_string().into())],
            );
            (read_powershell()?, "powershell")
        }
    };
    log.debug(
        "devices_read",
        &[("count", devices.len().into()), ("source", source.into())],
    );
    Ok(devices)
}

pub fn read_native() -> Result<Vec<Device>> {
    let mut devices = Vec::new();
    // Tjänsterna kan vara frånkopplade fast enheten är parad, så här räknas även de.
    let models: Vec<(String, u16)> = instance_ids("BTHENUM", 0)?
        .iter()
        .filter_map(|id| pnp::apple_model(id))
        .collect();
    for enumerator in ["BTHENUM", "BTHLE"] {
        for instance_id in instance_ids(enumerator, CM_GETIDLIST_FILTER_PRESENT)? {
            let id = instance_id.to_uppercase();
            if !(id.starts_with("BTHENUM\\DEV_") || id.starts_with("BTHLE\\DEV_")) {
                continue;
            }
            let mut node = 0;
            // SAFETY: utparametern och strängen lever under anropet.
            let found =
                unsafe { CM_Locate_DevNodeW(&mut node, &HSTRING::from(&instance_id), CM_LOCATE_DEVNODE_NORMAL) };
            if found != CR_SUCCESS {
                logger::get().warning("locate_devnode_failed", &[("instance_id", instance_id.into())]);
                continue;
            }
            let name = NAMES.iter().find_map(|key| string_property(node, key));
            let battery = property(node, &BATTERY, DEVPROP_TYPE_BYTE).map(|bytes| bytes[0]);
            let model = pnp::device_address(&id).and_then(|address| models.iter().find(|(a, _)| a == address));
            devices.push(Device {
                model: model.map(|(_, model)| *model),
                ..Device::new(id, name.unwrap_or_else(|| unknown_name().into()), battery)
            });
        }
    }
    Ok(devices)
}

fn instance_ids(enumerator: &str, flags: u32) -> Result<Vec<String>> {
    let filter = HSTRING::from(enumerator);
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | flags;
    let mut size = 0;
    // SAFETY: utparametern och strängen lever under anropet.
    let result = unsafe { CM_Get_Device_ID_List_SizeW(&mut size, &filter, flags) };
    if result != CR_SUCCESS {
        return Err(format!(
            "CM_Get_Device_ID_List_SizeW misslyckades för {enumerator}: {}",
            result.0
        )
        .into());
    }
    let mut buffer = vec![0; size as usize];
    // SAFETY: buffertens längd följer med i slicen.
    if unsafe { CM_Get_Device_ID_ListW(&filter, &mut buffer, flags) } != CR_SUCCESS {
        return Err(format!("CM_Get_Device_ID_ListW misslyckades för {enumerator}").into());
    }
    Ok(buffer
        .split(|&c| c == 0)
        .filter(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect())
}

/// Egenskapens råa bytes (aldrig tomt), eller None om den saknas eller har annan typ.
fn property(node: u32, key: &DEVPROPKEY, expected: DEVPROPTYPE) -> Option<Vec<u8>> {
    let mut kind = DEVPROPTYPE(0);
    let mut size = 0;
    // SAFETY: utan buffert frågar anropet bara efter storleken.
    let result = unsafe { CM_Get_DevNode_PropertyW(node, key, &mut kind, None, &mut size, 0) };
    if (result != CR_SUCCESS && result != CR_BUFFER_SMALL) || size == 0 {
        return None;
    }
    let mut buffer = vec![0; size as usize];
    // SAFETY: bufferten är `size` byte, och anropet skriver aldrig mer än så.
    let result = unsafe { CM_Get_DevNode_PropertyW(node, key, &mut kind, Some(buffer.as_mut_ptr()), &mut size, 0) };
    if result != CR_SUCCESS || kind != expected || size == 0 {
        return None;
    }
    buffer.truncate(size as usize);
    Some(buffer)
}

fn string_property(node: u32, key: &DEVPROPKEY) -> Option<String> {
    let bytes = property(node, key, DEVPROP_TYPE_STRING)?;
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .collect();
    let text = String::from_utf16_lossy(&units);
    let text = text.trim_end_matches('\0');
    (!text.is_empty()).then(|| text.to_owned())
}

pub fn read_powershell() -> Result<Vec<Device>> {
    let output = process::powershell(PS_SCRIPT, Duration::from_secs(30))?;
    let output = output.trim_start_matches('\u{feff}').trim();
    if output.is_empty() {
        return Ok(Vec::new());
    }
    let rows = match serde_json::from_str(output)? {
        Value::Array(rows) => rows,
        row => vec![row],
    };
    rows.iter()
        .map(|row| {
            let id = row["id"].as_str().ok_or("enhet utan id i svaret från powershell")?;
            let name = row["name"]
                .as_str()
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| unknown_name());
            Ok(Device::new(id, name, row["battery"].as_f64().map(|b| b as u8)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Så är det på en dator utan Bluetooth. Ett fel hade startat PowerShell varje minut.
    #[test]
    fn missing_enumerator_is_an_empty_list() {
        for flags in [0, CM_GETIDLIST_FILTER_PRESENT] {
            assert_eq!(instance_ids("BTBATTERYTEST", flags).unwrap(), Vec::<String>::new());
        }
    }
}
