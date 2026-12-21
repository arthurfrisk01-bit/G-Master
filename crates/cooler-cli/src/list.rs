//! `cooler list`：列出 USB 设备，并标出认领它的驱动插件。

use crate::host::load_host_lenient;

/// 列出所有 USB 设备，并标出哪个已注册驱动（插件）认领它。
///
/// 宿主不认识任何型号：认领结果完全来自驱动插件清单里的 vid/pid 与置信度。
pub(crate) fn cmd_list(rest: &[String]) -> Result<(), String> {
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
