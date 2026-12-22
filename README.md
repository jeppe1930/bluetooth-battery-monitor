# Bluetooth Battery Monitor

A small Windows app that shows the battery level of your Bluetooth devices in the taskbar, including AirPods.

- The icon shows the lowest level among your devices. Hover to see them all.
- You get a notification when a device runs low.
- AirPods show left, right and case separately, and whether they are charging.

The app's interface is in Swedish.

## Install

Requires 64-bit Windows 10 or 11. No administrator rights are needed.

1. Download the zip file from the [latest release](https://github.com/jeppe1930/bluetooth-battery-monitor/releases/latest).
2. Extract it and double-click `install.bat`.

The app is not code-signed, so Windows may show a SmartScreen warning. Choose **More info** > **Run anyway** to continue.

If you don't see the icon, click the arrow (^) in the taskbar and drag it out.

## Use

Click the icon to open the menu:

| Menu item | What it does |
|---|---|
| Varna vid | Sets the level for low battery notifications (20 % by default), or turns them off |
| Sök efter uppdateringar | Turns the daily check for new versions on or off |
| Uppdatera nu | Reads all levels again |
| Avsluta | Quits the app |

## Update

The app tells you when a new version is available. Download it and run `install.bat` again. Your settings are kept.

## Uninstall

Go to Windows **Settings** > **Apps**, find Bluetooth Battery Monitor and choose **Uninstall**.

## Troubleshooting

- **A device shows "okänt" (unknown):** it does not report its battery level to Windows.
- **AirPods show "okänt":** they must be paired with the PC and either in your ears or in the open case. Then choose
  **Uppdatera nu**.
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
