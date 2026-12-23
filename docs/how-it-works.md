# How it works

## Battery levels

Levels are read every 60 seconds, and immediately when Bluetooth is turned on or off.

**Most devices:** Windows stores the level in the PnP property `{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2`, for both
classic Bluetooth (HFP) and Bluetooth LE (GATT Battery Service). The app reads it through CfgMgr32 and falls back to
PowerShell if that fails.

**AirPods:** Windows does not expose their battery level, so the app listens for Apple's Bluetooth LE advertisements.

- A scan takes 4 seconds and runs at most every 150 seconds. "Refresh now" and turning Bluetooth on force a new one.
- If nothing is heard, the last known levels are shown for up to 15 minutes.
- Only advertisements from the same model as the paired AirPods, with a signal of at least -75 dBm, are used. The
  strongest one wins. Advertisement addresses are random, so two pairs of the same model cannot be told apart.
- The protocol is undocumented. Packets with an unexpected structure are ignored rather than guessed at.

## Icon and notifications

- The icon is red up to the notification level (20 % if notifications are off), yellow up to 50 % and green above that.
  It is grey when no level is known. The AirPods case is not counted.
- Each device gives one notification, and another only after it has been above the limit. Devices known to be charging
  give none.

## Showing the level on several displays

Windows only shows app icons on the main display, and Windows 11 hides new ones behind an arrow. The app therefore places
a small window of its own on the taskbar, to the left of the clock.

- It is not part of the taskbar, so it may cover app buttons if the taskbar is full.
- It is hidden when another window covers the taskbar, and follows a taskbar that hides automatically.
- The ordinary icon is always there too, since notifications need it. If it has been dragged out from behind the arrow, the
  app does not add its own on the main display. On Windows 10 this cannot be detected, so there only the ordinary icon is
  used on the main display.
- The chosen display is saved in `settings.json`. While it is disconnected, the main display is used.

## Update check

Once a day the app asks the GitHub API for the latest release. A newer version gives one notification and a menu item
that opens the download page. Nothing is downloaded or installed automatically.

## Installation

The app is installed per user. The program files, settings (`settings.json`) and logs are in one folder, by default
`%LOCALAPPDATA%\Programs\BluetoothBatteryMonitor`. Windows requires a few things to be elsewhere:

| What | Where |
|---|---|
| Autostart (optional) | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value `BluetoothBatteryMonitor` |
| Entry in Installed apps | `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\BluetoothBatteryMonitor` |
| Shortcut (optional) | `Bluetooth Battery Monitor.lnk` in the Start menu |

- Uninstalling removes all of this, and what Windows itself has stored about the icon and autostart.
- An update keeps the settings, and does not turn on autostart or add a shortcut you have opted out of.
- A failed new installation is rolled back. A failed update keeps the previous program files.
- The installer leaves nothing where it is run. If something goes wrong, its log is saved as
  `%TEMP%\BluetoothBatteryMonitor.log`.

## Logs

JSON lines in `logs\app.log` in the installation folder. Set the environment variable `BTBATTERY_LOG_LEVEL=DEBUG` for
more detail.
