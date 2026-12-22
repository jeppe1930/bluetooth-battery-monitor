//! Windows-lagret.

pub mod ble;
pub mod devices;
pub mod files;
pub mod instance;
pub mod logger;
pub mod process;
pub mod tray;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;
