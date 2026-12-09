//! `cooler` — G-Master 的命令行入口：诊断、预览、配置、插件与运行时。
//!
//! 刻意不引入 clap：这个工具要能静态链接、秒启动、在别人的机器上直接跑。
//!
//! ```text
//! cooler list                    列出所有 USB 设备，标出认领它的驱动插件
//! cooler doctor                  一键自检
//! cooler plugin list|probe|new   驱动 / 内容插件
//! cooler runtime --devices 4     并发运行时（每设备一条线程/队列，mock 演示）
//! cooler metrics                 打印真实系统指标与各传感器来源
//! ```
//!
//! CLI 不认识任何一款设备：真实驱动全部是插件（sidecar 进程），设备专用的
//! 体检 / 推流 / 原始字节诊断在各插件自己的可执行文件里。

use std::process::ExitCode;
use std::time::{Duration, Instant};

/// 原生窗口：Win32 + GDI+，只在 Windows 上有实现（非 Windows 的提示见 `cmd_gui`）。
#[cfg(target_os = "windows")]
mod gui;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_default();
    let rest: Vec<String> = args.collect();

    let result = match command.as_str() {
        "list" => cmd_list(&rest),
        "probe" | "push" | "selftest" | "raw" => Err(format!(
            "`cooler {command}` 已移除：设备专用诊断随驱动插件提供，\
             用插件自己的可执行文件运行（见 plugins/<id>/README.md）"
        )),
        "studio" => cmd_studio(&rest),
        "gui" => cmd_gui(&rest),
        "metrics" => cmd_metrics(&rest),
        "config" => cmd_config(&rest),
        "doctor" => cmd_doctor(&rest),
        "web" => cmd_web(&rest),
        "plugin" => cmd_plugin(&rest),
        "runtime" => cmd_runtime(&rest),
        "-V" | "--version" => {
            println!(
                "cooler {} ({} {})",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            Ok(())
        }
        "" | "-h" | "--help" | "help" => {
            print_help();
            Ok(())
        }
        other => {
            eprintln!("未知命令 `{other}`，用 --help 看用法");
            return ExitCode::FAILURE;
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("错误: {e}");
            ExitCode::FAILURE
        }
    }
}

fn print_help() {
    println!(
        "cooler - G-Master 显示运行时 v{}\n\
         \n\
         用法:\n  \
           cooler list [--plugin-dir DIR]  列出 USB 设备，标出认领它的驱动插件\n  \
           cooler studio [--scene S] [--out preview.png] [--real]\n                                 \
            渲染场景到 PNG/JPEG（无需硬件；--real 用真实指标）\n  \
           cooler metrics [--watch N] [--interval MS]\n                                 \
            打印真实系统指标与传感器来源\n  \
           cooler config [init|set K V|path|reset] [--config FILE]\n                                 \
            查看/生成/修改配置（默认 ~/.config/g-master/config.toml）\n  \
           cooler doctor [--json] [--config FILE]\n                                 \
            一键自检：配置、插件、渲染、指标、驱动、USB、目录可写\n  \
           cooler web [--real|--demo] [--bind ADDR] [--port N] [--open]\n                                 \
            本地 Studio 控制台（实时预览 + 指标 + 场景切换）\n  \
           cooler plugin [list|path|probe ID|new ID] [--plugin-dir DIR] [--json]\n                                 \
            发现/列出插件；probe 做握手/能力体检（--frames N 推测试帧）；new 生成驱动骨架\n  \
           cooler runtime [--mock] [--render] [--real|--demo] [--scene S]\n                                 \
            走完整运行时链路（registry→manager→驱动插件）推流\n  \
           cooler runtime --mock --devices N [--repeat N] [--fps N]\n                                 \
            多设备并发运行时（每设备独立线程 / 有界队列 / 看门狗）\n\
         \n\
         通用: --config FILE      指定配置文件（默认 ~/.config/g-master/config.toml）\n      \
               --plugin-dir DIR   用户插件目录（默认 GMASTER_PLUGIN_DIR / 平台数据目录）\n\
         \n\
         驱动插件还会从随发行包附带的目录加载（<cooler 所在目录>/../plugins，\n\
         或 GMASTER_BUNDLED_PLUGIN_DIR）；同 id 时用户目录优先。\n\
         设备专用诊断（体检/推流/原始字节）在各驱动插件自己的可执行文件里。",
        env!("CARGO_PKG_VERSION")
    );
}

fn flag(rest: &[String], name: &str) -> Option<String> {
    rest.iter()
        .position(|a| a == name)
        .and_then(|i| rest.get(i + 1))
        .cloned()
}

fn has(rest: &[String], name: &str) -> bool {
    rest.iter().any(|a| a == name)
}

/// `--mock` 运行用的中性描述符：pid.codes 的测试 VID，不对应任何真实产品。
const MOCK_VID: u16 = 0x1209;
const MOCK_PID: u16 = 0x0001;
const MOCK_VENDOR: &str = "Acme";
const MOCK_MODEL: &str = "TestPanel";

// ---------------------------------------------------------------- list

/// 列出所有 USB 设备，并标出哪个已注册驱动（插件）认领它。
///
/// 宿主不认识任何型号：认领结果完全来自驱动插件清单里的 vid/pid 与置信度。
fn cmd_list(rest: &[String]) -> Result<(), String> {
    let host = load_host_lenient(rest);
    host.report_plugin_errors();
    let registry = host.driver_registry(true, false);
    let devices = gm_host::Host::usb_candidates().map_err(|error| error.to_string())?;
    println!(
        "{:<10} {:<22} {:<26} {:<20} {:<6} 驱动",
        "VID:PID", "产品", "序列号", "总线/端口", "速率"
    );
    println!("{}", "-".repeat(100));

    for candidate in &devices {
        let d = &candidate.device;
        let claim = match registry.select(&candidate.descriptor) {
            Some(selection) => format!(
                "{} ({:?}{})",
                selection.driver,
                selection.confidence,
                if selection.contested {
                    ", 有竞争"
                } else {
                    ""
                }
            ),
            None => "-".into(),
        };
        println!(
            "{:04X}:{:04X}  {:<22} {:<26} {:<20} {:<6} {}",
            d.vid,
            d.pid,
            truncate(d.product.as_deref().unwrap_or("-"), 22),
            truncate(d.serial.as_deref().unwrap_or("-"), 26),
            format!("{}:{}", d.bus, d.ports),
            d.speed,
            claim
        );
    }

    if devices.is_empty() {
        println!("(没有枚举到任何 USB 设备)");
    }
    println!(
        "\n注册驱动: {}",
        if registry.names().is_empty() {
            "（无；见 cooler plugin list）".to_string()
        } else {
            registry.names().join(", ")
        }
    );
    Ok(())
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

// ---------------------------------------------------------------- web（Studio 控制台）

/// 本地 Studio 控制台：渲染循环 + JSON API + 内嵌浏览器界面。
///
/// 控制台只预览，不打开 USB 设备；真机推流仍走 `runtime`。这样浏览器里
/// 怎么改场景都不会写设备，也不会和官方应用抢 USB。
fn cmd_web(rest: &[String]) -> Result<(), String> {
    let host = load_host(rest)?;
    host.report_plugin_errors();
    let loaded = &host.loaded;
    let mut config = loaded.config.clone();
    if let Some(bind) = flag(rest, "--bind") {
        config.web.bind = bind;
    }
    if let Some(port) = flag(rest, "--port") {
        let port: u16 = port
            .parse()
            .map_err(|_| "--port 需要 1..=65535 的整数".to_string())?;
        let host = config
            .web
            .bind
            .rsplit_once(':')
            .map(|(host, _)| host)
            .unwrap_or("127.0.0.1");
        config.web.bind = format!("{host}:{port}");
    }
    config
        .validate_with(&host.catalog)
        .map_err(|error| error.to_string())?;

    let explicit_real = has(rest, "--real");
    let demo_requested = has(rest, "--demo");
    if explicit_real && demo_requested {
        return Err("--real 和 --demo 互斥：只能选一个数据源".into());
    }
    let real = if explicit_real {
        true
    } else if demo_requested {
        false
    } else {
        gm_metrics::SystemProvider::supported()
    };
    if real && !gm_metrics::SystemProvider::supported() {
        return Err("真实指标采集目前只在 Linux 实现；Windows 后端（PDH/WMI）还没做".into());
    }
    for warning in &loaded.warnings {
        eprintln!("配置: {warning}");
    }

    let summary = (
        config.display.scene.clone(),
        config.display.theme.clone(),
        config.display.size,
        config.display.fps.min(15),
    );
    let settings = gm_web::Settings {
        config,
        config_path: loaded.path.clone(),
        config_warnings: loaded.warnings.clone(),
        catalog: host.catalog.clone(),
        real_metrics: real,
    };
    let logger = open_logger(rest);
    let server =
        gm_web::Server::start(settings).map_err(|error| format!("启动 Web 控制台失败: {error}"))?;
    let url = server.url();

    println!("== G-Master Studio 控制台 ==");
    println!("  地址: {url}");
    println!(
        "  数据源: {}",
        if real {
            "真实系统指标（本机）"
        } else {
            "演示数据（确定性曲线）"
        }
    );
    println!(
        "  面板: {}×{} · 预览 {} fps · 场景 {} · 主题 {}",
        summary.2, summary.2, summary.3, summary.0, summary.1
    );
    if let Some(path) = &loaded.path {
        println!("  配置: {}", path.display());
    }
    if !server.addr().ip().is_loopback() {
        println!("  警告: 监听地址不是回环地址，控制台会暴露给网络上的其他机器");
    }
    println!("  按 Ctrl+C 停止");
    logger.info(
        "web",
        format!("listening url={url} real={real} scene={}", summary.0),
    );
    if has(rest, "--open") {
        open_browser(&url);
    }

    // Ctrl+C 由系统终止进程；这里只需保持进程存活并让后台线程工作。
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

fn open_browser(url: &str) {
    let result = if cfg!(windows) {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    if result.is_err() {
        eprintln!("无法自动打开浏览器，请手动访问 {url}");
    }
}

// ---------------------------------------------------------------- doctor（自检）

#[derive(Clone, Copy, PartialEq, Eq)]
enum CheckStatus {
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

struct Check {
    name: &'static str,
    status: CheckStatus,
    detail: String,
}

/// `cooler doctor`：把所有"能不能跑"的前提一次查完，输出人能看、脚本也能读。
///
/// 只有 FAIL 让退出码非零；WARN 表示平台能力缺失（例如容器里没有风扇传感器），
/// 不影响 mock 链路和其余功能。检查本身绝不写设备、不覆盖配置。
fn cmd_doctor(rest: &[String]) -> Result<(), String> {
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

fn check_drivers(host: &gm_host::Host) -> Check {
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

/// 打开日志文件；未传 `--log` 时返回一个什么都不写的 logger。
fn open_logger(rest: &[String]) -> gm_log::Logger {
    match flag(rest, "--log") {
        Some(path) => match gm_log::Logger::file(&path) {
            Ok(logger) => {
                println!("  日志: {path}");
                logger
            }
            Err(error) => {
                eprintln!("日志: 无法打开 {path}: {error}");
                gm_log::Logger::disabled()
            }
        },
        None => gm_log::Logger::disabled(),
    }
}

// ---------------------------------------------------------------- 运行上下文

// 组合根在 gm-host：CLI 只负责把 flags 变成 HostOptions，再把 Host 交给各命令。
// 这样插件发现、Catalog 构建、配置校验和驱动注册只有一个实现。

fn host_options(rest: &[String]) -> gm_host::HostOptions {
    gm_host::HostOptions {
        config: flag(rest, "--config").map(std::path::PathBuf::from),
        plugin_dir: flag(rest, "--plugin-dir").map(std::path::PathBuf::from),
        // None → GMASTER_BUNDLED_PLUGIN_DIR，否则 <cooler 所在目录>/../plugins（存在时）。
        bundled_plugin_dir: None,
    }
}

fn load_host(rest: &[String]) -> Result<gm_host::Host, String> {
    gm_host::Host::load(host_options(rest)).map_err(|error| error.to_string())
}

/// 配置损坏时仍可继续的诊断/修复路径（config show/init/reset、doctor）。
fn load_host_lenient(rest: &[String]) -> gm_host::Host {
    gm_host::Host::load_lenient(host_options(rest))
}

fn plugin_dir(rest: &[String]) -> Option<std::path::PathBuf> {
    flag(rest, "--plugin-dir")
        .map(std::path::PathBuf::from)
        .or_else(gm_plugin::default_dir)
}

/// 插件子命令扫描的目录：用户目录在前，随发行包附带的目录在后（同 id 用户优先）。
/// 与 `gm_host::Host` 的装配顺序一致。
fn plugin_roots(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut roots = vec![dir.to_path_buf()];
    if let Some(bundled) = gm_plugin::bundled_dir() {
        if bundled != dir {
            roots.push(bundled);
        }
    }
    roots
}

// ---------------------------------------------------------------- plugin（插件清单）

fn cmd_plugin(rest: &[String]) -> Result<(), String> {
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

/// `cooler plugin new <id>`：生成驱动插件骨架（清单 + sidecar + README + evidence/）。
///
/// 生成物不依赖宿主仓库：Python 模板零依赖，Rust 模板只依赖 serde_json/base64。
/// 默认语言按平台选择（Windows 用 rust，其余用 py），因为 Windows 下宿主
/// 不能直接执行 .py。
fn cmd_plugin_new(id: Option<&str>, rest: &[String]) -> Result<(), String> {
    const VERSION: &str = "1.0.0";
    const TOML: &str = include_str!("../templates/plugin.toml");
    const PY: &str = include_str!("../templates/python_sidecar.py");
    const RUST_MAIN: &str = include_str!("../templates/rust_sidecar/src/main.rs");
    const RUST_TOML: &str = include_str!("../templates/rust_sidecar/Cargo.toml");
    const README: &str = include_str!("../templates/plugin_readme.md");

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

fn match_rule_text(driver: &gm_plugin::DriverSpec) -> String {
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

/// `cooler plugin probe <id>`：启动 sidecar、握手、读能力，然后断开。
///
/// 不推帧，所以对真实设备只会短暂打开会话；用于插件作者自检与
/// `doctor` 之外的快速排障。
fn cmd_plugin_probe(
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

// ---------------------------------------------------------------- config（配置）

/// `cooler config` 查看、生成和修改配置。所有子命令都接受 `--config FILE`。
fn cmd_config(rest: &[String]) -> Result<(), String> {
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

/// 只看位置参数：跳过 `--flag` 以及 `--config` 后面跟的路径。
fn positionals(rest: &[String]) -> Vec<&str> {
    let mut out = Vec::new();
    let mut index = 0;
    while index < rest.len() {
        let arg = rest[index].as_str();
        if arg == "--config" {
            index += 2;
            continue;
        }
        if arg.starts_with('-') {
            index += 1;
            continue;
        }
        out.push(arg);
        index += 1;
    }
    out
}

/// 主题解析：`--theme` > 配置文件 > dark；`--midnight` 作为旧别名保留。
fn resolve_theme(
    rest: &[String],
    config: &gm_config::Config,
    catalog: &gm_render::Catalog,
) -> Result<gm_render::Theme, String> {
    if has(rest, "--midnight") {
        return catalog
            .theme("midnight")
            .ok_or_else(|| "内置主题 `midnight` 缺失".to_string());
    }
    let name = flag(rest, "--theme").unwrap_or_else(|| config.display.theme.clone());
    catalog.theme(&name).ok_or_else(|| {
        format!(
            "未知主题 `{name}`，可选: {}",
            catalog.theme_names().join(", ")
        )
    })
}

// ---------------------------------------------------------------- 指标数据源

/// 帧循环的数据源：`Demo` 是确定性演示曲线，`Real` 读本机 /proc 与传感器。
///
/// demo 的 wall clock 用 `wall_base + at`：运行时时间正常前进，预览又能用
/// `--at` 复现同一帧。real 忽略 `at`，每帧按实际时钟采样（内部按秒节流）。
enum FrameMetrics {
    Demo {
        provider: gm_render::DemoProvider,
        wall_base: u64,
    },
    Real(Box<gm_metrics::SystemProvider>),
}

impl FrameMetrics {
    fn demo(wall_base: u64) -> Self {
        Self::Demo {
            provider: gm_render::DemoProvider::new(),
            wall_base,
        }
    }

    fn real_from_config(metrics: &gm_config::MetricsConfig) -> Result<Self, String> {
        Self::real_with(
            gm_metrics::SystemProvider::new()
                .with_poll_interval(Duration::from_secs_f32(metrics.poll_seconds))
                .with_history_len(metrics.history),
        )
    }

    /// Unthrottled variant for one-shot previews and diagnostics, where the
    /// caller wants two back-to-back readings to establish the CPU delta.
    fn real_live(metrics: &gm_config::MetricsConfig) -> Result<Self, String> {
        Self::real_with(
            gm_metrics::SystemProvider::new()
                .with_poll_interval(Duration::ZERO)
                .with_history_len(metrics.history),
        )
    }

    fn real_with(provider: gm_metrics::SystemProvider) -> Result<Self, String> {
        if !gm_metrics::SystemProvider::supported() {
            return Err("真实指标采集目前只在 Linux 实现；Windows 后端（PDH/WMI）还没做".into());
        }
        Ok(Self::Real(Box::new(provider)))
    }

    fn is_real(&self) -> bool {
        matches!(self, Self::Real(_))
    }

    fn label(&self) -> &'static str {
        if self.is_real() {
            if cfg!(windows) {
                "真实系统指标（Windows: GetSystemTimes / GlobalMemoryStatusEx / GetIfTable2）"
            } else {
                "真实系统指标（Linux /proc + sysfs）"
            }
        } else {
            "演示数据（确定性曲线）"
        }
    }

    fn sample(&mut self, at: f32) -> gm_render::Sample {
        match self {
            Self::Demo {
                provider,
                wall_base,
            } => provider.sample_with_wall(at, wall_base.saturating_add(at as u64)),
            Self::Real(provider) => provider.sample(),
        }
    }

    /// Take a first reading now and refresh it shortly after, so the very first
    /// rendered frame already has a valid CPU delta instead of 0 %.
    fn prime(&mut self) {
        if let Self::Real(provider) = self {
            provider.sample();
            std::thread::sleep(Duration::from_millis(120));
            provider.refresh();
        }
    }
}

// ---------------------------------------------------------------- metrics（真实系统指标）

/// 打印真实指标和每个传感器的来源：既是诊断工具，也是 `--real` 的数据证明。
///
/// 没有任何传感器时不是报错，而是逐行标注不可用——风扇、GPU 占用率在
/// 台式机 / 虚拟机 / 笔记本上本来就各不相同。
fn cmd_metrics(rest: &[String]) -> Result<(), String> {
    if !gm_metrics::SystemProvider::supported() {
        return Err("真实指标采集目前只在 Linux 实现；Windows 后端（PDH/WMI）还没做".into());
    }
    let host = load_host(rest)?;
    let config = host.config();
    let watch: u32 = flag(rest, "--watch")
        .and_then(|s| s.parse().ok())
        .unwrap_or(1)
        .clamp(1, 86_400);
    let interval_ms: u64 = flag(rest, "--interval")
        .and_then(|s| s.parse().ok())
        .unwrap_or((config.metrics.poll_seconds * 1000.0) as u64)
        .clamp(100, 60_000);

    let mut provider = gm_metrics::SystemProvider::new()
        .with_poll_interval(Duration::ZERO)
        .with_history_len(config.metrics.history);
    // Prime the CPU delta so a one-shot run does not report a fake 0 %.
    provider.sample();
    std::thread::sleep(Duration::from_millis(120));
    let sources = provider.probe_sources();
    let gpu_ok = sources.iter().any(|row| row.name == "GPU" && row.available);
    let fan_ok = sources
        .iter()
        .any(|row| row.name == "风扇" && row.available);

    println!("== G-Master metrics（真实系统指标）==");
    for row in &sources {
        println!(
            "  [{}] {:<8} {}",
            if row.available { "OK" } else { "--" },
            row.name,
            row.detail
        );
    }
    println!();

    for round in 0..watch {
        let sample = provider.sample();
        let gpu = if gpu_ok {
            format!("{:>3.0}% {:>4.1}C", sample.gpu_percent, sample.gpu_temp_c)
        } else {
            "  --     --".to_string()
        };
        let fan = if fan_ok {
            format!("{:>4} RPM", sample.fan_rpm)
        } else {
            "  --".to_string()
        };
        println!(
            "  [{}/{}] CPU {:>3.0}% {:>4.1}C | GPU {} | MEM {:.1}/{:.0} GiB | FAN {} | NET ↓{:.1} ↑{:.1} Mbps | UP {}",
            round + 1,
            watch,
            sample.cpu_percent,
            sample.cpu_temp_c,
            gpu,
            sample.mem_used_gib,
            sample.mem_total_gib,
            fan,
            sample.net_down_mbps,
            sample.net_up_mbps,
            gm_render::format_duration(sample.uptime_secs)
        );
        if round + 1 < watch {
            std::thread::sleep(Duration::from_millis(interval_ms));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- studio（M4 渲染引擎）

/// 渲染一个内置场景并写出图片：不需要设备，也不需要官方应用。
///
/// 这是 M4 "Display Studio" 的第一个入口：运行时链路里的解码/分包早已验证，
/// 这里补上它前面缺的一段——Widget 树 → 像素 → JPEG/PNG。
/// 原生窗口：在 Win32 窗口里实时预览面板帧（不走浏览器、不嵌 WebView）。
///
/// 帧率和设备一致地由 `gm-render` 渲染，指标来自真实系统采集。
#[allow(unused_variables)]
fn cmd_gui(rest: &[String]) -> Result<(), String> {
    const USAGE: &str = "用法: cooler gui [--scene <id>] [--width <px> --height <px>] \
[--page overview|scenes|devices|settings] [--screenshot <路径>] [--demo] [--hover x,y]";
    let mut scene: Option<String> = None;
    let mut width: Option<u32> = None;
    let mut height: Option<u32> = None;
    let mut page: Option<String> = None;
    let mut screenshot: Option<std::path::PathBuf> = None;
    let mut demo = false;
    let mut hover: Option<(f32, f32)> = None;
    let mut i = 0;
    while i < rest.len() {
        let value = || {
            rest.get(i + 1)
                .cloned()
                .ok_or_else(|| format!("`{}` 需要一个值，{USAGE}", rest[i]))
        };
        let mut step = 1;
        match rest[i].as_str() {
            "--scene" => {
                scene = Some(value()?);
                step = 2;
            }
            "--width" => {
                width = Some(parse_px(&value()?)?);
                step = 2;
            }
            "--height" => {
                height = Some(parse_px(&value()?)?);
                step = 2;
            }
            "--page" => {
                page = Some(value()?);
                step = 2;
            }
            "--screenshot" => {
                screenshot = Some(std::path::PathBuf::from(value()?));
                step = 2;
            }
            "--demo" => demo = true,
            "--hover" => {
                let raw = value()?;
                let (x, y) = raw
                    .split_once(',')
                    .ok_or_else(|| format!("--hover 需要 `x,y`，{USAGE}"))?;
                let x: f32 = x.trim().parse().map_err(|_| "hover x 无效".to_string())?;
                let y: f32 = y.trim().parse().map_err(|_| "hover y 无效".to_string())?;
                hover = Some((x, y));
                step = 2;
            }
            other => return Err(format!("未知参数 `{other}`，{USAGE}")),
        }
        i += step;
    }
    if page.as_deref().is_some_and(|id| !gui_page_known(id)) {
        return Err(format!(
            "未知页面 `{}`，可选 overview / scenes / devices / settings",
            page.unwrap_or_default()
        ));
    }

    let host = load_host_lenient(rest);
    host.report_plugin_errors();
    let config = host.config().clone();
    // 尺寸属于设备，不属于平台：没给就用配置里的 display.canvas()。
    let (w, h) = match (width, height) {
        (Some(w), Some(h)) => (w, h),
        (None, None) => config.display.canvas(),
        _ => return Err(format!("--width 与 --height 要一起给，{USAGE}")),
    };
    let scene = scene.unwrap_or_else(|| config.display.scene.clone());
    let registry = host.driver_registry(true, false);
    let driver_names: Vec<String> = registry.names().into_iter().map(String::from).collect();

    #[cfg(target_os = "windows")]
    {
        let init = gui::Init {
            catalog: host.catalog.clone(),
            scene,
            theme: config.display.theme.clone(),
            panel: (w, h),
            fps: config.display.fps,
            quality: config.display.quality,
            registry,
            driver_names,
            config_path: host.loaded.path.clone(),
            plugin_dir: host.plugin_dir.clone(),
            page,
            screenshot,
            demo,
            hover,
        };
        gui::run(init)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (scene, registry, driver_names, page, screenshot, demo, hover);
        Err(
            "`cooler gui` 只在 Windows 上可用：它是 Win32 + GDI+ 原生窗口，\
             不依赖浏览器或 WebView；其他平台请用 `cooler web`"
                .into(),
        )
    }
}

fn gui_page_known(id: &str) -> bool {
    matches!(
        id,
        "overview" | "home" | "scenes" | "studio" | "devices" | "settings"
    )
}

fn parse_px(text: &str) -> Result<u32, String> {
    match text.parse::<u32>() {
        Ok(v) if (16..=4096).contains(&v) => Ok(v),
        _ => Err(format!("像素值 `{text}` 无效，应在 16..=4096 之间")),
    }
}

fn cmd_studio(rest: &[String]) -> Result<(), String> {
    use gm_render::Size;

    let host = load_host(rest)?;
    host.report_plugin_errors();
    let catalog = &host.catalog;
    let loaded = &host.loaded;
    if has(rest, "--list") {
        println!("可用场景: {}", catalog.scene_names().join(", "));
        println!("可用主题: {}", catalog.theme_names().join(", "));
        return Ok(());
    }

    let config = &loaded.config;
    let scene_name = flag(rest, "--scene").unwrap_or_else(|| config.display.scene.clone());
    let size: u32 = flag(rest, "--size")
        .and_then(|s| s.parse().ok())
        .unwrap_or(config.display.size)
        .clamp(120, 1024);
    let quality: u8 = flag(rest, "--quality")
        .and_then(|s| s.parse().ok())
        .unwrap_or(config.display.quality)
        .clamp(1, 100);
    let out = flag(rest, "--out").unwrap_or_else(|| "preview.png".into());
    let theme = resolve_theme(rest, config, catalog)?;

    let at = flag(rest, "--at").and_then(|s| s.parse::<f32>().ok());
    let real = has(rest, "--real");
    if real && at.is_some() {
        return Err("--real 和 --at 互斥：真实指标没有可复现的时间点".into());
    }
    // `--at` 固定使用 demo 的演示时刻，保证同一帧可复现；否则用当前时间。
    let wall_base = if at.is_some() {
        gm_render::DEMO_WALL_SECS
    } else {
        gm_render::unix_now()
    };
    let mut source = if real {
        let mut real_source = FrameMetrics::real_live(&config.metrics)?;
        // 第一份 CPU 采样没有增量可算（显示 0%），先采一次再等一小段，
        // 让预览图里的数字是真实读数而不是初值。
        real_source.sample(0.0);
        std::thread::sleep(Duration::from_millis(120));
        real_source
    } else {
        FrameMetrics::demo(wall_base)
    };
    let sample = source.sample(at.unwrap_or(0.0));

    let canvas = catalog
        .render(&scene_name, Size::square(size), &sample, &theme)
        .ok_or_else(|| {
            format!(
                "未知场景 `{scene_name}`，可选: {}",
                catalog.scene_names().join(", ")
            )
        })?;
    let lower = out.to_ascii_lowercase();
    let (format, bytes) = if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        (
            "JPEG",
            canvas.encode_jpeg(quality).map_err(|e| e.to_string())?,
        )
    } else {
        ("PNG", canvas.encode_png().map_err(|e| e.to_string())?)
    };
    std::fs::write(&out, &bytes).map_err(|e| format!("写出 {out} 失败: {e}"))?;

    println!("== G-Master studio ==");
    println!("  数据源: {}", source.label());
    println!(
        "  场景 {scene_name}   {size}x{size}   {format}   {} 字节",
        bytes.len()
    );
    println!(
        "  CPU {:.0}%   {:.0} C   MEM {:.1}/{:.0} GiB   FAN {} RPM   UP {}",
        sample.cpu_percent,
        sample.cpu_temp_c,
        sample.mem_used_gib,
        sample.mem_total_gib,
        sample.fan_rpm,
        gm_render::format_duration(sample.uptime_secs)
    );
    println!("  已写出 {out}");
    Ok(())
}

/// 供运行时链路复用的渲染入口：一份采样 → JPEG。
fn render_jpeg(
    scene: &str,
    sample: &gm_render::Sample,
    width: u32,
    height: u32,
    quality: u8,
    theme: &gm_render::Theme,
    catalog: &gm_render::Catalog,
) -> Result<Vec<u8>, String> {
    let canvas = catalog
        .render(scene, gm_render::Size::new(width, height), sample, theme)
        .ok_or_else(|| {
            format!(
                "未知场景 `{scene}`，可选: {}",
                catalog.scene_names().join(", ")
            )
        })?;
    canvas
        .encode_jpeg(quality)
        .map_err(|e| format!("渲染帧编码失败: {e}"))
}

/// 生成一个结构合法的假 JPEG（SOI + 确定性伪随机字节），用于打通分包逻辑。
fn fake_jpeg(len: usize, seed: u32) -> Vec<u8> {
    let len = len.max(64);
    let mut out = Vec::with_capacity(len);
    out.extend_from_slice(&[0xFF, 0xD8]);
    let mut x = seed | 1;
    while out.len() < len {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        out.push((x >> 24) as u8);
    }
    out.truncate(len);
    out
}

// ---------------------------------------------------------------- runtime --devices（M3 并发）

/// 多设备并发演示：每台设备一条 worker 线程 + 一个有界帧队列。
///
/// 没有真机也能验证 M3 的核心承诺：一台设备卡住/出错不会拖住其他设备，
/// 队列有界、丢帧有计数、退出时全部 handle 释放。
fn cmd_runtime_concurrent(rest: &[String], devices: usize) -> Result<(), String> {
    let host = load_host(rest)?;
    use gm_core::device::{DeviceDescriptor, UsbId};
    use gm_core::frame::{DisplayFrame, FrameKind};
    use gm_runtime::{Runtime, RuntimeConfig};

    if !has(rest, "--mock") {
        return Err("--devices 目前只支持 --mock（真机并发需要多台设备）".into());
    }
    let devices = devices.clamp(1, 8);
    let frames: u64 = flag(rest, "--repeat")
        .and_then(|s| s.parse().ok())
        .unwrap_or(120);
    let fps: u64 = flag(rest, "--fps")
        .and_then(|s| s.parse().ok())
        .unwrap_or(host.config().display.fps as u64)
        .clamp(1, 60);

    let registry = host.driver_registry(false, true);
    let mut config = RuntimeConfig::realtime_display();
    config.queue_capacity = 4;
    config.tick = Duration::from_millis(10);
    let mut runtime = Runtime::with_config(registry, config);

    let mut ids = Vec::new();
    for index in 0..devices {
        let descriptor =
            DeviceDescriptor::new(UsbId::new(MOCK_VID, MOCK_PID), MOCK_VENDOR, MOCK_MODEL, 0)
                .with_serial(format!("MOCK-{index}"));
        let id = runtime
            .attach(descriptor)
            .map_err(|e| format!("第 {index} 台设备 attach 失败: {e}"))?;
        ids.push(id);
    }

    println!(
        "== G-Master 并发运行时（mock）==\n  设备: {}  每设备帧数: {}  目标: {} fps  队列: 4/设备",
        ids.len(),
        frames,
        fps
    );
    for snap in runtime.snapshots() {
        println!(
            "  {}  adapter={}  mock={}  state={}",
            snap.device.id,
            snap.device.adapter,
            snap.device.mock,
            snap.device.state.as_str()
        );
    }

    let jpeg = fake_jpeg(96 * 1024, 7);
    let interval = Duration::from_millis(1000 / fps);
    let started = Instant::now();
    for seq in 1..=frames {
        for id in &ids {
            runtime
                .submit(id, DisplayFrame::new(FrameKind::Video, jpeg.clone(), seq))
                .map_err(|e| format!("{id} 第 {seq} 帧入队失败: {e}"))?;
        }
        if seq % (fps * 5).max(1) == 0 {
            print_runtime_ticks(&runtime, seq, frames);
        }
        std::thread::sleep(interval);
    }

    // 给 worker 一点时间排空，然后关停并打印最终计数。
    std::thread::sleep(Duration::from_millis(300));
    println!("== 最终快照 ==");
    for snap in runtime.snapshots() {
        print_runtime_snapshot(&snap);
    }
    let secs = started.elapsed().as_secs_f64().max(0.000_001);
    runtime.shutdown();
    println!(
        "  已关闭 {} 个 worker（{:.1}s，{:.1} 帧/秒/设备）",
        ids.len(),
        secs,
        frames as f64 / secs
    );
    Ok(())
}

fn print_runtime_ticks(runtime: &gm_runtime::Runtime, seq: u64, total: u64) {
    let parts: Vec<String> = runtime
        .snapshots()
        .iter()
        .map(|snap| {
            format!(
                "{}:{}帧/丢{}",
                snap.device.id, snap.device.frames, snap.dropped
            )
        })
        .collect();
    println!("  [{seq}/{total}] {}", parts.join("  "));
}

fn print_runtime_snapshot(snap: &gm_runtime::RuntimeSnapshot) {
    println!(
        "  {}  state={}  frames={}  bytes={}  queued={}  dropped={}  recoveries={}  err={:?}",
        snap.device.id,
        snap.device.state.as_str(),
        snap.device.frames,
        snap.device.bytes,
        snap.queue_depth,
        snap.dropped,
        snap.recoveries,
        snap.device.last_error
    );
}

// ---------------------------------------------------------------- runtime（G-Master 运行时链路）

/// 走 gm-core 的完整链路推流：DriverRegistry → DeviceManager → DisplayDriver。
///
/// 这是 M1 交付物第 7 条（IPC 契约之前的 headless 入口）：
/// - `--mock`：通配 mock 驱动 + 假 JPEG，无硬件验证状态机与提交路径；
/// - 默认：枚举 USB，交给驱动插件认领并打开真机（需关闭设备的官方应用）。
///
/// 故意不在这里 new 出 USB：设备打开只发生在 adapter 的 connect() 里，
/// CLI 与未来 UI 一样，只通过 DeviceSession 的接口说话。
fn cmd_runtime(rest: &[String]) -> Result<(), String> {
    let host = load_host(rest)?;
    host.report_plugin_errors();
    let loaded = &host.loaded;
    let config = &loaded.config;
    let catalog = &host.catalog;
    if let Some(count) = flag(rest, "--devices") {
        let count: usize = count
            .parse()
            .map_err(|_| "--devices 需要正整数".to_string())?;
        return cmd_runtime_concurrent(rest, count);
    }
    use gm_core::device::UsbId;
    use gm_core::frame::DisplayFrame;
    use gm_core::manager::{DeviceManager, DeviceState};

    let repeat: usize = flag(rest, "--repeat")
        .and_then(|s| s.parse().ok())
        .unwrap_or(24);
    let mock = has(rest, "--mock");
    let fps: u32 = flag(rest, "--fps")
        .and_then(|s| s.parse().ok())
        .unwrap_or(config.display.fps)
        .clamp(1, 60);
    let quality: u8 = flag(rest, "--quality")
        .and_then(|s| s.parse().ok())
        .unwrap_or(config.display.quality)
        .clamp(1, 100);
    let scene_name = flag(rest, "--scene").unwrap_or_else(|| config.display.scene.clone());
    let fixed_frame = match flag(rest, "--file") {
        Some(path) => {
            let data = std::fs::read(&path).map_err(|e| format!("读取 {path} 失败: {e}"))?;
            if data.len() < 2 || data[0] != 0xFF || data[1] != 0xD8 {
                return Err(format!("{path} 不是 JPEG（缺 SOI 0xFFD8）"));
            }
            Some(data)
        }
        None => None,
    };
    let explicit_real = has(rest, "--real");
    let demo_requested = has(rest, "--demo");
    if explicit_real && demo_requested {
        return Err("--real 和 --demo 互斥：只能选一个数据源".into());
    }
    if explicit_real && fixed_frame.is_some() {
        return Err("--real 和 --file 互斥：只能选一个帧源".into());
    }
    // 1.0 起，真机 + Linux 默认使用真实指标；mock 或非 Linux 仍默认演示数据。
    let real = if explicit_real {
        true
    } else if demo_requested {
        false
    } else {
        !mock && gm_metrics::SystemProvider::supported()
    };
    // 真机默认渲染内置场景：之前真机链路推的是假 JPEG，只够验证提交路径。
    // mock 默认仍用假 JPEG，保持测试快；`--render` 可让 mock 也走真实渲染。
    let render_mode = fixed_frame.is_none() && (has(rest, "--render") || !mock || real);
    if render_mode && !catalog.has_scene(&scene_name) {
        return Err(format!(
            "未知场景 `{scene_name}`，可选: {}",
            catalog.scene_names().join(", ")
        ));
    }

    // mock 运行保持进程内；真机运行的驱动全部来自插件 sidecar。
    let registry = if mock {
        host.driver_registry(false, true)
    } else {
        host.driver_registry(true, false)
    };

    let mut mgr = DeviceManager::new(registry);
    println!(
        "== G-Master runtime ==\n  注册驱动: {}\n  模式: {}",
        mgr.registry().names().join(", "),
        if mock {
            "mock（无硬件）"
        } else {
            "真机（驱动插件）"
        }
    );
    if let Some(path) = &loaded.path {
        println!("  配置: {}", path.display());
    }
    for warning in &loaded.warnings {
        eprintln!("配置: {warning}");
    }

    // 1) 枚举 → 匹配。真机模式用平台枚举（gm-usb，经 gm-host）；mock 模式直接构造描述符。
    let descriptor = if mock {
        gm_core::device::DeviceDescriptor::new(
            UsbId::new(MOCK_VID, MOCK_PID),
            MOCK_VENDOR,
            MOCK_MODEL,
            0,
        )
        .with_serial("MOCK-RUNTIME")
    } else {
        // 枚举所有 USB 设备，但只有被某个已注册驱动认领的才进入运行时。
        // 不能再用内置型号表过滤：插件驱动的设备不在 `profiles()` 里。
        let devices = gm_host::Host::usb_candidates().map_err(|e| e.to_string())?;
        let mut claimed = Vec::new();
        for candidate in devices {
            let descriptor = candidate.descriptor;
            // Low 置信度（含 match_any 模拟器）不参与自动挑选：登记表里
            // 明确写着这种匹配"不能当支持"。用户仍可用 probe/管理器手动指定。
            let accepted = mgr
                .registry()
                .matches(&descriptor)
                .iter()
                .any(|m| m.confidence >= gm_core::device::MatchConfidence::Medium);
            if accepted {
                claimed.push(descriptor);
            }
        }
        if claimed.is_empty() {
            return Err(format!(
                "没有驱动认领的设备在线（注册驱动: {}）。\
                 驱动插件需要匹配的 vid/pid（Medium 以上置信度）；用 cooler list 查看认领情况",
                mgr.registry().names().join(", ")
            ));
        }
        claimed.remove(0)
    };

    // 2) 注册表仲裁：谁认领这台设备、置信度多少。
    let matches = mgr.registry().matches(&descriptor);
    for m in &matches {
        println!("  匹配: {} ({:?}) — {}", m.driver, m.confidence, m.reason);
    }

    // mock 模式只允许 mock 驱动接手（注册表里本来也只有 mock）。
    let selection = if mock {
        gm_core::driver::Selection {
            driver: "mock".into(),
            confidence: gm_core::device::MatchConfidence::Low,
            contested: true,
        }
    } else {
        mgr.registry()
            .select(&descriptor)
            .ok_or_else(|| "没有驱动认领这台设备".to_string())?
    };
    let id = mgr
        .claim_with(descriptor, &selection.driver)
        .map_err(|e| format!("claim 失败: {e}"))?;

    // 3) attach 剩余步骤：connect + begin_session + capabilities。
    mgr.session_mut(&id)
        .map_err(|e| format!("session 失败: {e}"))?
        .connect()
        .map_err(|e| format!("connect 失败: {e}"))?;
    let session = mgr.session(&id).unwrap();
    let caps = session.capabilities();
    println!(
        "  设备 {} 已就绪: {}x{} @ max {} fps（preferred {}）\n  状态: {}",
        id,
        caps.width,
        caps.height,
        caps.max_fps,
        caps.preferred_fps,
        session.state().as_str()
    );
    let panel = (caps.width as u32, caps.height as u32);

    // 4) 推帧。每帧走 sample → render → validate_for → adapter → 传输。
    let theme = resolve_theme(rest, config, catalog)?;
    let fallback_jpeg = fake_jpeg(96 * 1024, 7);
    let mut source = if real {
        let mut real_source = FrameMetrics::real_from_config(&config.metrics)?;
        real_source.prime();
        real_source
    } else {
        FrameMetrics::demo(gm_render::unix_now())
    };
    match (&fixed_frame, render_mode) {
        (Some(_), _) => println!("  帧源: --file JPEG"),
        (None, true) => println!(
            "  帧源: 场景 `{scene_name}`  {panel_w}x{panel_h} @ {fps} fps\n  数据: {}",
            source.label(),
            panel_w = panel.0,
            panel_h = panel.1
        ),
        (None, false) => println!("  帧源: 假 JPEG（只验证链路，不代表真实显示）"),
    }
    let logger = open_logger(rest);
    logger.info(
        "runtime",
        format!(
            "start mode={} scene={} source={} fps={} quality={} repeat={}",
            if mock {
                "mock"
            } else {
                selection.driver.as_str()
            },
            if render_mode {
                scene_name.as_str()
            } else {
                "-"
            },
            source.label(),
            fps,
            quality,
            repeat.max(1)
        ),
    );
    let interval = Duration::from_millis(1000 / fps as u64);
    let mut seq = 0u64;
    let started = Instant::now();
    let mut total_bytes = 0u64;
    let mut total_packets = 0u64;
    let mut rendered_bytes = 0u64;

    for i in 0..repeat.max(1) {
        let frame_started = Instant::now();
        seq += 1;
        let jpeg = if let Some(data) = &fixed_frame {
            data.clone()
        } else if render_mode {
            let at = i as f32 / fps as f32;
            let sample = source.sample(at);
            if real && i % fps as usize == 0 {
                println!(
                    "  [{}/{}] CPU {:.0}% {:.1}C  GPU {:.0}%  MEM {:.1}/{:.0} GiB  NET ↓{:.1} ↑{:.1} Mbps  UP {}",
                    i + 1,
                    repeat.max(1),
                    sample.cpu_percent,
                    sample.cpu_temp_c,
                    sample.gpu_percent,
                    sample.mem_used_gib,
                    sample.mem_total_gib,
                    sample.net_down_mbps,
                    sample.net_up_mbps,
                    gm_render::format_duration(sample.uptime_secs)
                );
            }
            let data = render_jpeg(
                &scene_name,
                &sample,
                panel.0,
                panel.1,
                quality,
                &theme,
                catalog,
            )?;
            rendered_bytes += data.len() as u64;
            data
        } else {
            fallback_jpeg.clone()
        };
        let frame = DisplayFrame::new(gm_core::frame::FrameKind::Video, jpeg, seq);
        let receipt = mgr
            .session_mut(&id)
            .unwrap()
            .submit(&frame)
            .map_err(|e| format!("第 {i} 帧提交失败: {e}"))?;
        total_bytes += receipt.bytes as u64;
        total_packets += receipt.packets as u64;
        if render_mode {
            // 渲染 + JPEG 编码本身要占时间；只补足剩余间隔，帧率才是目标值。
            std::thread::sleep(interval.saturating_sub(frame_started.elapsed()));
        }
    }

    let secs = started.elapsed().as_secs_f64().max(0.000_001);
    println!(
        "  推流 {} 帧: {} 包 / {} 字节 / {:.1} ms  ({:.1} MB/s)",
        repeat.max(1),
        total_packets,
        total_bytes,
        secs * 1000.0,
        total_bytes as f64 / secs / 1_048_576.0
    );
    if render_mode {
        println!(
            "  渲染 {} 帧，平均 {:.1} KB/帧（JPEG q{}）",
            repeat.max(1),
            rendered_bytes as f64 / repeat.max(1) as f64 / 1024.0,
            quality
        );
    }
    logger.info(
        "runtime",
        format!(
            "done frames={} packets={} bytes={} elapsed={:.1}s",
            repeat.max(1),
            total_packets,
            total_bytes,
            secs
        ),
    );

    // 5) 状态快照（未来 IPC 的形状）。
    for snap in mgr.snapshot() {
        println!(
            "  快照: {} adapter={} state={:?} frames={} bytes={} err={:?}",
            snap.id, snap.adapter, snap.state, snap.frames, snap.bytes, snap.last_error
        );
        assert_eq!(snap.state, DeviceState::Streaming);
    }

    mgr.disconnect_all();
    logger.info("runtime", "disconnected");
    println!("  已断开（真机屏幕恢复官方画面）");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
