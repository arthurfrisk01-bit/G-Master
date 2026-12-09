//! GPU utilization and temperature.
//!
//! Three sources, in order of preference:
//!
//! 1. NVIDIA via `nvidia-smi` (works on Linux and Windows with the driver);
//! 2. AMD via `/sys/class/drm/cardN/device/gpu_busy_percent`;
//! 3. Intel via `/sys/class/drm/cardN/engine/rcs0/busy` when the driver exposes it.
//!
//! Intel's i915 does not expose an engine busy file on most kernels, so Intel
//! integrated GPUs usually report "unavailable" rather than a fake 0 %.
//! `nvidia-smi` is spawned at most once per interval and only when detected.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::parse;

const QUERY: [&str; 4] = [
    "--query-gpu=utilization.gpu,temperature.gpu",
    "--format=csv,noheader,nounits",
    "-i",
    "0",
];

enum Backend {
    None,
    Nvidia,
    // AMD / Intel 的 sysfs 探测只在 Linux 编译；Windows 上这两个变体不构造，
    // 但 describe() 仍然要能格式化它们，因此只对非 Linux 关掉 dead_code 警告。
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Amd {
        busy: PathBuf,
        temp: Option<PathBuf>,
    },
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Intel {
        busy: PathBuf,
        temp: Option<PathBuf>,
    },
}

pub struct GpuReader {
    backend: Backend,
    /// Last poll and its result; `None` inside means the query failed.
    cached: Option<(Instant, Option<(f32, f32)>)>,
    interval: Duration,
}

impl Default for GpuReader {
    fn default() -> Self {
        Self::new()
    }
}

impl GpuReader {
    pub fn new() -> Self {
        Self {
            backend: detect(),
            cached: None,
            interval: Duration::from_secs(1),
        }
    }

    /// `(utilization_percent, temperature_c)`, refreshed at most once per second.
    pub fn read(&mut self) -> (f32, f32) {
        if let Some((at, value)) = self.cached {
            if at.elapsed() < self.interval {
                return value.unwrap_or((0.0, 0.0));
            }
        }
        let value = self.refresh();
        self.cached = Some((Instant::now(), value));
        value.unwrap_or((0.0, 0.0))
    }

    fn refresh(&mut self) -> Option<(f32, f32)> {
        match &self.backend {
            Backend::None => None,
            Backend::Nvidia => query_nvidia(),
            Backend::Amd { busy, temp } => {
                let usage = read_percent(busy)?;
                let temp = temp
                    .as_ref()
                    .and_then(|path| read_temp(path))
                    .unwrap_or(0.0);
                Some((usage, temp))
            }
            Backend::Intel { busy, temp } => {
                let usage = read_percent(busy)?;
                let temp = temp
                    .as_ref()
                    .and_then(|path| read_temp(path))
                    .unwrap_or(0.0);
                Some((usage, temp))
            }
        }
    }

    pub fn detail(&self) -> String {
        match &self.backend {
            Backend::None => {
                "未检测到可用 GPU 占用率来源（NVIDIA / AMD sysfs / Intel engine）".into()
            }
            Backend::Nvidia => "NVIDIA · nvidia-smi（每秒最多查询一次）".into(),
            Backend::Amd { busy, .. } => format!("AMD · {}", busy.display()),
            Backend::Intel { busy, .. } => format!("Intel · {}", busy.display()),
        }
    }

    pub fn available(&self) -> bool {
        !matches!(self.backend, Backend::None)
    }
}

fn detect() -> Backend {
    if nvidia_available() {
        return Backend::Nvidia;
    }
    #[cfg(target_os = "linux")]
    {
        if let Some((busy, temp)) = find_amd() {
            return Backend::Amd { busy, temp };
        }
        if let Some((busy, temp)) = find_intel() {
            return Backend::Intel { busy, temp };
        }
    }
    Backend::None
}

/// Spawn a helper process without flashing a console window.
///
/// The desktop app is a GUI-subsystem binary, so spawning a console program
/// such as `nvidia-smi` creates a visible console window that pops up and
/// disappears on every poll — once per second while the workbench is open.
/// `CREATE_NO_WINDOW` keeps the sample invisible; it is a no-op elsewhere.
fn hidden(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn nvidia_available() -> bool {
    hidden("nvidia-smi")
        .arg("-L")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

fn query_nvidia() -> Option<(f32, f32)> {
    let output = hidden("nvidia-smi").args(QUERY).output().ok()?;
    if !output.status.success() {
        return None;
    }
    parse::nvidia_smi(&String::from_utf8_lossy(&output.stdout))
}

/// GPU fan speed in RPM, refreshed at most once every five seconds.
///
/// Windows has no portable CPU-fan or chassis-fan source, so the panel falls
/// back to the GPU fan: it is a real, measured number from the same vendor
/// driver the temperature already comes from. Reported as 0 when the driver
/// exposes `[N/A]` (common on laptops).
// Staged for the fan panel: wired by the next commit that draws RPM on the
// Windows workbench. Kept out of the build graph until then, hence the local
// allow — remove it together with this comment when the consumer lands.
#[allow(dead_code)]
pub struct FanReader {
    cached: Option<(Instant, u32)>,
    interval: Duration,
    enabled: bool,
}

impl Default for FanReader {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(dead_code)]
impl FanReader {
    pub fn new() -> Self {
        Self {
            cached: None,
            interval: Duration::from_secs(5),
            enabled: matches!(detect(), Backend::Nvidia),
        }
    }

    pub fn available(&self) -> bool {
        self.enabled
    }

    pub fn read(&mut self) -> u32 {
        if let Some((at, rpm)) = self.cached {
            if at.elapsed() < self.interval {
                return rpm;
            }
        }
        let rpm = if self.enabled {
            query_nvidia_fan().unwrap_or(0)
        } else {
            0
        };
        self.cached = Some((Instant::now(), rpm));
        rpm
    }
}

#[allow(dead_code)]
fn query_nvidia_fan() -> Option<u32> {
    let output = hidden("nvidia-smi")
        .args([
            "--query-gpu=fan.speed",
            "--format=csv,noheader,nounits",
            "-i",
            "0",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()?
        .trim()
        .parse()
        .ok()
}

#[cfg(target_os = "linux")]
fn cards() -> Vec<PathBuf> {
    let mut cards: Vec<PathBuf> = std::fs::read_dir("/sys/class/drm")
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(|name| {
                    name.starts_with("card") && name[4..].chars().all(|c| c.is_ascii_digit())
                })
                .unwrap_or(false)
        })
        .collect();
    cards.sort();
    cards
}

#[cfg(target_os = "linux")]
fn find_amd() -> Option<(PathBuf, Option<PathBuf>)> {
    for card in cards() {
        let busy = card.join("device/gpu_busy_percent");
        if busy.is_file() {
            let temp = hwmon_temp(&card.join("device/hwmon"));
            return Some((busy, temp));
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn find_intel() -> Option<(PathBuf, Option<PathBuf>)> {
    for card in cards() {
        let busy = card.join("engine/rcs0/busy");
        if busy.is_file() {
            let temp = hwmon_temp(&card.join("device/hwmon"));
            return Some((busy, temp));
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn hwmon_temp(root: &std::path::Path) -> Option<PathBuf> {
    let mut chips: Vec<PathBuf> = std::fs::read_dir(root)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    chips.sort();
    chips
        .into_iter()
        .map(|chip| chip.join("temp1_input"))
        .find(|path| path.is_file())
}

fn read_percent(path: &std::path::Path) -> Option<f32> {
    let raw = std::fs::read_to_string(path).ok()?;
    raw.trim()
        .parse::<f32>()
        .ok()
        .map(|value| value.clamp(0.0, 100.0))
}

fn read_temp(path: &std::path::Path) -> Option<f32> {
    let raw = std::fs::read_to_string(path).ok()?;
    parse::millidegrees(&raw)
}
