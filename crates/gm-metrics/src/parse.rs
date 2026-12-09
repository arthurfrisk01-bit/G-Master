//! Pure parsing and arithmetic for the Linux metric sources.
//!
//! Nothing here touches the filesystem: the platform layer reads text, these
//! functions turn it into numbers, and the unit tests use small fixtures. That
//! separation is the only reason a `/proc`-based provider is testable at all.

/// Cumulative CPU jiffies from `/proc/stat`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuTimes {
    pub idle: u64,
    pub total: u64,
}

/// Parse the aggregate `cpu` line of `/proc/stat`.
///
/// Fields after the label are user, nice, system, idle, iowait, irq, softirq,
/// steal, guest, guest_nice. Guest time is already accounted inside user/nice,
/// so the total stops at `steal` to avoid double counting.
pub fn cpu_times(stat: &str) -> Option<CpuTimes> {
    let line = stat
        .lines()
        .find(|line| line.starts_with("cpu ") || *line == "cpu")?;
    let mut fields = line
        .split_whitespace()
        .skip(1)
        .map(|field| field.parse::<u64>());
    let user = fields.next()?.ok()?;
    let nice = fields.next()?.ok()?;
    let system = fields.next()?.ok()?;
    let idle = fields.next()?.ok()?;
    let iowait = fields.next().and_then(Result::ok).unwrap_or(0);
    let irq = fields.next().and_then(Result::ok).unwrap_or(0);
    let softirq = fields.next().and_then(Result::ok).unwrap_or(0);
    let steal = fields.next().and_then(Result::ok).unwrap_or(0);
    Some(CpuTimes {
        idle: idle + iowait,
        total: user + nice + system + idle + iowait + irq + softirq + steal,
    })
}

/// Busy share between two readings, clamped to `0..=100`.
///
/// Returns `None` when the counters did not advance (identical readings or a
/// reset after suspend), because a percentage needs a positive denominator.
pub fn cpu_percent(previous: CpuTimes, current: CpuTimes) -> Option<f32> {
    let total = current.total.checked_sub(previous.total)?;
    let idle = current.idle.checked_sub(previous.idle)?;
    if total == 0 {
        return None;
    }
    let busy = total.saturating_sub(idle);
    Some((busy as f32 / total as f32 * 100.0).clamp(0.0, 100.0))
}

/// `(used_gib, total_gib)` from `/proc/meminfo`.
///
/// "Used" is `MemTotal - MemAvailable`, the same number `free -h` shows: page
/// cache that can be reclaimed does not count as pressure.
pub fn memory_gib(meminfo: &str) -> Option<(f32, f32)> {
    let mut total_kib = None;
    let mut available_kib = None;
    for line in meminfo.lines() {
        let (key, rest) = line.split_once(':')?;
        let value = rest.split_whitespace().next()?.parse::<u64>().ok()?;
        match key {
            "MemTotal" => total_kib = Some(value),
            "MemAvailable" => available_kib = Some(value),
            _ => {}
        }
    }
    let total = total_kib?;
    let available = available_kib?;
    if total == 0 {
        return None;
    }
    let used = total.saturating_sub(available);
    Some((kib_to_gib(used), kib_to_gib(total)))
}

fn kib_to_gib(kib: u64) -> f32 {
    kib as f32 / 1_048_576.0
}

/// `(rx_bytes, tx_bytes)` summed over every non-loopback interface.
pub fn net_totals(net_dev: &str) -> (u64, u64) {
    let mut rx = 0u64;
    let mut tx = 0u64;
    for line in net_dev.lines() {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() || name == "lo" || name == "Inter-|" || name == "face" {
            continue;
        }
        let mut fields = rest.split_whitespace();
        let Some(rx_bytes) = fields.next().and_then(|v| v.parse::<u64>().ok()) else {
            continue;
        };
        // rx: bytes packets errs drop fifo frame compressed multicast
        let tx_bytes = fields.nth(7).and_then(|v| v.parse::<u64>().ok());
        rx = rx.saturating_add(rx_bytes);
        tx = tx.saturating_add(tx_bytes.unwrap_or(0));
    }
    (rx, tx)
}

/// Mbit/s for a byte counter delta over `seconds`.
pub fn mbps(delta_bytes: u64, seconds: f32) -> f32 {
    if seconds <= 0.0 {
        return 0.0;
    }
    (delta_bytes as f64 * 8.0 / seconds as f64 / 1_000_000.0) as f32
}

/// Seconds since boot from `/proc/uptime`.
pub fn uptime_secs(uptime: &str) -> Option<u64> {
    let first = uptime.split_whitespace().next()?;
    first.parse::<f64>().ok().map(|secs| secs.max(0.0) as u64)
}

/// `(utilization_percent, temperature_c)` from one nvidia-smi CSV line.
pub fn nvidia_smi(out: &str) -> Option<(f32, f32)> {
    let line = out.lines().find(|line| !line.trim().is_empty())?;
    let mut fields = line.split(',').map(|field| {
        field
            .trim()
            .trim_end_matches('%')
            .trim()
            .parse::<f32>()
            .ok()
    });
    let usage = fields.next()??.clamp(0.0, 100.0);
    let temp = fields.next()??;
    Some((usage, temp))
}

/// `"58000"` (millidegrees) → `58.0`.
pub fn millidegrees(raw: &str) -> Option<f32> {
    raw.trim().parse::<f32>().ok().map(|value| value / 1000.0)
}

/// Pick the CPU package temperature out of one hwmon chip's sensors.
///
/// Package-level labels are preferred over per-core ones: coretemp exposes
/// "Package id 0" plus one reading per core, k10temp exposes "Tctl".
pub fn pick_cpu_temp(readings: &[(String, f32)]) -> Option<f32> {
    pick_cpu_temp_reading(readings).map(|(_, value)| *value)
}

/// Same choice as [`pick_cpu_temp`], but keeps the label so diagnostics can say
/// "coretemp · Package id 0" instead of guessing from the value.
pub fn pick_cpu_temp_reading(readings: &[(String, f32)]) -> Option<&(String, f32)> {
    const PREFERRED: [&str; 7] = [
        "package id 0",
        "tctl",
        "tdie",
        "cpu",
        "physical id 0",
        "core 0",
        "coretemp",
    ];
    for wanted in PREFERRED {
        if let Some(reading) = readings
            .iter()
            .find(|(label, _)| label.eq_ignore_ascii_case(wanted))
        {
            return Some(reading);
        }
    }
    readings
        .iter()
        .filter(|(_, value)| *value > 0.0)
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

/// Pick a fan speed: a fan labelled "cpu" wins, otherwise the first spinning
/// fan. `None` means the host exposes no fan tachometer at all.
pub fn pick_fan_rpm(readings: &[(String, u32)]) -> Option<u32> {
    if let Some((_, rpm)) = readings
        .iter()
        .find(|(label, _)| label.to_ascii_lowercase().contains("cpu"))
    {
        return Some(*rpm);
    }
    readings.iter().map(|(_, rpm)| *rpm).find(|rpm| *rpm > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAT_A: &str = "cpu  100 0 100 800 0 0 0 0 0 0\ncpu0 50 0 50 400 0 0 0 0 0 0\n";
    const STAT_B: &str = "cpu  200 0 200 1000 0 0 0 0 0 0\ncpu0 100 0 100 500 0 0 0 0 0 0\n";

    #[test]
    fn parses_aggregate_cpu_line() {
        let times = cpu_times(STAT_A).unwrap();
        assert_eq!(
            times,
            CpuTimes {
                idle: 800,
                total: 1000
            }
        );
    }

    #[test]
    fn computes_busy_percentage_from_deltas() {
        let a = cpu_times(STAT_A).unwrap();
        let b = cpu_times(STAT_B).unwrap();
        // total +400, idle +200 → 50% busy
        assert_eq!(cpu_percent(a, b), Some(50.0));
    }

    #[test]
    fn cpu_percentage_handles_identical_and_reset_counters() {
        let a = cpu_times(STAT_A).unwrap();
        assert_eq!(cpu_percent(a, a), None);
        let reset = CpuTimes {
            idle: 10,
            total: 20,
        };
        assert_eq!(cpu_percent(a, reset), None);
    }

    #[test]
    fn computes_memory_used_from_mem_available() {
        let meminfo =
            "MemTotal:       33554432 kB\nMemFree:  1048576 kB\nMemAvailable:   16777216 kB\n";
        let (used, total) = memory_gib(meminfo).unwrap();
        assert_eq!(used, 16.0);
        assert_eq!(total, 32.0);
    }

    #[test]
    fn memory_rejects_a_zero_total() {
        assert!(memory_gib("MemTotal: 0 kB\nMemAvailable: 0 kB\n").is_none());
    }

    #[test]
    fn sums_network_interfaces_but_skips_loopback() {
        let net_dev = "\
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets
    lo: 999 0 0 0 0 0 0 0 999 0 0 0 0 0 0 0
  eth0: 1000000 10 0 0 0 0 0 0 500000 5 0 0 0 0 0 0
 wlan0: 250000 2 0 0 0 0 0 0 100000 1 0 0 0 0 0 0
";
        assert_eq!(net_totals(net_dev), (1_250_000, 600_000));
    }

    #[test]
    fn converts_byte_deltas_to_megabits_per_second() {
        assert!((mbps(2_000_000, 2.0) - 8.0).abs() < 1e-5);
        assert_eq!(mbps(1000, 0.0), 0.0);
    }

    #[test]
    fn parses_uptime() {
        assert_eq!(uptime_secs("12345.67 98765.43\n"), Some(12345));
        assert_eq!(uptime_secs("not a number"), None);
    }

    #[test]
    fn parses_nvidia_smi_csv() {
        assert_eq!(nvidia_smi("45, 62\n"), Some((45.0, 62.0)));
        assert_eq!(nvidia_smi("45 %, 62\n"), Some((45.0, 62.0)));
        assert_eq!(nvidia_smi("\n"), None);
        assert_eq!(nvidia_smi("garbage"), None);
    }

    #[test]
    fn converts_millidegrees() {
        assert_eq!(millidegrees("58000"), Some(58.0));
        assert_eq!(millidegrees(" 27800\n"), Some(27.8));
        assert_eq!(millidegrees("x"), None);
    }

    #[test]
    fn prefers_package_temperature_over_cores() {
        let readings = vec![
            ("Core 0".to_string(), 71.0),
            ("Package id 0".to_string(), 64.0),
            ("Core 1".to_string(), 69.0),
        ];
        assert_eq!(pick_cpu_temp(&readings), Some(64.0));
    }

    #[test]
    fn falls_back_to_the_hottest_sensor() {
        let readings = vec![
            ("Sensor 1".to_string(), 41.0),
            ("Sensor 2".to_string(), 55.0),
        ];
        assert_eq!(pick_cpu_temp(&readings), Some(55.0));
        assert_eq!(pick_cpu_temp(&[]), None);
    }

    #[test]
    fn fan_prefers_a_cpu_label_then_any_spinning_fan() {
        let labeled = vec![("fan1".to_string(), 800), ("CPU Fan".to_string(), 1200)];
        assert_eq!(pick_fan_rpm(&labeled), Some(1200));
        let unlabeled = vec![("fan1".to_string(), 0), ("fan2".to_string(), 950)];
        assert_eq!(pick_fan_rpm(&unlabeled), Some(950));
        assert_eq!(pick_fan_rpm(&[]), None);
    }
}
