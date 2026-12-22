//! Samlar BLE-annonser under en skanning och väljer AirPods-paketet med starkast signal.

use super::packet::{PodLevels, parse_packet};

pub const APPLE_ID: u16 = 0x004C;
/// Svagare signaler ignoreras, det är troligen någon annans AirPods.
const MIN_RSSI: i16 = -75;

struct Sender {
    address: u64,
    rssi: i16,
    /// Apple-data ur senaste annonsen respektive senaste scan response.
    advert: Option<Vec<u8>>,
    response: Option<Vec<u8>>,
}

/// Sändare i den ordning de först hördes (vid lika signal vinner den första).
#[derive(Default)]
pub struct Adverts(Vec<Sender>);

/// Räknarna gör det synligt om Apple ändrat formatet (många Apple-paket men inga tolkbara).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub advertisers: usize,
    pub apple_packets: usize,
    pub proximity_packets: usize,
    pub too_weak: usize,
    /// Tydliga AirPods-paket från en annan modell än de parade, alltså någon annans.
    pub other_model: usize,
    pub best: Option<PodLevels>,
}

impl Adverts {
    pub fn received(&mut self, address: u64, is_scan_response: bool, rssi: i16, apple_data: Option<Vec<u8>>) {
        let index = self.0.iter().position(|s| s.address == address).unwrap_or_else(|| {
            self.0.push(Sender {
                address,
                rssi,
                advert: None,
                response: None,
            });
            self.0.len() - 1
        });
        let sender = &mut self.0[index];
        sender.rssi = rssi;
        if is_scan_response {
            sender.response = apple_data;
        } else {
            sender.advert = apple_data;
        }
    }

    /// `models` är de parade AirPods modeller. Är den tom är modellen okänd, och då godtas alla.
    pub fn summary(&self, models: &[u16]) -> Summary {
        let mut out = Summary {
            advertisers: self.0.len(),
            ..Summary::default()
        };
        let mut best_rssi = None;
        for sender in &self.0 {
            let Some(data) = sender.response.as_ref().or(sender.advert.as_ref()) else {
                continue;
            };
            out.apple_packets += 1;
            let Some(levels) = parse_packet(data) else { continue };
            out.proximity_packets += 1;
            if sender.rssi < MIN_RSSI {
                out.too_weak += 1;
            } else if !models.is_empty() && !models.contains(&levels.model) {
                out.other_model += 1;
            } else if best_rssi.is_none_or(|best| sender.rssi > best) {
                best_rssi = Some(sender.rssi);
                out.best = Some(levels);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pods(pods: u8) -> Option<Vec<u8>> {
        let mut data = vec![0; 27];
        data[..8].copy_from_slice(&[7, 25, 1, 0x14, 0x20, 0, pods, 0x0F]);
        Some(data)
    }

    fn left(adverts: &Adverts) -> Option<u8> {
        adverts.summary(&[]).best.and_then(|l| l.left)
    }

    #[test]
    fn strongest_signal_wins_and_first_wins_ties() {
        let mut a = Adverts::default();
        a.received(1, false, -60, pods(0x1F));
        a.received(2, false, -50, pods(0x2F));
        a.received(3, false, -50, pods(0x3F));
        assert_eq!(left(&a), Some(25));
    }

    #[test]
    fn weak_and_foreign_packets_are_counted_but_not_used() {
        let mut a = Adverts::default();
        a.received(1, false, -76, pods(0x1F));
        a.received(2, false, -40, Some(vec![0x10, 0]));
        a.received(3, false, -40, None);
        let expected = Summary {
            advertisers: 3,
            apple_packets: 2,
            proximity_packets: 1,
            too_weak: 1,
            other_model: 0,
            best: None,
        };
        assert_eq!(a.summary(&[]), expected);
        a.received(1, false, -75, pods(0x1F));
        assert_eq!(left(&a), Some(15));
    }

    #[test]
    fn a_stronger_signal_from_another_model_does_not_hide_ours() {
        let mut other = pods(0x9F).unwrap();
        other[3] = 0x0E;
        let mut a = Adverts::default();
        a.received(1, false, -40, Some(other));
        a.received(2, false, -60, pods(0x2F));
        let ours = a.summary(&[0x1420]);
        assert_eq!((ours.best.and_then(|l| l.left), ours.other_model), (Some(25), 1));
        assert_eq!(a.summary(&[0x1320]).best, None);
        assert_eq!(left(&a), Some(95), "okänd modell: alla godtas");
    }

    #[test]
    fn scan_response_is_merged_and_latest_rssi_applies() {
        let mut a = Adverts::default();
        a.received(1, false, -50, pods(0x1F));
        a.received(1, true, -60, None); // tomt svar döljer inte annonsen
        assert_eq!(left(&a), Some(15));
        a.received(1, true, -60, pods(0x2F));
        a.received(1, false, -90, pods(0x3F));
        assert_eq!((left(&a), a.summary(&[]).too_weak), (None, 1));
        a.received(1, false, -60, None);
        assert_eq!(left(&a), Some(25));
    }
}
