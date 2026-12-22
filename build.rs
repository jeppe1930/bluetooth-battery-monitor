//! Ikon, versionsinfo och manifest för Windows-programmen.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=assets/app.ico");
    println!("cargo::rerun-if-changed=assets/app.manifest");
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
