"""Grafisk wizard (tkinter) för installern. Startas från installer.py med en `api`-namnrymd."""

import base64
import ctypes
import os
import queue
import struct
import threading
import tkinter as tk
import zlib
from tkinter import filedialog, messagebox, ttk
from tkinter import font as tkfont

# Färgpalett
ACCENT = "#2563EB"
ACCENT_HOVER = "#1D4ED8"
ACCENT_DISABLED = "#93B4F5"
SIDEBAR = "#0F172A"
SIDEBAR_TEXT = "#94A3B8"
TEXT = "#111827"
MUTED = "#6B7280"
BORDER = "#D1D5DB"
FOOTER = "#F3F4F6"
WHITE = "#FFFFFF"
SUCCESS = "#16A34A"
DANGER = "#DC2626"
WARN_BG = "#EFF6FF"


# --------------------------------------------------------------------------- ikon (utan beroenden)


def _png(width: int, height: int, rgba: bytearray) -> bytes:
    def chunk(tag: bytes, data: bytes) -> bytes:
        body = tag + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)

    raw = b"".join(b"\x00" + bytes(rgba[y * width * 4 : (y + 1) * width * 4]) for y in range(height))
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def _in_poly(x: float, y: float, poly: list[tuple[float, float]]) -> bool:
    inside = False
    j = len(poly) - 1
    for i in range(len(poly)):
        xi, yi = poly[i]
        xj, yj = poly[j]
        if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi) + xi:
            inside = not inside
        j = i
    return inside


def _in_round_rect(x: float, y: float, x0: float, y0: float, x1: float, y1: float, r: float) -> bool:
    if not (x0 <= x <= x1 and y0 <= y <= y1):
        return False
    cx = min(max(x, x0 + r), x1 - r)
    cy = min(max(y, y0 + r), y1 - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r


def icon_png(size: int, body: str = "#22C55E") -> bytes:
    """Batteri med blixt, ritad med 3x3 antialiasing i en 64x64-rymd."""
    br, bg, bb = (int(body[i : i + 2], 16) for i in (1, 3, 5))
    bolt = [(34, 19), (22, 35), (30, 35), (27, 47), (42, 29), (34, 29), (38, 19)]
    ss = 3
    px = bytearray(size * size * 4)
    for py in range(size):
        for pxl in range(size):
            r = g = b = a = 0
            for sy in range(ss):
                for sx in range(ss):
                    x = (pxl + (sx + 0.5) / ss) * 64 / size
                    y = (py + (sy + 0.5) / ss) * 64 / size
                    if _in_poly(x, y, bolt):
                        r, g, b, a = r + 255, g + 255, b + 255, a + 255
                    elif _in_round_rect(x, y, 4, 15, 55, 49, 8) or _in_round_rect(x, y, 54, 26, 61, 38, 3):
                        r, g, b, a = r + br, g + bg, b + bb, a + 255
            n = ss * ss
            if a:
                i = (py * size + pxl) * 4
                px[i : i + 4] = bytes((r * 255 // a, g * 255 // a, b * 255 // a, a // n))
    return _png(size, size, px)


# --------------------------------------------------------------------------- widgets


class Button(tk.Label):
    """Platt knapp med hover. `primary` ger fylld accentfärg."""

    def __init__(self, master, text, command, primary=False, font=None, pad=(22, 9)):
        self._primary = primary
        self._command = command
        self._enabled = True
        super().__init__(
            master,
            text=text,
            font=font,
            padx=pad[0],
            pady=pad[1],
            cursor="hand2",
            fg=WHITE if primary else TEXT,
            bg=ACCENT if primary else WHITE,
            highlightthickness=1,
            highlightbackground=ACCENT if primary else BORDER,
        )
        self.bind("<Enter>", lambda _e: self._paint(True))
        self.bind("<Leave>", lambda _e: self._paint(False))
        self.bind("<Button-1>", lambda _e: self._command() if self._enabled and self._command else None)

    def _paint(self, hover: bool) -> None:
        if not self._enabled:
            bg = ACCENT_DISABLED if self._primary else FOOTER
            fg = WHITE if self._primary else MUTED
            border = bg if self._primary else BORDER
        elif self._primary:
            bg, fg, border = (ACCENT_HOVER if hover else ACCENT), WHITE, (ACCENT_HOVER if hover else ACCENT)
        else:
            bg, fg, border = (FOOTER if hover else WHITE), TEXT, BORDER
        self.configure(bg=bg, fg=fg, highlightbackground=border, cursor="hand2" if self._enabled else "arrow")

    def configure_button(self, text=None, command=None, enabled=True) -> None:
        if text is not None:
            self.configure(text=text)
        self._command = command
        self._enabled = enabled
        self._paint(False)

    def invoke(self) -> None:
        if self._enabled and self._command:
            self._command()


class ProgressBar(tk.Canvas):
    """Jämn förloppsindikator med easing mot målvärdet."""

    def __init__(self, master, width, height, **kw):
        super().__init__(master, width=width, height=height, bg=WHITE, highlightthickness=0, **kw)
        self._bw, self._bh = width, height
        self._target = 0.0
        self._shown = 0.0
        self._ease()

    def set(self, fraction: float) -> None:
        self._target = max(0.0, min(1.0, fraction))

    def _ease(self) -> None:
        self._shown += (self._target - self._shown) * 0.12
        if abs(self._target - self._shown) < 0.002:
            self._shown = self._target
        self.delete("all")
        r = self._bh / 2
        self._pill(0, self._bw, "#E5E7EB", r)
        if self._shown > 0:
            self._pill(0, max(self._bh, self._bw * self._shown), ACCENT, r)
        self.after(30, self._ease)

    def _pill(self, x0, x1, color, r):
        self.create_oval(x0, 0, x0 + 2 * r, self._bh, fill=color, outline=color)
        self.create_oval(x1 - 2 * r, 0, x1, self._bh, fill=color, outline=color)
        self.create_rectangle(x0 + r, 0, x1 - r, self._bh, fill=color, outline=color)


# --------------------------------------------------------------------------- wizard


class Wizard:
    def __init__(self, mode: str, api) -> None:
        self.api = api
        self.mode = mode  # "install" | "uninstall"
        self.existing = api.installed_dir()
        self.error: str | None = None
        self.busy = False
        self._queue: queue.Queue = queue.Queue()

        try:
            ctypes.windll.shcore.SetProcessDpiAwareness(1)
        except Exception:
            api.log.warning("dpi_awareness_failed", exc_info=True)
        self.root = tk.Tk()
        self.root.report_callback_exception = lambda *exc: api.log.error("gui_exception", exc_info=exc)
        self.k = self.root.winfo_fpixels("1i") / 96.0
        self.root.title(f"{api.APP_NAME} – {'Avinstallation' if mode == 'uninstall' else 'Installation'}")
        self.root.configure(bg=WHITE)
        self.root.resizable(False, False)
        self.root.protocol("WM_DELETE_WINDOW", self.on_cancel)
        w, h = self.s(780), self.s(520)
        x = (self.root.winfo_screenwidth() - w) // 2
        y = (self.root.winfo_screenheight() - h) // 3
        self.root.geometry(f"{w}x{h}+{x}+{y}")

        fam = "Segoe UI"
        self.f_body = tkfont.Font(family=fam, size=-self.s(14))
        self.f_small = tkfont.Font(family=fam, size=-self.s(12))
        self.f_bold = tkfont.Font(family=fam, size=-self.s(14), weight="bold")
        self.f_title = tkfont.Font(family=fam, size=-self.s(26), weight="bold")
        self.f_side = tkfont.Font(family=fam, size=-self.s(13))
        self.f_side_b = tkfont.Font(family=fam, size=-self.s(13), weight="bold")
        self.f_brand = tkfont.Font(family=fam, size=-self.s(15), weight="bold")

        style = ttk.Style(self.root)
        style.configure("W.TCheckbutton", background=WHITE, font=self.f_body)
        style.map("W.TCheckbutton", background=[("active", WHITE)])

        self.logo = tk.PhotoImage(data=base64.b64encode(icon_png(self.s(44))))
        self.root.iconphoto(True, tk.PhotoImage(data=base64.b64encode(icon_png(32))))

        self.steps = (
            ["Bekräfta", "Avinstallerar", "Klart"]
            if mode == "uninstall"
            else ["Välkommen", "Alternativ", "Installerar", "Klart"]
        )
        self._build_chrome()
        self.root.bind("<Return>", lambda _e: self.btn_primary.invoke())
        self.root.bind("<Escape>", lambda _e: self.on_cancel())

        self.dir_var = tk.StringVar(value=str(self.existing or api.default_dir()))
        self.autostart = tk.BooleanVar(value=True)
        self.shortcuts = tk.BooleanVar(value=True)
        self.start_now = tk.BooleanVar(value=True)

        if mode == "uninstall":
            if self.existing:
                self.page_uninstall_confirm()
            else:
                self.page_nothing()
        else:
            self.page_welcome()

    # ---- hjälpare

    def s(self, px: float) -> int:
        return int(round(px * getattr(self, "k", 1.0)))

    def _build_chrome(self) -> None:
        r = self.root
        r.grid_columnconfigure(1, weight=1)
        r.grid_rowconfigure(0, weight=1)

        side = tk.Frame(r, bg=SIDEBAR, width=self.s(220))
        side.grid(row=0, column=0, rowspan=2, sticky="ns")
        side.grid_propagate(False)
        brand = tk.Frame(side, bg=SIDEBAR)
        brand.pack(anchor="w", padx=self.s(24), pady=(self.s(32), self.s(34)))
        tk.Label(brand, image=self.logo, bg=SIDEBAR).pack(anchor="w")
        tk.Label(brand, text="Bluetooth\nBattery Monitor", font=self.f_brand, fg=WHITE, bg=SIDEBAR, justify="left").pack(
            anchor="w", pady=(self.s(10), 0)
        )
        self.steps_frame = tk.Frame(side, bg=SIDEBAR)
        self.steps_frame.pack(fill="x")
        self._build_steps()
        tk.Label(side, text=f"v{self.api.APP_VERSION}", font=self.f_small, fg="#475569", bg=SIDEBAR).pack(
            side="bottom", anchor="w", padx=self.s(24), pady=self.s(16)
        )

        self.content = tk.Frame(r, bg=WHITE)
        self.content.grid(row=0, column=1, sticky="nsew", padx=self.s(40), pady=(self.s(36), self.s(10)))

        footer = tk.Frame(r, bg=FOOTER, height=self.s(64))
        footer.grid(row=1, column=1, sticky="ew")
        footer.grid_propagate(False)
        tk.Frame(footer, bg=BORDER, height=1).place(relx=0, rely=0, relwidth=1)
        btns = tk.Frame(footer, bg=FOOTER)
        btns.place(relx=1.0, rely=0.5, anchor="e", x=-self.s(24))
        self.btn_cancel = Button(btns, "Avbryt", self.on_cancel, font=self.f_body)
        self.btn_primary = Button(btns, "Nästa", None, primary=True, font=self.f_body)
        self.btn_back = Button(btns, "Tillbaka", None, font=self.f_body)
        self.btn_back.grid(row=0, column=0, padx=(0, self.s(8)))
        self.btn_primary.grid(row=0, column=1, padx=(0, self.s(8)))
        self.btn_cancel.grid(row=0, column=2)

    def _build_steps(self) -> None:
        for child in self.steps_frame.winfo_children():
            child.destroy()
        self.step_labels = []
        for name in self.steps:
            lab = tk.Label(self.steps_frame, text=name, font=self.f_side, fg=SIDEBAR_TEXT, bg=SIDEBAR, anchor="w")
            lab.pack(fill="x", padx=self.s(24), pady=self.s(6))
            self.step_labels.append(lab)

    def set_step(self, index: int) -> None:
        for i, lab in enumerate(self.step_labels):
            if i < index:
                lab.configure(text=f"✓  {self.steps[i]}", fg=SUCCESS, font=self.f_side)
            elif i == index:
                lab.configure(text=f"●  {self.steps[i]}", fg=WHITE, font=self.f_side_b)
            else:
                lab.configure(text=f"○  {self.steps[i]}", fg=SIDEBAR_TEXT, font=self.f_side)

    def nav(self, back=None, primary=None, primary_enabled=True, cancel=True, cancel_text="Avbryt") -> None:
        self.btn_back.configure_button(command=back, enabled=back is not None)
        if back is None:
            self.btn_back.grid_remove()
        else:
            self.btn_back.grid()
        text, cmd = primary if primary else ("", None)
        self.btn_primary.configure_button(text=text, command=cmd, enabled=bool(primary) and primary_enabled)
        if primary:
            self.btn_primary.grid()
        else:
            self.btn_primary.grid_remove()
        if cancel:
            self.btn_cancel.grid()
            self.btn_cancel.configure_button(text=cancel_text, command=self.on_cancel)
        else:
            self.btn_cancel.grid_remove()

    def clear(self, title: str, subtitle: str = "") -> None:
        for child in self.content.winfo_children():
            child.destroy()
        tk.Label(self.content, text=title, font=self.f_title, fg=TEXT, bg=WHITE, anchor="w").pack(fill="x")
        if subtitle:
            tk.Label(
                self.content, text=subtitle, font=self.f_body, fg=MUTED, bg=WHITE, anchor="w",
                justify="left", wraplength=self.s(480),
            ).pack(fill="x", pady=(self.s(6), 0))
        tk.Frame(self.content, bg=WHITE, height=self.s(18)).pack()

    def label(self, text, muted=False, bold=False, color=None, pady=(0, 0), wrap=480):
        lab = tk.Label(
            self.content, text=text, bg=WHITE, anchor="w", justify="left", wraplength=self.s(wrap),
            font=self.f_bold if bold else self.f_body, fg=color or (MUTED if muted else TEXT),
        )
        lab.pack(fill="x", pady=pady)
        return lab

    def on_cancel(self) -> None:
        if self.busy:
            messagebox.showinfo(self.api.APP_NAME, "Vänta tills åtgärden är klar.", parent=self.root)
            return
        if self._finished:
            self.root.destroy()
            return
        if messagebox.askyesno(self.api.APP_NAME, "Vill du avbryta?", parent=self.root):
            self.api.log.info("wizard_cancelled")
            self.root.destroy()

    _finished = False

    # ---- sidor: installation

    def page_welcome(self) -> None:
        self.set_step(0)
        self.clear("Välkommen", "Se batterinivån för dina Bluetooth-enheter direkt i aktivitetsfältet.")
        for line in (
            "Visar lägsta nivå som ikon och alla enheter i menyn",
            "Stöd för AirPods (vänster, höger och fodral)",
            "Notis när en enhet börjar bli tom",
            "Installeras för ditt konto, ingen administratör behövs",
        ):
            row = tk.Frame(self.content, bg=WHITE)
            row.pack(fill="x", pady=self.s(4))
            tk.Label(row, text="✓", font=self.f_bold, fg=SUCCESS, bg=WHITE).pack(side="left", padx=(0, self.s(10)))
            tk.Label(row, text=line, font=self.f_body, fg=TEXT, bg=WHITE).pack(side="left")
        if self.existing:
            box = tk.Frame(self.content, bg=WARN_BG, padx=self.s(14), pady=self.s(10))
            box.pack(fill="x", pady=(self.s(18), 0))
            tk.Label(
                box, text=f"Redan installerad i:\n{self.existing}\nInstallationen uppdateras.", font=self.f_small,
                bg=WARN_BG, fg=TEXT, justify="left", anchor="w", wraplength=self.s(450),
            ).pack(fill="x")
            link = tk.Label(self.content, text="Avinstallera i stället", font=self.f_small, fg=ACCENT, bg=WHITE, cursor="hand2")
            link.pack(anchor="w", pady=(self.s(10), 0))
            link.bind("<Button-1>", lambda _e: self.switch_to_uninstall())
        self.nav(primary=("Nästa", self.page_options))

    def switch_to_uninstall(self) -> None:
        self.mode = "uninstall"
        self.steps = ["Bekräfta", "Avinstallerar", "Klart"]
        self._build_steps()
        self.root.title(f"{self.api.APP_NAME} – Avinstallation")
        self.page_uninstall_confirm()

    def page_options(self) -> None:
        self.set_step(1)
        self.clear("Alternativ", "Välj var appen ska installeras och hur den ska startas.")
        self.label("Installationsmapp", bold=True)
        row = tk.Frame(self.content, bg=WHITE)
        row.pack(fill="x", pady=(self.s(6), 0))
        entry = tk.Entry(
            row, textvariable=self.dir_var, font=self.f_body, relief="flat", highlightthickness=1,
            highlightbackground=BORDER, highlightcolor=ACCENT, fg=TEXT,
        )
        entry.pack(side="left", fill="x", expand=True, ipady=self.s(6))
        Button(row, "Bläddra…", self.browse, font=self.f_body, pad=(16, 6)).pack(side="left", padx=(self.s(8), 0))
        self.dir_msg = tk.Label(self.content, text="", font=self.f_small, bg=WHITE, anchor="w", justify="left", wraplength=self.s(480))
        self.dir_msg.pack(fill="x", pady=(self.s(6), self.s(16)))
        for text, var in (
            ("Starta automatiskt när jag loggar in i Windows", self.autostart),
            ("Skapa genvägar i Startmenyn", self.shortcuts),
            ("Starta appen när installationen är klar", self.start_now),
        ):
            ttk.Checkbutton(self.content, text=text, variable=var, style="W.TCheckbutton").pack(anchor="w", pady=self.s(4))
        self._trace = self.dir_var.trace_add("write", lambda *_: self.validate())
        self.nav(back=self._back_to_welcome, primary=("Installera", self.start_work))
        self.validate()
        entry.focus_set()

    def _back_to_welcome(self) -> None:
        self.dir_var.trace_remove("write", self._trace)
        self.page_welcome()

    def browse(self) -> None:
        start = self.dir_var.get()
        chosen = filedialog.askdirectory(initialdir=start if os.path.isdir(start) else os.path.expanduser("~"), parent=self.root)
        if chosen:
            # Foldern väljs som förälder; lägg till appmapp om den inte redan är en appmapp/tom
            path = os.path.normpath(chosen)
            if os.path.isdir(path) and os.listdir(path) and not self.api.is_app_dir(self.api.Path(path)):
                path = os.path.join(path, self.api.APP_ID)
            self.dir_var.set(path)

    def validate(self) -> None:
        ok, msg = self.api.validate_dir(self.dir_var.get())
        self.dir_msg.configure(text=msg, fg=MUTED if ok else DANGER)
        self.btn_primary.configure_button(command=self.start_work, enabled=ok)

    def page_nothing(self) -> None:
        self.set_step(0)
        self.clear("Ingenting att avinstallera", f"{self.api.APP_NAME} är inte installerat för det här kontot.")
        self.nav(primary=("Stäng", self.root.destroy), cancel=False)
        self._finished = True

    # ---- sidor: avinstallation

    def page_uninstall_confirm(self) -> None:
        self.set_step(0)
        self.clear("Avinstallera", f"{self.api.APP_NAME} tas bort från den här datorn.")
        self.label("Följande tas bort", bold=True, pady=(0, self.s(6)))
        for line in (str(self.existing), "Autostart, genvägar och registerpost", "Loggfiler"):
            self.label(f"•   {line}", pady=(self.s(2), self.s(2)))
        self.nav(primary=("Avinstallera", self.start_work))

    # ---- arbete

    def start_work(self) -> None:
        uninstalling = self.mode == "uninstall"
        self.set_step(1 if uninstalling else 2)
        self.clear("Avinstallerar…" if uninstalling else "Installerar…", "Det här tar en liten stund. Stäng inte fönstret.")
        self.bar = ProgressBar(self.content, width=self.s(480), height=self.s(8))
        self.bar.pack(anchor="w", pady=(0, self.s(16)))
        self.list_frame = tk.Frame(self.content, bg=WHITE)
        self.list_frame.pack(fill="x")
        self.current: tk.Label | None = None
        self.nav(primary=None, cancel=False)
        self.busy = True
        total = self.api.UNINSTALL_STEPS if uninstalling else self.api.INSTALL_STEPS
        self.done_steps = 0
        self.total_steps = total

        def step(msg: str) -> None:
            self.api.log.info("step", extra={"step": msg})
            self._queue.put(("step", msg))

        def work() -> None:
            try:
                if uninstalling:
                    self.api.uninstall(self.existing, step)
                else:
                    self.api.install(
                        self.api.normalize_dir(self.dir_var.get()),
                        self.autostart.get(), self.shortcuts.get(), self.start_now.get(), step,
                    )
            except Exception as exc:
                self.api.log.error("wizard_failed", exc_info=True)
                self.error = str(exc)
            self._queue.put(("done", None))

        threading.Thread(target=work, daemon=True).start()
        self.poll()

    def poll(self) -> None:
        while not self._queue.empty():
            kind, msg = self._queue.get()
            if kind == "step":
                self._mark_done()
                self.current = tk.Label(self.list_frame, text=f"●   {msg}…", font=self.f_bold, fg=TEXT, bg=WHITE, anchor="w")
                self.current.pack(fill="x", pady=self.s(2))
                self._current_text = msg
                self.bar.set(min(0.97, self.done_steps / self.total_steps))
            else:
                self._mark_done()
                self.bar.set(1.0)
                self.busy = False
                self.root.after(500, self.page_done)
                return
        self.root.after(80, self.poll)

    def _mark_done(self) -> None:
        if self.current is not None:
            self.current.configure(text=f"✓   {self._current_text}", fg=SUCCESS, font=self.f_body)
            self.done_steps += 1
            self.current = None

    # ---- klar

    def page_done(self) -> None:
        uninstalling = self.mode == "uninstall"
        self.set_step(len(self.steps) - 1)
        for child in self.content.winfo_children():
            child.destroy()
        ok = self.error is None
        canvas = tk.Canvas(self.content, width=self.s(64), height=self.s(64), bg=WHITE, highlightthickness=0)
        canvas.pack(anchor="w", pady=(self.s(8), self.s(14)))
        color = SUCCESS if ok else DANGER
        canvas.create_oval(2, 2, self.s(62), self.s(62), fill=color, outline=color)
        canvas.create_text(self.s(32), self.s(32), text="✓" if ok else "✕", fill=WHITE, font=("Segoe UI", -self.s(34), "bold"))
        title = "Något gick fel" if not ok else ("Avinstallationen är klar" if uninstalling else "Installationen är klar")
        tk.Label(self.content, text=title, font=self.f_title, fg=TEXT, bg=WHITE, anchor="w").pack(fill="x")
        if not ok:
            self.label(self.error, pady=(self.s(8), 0))
            self.label(f"Loggen finns i {self.api.log_dir()}", muted=True, pady=(self.s(8), 0))
            self.nav(primary=("Stäng", self.root.destroy), cancel=False)
            self.btn_back.grid()
            self.btn_back.configure_button(text="Öppna loggmapp", command=lambda: os.startfile(self.api.log_dir()), enabled=True)
        elif uninstalling:
            self.label(f"{self.api.APP_NAME} är borttaget.", muted=True, pady=(self.s(8), 0))
            self.nav(primary=("Slutför", self.root.destroy), cancel=False)
        else:
            self.label(
                "Ikonen visas i aktivitetsfältet. Om du inte ser den, klicka på pilen (^) och dra ut den.",
                muted=True, pady=(self.s(8), self.s(8)),
            )
            self.label(f"Installerad i {self.dir_var.get()}", muted=True)
            self.nav(primary=("Slutför", self.root.destroy), cancel=False)
        self._finished = True

    def run(self) -> int:
        self.root.mainloop()
        return 1 if self.error else 0


def run(mode: str, api) -> int:
    return Wizard(mode, api).run()
