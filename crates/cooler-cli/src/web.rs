//! `cooler web`：本地 Studio 控制台（预览 + JSON API + 内嵌界面）。

use crate::flags::{flag, has};
use crate::host::{load_host, open_logger};
use std::time::Duration;

/// 本地 Studio 控制台：渲染循环 + JSON API + 内嵌浏览器界面。
///
/// 控制台只预览，不打开 USB 设备；真机推流仍走 `runtime`。这样浏览器里
/// 怎么改场景都不会写设备，也不会和官方应用抢 USB。
pub(crate) fn cmd_web(rest: &[String]) -> Result<(), String> {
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
