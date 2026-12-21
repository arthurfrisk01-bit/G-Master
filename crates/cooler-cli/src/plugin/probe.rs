//! `cooler plugin probe`：启动 sidecar、握手、读能力，可选推测试帧。

use crate::flags::{flag, has};
use crate::host::plugin_roots;
use crate::render::fake_jpeg;

use super::match_rule_text;

/// `cooler plugin probe <id>`：启动 sidecar、握手、读能力，然后断开。
///
/// 不推帧，所以对真实设备只会短暂打开会话；用于插件作者自检与
/// `doctor` 之外的快速排障。
pub(crate) fn cmd_plugin_probe(
    dir: &std::path::Path,
    id: Option<&str>,
    rest: &[String],
) -> Result<(), String> {
    use gm_core::driver::DriverFactory;
    use gm_core::frame::{DisplayFrame, FrameKind};
    use gm_json::Value;

    let Some(id) = id else {
        return Err(
            "用法: cooler plugin probe <id> [--plugin-dir DIR] [--json] [--frames N]".into(),
        );
    };
    let frames: usize = match flag(rest, "--frames") {
        Some(value) => value
            .parse()
            .map_err(|_| "--frames 需要 0..=200 的整数".to_string())?,
        None => 0,
    };
    if frames > 200 {
        return Err("--frames 最多 200：probe 是体检，不是压测".into());
    }
    let set = gm_plugin::discover_all(&plugin_roots(dir));
    let manifest = set
        .manifests
        .iter()
        .find(|manifest| manifest.id == id)
        .ok_or_else(|| {
            format!(
                "插件目录 {} 里没有 `{id}`",
                set.roots
                    .iter()
                    .map(|root| root.display().to_string())
                    .collect::<Vec<_>>()
                    .join(" / ")
            )
        })?;
    if manifest.kind != gm_plugin::PluginKind::Driver {
        return Err(format!(
            "`{id}` 是 {} 插件；只有 kind = \"driver\" 可以做 probe",
            manifest.kind.as_str()
        ));
    }
    let spec = manifest
        .driver
        .as_ref()
        .ok_or_else(|| format!("`{id}` 缺少 [driver] 配置段"))?;
    let plugin_dir = manifest
        .dir
        .clone()
        .unwrap_or_else(|| dir.join(&manifest.id));
    let executable = gm_plugin::resolve_executable(&plugin_dir, spec)
        .map_err(|message| format!("{id}: {message}"))?;

    let descriptor = gm_core::device::DeviceDescriptor::new(
        gm_core::device::UsbId::new(spec.vid.unwrap_or(0), spec.pid.unwrap_or(0)),
        &manifest.name,
        &manifest.id,
        0,
    );
    let factory = gm_sidecar::SidecarFactory::new(&manifest.id, executable.clone(), spec);
    let mut driver = factory.create();
    let started = std::time::Instant::now();
    driver
        .connect(&descriptor)
        .map_err(|error| format!("`{id}` 连接失败: {error}"))?;
    let capabilities = driver
        .capabilities()
        .map_err(|error| format!("`{id}` 能力查询失败: {error}"))?;
    // 默认不推帧：probe 对真实设备只做只读体检（AGENTS.md 硬规则 5）。有些驱动
    // 的 `begin_session` 本身就会写设备（例如先发一条开流命令），所以零帧 probe
    // 不能调用它；只有 `--frames` 这条显式选择才做会话初始化并推帧。
    if frames > 0 {
        driver
            .begin_session()
            .map_err(|error| format!("`{id}` 会话初始化失败: {error}"))?;
    }

    // --frames 是显式选择，用于在没有硬件的机器上验证 submit → 回执这条契约。
    let mut receipts = Vec::with_capacity(frames);
    for index in 0..frames {
        let payload = fake_jpeg(512, index as u32 + 1);
        let frame = DisplayFrame::new(FrameKind::Video, payload, index as u64 + 1);
        let receipt = driver
            .submit(&frame)
            .map_err(|error| format!("`{id}` 第 {} 帧提交失败: {error}", index + 1))?;
        receipts.push(receipt);
    }
    let elapsed = started.elapsed();
    driver.disconnect().ok();

    if has(rest, "--json") {
        let value = Value::object([
            ("ok", Value::bool(true)),
            ("id", Value::string(&manifest.id)),
            (
                "executable",
                Value::string(executable.display().to_string()),
            ),
            ("match", Value::string(match_rule_text(spec))),
            ("confidence", Value::string(spec.confidence.as_str())),
            ("elapsed_ms", Value::number(elapsed.as_secs_f64() * 1000.0)),
            (
                "capabilities",
                gm_sidecar::protocol::capabilities_value(&capabilities),
            ),
            (
                "frames",
                Value::array(receipts.iter().map(|receipt| {
                    Value::object([
                        ("bytes", Value::number(receipt.bytes as f64)),
                        ("packets", Value::number(receipt.packets as f64)),
                        ("elapsed_us", Value::number(receipt.elapsed_us as f64)),
                        ("acknowledged", Value::bool(receipt.acknowledged)),
                    ])
                })),
            ),
        ]);
        println!("{}", value.to_json_pretty());
        return Ok(());
    }

    println!("== sidecar 驱动 {} ==", manifest.id);
    println!("  可执行: {}", executable.display());
    println!(
        "  匹配: {} · 置信度: {} · 探测耗时: {:.1} ms",
        match_rule_text(spec),
        spec.confidence.as_str(),
        elapsed.as_secs_f64() * 1000.0
    );
    println!(
        "  面板: {}x{} · {:?} · {} fps（上限 {}）· {}",
        capabilities.width,
        capabilities.height,
        capabilities.formats,
        capabilities.preferred_fps,
        capabilities.max_fps,
        if capabilities.unverified {
            "未验证（侧车自报）"
        } else {
            "已声明为实测"
        }
    );
    if receipts.is_empty() {
        println!("  ✓ 握手、能力查询完成（未写设备），已断开");
    } else {
        let bytes: usize = receipts.iter().map(|receipt| receipt.bytes).sum();
        let acknowledged = receipts.iter().all(|receipt| receipt.acknowledged);
        println!(
            "  ✓ 已提交 {} 帧 / {} 字节（acknowledged={}），已断开",
            receipts.len(),
            bytes,
            acknowledged
        );
        println!("  注意: --frames 会向真实设备推测试图；默认 probe 不写设备");
    }
    Ok(())
}
