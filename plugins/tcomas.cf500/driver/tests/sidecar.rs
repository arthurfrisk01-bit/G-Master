//! 端到端：把本插件的二进制当作 sidecar 启动，走宿主同一套 `gm_sidecar` 客户端。
//! 测试机上通常没有这台设备，所以验证握手、拒绝未登记型号、以及无设备时报错。

use std::path::PathBuf;

use gm_core::device::{DeviceDescriptor, UsbId};
use gm_json::Value;
use gm_sidecar::{protocol, Sidecar, SidecarOptions};

fn plugin() -> SidecarOptions {
    SidecarOptions::new(PathBuf::from(env!("CARGO_BIN_EXE_tcomas-cf500")))
}

fn connect(sidecar: &mut Sidecar, vid: u16, pid: u16) -> gm_core::Result<Value> {
    let descriptor = DeviceDescriptor::new(UsbId::new(vid, pid), "x", "y", 1);
    sidecar.call(
        "connect",
        Value::object([("descriptor", protocol::descriptor_value(&descriptor))]),
    )
}

#[test]
fn speaks_protocol_v1_without_a_subcommand() {
    let sidecar = Sidecar::start(&plugin(), "tcomas.cf500").unwrap();
    assert_eq!(sidecar.name(), "TCOMAS CF500 (FLW 星珀)");
}

#[test]
fn refuses_unregistered_models_and_reports_missing_devices() {
    let mut sidecar = Sidecar::start(&plugin(), "tcomas.cf500").unwrap();
    let error = connect(&mut sidecar, 0x1209, 0x0001).unwrap_err();
    assert!(matches!(error, gm_core::Error::NotFound(_)), "{error}");
    // 登记型号但本机没插：必须是传输错误，而不是假装连上。
    let error = connect(&mut sidecar, 0x1A2C, 0x1529).unwrap_err();
    assert!(matches!(error, gm_core::Error::Transport(_)), "{error}");
    // 未连接时不能提交帧。
    let frame =
        gm_core::frame::DisplayFrame::new(gm_core::frame::FrameKind::Video, vec![0xff, 0xd8], 1);
    let error = sidecar
        .call("submit", protocol::submit_params(&frame))
        .unwrap_err();
    assert!(error.to_string().contains("session not open"), "{error}");
}
