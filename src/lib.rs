//! Bluetooth Battery Monitor. `logic` är plattformsoberoende och testas mot facit i tests/fixtures.
//! `win` är allt som rör Windows.

pub mod logic;
#[cfg(windows)]
pub mod win;
