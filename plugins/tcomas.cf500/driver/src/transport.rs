//! 图像通道的字节写入抽象。
//!
//! CF500 的图像接口是 HID，不是 USB bulk；平台侧只在 `hid` 模块里依赖
//! Windows API。测试与 `selftest` 用内存假设备实现同一个 trait。

use std::time::Duration;

use gm_core::error::Result;

/// 把一个 1025 字节 HID 图像报告写到设备。成功时返回实际写入的字节数。
pub trait ReportTransport: Send {
    fn write_report(&mut self, report: &[u8], timeout: Duration) -> Result<usize>;
}
