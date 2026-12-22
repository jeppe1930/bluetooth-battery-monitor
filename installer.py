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
import shutil
import subprocess
import sys
from pathlib import Path
from types import SimpleNamespace

APP_ID = "BluetoothBatteryMonitor"
APP_NAME = "Bluetooth Battery Monitor"
APP_VERSION = "1.0.0"
INSTALL_STEPS = 8  # övre uppskattning för förloppsindikatorn
UNINSTALL_STEPS = 5
MIN_FREE_BYTES = 200 * 1024 * 1024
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
_COPIED_FILES = ("requirements.txt", "installer.py", "wizard.py")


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


def normalize_dir(text: str) -> Path:
    return Path(os.path.expandvars(text.strip().strip('"')))


def _same(a: Path, b: Path) -> bool:
    return os.path.normcase(os.path.abspath(a)) == os.path.normcase(os.path.abspath(b))


def _is_under(child: Path, parent: Path) -> bool:
    c, p = os.path.normcase(os.path.abspath(child)), os.path.normcase(os.path.abspath(parent))
    return c == p or c.startswith(p + os.sep)


def _is_store_python() -> bool:
    return "WindowsApps" in str(getattr(sys, "_base_executable", sys.executable))


def validate_dir(text: str) -> tuple[bool, str]:
    """Kontrollerar vald installationsmapp. Returnerar (ok, meddelande)."""
    if not text.strip():
        return False, "Ange en mapp."
    path = normalize_dir(text)
    if not path.is_absolute() or not path.drive:
        return False, "Ange en fullständig sökväg, t.ex. C:\\Appar\\BluetoothBatteryMonitor."
    if not Path(path.drive + "\\").exists():
        return False, f"Enheten {path.drive} finns inte."
    if path.exists():
        if not path.is_dir():
            return False, "Sökvägen pekar på en fil."
        if any(path.iterdir()) and not is_app_dir(path):
            return False, "Mappen innehåller andra filer. Välj en tom mapp eller en ny undermapp."
    if _is_store_python():
        appdata = [Path(os.environ[v]) for v in ("APPDATA", "LOCALAPPDATA") if v in os.environ]
        if any(_is_under(path, a) for a in appdata) and not _is_under(path, default_dir().parent):
            return False, "Välj en mapp utanför AppData (förutom AppData\\Local\\Programs). Windows döljer annars filerna för appen."
    anchor = path
    while not anchor.exists() and anchor != anchor.parent:
        anchor = anchor.parent
    if not os.access(anchor, os.W_OK):
        return False, "Du saknar skrivrättighet till den här platsen."
    free = shutil.disk_usage(anchor).free
    if free < MIN_FREE_BYTES:
        return False, "För lite ledigt diskutrymme (minst 200 MB behövs)."
    if is_app_dir(path):
        return True, "Befintlig installation hittad. Den uppdateras."
    return True, f"Mappen är OK. Appen behöver cirka 60 MB och du har {free / 1024**3:.1f} GB ledigt."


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


def _schedule_delete(app_dir: Path) -> None:
    """Raderar en appmapp i en egen process med omförsök (filer kan vara låsta tills vi avslutat)."""
    if not is_app_dir(app_dir):
        log.warning("skip_remove_dir", extra={"dir": str(app_dir), "reason": "inte en appmapp"})
        return
    _schedule_remove(app_dir)


def _schedule_remove(app_dir: Path) -> None:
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
    log.info("delete_scheduled", extra={"dir": str(app_dir)})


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
    log.info("install_start", extra={"dir": str(app_dir), "autostart": autostart, "shortcuts": shortcuts})
    ok, message = validate_dir(str(app_dir))
    if not ok:
        raise InstallError(message)

    fresh = not is_app_dir(app_dir)
    # Vad den här körningen ändrat och tidigare värden, så rollback kan återställa i stället för att bara radera
    # (viktigt när appen flyttas och en äldre installation fortfarande är registrerad).
    created: dict[str, object] = {}
    try:
        _install_steps(app_dir, autostart, shortcuts, start_now, step, created)
    except Exception as exc:
        log.error("install_failed", exc_info=True, extra={"fresh": fresh, "changes": sorted(created)})
        if fresh:
            _rollback(app_dir, created)
            raise InstallError(f"{exc}\n\nÄndringarna har ångrats.") from exc
        raise  # uppdatering: den tidigare installationen är orörd tills src byts in sist


def _read_run_value() -> str | None:
    import winreg

    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, _RUN_KEY) as key:
            return winreg.QueryValueEx(key, APP_ID)[0]
    except OSError:
        return None


def _read_uninstall_values() -> list[tuple[str, object, int]] | None:
    import winreg

    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, _UNINSTALL_KEY) as key:
            values, i = [], 0
            while True:
                try:
                    values.append(winreg.EnumValue(key, i))
                except OSError:
                    return values
                i += 1
    except OSError:
        return None


def _rollback(app_dir: Path, created: dict[str, object]) -> None:
    import winreg

    log.warning("rollback_start", extra={"dir": str(app_dir), "changes": sorted(created)})
    stop_running(app_dir)
    if "run" in created:
        try:
            with winreg.CreateKey(winreg.HKEY_CURRENT_USER, _RUN_KEY) as key:
                if created["run"] is None:
                    winreg.DeleteValue(key, APP_ID)
                else:
                    winreg.SetValueEx(key, APP_ID, 0, winreg.REG_SZ, created["run"])
        except OSError:
            log.warning("rollback_run_value_failed", exc_info=True)
    if "key" in created:
        try:
            if created["key"] is None:
                winreg.DeleteKey(winreg.HKEY_CURRENT_USER, _UNINSTALL_KEY)
            else:
                with winreg.CreateKey(winreg.HKEY_CURRENT_USER, _UNINSTALL_KEY) as key:
                    for name, value, kind in created["key"]:
                        winreg.SetValueEx(key, name, 0, kind, value)
        except OSError:
            log.warning("rollback_uninstall_key_failed", exc_info=True)
    if created.get("menu") is True:  # bara om ingen äldre installation äger genvägarna
        _powershell(f"Remove-Item -Recurse -Force -ErrorAction SilentlyContinue {_ps_quote(str(start_menu_dir()))}")
    shutil.rmtree(app_dir, ignore_errors=True)
    if app_dir.exists():
        _schedule_remove(app_dir)
    log.info("rollback_done")


def _install_steps(app_dir: Path, autostart: bool, shortcuts: bool, start_now: bool, step, created: dict[str, object]) -> None:
    import winreg

    step("Stänger körande instans")
    stop_running(app_dir)
    previous = installed_dir()
    if previous is not None and _same(previous, app_dir):
        previous = None

    step("Kopierar filer")
    app_dir.mkdir(parents=True, exist_ok=True)
    src_new = app_dir / "src.new"
    copying = not _same(HERE, app_dir)
    if copying:
        shutil.rmtree(src_new, ignore_errors=True)
        shutil.copytree(HERE / "src", src_new, ignore=shutil.ignore_patterns("__pycache__", "*.pyc"))
        for name in _COPIED_FILES:
            shutil.copy2(HERE / name, app_dir / name)
    venv_dir = app_dir / "venv"
    if not (venv_dir / "Scripts" / "pythonw.exe").exists():
        step("Skapar virtuell miljö")
        _run([str(_console_python()), "-m", "venv", str(venv_dir)], "Skapa venv")
    step("Installerar beroenden")
    _run(
        [str(venv_dir / "Scripts" / "python.exe"), "-m", "pip", "install", "-q", "-r", str(app_dir / "requirements.txt")],
        "pip install",
    )

    # Byt in den nya koden först nu när beroenden är på plats.
    if copying:
        src_dst, src_old = app_dir / "src", app_dir / "src.old"
        shutil.rmtree(src_old, ignore_errors=True)
        if src_dst.exists():
            src_dst.rename(src_old)
        src_new.rename(src_dst)
        shutil.rmtree(src_old, ignore_errors=True)
    (app_dir / "launch.pyw").write_text(_LAUNCHER, encoding="utf-8")

    pythonw = venv_dir / "Scripts" / "pythonw.exe"
    launch = app_dir / "launch.pyw"
    command = f'"{pythonw}" "{launch}"'

    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, _RUN_KEY) as key:
        if autostart:
            step("Aktiverar autostart")
            created["run"] = _read_run_value()
            winreg.SetValueEx(key, APP_ID, 0, winreg.REG_SZ, command)
        else:
            try:
                winreg.DeleteValue(key, APP_ID)
            except OSError:
                log.info("autostart_already_absent")

    if shortcuts:
        step("Skapar genvägar i Startmenyn")
        created["menu"] = previous is None
        menu = start_menu_dir()
        _make_shortcut(menu / f"{APP_NAME}.lnk", pythonw, f'"{launch}"', app_dir)
        _make_shortcut(menu / f"Avinstallera {APP_NAME}.lnk", pythonw, f'"{app_dir / "installer.py"}" --uninstall', app_dir)

    step("Registrerar i Appar och funktioner")
    uninstall_cmd = f'"{pythonw}" "{app_dir / "installer.py"}" --uninstall'
    created["key"] = _read_uninstall_values()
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

    if previous is not None:
        # Den gamla installationen rörs först nu, när den nya är klar.
        step("Tar bort tidigare installation")
        stop_running(previous)
        _schedule_delete(previous)

    if start_now:
        step("Startar appen")
        try:
            subprocess.Popen([str(pythonw), str(launch)], cwd=app_dir, creationflags=_DETACHED | _NO_WINDOW, close_fds=True)
        except OSError:
            # Installationen är klar även om autostarten av den här gången misslyckas.
            log.error("start_failed", exc_info=True)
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

    step("Tar bort programfiler")
    _schedule_delete(app_dir)
    log.info("uninstall_done")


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
        import wizard

        api = SimpleNamespace(
            APP_ID=APP_ID, APP_NAME=APP_NAME, APP_VERSION=APP_VERSION, INSTALL_STEPS=INSTALL_STEPS,
            UNINSTALL_STEPS=UNINSTALL_STEPS, Path=Path, log=log, log_dir=log_dir, default_dir=default_dir,
            installed_dir=installed_dir, is_app_dir=is_app_dir, validate_dir=validate_dir,
            normalize_dir=normalize_dir, install=install, uninstall=uninstall,
        )
        return wizard.run("uninstall" if args.uninstall else "install", api)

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
