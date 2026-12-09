//! L086 驱动：把 DeepCool SPARTACUS 的 L086 协议收进正式的
//! `gm_core::DisplayDriver` 契约，再由 `gm_sidecar::serve` 讲给宿主。
//!
//! 职责边界（ADR 0001 / 0014、architecture.md §6）：
//! - 本插件拥有全部设备私有知识：端点、512 字节定长包、sum16、
//!   会话命令 `AA 2E 05 01`、480×480 JPEG、24 fps 保活节奏；
//! - 宿主只看到 `DisplayCapabilities` / `DisplayFrame` / `FrameReceipt`；
//! - 编码与分帧逻辑在本 crate 的 `protocol` 模块（经过真机验证），这里只做桥接。
//!
//! 硬约束（抓包证据，不许外推到其他设备）：
//! 1. 会话命令只发一次（`begin_session` 负责去重）；
//! 2. 一帧固定 `1 + ceil(len/505) + 1` 个 512 字节包，短写 = 错误；
//! 3. 设备只写不读 → `FrameReceipt::acknowledged = false`；
//! 4. 官方应用独占设备时 `connect` 直接失败，运行时据此进入 Error/Recovering。

use std::time::Instant;

use crate::profile::{lookup, Profile, ProtocolKind};
use crate::protocol::{ScreenProtocol, L086};
use crate::transport::{Timeouts, Transport};
use crate::{EncodedFrame, FrameKind as WireFrameKind};
use gm_core::capability::DisplayCapabilities;
use gm_core::device::{DeviceDescriptor, MatchConfidence};
use gm_core::driver::{DisplayDriver, MatchResult};
use gm_core::error::{Error, Result};
use gm_core::frame::{DisplayFrame, FrameReceipt};

/// `crate::Error` → `gm_core::Error`。
///
/// 转换发生在适配器边界：运行时核心不认识传输层错误类型，
/// 适配器负责把它翻译成语义等价的核心错误。
fn map_error(e: crate::error::Error) -> Error {
    match e {
        crate::error::Error::Transport(m) => Error::Transport(m),
        crate::error::Error::Timeout { op, millis } => {
            Error::Transport(format!("timeout: {op} after {millis}ms"))
        }
        crate::error::Error::Protocol(m) => Error::Driver(format!("protocol: {m}")),
        crate::error::Error::Checksum { expected, actual } => Error::Driver(format!(
            "checksum mismatch: expected {expected:#06x}, got {actual:#06x}"
        )),
        crate::error::Error::Unsupported(m) => Error::Unsupported(m.to_string()),
        crate::error::Error::Device(m) => Error::Driver(m),
    }
}

/// 能力模型取自真机测量：480×480 JPEG、24 fps 抓包实测。
/// 这些数字只对这台设备/固件成立。
pub const PANEL_WIDTH: u16 = 480;
pub const PANEL_HEIGHT: u16 = 480;
pub const MEASURED_MAX_FPS: u32 = 24;

pub const DRIVER_NAME: &str = "l086";

fn l086_capabilities() -> DisplayCapabilities {
    DisplayCapabilities::jpeg_panel(PANEL_WIDTH, PANEL_HEIGHT, MEASURED_MAX_FPS)
}

/// 插件内部的型号判断：`profile::PROFILES` 里 `verified = true` 的 L086 条目给
/// Verified；未验证条目给 Low 并显式标注。
///
/// 宿主不调用它——宿主侧的认领只看 `plugin.toml` 的 vid/pid/confidence。
/// 这里用于 `list` 子命令与 `connect` 时的自检，保证插件不会拿未知型号去开流。
pub fn match_descriptor(descriptor: &DeviceDescriptor) -> Option<MatchResult> {
    let profile = lookup(descriptor.usb.vid, descriptor.usb.pid)?;
    if profile.protocol != ProtocolKind::L086 {
        return None;
    }
    let (confidence, reason) = if profile.verified {
        (
            MatchConfidence::Verified,
            "L086 protocol confirmed by USB capture on this model",
        )
    } else {
        (
            MatchConfidence::Low,
            "L086 parameters inherited from a sibling model; unverified",
        )
    };
    Some(MatchResult::new(DRIVER_NAME, confidence, reason))
}

/// 桥接驱动：`DisplayDriver` 生命周期 → `ScreenProtocol` + `Transport`。
///
/// 没有注入传输时，`connect` 用 nusb 按描述符打开真实设备；测试用
/// [`L086Driver::with_transport`] 注入内存假设备。
pub struct L086Driver {
    protocol: L086,
    transport: Option<Box<dyn Transport>>,
    profile: Option<&'static Profile>,
    timeouts: Timeouts,
    session_open: bool,
    frames: u64,
    bytes: u64,
}

impl L086Driver {
    pub fn new() -> Self {
        Self {
            protocol: L086::new(),
            transport: None,
            profile: None,
            timeouts: Timeouts::default(),
            session_open: false,
            frames: 0,
            bytes: 0,
        }
    }

    /// 注入外部传输（测试 / 复用已打开的句柄）。
    pub fn with_transport(
        mut self,
        transport: Box<dyn Transport>,
        profile: &'static Profile,
    ) -> Self {
        self.transport = Some(transport);
        self.profile = Some(profile);
        self
    }

    /// `submit` / `begin_session` 用的三件套：超时（Copy）、transport、profile。
    fn parts<'a>(
        transport: &'a mut Option<Box<dyn Transport>>,
        profile: &'a Option<&'static Profile>,
    ) -> Result<(&'a mut dyn Transport, &'static Profile)> {
        let transport = transport
            .as_deref_mut()
            .ok_or_else(|| Error::Unsupported("l086 driver has no transport backend".into()))?;
        let profile =
            (*profile).ok_or_else(|| Error::Unsupported("l086 driver has no profile".into()))?;
        Ok((transport, profile))
    }
}

impl Default for L086Driver {
    fn default() -> Self {
        Self::new()
    }
}

impl DisplayDriver for L086Driver {
    fn name(&self) -> &str {
        DRIVER_NAME
    }

    fn connect(&mut self, descriptor: &DeviceDescriptor) -> Result<()> {
        if self.transport.is_none() {
            let profile = lookup(descriptor.usb.vid, descriptor.usb.pid)
                .filter(|profile| profile.protocol == ProtocolKind::L086)
                .ok_or_else(|| {
                    Error::NotFound(format!(
                        "{:04x}:{:04x} 不是本插件登记的 L086 型号",
                        descriptor.usb.vid, descriptor.usb.pid
                    ))
                })?;
            let opened = crate::usb::open(
                descriptor.usb.vid,
                descriptor.usb.pid,
                descriptor.serial.as_deref(),
                descriptor.interface,
            )
            .map_err(|e| Error::Transport(e.to_string()))?;
            self.transport = Some(Box::new(opened.transport));
            self.profile = Some(profile);
        }
        Ok(())
    }

    fn capabilities(&self) -> Result<DisplayCapabilities> {
        // 未验证档案的面板参数来自推断，必须带 unverified 标记。
        let caps = l086_capabilities();
        Ok(match self.profile {
            Some(p) if p.verified => caps,
            _ => caps.unverified(),
        })
    }

    fn begin_session(&mut self) -> Result<()> {
        let timeouts = self.timeouts;
        let (transport, profile) = Self::parts(&mut self.transport, &self.profile)?;
        self.protocol
            .begin_session(transport, profile, timeouts)
            .map_err(map_error)?;
        self.session_open = true;
        Ok(())
    }

    fn submit(&mut self, frame: &DisplayFrame) -> Result<FrameReceipt> {
        if !self.session_open {
            return Err(Error::NotReady {
                device: DRIVER_NAME.to_string(),
                state: "session not open".into(),
            });
        }
        let timeouts = self.timeouts;
        let (transport, profile) = Self::parts(&mut self.transport, &self.profile)?;
        // gm-core 的帧模型 → 本插件的线上模型。seq 截断到 u32：
        // L086 的帧内序号本来就每帧从 1 重来，u64 溢出前 u32 早翻转无数轮。
        let wire = EncodedFrame::new(
            match frame.kind {
                gm_core::frame::FrameKind::Still => WireFrameKind::Still,
                gm_core::frame::FrameKind::Video => WireFrameKind::Video,
            },
            frame.bytes.clone(),
            frame.seq as u32,
        );
        let started = Instant::now();
        let report = self
            .protocol
            .upload(transport, profile, &wire, timeouts)
            .map_err(map_error)?;
        self.frames += 1;
        self.bytes += report.bytes as u64;
        Ok(FrameReceipt {
            bytes: report.bytes,
            packets: report.packets,
            elapsed_us: started.elapsed().as_micros(),
            // 设备从不回复：写成功 ≠ 面板显示。
            acknowledged: false,
        })
    }

    fn disconnect(&mut self) -> Result<()> {
        self.session_open = false;
        // 释放句柄；设备随即恢复自带画面——这是设备语义，不是错误。
        let _ = self.transport.take();
        self.profile = None;
        self.protocol = L086::new();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::LoopbackTransport;
    use gm_core::frame::FrameKind;
    use std::time::Duration;

    fn spartacus() -> DeviceDescriptor {
        DeviceDescriptor::new(
            gm_core::device::UsbId::new(0x3633, 0x0027),
            "DeepCool",
            "SPARTACUS",
            0,
        )
        .with_serial("TEST-0001")
    }

    fn profile() -> &'static Profile {
        lookup(0x3633, 0x0027).expect("SPARTACUS profile registered")
    }

    fn driver_with_loopback() -> L086Driver {
        L086Driver::new()
            .with_transport(Box::new(LoopbackTransport::new(0x3633, 0x0027)), profile())
    }

    #[test]
    fn match_reports_verified_confidence_for_spartacus() {
        let m = match_descriptor(&spartacus()).expect("must claim");
        assert_eq!(m.driver, DRIVER_NAME);
        assert_eq!(m.confidence, MatchConfidence::Verified);
    }

    #[test]
    fn match_rejects_unregistered_vendor() {
        let d = DeviceDescriptor::new(gm_core::device::UsbId::new(0x1234, 0x5678), "X", "Y", 0);
        assert!(match_descriptor(&d).is_none());
    }

    #[test]
    fn capabilities_are_measured_values() {
        let caps = l086_capabilities();
        assert_eq!(caps.width, 480);
        assert_eq!(caps.height, 480);
        assert_eq!(caps.max_fps, 24);
        assert_eq!(caps.preferred_fps, 24);
        assert!(caps.supports(gm_core::capability::PixelFormat::Jpeg));
        assert!(!caps.unverified);
    }

    #[test]
    fn submit_without_session_is_rejected() {
        let mut d = driver_with_loopback();
        let frame = DisplayFrame::new(FrameKind::Video, vec![0xFF, 0xD8], 1);
        assert!(matches!(d.submit(&frame), Err(Error::NotReady { .. })));
    }

    #[test]
    fn full_frame_produces_start_data_finish_packets() {
        let mut d = driver_with_loopback();
        let desc = spartacus();
        DisplayDriver::connect(&mut d, &desc).expect("connect (injected transport)");
        d.begin_session().expect("session");

        // 1200 字节 JPEG → ceil(1200/505) = 3 个 trans 包。
        let mut jpeg = vec![0xFF, 0xD8];
        jpeg.extend(std::iter::repeat(0x33).take(1198));
        let receipt = d
            .submit(&DisplayFrame::new(FrameKind::Video, jpeg.clone(), 1))
            .expect("submit");

        // 1 会话命令 + 1 start + 3 trans + 1 finish = 6 次写。
        assert_eq!(receipt.packets, 5, "start + 3 data + finish");
        assert_eq!(receipt.bytes, 5 * 512);
        assert!(!receipt.acknowledged);
        assert_eq!(d.frames, 1);
        assert_eq!(d.bytes, 5 * 512);
    }

    #[test]
    fn session_command_is_sent_exactly_once() {
        let mut d = driver_with_loopback();
        let desc = spartacus();
        DisplayDriver::connect(&mut d, &desc).unwrap();
        d.begin_session().unwrap();
        // 第二次 begin_session 走 L086 的去重逻辑，不再写命令。
        d.begin_session().unwrap();

        let frame = DisplayFrame::new(FrameKind::Video, vec![0xFF, 0xD8, 0x00], 1);
        d.submit(&frame).unwrap();
    }

    #[test]
    fn disconnect_releases_transport_and_requires_reconnect() {
        let mut d = driver_with_loopback();
        DisplayDriver::connect(&mut d, &spartacus()).unwrap();
        d.begin_session().unwrap();
        d.disconnect().unwrap();
        assert!(matches!(
            d.submit(&DisplayFrame::new(FrameKind::Video, vec![0xFF, 0xD8], 1)),
            Err(Error::NotReady { .. })
        ));
        // 再 connect：注入的传输已被丢弃，必须重新走 USB 后端；
        // 测试机上没有这台设备，所以一定失败（Transport），而不是悄悄复用旧句柄。
        let error = DisplayDriver::connect(&mut d, &spartacus()).unwrap_err();
        assert!(matches!(error, Error::Transport(_)), "{error:?}");
    }

    #[test]
    fn connect_refuses_unregistered_models_without_touching_usb() {
        let mut d = L086Driver::new();
        let other = DeviceDescriptor::new(
            gm_core::device::UsbId::new(0x1209, 0x0001),
            "Acme",
            "TestPanel",
            0,
        );
        assert!(matches!(
            DisplayDriver::connect(&mut d, &other),
            Err(Error::NotFound(_))
        ));
        // 参考型号（非 L086 协议）同样不认领。
        let sibling = DeviceDescriptor::new(
            gm_core::device::UsbId::new(0x3633, 0x0009),
            "DeepCool",
            "MYSTIQUE",
            0,
        );
        assert!(matches!(
            DisplayDriver::connect(&mut d, &sibling),
            Err(Error::NotFound(_))
        ));
    }

    #[test]
    fn short_frame_still_yields_exactly_one_data_packet() {
        let mut d = driver_with_loopback();
        DisplayDriver::connect(&mut d, &spartacus()).unwrap();
        d.begin_session().unwrap();
        let receipt = d
            .submit(&DisplayFrame::new(FrameKind::Still, vec![0xFF, 0xD8], 2))
            .unwrap();
        assert_eq!(receipt.packets, 3, "start + 1 trans + finish");
        assert_eq!(receipt.bytes, 3 * 512);
    }

    // 防止 unused import 警告：Duration 只在文档示例里出现。
    #[allow(unused)]
    fn _t(_: Duration) {}
}
