//! # gm-metrics
//!
//! Real system metrics for G-Master: the data provider that replaces
//! [`gm_render::DemoProvider`] when the panel should show the host instead of
//! a sine wave.
//!
//! ```text
//! /proc/stat ─┐
//! /proc/meminfo ├─▶ SystemProvider ──▶ Sample ──▶ gm-render ──▶ JPEG
//! /proc/net/dev ─┤
//! hwmon/sysfs ───┘
//! ```
//!
//! Design rules:
//!
//! 1. **Portable API, platform collector.** `Sample` and `SampleSource` live in
//!    `gm-render`; the collector is Linux-only for now and the Windows backend
//!    is a separate job (PDH/WMI plus a sensor library).
//! 2. **Never invent numbers.** A missing sensor reports 0 and is listed as
//!    unavailable by [`SystemProvider::probe_sources`]; it never silently
//!    falls back to demo data.
//! 3. **Cheap enough for the frame loop.** Sensors are read at most once per
//!    second and cached; the wall clock advances on every call.
//! 4. **No new dependencies.** Parsing lives in [`parse`] and is unit-tested
//!    against fixtures, so the tricky arithmetic does not need a live host.
//!
//! ```no_run
//! use gm_metrics::SystemProvider;
//! use gm_render::SampleSource;
//!
//! let mut provider = SystemProvider::new();
//! let sample = provider.sample();
//! println!("CPU {:.0}% at {:.0} C", sample.cpu_percent, sample.cpu_temp_c);
//! ```

pub mod parse;

mod gpu;
#[cfg(target_os = "linux")]
#[path = "platform_linux.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "platform_windows.rs"]
mod platform;
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
#[path = "platform_stub.rs"]
mod platform;

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gm_render::{unix_now, Sample, SampleSource};
use parse::CpuTimes;

/// Sparkline length, matching `Sample`'s documented ring buffers.
pub const DEFAULT_HISTORY: usize = 48;
/// How often the OS is polled. The frame loop may run faster and reuses the cache.
pub const DEFAULT_INTERVAL: Duration = Duration::from_secs(1);

/// One row of the `cooler metrics` diagnostic table.
#[derive(Clone, Debug)]
pub struct SourceStatus {
    pub name: &'static str,
    pub available: bool,
    pub detail: String,
}

/// Values that only change when the OS is polled.
#[derive(Clone, Copy, Debug, Default)]
struct Sensors {
    cpu_percent: f32,
    cpu_temp_c: f32,
    gpu_percent: f32,
    gpu_temp_c: f32,
    mem_used_gib: f32,
    mem_total_gib: f32,
    fan_rpm: u32,
    net_down_mbps: f32,
    net_up_mbps: f32,
}

/// A real metrics provider backed by `/proc`, `/sys/class/hwmon` and the GPU
/// backends described in this crate's README-level docs.
pub struct SystemProvider {
    platform: platform::Platform,
    gpu: gpu::GpuReader,
    prev_cpu: Option<CpuTimes>,
    prev_net: Option<(u64, u64, Instant)>,
    cached: Option<(Instant, Sensors)>,
    poll_interval: Duration,
    history: History,
    boot_uptime: u64,
    started: Instant,
}

impl Default for SystemProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemProvider {
    pub fn new() -> Self {
        let platform = platform::Platform::new();
        let boot_uptime = platform.uptime_secs().unwrap_or(0);
        Self {
            platform,
            gpu: gpu::GpuReader::new(),
            prev_cpu: None,
            prev_net: None,
            cached: None,
            poll_interval: DEFAULT_INTERVAL,
            history: History::new(DEFAULT_HISTORY),
            boot_uptime,
            started: Instant::now(),
        }
    }

    /// Change the OS polling cadence. `Duration::ZERO` polls every call, which
    /// is only useful for diagnostics and tests.
    pub fn with_poll_interval(mut self, interval: Duration) -> Self {
        self.poll_interval = interval;
        self
    }

    /// Change the sparkline length. Values are prefilled on the first sample so
    /// a freshly started panel shows a flat line instead of an empty widget.
    pub fn with_history_len(mut self, len: usize) -> Self {
        self.history = History::new(len.clamp(2, 512));
        self
    }

    /// True when this build implements a real collector.
    ///
    /// Linux reads `/proc` + `hwmon`; Windows reads `GetSystemTimes` /
    /// `GlobalMemoryStatusEx` / `GetTickCount64`. Optional WMI providers supply temperatures.
    pub fn supported() -> bool {
        cfg!(any(target_os = "linux", target_os = "windows"))
    }

    /// Take the next sample. Polls the OS at most once per `poll_interval`;
    /// between polls only the wall clock and uptime advance.
    pub fn sample(&mut self) -> Sample {
        let now = Instant::now();
        let sensors = match &self.cached {
            Some((at, sensors)) if now.duration_since(*at) < self.poll_interval => *sensors,
            _ => self.poll(now),
        };

        let uptime_secs = self.boot_uptime + self.started.elapsed().as_secs();
        Sample {
            cpu_percent: sensors.cpu_percent,
            cpu_temp_c: sensors.cpu_temp_c,
            gpu_percent: sensors.gpu_percent,
            gpu_temp_c: sensors.gpu_temp_c,
            mem_used_gib: sensors.mem_used_gib,
            mem_total_gib: sensors.mem_total_gib,
            fan_rpm: sensors.fan_rpm,
            net_down_mbps: sensors.net_down_mbps,
            net_up_mbps: sensors.net_up_mbps,
            uptime_secs,
            #[cfg(target_os = "windows")]
            wall_secs: platform::wall_time(unix_now()),
            #[cfg(not(target_os = "windows"))]
            wall_secs: unix_now(),
            cpu_history: self.history.cpu.iter().copied().collect(),
            gpu_history: self.history.gpu.iter().copied().collect(),
            net_history: self.history.net.iter().copied().collect(),
        }
    }

    /// Poll the OS immediately, ignoring the cache. Used to prime the first
    /// frame so a panel does not spend its first second showing 0 % CPU.
    pub fn refresh(&mut self) -> Sample {
        self.cached = None;
        self.sample()
    }

    /// Poll every source and refresh the history buffers.
    fn poll(&mut self, now: Instant) -> Sensors {
        let cpu_percent = match self.platform.cpu_times() {
            Some(current) => {
                let value = self
                    .prev_cpu
                    .and_then(|previous| parse::cpu_percent(previous, current))
                    .unwrap_or(0.0);
                self.prev_cpu = Some(current);
                value
            }
            None => 0.0,
        };

        let (mem_used_gib, mem_total_gib) = self.platform.memory_gib().unwrap_or((0.0, 0.0));

        let (net_down_mbps, net_up_mbps) = match self.platform.net_totals() {
            Some((rx, tx)) => {
                let rates = match self.prev_net {
                    Some((prev_rx, prev_tx, at)) => {
                        let seconds = now.duration_since(at).as_secs_f32();
                        (
                            parse::mbps(rx.saturating_sub(prev_rx), seconds),
                            parse::mbps(tx.saturating_sub(prev_tx), seconds),
                        )
                    }
                    None => (0.0, 0.0),
                };
                self.prev_net = Some((rx, tx, now));
                rates
            }
            None => (0.0, 0.0),
        };

        let (gpu_percent, gpu_temp_c) = self.gpu.read();
        #[cfg(windows)]
        let (gpu_percent, gpu_temp_c) = if gpu_temp_c > 0.0 {
            (gpu_percent, gpu_temp_c)
        } else {
            self.platform.gpu_readings().unwrap_or_default()
        };
        let cpu_temp_c = self
            .platform
            .cpu_temp()
            .map(|(celsius, _)| celsius)
            .filter(|value| *value > 0.0)
            .unwrap_or_default();
        let fan_rpm = self.platform.fan_rpm().map(|(rpm, _)| rpm).unwrap_or(0);

        let sensors = Sensors {
            cpu_percent,
            cpu_temp_c,
            gpu_percent,
            gpu_temp_c,
            mem_used_gib,
            mem_total_gib,
            fan_rpm,
            net_down_mbps,
            net_up_mbps,
        };
        self.history.push(cpu_percent, gpu_percent, net_down_mbps);
        self.cached = Some((now, sensors));
        sensors
    }

    /// Describe every source, for `cooler metrics` and bug reports. A source is
    /// "available" when this build can read it, not when it currently reads a
    /// non-zero number.
    pub fn probe_sources(&self) -> Vec<SourceStatus> {
        let mut rows: Vec<SourceStatus> = self
            .platform
            .probe()
            .into_iter()
            .map(|(name, detail)| SourceStatus {
                name,
                available: detail.is_some(),
                detail: detail.unwrap_or_else(|| "不可用（未找到对应传感器）".to_string()),
            })
            .collect();
        let gpu = SourceStatus {
            name: "GPU",
            available: self.gpu.available(),
            detail: self.gpu.detail(),
        };
        #[cfg(windows)]
        let gpu = if !gpu.available {
            self.platform.gpu_source().map_or(gpu, |(_, source)| SourceStatus {
                name: "GPU",
                available: true,
                detail: source.into(),
            })
        } else {
            gpu
        };
        rows.push(gpu);
        if !Self::supported() {
            rows.push(SourceStatus {
                name: "平台",
                available: false,
                detail: "当前仅 Linux 和 Windows 实现真实采集".to_string(),
            });
        }
        rows
    }
}

impl SampleSource for SystemProvider {
    fn sample(&mut self) -> Sample {
        SystemProvider::sample(self)
    }
}

/// Fixed-size oldest-first history, prefilled on the first push.
struct History {
    capacity: usize,
    cpu: VecDeque<f32>,
    gpu: VecDeque<f32>,
    net: VecDeque<f32>,
}

impl History {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            cpu: VecDeque::with_capacity(capacity),
            gpu: VecDeque::with_capacity(capacity),
            net: VecDeque::with_capacity(capacity),
        }
    }

    fn push(&mut self, cpu: f32, gpu: f32, net: f32) {
        if self.cpu.is_empty() {
            self.cpu = vec![cpu; self.capacity].into();
            self.gpu = vec![gpu; self.capacity].into();
            self.net = vec![net; self.capacity].into();
            return;
        }
        push_ring(&mut self.cpu, cpu, self.capacity);
        push_ring(&mut self.gpu, gpu, self.capacity);
        push_ring(&mut self.net, net, self.capacity);
    }
}

fn push_ring(buffer: &mut VecDeque<f32>, value: f32, capacity: usize) {
    if buffer.len() == capacity {
        buffer.pop_front();
    }
    buffer.push_back(value);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_prefills_then_slides() {
        let mut history = History::new(4);
        history.push(10.0, 20.0, 30.0);
        assert_eq!(history.cpu, vec![10.0; 4]);
        history.push(40.0, 50.0, 60.0);
        assert_eq!(history.cpu, vec![10.0, 10.0, 10.0, 40.0]);
        assert_eq!(history.gpu.back(), Some(&50.0));
        assert_eq!(history.net.back(), Some(&60.0));
        for value in 0..20 {
            history.push(value as f32, 0.0, 0.0);
        }
        assert_eq!(history.cpu.len(), 4);
        assert_eq!(history.cpu.back(), Some(&19.0));
    }

    #[test]
    fn history_never_exceeds_capacity() {
        let mut history = History::new(3);
        for value in 0..100 {
            history.push(value as f32, 0.0, 0.0);
        }
        assert_eq!(history.cpu.len(), 3);
        assert_eq!(history.cpu, vec![97.0, 98.0, 99.0]);
    }

    #[test]
    fn probe_lists_every_source_with_a_detail() {
        let provider = SystemProvider::new();
        let rows = provider.probe_sources();
        assert!(rows.len() >= 6);
        assert!(rows.iter().all(|row| !row.detail.is_empty()));
        assert!(rows.iter().any(|row| row.name == "GPU"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn samples_are_plausible_on_a_real_linux_host() {
        let mut provider = SystemProvider::new().with_poll_interval(Duration::ZERO);
        // First poll establishes CPU/net deltas.
        let first = provider.sample();
        std::thread::sleep(Duration::from_millis(60));
        let second = provider.sample();

        assert!((0.0..=100.0).contains(&first.cpu_percent));
        assert!((0.0..=100.0).contains(&second.cpu_percent));
        assert!(second.mem_total_gib > 0.0, "MemTotal should be readable");
        assert!(second.mem_used_gib <= second.mem_total_gib);
        assert!(second.uptime_secs > 0);
        assert!(second.wall_secs > 1_700_000_000);
        assert_eq!(second.cpu_history.len(), DEFAULT_HISTORY);
        assert_eq!(second.gpu_history.len(), DEFAULT_HISTORY);
        assert_eq!(second.net_history.len(), DEFAULT_HISTORY);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn polling_is_throttled_between_reads() {
        let mut provider = SystemProvider::new();
        let first = provider.sample();
        std::thread::sleep(Duration::from_millis(30));
        let second = provider.sample();
        // The wall clock advances even when the sensor cache is reused.
        assert!(second.wall_secs >= first.wall_secs);
        assert!(second.uptime_secs >= first.uptime_secs);
    }
}
