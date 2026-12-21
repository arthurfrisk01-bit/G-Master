//! `cooler studio`：渲染内置场景到 PNG/JPEG（无需硬件）。

use crate::flags::{flag, has};
use crate::host::load_host;
use crate::metrics::FrameMetrics;
use crate::render::resolve_theme;
use std::time::Duration;

/// 渲染一个内置场景并写出图片：不需要设备，也不需要官方应用。
///
/// 这是 M4 "Display Studio" 的第一个入口：运行时链路里的解码/分包早已验证，
/// 这里补上它前面缺的一段——Widget 树 → 像素 → JPEG/PNG。
pub(crate) fn cmd_studio(rest: &[String]) -> Result<(), String> {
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
