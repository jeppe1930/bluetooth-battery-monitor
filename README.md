# Bluetooth Battery Monitor

A small Windows app that shows the battery level of your Bluetooth devices in the taskbar, including AirPods.

- The icon beside the clock shows the lowest level among your devices. Hover to see them all.
- With several displays, you choose which taskbar to show it on, or all of them.
- You get a notification when a device runs low.
- AirPods show left, right and case separately, and whether they are charging.

The interface is in Swedish or English.

## Install

The installer starts in Swedish. Click **Eng / Sv** in the lower left corner to switch.

Requires 64-bit Windows 10 or 11. No administrator rights are needed.

1. Download the zip file from the [latest release](https://github.com/jeppe1930/bluetooth-battery-monitor/releases/latest).
2. Extract it and double-click `install.bat`.
3. Choose the folder, and whether you want automatic start and a Start menu shortcut.

The app is not code-signed, so Windows may show a SmartScreen warning. Choose **More info** > **Run anyway** to continue.

Windows may also put an icon behind the arrow (^) in the taskbar. If you drag that one out, it replaces the app's own on
the main display.

## Use

Click the icon to open the menu:

| Menu item | What it does |
|---|---|
| Notify at (*Varna vid*) | Sets the level for low battery notifications (20% by default), or turns them off |
| Show on (*Visa på*) | Chooses the display, or all displays. Shown when more than one taskbar is found |
| Start with Windows (*Starta med Windows*) | Turns automatic start on or off |
| Check for updates (*Sök efter uppdateringar*) | Turns the daily check for new versions on or off |
| English / Svenska | Switches language. The choice is remembered |
| Refresh now (*Uppdatera nu*) | Reads all levels again |
| Quit (*Avsluta*) | Quits the app |

## Update

The app tells you when a new version is available. Download it and run `install.bat` again. Your settings and choices are kept.

## Uninstall

Go to Windows **Settings** > **Apps**, find Bluetooth Battery Monitor and choose **Uninstall**. This removes the app
folder with its settings and logs, the automatic start and the shortcut.

## Troubleshooting

- **The level is missing on a display:** it needs a taskbar. Check Windows **Settings** > **Personalization** >
  **Taskbar** > **Taskbar behaviors**. It is hidden while a full-screen window covers the taskbar.
- **A device shows "unknown" (*okänt*):** it does not report its battery level to Windows.
- **AirPods show "unknown" (*okänt*):** they must be paired with the PC and either in your ears or in the open
  case. Then choose **Refresh now** (*Uppdatera nu*).
- **AirPods show the wrong level:** someone else's AirPods of the same model may be closer to the PC than yours.
- **Something else:** [open an issue](https://github.com/jeppe1930/bluetooth-battery-monitor/issues) and describe what
  happened. The log is in `logs\app.log` in the installation folder. It contains device names, so check it before
  sharing.

## Privacy

The app reads battery levels locally. Its only network request is the daily check for new versions on GitHub, which
sends no information about you or your devices.

## More documentation

- [How it works](docs/how-it-works.md)
- [Command-line installation](docs/command-line.md)
- [Building and contributing](CONTRIBUTING.md)
