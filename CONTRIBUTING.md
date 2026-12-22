# Building and contributing

The app is written in Rust and cross-compiled for Windows from WSL or Linux. Code comments and commit messages are in
Swedish.

## Build

Install [rustup](https://rustup.rs) and the packages below. The Rust version is pinned in `rust-toolchain.toml`.

    sudo apt install mingw-w64 zip
    scripts/build.sh      # checks, tests, release build and zip file in dist/
    ./install.sh          # installs dist/ on Windows, from WSL

## Test

`scripts/build.sh` runs the platform-independent tests. Run the rest on Windows, directly from WSL:

    cargo test --target x86_64-pc-windows-gnu

These briefly open the wizard and a taskbar icon, but install nothing. GitHub Actions runs all tests on pushes to
`main`, on version tags and on pull requests.

To try the interface with made-up data, run the examples `tray_demo` and `wizard_demo`.

## Layout

| Path | Contents |
|---|---|
| `src/logic` | Platform-independent logic, tested against `tests/fixtures` |
| `src/logic/lang.rs` | Swedish and English. Each text is written in both languages where it is used, with `pick` or `tr!` |
| `src/win` | Devices, Bluetooth LE, taskbar icon, settings and logging |
| `src/installer`, `src/wizard` | The installer and its window |
| `assets/level_text.png` | The digits in the icon, packed by `build.rs` |

See also [how it works](docs/how-it-works.md).

## Release

1. Raise `version` in `Cargo.toml`, run `scripts/build.sh` and commit, including `Cargo.lock`.
2. Push the commit, then push a tag with the same number, such as `v1.0.1`.

GitHub Actions tests, builds and publishes the release. Installed apps announce it within about a day.
