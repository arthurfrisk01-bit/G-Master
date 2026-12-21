//! `cooler plugin`：插件发现、列出、探针与驱动骨架生成。

pub(crate) mod new;

mod probe;

use crate::flags::{has, positionals};
use crate::host::{plugin_dir, plugin_roots};

use self::new::cmd_plugin_new;
use self::probe::cmd_plugin_probe;

pub(crate) fn cmd_plugin(rest: &[String]) -> Result<(), String> {
    use gm_json::Value;

    let args = positionals(rest);
    let sub = args.first().copied().unwrap_or("list");
    let Some(dir) = plugin_dir(rest) else {
        return Err("无法确定插件目录：请用 --plugin-dir 指定，或设置 GMASTER_PLUGIN_DIR".into());
    };
    match sub {
        "path" => {
            println!("{}", dir.display());
            Ok(())
        }
        "list" => {
            let set = gm_plugin::discover_all(&plugin_roots(&dir));
            if has(rest, "--json") {
                let value = Value::object([
                    ("ok", Value::bool(set.errors.is_empty())),
                    ("dir", Value::string(dir.display().to_string())),
                    (
                        "dirs",
                        Value::array(
                            set.roots
                                .iter()
                                .map(|root| Value::string(root.display().to_string())),
                        ),
                    ),
                    (
                        "plugins",
                        Value::array(set.manifests.iter().map(|manifest| {
                            let mut fields = vec![
                                ("id", Value::string(&manifest.id)),
                                (
                                    "path",
                                    Value::string(
                                        manifest
                                            .dir
                                            .as_ref()
                                            .map(|dir| dir.display().to_string())
                                            .unwrap_or_default(),
                                    ),
                                ),
                                ("name", Value::string(&manifest.name)),
                                ("version", Value::string(&manifest.version)),
                                ("kind", Value::string(manifest.kind.as_str())),
                                ("description", Value::string(&manifest.description)),
                            ];
                            if let Some(driver) = &manifest.driver {
                                fields.push((
                                    "driver",
                                    Value::object([
                                        (
                                            "executable",
                                            Value::string(driver.executable.display().to_string()),
                                        ),
                                        ("transport", Value::string(driver.transport.as_str())),
                                        ("match", Value::string(match_rule_text(driver))),
                                        ("confidence", Value::string(driver.confidence.as_str())),
                                    ]),
                                ));
                            }
                            Value::object(fields)
                        })),
                    ),
                    (
                        "errors",
                        Value::array(
                            set.errors
                                .iter()
                                .map(|error| Value::string(error.to_string())),
                        ),
                    ),
                ]);
                println!("{}", value.to_json_pretty());
                return Ok(());
            }
            println!("== G-Master plugins ==");
            for (index, root) in set.roots.iter().enumerate() {
                println!(
                    "  目录: {}{}",
                    root.display(),
                    if index == 0 {
                        ""
                    } else {
                        "（随发行包附带）"
                    }
                );
            }
            if set.manifests.is_empty() {
                println!("  （没有插件）");
            }
            for manifest in &set.manifests {
                println!(
                    "  [{}] {:<24} {:<8} {} · {}",
                    manifest.kind.as_str(),
                    manifest.id,
                    manifest.version,
                    manifest.name,
                    manifest.description
                );
                if let Some(driver) = &manifest.driver {
                    println!(
                        "       执行: {} · 匹配: {} · 置信度: {}",
                        driver.executable.display(),
                        match_rule_text(driver),
                        driver.confidence.as_str()
                    );
                }
            }
            for shadowed in &set.shadowed {
                println!(
                    "  [覆盖] {} 被用户目录里的同 id 插件覆盖",
                    shadowed.display()
                );
            }
            for error in &set.errors {
                println!("  [错误] {error}");
            }
            println!("  {}", set.summary());
            if set.errors.is_empty() {
                Ok(())
            } else {
                Err(format!("{} 个插件有问题", set.errors.len()))
            }
        }
        "probe" => cmd_plugin_probe(&dir, args.get(1).copied(), rest),
        "new" => cmd_plugin_new(args.get(1).copied(), rest),
        other => Err(format!(
            "未知 plugin 子命令 `{other}`，可用: list / path / probe / new"
        )),
    }
}

pub(crate) fn match_rule_text(driver: &gm_plugin::DriverSpec) -> String {
    if driver.match_any {
        return "任意设备".into();
    }
    match (driver.vid, driver.pid) {
        (Some(vid), Some(pid)) => format!("{vid:04x}:{pid:04x}"),
        (Some(vid), None) => format!("{vid:04x}:*"),
        (None, Some(pid)) => format!("*:{pid:04x}"),
        (None, None) => "未声明".into(),
    }
}
