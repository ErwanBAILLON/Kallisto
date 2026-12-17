// Hide the console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::{Manager, PhysicalPosition};

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            // Sit in the bottom-right corner of the primary monitor.
            if let Some(window) = app.get_webview_window("body") {
                if let (Ok(Some(monitor)), Ok(size)) = (window.primary_monitor(), window.outer_size()) {
                    let screen = monitor.size();
                    let x = screen.width as i32 - size.width as i32 - 24;
                    let y = screen.height as i32 - size.height as i32 - 64;
                    window.set_position(PhysicalPosition::new(x.max(0), y.max(0)))?;
                }
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running the Kallisto body");
}
