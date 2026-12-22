#!/usr/bin/env bash
# Kontrollerar, bygger och paketerar Windows-programmen till dist/ och dist/*.zip.
# Kräver: sudo apt install mingw-w64 zip, och rustup target add x86_64-pc-windows-gnu
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")/.."

target=x86_64-pc-windows-gnu
name=BluetoothBatteryMonitor
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"

cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --target "$target" --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release --target "$target" --bins

# Bara våra egna filer byts ut, så att loggar i dist/ får vara kvar.
mkdir -p dist
rm -f dist/"$name"-*.zip dist/"$name"-*.zip.sha256
files=("$name.exe" installer.exe install.bat uninstall.bat)
cp "target/$target/release/$name.exe" "target/$target/release/installer.exe" dist/
for script in install.bat uninstall.bat; do
  sed 's/\r$//; s/$/\r/' "$script" > "dist/$script"
done
cd dist
zip -q "$name-$version.zip" "${files[@]}"
sha256sum "$name-$version.zip" | tee "$name-$version.zip.sha256"
