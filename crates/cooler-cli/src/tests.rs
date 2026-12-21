//! 单元测试：`plugin new` 生成物、中性 mock 描述符与 `doctor` 驱动来源检查。

use crate::doctor::{check_drivers, CheckStatus};
use crate::host::{MOCK_MODEL, MOCK_PID, MOCK_VENDOR, MOCK_VID};
use crate::plugin::new::cmd_plugin_new;

fn temp_root(tag: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!(
        "gm-cli-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(root.join("plugins")).unwrap();
    root
}

fn new_args(root: &std::path::Path, id: &str, extra: &[&str]) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "new".into(),
        id.into(),
        "--name".into(),
        "Demo".into(),
        "--out".into(),
        root.join("plugins").join(id).display().to_string(),
    ];
    args.extend(extra.iter().map(|value| value.to_string()));
    args
}

#[test]
fn plugin_new_generates_a_discoverable_python_plugin() {
    let root = temp_root("new-py");
    let args = new_args(
        &root,
        "acme.demo",
        &["--vid", "0x2e3c", "--pid", "0x0001", "--lang", "py"],
    );
    cmd_plugin_new(Some("acme.demo"), &args).unwrap();

    let set = gm_plugin::discover(&root.join("plugins"));
    assert!(set.errors.is_empty(), "{:?}", set.errors);
    assert_eq!(set.drivers().count(), 1);
    let driver = set.manifests[0].driver.as_ref().unwrap();
    assert_eq!(driver.vid, Some(0x2e3c));
    assert_eq!(driver.pid, Some(0x0001));
    assert_eq!(driver.executable, std::path::PathBuf::from("bin/demo.py"));
    assert!(root.join("plugins/acme.demo/bin/demo.py").is_file());
    assert!(root.join("plugins/acme.demo/README.md").is_file());
    assert!(root.join("plugins/acme.demo/evidence/.gitkeep").is_file());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn plugin_new_generates_rust_sources_and_rejects_bad_paths() {
    let root = temp_root("new-rust");
    let args = new_args(&root, "acme.rust", &["--match-any", "--lang", "rust"]);
    cmd_plugin_new(Some("acme.rust"), &args).unwrap();
    let dir = root.join("plugins/acme.rust");
    assert!(dir.join("rust_sidecar/Cargo.toml").is_file());
    assert!(dir.join("rust_sidecar/src/main.rs").is_file());
    let manifest = gm_plugin::load_manifest(&dir.join("plugin.toml")).unwrap();
    let driver = manifest.driver.unwrap();
    assert!(driver.match_any);
    let expected = if cfg!(windows) {
        "bin/rust.exe"
    } else {
        "bin/rust"
    };
    assert_eq!(driver.executable, std::path::PathBuf::from(expected));

    // 目录名必须等于插件 id：发现逻辑按 root/<id>/ 定位。
    let bad = root.join("plugins/not-the-id");
    let args = vec![
        "new".into(),
        "acme.other".into(),
        "--match-any".into(),
        "--out".into(),
        bad.display().to_string(),
    ];
    assert!(cmd_plugin_new(Some("acme.other"), &args).is_err());

    // manifest 不能自称 verified。
    let args = new_args(
        &root,
        "acme.verified",
        &["--match-any", "--confidence", "verified", "--lang", "py"],
    );
    assert!(cmd_plugin_new(Some("acme.verified"), &args).is_err());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn mock_descriptor_is_a_neutral_test_id() {
    // pid.codes 测试 VID；mock 运行不得冒用任何真实产品的 USB id。
    assert_eq!((MOCK_VID, MOCK_PID), (0x1209, 0x0001));
    assert_eq!((MOCK_VENDOR, MOCK_MODEL), ("Acme", "TestPanel"));
}

#[test]
fn doctor_reports_driver_sources_without_naming_devices() {
    let root = temp_root("doctor-drivers");
    let host = gm_host::Host::load(gm_host::HostOptions {
        config: None,
        plugin_dir: Some(root.join("plugins")),
        bundled_plugin_dir: Some(root.join("no-bundled")),
    })
    .unwrap();
    let check = check_drivers(&host);
    assert!(check.status == CheckStatus::Warn, "{}", check.detail);
    assert!(
        check.detail.contains("没有已注册的驱动插件"),
        "{}",
        check.detail
    );
    std::fs::remove_dir_all(root).unwrap();
}
