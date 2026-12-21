//! `cooler config`：查看、生成和修改配置。

use crate::flags::{has, positionals};
use crate::host::load_host_lenient;

/// `cooler config` 查看、生成和修改配置。所有子命令都接受 `--config FILE`。
pub(crate) fn cmd_config(rest: &[String]) -> Result<(), String> {
    let host = load_host_lenient(rest);
    host.report_plugin_errors();
    if let Some(error) = &host.config_error {
        eprintln!("配置错误: {error}");
    }
    let loaded = &host.loaded;
    let args = positionals(rest);
    let sub = args.first().copied().unwrap_or("show");

    match sub {
        "show" => {
            print_config(loaded);
            Ok(())
        }
        "path" => {
            match &loaded.path {
                Some(path) => println!("{}", path.display()),
                None => println!("（无法确定配置路径，请用 --config 指定）"),
            }
            Ok(())
        }
        "init" => {
            let Some(path) = &loaded.path else {
                return Err("无法确定配置路径，请用 --config 指定".into());
            };
            if path.exists() && !has(rest, "--force") {
                return Err(format!(
                    "{} 已存在；用 `cooler config set` 修改，或加 --force 覆盖",
                    path.display()
                ));
            }
            gm_config::save_to_with(&loaded.config, path, &host.catalog)
                .map_err(|e| format!("写入配置失败: {e}"))?;
            println!("已生成 {}", path.display());
            Ok(())
        }
        "reset" => {
            let Some(path) = &loaded.path else {
                return Err("无法确定配置路径，请用 --config 指定".into());
            };
            let defaults = gm_config::Config::default();
            gm_config::save_to_with(&defaults, path, &host.catalog)
                .map_err(|e| format!("写入配置失败: {e}"))?;
            println!("已重置 {} 为默认值", path.display());
            Ok(())
        }
        "set" => {
            let (Some(key), Some(value)) = (args.get(1), args.get(2)) else {
                return Err("用法: cooler config set <section.key> <value>".into());
            };
            let Some(path) = &loaded.path else {
                return Err("无法确定配置路径，请用 --config 指定".into());
            };
            let mut config = loaded.config.clone();
            config
                .set_with(key, value, &host.catalog)
                .map_err(|e| format!("无法设置 {key}: {e}"))?;
            gm_config::save_to_with(&config, path, &host.catalog)
                .map_err(|e| format!("写入配置失败: {e}"))?;
            println!("{} = {}（已写入 {}）", key, value, path.display());
            Ok(())
        }
        other => Err(format!(
            "未知 config 子命令 `{other}`，可用: show / path / init / set / reset"
        )),
    }
}

fn print_config(loaded: &gm_config::Loaded) {
    println!("== G-Master config ==");
    match &loaded.path {
        Some(path) => println!(
            "  路径: {}{}",
            path.display(),
            if loaded.file_exists() {
                ""
            } else {
                "（不存在，使用默认值）"
            }
        ),
        None => println!("  路径: （未确定）"),
    }
    if !loaded.warnings.is_empty() {
        println!("  提示:");
        for warning in &loaded.warnings {
            println!("    - {warning}");
        }
    }
    println!();
    print!("{}", loaded.config.to_toml());
}
