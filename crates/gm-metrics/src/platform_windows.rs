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
//! Optional WMI providers expose sensor readings. ACPI thermal zones are
//! deliberately excluded because they need not represent CPU temperature.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[path = "adl.rs"]
mod adl;
#[path = "sensor_feed.rs"]
mod sensor_feed;

#[derive(Clone, Copy, Default)]
struct Temperatures {
    cpu: Option<f32>,
    gpu: Option<f32>,
    usage: Option<f32>,
}

type Cache = Mutex<Option<(Instant, Temperatures)>>;

// Share one hidden process across providers. stdin EOF ends it with the host.
// Only fixed sensor categories and numeric readings cross the pipe.
const READ_SENSORS: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
while ($null -ne [Console]::ReadLine()) {
    $cpu = $gpu = $cores = $null
    foreach ($ns in 'root\LibreHardwareMonitor','root\OpenHardwareMonitor') {
        $rows = Get-CimInstance -Namespace $ns -ClassName Sensor -Filter "SensorType='Temperature'" -OperationTimeoutSec 2
        foreach ($r in $rows) {
            $v = $r.Value
            if ($null -eq $v -or $v -le 0 -or $v -gt 150) { continue }
            if ($r.Identifier -match '^/(intelcpu|amdcpu)/') {
                if ($r.Name -match 'Package|Tctl|Tdie') {
                    if ($v -gt $cpu) { $cpu = $v }
                } elseif ($r.Name -match '^CPU Core|^Core #|^CPU Cores') {
                    if ($v -gt $cores) { $cores = $v }
                }
            } elseif ($r.Identifier -match '^/gpu-' -and $r.Name -match '^GPU (Core|Temperature|Edge)$') {
                if ($v -gt $gpu) { $gpu = $v }
            }
        }
        if ($null -eq $cpu) { $cpu = $cores }
        if ($cpu -and $gpu) { break }
    }
    if (!$cpu) {
        $map = $view = $null
        try {
            $map = [IO.MemoryMappedFiles.MemoryMappedFile]::OpenExisting('Local\GMasterCpuV1',[IO.MemoryMappedFiles.MemoryMappedFileRights]::Read)
            $view = $map.CreateViewAccessor(0,16,[IO.MemoryMappedFiles.MemoryMappedFileAccess]::Read)
            $age = [DateTime]::UtcNow.Ticks - $view.ReadInt64(8)
            if ($age -ge 0 -and $age -lt 60000000) { $cpu = $view.ReadDouble(0) }
        } catch {} finally {
            if ($view) { $view.Dispose() }
            if ($map) { $map.Dispose() }
        }
    }
    [Console]::WriteLine(("{0}|{1}" -f $cpu,$gpu).Replace(',', '.'))
}
"#;

fn temperatures() -> Temperatures {
    static CACHE: OnceLock<Arc<Cache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        let readings = Arc::new(Mutex::new(None));
        let writer = Arc::clone(&readings);
        let _ = std::thread::Builder::new()
            .name("thermal-wmi".into())
            .spawn(move || loop {
                let _ = collect(&writer);
                std::thread::sleep(Duration::from_secs(20));
            });
        readings
    });
    cache
        .lock()
        .ok()
        .and_then(|entry| *entry)
        .filter(|(at, _)| at.elapsed() < Duration::from_secs(8))
        .map(|(_, values)| values)
        .unwrap_or_default()
}

fn collect(cache: &Cache) -> std::io::Result<()> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    let Some(root) = std::env::var_os("SystemRoot") else {
        return Ok(());
    };
    let exe =
        std::path::PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut child = Command::new(exe)
        .args(["-NoProfile", "-NonInteractive", "-Command", READ_SENSORS])
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    if let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) {
        let mut lines = BufReader::new(output).lines();
        while writeln!(input).is_ok() {
            let Some(Ok(line)) = lines.next() else { break };
            let Some((cpu, gpu)) = line.split_once('|') else {
                break;
            };
            let parse = |s: &str| s.parse::<f32>().ok().filter(|v| *v > 0.0 && *v <= 150.0);
            let values = Temperatures {
                cpu: parse(cpu),
                gpu: parse(gpu),
                usage: None,
            };
            if let Ok(mut entry) = cache.lock() {
                *entry = Some((Instant::now(), values));
            }
            let idle = values.cpu.is_none() && values.gpu.is_none();
            std::thread::sleep(Duration::from_secs(if idle { 5 } else { 2 }));
        }
    }
    drop(child.stdin.take());
    let _ = child.kill();
    let _ = child.wait();
    Ok(())
}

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
    fn FileTimeToLocalFileTime(utc: *const FileTime, local: *mut FileTime) -> i32;
}

/// The renderer expects the calendar fields to be encoded in wall_secs.
pub fn wall_time(now: u64) -> u64 {
    const EPOCH: u64 = 11_644_473_600;
    let ticks = (now + EPOCH) * 10_000_000;
    let utc = FileTime {
        low: ticks as u32,
        high: (ticks >> 32) as u32,
    };
    let mut local = FileTime { low: 0, high: 0 };
    // SAFETY: distinct live FILETIME buffers with the Win32 layout.
    if unsafe { FileTimeToLocalFileTime(&utc, &mut local) } == 0 {
        return now;
    }
    (local.as_u64() / 10_000_000).saturating_sub(EPOCH)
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

    pub fn gpu_readings(&self) -> Option<(f32, f32)> {
        self.gpu_source().map(|(readings, _)| readings)
    }

    pub fn gpu_source(&self) -> Option<((f32, f32), &'static str)> {
        if let Some(gpu) = adl::latest() {
            return Some((gpu, "ADL PMLog"));
        }
        let feed = sensor_feed::latest();
        feed.gpu
            .map(|t| ((feed.usage.unwrap_or_default(), t), "Local sensor feed"))
            .or_else(|| temperatures().gpu.map(|t| ((0.0, t), "WMI Sensor")))
    }

    pub fn cpu_temp(&self) -> Option<(f32, String)> {
        sensor_feed::latest()
            .cpu
            .map(|v| (v, "Local sensor feed".into()))
            .or_else(|| temperatures().cpu.map(|v| (v, "Windows / LHM".into())))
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
            ("CPU 温度", self.cpu_temp().map(|(_, source)| source)),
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
