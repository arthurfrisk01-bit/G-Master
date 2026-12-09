//! End-to-end tests for the driver sidecar boundary.
//!
//! They run the real reference sidecar (`gm-sidecar-demo`) as a child process:
//! no mocking of pipes or JSON, so a regression in framing, timeouts or process
//! cleanup shows up here.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gm_core::device::{DeviceDescriptor, UsbId};
use gm_core::driver::{DriverFactory, DriverRegistry};
use gm_core::frame::{DisplayFrame, FrameKind};
use gm_core::DeviceManager;
use gm_json::Value;
use gm_plugin::{discover, DriverConfidence, DriverSpec, DriverTransport, PluginSet};
use gm_sidecar::{from_plugins, Sidecar, SidecarFactory, SidecarOptions};

fn demo() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_gm-sidecar-demo"))
}

fn options() -> SidecarOptions {
    SidecarOptions::new(demo())
}

fn descriptor() -> DeviceDescriptor {
    DeviceDescriptor::new(UsbId::new(0x2e3c, 0x0001), "ACME", "DEMO-480", 0)
}

#[test]
fn handshake_reports_identity() {
    let sidecar = Sidecar::start(&options(), "acme.demo").unwrap();
    assert_eq!(sidecar.name(), "gm-sidecar-demo");
    assert!(sidecar.pid() > 0);
    assert!(sidecar.failure().is_none());
}

#[test]
fn dead_process_is_reported_not_retried() {
    let mut options = options();
    options.args = vec!["crash".into()];
    let mut sidecar = Sidecar::spawn(&options).unwrap();
    let error = sidecar.handshake("acme.demo").unwrap_err();
    assert!(error.to_string().contains("退出"), "{error}");
    assert!(sidecar.failure().is_some());
    // A dead sidecar must fail fast instead of writing into a closed pipe.
    let error = sidecar
        .call("capabilities", Value::object(Vec::<(String, Value)>::new()))
        .unwrap_err();
    assert!(error.to_string().contains("已停止"), "{error}");
}

#[test]
fn silent_sidecar_hits_the_timeout_and_is_killed() {
    let mut options = options();
    options.args = vec!["silent".into()];
    options.timeout = Duration::from_millis(150);
    let started = Sidecar::start(&options, "acme.demo");
    let error = started.err().expect("silent sidecar must time out");
    assert!(error.to_string().contains("超时"), "{error}");
}

#[test]
fn driver_round_trip_through_the_display_contract() {
    let spec = DriverSpec {
        executable: PathBuf::from("bin/demo"),
        transport: DriverTransport::Stdio,
        match_any: true,
        vid: None,
        pid: None,
        confidence: DriverConfidence::Medium,
    };
    let factory = SidecarFactory::new("acme.demo", demo(), &spec);
    assert!(factory.matches(&descriptor()).is_some());

    let mut driver = factory.create();
    assert_eq!(driver.name(), "acme.demo");
    driver.connect(&descriptor()).unwrap();
    let caps = driver.capabilities().unwrap();
    assert_eq!((caps.width, caps.height), (480, 480));
    assert_eq!(caps.max_fps, 24);

    driver.begin_session().unwrap();

    let frame = DisplayFrame::new(FrameKind::Video, vec![0xff, 0xd8, 0x00, 0x01, 0x02], 1);
    let receipt = driver.submit(&frame).unwrap();
    assert_eq!(receipt.bytes, frame.len());
    assert_eq!(receipt.packets, 3);
    // The demo has no panel, so it must not claim the panel consumed the frame.
    assert!(!receipt.acknowledged);

    let echo = driver.command("ping", b"hello").unwrap();
    assert_eq!(echo, b"hello");
    let error = driver.command("fail", b"").unwrap_err();
    assert!(error.to_string().contains("按命令要求失败"), "{error}");
    let error = driver.command("nope", b"").unwrap_err();
    assert!(matches!(error, gm_core::Error::Unsupported(_)), "{error}");

    driver.disconnect().unwrap();
    // Disconnect is safe to repeat.
    driver.disconnect().unwrap();
    assert!(driver.capabilities().is_err());
}

#[test]
fn manager_drives_a_sidecar_like_any_other_driver() {
    let spec = DriverSpec {
        executable: PathBuf::from("bin/demo"),
        transport: DriverTransport::Stdio,
        match_any: true,
        vid: None,
        pid: None,
        confidence: DriverConfidence::Low,
    };
    let mut registry = DriverRegistry::new();
    registry.register(Box::new(SidecarFactory::new("acme.demo", demo(), &spec)));
    let mut manager = DeviceManager::new(registry);

    let id = manager.attach(descriptor()).unwrap();
    {
        let session = manager.session_mut(&id).unwrap();
        let receipt = session
            .submit(&DisplayFrame::new(FrameKind::Still, vec![0xff, 0xd8, 1], 1))
            .unwrap();
        assert_eq!(receipt.bytes, 3);
        session.disconnect().unwrap();
    }
    let snapshot = manager.snapshot_of(&id).unwrap();
    assert_eq!(snapshot.state, gm_core::DeviceState::Disconnected);
    assert_eq!(snapshot.frames, 1);
}

#[test]
fn match_rules_are_vid_pid_conjunctions() {
    let spec = DriverSpec {
        executable: PathBuf::from("bin/demo"),
        transport: DriverTransport::Stdio,
        match_any: false,
        vid: Some(0x2e3c),
        pid: Some(0x0001),
        confidence: DriverConfidence::High,
    };
    let factory = SidecarFactory::new("acme.demo", demo(), &spec);
    assert!(factory.matches(&descriptor()).is_some());
    let other_pid = DeviceDescriptor::new(UsbId::new(0x2e3c, 2), "ACME", "X", 0);
    assert!(factory.matches(&other_pid).is_none());
    let other_vid = DeviceDescriptor::new(UsbId::new(1, 1), "ACME", "X", 0);
    assert!(factory.matches(&other_vid).is_none());
    assert_eq!(
        factory.matches(&descriptor()).unwrap().confidence,
        gm_core::MatchConfidence::High
    );
}

#[test]
fn plugins_register_good_drivers_and_isolate_broken_ones() {
    let root = temp_dir("plugins");
    write_driver_plugin(&root, "acme.demo", true);
    write_driver_plugin(&root, "acme.missing", false);

    let set = discover(&root);
    assert_eq!(set.drivers().count(), 2);
    let (factories, errors) = from_plugins(&set);
    assert_eq!(factories.len(), 1, "{factories:?}");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].message.contains("无法解析"), "{errors:?}");
    assert_eq!(factories[0].id(), "acme.demo");

    // The factory produced from a manifest is usable as-is.
    assert!(factories[0].matches(&descriptor()).is_some());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn protocol_errors_during_connect_do_not_leave_a_process() {
    // A driver whose executable exists but is not a program: connect must fail
    // cleanly and keep the session in Error, with no leaked child.
    let root = temp_dir("not-executable");
    write_driver_plugin(&root, "acme.demo", true);
    let set: PluginSet = discover(&root);
    let (factories, _) = from_plugins(&set);
    let mut registry = DriverRegistry::new();
    for factory in factories {
        registry.register(Box::new(factory));
    }

    let mut manager = DeviceManager::new(registry);
    let id = manager.claim(descriptor()).unwrap();
    // Replace the path with a directory so spawn fails.
    std::fs::remove_file(root.join("acme.demo").join(demo_relative())).unwrap();
    std::fs::create_dir_all(root.join("acme.demo").join(demo_relative())).unwrap();
    let session = manager.session_mut(&id).unwrap();
    let error = session.connect().unwrap_err();
    assert!(error.to_string().contains("无法启动"), "{error}");
    assert_eq!(session.state(), gm_core::DeviceState::Error);
    std::fs::remove_dir_all(&root).unwrap();
}

/// Executables on Windows need the `.exe` suffix; plugin manifests name the
/// real file, so the fixture must do the same.
fn demo_relative() -> &'static str {
    if cfg!(windows) {
        "bin/demo.exe"
    } else {
        "bin/demo"
    }
}

fn write_driver_plugin(root: &Path, id: &str, with_binary: bool) {
    let dir = root.join(id);
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    let manifest = format!(
        "id = \"{id}\"\nname = \"Demo\"\nversion = \"1.0.0\"\nkind = \"driver\"\napi_version = 1\n\n[driver]\nexecutable = \"{}\"\nmatch_any = true\n",
        demo_relative()
    );
    std::fs::write(dir.join("plugin.toml"), manifest).unwrap();
    if with_binary {
        std::fs::copy(demo(), dir.join(demo_relative())).unwrap();
    }
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "gm-sidecar-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
