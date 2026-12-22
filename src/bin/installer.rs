//! Installations- och avinstallationsprogrammet.
#![windows_subsystem = "windows"]

#[cfg(windows)]
fn main() {
    std::process::exit(btbattery::installer::main());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Installern körs bara på Windows. Bygg med scripts/build.sh.");
    std::process::exit(1);
}
