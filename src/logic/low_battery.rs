//! En notis per enhet när den når gränsen, och inte igen förrän den varit över den. Inget medan den laddar.

use std::collections::HashSet;

use super::{Device, Kind};

pub const DEFAULT_THRESHOLD: u8 = 20;
/// Valen i menyn. 0 = inga notiser.
pub const THRESHOLDS: [u8; 5] = [0, 10, 15, 20, 30];

/// Nivån då ikonen blir röd. Den följer notisgränsen, men är kvar på 20 % när notiserna är av.
pub fn red_limit(threshold: u8) -> u8 {
    if threshold == 0 { DEFAULT_THRESHOLD } else { threshold }
}

#[derive(Default)]
pub struct LowBattery {
    notified: HashSet<String>,
}

impl LowBattery {
    /// Enheter som ska ge en notis nu. Enheter utan känd nivå påverkar inte tillståndet.
    pub fn update<'a>(&mut self, devices: &'a [Device], threshold: u8) -> Vec<(&'a Device, u8)> {
        if threshold == 0 {
            self.notified.clear();
            return Vec::new();
        }
        let mut due = Vec::new();
        for device in devices.iter().filter(|d| d.kind != Kind::Case) {
            let Some(battery) = device.battery else { continue };
            if battery > threshold {
                self.notified.remove(&device.id);
            } else if !device.charging && self.notified.insert(device.id.clone()) {
                due.push((device, battery));
            }
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn due(low: &mut LowBattery, battery: u8, charging: bool, threshold: u8) -> bool {
        let device = Device {
            charging,
            ..Device::new("A", "A", Some(battery))
        };
        !low.update(&[device], threshold).is_empty()
    }

    #[test]
    fn charging_postpones_the_notification() {
        let mut low = LowBattery::default();
        assert!(!due(&mut low, 15, true, 20));
        assert!(due(&mut low, 15, false, 20), "urkopplad och fortfarande låg");
        assert!(!due(&mut low, 15, true, 20));
        assert!(!due(&mut low, 15, false, 20), "redan meddelad");
    }

    #[test]
    fn threshold_can_change_or_be_off() {
        let mut low = LowBattery::default();
        assert!(!due(&mut low, 25, false, 20));
        assert!(due(&mut low, 25, false, 30));
        assert!(!due(&mut low, 25, false, 10));
        assert!(!due(&mut low, 5, false, 0));
        assert!(due(&mut low, 5, false, 10));
        assert_eq!((red_limit(0), red_limit(30)), (20, 30));
    }
}
