import ctypes
import sys

from .logger import get_logger, setup_logging

_MUTEX_NAME = "Local\\BluetoothBatteryMonitor.SingleInstance"
_ERROR_ALREADY_EXISTS = 183
_mutex_handle = None  # hålls öppen så länge processen lever


def acquire_single_instance() -> bool:
    """Returnerar False om en annan instans redan körs i den här Windows-sessionen."""
    global _mutex_handle
    if sys.platform != "win32":
        return True
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.CreateMutexW.restype = ctypes.c_void_p
    handle = kernel32.CreateMutexW(None, False, _MUTEX_NAME)
    if not handle:
        # Kan inte avgöra, så hellre starta än att blockera appen.
        get_logger("main").warning("mutex_create_failed", extra={"winerror": ctypes.get_last_error()})
        return True
    if ctypes.get_last_error() == _ERROR_ALREADY_EXISTS:
        kernel32.CloseHandle.argtypes = [ctypes.c_void_p]
        kernel32.CloseHandle(handle)
        return False
    _mutex_handle = handle
    return True


def main() -> None:
    setup_logging()
    log = get_logger("main")
    if not acquire_single_instance():
        log.warning("already_running_exit")
        return
    from .tray import TrayApp

    TrayApp().run()


if __name__ == "__main__":
    main()
