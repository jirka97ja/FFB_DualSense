#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

pub mod config;
pub mod driver_installer;
pub mod engine;
pub mod game_catalog;
pub mod haptics_mixer;
pub mod hid_dualsense;
pub mod hidhide;
pub mod led_engine;
pub mod mouse_kb_output;
pub mod profile_io;
pub mod steam_scanner;
pub mod steering_sphere;
pub mod telemetry_acc;
pub mod telemetry_ams2;
pub mod telemetry_f1;
pub mod telemetry_outgauge;
pub mod trigger_safety;
pub mod ui_app;
pub mod ui_widgets;
pub mod updater;
pub mod virtual_wheel;
pub mod vjoy_ffb;

use hid_dualsense::DualSenseUsbManager;
use hidhide::HidHideGuard;
use std::sync::Arc;
use ui_app::DualSenseFfbApp;

const APP_ICON_64_RGBA: &[u8] = include_bytes!("../assets/icon_64.rgba");

fn install_safety_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic_info| {
        // Záchranná brzda při neočekávaném pádu: okamžitě uvolní triggery na 0 % a odemkne HidHide!
        let mut ds = DualSenseUsbManager::new();
        if ds.try_connect() {
            ds.send_emergency_zero();
        }
        let mut hh = HidHideGuard::new();
        hh.disable_cloak();
        default_hook(panic_info);
    }));
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if let Some(exit_code) = driver_installer::try_handle_elevated_cli_args(&args) {
        std::process::exit(exit_code);
    }

    install_safety_panic_hook();

    let icon = egui::IconData {
        rgba: APP_ICON_64_RGBA.to_vec(),
        width: 64,
        height: 64,
    };

    let viewport = egui::ViewportBuilder::default()
        .with_title("DualSense FFB")
        .with_inner_size([1060.0, 670.0])
        .with_min_inner_size([760.0, 520.0])
        .with_icon(Arc::new(icon))
        .with_decorations(false);

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "DualSense FFB Studio v2",
        native_options,
        Box::new(|cc| Ok(Box::new(DualSenseFfbApp::new(cc)))),
    )
}
