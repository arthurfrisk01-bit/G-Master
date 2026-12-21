//! TCOMAS CF500（FLW 星珀）驱动插件。
//!
//! 设备通过两路 vendor-defined HID 接口工作：`MI_00` 是 441 字节命令通道，
//! `MI_01` 是 1025 字节图像通道（5 字节头 + 1020 字节 JPEG 分片）。本插件
//! 负责把宿主送来的 JPEG 帧拆包，经 Windows HID 写入图像通道。
//!
//! 设备私有知识全部留在这个 crate 里；宿主只看到标准的 `DisplayDriver`
//! 契约与 sidecar 协议 v1。

pub mod driver;
pub mod hid;
pub mod protocol;
pub mod testing;
pub mod transport;

pub use driver::{
    Cf500Driver, CAPABILITY_HEIGHT, CAPABILITY_MAX_FPS, CAPABILITY_WIDTH, CF500_PID, CF500_VID,
    DEVICE_NAME, DRIVER_NAME,
};
pub use protocol::{
    build_report, encode_frame, packet_count, validate_jpeg, CHUNK_LEN, HEADER_LEN, MAX_JPEG_BYTES,
    MAX_PACKETS, REPORT_LEN,
};
pub use transport::ReportTransport;
