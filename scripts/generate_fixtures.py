"""Skapar facit i tests/fixtures från Python-versionen (körs i WSL, kräver Pillow).

Använder den riktiga Python-koden; bara klocka, BLE-skanning, enhetsläsning och pystray ersätts.
Typsnittet läses från Windows (/mnt/c/Windows/Fonts).
"""

import io
import json
import logging
import ntpath
import os
import sys
import time
import types
from pathlib import Path, PureWindowsPath

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "tests" / "fixtures"
FONTS = "/mnt/c/Windows/Fonts/"
sys.path.insert(0, str(ROOT / "src"))


class FakeItem:
    def __init__(self, text, action, enabled=True):
        self.text, self.enabled = text, enabled


class FakeMenu:
    SEPARATOR = None

    def __init__(self, items):
        self.items = items


class FakeIcon:
    def __init__(self, name, icon, title, menu):
        self.icon, self.title, self.menu, self.notes = icon, title, menu, []

    def update_menu(self):
        pass

    def notify(self, message, title):
        self.notes.append([message, title])


sys.modules["pystray"] = types.SimpleNamespace(Icon=FakeIcon, Menu=FakeMenu, MenuItem=FakeItem)

from btbattery import airpods, tray  # noqa: E402
from btbattery.devices import Device  # noqa: E402
from btbattery.logger import JsonFormatter  # noqa: E402

_truetype = ImageFont.truetype
# BASIC är layoutmotorn som Pillow använder på Windows (raqm följer inte med där).
tray.ImageFont = types.SimpleNamespace(
    truetype=lambda name, size: _truetype(FONTS + name, size, layout_engine=ImageFont.Layout.BASIC),
    load_default=ImageFont.load_default,
    ImageFont=ImageFont.ImageFont,
)


def dump(name, data):
    rows = ",\n".join(json.dumps(r, ensure_ascii=False) for r in data)
    (OUT / name).write_text(f"[\n{rows}\n]\n", encoding="utf-8")


def dev(d):
    return [d.id, d.name, d.battery, d.kind]


def levels(p):
    return None if p is None else [p.left, p.right, p.case, p.over_ear, p.model]


# ---------------------------------------------------------------- paket


def packet(model=0x1420, status=0x55, pods=0x99, case=0x35, length=27, kind=7, len_field=None):
    head = [kind, length - 2 if len_field is None else len_field, 1, model >> 8, model & 0xFF, status, pods, case]
    return bytes((head + [0xAB] * 40)[:length])


def packets():
    out = []
    for status in (0x00, 0x20):
        for pods in range(256):
            out.append(packet(status=status, pods=pods))
            out.append(packet(model=0x0A20, status=status, pods=pods))
        out += [packet(status=status, pods=0xFF, case=c) for c in range(16)]
        out += [packet(status=status, pods=0x3A, case=c << 4 | 0xF) for c in range(16)]
    out += [packet(model=0x1F20), packet(model=0x200A), packet(status=0xDF), packet(status=0xFF)]
    out += [b"", b"\x07", packet(length=26), packet(length=28), packet(kind=0x10), packet(len_field=24), packet(len_field=27)]
    dump("packets.json", [[p.hex(), levels(airpods.parse_packet(p))] for p in out])


# ---------------------------------------------------------------- expand_airpods


def expansions():
    D, P = Device, airpods.PodLevels
    kb, pod = D("KB", "Keychron", 80), D("POD", "AirPods Pro", None)
    full, max_ = P(75, 85, 45, False, 0x1420), P(65, None, None, True, 0x0A20)
    # [t, force, enheter, skanningssvar]
    scenarios = [
        [[1000, False, [kb], full]],
        [[1000, False, [kb, D("X", "Högtalare", None)], full]],
        [[1000, False, [D("P", "AirPods", 50)], full]],
        [[1000, False, [pod, kb], full], [1060, False, [pod, kb], None], [1149, False, [pod, kb], None],
         [1150, False, [pod, kb], None], [1899, False, [pod, kb], None], [1900, False, [pod, kb], None]],
        [[1000, False, [pod], None], [1060, False, [pod], full], [1061, True, [pod], full], [1062, True, [pod], None]],
        [[1000, False, [pod, kb], max_]],
        [[1000, False, [kb, pod, D("Q", "Jespers AIRPODS", None)], P(None, 95, None, False, 1)]],
        [[1000, False, [kb], full], [1001, False, [pod], full]],
        [[100, False, [pod], full]],
        [[1000, False, [pod], full], [500, False, [pod], None], [500, True, [pod], P(5, 5, 100, False, 2)]],
    ]
    out = []
    for steps in scenarios:
        airpods._last.clear()
        airpods._state["last_scan"] = 0.0
        rows = []
        for t, force, devices, answer in steps:
            scanned = []
            airpods.time = types.SimpleNamespace(time=lambda t=t: float(t))
            airpods.scan_airpods = lambda a=answer, s=scanned: (s.append(1), a)[1]
            result = airpods.expand_airpods(list(devices), force=force)
            rows.append({"t": t, "force": force, "devices": [dev(d) for d in devices], "scan": levels(answer),
                         "scanned": bool(scanned), "result": [dev(d) for d in result]})
        out.append(rows)
    dump("expand_airpods.json", out)


# ---------------------------------------------------------------- tray


def tray_states():
    D = Device
    a = lambda n, k="device": D("A", "Mus", n, k)  # noqa: E731
    rounds = [
        [], [a(None)], [a(21)], [a(20)], [a(19)], [a(None)], [a(18)], [a(21)], [a(20)], [], [a(5)],
        [D("C", "AirPods (fodral)", 5, "case")],
        [D("C", "AirPods (fodral)", 5, "case"), a(60), D("B", "Tangent & bord", 10), D("E", "Okänd enhet", None)],
        [D("B", "Tangent & bord", 0), a(100)],
    ]
    shown = []
    tray.make_icon = lambda level, real=tray.make_icon: (shown.append(level), real(level))[1]
    app = tray.TrayApp()
    out = []
    for devices in rounds:
        tray.read_devices = lambda d=devices: d
        tray.expand_airpods = lambda d, force=False: d
        app._icon.notes.clear()
        app._refresh()
        menu = [None if i is None else [i.text, i.enabled] for i in app._menu_items()]
        out.append({"devices": [dev(d) for d in devices], "lowest": shown[-1], "title": app._icon.title,
                    "menu": menu, "notes": list(app._icon.notes)})
    dump("tray.json", out)


# ---------------------------------------------------------------- logg


def loglines():
    cases = [
        ("info", "app_start", {"refresh_seconds": 60}),
        ("warning", "low_battery", {"device": 'Jespers "AirPods" å\\ä\n\t\x01\x7f\u2028😀', "battery": 5}),
        ("debug", "ble_scan_done", {"advertisers": 3, "model": None}),
        ("info", "install_start", {"dir": "C:\\Appar", "autostart": True, "shortcuts": False}),
        ("error", "install_failed", {"fresh": True, "changes": ["key", "run"]}),
        ("error", "x", {"changes": []}),
        ("info", "quit_requested", {}),
    ]
    os.environ["TZ"] = "UTC"
    time.tzset()
    out = []
    for level, msg, extra in cases:
        rec = logging.LogRecord("btbattery.x", getattr(logging, level.upper()), "", 0, msg, (), None)
        rec.created = 1766404805.9
        rec.__dict__.update(extra)
        out.append({"level": level, "msg": msg, "fields": list(extra.items()), "line": JsonFormatter().format(rec)})
    dump("log.json", out)


# ---------------------------------------------------------------- sökvägar


def paths():
    env = {"LOCALAPPDATA": "C:\\Users\\J L\\AppData\\Local", "A_B": "x", "EMPTY": ""}
    os.environ.update(env)
    texts = [
        "", "  ", "C:\\Appar\\X", ' "C:\\Appar\\X" ', "C:/Appar//X/", "C:\\a\\.\\b\\", "C:\\a\\..\\b", "C:", "C:\\", "c:x",
        "\\x", "x\\y", "%LOCALAPPDATA%\\Programs", "%SAKNAS%\\x", "%LOCALAPPDATA", "$A_B\\y", "${A_B}\\y", "${A_B", "$SAKNAS\\y",
        "${SAKNAS}\\y", "C:\\100%%\\$$x", "C:\\'%A_B%'\\%A_B%", "C:\\it's %A_B%", "%EMPTY%C:\\x", "\\\\srv\\share\\x\\", "\\\\srv\\share", ".",
    ]
    out = []
    for text in texts:
        p = PureWindowsPath(ntpath.expandvars(text.strip().strip('"')))
        out.append({"text": text, "path": str(p), "drive": p.drive, "absolute": p.is_absolute()})
    dump("paths.json", out)


# ---------------------------------------------------------------- ikoner


def icons():
    sheet = {64: Image.new("RGBA", (64 * 17, 64 * 6)), 32: Image.new("RGBA", (32 * 17, 32 * 6))}
    masks = bytearray()
    for i, level in enumerate([None, *range(101)]):
        img = tray.make_icon(level)
        buf = io.BytesIO()
        img.save(buf, "ICO")  # samma väg som pystray: Pillow skalar, LoadImage väljer 32x32
        ico = Image.open(buf)
        for size, target in sheet.items():
            ico.size = (size, size)
            target.paste(ico.convert("RGBA"), (i % 17 * size, i // 17 * size))
        text = "?" if level is None else str(level)
        mask = Image.new("L", (64, 64), 0)
        ImageDraw.Draw(mask).text((32, 31), text, font=tray._font(40 if len(text) < 3 else 32), fill=255, anchor="mm")
        x0, y0, x1, y1 = mask.getbbox()
        masks += bytes((x0, y0, x1 - x0, y1 - y0)) + mask.crop((x0, y0, x1, y1)).tobytes()
    for size, target in sheet.items():
        target.save(OUT / f"icons{size}.png")
    (ROOT / "assets").mkdir(exist_ok=True)
    (ROOT / "assets" / "level_text.bin").write_bytes(masks)
    print("textmasker:", len(masks), "byte")


# ---------------------------------------------------------------- appens ikon


def app_icon():
    sys.path.insert(0, str(ROOT))
    for name in ("tkinter", "tkinter.filedialog", "tkinter.messagebox", "tkinter.ttk", "tkinter.font"):
        sys.modules[name] = types.SimpleNamespace(Label=object, Canvas=object, filedialog=None, messagebox=None, ttk=None, font=None)
    import wizard

    images = [Image.open(io.BytesIO(wizard.icon_png(s))) for s in (256, 64, 48, 32, 24, 20, 16)]
    images[0].save(ROOT / "assets" / "app.ico", sizes=[i.size for i in images], append_images=images[1:])


OUT.mkdir(parents=True, exist_ok=True)
packets()
expansions()
tray_states()
loglines()
paths()
icons()
app_icon()
