//! 端到端：把本插件的二进制当作 sidecar 启动，走宿主同一套 `gm_sidecar` 客户端。
//! 测试不依赖真机：用不存在的序列号把"登记型号但打不开"这条路径走通。

use std::path::PathBuf;

use gm_core::device::{DeviceDescriptor, UsbId};
use gm_json::Value;
use gm_sidecar::{protocol, Sidecar, SidecarOptions};

fn plugin() -> SidecarOptions {
    SidecarOptions::new(PathBuf::from(env!("CARGO_BIN_EXE_deepcool-assassin-v")))
}

fn connect(sidecar: &mut Sidecar, descriptor: &DeviceDescriptor) -> gm_core::Result<Value> {
    sidecar.call(
        "connect",
        Value::object([("descriptor", protocol::descriptor_value(descriptor))]),
    )
}

#[test]
fn speaks_protocol_v1_without_a_subcommand() {
    let sidecar = Sidecar::start(&plugin(), "deepcool.assassin-v").unwrap();
    assert_eq!(sidecar.name(), "DeepCool ASSASSIN V VISION (H623)");
}

#[test]
fn refuses_unregistered_models_and_reports_missing_devices() {
    let mut sidecar = Sidecar::start(&plugin(), "deepcool.assassin-v").unwrap();

    let unknown = DeviceDescriptor::new(UsbId::new(0x1209, 0x0001), "x", "y", 0);
    let error = connect(&mut sidecar, &unknown).unwrap_err();
    assert!(matches!(error, gm_core::Error::NotFound(_)), "{error}");

    // 登记型号：用一个本机不可能存在的序列号，保证不会真的打开用户的设备。
    let registered = DeviceDescriptor::new(UsbId::new(0x3633, 0x0033), "x", "y", 0)
        .with_serial("g-master-test-does-not-exist");
    let error = connect(&mut sidecar, &registered).unwrap_err();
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
