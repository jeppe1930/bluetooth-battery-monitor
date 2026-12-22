//! Byter ut parade AirPods mot en enhet per öra/fodral, med cache mellan skanningarna.

use super::lang::pick;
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
    /// `now` är väggklocka i sekunder. `scan` anropas bara när en ny skanning behövs (eller vid `force`) och får
    /// de parade modellerna.
    pub fn expand(
        &mut self,
        devices: Vec<Device>,
        force: bool,
        now: f64,
        log: &dyn Log,
        scan: impl FnOnce(&[u16]) -> Option<PodLevels>,
    ) -> Vec<Device> {
        if !devices.iter().any(is_unread_airpods) {
            return devices;
        }

        let mut levels = None;
        if force || now - self.last_scan >= SCAN_INTERVAL_SECONDS {
            self.last_scan = now; // även en misslyckad skanning räknas
            // Saknar något par känd modell godtas alla, annars skulle det paret aldrig hittas. BLE-poster har
            // aldrig någon modell och räknas inte.
            let unread = devices
                .iter()
                .filter(|d| is_unread_airpods(d) && !d.id.starts_with("BTHLE"));
            let models: Option<Vec<u16>> = unread.map(|d| d.model).collect();
            levels = scan(&models.unwrap_or_default());
            if let Some(found) = levels {
                self.last = Some((now, found));
                log.info(
                    "airpods_found",
                    &[
                        ("left", found.left.into()),
                        ("right", found.right.into()),
                        ("case", found.case.into()),
                        ("charging_left", found.charging.left.into()),
                        ("charging_right", found.charging.right.into()),
                        ("charging_case", found.charging.case.into()),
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

        // Nivåerna hör till paret med samma modell, annars till ett med okänd modell. Andra par med känd modell
        // finns kvar som okända.
        let (unread, mut result): (Vec<Device>, Vec<Device>) = devices.into_iter().partition(is_unread_airpods);
        let same_model = |d: &&Device| d.model == Some(levels.model);
        let unknown = || unread.iter().find(|d| d.model.is_none());
        let Some(base) = unread.iter().find(same_model).or_else(unknown).or(unread.first()) else {
            return result;
        };
        let others = unread.iter().filter(|d| d.id != base.id && d.model.is_some());
        result.extend(others.cloned());
        if levels.over_ear {
            result.push(Device {
                charging: levels.charging.left,
                battery: levels.left,
                ..base.clone()
            });
            return result;
        }
        for (id, name, level, kind, charging) in [
            (
                "vänster",
                pick("vänster", "left"),
                levels.left,
                Kind::Pod,
                levels.charging.left,
            ),
            (
                "höger",
                pick("höger", "right"),
                levels.right,
                Kind::Pod,
                levels.charging.right,
            ),
            (
                "fodral",
                pick("fodral", "case"),
                levels.case,
                Kind::Case,
                levels.charging.case,
            ),
        ] {
            if level.is_some() {
                result.push(Device {
                    id: format!("{}#{id}", base.id),
                    name: format!("{} ({name})", base.name),
                    battery: level,
                    kind,
                    charging,
                    model: base.model,
                });
            }
        }
        result
    }
}

fn is_unread_airpods(device: &Device) -> bool {
    device.battery.is_none() && device.name.to_lowercase().contains("airpods")
}

#[cfg(test)]
mod tests {
    use super::super::packet::Charging;
    use super::super::record::{Field, Level};
    use super::*;

    struct Quiet;
    impl Log for Quiet {
        fn log(&self, _: Level, _: &str, _: &[Field]) {}
    }

    fn paired(id: &str, model: Option<u16>) -> Device {
        Device {
            model,
            ..Device::new(id, "AirPods", None)
        }
    }

    #[test]
    fn levels_go_to_the_pair_with_the_same_model() {
        let levels = PodLevels {
            left: Some(55),
            right: None,
            case: Some(95),
            over_ear: false,
            charging: Charging {
                left: true,
                ..Charging::default()
            },
            model: 0x0E20,
        };
        let expand = |devices: &[Device], expected: &[u16]| {
            let result = AirPods::default().expand(devices.to_vec(), true, 1000.0, &Quiet, |models| {
                assert_eq!(models, expected);
                Some(levels)
            });
            let short = |d: Device| (d.id, d.battery, d.charging);
            result.into_iter().map(short).collect::<Vec<_>>()
        };
        let row = |id: &str, battery, charging| (id.to_owned(), battery, charging);
        let (a, b) = (paired("A", Some(0x1420)), paired("B", Some(0x0E20)));
        assert_eq!(
            expand(&[a.clone(), b, paired("BTHLE\\DEV_B", None)], &[0x1420, 0x0E20]),
            [
                row("A", None, false),
                row("B#vänster", Some(55), true),
                row("B#fodral", Some(95), false)
            ]
        );
        assert_eq!(
            expand(&[a, paired("C", None)], &[]),
            [
                row("A", None, false),
                row("C#vänster", Some(55), true),
                row("C#fodral", Some(95), false)
            ]
        );
    }
}
