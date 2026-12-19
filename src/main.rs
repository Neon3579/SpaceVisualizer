#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod anim;
mod app;
mod drives;
mod filter;
mod i18n;
mod model;
mod privilege;
mod scanner;
mod settings;
mod settings_ui;
mod theme;
mod treemap;

use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let priv_status = privilege::init_privileges();

    #[cfg(not(debug_assertions))]
    let (initial_path, no_relaunch): (Option<PathBuf>, bool) = {
        let mut path = None;
        let mut no_rel = false;
        for arg in std::env::args_os().skip(1) {
            if arg == "--no-relaunch" {
                no_rel = true;
            } else if path.is_none() {
                path = Some(PathBuf::from(arg));
            }
        }
        (path, no_rel)
    };

    #[cfg(debug_assertions)]
    let (
        initial_path,
        no_relaunch,
        capture_bmp,
        initial_tab,
        open_settings,
        settings_sec,
        override_lang,
        demo_multiselect,
        force_light,
    ) = {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let mut path = None;
        let mut no_rel = false;
        let mut bmp = None;
        let mut tab = None;
        let mut settings_flag = false;
        let mut sec = None;
        let mut lang = None;
        let mut demo_ms = false;
        let mut light_flag = false;
        let mut i = 0;
        while i < args.len() {
            if args[i] == "--no-relaunch" {
                no_rel = true;
                i += 1;
            } else if args[i] == "--capture-bmp" && i + 1 < args.len() {
                bmp = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            } else if args[i] == "--tab" && i + 1 < args.len() {
                tab = match args[i + 1].as_str() {
                    "categories" => Some(app::SidebarTab::Categories),
                    "top" => Some(app::SidebarTab::TopFiles),
                    _ => Some(app::SidebarTab::Folders),
                };
                i += 2;
            } else if args[i] == "--settings" {
                settings_flag = true;
                i += 1;
            } else if args[i] == "--demo-multiselect" {
                demo_ms = true;
                i += 1;
            } else if args[i] == "--light" {
                light_flag = true;
                i += 1;
            } else if args[i] == "--section" && i + 1 < args.len() {
                sec = match args[i + 1].as_str() {
                    "appearance" => Some(settings_ui::SettingsSection::Appearance),
                    "scanner" => Some(settings_ui::SettingsSection::Scanner),
                    "behavior" => Some(settings_ui::SettingsSection::Behavior),
                    "about" => Some(settings_ui::SettingsSection::About),
                    _ => Some(settings_ui::SettingsSection::General),
                };
                i += 2;
            } else if args[i] == "--lang" && i + 1 < args.len() {
                lang = match args[i + 1].as_str() {
                    "en" => Some(settings::Language::En),
                    "ja" => Some(settings::Language::Ja),
                    _ => Some(settings::Language::Ko),
                };
                i += 2;
            } else if path.is_none() {
                path = Some(PathBuf::from(&args[i]));
                i += 1;
            } else {
                i += 1;
            }
        }
        (
            path,
            no_rel,
            bmp,
            tab,
            settings_flag,
            sec,
            lang,
            demo_ms,
            light_flag,
        )
    };

    // Optional auto-elevate on launch (skipped during debug screenshot capture or when UAC already ran)
    #[cfg(debug_assertions)]
    let skip_auto_elevate = no_relaunch || capture_bmp.is_some();
    #[cfg(not(debug_assertions))]
    let skip_auto_elevate = no_relaunch;

    if !priv_status.is_admin && !skip_auto_elevate && settings::AppSettings::load().start_as_admin {
        if privilege::relaunch_as_admin(initial_path.as_deref()).is_ok() {
            return Ok(());
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("SpaceVisualizer — Disk Space Analyzer")
            .with_inner_size([1380.0, 860.0])
            .with_min_inner_size([860.0, 560.0])
            .with_icon(std::sync::Arc::new(build_app_icon())),
        ..Default::default()
    };

    eframe::run_native(
        "SpaceVisualizer",
        options,
        Box::new(move |cc| {
            #[allow(unused_mut)]
            let mut app = app::SpaceVisualizerApp::new(&cc.egui_ctx, initial_path, priv_status);
            #[cfg(debug_assertions)]
            app.set_debug_capture(
                &cc.egui_ctx,
                capture_bmp,
                initial_tab,
                open_settings,
                settings_sec,
                override_lang,
                demo_multiselect,
                force_light,
            );
            Ok(Box::new(app))
        }),
    )
}

/// Decodes the embedded 64x64 32-bit DIB entry from `assets/space_visualizer.ico`
/// so the window titlebar, taskbar, and Explorer `.exe` icons stay 100% identical.
fn build_app_icon() -> egui::IconData {
    const ICO: &[u8] = include_bytes!("../assets/space_visualizer.ico");
    if let Some(icon) = decode_ico_dib_rgba(ICO, 64) {
        return icon;
    }
    egui::IconData {
        rgba: vec![0; 4],
        width: 1,
        height: 1,
    }
}

fn decode_ico_dib_rgba(ico: &[u8], target_size: u32) -> Option<egui::IconData> {
    if ico.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    if ico.len() < 6 + count * 16 {
        return None;
    }
    for i in 0..count {
        let off = 6 + i * 16;
        let w = if ico[off] == 0 { 256u32 } else { ico[off] as u32 };
        let h = if ico[off + 1] == 0 { 256u32 } else { ico[off + 1] as u32 };
        if w != target_size || h != target_size {
            continue;
        }
        let bytes_in_res =
            u32::from_le_bytes([ico[off + 8], ico[off + 9], ico[off + 10], ico[off + 11]])
                as usize;
        let image_offset =
            u32::from_le_bytes([ico[off + 12], ico[off + 13], ico[off + 14], ico[off + 15]])
                as usize;
        let data = ico.get(image_offset..image_offset + bytes_in_res)?;
        // BITMAPINFOHEADER is 40 bytes (not PNG)
        if data.len() < 40 || u32::from_le_bytes([data[0], data[1], data[2], data[3]]) != 40 {
            continue;
        }
        let pixel_bytes = (w * h * 4) as usize;
        let pixels = data.get(40..40 + pixel_bytes)?;
        let mut rgba = vec![0u8; pixel_bytes];
        for y in 0..h {
            let src_y = h - 1 - y; // BMP DIB is bottom-up
            for x in 0..w {
                let s = ((src_y * w + x) * 4) as usize;
                let d = ((y * w + x) * 4) as usize;
                rgba[d] = pixels[s + 2];     // R
                rgba[d + 1] = pixels[s + 1]; // G
                rgba[d + 2] = pixels[s];     // B
                rgba[d + 3] = pixels[s + 3]; // A
            }
        }
        return Some(egui::IconData {
            rgba,
            width: w,
            height: h,
        });
    }
    None
}
