#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
// protocol code: the crate in the firmware repository (Rust/), so both change together
use canable25::{boards, can, candle, dfu, dfufile, slcan, timing};
mod device;
mod fwmatch;
mod periodic;
mod photos;
mod profile;
mod script;
mod sim;
mod update;

use eframe::egui;
use std::path::PathBuf;

/// Held while CAN Bench runs, so the Windows installer can wait for it to quit before replacing it.
#[cfg(windows)]
fn hold_running_mutex() {
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name: Vec<u16> = "CanBench.Running".encode_utf16().chain(std::iter::once(0)).collect();
    // never closed: Windows releases it when the process ends
    let _ = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
}

/// The icon in the title bar and taskbar (the .exe / .desktop / .app carry their own copy).
fn window_icon() -> egui::IconData {
    let img = image::load_from_memory(include_bytes!("../assets/icon-256.png")).map(|i| i.into_rgba8());
    match img {
        Ok(img) => egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() },
        Err(_) => egui::IconData::default(),
    }
}

fn main() -> eframe::Result<()> {
    #[cfg(windows)]
    hold_running_mutex();
    update::init();
    let args: Vec<String> = std::env::args().collect();
    let shot = args.iter().position(|a| a == "--screenshot").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    if args.iter().any(|a| a == "--demo") {
        device::DEMO.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("CAN Bench – CANable terminal & firmware updater")
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([900.0, 560.0])
        .with_app_id("can-bench") // Wayland: matches can-bench.desktop
        .with_icon(window_icon());
    if shot.is_some() {
        viewport = viewport.with_active(false);
        #[cfg(windows)]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    #[cfg(target_os = "macos")]
    if shot.is_some() {
        use winit::platform::macos::EventLoopBuilderExtMacOS;
        options.event_loop_builder = Some(Box::new(|b| {
            b.with_activate_ignoring_other_apps(false);
        }));
    }
    eframe::run_native("CAN Bench", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, shot)))))
}
