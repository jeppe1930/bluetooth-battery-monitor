"""Tray-ikon i aktivitetsfältet som visar lägsta batterinivå och en enhetslista."""

import threading

import pystray
from PIL import Image, ImageDraw, ImageFont

from .airpods import expand_airpods
from .devices import Device, read_devices
from .logger import get_logger

log = get_logger("tray")

REFRESH_SECONDS = 60
LOW_THRESHOLD = 20
_SIZE = 64


def _color(level: int | None) -> tuple[int, int, int]:
    if level is None:
        return (120, 120, 120)
    if level <= LOW_THRESHOLD:
        return (220, 50, 47)
    if level <= 50:
        return (230, 160, 20)
    return (40, 170, 80)


def _font(size: int) -> ImageFont.ImageFont:
    for name in ("arialbd.ttf", "arial.ttf", "segoeuib.ttf"):
        try:
            return ImageFont.truetype(name, size)
        except OSError:
            continue
    return ImageFont.load_default()


def make_icon(level: int | None) -> Image.Image:
    img = Image.new("RGBA", (_SIZE, _SIZE), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    draw.rounded_rectangle((0, 8, _SIZE - 1, _SIZE - 9), radius=10, fill=_color(level))
    text = "?" if level is None else str(level)
    font = _font(40 if len(text) < 3 else 32)
    draw.text((_SIZE / 2, _SIZE / 2 - 1), text, font=font, fill="white", anchor="mm")
    return img


class TrayApp:
    def __init__(self) -> None:
        self._devices: list[Device] = []
        self._notified_low: set[str] = set()
        self._force_scan = False
        self._stop = threading.Event()
        self._wake = threading.Event()
        self._icon = pystray.Icon(
            "bluetooth-battery-monitor",
            make_icon(None),
            "Bluetooth Battery Monitor",
            menu=pystray.Menu(self._menu_items),
        )

    def _menu_items(self):
        if not self._devices:
            yield pystray.MenuItem("Inga enheter hittades", None, enabled=False)
        for dev in self._devices:
            level = "okänt" if dev.battery is None else f"{dev.battery} %"
            yield pystray.MenuItem(f"{dev.name}: {level}", None, enabled=False)
        yield pystray.Menu.SEPARATOR
        yield pystray.MenuItem("Uppdatera nu", self._on_refresh)
        yield pystray.MenuItem("Avsluta", self._on_quit)

    def _on_refresh(self, *_args) -> None:
        log.info("manual_refresh")
        self._force_scan = True
        self._wake.set()

    def _on_quit(self, *_args) -> None:
        log.info("quit_requested")
        self._stop.set()
        self._wake.set()
        self._icon.stop()

    def _refresh(self) -> None:
        try:
            force, self._force_scan = self._force_scan, False
            self._devices = expand_airpods(read_devices(), force=force)
        except Exception:
            log.error("refresh_failed", exc_info=True)
            return

        known = [d for d in self._devices if d.battery is not None]
        lowest = min((d.battery for d in known if d.kind != "case"), default=None)
        self._icon.icon = make_icon(lowest)
        self._icon.title = (
            "\n".join(f"{d.name}: {d.battery} %" for d in known) or "Inga batterinivåer tillgängliga"
        )
        self._icon.update_menu()
        log.info(
            "refresh_done",
            extra={"devices": len(self._devices), "with_battery": len(known), "lowest": lowest},
        )
        self._notify_low(known)

    def _notify_low(self, known: list[Device]) -> None:
        for dev in known:
            if dev.kind == "case":
                continue
            if dev.battery <= LOW_THRESHOLD:
                if dev.id not in self._notified_low:
                    self._notified_low.add(dev.id)
                    log.warning("low_battery", extra={"device": dev.name, "battery": dev.battery})
                    try:
                        self._icon.notify(f"{dev.name} har {dev.battery} % kvar", "Lågt batteri")
                    except Exception:
                        log.error("notify_failed", exc_info=True, extra={"device": dev.name})
            else:
                self._notified_low.discard(dev.id)

    def _loop(self) -> None:
        while not self._stop.is_set():
            self._refresh()
            self._wake.wait(REFRESH_SECONDS)
            self._wake.clear()

    def run(self) -> None:
        log.info("app_start", extra={"refresh_seconds": REFRESH_SECONDS})
        threading.Thread(target=self._loop, daemon=True, name="poller").start()
        self._icon.run()
        log.info("app_stop")
