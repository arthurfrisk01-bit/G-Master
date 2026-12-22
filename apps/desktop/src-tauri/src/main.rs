//! G-Master desktop shell.
//!
//! A Tauri window around the same engine the CLI uses. The frontend is static
//! HTML/TypeScript compiled by Vite; the Rust side owns the host state and
//! exposes a small command surface (see `commands`).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod commands;
mod community;
mod state;

use tauri::Manager;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|arg| arg == "--selftest") {
        if let Err(error) = selftest() {
            eprintln!("selftest failed: {error}");
            std::process::exit(1);
        }
        return;
    }
    let silent = args.iter().any(|arg| arg == "--silent");
    // Review/screenshot helper: open a specific page without clicking.
    let page = args
        .iter()
        .position(|arg| arg == "--page")
        .and_then(|index| args.get(index + 1))
        .filter(|page| {
            matches!(
                page.as_str(),
                "overview" | "scenes" | "devices" | "community" | "settings"
            )
        })
        .cloned();

    tauri::Builder::default()
        // A second launch should focus the existing window instead of creating
        // a second runtime child that fights for the same device.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .setup(move |app| {
            let shared = state::shared();
            state::supervise(&shared)?;
            app.manage(shared);
            if silent {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.hide();
                }
            }
            if let Some(page) = page.clone() {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    if let Some(window) = handle.get_webview_window("main") {
                        let _ = window.eval(format!(
                            "document.querySelector('.nav-item[data-page=\"{page}\"]')?.click();"
                        ));
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::refresh_devices,
            commands::preview,
            commands::metrics,
            commands::save_settings,
            commands::runtime_start,
            commands::runtime_stop,
            commands::runtime_status,
            commands::runtime_logs,
            commands::set_autostart,
            commands::open_path,
            commands::community_list,
            commands::community_detail,
            commands::community_preview,
            commands::community_download,
            commands::community_job,
            commands::community_install,
            commands::community_installed,
            commands::quit,
            commands::host_info,
            commands::win_minimize,
            commands::win_toggle_maximize,
            commands::win_close,
            commands::win_start_drag,
            commands::win_resize,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build G-Master desktop")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                if let Some(shared) = app.try_state::<state::Shared>() {
                    state::lock(&shared).runtime.stop();
                }
            }
        });
}

/// Headless self-check used by packaging/CI: exercises the same backend calls
/// the window uses (host discovery, metrics, scene rendering) and starts the
/// runtime child for a couple of seconds. Prints machine-readable lines and
/// exits non-zero when rendering breaks.
fn selftest() -> Result<(), String> {
    use std::time::{Duration, Instant};

    let state = state::shared();
    let guard = state::lock(&state);
    println!("version={}", env!("CARGO_PKG_VERSION"));
    println!("scenes={:?}", guard.catalog.scene_names());
    println!("themes={:?}", guard.catalog.theme_names());
    let sample = guard.sample();
    println!(
        "sample cpu={:.1} mem={:.1}/{:.1} net=down {:.1} up {:.1}",
        sample.cpu_percent, sample.mem_used_gib, sample.mem_total_gib, sample.net_down_mbps, sample.net_up_mbps
    );

    let theme = gm_render::Theme::dark();
    for scene in guard.catalog.scene_names() {
        let started = Instant::now();
        let canvas = guard
            .catalog
            .render(scene, gm_render::Size::new(320, 320), &sample, &theme)
            .ok_or_else(|| format!("scene `{scene}` did not render"))?;
        let png = canvas.encode_png().map_err(|error| error.to_string())?;
        println!(
            "preview scene={scene} bytes={} ms={:.1}",
            png.len(),
            started.elapsed().as_secs_f64() * 1000.0
        );
    }

    let config_path = guard.config_path.clone();
    let mut runtime = state::Runtime::new();
    match runtime.start("dashboard", 10, 82, config_path.as_ref(), None) {
        Ok(()) => {
            std::thread::sleep(Duration::from_millis(2500));
            let started = guard.started;
            let status = runtime.status(started);
            println!(
                "runtime running={} frames={} fps={:.1} error={:?}",
                status.running, status.frames, status.fps, status.last_error
            );
            for line in runtime.lines().iter().rev().take(5).rev() {
                println!("log {line}");
            }
            runtime.stop();
        }
        Err(error) => println!("runtime start failed: {error}"),
    }
    Ok(())
}
