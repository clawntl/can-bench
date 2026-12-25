#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
// protocol code: the crate in the firmware repository (Rust/), so both change together
use canable25::{boards, can, candle, dfu, dfufile, slcan, timing};
mod device;
mod fwmatch;
mod look;
mod net;
mod periodic;
mod photos;
mod profile;
mod script;
mod settings;
mod sim;

use std::time::Duration;

fn main() -> eframe::Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut shot = tidy_app::Shot::from_args(&mut args);
    if let Some(shot) = &mut shot {
        // the older flag, in milliseconds; without either, adapters and photos get a moment
        let delay = args.iter().position(|a| a == "--shot-delay").and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok());
        if shot.after.is_zero() {
            shot.after = Duration::from_millis(delay.unwrap_or(2000));
        }
    }
    if args.iter().any(|a| a == "--demo") {
        device::DEMO.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let live = shot.is_none();
    let restart = app::Restart::default();
    let left = restart.clone();
    // Not `one_window`: two adapters are used from two windows.
    let result = tidy_app::Start::new("CAN Bench", "can-bench")
        .size([1400.0, 880.0], [1100.0, 700.0])
        .icon(include_bytes!("../assets/icon-256.png"))
        .running("CanBench.Running")
        .shot(shot)
        .run(move |cc| {
            tidy_ui::theme::install(&cc.egui_ctx);
            Box::new(app::App::new(&cc.egui_ctx, args, live, left))
        });
    // Only now, with the old window and its adapter closed.
    if let Some(updates) = restart.take() {
        if let Err(e) = updates.restart() {
            eprintln!("can-bench: {e}");
        }
    }
    result
}

#[cfg(test)]
mod tests {
    /// Colours, fonts and shapes belong to tidy-ui, so that updating it restyles the app. What it
    /// does not have is in `look.rs`, drawn with its theme.
    #[test]
    fn the_look_is_left_to_the_kit() {
        let files = [
            ("app.rs", include_str!("app.rs")),
            ("app/connection.rs", include_str!("app/connection.rs")),
            ("app/traffic.rs", include_str!("app/traffic.rs")),
            ("app/dash.rs", include_str!("app/dash.rs")),
            ("app/devtab.rs", include_str!("app/devtab.rs")),
            ("app/firmware.rs", include_str!("app/firmware.rs")),
        ];
        for (file, code) in files {
            for own in ["from_rgb(", "Color32::WHITE", "FontId", "Visuals", "set_visuals", "RichText"] {
                assert!(!code.contains(own), "{file} uses {own}");
            }
        }
    }
}
