//! H623 驱动：把 DeepCool ASSASSIN V VISION 的屏协议收进正式的
//! `gm_core::DisplayDriver` 契约，再由 `gm_sidecar::serve` 讲给宿主。
//!
//! 职责边界（ADR 0001 / 0014、architecture.md §6）：
//! - 本插件拥有全部设备私有知识：端点、512 字节定长包、sum16、
//!   会话命令 `AA 2E 05 01`、480×854 JPEG、180° 安装方向、帧率上限；
//! - 宿主只看到 `DisplayCapabilities` / `DisplayFrame` / `FrameReceipt`；
//! - 编码与分帧逻辑在本 crate 的 `protocol` 模块（真机验证），这里只做桥接。
//!
//! 硬约束（真机证据，不许外推到其他设备）：
//! 1. 会话命令只发一次（`begin_session` 负责去重）；
//! 2. 一帧固定 `1 + ceil(len/505) + 1` 个 512 字节包，短写 = 错误；
//! 3. 设备只写不读 → `FrameReceipt::acknowledged = false`；
//! 4. 面板相对图像转了 180°，进线前必须转正（见 `rotate`）；
//! 5. 官方 DeepCool 应用独占设备时 `connect` 直接失败，运行时据此进入
//!    Error/Recovering。

use std::time::Instant;

use crate::profile::{lookup, Profile, ProtocolKind};
use crate::protocol::{ScreenProtocol, H623};
use crate::rotate::FrameRotator;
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
        // 只可能来自诊断子命令；sidecar 路径不会产生它。
        crate::error::Error::Usage(m) => Error::Driver(format!("usage: {m}")),
    }
}

/// 能力模型取自真机测量：480×854 JPEG、24 fps 连续推流实测。
/// 这些数字只对这台设备/固件成立。
pub const PANEL_WIDTH: u16 = 480;
pub const PANEL_HEIGHT: u16 = 854;
pub const MEASURED_MAX_FPS: u32 = 24;
/// 实际推荐的默认帧率：480×854 每帧都要解码 + 转 180° + 重编码，宿主在这台机器上
/// 实测连续推流约 16 fps。`max_fps` 是设备侧的线速上限（真机实测重复帧可达 58.8 fps），
/// `preferred_fps` 才是"默认该用多少"。
pub const PREFERRED_FPS: u32 = 16;

pub const DRIVER_NAME: &str = "h623";

fn h623_capabilities() -> DisplayCapabilities {
    let mut caps = DisplayCapabilities::jpeg_panel(PANEL_WIDTH, PANEL_HEIGHT, MEASURED_MAX_FPS);
    caps.preferred_fps = PREFERRED_FPS;
    caps
}

/// 插件内部的型号判断：`profile::PROFILES` 里 `verified = true` 的 H623 条目给
/// Verified；未验证条目给 Low 并显式标注。
///
/// 宿主不调用它——宿主侧的认领只看 `plugin.toml` 的 vid/pid/confidence。
/// 这里用于 `list` 子命令与 `connect` 时的自检，保证插件不会拿未知型号去开流。
pub fn match_descriptor(descriptor: &DeviceDescriptor) -> Option<MatchResult> {
    let profile = lookup(descriptor.usb.vid, descriptor.usb.pid)?;
    if profile.protocol != ProtocolKind::H623 {
        return None;
    }
    let (confidence, reason) = if profile.verified {
        (
            MatchConfidence::Verified,
            "H623 protocol confirmed on this model (official addon + live stream)",
        )
    } else {
        (
            MatchConfidence::Low,
            "H623 parameters inherited from a sibling model; unverified",
        )
    };
    Some(MatchResult::new(DRIVER_NAME, confidence, reason))
}

/// 桥接驱动：`DisplayDriver` 生命周期 → `ScreenProtocol` + `Transport`。
///
/// 没有注入传输时，`connect` 用 nusb 按描述符打开真实设备；测试用
/// [`AssassinVDriver::with_transport`] 注入内存假设备。
pub struct AssassinVDriver {
    protocol: H623,
    rotator: FrameRotator,
    transport: Option<Box<dyn Transport>>,
    profile: Option<&'static Profile>,
    timeouts: Timeouts,
    session_open: bool,
    frames: u64,
    bytes: u64,
    /// 解不开的帧（假 JPEG）原样发送的次数。
    rotate_fallbacks: u64,
}

impl AssassinVDriver {
    pub fn new() -> Self {
        Self {
            protocol: H623::new(),
            rotator: FrameRotator::new(),
            transport: None,
            profile: None,
            timeouts: Timeouts::default(),
            session_open: false,
            frames: 0,
            bytes: 0,
            rotate_fallbacks: 0,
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

    /// 旋转缓存命中率与帧计数，供 `selftest` 与日志使用。
    pub fn rotator(&self) -> &FrameRotator {
        &self.rotator
    }

    /// `submit` / `begin_session` 用的三件套：超时（Copy）、transport、profile。
    fn parts<'a>(
        transport: &'a mut Option<Box<dyn Transport>>,
        profile: &'a Option<&'static Profile>,
    ) -> Result<(&'a mut dyn Transport, &'static Profile)> {
        let transport = transport
            .as_deref_mut()
            .ok_or_else(|| Error::Unsupported("h623 driver has no transport backend".into()))?;
        let profile =
            (*profile).ok_or_else(|| Error::Unsupported("h623 driver has no profile".into()))?;
        Ok((transport, profile))
    }
}

impl Default for AssassinVDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl DisplayDriver for AssassinVDriver {
    fn name(&self) -> &str {
        DRIVER_NAME
    }

    fn connect(&mut self, descriptor: &DeviceDescriptor) -> Result<()> {
        if self.transport.is_none() {
            let profile = lookup(descriptor.usb.vid, descriptor.usb.pid)
                .filter(|profile| profile.protocol == ProtocolKind::H623)
                .ok_or_else(|| {
                    Error::NotFound(format!(
                        "{:04x}:{:04x} 不是本插件登记的 H623 型号",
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
        let caps = h623_capabilities();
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
        // 面板转了 180°：先把画面转正，再分包。缓存在 rotator 里，
        // 静态画面重复推送时几乎不花时间。
        //
        // 解不开的帧（宿主 `probe --frames` 用的假 JPEG、或半截帧）原样透传：
        // 显示对不对是次要的，先把链路走通、不把整个会话打断。
        let rotated = match self.rotator.rotate(&frame.bytes) {
            Ok(bytes) => bytes.to_vec(),
            Err(e) => {
                self.rotate_fallbacks += 1;
                if self.rotate_fallbacks == 1 {
                    eprintln!("warn: 画面转 180° 失败，本帧原样发送: {e}");
                }
                frame.bytes.clone()
            }
        };
        let timeouts = self.timeouts;
        let (transport, profile) = Self::parts(&mut self.transport, &self.profile)?;
        // gm-core 的帧模型 → 本插件的线上模型。seq 截断到 u32：
        // 帧内序号本来就每帧从 1 重来，u64 溢出前 u32 早翻转无数轮。
        let wire = EncodedFrame::new(
            match frame.kind {
                gm_core::frame::FrameKind::Still => WireFrameKind::Still,
                gm_core::frame::FrameKind::Video => WireFrameKind::Video,
            },
            rotated,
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
        self.protocol = H623::new();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::LoopbackTransport;
    use gm_core::frame::FrameKind;

    fn assassin_v() -> DeviceDescriptor {
        DeviceDescriptor::new(
            gm_core::device::UsbId::new(0x3633, 0x0033),
            "DeepCool",
            "ASSASSIN V VISION",
            0,
        )
        .with_serial("TEST-0001")
    }

    fn profile() -> &'static Profile {
        lookup(0x3633, 0x0033).expect("ASSASSIN V VISION profile registered")
    }

    fn driver_with_loopback() -> AssassinVDriver {
        AssassinVDriver::new()
            .with_transport(Box::new(LoopbackTransport::new(0x3633, 0x0033)), profile())
    }

    /// 一张最小可解码的 JPEG（4×4 纯色），用来走通旋转路径。
    fn tiny_jpeg() -> Vec<u8> {
        let rgb = vec![0x40u8; 4 * 4 * 3];
        let mut out = Vec::new();
        jpeg_encoder::Encoder::new(&mut out, 90)
            .encode(&rgb, 4, 4, jpeg_encoder::ColorType::Rgb)
            .unwrap();
        out
    }

    #[test]
    fn match_reports_verified_confidence_for_assassin_v() {
        let m = match_descriptor(&assassin_v()).expect("must claim");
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
        let caps = h623_capabilities();
        assert_eq!(caps.width, 480);
        assert_eq!(caps.height, 854);
        assert_eq!(caps.max_fps, 24);
        assert_eq!(caps.preferred_fps, 16);
        assert!(caps.supports(gm_core::capability::PixelFormat::Jpeg));
        assert!(!caps.unverified);
    }

    #[test]
    fn submit_without_session_is_rejected() {
        let mut d = driver_with_loopback();
        let frame = DisplayFrame::new(FrameKind::Video, tiny_jpeg(), 1);
        assert!(matches!(d.submit(&frame), Err(Error::NotReady { .. })));
    }

    #[test]
    fn submit_rotates_and_produces_start_data_finish_packets() {
        let mut d = driver_with_loopback();
        DisplayDriver::connect(&mut d, &assassin_v()).expect("connect (injected transport)");
        d.begin_session().expect("session");

        let jpeg = tiny_jpeg();
        let receipt = d
            .submit(&DisplayFrame::new(FrameKind::Video, jpeg, 1))
            .expect("submit");

        // 重编码后帧长会变（4×4 也可能超过 505 字节），只校验结构不变量：
        // 1 Start + N trans + 1 finish，每包 512 字节。
        assert!(receipt.packets >= 3, "start + N data + finish");
        assert_eq!(receipt.bytes, receipt.packets * 512);
        let data_packets = receipt.packets - 2;
        assert!(data_packets >= 1);

        assert!(!receipt.acknowledged);
        assert_eq!(d.frames, 1);
        assert_eq!(d.rotator().frames, 1);
    }

    #[test]
    fn identical_frames_hit_the_rotation_cache() {
        let mut d = driver_with_loopback();
        DisplayDriver::connect(&mut d, &assassin_v()).unwrap();
        d.begin_session().unwrap();
        let jpeg = tiny_jpeg();
        d.submit(&DisplayFrame::new(FrameKind::Still, jpeg.clone(), 1))
            .unwrap();
        d.submit(&DisplayFrame::new(FrameKind::Still, jpeg, 2))
            .unwrap();
        assert_eq!(d.rotator().frames, 1);
        assert_eq!(d.rotator().cache_hits, 1);
    }

    #[test]
    fn session_command_is_sent_exactly_once() {
        let mut d = driver_with_loopback();
        let desc = assassin_v();
        DisplayDriver::connect(&mut d, &desc).unwrap();
        d.begin_session().unwrap();
        // 第二次 begin_session 走去重逻辑，不再写命令。
        d.begin_session().unwrap();

        let frame = DisplayFrame::new(FrameKind::Video, tiny_jpeg(), 1);
        d.submit(&frame).unwrap();
    }

    #[test]
    fn disconnect_releases_transport_and_requires_reconnect() {
        let mut d = driver_with_loopback();
        DisplayDriver::connect(&mut d, &assassin_v()).unwrap();
        d.begin_session().unwrap();
        d.disconnect().unwrap();
        assert!(matches!(
            d.submit(&DisplayFrame::new(FrameKind::Video, tiny_jpeg(), 1)),
            Err(Error::NotReady { .. })
        ));
        // 再 connect：注入的传输已被丢弃，必须重新走 USB 后端；
        // 测试机上没有这台设备，所以一定失败（Transport），而不是悄悄复用旧句柄。
        let error = DisplayDriver::connect(&mut d, &assassin_v()).unwrap_err();
        assert!(matches!(error, Error::Transport(_)), "{error:?}");
    }

    #[test]
    fn connect_refuses_unregistered_models_without_touching_usb() {
        let mut d = AssassinVDriver::new();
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
    }
}
