//! Tray-ikonen: färgad rundad platta med nivån i vitt.
//!
//! Texten är ritad i förväg i assets/level_text.png (Arial Bold, 40 pixlar, 32 för "100"). build.rs packar den till
//! x, y, bredd, höjd (en byte var) och sedan en byte täckning per pixel, för "?" och 0–100 i tur och ordning.

pub const SIZE: usize = 64;
const TOP: usize = 8;
const BOTTOM: usize = 55;
/// Hur långt plattans översta rader är indragna i hörnen.
const CORNER: [usize; 7] = [7, 5, 4, 3, 2, 1, 1];
const TEXT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/level_text.bin"));

/// Kvadratisk RGBA-bild, rad för rad uppifrån.
pub struct Image {
    pub size: usize,
    pub rgba: Vec<u8>,
}

fn color(level: Option<u8>, red_limit: u8) -> [u8; 3] {
    match level {
        None => [120, 120, 120],
        Some(l) if l <= red_limit => [220, 50, 47],
        Some(l) if l <= 50 => [230, 160, 20],
        Some(_) => [40, 170, 80],
    }
}

struct Mask {
    x: usize,
    y: usize,
    width: usize,
    coverage: &'static [u8],
}

fn text_mask(level: Option<u8>) -> Mask {
    // Nivåer över 100 % är ogiltiga men får inte krascha; de visas som 100.
    let index = level.map_or(0, |l| usize::from(l.min(100)) + 1);
    let mut data = TEXT;
    for _ in 0..index {
        data = &data[4 + usize::from(data[2]) * usize::from(data[3])..];
    }
    let (width, height) = (usize::from(data[2]), usize::from(data[3]));
    Mask {
        x: data[0].into(),
        y: data[1].into(),
        width,
        coverage: &data[4..4 + width * height],
    }
}

/// a*b/255 avrundat.
fn div255(value: u32) -> u8 {
    let t = value + 128;
    (((t >> 8) + t) >> 8) as u8
}

/// Ikonen i originalstorlek, 64x64. Röd till och med `red_limit`.
pub fn draw(level: Option<u8>, red_limit: u8) -> Image {
    let mut rgba = vec![0; SIZE * SIZE * 4];
    let [r, g, b] = color(level, red_limit);
    for y in TOP..=BOTTOM {
        let inset = CORNER.get((y - TOP).min(BOTTOM - y)).copied().unwrap_or(0);
        for x in inset..SIZE - inset {
            rgba[(y * SIZE + x) * 4..][..4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    let mask = text_mask(level);
    for (i, &m) in mask.coverage.iter().enumerate() {
        let (x, y) = (mask.x + i % mask.width, mask.y + i / mask.width);
        for channel in &mut rgba[(y * SIZE + x) * 4..][..4] {
            *channel = div255(u32::from(*channel) * u32::from(255 - m) + 255 * u32::from(m));
        }
    }
    Image { size: SIZE, rgba }
}

/// Skalar ned till `size` med ett Lanczos-filter. Större än originalet ger originalet.
pub fn draw_scaled(level: Option<u8>, red_limit: u8, size: usize) -> Image {
    let source = draw(level, red_limit);
    if size == 0 || size >= SIZE {
        return source;
    }
    let mut pixels = source.rgba;
    for p in pixels.as_chunks_mut::<4>().0 {
        let a = u32::from(p[3]);
        for c in &mut p[..3] {
            *c = div255(u32::from(*c) * a);
        }
    }
    let weights = lanczos_weights(size);
    // Vågrätt och sedan lodrätt; varje pass transponerar bilden.
    let half = resample(&pixels, SIZE, SIZE, &weights);
    let mut rgba = resample(&half, SIZE, size, &weights);
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = u32::from(p[3]);
        if a != 0 && a != 255 {
            for c in &mut p[..3] {
                *c = (255 * u32::from(*c) / a).min(255) as u8;
            }
        }
    }
    Image { size, rgba }
}

const PRECISION: u32 = 22;

struct Weights {
    first: usize,
    values: Vec<i32>,
}

fn lanczos_weights(size: usize) -> Vec<Weights> {
    fn sinc(x: f64) -> f64 {
        if x == 0.0 {
            return 1.0;
        }
        let x = x * std::f64::consts::PI;
        x.sin() / x
    }
    let filter = |x: f64| {
        if (-3.0..3.0).contains(&x) {
            sinc(x) * sinc(x / 3.0)
        } else {
            0.0
        }
    };
    let scale = SIZE as f64 / size as f64;
    let support = 3.0 * scale;
    (0..size)
        .map(|i| {
            let center = (i as f64 + 0.5) * scale;
            let first = (center - support + 0.5).max(0.0) as usize;
            let end = ((center + support + 0.5) as usize).min(SIZE);
            let raw: Vec<f64> = (first..end)
                .map(|x| filter((x as f64 - center + 0.5) / scale))
                .collect();
            let sum: f64 = raw.iter().sum();
            let values = raw
                .iter()
                .map(|w| (w / sum * f64::from(1 << PRECISION)).round() as i32)
                .collect();
            Weights { first, values }
        })
        .collect()
}

/// Filtrerar varje rad och returnerar resultatet transponerat.
fn resample(src: &[u8], width: usize, height: usize, weights: &[Weights]) -> Vec<u8> {
    let mut out = vec![0; weights.len() * height * 4];
    for y in 0..height {
        for (x, w) in weights.iter().enumerate() {
            for c in 0..4 {
                let sum: i32 = w
                    .values
                    .iter()
                    .enumerate()
                    .map(|(i, k)| i32::from(src[(y * width + w.first + i) * 4 + c]) * k)
                    .sum();
                let rounded = (sum + (1 << (PRECISION - 1))) >> PRECISION;
                out[(x * height + y) * 4 + c] = rounded.clamp(0, 255) as u8;
            }
        }
    }
    out
}
