//! Windows-lagret. All `unsafe` för tray-appen finns här.

pub mod ble;
pub mod devices;
pub mod instance;
pub mod logger;
pub mod process;
pub mod tray;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;
