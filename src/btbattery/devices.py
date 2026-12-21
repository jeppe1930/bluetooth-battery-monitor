"""Läser batterinivå för parade Bluetooth-enheter via Windows PnP."""

import json
import subprocess
from dataclasses import dataclass

from .logger import get_logger

log = get_logger("devices")

# DEVPKEY som Windows fyller med batteri-% för klassisk Bluetooth och BLE.
_BATTERY_KEY = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2"

_PS_SCRIPT = f"""
$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$items = @(Get-PnpDevice -Class Bluetooth |
  Where-Object {{ $_.InstanceId -like 'BTHENUM\\DEV_*' -or $_.InstanceId -like 'BTHLE\\DEV_*' }} |
  ForEach-Object {{
    $b = (Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName '{_BATTERY_KEY}').Data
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


def read_devices(timeout: float = 30.0) -> list[Device]:
    """Returnerar parade enheter. Kastar RuntimeError om PowerShell misslyckas."""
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
    log.debug("devices_read", extra={"count": len(devices)})
    return devices
