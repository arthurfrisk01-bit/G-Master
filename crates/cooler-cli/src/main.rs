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

mod config;
mod doctor;
mod flags;
mod host;
mod list;
mod metrics;
mod plugin;
mod render;
mod runtime;
mod studio;
#[cfg(test)]
mod tests;
mod web;

use std::process::ExitCode;

use crate::config::cmd_config;
use crate::doctor::cmd_doctor;
use crate::list::cmd_list;
use crate::metrics::cmd_metrics;
use crate::plugin::cmd_plugin;
use crate::runtime::cmd_runtime;
use crate::studio::cmd_studio;
use crate::web::cmd_web;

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
