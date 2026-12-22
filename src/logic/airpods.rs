//! Byter ut parade AirPods mot en enhet per öra/fodral, med cache mellan skanningarna.

use super::packet::PodLevels;
use super::record::Log;
use super::{Device, Kind};

const STALE_AFTER_SECONDS: f64 = 15.0 * 60.0;
/// Radion skannar högst så ofta.
const SCAN_INTERVAL_SECONDS: f64 = 150.0;

/// Senaste skanningstid och senast kända nivåer.
#[derive(Default)]
pub struct AirPods {
    last_scan: f64,
    last: Option<(f64, PodLevels)>,
}

impl AirPods {
    /// `now` är väggklocka i sekunder. `scan` anropas bara när en ny skanning behövs (eller vid `force`).
    pub fn expand(
        &mut self,
        devices: Vec<Device>,
        force: bool,
        now: f64,
        log: &dyn Log,
        scan: impl FnOnce() -> Option<PodLevels>,
    ) -> Vec<Device> {
        let Some(base) = devices.iter().find(|d| is_unread_airpods(d)).cloned() else {
            return devices;
        };

        let mut levels = None;
        if force || now - self.last_scan >= SCAN_INTERVAL_SECONDS {
            self.last_scan = now; // även en misslyckad skanning räknas
            levels = scan();
            if let Some(found) = levels {
                self.last = Some((now, found));
                log.info(
                    "airpods_found",
                    &[
                        ("left", found.left.into()),
                        ("right", found.right.into()),
                        ("case", found.case.into()),
                        ("model", format!("0x{:04X}", found.model).into()),
                    ],
                );
            }
        }
        if levels.is_none()
            && let Some((at, cached)) = self.last
            && now - at < STALE_AFTER_SECONDS
        {
            levels = Some(cached);
            log.debug("airpods_using_cached", &[("age_s", ((now - at) as i64).into())]);
        }
        let Some(levels) = levels else {
            log.warning(
                "airpods_not_found",
                &[("hint", "öppna fodralet eller ha dem i öronen".into())],
            );
            return devices;
        };

        let mut result: Vec<Device> = devices.into_iter().filter(|d| !is_unread_airpods(d)).collect();
        if levels.over_ear {
            result.push(Device::new(base.id, base.name, levels.left));
            return result;
        }
        for (suffix, level, kind) in [
            ("vänster", levels.left, Kind::Pod),
            ("höger", levels.right, Kind::Pod),
            ("fodral", levels.case, Kind::Case),
        ] {
            if level.is_some() {
                result.push(Device {
                    id: format!("{}#{suffix}", base.id),
                    name: format!("{} ({suffix})", base.name),
                    battery: level,
                    kind,
                });
            }
        }
        result
    }
}

fn is_unread_airpods(device: &Device) -> bool {
    device.battery.is_none() && device.name.to_lowercase().contains("airpods")
}
