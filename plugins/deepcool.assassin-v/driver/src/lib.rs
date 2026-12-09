//! # deepcool-assassin-v
//!
//! G-Master 的 DeepCool ASSASSIN V VISION 驱动插件（H623 屏）。它以 sidecar 进程运行，
//! 和第三方插件走完全相同的契约：`plugin.toml`（kind = "driver"）+ 可执行文件 +
//! stdio JSON 行协议 v1。宿主不认识本 crate，也不对它做任何特判。
//!
//! ```text
//!  宿主 ──JSON 行──▶ gm_sidecar::serve ──▶ AssassinVDriver (DisplayDriver)
//!                                              │
//!        EncodedFrame(JPEG) ──► rotate180 ──► ScreenProtocol(H623) ──► Transport ──► nusb / WinUSB
//!                                              ▲
//!                                        profile::Profile
//! ```
//!
//! 模块：
//! * `protocol` / `frame` / `profile` / `transport` / `error`：与 OS 无关的编解码与分包，
//!   可以在 CI 上全量测试；
//! * `rotate`：面板 180° 安装方向的修正（唯一需要解码重编码的一层）；
//! * `testing`：内存假设备 `LoopbackTransport`（selftest 子命令与单元测试用）；
//! * `usb`：基于 nusb 的真实传输；
//! * `driver`：`gm_core::DisplayDriver` 实现。
//!
//! 设备事实（端点、512 字节包、sum16、会话命令、480×854、24 fps）只在本 crate 与
//! `docs/protocol-h623.md` 里出现，**不是**平台默认值，也不是新设备的接入模板。

pub mod driver;
pub mod error;
pub mod frame;
pub mod profile;
pub mod protocol;
pub mod rotate;
pub mod testing;
pub mod transport;
pub mod usb;

pub use driver::{match_descriptor, AssassinVDriver, DRIVER_NAME};
pub use error::{Error, Result};
pub use frame::{chunk_iter, EncodedFrame, FrameKind, Pacer, UploadStats};
pub use profile::{
    lookup, profiles, vendor_known, EndpointPair, Panel, PanelFormat, Profile, ProtocolKind,
};
pub use protocol::{
    checksum16, h623_command, h623_data_packet, h623_finish_packet, h623_packet_count,
    h623_start_packet, h623_start_stream_packet, Handshake, ScreenProtocol, UploadReport, H623,
    H623_CMD_LEN, H623_CMD_START_STREAM, H623_DATA_LEN, H623_PACKET_LEN,
};
pub use rotate::{rotate180, FrameRotator};
pub use transport::{ControlRequest, Identity, Timeouts, Transport};
