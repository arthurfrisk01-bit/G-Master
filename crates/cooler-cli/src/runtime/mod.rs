//! `cooler runtime`：走完整运行时链路推流（mock / 真机 / 并发）。

mod concurrent;

use crate::flags::{flag, has};
use crate::host::{load_host, open_logger, MOCK_MODEL, MOCK_PID, MOCK_VENDOR, MOCK_VID};
use crate::metrics::FrameMetrics;
use crate::render::{fake_jpeg, render_jpeg, resolve_theme};
use std::time::{Duration, Instant};

use self::concurrent::cmd_runtime_concurrent;

/// 走 gm-core 的完整链路推流：DriverRegistry → DeviceManager → DisplayDriver。
///
/// 这是 M1 交付物第 7 条（IPC 契约之前的 headless 入口）：
/// - `--mock`：通配 mock 驱动 + 假 JPEG，无硬件验证状态机与提交路径；
/// - 默认：枚举 USB，交给驱动插件认领并打开真机（需关闭设备的官方应用）。
///
/// 故意不在这里 new 出 USB：设备打开只发生在 adapter 的 connect() 里，
/// CLI 与未来 UI 一样，只通过 DeviceSession 的接口说话。
pub(crate) fn cmd_runtime(rest: &[String]) -> Result<(), String> {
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
        let target = flag(rest, "--device-path");
        if has(rest, "--device-path") && target.is_none() {
            return Err("--device-path 需要设备路径".into());
        }
        for candidate in devices {
            if target.as_ref().is_some_and(|path| candidate.device_path() != *path) {
                continue;
            }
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
        if target.is_some() && claimed.len() != 1 {
            return Err("设备路径不唯一，拒绝推流".into());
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
    let fps = fps.min(caps.max_fps.max(1));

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
    let interval = Duration::from_secs_f64(1.0 / f64::from(fps));
    let mut seq = 0u64;
    let started = Instant::now();
    let mut total_bytes = 0u64;
    let mut total_packets = 0u64;
    let mut rendered_bytes = 0u64;

    for i in 0..repeat.max(1) {
        let frame_started = Instant::now();
        seq += 1;
        let mut progress = None;
        let jpeg = if let Some(data) = &fixed_frame {
            data.clone()
        } else if render_mode {
            let at = i as f32 / fps as f32;
            let sample = source.sample(at);
            if real && i % fps as usize == 0 {
                progress = Some(format!(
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
                ));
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
        if let Some(line) = progress {
            println!("{line}");
        }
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
