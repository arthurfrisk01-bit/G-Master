//! 指标数据源（`FrameMetrics`）与 `cooler metrics` 命令。

use crate::flags::flag;
use crate::host::load_host;
use std::time::Duration;

/// 帧循环的数据源：`Demo` 是确定性演示曲线，`Real` 读本机 /proc 与传感器。
///
/// demo 的 wall clock 用 `wall_base + at`：运行时时间正常前进，预览又能用
/// `--at` 复现同一帧。real 忽略 `at`，每帧按实际时钟采样（内部按秒节流）。
pub(crate) enum FrameMetrics {
    Demo {
        provider: gm_render::DemoProvider,
        wall_base: u64,
    },
    Real(Box<gm_metrics::SystemProvider>),
}

impl FrameMetrics {
    pub(crate) fn demo(wall_base: u64) -> Self {
        Self::Demo {
            provider: gm_render::DemoProvider::new(),
            wall_base,
        }
    }

    pub(crate) fn real_from_config(metrics: &gm_config::MetricsConfig) -> Result<Self, String> {
        Self::real_with(
            gm_metrics::SystemProvider::new()
                .with_poll_interval(Duration::from_secs_f32(metrics.poll_seconds))
                .with_history_len(metrics.history),
        )
    }

    /// Unthrottled variant for one-shot previews and diagnostics, where the
    /// caller wants two back-to-back readings to establish the CPU delta.
    pub(crate) fn real_live(metrics: &gm_config::MetricsConfig) -> Result<Self, String> {
        Self::real_with(
            gm_metrics::SystemProvider::new()
                .with_poll_interval(Duration::ZERO)
                .with_history_len(metrics.history),
        )
    }

    fn real_with(provider: gm_metrics::SystemProvider) -> Result<Self, String> {
        if !gm_metrics::SystemProvider::supported() {
            return Err("真实指标采集目前只在 Linux 实现；Windows 后端（PDH/WMI）还没做".into());
        }
        Ok(Self::Real(Box::new(provider)))
    }

    fn is_real(&self) -> bool {
        matches!(self, Self::Real(_))
    }

    pub(crate) fn label(&self) -> &'static str {
        if self.is_real() {
            if cfg!(windows) {
                "真实系统指标（Windows: GetSystemTimes / GlobalMemoryStatusEx / GetIfTable2）"
            } else {
                "真实系统指标（Linux /proc + sysfs）"
            }
        } else {
            "演示数据（确定性曲线）"
        }
    }

    pub(crate) fn sample(&mut self, at: f32) -> gm_render::Sample {
        match self {
            Self::Demo {
                provider,
                wall_base,
            } => provider.sample_with_wall(at, wall_base.saturating_add(at as u64)),
            Self::Real(provider) => provider.sample(),
        }
    }

    /// Take a first reading now and refresh it shortly after, so the very first
    /// rendered frame already has a valid CPU delta instead of 0 %.
    pub(crate) fn prime(&mut self) {
        if let Self::Real(provider) = self {
            provider.sample();
            std::thread::sleep(Duration::from_millis(120));
            provider.refresh();
        }
    }
}

/// 打印真实指标和每个传感器的来源：既是诊断工具，也是 `--real` 的数据证明。
///
/// 没有任何传感器时不是报错，而是逐行标注不可用——风扇、GPU 占用率在
/// 台式机 / 虚拟机 / 笔记本上本来就各不相同。
pub(crate) fn cmd_metrics(rest: &[String]) -> Result<(), String> {
    if !gm_metrics::SystemProvider::supported() {
        return Err("真实指标采集目前只在 Linux 实现；Windows 后端（PDH/WMI）还没做".into());
    }
    let host = load_host(rest)?;
    let config = host.config();
    let watch: u32 = flag(rest, "--watch")
        .and_then(|s| s.parse().ok())
        .unwrap_or(1)
        .clamp(1, 86_400);
    let interval_ms: u64 = flag(rest, "--interval")
        .and_then(|s| s.parse().ok())
        .unwrap_or((config.metrics.poll_seconds * 1000.0) as u64)
        .clamp(100, 60_000);

    let mut provider = gm_metrics::SystemProvider::new()
        .with_poll_interval(Duration::ZERO)
        .with_history_len(config.metrics.history);
    // Prime the CPU delta so a one-shot run does not report a fake 0 %.
    provider.sample();
    std::thread::sleep(Duration::from_millis(120));
    // The Windows sensor worker starts asynchronously. Bound the wait for
    // systems without a CPU sensor, including one-shot diagnostics.
    #[cfg(windows)]
    for _ in 0..15 {
        if provider.sample().cpu_temp_c > 0.0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let sources = provider.probe_sources();
    let gpu_ok = sources.iter().any(|row| row.name == "GPU" && row.available);
    let fan_ok = sources
        .iter()
        .any(|row| row.name == "风扇" && row.available);

    println!("== G-Master metrics（真实系统指标）==");
    for row in &sources {
        println!(
            "  [{}] {:<8} {}",
            if row.available { "OK" } else { "--" },
            row.name,
            row.detail
        );
    }
    println!();

    for round in 0..watch {
        let sample = provider.sample();
        let gpu = if gpu_ok {
            format!("{:>3.0}% {:>4.1}C", sample.gpu_percent, sample.gpu_temp_c)
        } else {
            "  --     --".to_string()
        };
        let fan = if fan_ok {
            format!("{:>4} RPM", sample.fan_rpm)
        } else {
            "  --".to_string()
        };
        let cpu_temp = if sample.cpu_temp_c > 0.0 {
            format!("{:>4.1}C", sample.cpu_temp_c)
        } else {
            "   --".to_string()
        };
        println!(
            "  [{}/{}] CPU {:>3.0}% {} | GPU {} | MEM {:.1}/{:.0} GiB | FAN {} | NET ↓{:.1} ↑{:.1} Mbps | UP {}",
            round + 1,
            watch,
            sample.cpu_percent,
            cpu_temp,
            gpu,
            sample.mem_used_gib,
            sample.mem_total_gib,
            fan,
            sample.net_down_mbps,
            sample.net_up_mbps,
            gm_render::format_duration(sample.uptime_secs)
        );
        if round + 1 < watch {
            std::thread::sleep(Duration::from_millis(interval_ms));
        }
    }
    Ok(())
}
