//! Frågar GitHub efter den senaste versionen. Ingenting hämtas eller installeras.

use std::time::{SystemTime, UNIX_EPOCH};

use windows::Foundation::Uri;
use windows::Web::Http::HttpClient;
use windows::core::{HRESULT, HSTRING, h};

use super::settings::Settings;
use super::{Result, logger};
use crate::installer::APP_VERSION;
use crate::logic::record::Log;
use crate::logic::update;

pub const REPOSITORY: &str = "jeppe1930/bluetooth-battery-monitor";
/// Så rapporterar Windows HTTP-svaret 404.
const NOT_FOUND: HRESULT = HRESULT(0x8019_0194_u32 as i32);

/// Taggen för senaste versionen, eller None om ingen är publicerad. Tråden ska vara initierad för WinRT.
pub fn latest_tag(repository: &str) -> Result<Option<String>> {
    let client = HttpClient::new()?;
    // GitHub kräver ett namn på klienten.
    client
        .DefaultRequestHeaders()?
        .UserAgent()?
        .TryParseAdd(h!("BluetoothBatteryMonitor"))?;
    let address = format!("https://api.github.com/repos/{repository}/releases/latest");
    match client.GetStringAsync(&Uri::CreateUri(&HSTRING::from(address))?)?.join() {
        Ok(response) => {
            let tag = update::tag(&response.to_string_lossy()).ok_or("oväntat svar från GitHub")?;
            Ok(Some(tag))
        }
        Err(error) if error.code() == NOT_FOUND => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// En nyare version som redan är känd sedan en tidigare kontroll.
pub fn known(settings: &Settings) -> Option<String> {
    update::newer(&settings.latest_version()?, APP_VERSION)
}

/// Kontrollerar om det är påslaget och ett dygn har gått. Returnerar en nyare version om det finns en.
/// Ett misslyckat försök räknas inte, så då görs ett nytt nästa gång.
pub fn check(settings: &Settings, fetch: &mut dyn FnMut() -> Result<Option<String>>) -> Option<String> {
    let log = logger::get();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if !settings.update_check() || !update::is_due(settings.last_update_check(), now) {
        return None;
    }
    let saved = fetch().and_then(|tag| {
        log.info("update_check_done", &[("latest", tag.clone().into())]);
        settings.set_update_checked(now, tag.as_deref())
    });
    if let Err(error) = saved {
        log.warning("update_check_failed", &[("error", error.to_string().into())]);
        return None;
    }
    known(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_once_and_retries_after_errors() {
        let key = format!("Software\\BluetoothBatteryMonitor-test-update-{}", std::process::id());
        let settings = Settings::at(key);
        let mut calls = 0;
        assert_eq!(check(&settings, &mut || Err("inget nät".into())), None);
        let mut fetch = || {
            calls += 1;
            Ok(Some("v99.0.0".to_owned()))
        };
        assert_eq!(check(&settings, &mut fetch).as_deref(), Some("99.0.0"));
        assert_eq!(check(&settings, &mut fetch), None, "redan gjort idag");
        assert_eq!(known(&settings).as_deref(), Some("99.0.0"));

        settings
            .set_update_checked(0, Some(&format!("v{APP_VERSION}")))
            .unwrap();
        assert_eq!(known(&settings), None, "appen är uppdaterad");
        settings.set_update_check(false).unwrap();
        assert_eq!(check(&settings, &mut fetch), None);
        assert_eq!(calls, 1);
        settings.remove().unwrap();
    }

    /// Kräver internet: cargo test -- --ignored
    #[test]
    #[ignore = "kräver internet"]
    fn asks_github() {
        crate::win::ble::init_thread();
        let tag = latest_tag("cli/cli").unwrap().unwrap();
        println!("{tag}");
        assert!(update::newer(&tag, "0.0.1").is_some());
        assert_eq!(latest_tag("jeppe1930/finns-inte").unwrap(), None);
    }
}
