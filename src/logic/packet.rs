//! Apples BLE-annonsering (Continuity "proximity pairing", typ 0x07).
//!
//! Paketet (efter företags-ID 0x004C) är 27 byte:
//!   [0]=0x07 [1]=längd [2]=prefix [3..5]=modell [5]=status (bit 0x20 = ej flippad)
//!   [6]=vänster/höger (nibbles) [7]=låg nibble: fodral, hög nibble: laddstatus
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
    /// Modell-ID ur paketet, loggas för felsökning.
    pub model: u16,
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

    let levels = if MAX_MODELS.contains(&model) {
        PodLevels {
            left: left.max(right),
            right: None,
            case: None,
            over_ear: true,
            model,
        }
    } else {
        PodLevels {
            left,
            right,
            case: nibble(data[7] & 0x0F),
            over_ear: false,
            model,
        }
    };
    let any_known = levels.left.or(levels.right).or(levels.case).is_some();
    any_known.then_some(levels)
}
