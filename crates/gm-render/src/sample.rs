//! One sampled snapshot of everything a scene may display.
//!
//! The struct is deliberately flat and plain: providers fill it, widgets read
//! it, and nothing in between needs a dynamic map. [`SampleSource`] is the one
//! trait in the middle — the render loop only needs "give me the next sample",
//! so the demo provider and a real OS metrics provider are interchangeable.

/// Anything the runtime can render from.
///
/// `&mut self` because real providers keep counters (CPU jiffies, network
/// bytes, history buffers) between readings; the demo provider ignores it.
/// Implementations must not block for long: this is called from the frame loop.
pub trait SampleSource {
    /// Take the next reading. Called once per rendered frame.
    fn sample(&mut self) -> Sample;
}

#[derive(Clone, Debug, Default)]
pub struct Sample {
    pub cpu_percent: f32,
    pub cpu_temp_c: f32,
    pub gpu_percent: f32,
    pub gpu_temp_c: f32,
    pub mem_used_gib: f32,
    pub mem_total_gib: f32,
    pub fan_rpm: u32,
    pub net_down_mbps: f32,
    pub net_up_mbps: f32,
    /// Seconds since the host started, shown as uptime.
    pub uptime_secs: u64,
    /// Unix seconds used by the clock scene. Providers decide the timezone:
    /// the demo provider uses UTC, a real provider can pass local time.
    pub wall_secs: u64,
    /// Oldest-first ring buffers, one value per sampling interval.
    pub cpu_history: Vec<f32>,
    pub gpu_history: Vec<f32>,
    pub net_history: Vec<f32>,
}

impl Sample {
    pub fn cpu_average(&self) -> f32 {
        average(&self.cpu_history).unwrap_or(self.cpu_percent)
    }

    pub fn mem_fraction(&self) -> f32 {
        if self.mem_total_gib <= 0.0 {
            return 0.0;
        }
        (self.mem_used_gib / self.mem_total_gib).clamp(0.0, 1.0)
    }
}

fn average(values: &[f32]) -> Option<f32> {
    if values.is_empty() {
        return None;
    }
    Some(values.iter().sum::<f32>() / values.len() as f32)
}

/// `H:MM:SS`, clamped to a day so a broken `Instant` cannot render a wall of
/// digits into a fixed-width panel.
pub fn format_duration(total_secs: u64) -> String {
    let secs = total_secs % 86_400;
    format!(
        "{:02}:{:02}:{:02}",
        secs / 3600,
        (secs / 60) % 60,
        secs % 60
    )
}

/// Fixed wall clock used by `sample_at`: 2026-12-04T21:47:00Z.
pub const DEMO_WALL_SECS: u64 = 1_796_420_820;

/// Seconds since the Unix epoch, clamped to zero for clocks before 1970.
pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// A deterministic demo provider: sine waves dressed up as a workstation.
///
/// `sample_at` is a pure function of `t`, so previews, golden tests and the
/// mock runtime all render the exact same frame for the same timestamp.
/// `sample` uses the real UTC wall clock, which is what the Studio preview and
/// the runtime want; `sample_at` pins it to [`DEMO_WALL_SECS`] for tests.
pub struct DemoProvider {
    start: std::time::Instant,
}

impl Default for DemoProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl DemoProvider {
    pub fn new() -> Self {
        Self {
            start: std::time::Instant::now(),
        }
    }

    pub fn sample(&mut self) -> Sample {
        self.sample_with_wall(self.start.elapsed().as_secs_f32(), unix_now())
    }

    pub fn sample_at(&self, t: f32) -> Sample {
        self.sample_with_wall(t, DEMO_WALL_SECS + t as u64)
    }

    /// Deterministic metrics at `t` plus an explicit wall clock. The runtime
    /// uses this so the clock keeps ticking while the panels stay reproducible.
    pub fn sample_with_wall(&self, t: f32, wall_secs: u64) -> Sample {
        let cpu = cpu_curve(t);
        let gpu = (28.0 + 22.0 * (t * 0.23 + 2.1).sin() + 8.0 * (t * 1.1).sin()).clamp(2.0, 99.0);
        let cpu_temp = (44.0 + cpu * 0.36 + 2.0 * (t * 0.17).sin()).clamp(30.0, 95.0);
        let gpu_temp = (38.0 + gpu * 0.42 + 1.5 * (t * 0.11).sin()).clamp(28.0, 95.0);
        let mem_used = 12.6 + 2.4 * (t * 0.05).sin() + 0.7 * (t * 0.31).sin();
        let net_down = (18.0 + 14.0 * (t * 0.4 + 1.0).sin().abs()).clamp(0.0, 100.0);
        let net_up = (5.0 + 4.0 * (t * 0.33).cos().abs()).clamp(0.0, 100.0);

        Sample {
            cpu_percent: cpu,
            cpu_temp_c: cpu_temp,
            gpu_percent: gpu,
            gpu_temp_c: gpu_temp,
            mem_used_gib: mem_used,
            mem_total_gib: 32.0,
            fan_rpm: (900.0 + cpu * 8.5) as u32,
            net_down_mbps: net_down,
            net_up_mbps: net_up,
            uptime_secs: 7_200 + t as u64,
            wall_secs,
            cpu_history: history(48, t, 0.5, cpu_curve),
            gpu_history: history(48, t, 0.5, |at| {
                (28.0 + 22.0 * (at * 0.23 + 2.1).sin() + 8.0 * (at * 1.1).sin()).clamp(2.0, 99.0)
            }),
            net_history: history(48, t, 0.5, |at| {
                (18.0 + 14.0 * (at * 0.4 + 1.0).sin().abs()).clamp(0.0, 100.0)
            }),
        }
    }
}

impl SampleSource for DemoProvider {
    fn sample(&mut self) -> Sample {
        DemoProvider::sample(self)
    }
}

fn cpu_curve(t: f32) -> f32 {
    (38.0 + 17.0 * (t * 0.35).sin() + 7.0 * (t * 1.7 + 1.2).sin() + 4.0 * (t * 4.1).sin())
        .clamp(3.0, 97.0)
}

fn history(count: usize, now: f32, step: f32, source: impl Fn(f32) -> f32) -> Vec<f32> {
    (0..count)
        .map(|index| {
            let age = (count - 1 - index) as f32 * step;
            source(now - age)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_is_deterministic() {
        let provider = DemoProvider::new();
        let a = provider.sample_at(12.5);
        let b = provider.sample_at(12.5);
        assert_eq!(a.cpu_history, b.cpu_history);
        assert_eq!(a.cpu_percent, b.cpu_percent);
        assert_eq!(a.fan_rpm, b.fan_rpm);
    }

    #[test]
    fn demo_wall_clock_advances_with_time() {
        let provider = DemoProvider::new();
        let a = provider.sample_at(0.0);
        let b = provider.sample_at(2.5);
        assert_eq!(a.wall_secs, DEMO_WALL_SECS);
        assert_eq!(b.wall_secs, DEMO_WALL_SECS + 2);
        assert!(unix_now() > 1_700_000_000, "system clock looks unset");
    }

    #[test]
    fn demo_values_stay_in_documented_ranges() {
        let provider = DemoProvider::new();
        for step in 0..200 {
            let sample = provider.sample_at(step as f32 * 0.37);
            assert!((0.0..=100.0).contains(&sample.cpu_percent));
            assert!((0.0..=100.0).contains(&sample.cpu_temp_c));
            assert!((0.0..=100.0).contains(&sample.gpu_percent));
            assert!(sample.mem_used_gib < sample.mem_total_gib);
            assert_eq!(sample.cpu_history.len(), 48);
        }
    }

    #[test]
    fn duration_wraps_after_a_day() {
        assert_eq!(format_duration(0), "00:00:00");
        assert_eq!(format_duration(59), "00:00:59");
        assert_eq!(format_duration(3_600 + 61), "01:01:01");
        assert_eq!(format_duration(86_400 + 5), "00:00:05");
    }

    #[test]
    fn memory_fraction_is_clamped() {
        let mut sample = Sample::default();
        assert_eq!(sample.mem_fraction(), 0.0);
        sample.mem_total_gib = 32.0;
        sample.mem_used_gib = 48.0;
        assert_eq!(sample.mem_fraction(), 1.0);
    }
}
