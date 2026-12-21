//! `cooler runtime --devices N`：多设备并发演示（每设备一条 worker 线程 + 有界队列）。

use crate::flags::{flag, has};
use crate::host::{load_host, MOCK_MODEL, MOCK_PID, MOCK_VENDOR, MOCK_VID};
use crate::render::fake_jpeg;
use std::time::{Duration, Instant};

/// 多设备并发演示：每台设备一条 worker 线程 + 一个有界帧队列。
///
/// 没有真机也能验证 M3 的核心承诺：一台设备卡住/出错不会拖住其他设备，
/// 队列有界、丢帧有计数、退出时全部 handle 释放。
pub(super) fn cmd_runtime_concurrent(rest: &[String], devices: usize) -> Result<(), String> {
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
