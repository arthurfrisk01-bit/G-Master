//! 传输层抽象。
//!
//! 核心逻辑只认这个 trait，不认 WinUSB / libusb / hidraw。换平台或换后端
//! （比如某些屏幕是 HID 而不是 vendor bulk）时只加一个实现，不动协议层。

use std::time::Duration;

use crate::error::{Error, Result};

/// 设备身份。`serial` 用于区分同型号的多台设备（一台机器上两个水冷）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    pub vid: u16,
    pub pid: u16,
    pub serial: Option<String>,
    pub product: Option<String>,
    pub manufacturer: Option<String>,
}

impl Identity {
    pub fn matches(&self, vid: u16, pid: u16) -> bool {
        self.vid == vid && self.pid == pid
    }
}

/// 一次 control 传输的请求头（对应 USB 的 setup packet 字段）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlRequest {
    pub request_type: u8,
    pub request: u8,
    pub value: u16,
    pub index: u16,
}

/// 超时配置。屏幕驱动对延迟敏感，默认给得比较紧。
#[derive(Clone, Copy, Debug)]
pub struct Timeouts {
    pub bulk: Duration,
    pub control: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            bulk: Duration::from_millis(500),
            control: Duration::from_millis(500),
        }
    }
}

/// 一条已打开的设备通道。
///
/// 实现方负责端点号语义，调用方从 [`crate::profile::Profile`] 取端点。
pub trait Transport: Send {
    fn identity(&self) -> &Identity;

    fn write_bulk(&mut self, endpoint: u8, data: &[u8], timeout: Duration) -> Result<usize>;

    fn read_bulk(&mut self, endpoint: u8, buf: &mut [u8], timeout: Duration) -> Result<usize>;

    fn control_in(
        &mut self,
        request: ControlRequest,
        buf: &mut [u8],
        timeout: Duration,
    ) -> Result<usize>;

    /// 默认不支持；需要 control 写入的设备自行覆盖。
    fn control_out(
        &mut self,
        _request: ControlRequest,
        _data: &[u8],
        _timeout: Duration,
    ) -> Result<usize> {
        Err(Error::Unsupported("control_out"))
    }

    /// 把整块数据写完（可能拆成多次 bulk 写）。默认实现按协议上限分片。
    fn write_all(&mut self, endpoint: u8, data: &[u8], timeout: Duration) -> Result<usize> {
        const SLICE: usize = 16 * 1024;
        let mut written = 0;
        for part in data.chunks(SLICE) {
            written += self.write_bulk(endpoint, part, timeout)?;
        }
        Ok(written)
    }
}
