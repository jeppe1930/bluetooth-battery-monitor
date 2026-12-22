//! Appens logotyp: ett batteri med blixt, ritat med 3x3 kantutjämning i en 64x64-rymd.

use super::icon::Image;

const BODY: [u32; 3] = [0x22, 0xC5, 0x5E];
const BOLT: [(f64, f64); 7] = [
    (34.0, 19.0),
    (22.0, 35.0),
    (30.0, 35.0),
    (27.0, 47.0),
    (42.0, 29.0),
    (34.0, 29.0),
    (38.0, 19.0),
];

fn in_bolt(x: f64, y: f64) -> bool {
    let mut inside = false;
    let mut previous = BOLT[BOLT.len() - 1];
    for (xi, yi) in BOLT {
        let (xj, yj) = previous;
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        previous = (xi, yi);
    }
    inside
}

fn in_round_rect(x: f64, y: f64, [x0, y0, x1, y1]: [f64; 4], r: f64) -> bool {
    if !(x0..=x1).contains(&x) || !(y0..=y1).contains(&y) {
        return false;
    }
    let cx = x.max(x0 + r).min(x1 - r);
    let cy = y.max(y0 + r).min(y1 - r);
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

pub fn draw(size: usize) -> Image {
    const SAMPLES: usize = 3;
    let mut rgba = vec![0; size * size * 4];
    let coordinate =
        |pixel: usize, sample: usize| (pixel as f64 + (sample as f64 + 0.5) / SAMPLES as f64) * 64.0 / size as f64;
    for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let mut sum = [0u32; 3];
        let mut hits = 0;
        for sample in 0..SAMPLES * SAMPLES {
            let x = coordinate(i % size, sample % SAMPLES);
            let y = coordinate(i / size, sample / SAMPLES);
            let color = if in_bolt(x, y) {
                [255; 3]
            } else if in_round_rect(x, y, [4.0, 15.0, 55.0, 49.0], 8.0)
                || in_round_rect(x, y, [54.0, 26.0, 61.0, 38.0], 3.0)
            {
                BODY
            } else {
                continue;
            };
            hits += 1;
            for (total, c) in sum.iter_mut().zip(color) {
                *total += c;
            }
        }
        if hits > 0 {
            let [r, g, b] = sum.map(|c| (c / hits) as u8);
            *pixel = [r, g, b, (255 * hits / (SAMPLES * SAMPLES) as u32) as u8];
        }
    }
    Image { size, rgba }
}
