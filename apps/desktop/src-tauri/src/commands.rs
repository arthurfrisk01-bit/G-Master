//! Tauri commands. Thin wrappers: parse, delegate, serialise.
//!
//! Every command that touches the host (USB enumeration, rendering, process
//! spawn) is `async` and runs its body on Tauri's blocking pool. Tauri executes
//! synchronous commands on the main thread, and the preview render alone can
//! take tens of milliseconds — enough to make the whole window feel stuck while
//! the UI polls every second.

use std::path::PathBuf;

use base64::Engine as _;
use gm_render::{Size, Theme};
use tauri::{State, Window};

use crate::community::{
    self, DownloadJob, InstallResult, InstalledResource, ResourceItem, ResourceKind, ResourcePage,
};
use crate::state::{lock, AppState, Bootstrap, Device, Metrics, Preview, RuntimeStatus, Settings, Shared};

/// Run blocking work on the async runtime's blocking pool.
async fn blocking<T, F>(task: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    match tauri::async_runtime::spawn_blocking(task).await {
        Ok(result) => result,
        Err(error) => Err(format!("后台任务失败: {error}")),
    }
}

pub(crate) fn host_snapshot() -> (Vec<Device>, Vec<String>) {
    let host = gm_host::Host::load_lenient(gm_host::HostOptions::default());
    let registry = host.driver_registry(true, false);
    let drivers = registry
        .names()
        .into_iter()
        .map(|name| name.to_string())
        .collect();
    let mut devices = Vec::new();
    if let Ok(candidates) = gm_host::Host::usb_candidates() {
        for candidate in candidates {
            let descriptor = &candidate.descriptor;
            let claim = registry
                .matches(descriptor)
                .into_iter()
                .max_by_key(|m| m.confidence);
            use sha2::{Digest, Sha256};
            let target = candidate.device_path();
            let identity = match candidate.device.serial.as_deref().filter(|s| !s.is_empty()) {
                Some(serial) => format!("{:04x}:{:04x}:serial:{serial}", descriptor.usb.vid, descriptor.usb.pid),
                None => format!("port:{target}"),
            };
            let key = hex::encode(Sha256::digest(identity));
            devices.push(Device {
                key,
                target,
                settings: None,
                name: descriptor.model.clone(),
                vid: format!("0x{:04x}", descriptor.usb.vid),
                pid: format!("0x{:04x}", descriptor.usb.pid),
                manufacturer: candidate.device.manufacturer.clone(),
                product: candidate.device.product.clone(),
                serial: candidate.device.serial.clone(),
                bus: candidate.device.bus.clone(),
                ports: candidate.device.ports.clone(),
                speed: candidate.device.speed.to_string(),
                driver: claim.as_ref().map(|m| m.driver.clone()),
                confidence: claim.as_ref().map(|m| format!("{:?}", m.confidence)),
                reason: claim.as_ref().map(|m| m.reason.clone()),
            });
        }
    }
    // A few USB devices report the same placeholder serial for every unit.
    let mut counts = std::collections::HashMap::new();
    for device in &devices {
        *counts.entry(device.key.clone()).or_insert(0usize) += 1;
    }
    for device in &mut devices {
        if counts[&device.key] > 1 {
            use sha2::{Digest, Sha256};
            device.key = hex::encode(Sha256::digest(format!("port:{}", device.target)));
        }
        device.settings = crate::state::profile_path(&device.key).ok()
            .and_then(|path| gm_config::load_with(&path, &host.catalog).ok())
            .filter(|loaded| !loaded.missing)
            .map(|loaded| Settings::from(&loaded.config));
    }
    (devices, drivers)
}

/// Directory community packages are installed into: the first (user) plugin
/// root. The bundled directory is read-only from the app's point of view.
fn user_plugin_root(guard: &AppState) -> Result<PathBuf, String> {
    gm_plugin::default_dir()
        .or_else(|| guard.plugin_dirs.first().cloned())
        .ok_or_else(|| "无法确定用户插件目录".to_string())
}

#[tauri::command]
pub async fn bootstrap(state: State<'_, Shared>) -> Result<Bootstrap, String> {
    let shared = state.inner().clone();
    blocking(move || {
        let mut guard = lock(&shared);
        let (devices, drivers) = host_snapshot();
        let settings = Settings::from(&guard.config);
        let started = guard.started;
        let runtime = guard.runtime.status(started);
        Ok(Bootstrap {
            version: env!("CARGO_PKG_VERSION").to_string(),
            config_path: guard.config_path.as_ref().map(|p| p.display().to_string()),
            plugin_dirs: guard
                .plugin_dirs
                .iter()
                .map(|p| p.display().to_string())
                .collect(),
            market_url: guard.market_url.clone(),
            market_platform: guard.market_platform.clone(),
            scenes: guard
                .catalog
                .scene_names()
                .iter()
                .map(|s| s.to_string())
                .collect(),
            themes: guard
                .catalog
                .theme_names()
                .iter()
                .map(|s| s.to_string())
                .collect(),
            settings,
            devices,
            drivers,
            plugin_errors: guard.plugin_errors.clone(),
            demo_metrics: guard.demo,
            autostart: guard.autostart,
            runtime,
            logs: guard.runtime.lines(),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
        })
    })
    .await
}

#[tauri::command]
pub async fn community_list(
    state: State<'_, Shared>,
    kind: Option<String>,
    query: Option<String>,
    cursor: Option<String>,
) -> Result<ResourcePage, String> {
    let shared = state.inner().clone();
    blocking(move || {
        let (platform, configured) = {
            let guard = lock(&shared);
            (guard.market_platform.clone(), guard.market_url.clone())
        };
        if configured.is_none() {
            return Err("未配置社区源：请设置 GMASTER_MARKET_URL".to_string());
        }
        let base = community::market_base()?;
        let kind = match kind.as_deref().filter(|value| !value.is_empty()) {
            Some(value) => Some(
                ResourceKind::parse(value)
                    .ok_or_else(|| format!("未知资源类型：{value}"))?,
            ),
            None => None,
        };
        community::list(&base, kind, query.as_deref(), cursor.as_deref(), platform.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn community_detail(
    state: State<'_, Shared>,
    kind: String,
    id: String,
    version: String,
) -> Result<ResourceItem, String> {
    let shared = state.inner().clone();
    blocking(move || {
        let (platform, configured) = {
            let guard = lock(&shared);
            (guard.market_platform.clone(), guard.market_url.clone())
        };
        if configured.is_none() {
            return Err("未配置社区源：请设置 GMASTER_MARKET_URL".to_string());
        }
        let kind = ResourceKind::parse(&kind).ok_or_else(|| format!("未知资源类型：{kind}"))?;
        let base = community::market_base()?;
        community::detail(&base, kind, &id, &version, platform.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn community_preview(key: String) -> Result<String, String> {
    blocking(move || {
        let base = community::market_base()?;
        community::preview(&base, &key)
    })
    .await
}

#[tauri::command]
pub async fn community_download(
    state: State<'_, Shared>,
    kind: String,
    id: String,
    version: String,
) -> Result<DownloadJob, String> {
    let shared = state.inner().clone();
    blocking(move || {
        let kind = ResourceKind::parse(&kind).ok_or_else(|| format!("未知资源类型：{kind}"))?;
        let (platform, community_handle, root) = {
            let guard = lock(&shared);
            if guard.market_url.is_none() {
                return Err("未配置社区源：请设置 GMASTER_MARKET_URL".to_string());
            }
            (
                guard.market_platform.clone(),
                guard.community.clone(),
                user_plugin_root(&guard)?,
            )
        };
        let base = community::market_base()?;
        let item = community::detail(&base, kind, &id, &version, platform.as_deref())?;
        community_handle.start_download(&base, &item, &root)
    })
    .await
}

#[tauri::command]
pub async fn community_job(
    state: State<'_, Shared>,
    job_id: String,
) -> Result<DownloadJob, String> {
    let shared = state.inner().clone();
    blocking(move || {
        let guard = lock(&shared);
        guard.community.job(&job_id)
    })
    .await
}

#[tauri::command]
pub async fn community_install(
    state: State<'_, Shared>,
    job_id: String,
    confirmed: bool,
) -> Result<InstallResult, String> {
    let shared = state.inner().clone();
    blocking(move || {
        let (community_handle, root) = {
            let guard = lock(&shared);
            (guard.community.clone(), user_plugin_root(&guard)?)
        };
        community_handle.install(&job_id, &root, confirmed, |kind, staged, id| {
            // Verification and extraction finish before this short critical
            // section. The supervisor cannot reopen the old driver mid-swap.
            let mut guard = lock(&shared);
            if kind == ResourceKind::Driver && (guard.runtime.desired || guard.runtime.running()) {
                guard.runtime.pause_for_install();
            }
            community::install_staged(staged, &root, id)?;
            guard.reload_host();
            Ok(())
        })
    })
    .await
}

#[tauri::command]
pub async fn community_installed(
    state: State<'_, Shared>,
) -> Result<Vec<InstalledResource>, String> {
    let shared = state.inner().clone();
    blocking(move || {
        let guard = lock(&shared);
        let root = user_plugin_root(&guard)?;
        Ok(community::installed(&root))
    })
    .await
}

#[tauri::command]
pub async fn refresh_devices() -> Result<Vec<Device>, String> {
    blocking(|| Ok(host_snapshot().0)).await
}

#[tauri::command]
pub async fn preview(
    state: State<'_, Shared>,
    scene: String,
    theme: String,
    width: u32,
    height: u32,
    quality: u8,
) -> Result<Preview, String> {
    let shared = state.inner().clone();
    blocking(move || {
        let width = width.clamp(64, 4096);
        let height = height.clamp(64, 4096);
        let started = std::time::Instant::now();
        let guard = lock(&shared);
        let palette = guard
            .catalog
            .theme(&theme)
            .unwrap_or_else(Theme::dark);
        let sample = guard.sample();
        let canvas = guard
            .catalog
            .render(&scene, Size::new(width, height), &sample, &palette)
            .ok_or_else(|| format!("未知场景: {scene}"))?;
        drop(guard);
        let jpeg = canvas.encode_jpeg(quality.clamp(10, 100)).map_err(|e| e.to_string())?;
        let data = base64::engine::general_purpose::STANDARD.encode(jpeg);
        Ok(Preview {
            data_url: format!("data:image/jpeg;base64,{data}"),
            width,
            height,
            render_ms: started.elapsed().as_secs_f64() * 1000.0,
        })
    })
    .await
}

#[tauri::command]
pub async fn metrics(state: State<'_, Shared>) -> Result<Metrics, String> {
    let shared = state.inner().clone();
    blocking(move || {
        let guard = lock(&shared);
        let sample = guard.sample();
        Ok(Metrics {
            demo: guard.demo,
            cpu: round1(sample.cpu_percent),
            cpu_temp: round1(sample.cpu_temp_c),
            gpu: round1(sample.gpu_percent),
            gpu_temp: round1(sample.gpu_temp_c),
            mem_used: round1(sample.mem_used_gib),
            mem_total: round1(sample.mem_total_gib),
            fan_rpm: sample.fan_rpm,
            net_down: round1(sample.net_down_mbps),
            net_up: round1(sample.net_up_mbps),
            uptime_secs: sample.uptime_secs,
            cpu_history: sample.cpu_history,
            gpu_history: sample.gpu_history,
            net_history: sample.net_history,
        })
    })
    .await
}

fn round1(value: f32) -> f32 {
    (value * 10.0).round() / 10.0
}

#[tauri::command]
pub async fn save_settings(state: State<'_, Shared>, settings: Settings, device_key: Option<String>) -> Result<Settings, String> {
    let shared = state.inner().clone();
    blocking(move || {
        let mut guard = lock(&shared);
        let mut next = guard.config.clone();
        next.display.scene = settings.scene;
        next.display.theme = settings.theme;
        next.display.fps = settings.fps.clamp(1, 60);
        next.display.quality = settings.quality.clamp(10, 100);
        next.display.size = settings.width.max(16);
        next.display.width = Some(settings.width.max(16));
        next.display.height = Some(settings.height.max(16));
        if let Some(key) = device_key {
            let path = crate::state::profile_path(&key)?;
            gm_config::save_to_with(&next, &path, &guard.catalog).map_err(|err| err.to_string())?;
            guard.runtime.reload(&key);
            return Ok(Settings::from(&next));
        }
        guard.save(next)?;
        Ok(Settings::from(&guard.config))
    })
    .await
}

#[tauri::command]
pub async fn runtime_start(
    state: State<'_, Shared>,
) -> Result<RuntimeStatus, String> {
    let shared = state.inner().clone();
    blocking(move || {
        let mut guard = lock(&shared);
        guard.runtime.desired = true;
        let started = guard.started;
        Ok(guard.runtime.status(started))
    })
    .await
}

#[tauri::command]
pub async fn runtime_stop(state: State<'_, Shared>) -> Result<RuntimeStatus, String> {
    let shared = state.inner().clone();
    blocking(move || {
        let mut guard = lock(&shared);
        guard.runtime.stop();
        let started = guard.started;
        Ok(guard.runtime.status(started))
    })
    .await
}

#[tauri::command]
pub async fn runtime_status(state: State<'_, Shared>) -> Result<RuntimeStatus, String> {
    let shared = state.inner().clone();
    blocking(move || {
        let mut guard = lock(&shared);
        let started = guard.started;
        Ok(guard.runtime.status(started))
    })
    .await
}

#[tauri::command]
pub async fn runtime_logs(state: State<'_, Shared>) -> Result<Vec<String>, String> {
    let shared = state.inner().clone();
    blocking(move || {
        let guard = lock(&shared);
        Ok(guard.runtime.lines())
    })
    .await
}

#[tauri::command]
pub async fn set_autostart(state: State<'_, Shared>, enabled: bool) -> Result<bool, String> {
    let shared = state.inner().clone();
    blocking(move || {
        crate::autostart::set(enabled)?;
        let mut guard = lock(&shared);
        guard.autostart = crate::autostart::is_enabled();
        Ok(guard.autostart)
    })
    .await
}

#[tauri::command]
pub async fn open_path(state: State<'_, Shared>, kind: String) -> Result<(), String> {
    let shared = state.inner().clone();
    blocking(move || {
        let target: PathBuf = {
            let guard = lock(&shared);
            match kind.as_str() {
                "config" => guard
                    .config_path
                    .clone()
                    .or_else(gm_config::default_path)
                    .and_then(|path| path.parent().map(PathBuf::from))
                    .ok_or_else(|| "没有配置目录".to_string())?,
                "plugins" => guard
                    .plugin_dirs
                    .first()
                    .cloned()
                    .or_else(gm_plugin::default_dir)
                    .ok_or_else(|| "没有插件目录".to_string())?,
                other => return Err(format!("未知路径: {other}")),
            }
        };
        open_in_file_manager(&target)
    })
    .await
}

fn open_in_file_manager(target: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = std::process::Command::new("explorer");
        command.arg(target);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("open");
        command.arg(target);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(target);
        command
    };
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("打开目录失败: {error}"))
}

#[tauri::command]
pub fn quit(state: State<'_, Shared>, app: tauri::AppHandle) {
    {
        let mut guard = lock(&state);
        guard.runtime.stop();
    }
    app.exit(0);
}

#[tauri::command]
pub fn host_info() -> serde_json::Value {
    serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "target": format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS),
    })
}

// Window chrome: the shell draws its own titlebar, so these replace the native
// decoration buttons.
#[tauri::command]
pub fn win_minimize(window: Window) {
    let _ = window.minimize();
}

#[tauri::command]
pub fn win_toggle_maximize(window: Window) {
    let maximized = window.is_maximized().unwrap_or(false);
    if maximized {
        let _ = window.unmaximize();
    } else {
        let _ = window.maximize();
    }
}

#[tauri::command]
pub fn win_close(window: Window) {
    let _ = window.close();
}

#[tauri::command]
pub fn win_start_drag(window: Window) {
    let _ = window.start_dragging();
}

#[tauri::command]
pub fn win_resize(window: Window, width: f64, height: f64) {
    // Frameless windows have no native resize border on every platform, so the
    // shell exposes logical sizing and the frontend drives it from a grip.
    let size = tauri::LogicalSize {
        width: width.max(1080.0),
        height: height.max(700.0),
    };
    let _ = window.set_size(tauri::Size::Logical(size));
}

#[allow(dead_code)]
fn unused_marker(_: &AppState) {}
