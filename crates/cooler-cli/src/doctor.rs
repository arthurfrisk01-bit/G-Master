//! `cooler doctor`：一键自检（配置、插件、渲染、指标、驱动、USB、可写）。

use crate::flags::has;
use crate::host::load_host_lenient;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckStatus {
    Ok,
    Warn,
    Fail,
}

impl CheckStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Warn => "WARN",
            Self::Fail => "FAIL",
        }
    }

    fn json(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Warn => "warn",
            Self::Fail => "fail",
        }
    }
}

pub(crate) struct Check {
    pub(crate) name: &'static str,
    pub(crate) status: CheckStatus,
    pub(crate) detail: String,
}

/// `cooler doctor`：把所有"能不能跑"的前提一次查完，输出人能看、脚本也能读。
///
/// 只有 FAIL 让退出码非零；WARN 表示平台能力缺失（例如容器里没有风扇传感器），
/// 不影响 mock 链路和其余功能。检查本身绝不写设备、不覆盖配置。
pub(crate) fn cmd_doctor(rest: &[String]) -> Result<(), String> {
    use gm_json::Value;

    let mut checks = Vec::new();
    checks.push(Check {
        name: "平台",
        status: CheckStatus::Ok,
        detail: format!(
            "{} {} · cooler {} · {}",
            std::env::consts::OS,
            std::env::consts::ARCH,
            env!("CARGO_PKG_VERSION"),
            if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            }
        ),
    });

    // 统一走组合根：插件 → Catalog → 配置（损坏时保留错误，便于诊断/修复）。
    let host = load_host_lenient(rest);

    // 配置
    let path = host
        .loaded
        .path
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "（未确定）".into());
    let (status, detail) = match &host.config_error {
        Some(error) => (CheckStatus::Fail, error.to_string()),
        None if !host.loaded.warnings.is_empty() => (
            CheckStatus::Warn,
            format!("{path} · {}", host.loaded.warnings.join("；")),
        ),
        None => (CheckStatus::Ok, path),
    };
    checks.push(Check {
        name: "配置",
        status,
        detail,
    });

    checks.push(check_plugins(
        host.plugin_dirs(),
        &host.plugins,
        &host.plugin_errors,
    ));

    let catalog = &host.catalog;

    // 渲染：五个场景都真渲染一遍，确认画布与编码器可用。
    let sample = gm_render::DemoProvider::new().sample_at(1.0);
    let size = gm_render::Size::square(240);
    let theme = gm_render::Theme::dark();
    let mut rendered = 0usize;
    let mut failures = Vec::new();
    for scene in catalog.scene_names() {
        match catalog.render(scene, size, &sample, &theme) {
            Some(canvas) => match canvas.encode_png() {
                Ok(bytes) if !bytes.is_empty() => rendered += 1,
                Ok(_) => failures.push(format!("{scene}: PNG 为空")),
                Err(error) => failures.push(format!("{scene}: {error}")),
            },
            None => failures.push(format!("{scene}: 渲染返回 None")),
        }
    }
    checks.push(Check {
        name: "渲染",
        status: if failures.is_empty() {
            CheckStatus::Ok
        } else {
            CheckStatus::Fail
        },
        detail: if failures.is_empty() {
            format!("{} 个场景渲染并编码成功（240×240 PNG）", rendered)
        } else {
            failures.join("；")
        },
    });

    // 真实指标
    checks.push(check_metrics());

    // 驱动：全部来自插件（用户目录 + 随发行包附带的目录），宿主没有内置真实驱动。
    checks.push(check_drivers(&host));

    // USB 枚举（平台能力，gm-usb）+ 有多少设备被驱动认领
    checks.push(check_usb(&host));

    // 配置目录可写（只在已有配置路径时检查，避免凭空创建目录）
    let target = host
        .loaded
        .path
        .as_ref()
        .and_then(|path| path.parent().map(|parent| parent.to_path_buf()));
    checks.push(check_writable(target.as_deref()));

    let ok = checks
        .iter()
        .filter(|c| c.status == CheckStatus::Ok)
        .count();
    let warn = checks
        .iter()
        .filter(|c| c.status == CheckStatus::Warn)
        .count();
    let fail = checks
        .iter()
        .filter(|c| c.status == CheckStatus::Fail)
        .count();
    let all_ok = fail == 0;

    if has(rest, "--json") {
        let value = Value::object([
            ("ok", Value::bool(all_ok)),
            (
                "checks",
                Value::array(checks.iter().map(|check| {
                    Value::object([
                        ("name", Value::string(check.name)),
                        ("status", Value::string(check.status.json())),
                        ("detail", Value::string(&check.detail)),
                    ])
                })),
            ),
            (
                "summary",
                Value::object([
                    ("ok", Value::number(ok as f64)),
                    ("warn", Value::number(warn as f64)),
                    ("fail", Value::number(fail as f64)),
                ]),
            ),
        ]);
        println!("{}", value.to_json_pretty());
    } else {
        println!("== G-Master doctor ==");
        for check in &checks {
            println!(
                "  [{}] {:<6} {}",
                check.status.label(),
                check.name,
                check.detail
            );
        }
        println!();
        println!("  结果: {ok} 项通过 / {warn} 项警告 / {fail} 项失败");
        if warn > 0 {
            println!("  警告通常表示当前机器缺少传感器或 USB 后端，不影响 mock/渲染链路。");
        }
    }

    if fail > 0 {
        Err(format!("{fail} 项自检失败"))
    } else {
        Ok(())
    }
}

fn check_metrics() -> Check {
    if !gm_metrics::SystemProvider::supported() {
        return Check {
            name: "指标",
            status: CheckStatus::Warn,
            detail: "当前平台没有真实指标后端（仅 Linux）".into(),
        };
    }
    let mut provider = gm_metrics::SystemProvider::new().with_poll_interval(Duration::ZERO);
    provider.sample();
    std::thread::sleep(Duration::from_millis(120));
    let sample = provider.sample();
    let sources = provider.probe_sources();
    let unavailable: Vec<&str> = sources
        .iter()
        .filter(|row| !row.available)
        .map(|row| row.name)
        .collect();
    let status = if sample.mem_total_gib <= 0.0 {
        CheckStatus::Fail
    } else if unavailable.len() > 1 {
        CheckStatus::Warn
    } else {
        CheckStatus::Ok
    };
    let detail = format!(
        "CPU {:.0}% · {:.1} C · 内存 {:.1}/{:.0} GiB · 不可用: {}",
        sample.cpu_percent,
        sample.cpu_temp_c,
        sample.mem_used_gib,
        sample.mem_total_gib,
        if unavailable.is_empty() {
            "无".to_string()
        } else {
            unavailable.join(", ")
        }
    );
    Check {
        name: "指标",
        status,
        detail,
    }
}

fn check_plugins(
    dirs: &[std::path::PathBuf],
    set: &gm_plugin::PluginSet,
    errors: &[gm_plugin::PluginError],
) -> Check {
    if dirs.is_empty() {
        return Check {
            name: "插件",
            status: CheckStatus::Warn,
            detail: "无法确定插件目录（--plugin-dir / GMASTER_PLUGIN_DIR / 平台默认）".into(),
        };
    }
    let detail = format!(
        "{} · {}",
        dirs.iter()
            .map(|dir| dir.display().to_string())
            .collect::<Vec<_>>()
            .join(" + "),
        set.summary()
    );
    if errors.is_empty() {
        Check {
            name: "插件",
            status: CheckStatus::Ok,
            detail,
        }
    } else {
        Check {
            name: "插件",
            status: CheckStatus::Warn,
            detail: format!("{detail}；例如 {}", errors[0]),
        }
    }
}

pub(crate) fn check_drivers(host: &gm_host::Host) -> Check {
    let sources = host.driver_sources();
    let mut dirs: Vec<String> = Vec::new();
    for (_, dir) in &sources {
        let dir = dir.display().to_string();
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    if sources.is_empty() {
        return Check {
            name: "驱动",
            status: CheckStatus::Warn,
            detail: format!(
                "没有已注册的驱动插件（已扫描: {}）；真机 runtime 无法认领设备，mock/渲染不受影响",
                host.plugin_dirs()
                    .iter()
                    .map(|dir| dir.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
    }
    Check {
        name: "驱动",
        status: CheckStatus::Ok,
        detail: format!(
            "已注册 {} 个驱动（{}），来自 {}",
            sources.len(),
            sources
                .iter()
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            dirs.join(", ")
        ),
    }
}

fn check_usb(host: &gm_host::Host) -> Check {
    if !gm_host::Host::usb_backend_enabled() {
        return Check {
            name: "USB",
            status: CheckStatus::Warn,
            detail: "本构建没有 USB 枚举后端".into(),
        };
    }
    match gm_host::Host::usb_candidates() {
        Ok(devices) => {
            let registry = host.driver_registry(true, false);
            let claimed = devices
                .iter()
                .filter(|device| !registry.matches(&device.descriptor).is_empty())
                .count();
            Check {
                name: "USB",
                status: CheckStatus::Ok,
                detail: format!(
                    "{} 个 USB 设备，其中被驱动插件认领 {claimed} 个",
                    devices.len()
                ),
            }
        }
        Err(error) => Check {
            name: "USB",
            status: CheckStatus::Warn,
            detail: format!("{error}（不影响 mock/渲染）"),
        },
    }
}

fn check_writable(dir: Option<&std::path::Path>) -> Check {
    let Some(dir) = dir else {
        return Check {
            name: "可写",
            status: CheckStatus::Warn,
            detail: "没有配置目录可检查".into(),
        };
    };
    // 目录不存在是首次运行的正常状态；能创建出来就算可写。
    if let Err(error) = std::fs::create_dir_all(dir) {
        return Check {
            name: "可写",
            status: CheckStatus::Fail,
            detail: format!("无法创建 {}: {error}", dir.display()),
        };
    }
    let probe = dir.join(format!(".gm-doctor-{}", std::process::id()));
    let result = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&probe);
    match result {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            Check {
                name: "可写",
                status: CheckStatus::Ok,
                detail: format!("{} 可写", dir.display()),
            }
        }
        Err(error) => Check {
            name: "可写",
            status: CheckStatus::Fail,
            detail: format!("{} 不可写: {error}", dir.display()),
        },
    }
}
