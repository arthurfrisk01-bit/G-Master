//! 把 CF500 的 JPEG 分帧协议接进正式的 `gm_core::DisplayDriver` 契约，
//! 再由 `gm_sidecar::serve` 讲给宿主。

use std::time::{Duration, Instant};

use gm_core::capability::DisplayCapabilities;
use gm_core::device::{DeviceDescriptor, MatchConfidence};
use gm_core::driver::{DisplayDriver, MatchResult};
use gm_core::error::{Error, Result};
use gm_core::frame::{DisplayFrame, FrameReceipt};

use crate::protocol::{encode_frame, validate_jpeg};
use crate::transport::ReportTransport;

/// sidecar 驱动名。
pub const DRIVER_NAME: &str = "tcomas.cf500";
/// 设备名，用于日志与 probe 展示。
pub const DEVICE_NAME: &str = "TCOMAS CF500 (FLW 星珀)";
pub const CF500_VID: u16 = 0x1A2C;
pub const CF500_PID: u16 = 0x1529;

/// 面板分辨率（协议包实测）。
pub const CAPABILITY_WIDTH: u16 = 1024;
pub const CAPABILITY_HEIGHT: u16 = 600;
/// 抓包观测到的推流节奏为 25–30 fps；取观测上限作为能力上限。
pub const CAPABILITY_MAX_FPS: u32 = 30;
/// 每个 HID 报告的写超时。强杀推帧进程可能让 OUT 管道卡死，必须及时失败。
const WRITE_TIMEOUT: Duration = Duration::from_millis(500);

fn cf500_capabilities() -> DisplayCapabilities {
    // 面板参数来自真机抓包；但本插件实现尚未在真机上回归，所以显式标记
    // unverified，不能把“抓包里有”说成“这个实现已验证”。
    DisplayCapabilities::jpeg_panel(CAPABILITY_WIDTH, CAPABILITY_HEIGHT, CAPABILITY_MAX_FPS)
        .unverified()
}

/// 插件内部匹配规则，供诊断使用；宿主认领只看 `plugin.toml`。
pub fn match_descriptor(descriptor: &DeviceDescriptor) -> Option<MatchResult> {
    if descriptor.usb.vid != CF500_VID || descriptor.usb.pid != CF500_PID {
        return None;
    }
    Some(MatchResult::new(
        DRIVER_NAME,
        MatchConfidence::Medium,
        "CF500 HID JPEG protocol from real-device capture; plugin implementation not yet re-verified",
    ))
}

#[derive(Default)]
pub struct Cf500Driver {
    transport: Option<Box<dyn ReportTransport>>,
    session_open: bool,
}

impl Cf500Driver {
    pub fn new() -> Self {
        Self::default()
    }

    /// 注入外部传输（测试 / 复用已打开的句柄）。
    pub fn with_transport(mut self, transport: Box<dyn ReportTransport>) -> Self {
        self.transport = Some(transport);
        self.session_open = false;
        self
    }
}

impl DisplayDriver for Cf500Driver {
    fn name(&self) -> &str {
        DRIVER_NAME
    }

    fn connect(&mut self, descriptor: &DeviceDescriptor) -> Result<()> {
        if descriptor.usb.vid != CF500_VID || descriptor.usb.pid != CF500_PID {
            return Err(Error::NotFound(format!(
                "{:04x}:{:04x} 不是本插件登记的 TCOMAS CF500",
                descriptor.usb.vid, descriptor.usb.pid
            )));
        }
        if self.transport.is_none() {
            self.transport = Some(crate::hid::open_image_device()?);
        }
        self.session_open = false;
        Ok(())
    }

    fn capabilities(&self) -> Result<DisplayCapabilities> {
        let caps = cf500_capabilities();
        caps.validate()?;
        Ok(caps)
    }

    fn begin_session(&mut self) -> Result<()> {
        if self.transport.is_none() {
            return Err(Error::NotReady {
                device: DRIVER_NAME.to_string(),
                state: "not connected".into(),
            });
        }
        // 抓包显示 CF500 没有开流命令：打开设备后直接推帧。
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
        validate_jpeg(&frame.bytes)?;
        let reports = encode_frame(&frame.bytes)?;

        let transport = self
            .transport
            .as_deref_mut()
            .ok_or_else(|| Error::NotReady {
                device: DRIVER_NAME.to_string(),
                state: "not connected".into(),
            })?;

        let started = Instant::now();
        let mut bytes = 0usize;
        for report in &reports {
            let written = transport.write_report(report, WRITE_TIMEOUT)?;
            if written != report.len() {
                return Err(Error::Transport(format!(
                    "short HID write: wrote {written} of {} bytes",
                    report.len()
                )));
            }
            bytes += written;
        }

        Ok(FrameReceipt {
            bytes,
            packets: reports.len(),
            elapsed_us: started.elapsed().as_micros(),
            // 设备从不回包；写成功不等于面板已经显示。
            acknowledged: false,
        })
    }

    fn disconnect(&mut self) -> Result<()> {
        self.session_open = false;
        let _ = self.transport.take();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::REPORT_LEN;
    use crate::testing::LoopbackTransport;
    use gm_core::device::UsbId;
    use gm_core::frame::FrameKind;

    fn descriptor() -> DeviceDescriptor {
        DeviceDescriptor::new(UsbId::new(CF500_VID, CF500_PID), "TCOMAS", "CF500", 1)
            .with_serial("TEST-0001")
    }

    fn jpeg(len: usize) -> Vec<u8> {
        let mut v = vec![0xFF, 0xD8];
        v.resize(len, 0x33);
        v
    }

    fn driver_with_loopback() -> Cf500Driver {
        Cf500Driver::new().with_transport(Box::new(LoopbackTransport::new()))
    }

    #[test]
    fn match_reports_medium_confidence_for_cf500() {
        let m = match_descriptor(&descriptor()).expect("must claim");
        assert_eq!(m.driver, DRIVER_NAME);
        assert_eq!(m.confidence, MatchConfidence::Medium);
    }

    #[test]
    fn match_rejects_other_vendor() {
        let d = DeviceDescriptor::new(UsbId::new(0x1234, 0x5678), "X", "Y", 0);
        assert!(match_descriptor(&d).is_none());
    }

    #[test]
    fn capabilities_are_marked_unverified_until_hardware_regression() {
        let caps = cf500_capabilities();
        assert_eq!(caps.width, 1024);
        assert_eq!(caps.height, 600);
        assert_eq!(caps.max_fps, 30);
        assert_eq!(caps.preferred_fps, 24);
        assert!(caps.unverified);
        assert!(caps.supports(gm_core::capability::PixelFormat::Jpeg));
    }

    #[test]
    fn submit_without_session_is_rejected() {
        let mut d = driver_with_loopback();
        let frame = DisplayFrame::new(FrameKind::Video, jpeg(2), 1);
        assert!(matches!(d.submit(&frame), Err(Error::NotReady { .. })));
    }

    #[test]
    fn full_frame_produces_expected_hid_reports() {
        let mut d = driver_with_loopback();
        d.connect(&descriptor()).expect("connect (injected transport)");
        d.begin_session().expect("session");

        // 2050 字节 JPEG → ceil(2050/1020) = 3 个报告。
        let receipt = d
            .submit(&DisplayFrame::new(FrameKind::Video, jpeg(2050), 1))
            .expect("submit");
        assert_eq!(receipt.packets, 3);
        assert_eq!(receipt.bytes, 3 * REPORT_LEN);
        assert!(!receipt.acknowledged);
    }

    #[test]
    fn submit_rejects_non_jpeg_and_oversized_frames() {
        let mut d = driver_with_loopback();
        d.connect(&descriptor()).unwrap();
        d.begin_session().unwrap();

        let not_jpeg = DisplayFrame::new(FrameKind::Video, vec![0x00, 0x01], 1);
        assert!(matches!(d.submit(&not_jpeg), Err(Error::Capability(_))));

        let mut too_big = vec![0x33u8; crate::protocol::MAX_JPEG_BYTES + 1];
        too_big[0] = 0xFF;
        too_big[1] = 0xD8;
        let frame = DisplayFrame::new(FrameKind::Video, too_big, 2);
        assert!(matches!(d.submit(&frame), Err(Error::Capability(_))));
    }

    #[test]
    fn transport_failure_is_surfaced() {
        let mut d = Cf500Driver::new().with_transport(Box::new(LoopbackTransport::failing()));
        d.connect(&descriptor()).unwrap();
        d.begin_session().unwrap();
        let frame = DisplayFrame::new(FrameKind::Still, jpeg(2), 1);
        assert!(matches!(d.submit(&frame), Err(Error::Transport(_))));
    }

    #[test]
    fn disconnect_releases_transport_and_requires_reconnect() {
        let mut d = driver_with_loopback();
        d.connect(&descriptor()).unwrap();
        d.begin_session().unwrap();
        d.disconnect().unwrap();
        assert!(matches!(
            d.submit(&DisplayFrame::new(FrameKind::Video, jpeg(2), 1)),
            Err(Error::NotReady { .. })
        ));
        // 注入的传输已被丢弃，重新 connect 会走真实 HID 后端；测试机没有设备，
        // 必须报 Transport，而不是悄悄复用旧句柄。
        let error = d.connect(&descriptor()).unwrap_err();
        assert!(matches!(error, Error::Transport(_)), "{error:?}");
    }

    #[test]
    fn connect_refuses_unregistered_models_without_touching_hid() {
        let mut d = Cf500Driver::new();
        let other = DeviceDescriptor::new(UsbId::new(0x1209, 0x0001), "Acme", "Panel", 0);
        assert!(matches!(
            d.connect(&other),
            Err(Error::NotFound(_))
        ));
    }
}
