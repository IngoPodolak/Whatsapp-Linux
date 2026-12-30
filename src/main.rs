//! WhatsApp-Installer für Linux (RaidPool OS).
//!
//! Command line (like the Windows Store Installer, plus Linux additions):
//!   (nothing)                 open the installer window
//!   --silent                  install without a window
//!   --silent --update         check the Store and update quietly (used by the timer)
//!   --if-due                  with --update: only if the last check is older than 6 hours
//!   --uninstall               remove WhatsApp for Linux again
//!   --check                   print installed and Store version
//!   --screenshot <file.png>   draw ~120 frames, save the window picture, exit

#![cfg_attr(windows, windows_subsystem = "windows")]

mod icon;
mod installer;
mod payload;
mod progress;
mod store;
mod ui;

use eframe::egui;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // MultiInstanceHandler.IsSilentInstall & co: switches are matched ignoring case (OrdinalIgnoreCase)
    let has = |f: &str| args.iter().any(|a| a.eq_ignore_ascii_case(f));
    let screenshot = args
        .iter()
        .position(|a| a.eq_ignore_ascii_case("--screenshot"))
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);

    // one installer per product (named mutex taken with WaitOne(0)); a second start just ends
    let _instance = if screenshot.is_none() {
        match installer::single_instance() {
            Some(lock) => Some(lock),
            None => {
                eprintln!("Der WhatsApp-Installer läuft bereits.");
                return;
            }
        }
    } else {
        None
    };

    // packaging helper: write the app icon as PNG (used when building the .deb)
    if let Some(path) = args
        .iter()
        .position(|a| a.eq_ignore_ascii_case("--write-icon"))
        .and_then(|i| args.get(i + 1))
    {
        if let Err(e) = installer::fallback_icon().save_with_format(path, image::ImageFormat::Png) {
            eprintln!("Symbol konnte nicht geschrieben werden: {e}");
            std::process::exit(1);
        }
        return;
    }

    if has("--uninstall") {
        // The Windows original exits with success here; the Linux version also removes its files.
        std::process::exit(match installer::uninstall() {
            Ok(()) => payload::EXIT_SUCCESS,
            Err(e) => {
                eprintln!("Entfernen fehlgeschlagen: {e}");
                1
            }
        });
    }
    if has("--check") {
        let inst = installer::read_inventory().map(|i| i.version).unwrap_or_else(|| "nicht installiert".into());
        match store::fetch_latest() {
            Ok(i) => println!(
                "Produkt: {} ({}, Quelle {})\nInstalliert: {inst}\nWindows-App im Store: {} ({:.1} MB)",
                payload::PRODUCT_ID,
                payload::PACKAGE_FAMILY_NAME,
                payload::INSTALLER_TYPE,
                i.version,
                i.package_size as f64 / 1_048_576.0
            ),
            Err(e) => println!("Installiert: {inst}\nStore nicht erreichbar: {e}"),
        }
        return;
    }
    if has("--silent") && screenshot.is_none() {
        let code = if has("--update") { installer::silent_update(has("--if-due")) } else { installer::silent_install() };
        std::process::exit(code);
    }

    let shot_mode = screenshot.is_some();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("WhatsApp-Installer")
        .with_app_id("whatsapp-installer")
        .with_inner_size([ui::WIDTH, ui::HEIGHT])
        .with_resizable(false)
        .with_maximize_button(false)
        .with_decorations(false)
        .with_icon(app_icon());
    if shot_mode {
        viewport = viewport.with_active(false);
        #[cfg(windows)]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let options = eframe::NativeOptions { viewport, centered: true, run_and_return: false, ..Default::default() };
    let result = eframe::run_native(
        "WhatsApp-Installer",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.options_mut(|o| o.theme_preference = egui::ThemePreference::System);
            Ok(Box::new(ui::InstallerApp::new(screenshot)))
        }),
    );
    if let Err(e) = result {
        eprintln!("Fenster konnte nicht geöffnet werden: {e}");
        std::process::exit(1);
    }
}

fn app_icon() -> egui::IconData {
    let img = installer::fallback_icon();
    let img = image::imageops::resize(&img, 64, 64, image::imageops::FilterType::Triangle);
    egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() }
}
