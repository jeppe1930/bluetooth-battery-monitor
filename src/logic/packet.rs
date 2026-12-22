//! Apples BLE-annonsering (Continuity "proximity pairing", typ 0x07).
//!
//! Paketet (efter företags-ID 0x004C) är 27 byte:
//!   [0]=0x07 [1]=längd [2]=prefix [3..5]=modell [5]=status (bit 0x20 = ej flippad)
//!   [6]=vänster/höger (nibbles) [7]=låg nibble: fodral, hög nibble: laddstatus
//! Laddstatus: bit 0 = örat i låg nibble, bit 1 = örat i hög nibble, bit 2 = fodralet.
//! Nibble: 0-9 => värde*10+5 %, 10 => 100 %, annars okänt.

const PACKET_LEN: usize = 27;
const MAX_MODELS: [u16; 2] = [0x0A20, 0x1F20];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PodLevels {
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case: Option<u8>,
    /// AirPods Max: en enda batterinivå (i `left`).
    pub over_ear: bool,
    pub charging: Charging,
    /// Modell-ID ur paketet.
    pub model: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Charging {
    pub left: bool,
    pub right: bool,
    pub case: bool,
}

fn nibble(value: u8) -> Option<u8> {
    match value {
        0..=9 => Some(value * 10 + 5),
        10 => Some(100),
        _ => None,
    }
}

/// Tolkar Apple-tillverkardata. None om det inte är ett AirPods-paket.
///
/// Paketet valideras strukturellt så att en ändrad layout hellre ger "okänt" än felaktiga nivåer.
pub fn parse_packet(data: &[u8]) -> Option<PodLevels> {
    if data.len() != PACKET_LEN || data[0] != 0x07 || usize::from(data[1]) != PACKET_LEN - 2 {
        return None;
    }
    let model = u16::from_be_bytes([data[3], data[4]]);
    let (high, low) = (nibble(data[6] >> 4), nibble(data[6] & 0x0F));
    let flipped = data[5] & 0x20 == 0;
    let (left, right) = if flipped { (high, low) } else { (low, high) };
    let bit = |n: u8| data[7] >> (4 + n) & 1 == 1;

    let levels = if MAX_MODELS.contains(&model) {
        PodLevels {
            left: left.max(right),
            right: None,
            case: None,
            over_ear: true,
            charging: Charging {
                left: bit(0),
                ..Charging::default()
            },
            model,
        }
    } else {
        PodLevels {
            left,
            right,
            case: nibble(data[7] & 0x0F),
            over_ear: false,
            charging: Charging {
                left: bit(flipped.into()),
                right: bit((!flipped).into()),
                case: bit(2),
            },
            model,
        }
    };
    let any_known = levels.left.or(levels.right).or(levels.case).is_some();
    any_known.then_some(levels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn charging(status: u8, flags: u8) -> [bool; 3] {
        let mut data = [0; PACKET_LEN];
        data[..8].copy_from_slice(&[7, 25, 1, 0x14, 0x20, status, 0x55, flags << 4 | 5]);
        let c = parse_packet(&data).unwrap().charging;
        [c.left, c.right, c.case]
    }

    #[test]
    fn charging_bits_follow_the_flip() {
        const NORMAL: u8 = 0x20;
        const FLIPPED: u8 = 0;
        assert_eq!(charging(NORMAL, 0b0001), [true, false, false]);
        assert_eq!(charging(NORMAL, 0b0010), [false, true, false]);
        assert_eq!(charging(FLIPPED, 0b0001), [false, true, false]);
        assert_eq!(charging(FLIPPED, 0b0010), [true, false, false]);
        assert_eq!(charging(NORMAL, 0b0100), [false, false, true]);
        assert_eq!(charging(NORMAL, 0b1000), [false, false, false]);
    }

    /// Riktiga paket från AirPods Pro, med tolkningen från projektet CAPod.
    #[test]
    fn recorded_packets() {
        let parse = |hex: &str| {
            let bytes = hex.split(' ').map(|b| u8::from_str_radix(b, 16).unwrap());
            parse_packet(&bytes.collect::<Vec<_>>()).unwrap()
        };
        let in_case = parse("07 19 01 0E 20 54 AA B5 31 00 00 E0 0C A7 8A 60 4B D3 7D F4 60 4F 2C 73 E9 A7 F4");
        assert_eq!(
            (in_case.left, in_case.right, in_case.case),
            (Some(100), Some(100), Some(55))
        );
        assert_eq!(
            in_case.charging,
            Charging {
                left: true,
                right: true,
                case: false
            }
        );
        let one_out = parse("07 19 01 0E 20 00 F3 8F 02 00 04 79 C6 3F F9 C3 15 D9 11 A1 3C B1 58 66 B9 8B 67");
        assert_eq!((one_out.left, one_out.right, one_out.case), (None, Some(35), None));
        assert_eq!(one_out.charging, Charging::default());
    }
}
