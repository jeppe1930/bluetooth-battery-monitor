//! Packar ikonens siffror, och lägger in ikon, versionsinfo och manifest i Windows-programmen.

use std::fs::{self, File};
use std::io::BufReader;
use std::path::Path;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=assets");
    let out = std::env::var_os("OUT_DIR").expect("sätts av cargo");
    fs::write(Path::new(&out).join("level_text.bin"), level_text()).expect("kunde inte skriva level_text.bin");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("assets/app.ico")
        .set_manifest_file("assets/app.manifest")
        .set("ProductName", "Bluetooth Battery Monitor")
        .set("FileDescription", "Bluetooth Battery Monitor")
        .set("CompanyName", "jeppe1930");
    resource
        .compile()
        .expect("kunde inte bygga Windows-resurserna (saknas mingw-w64?)");
}

/// Läser assets/level_text.png: "?" och 0–100 i rutor om 64 pixlar, 17 per rad. Ljusstyrkan är textens täckning.
/// Varje ruta blir x, y, bredd och höjd för det som inte är svart (en byte var) och sedan en byte per pixel.
fn level_text() -> Vec<u8> {
    const CELL: usize = 64;
    const COLUMNS: usize = 17;
    let file = BufReader::new(File::open("assets/level_text.png").expect("assets/level_text.png saknas"));
    let mut reader = png::Decoder::new(file).read_info().expect("ogiltig PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("för stor bild")];
    let info = reader.next_frame(&mut pixels).expect("ogiltig PNG");
    let format = (
        info.width as usize,
        info.height as usize,
        info.color_type,
        info.bit_depth,
    );
    let expected = (
        COLUMNS * CELL,
        6 * CELL,
        png::ColorType::Grayscale,
        png::BitDepth::Eight,
    );
    assert_eq!(format, expected, "level_text.png har fel format");

    let mut out = Vec::new();
    for i in 0..=101 {
        let at = |x: usize, y: usize| pixels[(i / COLUMNS * CELL + y) * info.width as usize + i % COLUMNS * CELL + x];
        let columns = || (0..CELL).filter(|&x| (0..CELL).any(|y| at(x, y) != 0));
        let rows = || (0..CELL).filter(|&y| (0..CELL).any(|x| at(x, y) != 0));
        let (Some(left), Some(right)) = (columns().min(), columns().max()) else {
            panic!("ruta {i} i level_text.png är tom");
        };
        let (Some(top), Some(bottom)) = (rows().min(), rows().max()) else {
            panic!("ruta {i} i level_text.png är tom");
        };
        out.extend([left, top, right - left + 1, bottom - top + 1].map(|n| n as u8));
        out.extend((top..=bottom).flat_map(|y| (left..=right).map(move |x| at(x, y))));
    }
    out
}
