//! Placeholder platform for non-Linux builds.
//!
//! The provider API is portable, but the actual collectors are Linux-only for
//! now. Windows needs PDH / WMI (CPU, memory, network) and vendor APIs or
//! LibreHardwareMonitor for temperatures and fans; until that backend exists,
//! the runtime refuses `--real` instead of rendering made-up numbers.

use crate::parse::CpuTimes;

pub struct Platform;

impl Default for Platform {
    fn default() -> Self {
        Self::new()
    }
}

impl Platform {
    pub fn new() -> Self {
        Self
    }

    pub fn cpu_times(&self) -> Option<CpuTimes> {
        None
    }

    pub fn memory_gib(&self) -> Option<(f32, f32)> {
        None
    }

    pub fn net_totals(&self) -> Option<(u64, u64)> {
        None
    }

    pub fn uptime_secs(&self) -> Option<u64> {
        None
    }

    pub fn cpu_temp(&self) -> Option<(f32, String)> {
        None
    }

    pub fn fan_rpm(&self) -> Option<(u32, String)> {
        None
    }

    pub fn probe(&self) -> Vec<(&'static str, Option<String>)> {
        vec![
            ("CPU 占用", None),
            ("CPU 温度", None),
            ("内存", None),
            ("风扇", None),
            ("网络", None),
            ("运行时长", None),
        ]
    }
}
