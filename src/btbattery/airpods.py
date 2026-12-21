"""AirPods-batteri via Apples BLE-annonsering (Continuity "proximity pairing", typ 0x07).

Windows exponerar inte AirPods batteri via PnP, men enheterna sänder nivåerna okrypterat
i sina advertisements. Paketet (efter företags-ID 0x004C) är 27 byte:
  [0]=0x07 [1]=längd [2]=prefix [3:5]=modell [5]=status (bit 0x20 = ej flippad)
  [6]=vänster/höger (nibbles) [7]=låg nibble: fodral, hög nibble: laddstatus
Nibble: 0-9 => värde*10+5 %, 10 => 100 %, 15 => okänt.
"""

import asyncio
import time
from dataclasses import dataclass

from .devices import Device
from .logger import get_logger

log = get_logger("airpods")

APPLE_ID = 0x004C
MIN_RSSI = -75  # ignorera andras AirPods längre bort
STALE_AFTER_SECONDS = 15 * 60

_MAX_MODELS = {0x0A20, 0x1F20}


@dataclass(frozen=True)
class PodLevels:
    left: int | None
    right: int | None
    case: int | None
    over_ear: bool  # AirPods Max: en enda batterinivå


def _nibble(value: int) -> int | None:
    if value <= 9:
        return value * 10 + 5
    if value == 10:
        return 100
    return None


def parse_packet(data: bytes) -> PodLevels | None:
    """Tolkar Apple-tillverkardata. Returnerar None om det inte är ett AirPods-paket."""
    if len(data) != 27 or data[0] != 0x07:
        return None
    model = (data[3] << 8) | data[4]
    flipped = (data[5] & 0x20) == 0
    hi, lo = data[6] >> 4, data[6] & 0x0F
    left, right = (_nibble(hi), _nibble(lo)) if flipped else (_nibble(lo), _nibble(hi))
    case = _nibble(data[7] & 0x0F)
    if model in _MAX_MODELS:
        levels = [v for v in (left, right) if v is not None]
        return PodLevels(max(levels, default=None), None, None, True)
    return PodLevels(left, right, case, False)


_last: dict[str, tuple[float, PodLevels]] = {}


async def _scan(timeout: float) -> PodLevels | None:
    from bleak import BleakScanner

    found = await BleakScanner.discover(timeout=timeout, return_adv=True)
    best: tuple[int, PodLevels] | None = None
    for _addr, (_dev, adv) in found.items():
        raw = adv.manufacturer_data.get(APPLE_ID)
        if raw is None:
            continue
        levels = parse_packet(bytes(raw))
        if levels is None or adv.rssi < MIN_RSSI:
            continue
        if best is None or adv.rssi > best[0]:
            best = (adv.rssi, levels)
    return best[1] if best else None


def scan_airpods(timeout: float = 6.0) -> PodLevels | None:
    try:
        return asyncio.run(_scan(timeout))
    except Exception:
        log.error("ble_scan_failed", exc_info=True)
        return None


def expand_airpods(devices: list[Device]) -> list[Device]:
    """Byter ut parade AirPods (utan nivå från Windows) mot enheter per öra/fodral."""
    pods = [d for d in devices if d.battery is None and _is_airpods(d.name)]
    if not pods:
        return devices

    levels = scan_airpods()
    now = time.time()
    if levels is not None:
        _last["levels"] = (now, levels)
        log.info("airpods_found", extra={"left": levels.left, "right": levels.right, "case": levels.case})
    elif "levels" in _last and now - _last["levels"][0] < STALE_AFTER_SECONDS:
        levels = _last["levels"][1]
        log.info("airpods_using_cached", extra={"age_s": int(now - _last["levels"][0])})
    else:
        log.warning("airpods_not_found", extra={"hint": "öppna fodralet eller ha dem i öronen"})
        return devices

    result = [d for d in devices if d not in pods]
    base = pods[0]
    if levels.over_ear:
        result.append(Device(base.id, base.name, levels.left))
        return result
    for suffix, level, kind in (
        ("vänster", levels.left, "pod"),
        ("höger", levels.right, "pod"),
        ("fodral", levels.case, "case"),
    ):
        if level is not None:
            result.append(Device(f"{base.id}#{suffix}", f"{base.name} ({suffix})", level, kind))
    return result


def _is_airpods(name: str) -> bool:
    lowered = name.lower()
    return "airpods" in lowered
