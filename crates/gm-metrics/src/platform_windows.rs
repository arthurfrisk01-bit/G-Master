//! Windows sensor access.
//!
//! Same contract as the Linux backend: every reader returns `Option`, never
//! panics, and reports "unavailable" instead of inventing a number.
//!
//! What is implemented here uses only stable, privilege-free Win32 calls:
//!
//! | 指标 | 来源 |
//! |---|---|
//! | CPU 占用 | `GetSystemTimes` (idle / kernel / user deltas) |
//! | 内存 | `GlobalMemoryStatusEx` |
//! | 运行时长 | `GetTickCount64` |
//!
//! Temperatures and fan speeds still need vendor APIs, LibreHardwareMonitor or
//! WMI (`MSAcpi_ThermalZoneTemperature` is missing on most desktops), so they
//! stay unavailable and the UI keeps showing them as "no sensor" rather than a
//! made-up value.

use crate::parse::CpuTimes;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct FileTime {
    low: u32,
    high: u32,
}

impl FileTime {
    fn as_u64(self) -> u64 {
        ((self.high as u64) << 32) | self.low as u64
    }
}

#[repr(C)]
struct MemoryStatusEx {
    length: u32,
    memory_load: u32,
    total_phys: u64,
    avail_phys: u64,
    total_page_file: u64,
    avail_page_file: u64,
    total_virtual: u64,
    avail_virtual: u64,
    avail_extended_virtual: u64,
}

extern "system" {
    fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
    fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
    fn GetTickCount64() -> u64;
}

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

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

    /// Aggregate CPU time counters.
    ///
    /// `GetSystemTimes` reports kernel time *including* idle time, so the total
    /// is `kernel + user` and idle is subtracted inside [`CpuTimes`] consumers
    /// exactly like the Linux aggregate line.
    pub fn cpu_times(&self) -> Option<CpuTimes> {
        let mut idle = FileTime::default();
        let mut kernel = FileTime::default();
        let mut user = FileTime::default();
        let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
        if ok == 0 {
            return None;
        }
        let idle = idle.as_u64();
        let total = kernel.as_u64().checked_add(user.as_u64())?;
        Some(CpuTimes { idle, total })
    }

    /// `(used_gib, total_gib)`, matching what Task Manager calls "in use".
    pub fn memory_gib(&self) -> Option<(f32, f32)> {
        let mut status = MemoryStatusEx {
            length: std::mem::size_of::<MemoryStatusEx>() as u32,
            memory_load: 0,
            total_phys: 0,
            avail_phys: 0,
            total_page_file: 0,
            avail_page_file: 0,
            total_virtual: 0,
            avail_virtual: 0,
            avail_extended_virtual: 0,
        };
        let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
        if ok == 0 || status.total_phys == 0 {
            return None;
        }
        let total = status.total_phys as f64 / GIB;
        let avail = status.avail_phys as f64 / GIB;
        let used = (total - avail).max(0.0);
        Some((used as f32, total as f32))
    }

    /// Network totals are not collected yet; the dashboard shows 0 instead of a
    /// fabricated rate.
    pub fn net_totals(&self) -> Option<(u64, u64)> {
        use windows_sys::Win32::NetworkManagement::IpHelper::{
            FreeMibTable, GetIfTable2, MIB_IF_TABLE2,
        };

        // IF_TYPE_SOFTWARE_LOOPBACK / IfOperStatusUp from ipifcons.h / ifdef.h.
        const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
        const IF_OPER_STATUS_UP: i32 = 1;

        unsafe {
            let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
            if GetIfTable2(&mut table) != 0 || table.is_null() {
                return None;
            }

            let entries = (*table).NumEntries as usize;
            let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), entries);

            let mut rx: u64 = 0;
            let mut tx: u64 = 0;
            for row in rows {
                if row.Type == IF_TYPE_SOFTWARE_LOOPBACK || row.OperStatus != IF_OPER_STATUS_UP {
                    continue;
                }
                rx = rx.saturating_add(row.InOctets);
                tx = tx.saturating_add(row.OutOctets);
            }

            FreeMibTable(table as *const _);
            Some((rx, tx))
        }
    }

    pub fn uptime_secs(&self) -> Option<u64> {
        let millis = unsafe { GetTickCount64() };
        Some(millis / 1000)
    }

    /// No portable temperature source on Windows without vendor SDKs / LHM.
    pub fn cpu_temp(&self) -> Option<(f32, String)> {
        None
    }

    pub fn fan_rpm(&self) -> Option<(u32, String)> {
        None
    }

    pub fn probe(&self) -> Vec<(&'static str, Option<String>)> {
        let cpu = self.cpu_times().map(|_| "GetSystemTimes".to_string());
        let mem = self
            .memory_gib()
            .map(|(used, total)| format!("GlobalMemoryStatusEx（{used:.1}/{total:.1} GiB）"));
        let uptime = self
            .uptime_secs()
            .map(|secs| format!("GetTickCount64（{} 小时）", secs / 3600));
        // Network totals: summed over non-loopback, up interfaces.
        let net = self
            .net_totals()
            .map(|_| "GetIfTable2（活动接口累计字节）".to_string());
        vec![
            ("CPU 占用", cpu),
            ("CPU 温度", None),
            ("内存", mem),
            ("风扇", None),
            ("网络", net),
            ("运行时长", uptime),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_times_advance() {
        let first = Platform::new().cpu_times().expect("GetSystemTimes");
        std::thread::sleep(std::time::Duration::from_millis(50));
        let second = Platform::new().cpu_times().expect("GetSystemTimes");
        assert!(second.total >= first.total);
        assert!(second.idle >= first.idle);
    }

    #[test]
    fn memory_is_sane() {
        let (used, total) = Platform::new().memory_gib().expect("GlobalMemoryStatusEx");
        assert!(total > 0.0);
        assert!(used <= total + 0.01);
    }

    #[test]
    fn uptime_is_nonzero() {
        assert!(Platform::new().uptime_secs().unwrap_or(0) > 0);
    }
}
