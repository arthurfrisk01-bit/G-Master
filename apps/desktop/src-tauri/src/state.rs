//! State owned by the desktop shell.
//!
//! The shell is deliberately thin: everything device-, render- and
//! config-related comes from the same crates the CLI uses (`gm-host`,
//! `gm-render`, `gm-metrics`, `gm-config`). The only host-level things here are
//! the runtime child process and the autostart entry.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use gm_config::Config;
use gm_metrics::SystemProvider;
use gm_render::{Catalog, Sample};

use crate::community::Community;

mod fleet;
use fleet::Fleet;

pub fn profile_path(key: &str) -> Result<PathBuf, String> {
    if key.len() != 64 || !key.bytes().all(|ch| ch.is_ascii_hexdigit()) {
        return Err("设备标识无效".into());
    }
    Ok(gm_config::default_path()
        .ok_or("无法确定配置路径")?
        .with_file_name("devices")
        .join(format!("{key}.toml")))
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub const RUNTIME_TASK: &str = "G-Master Desktop";
const LOG_CAPACITY: usize = 300;

/// The `cooler` runtime child. The GUI renders its own preview in-process, but
/// streaming goes through the CLI so there is exactly one push path in the
/// product (the same one the console and `cooler runtime` use).
pub struct Runtime {
    pub desired: bool,
    retry_at: Instant,
    child: Option<Child>,
    logs: Arc<Mutex<VecDeque<String>>>,
    started: Option<Instant>,
    last_error: Option<String>,
    scene: String,
    frames: u64,
    frames_base: u64,
    fps_base_at: Instant,
}

impl Runtime {
    pub fn new() -> Self {
        Self {
            desired: false,
            retry_at: Instant::now(),
            child: None,
            logs: Arc::new(Mutex::new(VecDeque::new())),
            started: None,
            last_error: None,
            scene: String::new(),
            frames: 0,
            frames_base: 0,
            fps_base_at: Instant::now(),
        }
    }

    pub fn running(&mut self) -> bool {
        let Some(child) = self.child.as_mut() else {
            return false;
        };
        match child.try_wait() {
            Ok(None) => true,
            Ok(Some(status)) => {
                self.log(format!("运行时已退出（{status}）"));
                if !status.success() {
                    self.last_error = Some(format!("运行时异常退出：{status}"));
                }
                self.retry_at = Instant::now() + std::time::Duration::from_secs(5);
                self.child = None;
                self.started = None;
                false
            }
            Err(_) => true,
        }
    }

    fn log(&self, line: impl Into<String>) {
        if let Ok(mut logs) = self.logs.lock() {
            if logs.len() >= LOG_CAPACITY {
                logs.pop_front();
            }
            logs.push_back(line.into());
        }
    }

    pub fn lines(&self) -> Vec<String> {
        self.logs
            .lock()
            .map(|logs| logs.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn stop(&mut self) {
        self.desired = false;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.started = None;
        self.last_error = None;
        self.log("推流已停止");
    }

    pub fn start(
        &mut self,
        scene: &str,
        fps: u32,
        quality: u8,
        config: Option<&PathBuf>,
        target: Option<&str>,
    ) -> Result<(), String> {
        if self.running() {
            return Ok(());
        }
        let executable = cli_executable()?;
        let mut command = Command::new(&executable);
        command
            .arg("runtime")
            .args(["--real", "--repeat"])
            .arg(usize::MAX.to_string())
            .arg("--scene")
            .arg(scene)
            .arg("--fps")
            .arg(fps.to_string())
            .arg("--quality")
            .arg(quality.to_string());
        if let Some(path) = config {
            command.arg("--config").arg(path);
        }
        if let Some(target) = target {
            command.arg("--device-path").arg(target);
        }
        command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(Stdio::null());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }

        let mut child = command
            .spawn()
            .map_err(|error| format!("启动运行时失败: {error}"))?;
        // Detach previous readers and stale frame counts.
        self.logs = Arc::new(Mutex::new(VecDeque::new()));
        self.log(format!("运行时已启动：{scene} · {fps} fps"));
        let logs = Arc::clone(&self.logs);
        if let Some(stdout) = child.stdout.take() {
            let logs = Arc::clone(&logs);
            std::thread::spawn(move || {
                use std::io::BufRead;
                let reader = std::io::BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    push_log(&logs, line);
                }
            });
        }
        if let Some(stderr) = child.stderr.take() {
            std::thread::spawn(move || {
                use std::io::BufRead;
                let reader = std::io::BufReader::new(stderr);
                for line in reader.lines().map_while(Result::ok) {
                    push_log(&logs, line);
                }
            });
        }
        self.child = Some(child);
        self.started = Some(Instant::now());
        self.last_error = None;
        self.scene = scene.to_string();
        self.frames = 0;
        self.frames_base = 0;
        self.fps_base_at = Instant::now();
        Ok(())
    }

    /// Called from the UI poll. Parses the runtime's per-second progress lines
    /// (`  [n/total] ...`) so the shell can show real frame counts.
    pub fn poll(&mut self) {
        if self.child.is_none() {
            return;
        }
        let Some(last) = self.logs.lock().ok().and_then(|logs| {
            logs.iter()
                .rev()
                .find(|line| line.trim_start().starts_with('['))
                .cloned()
        }) else {
            return;
        };
        let Some(rest) = last.trim_start().strip_prefix('[') else {
            return;
        };
        let Some((seq, _)) = rest.split_once('/') else {
            return;
        };
        if let Ok(seq) = seq.trim().parse::<u64>() {
            self.frames = self.frames.max(seq);
        }
    }

    pub fn status(&mut self, started: Instant) -> RuntimeStatus {
        let running = self.running();
        self.poll();
        let elapsed = started.elapsed();
        let fps = if running {
            let window = self.fps_base_at.elapsed().as_secs_f64().max(0.001);
            let frames = self.frames.saturating_sub(self.frames_base) as f64;
            if window >= 1.0 {
                frames / window
            } else {
                0.0
            }
        } else {
            0.0
        };
        RuntimeStatus {
            desired: self.desired,
            running,
            pid: self.child.as_ref().map(|child| child.id()),
            uptime_secs: self
                .started
                .map(|at| at.elapsed().as_secs())
                .unwrap_or(0),
            frames: self.frames,
            fps: (fps * 10.0).round() / 10.0,
            scene: self.scene.clone(),
            last_error: self.last_error.clone(),
            host_uptime_secs: elapsed.as_secs(),
            device_stats: Default::default(),
        }
    }
}

fn push_log(logs: &Arc<Mutex<VecDeque<String>>>, line: String) {
    if let Ok(mut logs) = logs.lock() {
        if logs.len() >= LOG_CAPACITY {
            logs.pop_front();
        }
        logs.push_back(line);
    }
}

/// The packaged CLI or an explicit GMASTER_CLI. Never auto-launch a PATH fallback.
fn cli_executable() -> Result<PathBuf, String> {
    if let Ok(explicit) = std::env::var("GMASTER_CLI") {
        return Ok(PathBuf::from(explicit));
    }
    let exe = std::env::current_exe().map_err(|error| format!("定位可执行文件失败: {error}"))?;
    let dir = exe.parent().map(PathBuf::from).unwrap_or_default();
    let name = format!("cooler{}", std::env::consts::EXE_SUFFIX);
    for candidate in [dir.join(&name), dir.join("bin").join(&name)] {
        if candidate.is_file() {
            return Ok(candidate.canonicalize().unwrap_or(candidate));
        }
    }
    Err("未找到配套的 cooler 运行时，请检查安装目录或设置 GMASTER_CLI".into())
}

pub struct AppState {
    pub catalog: Catalog,
    pub config: Config,
    pub config_path: Option<PathBuf>,
    pub plugin_dirs: Vec<PathBuf>,
    pub plugin_errors: Vec<String>,
    pub community: Community,
    pub market_url: Option<String>,
    pub market_platform: Option<String>,
    /// Latest sample, refreshed once a second by [`spawn_sampler`].
    ///
    /// Reading metrics used to call `nvidia-smi` inline, which both blocked the
    /// UI thread and flashed a console window every second. The window now only
    /// clones this value.
    pub sample: Arc<Mutex<Sample>>,
    pub demo: bool,
    pub runtime: Fleet,
    pub started: Instant,
    pub autostart: bool,
}

impl AppState {
    pub fn load() -> Self {
        let host = gm_host::Host::load_lenient(gm_host::HostOptions::default());
        let demo = !SystemProvider::supported();
        // One seed sample so the first paint shows real numbers, then the
        // sampler thread takes over and keeps the cache fresh.
        let mut provider = if demo { None } else { Some(SystemProvider::new()) };
        let seed = match provider.as_mut() {
            Some(provider) => provider.sample(),
            None => gm_render::DemoProvider::new().sample_at(0.0),
        };
        let sample = Arc::new(Mutex::new(seed));
        spawn_sampler(Arc::downgrade(&sample), provider);
        let mut state = Self {
            catalog: host.catalog.clone(),
            config: host.config().clone(),
            config_path: host.loaded.path.clone(),
            plugin_dirs: host.plugin_dirs().to_vec(),
            plugin_errors: host
                .plugin_errors
                .iter()
                .map(|error| error.to_string())
                .collect(),
            community: Community::new(),
            market_url: crate::community::market_source(),
            market_platform: crate::community::platform_token(),
            sample,
            demo,
            runtime: Fleet::default(),
            started: Instant::now(),
            autostart: crate::autostart::is_enabled(),
        };
        if let Some(error) = host.config_error.as_ref() {
            state.plugin_errors.push(format!("配置: {error}"));
        }
        state
    }

    /// Re-discover plugins after a community install. The driver registry is
    /// rebuilt on every device scan anyway, so refreshing the content catalog
    /// and diagnostics here is enough to make themes/scenes available.
    pub fn reload_host(&mut self) {
        let host = gm_host::Host::load_lenient(gm_host::HostOptions::default());
        let plugin_dirs = host.plugin_dirs().to_vec();
        let plugin_errors: Vec<String> = host
            .plugin_errors
            .iter()
            .map(|error| error.to_string())
            .collect();
        let config_error = host.config_error.as_ref().map(|error| error.to_string());
        self.catalog = host.catalog;
        self.plugin_dirs = plugin_dirs;
        self.plugin_errors = plugin_errors;
        if let Some(error) = config_error {
            self.plugin_errors.push(format!("配置: {error}"));
        }
    }

    /// The latest cached sample: no OS calls, no locks held while sampling.
    pub fn sample(&self) -> Sample {
        self.sample
            .lock()
            .map(|sample| sample.clone())
            .unwrap_or_default()
    }

    pub fn save(&mut self, next: Config) -> Result<PathBuf, String> {
        let path = self
            .config_path
            .clone()
            .or_else(gm_config::default_path)
            .ok_or_else(|| "无法确定配置路径".to_string())?;
        gm_config::save_to_with(&next, &path, &self.catalog)
            .map_err(|error| error.to_string())?;
        // Publish only after validation and persistence both succeed.
        if self.runtime.desired && self.config.to_toml() != next.to_toml() {
            self.runtime.pause_for_install();
        }
        self.config = next;
        self.config_path = Some(path.clone());
        Ok(path)
    }
}

/// Refresh the cached sample once a second on a dedicated thread.
///
/// Sampling can take hundreds of milliseconds when the GPU source is
/// `nvidia-smi`; doing it on the UI thread or under the app lock is what made
/// the workbench feel stuck.
fn spawn_sampler(slot: std::sync::Weak<Mutex<Sample>>, provider: Option<SystemProvider>) {
    std::thread::Builder::new()
        .name("metrics-sampler".to_string())
        .spawn(move || {
            let mut provider = provider;
            let demo = gm_render::DemoProvider::new();
            let started = Instant::now();
            loop {
                // AppState already seeded the first sample. Stop polling when it is gone.
                std::thread::sleep(std::time::Duration::from_secs(1));
                let Some(cache) = slot.upgrade() else {
                    break;
                };
                let sample = match provider.as_mut() {
                    Some(provider) => provider.sample(),
                    None => demo.sample_at(started.elapsed().as_secs_f32()),
                };
                if let Ok(mut slot) = cache.lock() {
                    *slot = sample;
                };
            }
        })
        .ok();
}

/// Shared handle used as Tauri managed state.
pub type Shared = Arc<Mutex<AppState>>;
pub fn shared() -> Shared {
    Arc::new(Mutex::new(AppState::load()))
}

/// Independent of WebView timers, which Windows can suspend when hidden.
pub fn supervise(state: &Shared) -> std::io::Result<()> {
    lock(state).runtime.desired = true;
    let weak = Arc::downgrade(state);
    std::thread::Builder::new()
        .name("runtime-supervisor".into())
        .spawn(move || loop {
            {
                let Some(shared) = weak.upgrade() else { break };
                let mut guard = lock(&shared);
                if guard.runtime.due() {
                    let devices = crate::commands::host_snapshot().0;
                    let AppState { config, config_path, runtime, .. } = &mut *guard;
                    runtime.reconcile(devices, config, config_path.as_ref());
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        })?;
    Ok(())
}

pub fn lock(state: &Shared) -> std::sync::MutexGuard<'_, AppState> {
    state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

// ---------------------------------------------------------------------------
// DTOs: the JSON surface of the shell. Every field is plain data so the
// frontend never needs to know about crate types.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub scene: String,
    pub theme: String,
    pub fps: u32,
    pub quality: u8,
    pub width: u32,
    pub height: u32,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub key: String,
    pub settings: Option<Settings>,
    #[serde(skip)]
    pub target: String,
    pub name: String,
    pub vid: String,
    pub pid: String,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub serial: Option<String>,
    pub bus: String,
    pub ports: String,
    pub speed: String,
    pub driver: Option<String>,
    pub confidence: Option<String>,
    pub reason: Option<String>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceStats {
    running: bool,
    fps: f64,
    frames: u64,
}

#[derive(serde::Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
    pub device_stats: std::collections::BTreeMap<String, DeviceStats>,
    pub desired: bool,
    pub running: bool,
    pub pid: Option<u32>,
    pub uptime_secs: u64,
    pub fps: f64,
    pub frames: u64,
    pub scene: String,
    pub last_error: Option<String>,
    pub host_uptime_secs: u64,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub version: String,
    pub config_path: Option<String>,
    pub plugin_dirs: Vec<String>,
    pub market_url: Option<String>,
    pub market_platform: Option<String>,
    pub scenes: Vec<String>,
    pub themes: Vec<String>,
    pub settings: Settings,
    pub devices: Vec<Device>,
    pub drivers: Vec<String>,
    pub plugin_errors: Vec<String>,
    pub demo_metrics: bool,
    pub autostart: bool,
    pub runtime: RuntimeStatus,
    pub logs: Vec<String>,
    pub os: String,
    pub arch: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub data_url: String,
    pub width: u32,
    pub height: u32,
    pub render_ms: f64,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub demo: bool,
    pub cpu: f32,
    pub cpu_temp: f32,
    pub gpu: f32,
    pub gpu_temp: f32,
    pub mem_used: f32,
    pub mem_total: f32,
    pub fan_rpm: u32,
    pub net_down: f32,
    pub net_up: f32,
    pub uptime_secs: u64,
    pub cpu_history: Vec<f32>,
    pub gpu_history: Vec<f32>,
    pub net_history: Vec<f32>,
}

impl Settings {
    pub fn from(config: &Config) -> Self {
        let (width, height) = config.display.canvas();
        Self {
            scene: config.display.scene.clone(),
            theme: config.display.theme.clone(),
            fps: config.display.fps,
            quality: config.display.quality,
            width,
            height,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_exit_schedules_retry_but_manual_stop_cancels_it() {
        let mut runtime = Runtime::new();
        runtime.desired = true;
        let mut child = Command::new(std::env::current_exe().unwrap())
            .arg("--list")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        child.wait().unwrap();
        runtime.child = Some(child);
        let started = Instant::now();
        let status = runtime.status(started);
        assert!(status.desired && !status.running);
        assert!(runtime.retry_at > started);
        runtime.stop();
        assert!(!runtime.status(started).desired);
    }
}
