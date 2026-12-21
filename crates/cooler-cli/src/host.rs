//! 运行上下文：组合根选项、Host 加载、插件目录与日志打开。

use crate::flags::flag;

/// `--mock` 运行用的中性描述符：pid.codes 的测试 VID，不对应任何真实产品。
pub(crate) const MOCK_VID: u16 = 0x1209;
pub(crate) const MOCK_PID: u16 = 0x0001;
pub(crate) const MOCK_VENDOR: &str = "Acme";
pub(crate) const MOCK_MODEL: &str = "TestPanel";

/// 打开日志文件；未传 `--log` 时返回一个什么都不写的 logger。
pub(crate) fn open_logger(rest: &[String]) -> gm_log::Logger {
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

pub(crate) fn load_host(rest: &[String]) -> Result<gm_host::Host, String> {
    gm_host::Host::load(host_options(rest)).map_err(|error| error.to_string())
}

/// 配置损坏时仍可继续的诊断/修复路径（config show/init/reset、doctor）。
pub(crate) fn load_host_lenient(rest: &[String]) -> gm_host::Host {
    gm_host::Host::load_lenient(host_options(rest))
}

pub(crate) fn plugin_dir(rest: &[String]) -> Option<std::path::PathBuf> {
    flag(rest, "--plugin-dir")
        .map(std::path::PathBuf::from)
        .or_else(gm_plugin::default_dir)
}

/// 插件子命令扫描的目录：用户目录在前，随发行包附带的目录在后（同 id 用户优先）。
/// 与 `gm_host::Host` 的装配顺序一致。
pub(crate) fn plugin_roots(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut roots = vec![dir.to_path_buf()];
    if let Some(bundled) = gm_plugin::bundled_dir() {
        if bundled != dir {
            roots.push(bundled);
        }
    }
    roots
}
