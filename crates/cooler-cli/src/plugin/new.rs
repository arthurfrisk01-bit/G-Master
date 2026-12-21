//! `cooler plugin new`：生成驱动插件骨架（清单 + sidecar + README + evidence/）。

use crate::flags::{flag, has};

/// `cooler plugin new <id>`：生成驱动插件骨架（清单 + sidecar + README + evidence/）。
///
/// 生成物不依赖宿主仓库：Python 模板零依赖，Rust 模板只依赖 serde_json/base64。
/// 默认语言按平台选择（Windows 用 rust，其余用 py），因为 Windows 下宿主
/// 不能直接执行 .py。
pub(crate) fn cmd_plugin_new(id: Option<&str>, rest: &[String]) -> Result<(), String> {
    const VERSION: &str = "1.0.0";
    const TOML: &str = include_str!("../../templates/plugin.toml");
    const PY: &str = include_str!("../../templates/python_sidecar.py");
    const RUST_MAIN: &str = include_str!("../../templates/rust_sidecar/src/main.rs");
    const RUST_TOML: &str = include_str!("../../templates/rust_sidecar/Cargo.toml");
    const README: &str = include_str!("../../templates/plugin_readme.md");

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Lang {
        Py,
        Rust,
    }

    let Some(id) = id else {
        return Err(
            "用法: cooler plugin new <vendor.name> [--name NAME] [--vid 0x.. --pid 0x.. | --match-any] [--lang py|rust] [--out DIR]".into(),
        );
    };
    if !valid_plugin_id(id) {
        return Err(
            "插件 id 必须是 `vendor.name`：字母/数字/./_/-，长度 1..=64，不能以点开头或结尾".into(),
        );
    }

    let name = flag(rest, "--name").unwrap_or_else(|| id.to_string());
    let match_any = has(rest, "--match-any");
    let vid = flag(rest, "--vid")
        .map(|value| parse_usb_flag(&value, "--vid"))
        .transpose()?;
    let pid = flag(rest, "--pid")
        .map(|value| parse_usb_flag(&value, "--pid"))
        .transpose()?;
    if match_any && (vid.is_some() || pid.is_some()) {
        return Err("--match-any 与 --vid/--pid 互斥".into());
    }
    if !match_any && vid.is_none() && pid.is_none() {
        return Err("需要同时给 --vid 和 --pid，或用 --match-any 生成模拟器插件".into());
    }

    let confidence = flag(rest, "--confidence").unwrap_or_else(|| "low".into());
    if !matches!(confidence.as_str(), "low" | "medium" | "high") {
        return Err("--confidence 只能是 low / medium / high（manifest 不能自称 verified）".into());
    }

    let lang = match flag(rest, "--lang").as_deref() {
        Some("py") => Lang::Py,
        Some("rust") => Lang::Rust,
        Some(other) => return Err(format!("--lang 只能是 py / rust，得到 `{other}`")),
        // Windows 上 .py 不能被 CreateProcess 直接执行，默认给 Rust。
        None if cfg!(windows) => Lang::Rust,
        None => Lang::Py,
    };

    let width = parse_dim(rest, "--width", 480)?;
    let height = parse_dim(rest, "--height", 480)?;
    let fps: u32 = parse_dim(rest, "--fps", 24)?;
    if width > u16::MAX as u32 || height > u16::MAX as u32 {
        return Err("--width/--height 超出 u16".into());
    }

    let out = flag(rest, "--out")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("plugins").join(id));
    // 发现逻辑按目录名定位插件（root/<id>/plugin.toml），目录名必须等于 id。
    if out.file_name().and_then(|name| name.to_str()) != Some(id) {
        return Err(format!(
            "--out 的目录名必须是插件 id `{id}`（当前是 {}）；插件按目录名被发现",
            out.display()
        ));
    }
    let plugin_root = out
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(|parent| parent.display().to_string())
        .unwrap_or_else(|| ".".into());
    let out_has_files = out.exists()
        && std::fs::read_dir(&out)
            .map(|mut entries| entries.next().is_some())
            .unwrap_or(false);
    if out_has_files && !has(rest, "--force") {
        return Err(format!(
            "{} 已存在且非空；确认要覆盖时加 --force",
            out.display()
        ));
    }
    std::fs::create_dir_all(out.join("bin"))
        .map_err(|error| format!("创建 {} 失败: {error}", out.display()))?;
    std::fs::create_dir_all(out.join("evidence"))
        .map_err(|error| format!("创建 {} 失败: {error}", out.join("evidence").display()))?;

    let module = id
        .rsplit('.')
        .next()
        .unwrap_or(id)
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect::<String>();
    let matcher = if match_any {
        "match_any = true".to_string()
    } else {
        let mut lines = Vec::new();
        if let Some(vid) = vid {
            lines.push(format!("vid = 0x{vid:04x}"));
        }
        if let Some(pid) = pid {
            lines.push(format!("pid = 0x{pid:04x}"));
        }
        lines.join("\n")
    };
    let executable = match lang {
        Lang::Py => format!("bin/{module}.py"),
        Lang::Rust if cfg!(windows) => format!("bin/{module}.exe"),
        Lang::Rust => format!("bin/{module}"),
    };
    let description = "新设备驱动（待填写）";

    let fill = |template: &str, pairs: &[(&str, String)]| -> String {
        let mut text = template.to_string();
        for (key, value) in pairs {
            text = text.replace(key, value);
        }
        text
    };

    let toml = fill(
        TOML,
        &[
            ("{{PLUGIN_ID}}", id.to_string()),
            ("{{PLUGIN_NAME}}", name.clone()),
            ("{{VERSION}}", VERSION.to_string()),
            ("{{DESCRIPTION}}", description.to_string()),
            ("{{EXECUTABLE}}", executable.clone()),
            ("{{MATCHER}}", matcher),
            ("{{CONFIDENCE}}", confidence),
        ],
    );
    std::fs::write(out.join("plugin.toml"), toml)
        .map_err(|error| format!("写 plugin.toml 失败: {error}"))?;

    let source = match lang {
        Lang::Py => {
            let source = format!("bin/{module}.py");
            let script = fill(
                PY,
                &[
                    ("{{PLUGIN_ID}}", id.to_string()),
                    ("{{PLUGIN_NAME}}", name.clone()),
                    ("{{WIDTH}}", width.to_string()),
                    ("{{HEIGHT}}", height.to_string()),
                    ("{{FPS}}", fps.to_string()),
                ],
            );
            let path = out.join(&source);
            std::fs::write(&path, script)
                .map_err(|error| format!("写 {} 失败: {error}", path.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755));
            }
            if cfg!(windows) {
                eprintln!(
                    "警告: Windows 上宿主不能直接执行 .py；建议改用 --lang rust，或用 PyInstaller 打包成 .exe"
                );
            }
            source
        }
        Lang::Rust => {
            let rust_dir = out.join("rust_sidecar");
            std::fs::create_dir_all(rust_dir.join("src"))
                .map_err(|error| format!("创建 {} 失败: {error}", rust_dir.display()))?;
            let main = fill(
                RUST_MAIN,
                &[
                    ("{{PLUGIN_ID}}", id.to_string()),
                    ("{{PLUGIN_NAME}}", name.clone()),
                    ("{{WIDTH}}", width.to_string()),
                    ("{{HEIGHT}}", height.to_string()),
                    ("{{FPS}}", fps.to_string()),
                ],
            );
            let toml = fill(
                RUST_TOML,
                &[
                    ("{{PACKAGE}}", format!("{module}_sidecar")),
                    ("{{MODULE}}", module.clone()),
                    ("{{VERSION}}", VERSION.to_string()),
                ],
            );
            std::fs::write(rust_dir.join("Cargo.toml"), toml)
                .map_err(|error| format!("写 Cargo.toml 失败: {error}"))?;
            std::fs::write(rust_dir.join("src/main.rs"), main)
                .map_err(|error| format!("写 main.rs 失败: {error}"))?;
            "rust_sidecar/src/main.rs".to_string()
        }
    };

    let build = match lang {
        Lang::Py => {
            "无需构建；确保 `python3` 在 PATH 中（Windows 请改用 `--lang rust` 或 PyInstaller）。\n"
                .to_string()
        }
        Lang::Rust => {
            let copy = if cfg!(windows) {
                format!("copy rust_sidecar\\target\\release\\{module}.exe bin\\{module}.exe")
            } else {
                format!("cp rust_sidecar/target/release/{module} bin/{module}")
            };
            let built = format!(
                "rust_sidecar/target/release/{module}{}",
                if cfg!(windows) { ".exe" } else { "" }
            );
            format!(
                "```bash\ncargo build --release --manifest-path rust_sidecar/Cargo.toml\n{copy}\n```\n\n生成的 `{built}` 必须复制到 `{executable}`，清单里写的就是它。\n"
            )
        }
    };
    let readme = fill(
        README,
        &[
            ("{{PLUGIN_NAME}}", name.clone()),
            ("{{PLUGIN_ID}}", id.to_string()),
            ("{{BUILD}}", build),
            (
                "{{LIST_CMD}}",
                format!("cooler plugin list --plugin-dir {plugin_root}"),
            ),
            (
                "{{PROBE_CMD}}",
                format!("cooler plugin probe {id} --plugin-dir {plugin_root} --frames 3"),
            ),
            ("{{SOURCE}}", source),
        ],
    );
    std::fs::write(out.join("README.md"), readme)
        .map_err(|error| format!("写 README.md 失败: {error}"))?;
    std::fs::write(out.join("evidence/.gitkeep"), b"")
        .map_err(|error| format!("写 evidence 失败: {error}"))?;

    println!("已生成 {}", out.display());
    for entry in std::fs::read_dir(&out)
        .map_err(|error| format!("读取 {} 失败: {error}", out.display()))?
        .flatten()
    {
        println!("  {}", entry.path().display());
    }
    println!();
    if lang == Lang::Rust {
        println!("先构建并复制可执行文件，再运行 probe（见 README）。");
    }
    println!("下一步: cooler plugin probe {id} --plugin-dir {plugin_root} --frames 3");
    println!("流程与验收清单: docs/SOP-add-device.md");
    Ok(())
}

fn valid_plugin_id(id: &str) -> bool {
    id.len() <= 64
        && id.contains('.')
        && !id.starts_with('.')
        && !id.ends_with('.')
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}

fn parse_usb_flag(value: &str, flag_name: &str) -> Result<u16, String> {
    let value = value.trim();
    let parsed = if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        u16::from_str_radix(hex, 16)
    } else {
        value.parse::<u16>()
    };
    parsed.map_err(|_| format!("{flag_name} 需要 0x0000..=0xffff，得到 {value:?}"))
}

fn parse_dim(rest: &[String], name: &str, default: u32) -> Result<u32, String> {
    match flag(rest, name) {
        Some(value) => {
            let parsed: u32 = value
                .parse()
                .map_err(|_| format!("{name} 需要正整数，得到 {value:?}"))?;
            if parsed == 0 {
                return Err(format!("{name} 必须大于 0"));
            }
            Ok(parsed)
        }
        None => Ok(default),
    }
}
