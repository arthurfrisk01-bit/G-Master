//! # deepcool-spartacus
//!
//! G-Master 的 DeepCool SPARTACUS 驱动插件（L086 协议）。它以 sidecar 进程运行，
//! 和第三方插件走完全相同的契约：`plugin.toml`（kind = "driver"）+ 可执行文件 +
//! stdio JSON 行协议 v1。宿主不认识本 crate，也不对它做任何特判。
//!
//! ```text
//!  宿主 ──JSON 行──▶ gm_sidecar::serve ──▶ L086Driver (DisplayDriver)
//!                                              │
//!                     EncodedFrame ──► ScreenProtocol(L086) ──► Transport ──► nusb / WinUSB
//!                                              ▲
//!                                        profile::Profile
//! ```
//!
//! 模块：
//! * `protocol` / `frame` / `profile` / `transport` / `error`：与 OS 无关的编解码与分包，
//!   可以在 CI 上全量测试；
//! * `testing`：内存假设备 `LoopbackTransport`（selftest 子命令与单元测试用）；
//! * `usb`：基于 nusb 的真实传输；
//! * `driver`：`gm_core::DisplayDriver` 实现。
//!
//! 设备事实（端点、512 字节包、sum16、会话命令、480×480、24 fps）只在本 crate 与
//! `docs/protocol-l086.md` 里出现，**不是**平台默认值，也不是新设备的接入模板。

pub mod driver;
pub mod error;
pub mod frame;
pub mod profile;
pub mod protocol;
pub mod testing;
pub mod transport;
pub mod usb;

pub use driver::{match_descriptor, L086Driver, DRIVER_NAME};
pub use error::{Error, Result};
pub use frame::{chunk_iter, EncodedFrame, FrameKind, Pacer, UploadStats};
pub use profile::{
    lookup, profiles, vendor_known, EndpointPair, Panel, PanelFormat, Profile, ProtocolKind,
};
pub use protocol::{
    build_command, checksum16, image_header, l086_command, l086_data_packet, l086_finish_packet,
    l086_packet_count, l086_start_packet, l086_start_stream_packet, parse_reply, DeepCool,
    Handshake, Reply, ScreenProtocol, UploadReport, L086, L086_CMD_LEN, L086_CMD_START_STREAM,
    L086_DATA_LEN, L086_PACKET_LEN,
};
pub use transport::{ControlRequest, Identity, Timeouts, Transport};
