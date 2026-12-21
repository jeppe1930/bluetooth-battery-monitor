"""Installations- och avinstallationswizard för Bluetooth Battery Monitor (Windows).

Körs med Windows-Python, antingen direkt (install.bat) eller från WSL (install.sh).
Installerar per användare (ingen admin): kopierar appen, skapar en venv, lägger till
autostart (HKCU Run), Startmeny-genvägar och en post i "Appar och funktioner".

  installer.py                 Grafisk wizard
  installer.py --uninstall     Grafisk avinstallation
  installer.py --silent        Tyst installation med standardval (se --help)
"""

import argparse
import os
import queue
import shutil
import subprocess
import sys
import threading
from pathlib import Path

APP_ID = "BluetoothBatteryMonitor"
APP_NAME = "Bluetooth Battery Monitor"
APP_VERSION = "1.0.0"
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE / "src"))

from btbattery.logger import get_logger, log_dir, setup_logging  # noqa: E402

log = get_logger("installer")

_NO_WINDOW = 0x08000000
_DETACHED = 0x00000008
_RUN_KEY = r"Software\Microsoft\Windows\CurrentVersion\Run"
_UNINSTALL_KEY = rf"Software\Microsoft\Windows\CurrentVersion\Uninstall\{APP_ID}"
_LAUNCHER = (
    "import pathlib\n"
    "import sys\n"
    "sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent / 'src'))\n"
    "from btbattery.__main__ import main\n"
    "main()\n"
)


class InstallError(Exception):
    pass


# --------------------------------------------------------------------------- hjälpare


def default_dir() -> Path:
    return Path(os.environ["LOCALAPPDATA"]) / "Programs" / APP_ID


def start_menu_dir() -> Path:
    return Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs" / APP_NAME


def is_app_dir(path: Path) -> bool:
    return (path / "launch.pyw").is_file() and (path / "src" / "btbattery").is_dir()


def installed_dir() -> Path | None:
    import winreg

    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, _UNINSTALL_KEY) as key:
            value, _ = winreg.QueryValueEx(key, "InstallLocation")
    except OSError:
        return None
    path = Path(value)
    return path if is_app_dir(path) else None


def _ps_quote(text: str) -> str:
    return "'" + text.replace("'", "''") + "'"


def _powershell(script: str) -> subprocess.CompletedProcess:
    return subprocess.run(
        ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", script],
        capture_output=True,
        text=True,
        creationflags=_NO_WINDOW,
    )


def _run(cmd: list[str], what: str) -> None:
    proc = subprocess.run(cmd, capture_output=True, text=True, creationflags=_NO_WINDOW)
    if proc.returncode != 0:
        tail = (proc.stdout + proc.stderr).strip().splitlines()[-8:]
        raise InstallError(f"{what} misslyckades (exit {proc.returncode}):\n" + "\n".join(tail))


def _console_python() -> Path:
    base = Path(getattr(sys, "_base_executable", sys.executable))
    return base.with_name("python.exe")


def stop_running(app_dir: Path) -> None:
    script = (
        "Get-CimInstance Win32_Process | Where-Object { $_.Name -match '^pythonw?\\.exe$' -and $_.CommandLine -and "
        f"$_.CommandLine.Contains('launch.pyw') -and $_.CommandLine.Contains({_ps_quote(str(app_dir))}) }} | "
        "ForEach-Object { Stop-Process -Id $_.ProcessId -Force }"
    )
    proc = _powershell(script)
    if proc.returncode != 0:
        log.warning("stop_running_failed", extra={"stderr": proc.stderr.strip()})


def _make_shortcut(lnk: Path, target: Path, args: str, workdir: Path) -> None:
    # Allt som rör Startmenyn (Roaming) görs via PowerShell: Microsoft Store-Python
    # omdirigerar nämligen sina egna skrivningar under AppData till ett privat paketområde.
    script = (
        f"New-Item -ItemType Directory -Force -Path {_ps_quote(str(lnk.parent))} | Out-Null;"
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut(" + _ps_quote(str(lnk)) + ");"
        f"$s.TargetPath={_ps_quote(str(target))};$s.Arguments={_ps_quote(args)};"
        f"$s.WorkingDirectory={_ps_quote(str(workdir))};$s.Save()"
    )
    proc = _powershell(script)
    if proc.returncode != 0:
        raise InstallError(f"Kunde inte skapa genväg {lnk.name}: {proc.stderr.strip()}")


# --------------------------------------------------------------------------- installation


def install(app_dir: Path, autostart: bool, shortcuts: bool, start_now: bool, step) -> None:
    import winreg

    log.info("install_start", extra={"dir": str(app_dir), "autostart": autostart, "shortcuts": shortcuts})
    if app_dir.exists() and any(app_dir.iterdir()) and not is_app_dir(app_dir):
        raise InstallError(f"{app_dir} finns redan och är inte en tidigare installation. Välj en annan mapp.")

    step("Stänger körande instans")
    stop_running(app_dir)

    step("Kopierar filer")
    app_dir.mkdir(parents=True, exist_ok=True)
    if HERE != app_dir:
        src_dst = app_dir / "src"
        if src_dst.exists():
            shutil.rmtree(src_dst)
        shutil.copytree(HERE / "src", src_dst, ignore=shutil.ignore_patterns("__pycache__", "*.pyc"))
        shutil.copy2(HERE / "requirements.txt", app_dir / "requirements.txt")
        shutil.copy2(HERE / "installer.py", app_dir / "installer.py")
    (app_dir / "launch.pyw").write_text(_LAUNCHER, encoding="utf-8")

    venv_dir = app_dir / "venv"
    if not (venv_dir / "Scripts" / "pythonw.exe").exists():
        step("Skapar virtuell miljö")
        _run([str(_console_python()), "-m", "venv", str(venv_dir)], "Skapa venv")
    step("Installerar beroenden (kan ta en minut)")
    _run(
        [str(venv_dir / "Scripts" / "python.exe"), "-m", "pip", "install", "-q", "-r", str(app_dir / "requirements.txt")],
        "pip install",
    )

    pythonw = venv_dir / "Scripts" / "pythonw.exe"
    launch = app_dir / "launch.pyw"
    command = f'"{pythonw}" "{launch}"'

    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, _RUN_KEY) as key:
        if autostart:
            step("Aktiverar autostart")
            winreg.SetValueEx(key, APP_ID, 0, winreg.REG_SZ, command)
        else:
            try:
                winreg.DeleteValue(key, APP_ID)
            except OSError:
                pass

    if shortcuts:
        step("Skapar genvägar i Startmenyn")
        menu = start_menu_dir()
        _make_shortcut(menu / f"{APP_NAME}.lnk", pythonw, f'"{launch}"', app_dir)
        _make_shortcut(menu / f"Avinstallera {APP_NAME}.lnk", pythonw, f'"{app_dir / "installer.py"}" --uninstall', app_dir)

    step("Registrerar i Appar och funktioner")
    uninstall_cmd = f'"{pythonw}" "{app_dir / "installer.py"}" --uninstall'
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, _UNINSTALL_KEY) as key:
        for name, value in (
            ("DisplayName", APP_NAME),
            ("DisplayVersion", APP_VERSION),
            ("Publisher", "jeppe1930"),
            ("InstallLocation", str(app_dir)),
            ("UninstallString", uninstall_cmd),
        ):
            winreg.SetValueEx(key, name, 0, winreg.REG_SZ, value)
        winreg.SetValueEx(key, "NoModify", 0, winreg.REG_DWORD, 1)
        winreg.SetValueEx(key, "NoRepair", 0, winreg.REG_DWORD, 1)

    if start_now:
        step("Startar appen")
        subprocess.Popen([str(pythonw), str(launch)], cwd=app_dir, creationflags=_DETACHED | _NO_WINDOW, close_fds=True)
    log.info("install_done", extra={"dir": str(app_dir)})


def uninstall(app_dir: Path, step) -> None:
    import winreg

    log.info("uninstall_start", extra={"dir": str(app_dir)})
    step("Stänger körande instans")
    stop_running(app_dir)

    step("Tar bort autostart")
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, _RUN_KEY, 0, winreg.KEY_SET_VALUE) as key:
            winreg.DeleteValue(key, APP_ID)
    except OSError:
        log.info("autostart_not_present")

    step("Tar bort genvägar")
    _powershell(f"Remove-Item -Recurse -Force -ErrorAction SilentlyContinue {_ps_quote(str(start_menu_dir()))}")

    step("Tar bort registerpost")
    try:
        winreg.DeleteKey(winreg.HKEY_CURRENT_USER, _UNINSTALL_KEY)
    except OSError:
        log.info("uninstall_key_not_present")

    if is_app_dir(app_dir):
        step("Tar bort programfiler")
        # Filer i venv kan vara låsta tills den här processen avslutats, så radera i efterhand
        # med omförsök i en egen, frikopplad process.
        cleanup = (
            f"$d={_ps_quote(str(app_dir))};"
            "for($i=0;$i -lt 15;$i++){Start-Sleep 2;Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $d;"
            "if(-not(Test-Path $d)){break}}"
        )
        cmd = ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", cleanup]
        flags = _NO_WINDOW | 0x00000200  # + CREATE_NEW_PROCESS_GROUP (DETACHED_PROCESS dödar PowerShell)
        try:
            subprocess.Popen(cmd, creationflags=flags | 0x01000000, close_fds=True)  # CREATE_BREAKAWAY_FROM_JOB
        except OSError:
            subprocess.Popen(cmd, creationflags=flags, close_fds=True)
    else:
        log.warning("skip_remove_dir", extra={"dir": str(app_dir), "reason": "inte en appmapp"})
    log.info("uninstall_done")


# --------------------------------------------------------------------------- grafisk wizard


def run_wizard(mode: str) -> int:
    import tkinter as tk
    from tkinter import filedialog, ttk

    existing = installed_dir()
    root = tk.Tk()
    root.title(f"{APP_NAME} – {'Avinstallation' if mode == 'uninstall' else 'Installation'}")
    root.geometry("520x380")
    root.resizable(False, False)

    mode_var = tk.StringVar(value=mode)
    dir_var = tk.StringVar(value=str(existing or default_dir()))
    autostart_var = tk.BooleanVar(value=True)
    shortcuts_var = tk.BooleanVar(value=True)
    start_var = tk.BooleanVar(value=True)
    messages: queue.Queue = queue.Queue()
    state = {"page": 0, "done": False, "error": None}

    body = ttk.Frame(root, padding=16)
    body.pack(fill="both", expand=True)
    nav = ttk.Frame(root, padding=(16, 0, 16, 12))
    nav.pack(fill="x")
    back_btn = ttk.Button(nav, text="< Tillbaka")
    next_btn = ttk.Button(nav, text="Nästa >")
    cancel_btn = ttk.Button(nav, text="Avbryt", command=root.destroy)
    cancel_btn.pack(side="right")
    next_btn.pack(side="right", padx=6)
    back_btn.pack(side="right")

    def clear():
        for child in body.winfo_children():
            child.destroy()

    def heading(text):
        ttk.Label(body, text=text, font=("Segoe UI", 13, "bold")).pack(anchor="w", pady=(0, 10))

    def page_welcome():
        clear()
        heading(f"Välkommen till {APP_NAME}")
        ttk.Label(
            body,
            wraplength=480,
            justify="left",
            text="Visar batterinivå för dina Bluetooth-enheter (inklusive AirPods) i aktivitetsfältet.\n\n"
            "Installationen sker för ditt användarkonto och kräver inte administratör.",
        ).pack(anchor="w")
        if existing:
            ttk.Label(body, text=f"\nBefintlig installation hittad:\n{existing}", justify="left").pack(anchor="w")
            ttk.Radiobutton(body, text="Uppdatera / installera om", value="install", variable=mode_var).pack(anchor="w", pady=(8, 0))
            ttk.Radiobutton(body, text="Avinstallera", value="uninstall", variable=mode_var).pack(anchor="w")
        back_btn.state(["disabled"])
        next_btn.configure(text="Nästa >", command=to_options)

    def to_options():
        state["page"] = 1
        clear()
        back_btn.state(["!disabled"])
        back_btn.configure(command=page_welcome)
        if mode_var.get() == "uninstall":
            heading("Avinstallera")
            ttk.Label(body, text=f"Följande tas bort:\n{existing or dir_var.get()}\n\nAutostart, genvägar, registerpost och loggar tas också bort.", justify="left").pack(anchor="w")
            next_btn.configure(text="Avinstallera", command=to_progress)
            return
        heading("Alternativ")
        ttk.Label(body, text="Installationsmapp:").pack(anchor="w")
        row = ttk.Frame(body)
        row.pack(fill="x", pady=(0, 10))
        ttk.Entry(row, textvariable=dir_var).pack(side="left", fill="x", expand=True)
        ttk.Button(row, text="Bläddra…", command=lambda: dir_var.set(filedialog.askdirectory(initialdir=dir_var.get()) or dir_var.get())).pack(side="left", padx=(6, 0))
        ttk.Checkbutton(body, text="Starta automatiskt när jag loggar in i Windows", variable=autostart_var).pack(anchor="w")
        ttk.Checkbutton(body, text="Skapa genvägar i Startmenyn", variable=shortcuts_var).pack(anchor="w")
        ttk.Checkbutton(body, text="Starta appen när installationen är klar", variable=start_var).pack(anchor="w")
        next_btn.configure(text="Installera", command=to_progress)

    def to_progress():
        state["page"] = 2
        clear()
        heading("Avinstallerar…" if mode_var.get() == "uninstall" else "Installerar…")
        bar = ttk.Progressbar(body, mode="indeterminate")
        bar.pack(fill="x", pady=6)
        bar.start(12)
        text = tk.Text(body, height=10, state="disabled")
        text.pack(fill="both", expand=True)
        back_btn.state(["disabled"])
        next_btn.state(["disabled"])
        cancel_btn.state(["disabled"])

        def step(msg):
            log.info("step", extra={"step": msg})
            messages.put(msg)

        def work():
            try:
                if mode_var.get() == "uninstall":
                    uninstall(existing or Path(dir_var.get()), step)
                else:
                    install(Path(dir_var.get()), autostart_var.get(), shortcuts_var.get(), start_var.get(), step)
            except Exception as exc:
                log.error("wizard_failed", exc_info=True)
                state["error"] = str(exc)
            state["done"] = True

        def poll():
            while not messages.empty():
                text.configure(state="normal")
                text.insert("end", "• " + messages.get() + "\n")
                text.configure(state="disabled")
            if state["done"]:
                bar.stop()
                to_done()
            else:
                root.after(150, poll)

        threading.Thread(target=work, daemon=True).start()
        poll()

    def to_done():
        clear()
        uninstalling = mode_var.get() == "uninstall"
        if state["error"]:
            heading("Något gick fel")
            ttk.Label(body, text=state["error"], wraplength=480, justify="left").pack(anchor="w")
            ttk.Label(body, text=f"\nDetaljer finns i loggen:\n{log_dir() / 'app.log'}", justify="left").pack(anchor="w")
        else:
            heading("Avinstallationen är klar" if uninstalling else "Installationen är klar")
            ttk.Label(
                body,
                wraplength=480,
                justify="left",
                text="Programmet är borttaget." if uninstalling else "Ikonen visas i aktivitetsfältet (kolla under ^ om den är dold).",
            ).pack(anchor="w")
        next_btn.state(["!disabled"])
        next_btn.configure(text="Slutför", command=root.destroy)
        cancel_btn.pack_forget()

    if mode == "uninstall" and existing is None:
        page_welcome()
        clear()
        heading("Ingen installation hittades")
        ttk.Label(body, text="Det finns inget att avinstallera.").pack(anchor="w")
        next_btn.configure(text="Stäng", command=root.destroy)
        back_btn.state(["disabled"])
    elif mode == "uninstall":
        to_options()
        back_btn.state(["disabled"])
    else:
        page_welcome()
    root.mainloop()
    return 1 if state["error"] else 0


# --------------------------------------------------------------------------- CLI


def main() -> int:
    parser = argparse.ArgumentParser(description=f"Installera eller avinstallera {APP_NAME}")
    parser.add_argument("--uninstall", action="store_true", help="avinstallera")
    parser.add_argument("--silent", action="store_true", help="kör utan GUI med standardval")
    parser.add_argument("--dir", type=Path, help="installationsmapp")
    parser.add_argument("--no-autostart", action="store_true")
    parser.add_argument("--no-shortcuts", action="store_true")
    parser.add_argument("--no-start", action="store_true", help="starta inte appen efter installation")
    args = parser.parse_args()

    if os.name != "nt":
        sys.stderr.write("Installern måste köras med Windows-Python. Från WSL: ./install.sh\n")
        return 1

    setup_logging()
    log.info("installer_start", extra={"uninstall": args.uninstall, "silent": args.silent})

    use_gui = not args.silent
    if use_gui:
        try:
            import tkinter  # noqa: F401
        except ImportError:
            log.warning("tkinter_missing_fallback_silent")
            use_gui = False

    if use_gui:
        return run_wizard("uninstall" if args.uninstall else "install")

    def step(msg: str) -> None:
        log.info("step", extra={"step": msg})
        if sys.stdout is not None:
            sys.stdout.write(msg + "\n")

    try:
        if args.uninstall:
            target = installed_dir() or args.dir
            if target is None:
                step("Ingen installation hittades")
                return 0
            uninstall(target, step)
        else:
            install(args.dir or installed_dir() or default_dir(), not args.no_autostart, not args.no_shortcuts, not args.no_start, step)
    except Exception:
        log.error("silent_failed", exc_info=True)
        raise
    return 0


if __name__ == "__main__":
    sys.exit(main())
