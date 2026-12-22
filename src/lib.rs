//! Bluetooth Battery Monitor. `logic` är plattformsoberoende och testas mot facit i tests/fixtures.
//! `win` är Windows-lagret, `installer` och `wizard` är installationsprogrammet.

#[cfg(windows)]
pub mod installer;
pub mod logic;
#[cfg(windows)]
pub mod win;
#[cfg(windows)]
pub mod wizard;
