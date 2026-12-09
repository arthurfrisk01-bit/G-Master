//! 端到端：把本插件的二进制当作 sidecar 启动，走宿主同一套 `gm_sidecar` 客户端。
//! 测试机上没有这台设备，所以只验证握手与"不认领未登记型号/打不开就报错"。

use std::path::PathBuf;

use gm_core::device::{DeviceDescriptor, UsbId};
use gm_json::Value;
use gm_sidecar::{protocol, Sidecar, SidecarOptions};

fn plugin() -> SidecarOptions {
    SidecarOptions::new(PathBuf::from(env!("CARGO_BIN_EXE_deepcool-spartacus")))
}

fn connect(sidecar: &mut Sidecar, vid: u16, pid: u16) -> gm_core::Result<Value> {
    let descriptor = DeviceDescriptor::new(UsbId::new(vid, pid), "x", "y", 0);
    sidecar.call(
        "connect",
        Value::object([("descriptor", protocol::descriptor_value(&descriptor))]),
    )
}

#[test]
fn speaks_protocol_v1_without_a_subcommand() {
    let sidecar = Sidecar::start(&plugin(), "deepcool.spartacus").unwrap();
    assert_eq!(sidecar.name(), "DeepCool SPARTACUS (L086)");
}

#[test]
fn refuses_unregistered_models_and_reports_missing_devices() {
    let mut sidecar = Sidecar::start(&plugin(), "deepcool.spartacus").unwrap();
    let error = connect(&mut sidecar, 0x1209, 0x0001).unwrap_err();
    assert!(matches!(error, gm_core::Error::NotFound(_)), "{error}");
    // 登记型号但本机没插：必须是传输错误，而不是假装连上。
    let error = connect(&mut sidecar, 0x3633, 0x0027).unwrap_err();
    assert!(matches!(error, gm_core::Error::Transport(_)), "{error}");
    // 未连接时不能提交帧。
    let frame =
        gm_core::frame::DisplayFrame::new(gm_core::frame::FrameKind::Video, vec![0xff, 0xd8], 1);
    let error = sidecar
        .call("submit", protocol::submit_params(&frame))
        .unwrap_err();
    // 宿主当前把 `not_ready` 错误码解成 Driver（见 protocol.rs::error_from_value），
    // 这里只断言插件确实拒绝了提交。
    assert!(error.to_string().contains("session not open"), "{error}");
}
