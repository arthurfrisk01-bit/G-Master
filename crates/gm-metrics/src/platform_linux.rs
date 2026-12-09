//! Linux sensor access: `/proc` counters plus `/sys/class/hwmon` and
//! `/sys/class/thermal`.
//!
//! Every reader returns `Option` and never panics on a missing file: sensor
//! availability differs wildly between a laptop, a headless server and a VM,
//! and the render loop has to keep running either way.

use std::fs;
use std::path::{Path, PathBuf};

use crate::parse::{self, CpuTimes};

pub struct Platform {
    hwmon: PathBuf,
    thermal: PathBuf,
    proc: PathBuf,
}

impl Default for Platform {
    fn default() -> Self {
        Self::new()
    }
}

impl Platform {
    pub fn new() -> Self {
        Self {
            hwmon: PathBuf::from("/sys/class/hwmon"),
            thermal: PathBuf::from("/sys/class/thermal"),
            proc: PathBuf::from("/proc"),
        }
    }

    pub fn cpu_times(&self) -> Option<CpuTimes> {
        let stat = fs::read_to_string(self.proc.join("stat")).ok()?;
        parse::cpu_times(&stat)
    }

    pub fn memory_gib(&self) -> Option<(f32, f32)> {
        let meminfo = fs::read_to_string(self.proc.join("meminfo")).ok()?;
        parse::memory_gib(&meminfo)
    }

    pub fn net_totals(&self) -> Option<(u64, u64)> {
        let dev = fs::read_to_string(self.proc.join("net/dev")).ok()?;
        Some(parse::net_totals(&dev))
    }

    pub fn uptime_secs(&self) -> Option<u64> {
        let uptime = fs::read_to_string(self.proc.join("uptime")).ok()?;
        parse::uptime_secs(&uptime)
    }

    /// CPU package temperature in °C, with a human-readable source.
    pub fn cpu_temp(&self) -> Option<(f32, String)> {
        let chips = hwmon_chips(&self.hwmon);
        for wanted in [
            "coretemp",
            "k10temp",
            "zenpower",
            "cpu_thermal",
            "soc_thermal",
            "acpitz",
        ] {
            let Some((name, dir)) = chips.iter().find(|(name, _)| name == wanted) else {
                continue;
            };
            let readings = read_temperatures(dir);
            let Some((label, value)) = parse::pick_cpu_temp_reading(&readings) else {
                continue;
            };
            return Some((*value, format!("{name} · {label}")));
        }

        // Fall back to thermal zones on hosts without a hwmon driver for the CPU.
        let mut zones: Vec<PathBuf> = fs::read_dir(&self.thermal)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .collect();
        zones.sort();
        for zone in zones {
            let kind = fs::read_to_string(zone.join("type"))
                .ok()
                .map(|value| value.trim().to_ascii_lowercase())
                .unwrap_or_default();
            if !matches!(
                kind.as_str(),
                "x86_pkg_temp" | "cpu-thermal" | "cpu_thermal" | "soc_thermal" | "acpitz"
            ) {
                continue;
            }
            let Ok(raw) = fs::read_to_string(zone.join("temp")) else {
                continue;
            };
            if let Some(value) = parse::millidegrees(&raw) {
                return Some((value, format!("thermal zone · {kind}")));
            }
        }
        None
    }

    /// Fan tachometer in RPM, with a human-readable source.
    pub fn fan_rpm(&self) -> Option<(u32, String)> {
        let mut readings: Vec<(String, u32)> = Vec::new();
        for (chip, dir) in hwmon_chips(&self.hwmon) {
            for (label, rpm) in read_fans(&dir) {
                readings.push((format!("{chip} · {label}"), rpm));
            }
        }
        let rpm = parse::pick_fan_rpm(&readings)?;
        let source = readings
            .iter()
            .find(|(_, value)| *value == rpm)
            .map(|(label, _)| label.clone())
            .unwrap_or_else(|| "hwmon".to_string());
        Some((rpm, source))
    }

    /// One row per metric source for the `cooler metrics` diagnostic.
    pub fn probe(&self) -> Vec<(&'static str, Option<String>)> {
        vec![
            (
                "CPU 占用",
                self.cpu_times().map(|_| "/proc/stat 聚合".to_string()),
            ),
            (
                "CPU 温度",
                self.cpu_temp()
                    .map(|(celsius, source)| format!("{source} · {celsius:.1} C")),
            ),
            (
                "内存",
                self.memory_gib()
                    .map(|(used, total)| format!("{used:.1} / {total:.1} GiB（/proc/meminfo）")),
            ),
            (
                "风扇",
                self.fan_rpm()
                    .map(|(rpm, source)| format!("{source} · {rpm} RPM")),
            ),
            (
                "网络",
                self.net_totals()
                    .map(|(rx, tx)| format!("rx {rx} / tx {tx} 字节（/proc/net/dev）")),
            ),
            (
                "运行时长",
                self.uptime_secs().map(gm_render::format_duration),
            ),
        ]
    }
}

fn hwmon_chips(root: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    dirs.sort();
    dirs.into_iter()
        .filter(|dir| dir.is_dir())
        .map(|dir| {
            let name = fs::read_to_string(dir.join("name"))
                .map(|value| value.trim().to_string())
                .unwrap_or_else(|_| "hwmon".to_string());
            (name, dir)
        })
        .collect()
}

/// Read `temp*_input` files, using `temp*_label` when the driver provides one.
fn read_temperatures(dir: &Path) -> Vec<(String, f32)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut readings = Vec::new();
    for entry in entries.flatten() {
        let file = entry.file_name().to_string_lossy().to_string();
        let Some(stem) = file.strip_suffix("_input") else {
            continue;
        };
        if !stem.starts_with("temp") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(entry.path()) else {
            continue;
        };
        let Some(celsius) = parse::millidegrees(&raw) else {
            continue;
        };
        let label = fs::read_to_string(dir.join(format!("{stem}_label")))
            .map(|value| value.trim().to_string())
            .ok()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| stem.to_string());
        readings.push((label, celsius));
    }
    readings.sort_by(|a, b| a.0.cmp(&b.0));
    readings
}

fn read_fans(dir: &Path) -> Vec<(String, u32)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut readings = Vec::new();
    for entry in entries.flatten() {
        let file = entry.file_name().to_string_lossy().to_string();
        let Some(stem) = file.strip_suffix("_input") else {
            continue;
        };
        if !stem.starts_with("fan") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(entry.path()) else {
            continue;
        };
        let Ok(rpm) = raw.trim().parse::<u32>() else {
            continue;
        };
        let label = fs::read_to_string(dir.join(format!("{stem}_label")))
            .map(|value| value.trim().to_string())
            .ok()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| stem.to_string());
        readings.push((label, rpm));
    }
    readings.sort_by(|a, b| a.0.cmp(&b.0));
    readings
}
