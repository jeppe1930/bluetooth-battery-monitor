# Command-line installation

Run these from the extracted zip file:

    install.bat --silent
    uninstall.bat --silent

| Option for `install.bat` | Effect |
|---|---|
| `--silent` | Install without the wizard |
| `--dir <folder>` | Install in another folder. An existing installation is moved there |
| `--no-autostart` | Do not start with Windows |
| `--no-shortcuts` | Do not create a Start menu shortcut |
| `--no-start` | Do not start the app after installation |

An update without these options keeps the existing choices for autostart and shortcut.

`--dir` and the `--no-…` options only apply together with `--silent`.

`install.bat` returns before the installation is finished. In scripts that need the result, run `installer.exe` with
the same options and wait for it. Its exit code is 0 on success:

    start /wait "" installer.exe --silent
