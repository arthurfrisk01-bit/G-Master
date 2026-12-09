//! # gm-usb
//!
//! 平台侧的 USB **枚举**：列出本机 USB 设备，供宿主生成 `DeviceDescriptor`
//! 去让驱动注册表认领。
//!
//! 刻意只做这一件事：
//! - 不打开设备、不声明接口、不收发字节——那是驱动插件自己的事
//!   （插件按描述符自己打开设备，宿主不代持句柄，见 ADR 0012）；
//! - 不认识任何一款产品：没有型号表、没有端点、没有默认 VID/PID。
//!
//! 后端是 nusb（纯 Rust；Windows 上走 WinUSB/SetupAPI，Linux 上读 sysfs），
//! 枚举不需要设备权限。

use nusb::MaybeFuture;

/// 不打开设备就能拿到的信息。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UsbDevice {
    pub vid: u16,
    pub pid: u16,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub serial: Option<String>,
    /// 总线标识（平台相关的字符串）。
    pub bus: String,
    /// 端口链，例如 `1.4.2`。
    pub ports: String,
    /// 协商速率，例如 `480M`；未知为 `?`。
    pub speed: &'static str,
}

/// 枚举失败（例如容器里没有 sysfs、权限不足）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "USB 枚举失败: {}", self.0)
    }
}

impl std::error::Error for Error {}

fn speed_name(speed: Option<nusb::Speed>) -> &'static str {
    match speed {
        Some(nusb::Speed::Low) => "1.5M",
        Some(nusb::Speed::Full) => "12M",
        Some(nusb::Speed::High) => "480M",
        Some(nusb::Speed::Super) => "5G",
        Some(nusb::Speed::SuperPlus) => "10G+",
        _ => "?",
    }
}

/// 枚举所有 USB 设备（不打开，不需要权限），按 VID/PID 排序。
pub fn list() -> Result<Vec<UsbDevice>, Error> {
    let devices = nusb::list_devices()
        .wait()
        .map_err(|e| Error(e.to_string()))?;
    let mut out: Vec<UsbDevice> = devices
        .map(|info| UsbDevice {
            vid: info.vendor_id(),
            pid: info.product_id(),
            manufacturer: info.manufacturer_string().map(str::to_owned),
            product: info.product_string().map(str::to_owned),
            serial: info.serial_number().map(str::to_owned),
            bus: info.bus_id().to_string(),
            ports: info
                .port_chain()
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join("."),
            speed: speed_name(info.speed()),
        })
        .collect();
    out.sort_by_key(|d| (d.vid, d.pid));
    Ok(out)
}

/// 本构建是否带 USB 枚举后端。目前恒为 true；保留为函数，
/// 便于以后在没有 USB 的平台/构建上关掉它而不改调用方。
pub fn backend_available() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_names_are_stable() {
        assert_eq!(speed_name(Some(nusb::Speed::High)), "480M");
        assert_eq!(speed_name(None), "?");
    }

    #[test]
    fn listing_never_panics() {
        // CI 容器里可能没有 USB 总线；成功或返回 Error 都可以，但不能 panic，
        // 且结果必须有序。
        if let Ok(devices) = list() {
            assert!(devices
                .windows(2)
                .all(|w| (w[0].vid, w[0].pid) <= (w[1].vid, w[1].pid)));
        }
    }
}
