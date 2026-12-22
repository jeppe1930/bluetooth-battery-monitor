//! En notis per enhet när den når tröskeln, och inte igen förrän den varit över den.

use std::collections::HashSet;

use super::{Device, Kind};

pub const LOW_THRESHOLD: u8 = 20;

#[derive(Default)]
pub struct LowBattery {
    notified: HashSet<String>,
}

impl LowBattery {
    /// Enheter som ska ge en notis nu. Enheter utan känd nivå påverkar inte tillståndet.
    pub fn update<'a>(&mut self, devices: &'a [Device]) -> Vec<(&'a Device, u8)> {
        let mut due = Vec::new();
        for device in devices.iter().filter(|d| d.kind != Kind::Case) {
            let Some(battery) = device.battery else { continue };
            if battery > LOW_THRESHOLD {
                self.notified.remove(&device.id);
            } else if self.notified.insert(device.id.clone()) {
                due.push((device, battery));
            }
        }
        due
    }
}
