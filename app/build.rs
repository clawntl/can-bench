// Embeds the program icon (and version info) into can-bench.exe on Windows, so Explorer, the
// taskbar and the installer's shortcuts show it. Other systems take the icon from the .desktop
// file (Linux) or the app bundle (macOS).
fn main() {
    println!("cargo:rerun-if-changed=../packaging/windows/can-bench.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../packaging/windows/can-bench.ico");
        res.set("ProductName", "CAN Bench");
        res.set("FileDescription", "CAN Bench");
        if let Err(e) = res.compile() {
            panic!("Cannot embed the Windows icon: {e}");
        }
    }
}
