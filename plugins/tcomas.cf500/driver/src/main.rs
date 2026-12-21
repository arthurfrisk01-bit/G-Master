//! `tcomas-cf500`：TCOMAS CF500（FLW 星珀）驱动插件的可执行文件。
//!
//! 无子命令时它是 sidecar：在 stdin/stdout 上讲 G-Master 驱动协议 v1
//! （`docs/protocol-sidecar.md`），由宿主按 `plugin.toml` 启动。stdout 只写协议行。
//!
//! 子命令：
//!
//! ```text
//! tcomas-cf500               sidecar 模式（宿主调用）
//! tcomas-cf500 selftest      用内存假设备跑完整分帧逻辑
//! tcomas-cf500 -V / --help   版本与用法
//! ```

use std::process::ExitCode;

use gm_core::device::{DeviceDescriptor, UsbId};
use gm_core::driver::DisplayDriver;
use gm_core::frame::{DisplayFrame, FrameKind};
use tcomas_cf500::testing::LoopbackTransport;
use tcomas_cf500::{
    Cf500Driver, DEVICE_NAME, DRIVER_NAME, CF500_PID, CF500_VID,
};

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_default();
    let rest: Vec<String> = args.collect();

    let result = match command.as_str() {
        "" => {
            let mut driver = Cf500Driver::new();
            gm_sidecar::serve(&mut driver, DEVICE_NAME)
                .map_err(|e| gm_core::error::Error::Transport(format!("stdio: {e}")))
        }
        "selftest" => cmd_selftest(&rest),
        "-V" | "--version" => {
            println!("tcomas-cf500 {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "-h" | "--help" | "help" => {
            print_help();
            Ok(())
        }
        other => {
            eprintln!("未知子命令 `{other}`，用 --help 看用法");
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
        "tcomas-cf500 {} - TCOMAS CF500 (FLW 星珀) 驱动插件\n\
         \n\
         无子命令: 作为 sidecar 讲 G-Master 驱动协议 v1（由宿主启动）\n\
         \n\
         诊断子命令:\n  \
           selftest   用内存假设备跑完整分帧逻辑\n\
         \n\
         登记型号: {:04X}:{:04X} {} ({})",
        env!("CARGO_PKG_VERSION"),
        CF500_VID,
        CF500_PID,
        DEVICE_NAME,
        DRIVER_NAME
    );
}

fn cmd_selftest(_rest: &[String]) -> gm_core::error::Result<()> {
    let transport = LoopbackTransport::new();
    let mut driver = Cf500Driver::new().with_transport(Box::new(transport));
    let descriptor =
        DeviceDescriptor::new(UsbId::new(CF500_VID, CF500_PID), "TCOMAS", "CF500", 1);
    driver.connect(&descriptor)?;
    driver.begin_session()?;

    let mut jpeg = vec![0xFF, 0xD8];
    jpeg.resize(2050, 0x33);
    let receipt = driver.submit(&DisplayFrame::new(FrameKind::Still, jpeg, 1))?;
    println!(
        "selftest ok: packets={} bytes={} acknowledged={}",
        receipt.packets, receipt.bytes, receipt.acknowledged
    );
    if receipt.packets != 3 || receipt.acknowledged {
        return Err(gm_core::error::Error::Driver(
            "selftest 回执不符合 CF500 协议".into(),
        ));
    }
    Ok(())
}
