//! Jämför logiken med facit i tests/fixtures.

use std::cell::Cell;
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;

use btbattery::logic::airpods::AirPods;
use btbattery::logic::lang::{self, Lang};
use btbattery::logic::low_battery::{DEFAULT_THRESHOLD, LowBattery};
use btbattery::logic::packet::{Charging, PodLevels, parse_packet};
use btbattery::logic::record::{Field, Level, Log, Value as Field_, format_line};
use btbattery::logic::{Device, Kind, Reading, Status, icon, logo, lowest, paths, text};
use serde_json::{Value, json};

fn path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn fixture(name: &str) -> Vec<Value> {
    serde_json::from_reader(BufReader::new(File::open(path(name)).unwrap())).unwrap()
}

struct Quiet;
impl Log for Quiet {
    fn log(&self, _: Level, _: &str, _: &[Field]) {}
}

fn opt_u8(v: &Value) -> Option<u8> {
    v.as_u64().map(|n| n.try_into().unwrap())
}

fn levels_json(p: Option<PodLevels>) -> Value {
    p.map_or(Value::Null, |p| json!([p.left, p.right, p.case, p.over_ear, p.model]))
}

fn levels(v: &Value) -> Option<PodLevels> {
    v.as_array().map(|a| PodLevels {
        left: opt_u8(&a[0]),
        right: opt_u8(&a[1]),
        case: opt_u8(&a[2]),
        over_ear: a[3].as_bool().unwrap(),
        charging: Charging::default(),
        model: a[4].as_u64().unwrap() as u16,
    })
}

fn devices(v: &Value) -> Vec<Device> {
    let device = |d: &Value| Device {
        kind: match d[3].as_str().unwrap() {
            "device" => Kind::Device,
            "pod" => Kind::Pod,
            "case" => Kind::Case,
            other => panic!("okänd typ {other}"),
        },
        ..Device::new(d[0].as_str().unwrap(), d[1].as_str().unwrap(), opt_u8(&d[2]))
    };
    v.as_array().unwrap().iter().map(device).collect()
}

#[test]
fn packets() {
    let rows = fixture("packets.json");
    assert!(rows.len() > 1000);
    for row in rows {
        let hex = row[0].as_str().unwrap();
        let data: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect();
        assert_eq!(levels_json(parse_packet(&data)), row[1], "{hex}");
    }
}

#[test]
fn expand_airpods() {
    for (n, scenario) in fixture("expand_airpods.json").iter().enumerate() {
        let mut state = AirPods::default();
        for step in scenario.as_array().unwrap() {
            let scanned = Cell::new(false);
            let result = state.expand(
                devices(&step["devices"]),
                step["force"].as_bool().unwrap(),
                step["t"].as_f64().unwrap(),
                &Quiet,
                |_| {
                    scanned.set(true);
                    levels(&step["scan"])
                },
            );
            assert_eq!(result, devices(&step["result"]), "scenario {n}: {step}");
            assert_eq!(scanned.get(), step["scanned"], "scenario {n}: {step}");
        }
    }
}

#[test]
fn tray_texts_and_notifications() {
    let mut low = LowBattery::default();
    for row in fixture("tray.json") {
        let devs = devices(&row["devices"]);
        assert_eq!(json!(lowest(&devs)), row["lowest"], "{row}");
        let reading = Reading {
            status: Status::Ready,
            devices: devs.clone(),
        };
        assert_eq!(text::tooltip(&reading), row["title"].as_str().unwrap());

        let mut menu: Vec<Value> = text::menu_lines(&reading)
            .into_iter()
            .map(|l| json!([l, false]))
            .collect();
        menu.extend([
            Value::Null,
            json!([text::menu_refresh(), true]),
            json!([text::menu_quit(), true]),
        ]);
        assert_eq!(Value::from(menu), row["menu"]);

        let notes: Vec<Value> = low
            .update(&devs, DEFAULT_THRESHOLD)
            .into_iter()
            .map(|(d, b)| json!([text::low_battery(&d.name, b), text::low_battery_title()]))
            .collect();
        assert_eq!(Value::from(notes), row["notes"], "{row}");
    }
}

#[test]
fn status_and_charging_texts() {
    let device = Device {
        charging: true,
        ..Device::new("A", "Mus", Some(40))
    };
    let mut reading = Reading {
        status: Status::Ready,
        devices: vec![device],
    };
    assert_eq!(text::tooltip(&reading), "Mus: 40 % ⚡");
    assert_eq!(text::menu_lines(&reading), ["Mus: 40 %, laddar"]);
    reading.status = Status::ReadFailed;
    assert_eq!(text::tooltip(&reading), "Enheterna kunde inte läsas\nMus: 40 % ⚡");
    let off = Reading {
        status: Status::Off,
        devices: Vec::new(),
    };
    assert_eq!(text::tooltip(&off), "Bluetooth är avstängt");
    assert_eq!(text::menu_lines(&off), ["Bluetooth är avstängt"]);

    lang::set(Lang::English);
    reading.status = Status::Ready;
    reading.devices.push(Device::new("B", "Mic", None));
    assert_eq!(text::tooltip(&reading), "Mus: 40% ⚡");
    assert_eq!(text::menu_lines(&reading), ["Mus: 40%, charging", "Mic: unknown"]);
    assert_eq!(text::menu_lines(&off), ["Bluetooth is off"]);
}

#[test]
fn icon_is_red_up_to_the_limit() {
    let red = |level, limit| icon::draw(Some(level), limit).rgba == icon::draw(Some(level), 100).rgba;
    assert!(red(30, 30) && red(15, 15));
    assert!(!red(31, 30) && !red(16, 15));
}

#[test]
fn log_lines() {
    fn field(v: &Value) -> Field_ {
        match v {
            Value::Null => Field_::Null,
            Value::Bool(b) => (*b).into(),
            Value::Number(n) => n.as_i64().unwrap().into(),
            Value::String(s) => s.as_str().into(),
            Value::Array(a) => Field_::List(a.iter().map(field).collect()),
            Value::Object(_) => panic!("objekt loggas inte"),
        }
    }
    for row in fixture("log.json") {
        let level = [Level::Debug, Level::Info, Level::Warning, Level::Error]
            .into_iter()
            .find(|l| l.name() == row["level"])
            .unwrap();
        let fields: Vec<Field> = row["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| (f[0].as_str().unwrap(), field(&f[1])))
            .collect();
        let line = format_line("2025-12-22T12:00:05", level, row["msg"].as_str().unwrap(), &fields);
        assert_eq!(line, row["line"].as_str().unwrap());
    }
}

#[test]
fn install_paths() {
    let env = |name: &str| match name {
        "LOCALAPPDATA" => Some("C:\\Users\\J L\\AppData\\Local".to_owned()),
        "A_B" => Some("x".to_owned()),
        "EMPTY" => Some(String::new()),
        _ => None,
    };
    for row in fixture("paths.json") {
        let p = paths::normalize_dir(row["text"].as_str().unwrap(), env);
        let actual = json!([p.to_string(), p.drive, p.is_absolute()]);
        assert_eq!(actual, json!([row["path"], row["drive"], row["absolute"]]), "{row}");
    }
}

fn read_png(name: &str) -> (usize, Vec<u8>) {
    let file = BufReader::new(File::open(path(name)).unwrap());
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    (info.width as usize, pixels)
}

#[test]
fn logo_is_pixel_identical() {
    for size in [44, 66] {
        assert_eq!((size, logo::draw(size).rgba), read_png(&format!("logo{size}.png")));
    }
}

#[test]
fn icons_are_pixel_identical() {
    for size in [64, 32] {
        let (width, sheet) = read_png(&format!("icons{size}.png"));

        for i in 0..=101 {
            let level = (i > 0).then(|| (i - 1) as u8);
            let image = icon::draw_scaled(level, DEFAULT_THRESHOLD, size);
            for y in 0..size {
                let start = ((i / 17 * size + y) * width + i % 17 * size) * 4;
                let expected = &sheet[start..start + size * 4];
                let actual = &image.rgba[y * size * 4..][..size * 4];
                assert_eq!(actual, expected, "nivå {level:?}, storlek {size}, rad {y}");
            }
        }
    }
}

#[test]
fn icon_handles_any_level() {
    for level in 0..=u8::MAX {
        icon::draw_scaled(Some(level), DEFAULT_THRESHOLD, 16);
    }
}

#[test]
fn fixed_fields_are_truncated_and_terminated() {
    assert_eq!(text::fixed_utf16::<4>("abc"), [97, 98, 99, 0]);
    assert_eq!(text::fixed_utf16::<4>("abcdef"), [97, 98, 99, 0]);
    // Ett surrogatpar som inte får plats utelämnas helt.
    assert_eq!(text::fixed_utf16::<4>("ab😀"), [97, 98, 0, 0]);
    let tip = text::fixed_utf16::<128>(&"å".repeat(300));
    assert_eq!((tip[126], tip[127]), (u16::from(b'\xe5'), 0));
}
