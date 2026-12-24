#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(float_literal_f32_fallback)]
#![allow(clippy::too_many_arguments)]

mod app;
mod audio;
mod crop;
mod export;
mod interfaces;
mod media;
mod model;
mod preview;
mod srt;
mod tts;
mod util;

use eframe::egui;
use std::path::PathBuf;
use std::sync::Arc;

fn make_icon() -> egui::IconData {
    if let Ok(img) = image::load_from_memory(include_bytes!("../assets/icon_1024.png")) {
        let rgba = image::imageops::resize(&img.to_rgba8(), 64, 64, image::imageops::FilterType::Lanczos3);
        return egui::IconData { rgba: rgba.into_raw(), width: 64, height: 64 };
    }
    egui::IconData { rgba: vec![40, 120, 200, 255].repeat(64 * 64), width: 64, height: 64 }
}

fn main() -> eframe::Result<()> {
    let initial: Option<PathBuf> = std::env::args().nth(1).map(PathBuf::from).filter(|p| p.is_file());
    // Present without waiting for vsync: painting must never block the UI thread, otherwise
    // window moving and other input lag while frames are being presented.
    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    wgpu_options.present_mode = eframe::wgpu::PresentMode::AutoNoVsync;
    let options = eframe::NativeOptions {
        wgpu_options,
        viewport: egui::ViewportBuilder::default()
            .with_title("Feeling Cut")
            .with_inner_size([1440.0, 880.0])
            .with_min_inner_size([1160.0, 700.0])
            .with_icon(Arc::new(make_icon())),
        renderer: eframe::Renderer::Wgpu,
        vsync: true,
        ..Default::default()
    };
    eframe::run_native(
        "Feeling Cut",
        options,
        Box::new(move |cc| {
            interfaces::theme::setup(&cc.egui_ctx);
            Ok(Box::new(app::App::new(cc, initial)))
        }),
    )
}