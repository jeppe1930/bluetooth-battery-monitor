"""Läser batterinivå för parade Bluetooth-enheter via Windows PnP.

Primär väg: CfgMgr32 via ctypes (millisekunder, ingen extra process).
Reservväg: PowerShell (Get-PnpDeviceProperty), om den inbyggda läsningen kastar fel.
"""

import ctypes
import json
import subprocess
import uuid
from ctypes import wintypes
from dataclasses import dataclass

from .logger import get_logger

log = get_logger("devices")

# DEVPKEY som Windows fyller med batteri-% för klassisk Bluetooth och BLE.
_BATTERY_GUID = "104EA319-6EE2-4701-BD47-8DDBF425BBE5"
_BATTERY_KEY_PS = f"{{{_BATTERY_GUID}}} 2"
_DEVICE_PREFIXES = ("BTHENUM\\DEV_", "BTHLE\\DEV_")

_PS_SCRIPT = f"""
$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$items = @(Get-PnpDevice -Class Bluetooth |
  Where-Object {{ $_.InstanceId -like 'BTHENUM\\DEV_*' -or $_.InstanceId -like 'BTHLE\\DEV_*' }} |
  ForEach-Object {{
    $b = (Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName '{_BATTERY_KEY_PS}').Data
    [pscustomobject]@{{ id = $_.InstanceId; name = $_.FriendlyName; battery = $b }}
  }})
ConvertTo-Json -InputObject $items -Compress
"""

_CREATE_NO_WINDOW = 0x08000000


@dataclass(frozen=True)
class Device:
    id: str
    name: str
    battery: int | None  # None = enheten rapporterar ingen nivå
    kind: str = "device"  # "case" räknas inte mot ikonen eller lågbatterinotis


# --------------------------------------------------------------------------- CfgMgr32

_CM_GETIDLIST_FILTER_ENUMERATOR = 0x1
_CM_GETIDLIST_FILTER_PRESENT = 0x100
_CR_SUCCESS = 0x0
_CR_BUFFER_SMALL = 0x1A
_DEVPROP_TYPE_BYTE = 0x03
_DEVPROP_TYPE_STRING = 0x12


class _DEVPROPKEY(ctypes.Structure):
    _fields_ = [("fmtid", ctypes.c_ubyte * 16), ("pid", wintypes.ULONG)]


def _devpropkey(guid: str, pid: int) -> _DEVPROPKEY:
    key = _DEVPROPKEY()
    key.fmtid = (ctypes.c_ubyte * 16)(*uuid.UUID(guid).bytes_le)
    key.pid = pid
    return key


_cfgmgr = None


def _api():
    global _cfgmgr
    if _cfgmgr is None:
        dll = ctypes.WinDLL("cfgmgr32")
        dll.CM_Get_Device_ID_List_SizeW.argtypes = [ctypes.POINTER(wintypes.ULONG), wintypes.LPCWSTR, wintypes.ULONG]
        dll.CM_Get_Device_ID_ListW.argtypes = [wintypes.LPCWSTR, wintypes.LPWSTR, wintypes.ULONG, wintypes.ULONG]
        dll.CM_Locate_DevNodeW.argtypes = [ctypes.POINTER(wintypes.DWORD), wintypes.LPCWSTR, wintypes.ULONG]
        dll.CM_Get_DevNode_PropertyW.argtypes = [
            wintypes.DWORD,
            ctypes.POINTER(_DEVPROPKEY),
            ctypes.POINTER(wintypes.ULONG),
            ctypes.c_void_p,
            ctypes.POINTER(wintypes.ULONG),
            wintypes.ULONG,
        ]
        _cfgmgr = dll
    return _cfgmgr


def _instance_ids(enumerator: str) -> list[str]:
    api = _api()
    flags = _CM_GETIDLIST_FILTER_ENUMERATOR | _CM_GETIDLIST_FILTER_PRESENT
    size = wintypes.ULONG(0)
    if api.CM_Get_Device_ID_List_SizeW(ctypes.byref(size), enumerator, flags) != _CR_SUCCESS:
        raise OSError(f"CM_Get_Device_ID_List_SizeW misslyckades för {enumerator}")
    buf = ctypes.create_unicode_buffer(size.value)
    if api.CM_Get_Device_ID_ListW(enumerator, buf, size.value, flags) != _CR_SUCCESS:
        raise OSError(f"CM_Get_Device_ID_ListW misslyckades för {enumerator}")
    return [s for s in buf[:].split("\x00") if s]


def _property(devinst: int, key: _DEVPROPKEY, expected_type: int) -> bytes | None:
    api = _api()
    ptype, size = wintypes.ULONG(0), wintypes.ULONG(0)
    result = api.CM_Get_DevNode_PropertyW(devinst, ctypes.byref(key), ctypes.byref(ptype), None, ctypes.byref(size), 0)
    if result not in (_CR_SUCCESS, _CR_BUFFER_SMALL) or size.value == 0:
        return None  # egenskapen saknas (t.ex. enheten rapporterar ingen batterinivå)
    buf = (ctypes.c_ubyte * size.value)()
    result = api.CM_Get_DevNode_PropertyW(devinst, ctypes.byref(key), ctypes.byref(ptype), buf, ctypes.byref(size), 0)
    if result != _CR_SUCCESS or ptype.value != expected_type:
        return None
    return bytes(buf[: size.value])


def _read_native() -> list[Device]:
    api = _api()
    battery_key = _devpropkey(_BATTERY_GUID, 2)
    name_keys = (
        _devpropkey("A45C254E-DF1C-4EFD-8020-67D146A850E0", 14),  # DEVPKEY_Device_FriendlyName
        _devpropkey("B725F130-47EF-101A-A5F1-02608C9EEBAC", 10),  # DEVPKEY_NAME
    )
    devices = []
    for enumerator in ("BTHENUM", "BTHLE"):
        for instance_id in _instance_ids(enumerator):
            if not instance_id.upper().startswith(_DEVICE_PREFIXES):
                continue
            devinst = wintypes.DWORD(0)
            if api.CM_Locate_DevNodeW(ctypes.byref(devinst), instance_id, 0) != _CR_SUCCESS:
                log.warning("locate_devnode_failed", extra={"instance_id": instance_id})
                continue
            name = None
            for key in name_keys:
                raw = _property(devinst.value, key, _DEVPROP_TYPE_STRING)
                if raw:
                    name = raw.decode("utf-16-le").rstrip("\x00") or None
                    if name:
                        break
            raw_battery = _property(devinst.value, battery_key, _DEVPROP_TYPE_BYTE)
            devices.append(Device(instance_id.upper(), name or "Okänd enhet", raw_battery[0] if raw_battery else None))
    return devices


# --------------------------------------------------------------------------- PowerShell (reserv)


def _read_powershell(timeout: float = 30.0) -> list[Device]:
    try:
        proc = subprocess.run(
            ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", _PS_SCRIPT],
            capture_output=True,
            timeout=timeout,
            creationflags=_CREATE_NO_WINDOW,
        )
    except (OSError, subprocess.TimeoutExpired) as exc:
        raise RuntimeError(f"powershell kunde inte köras: {exc}") from exc

    if proc.returncode != 0:
        stderr = proc.stderr.decode("utf-8", "replace").strip()
        raise RuntimeError(f"powershell exit {proc.returncode}: {stderr}")

    raw = proc.stdout.decode("utf-8-sig", "replace").strip()
    rows = json.loads(raw) if raw else []
    if isinstance(rows, dict):
        rows = [rows]
    devices = []
    for row in rows:
        battery = row.get("battery")
        devices.append(
            Device(
                id=row["id"],
                name=row.get("name") or "Okänd enhet",
                battery=int(battery) if isinstance(battery, (int, float)) else None,
            )
        )
    return devices


def read_devices() -> list[Device]:
    """Returnerar parade enheter. Kastar RuntimeError om båda vägarna misslyckas."""
    try:
        devices = _read_native()
        source = "native"
    except Exception:
        log.error("native_read_failed_falling_back", exc_info=True)
        devices = _read_powershell()
        source = "powershell"
    log.debug("devices_read", extra={"count": len(devices), "source": source})
    return devices
