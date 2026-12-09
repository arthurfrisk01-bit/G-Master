//! `deepcool-assassin-v`：DeepCool ASSASSIN V VISION（H623）驱动插件的可执行文件。
//!
//! 无子命令时它是 sidecar：在 stdin/stdout 上讲 G-Master 驱动协议 v1
//! （`docs/protocol-sidecar.md`），由宿主按 `plugin.toml` 启动。stdout 只写协议行。
//!
//! 子命令是这款设备的专用诊断（原 `cooler list/probe/push/selftest/raw`）：
//!
//! ```text
//! deepcool-assassin-v                     sidecar 模式（宿主调用）
//! deepcool-assassin-v list                列出 USB 设备，标出本插件登记的型号
//! deepcool-assassin-v probe [--vid --pid --serial]
//!                                        打开设备做体检（只读，不向设备写数据）
//! deepcool-assassin-v push --file a.jpg   把一帧 JPEG 推到屏幕（需要关闭官方应用）
//! deepcool-assassin-v selftest [-n N]     用内存假设备跑完整上传逻辑并校验
//! deepcool-assassin-v raw --hex ..        向端点直接写原始字节（调试用）
//! ```

use std::process::ExitCode;
use std::time::{Duration, Instant};

use deepcool_assassin_v::testing::LoopbackTransport;
use deepcool_assassin_v::{
    h623_packet_count, lookup, profiles, usb, EncodedFrame, Error, FrameKind, AssassinVDriver, Profile,
    ProtocolKind, Result, ScreenProtocol, Timeouts, Transport, H623, H623_PACKET_LEN,
};

/// 本插件服务的已验证型号（ASSASSIN V VISION）。只用于诊断子命令的默认值；
/// sidecar 模式下设备由宿主传来的描述符决定。
const DEFAULT_VID: u16 = 0x3633;
const DEFAULT_PID: u16 = 0x0033;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_default();
    let rest: Vec<String> = args.collect();

    let result = match command.as_str() {
        "" => {
            let mut driver = AssassinVDriver::new();
            gm_sidecar::serve(&mut driver, "DeepCool ASSASSIN V VISION (H623)")
                .map_err(|e| Error::Transport(format!("stdio: {e}")))
        }
        "list" => cmd_list(),
        "probe" => cmd_probe(&rest),
        "push" => cmd_push(&rest),
        "selftest" => cmd_selftest(&rest),
        "raw" => cmd_raw(&rest),
        "-V" | "--version" => {
            println!("deepcool-assassin-v {}", env!("CARGO_PKG_VERSION"));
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
        "deepcool-assassin-v {} - DeepCool ASSASSIN V VISION（H623）驱动插件\n\
         \n\
         无子命令: 作为 sidecar 讲 G-Master 驱动协议 v1（由宿主启动）\n\
         \n\
         诊断子命令:\n  \
           list                           列出 USB 设备，标出本插件登记的型号\n  \
           probe [--vid HEX --pid HEX --serial S]\n                                 \
            打开设备做体检（只读）\n  \
           push --file a.jpg [--fps 24] [--seconds 30] [--yes]\n                                 \
            持续推流到屏幕（先关闭官方应用）\n  \
           selftest [-n 帧数] [-s 帧字节数]\n                                 \
            用内存假设备跑完整上传逻辑并校验\n  \
           raw --hex AABB [--ep 0x02] [--yes]\n                                 \
            向端点直接写原始字节（调试）\n\
         \n\
         登记型号:",
        env!("CARGO_PKG_VERSION")
    );
    for p in profiles() {
        println!(
            "  {:04X}:{:04X}  {:<12} {}x{} jpeg  chunk={}  verified={}",
            p.vid, p.pid, p.model, p.panel.width, p.panel.height, p.chunk, p.verified
        );
    }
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

fn hex_u16(s: &str) -> Option<u16> {
    let t = s.trim_start_matches("0x").trim_start_matches("0X");
    u16::from_str_radix(t, 16).ok()
}

fn hex_dump(data: &[u8]) -> String {
    data.iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn protocol_for(profile: &Profile) -> Box<dyn ScreenProtocol> {
    match profile.protocol {
        ProtocolKind::H623 => Box::new(H623::new()),
    }
}

// ---------------------------------------------------------------- list

fn cmd_list() -> Result<()> {
    let devices = usb::list()?;
    println!(
        "{:<10} {:<22} {:<26} {:<20} {:<6}",
        "VID:PID", "产品", "序列号", "总线/端口", "速率"
    );
    println!("{}", "-".repeat(92));

    for d in &devices {
        let known = lookup(d.identity.vid, d.identity.pid);
        let marker = match known {
            Some(p) => format!("  <= {}", p.model),
            None => String::new(),
        };
        println!(
            "{:04X}:{:04X}  {:<22} {:<26} {:<20} {:<6}{}",
            d.identity.vid,
            d.identity.pid,
            truncate(d.identity.product.as_deref().unwrap_or("-"), 22),
            truncate(d.identity.serial.as_deref().unwrap_or("-"), 26),
            format!("{}:{}", d.bus, d.ports),
            d.speed,
            marker
        );
    }

    if devices.is_empty() {
        println!("(没有枚举到任何 USB 设备)");
    }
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

// ---------------------------------------------------------------- probe

/// 解析 `--vid`/`--pid` 这类十六进制参数：缺省用默认值，但显式给错时不能
/// 静默回退到默认设备——那会让人以为在体检 A，实际动的是 B。
fn hex_option(rest: &[String], name: &str, default: u16) -> Result<u16> {
    match flag(rest, name) {
        None => Ok(default),
        Some(raw) => hex_u16(&raw).ok_or_else(|| {
            Error::Usage(format!("{name} 需要十六进制数（如 0x3633），收到 `{raw}`"))
        }),
    }
}

fn cmd_probe(rest: &[String]) -> Result<()> {
    let vid = hex_option(rest, "--vid", DEFAULT_VID)?;
    let pid = hex_option(rest, "--pid", DEFAULT_PID)?;
    let serial = flag(rest, "--serial");

    let profile = lookup(vid, pid);
    let timeouts = Timeouts::default();

    let opened = usb::open(vid, pid, serial.as_deref(), 0)?;
    let usb::Opened {
        mut transport,
        summary,
        interfaces,
        open_ms,
    } = opened;

    println!("== 设备 ==");
    println!(
        "  {:04X}:{:04X}  {}  序列号 {}",
        summary.identity.vid,
        summary.identity.pid,
        summary.identity.product.as_deref().unwrap_or("-"),
        summary.identity.serial.as_deref().unwrap_or("-")
    );
    println!(
        "  厂商 {}  总线 {} 端口 {}  速率 {}  打开耗时 {} ms",
        summary.identity.manufacturer.as_deref().unwrap_or("-"),
        summary.bus,
        summary.ports,
        summary.speed,
        open_ms
    );

    println!("\n== 接口与端点 ==");
    for iface in &interfaces {
        println!(
            "  接口 {}  class={:02X}/{:02X}/{:02X}",
            iface.number, iface.class, iface.subclass, iface.protocol
        );
        for ep in &iface.endpoints {
            println!(
                "    0x{:02X}  {:<3} {:<9} maxPacket={}",
                ep.address, ep.direction, ep.transfer, ep.max_packet
            );
        }
    }

    println!("\n== 型号档案 ==");
    match profile {
        Some(p) => {
            println!(
                "  {} {}  {}x{} jpeg  协议={:?}  verified={}",
                p.vendor, p.model, p.panel.width, p.panel.height, p.protocol, p.verified
            );
            println!(
                "  命令端点 OUT=0x{:02X} IN=0x{:02X}  数据端点 OUT={} IN={}",
                p.command.out,
                p.command.in_,
                p.stream
                    .map(|s| format!("0x{:02X}", s.out))
                    .unwrap_or_else(|| "-".into()),
                p.stream
                    .map(|s| format!("0x{:02X}", s.in_))
                    .unwrap_or_else(|| "-".into())
            );
            let actual: Vec<u8> = interfaces
                .iter()
                .flat_map(|i| i.endpoints.iter().map(|e| e.address))
                .collect();
            for (label, addr) in [
                ("命令 OUT", p.command.out),
                ("命令 IN", p.command.in_),
                ("数据 OUT", p.stream.map(|s| s.out).unwrap_or(0)),
                ("数据 IN", p.stream.map(|s| s.in_).unwrap_or(0)),
            ] {
                if addr == 0 {
                    continue;
                }
                let ok = actual.contains(&addr);
                println!(
                    "  {} 0x{:02X}  {}",
                    label,
                    addr,
                    if ok {
                        "✓ 存在"
                    } else {
                        "✗ 设备上没有！"
                    }
                );
            }
            if !p.verified {
                println!("  注意: 该型号协议尚未在真机确认，握手只做只读探测");
            }
        }
        None => println!("  未登记型号：本插件只服务 profile.rs 里登记的型号"),
    }

    println!("\n== 只读握手 ==");
    match profile {
        Some(p) => {
            let mut proto = protocol_for(p);
            match proto.handshake(&mut transport, p, timeouts) {
                Ok(hs) if hs.pushed == 0 => {
                    println!("  设备没有主动推送数据（等待命令），符合预期");
                }
                Ok(hs) => {
                    println!("  收到主动推送 {} 字节:", hs.pushed);
                    println!("    {}", hex_dump(&hs.sample));
                }
                Err(e) => println!("  握手未完成: {e}"),
            }
        }
        None => println!("  跳过：没有型号档案就不知道该读哪个端点"),
    }

    println!("\n完成。未向设备写入任何字节。");
    Ok(())
}

// ---------------------------------------------------------------- push

fn cmd_push(rest: &[String]) -> Result<()> {
    let Some(path) = flag(rest, "--file") else {
        println!("用法: deepcool-assassin-v push --file a.jpg [--fps 24] [--seconds 30] [--yes]");
        println!("  --seconds 0 表示一直推到 Ctrl+C；屏幕只在推流期间保持画面。");
        return Ok(());
    };
    let fps: u32 = flag(rest, "--fps")
        .and_then(|s| s.parse().ok())
        .unwrap_or(24)
        .clamp(1, 60);
    let seconds: u64 = flag(rest, "--seconds")
        .and_then(|s| s.parse().ok())
        .unwrap_or(30);

    let data =
        std::fs::read(&path).map_err(|e| Error::Transport(format!("读取 {path} 失败: {e}")))?;
    if data.len() < 2 || data[0] != 0xFF || data[1] != 0xD8 {
        return Err(Error::Protocol("输入不是 JPEG（缺 SOI 0xFFD8）"));
    }

    let profile = lookup(DEFAULT_VID, DEFAULT_PID).expect("ASSASSIN V VISION 必须在档案表里");
    // 面板转了 180°：诊断推图也要跟驱动走同一条路径，否则看到的是倒的。
    let data = deepcool_assassin_v::rotate180(&data)?;
    let count = h623_packet_count(data.len());
    let sum = deepcool_assassin_v::checksum16(&data);
    let packets = 1 + count + 1;

    println!("== 图像 ==");
    println!("  文件 {path}  旋转 180° 后 {} 字节", data.len());
    if let Some((w, h)) = jpeg_size(&data) {
        print!("  JPEG {w}x{h}");
        if (w, h) != (profile.panel.width, profile.panel.height) {
            print!(
                "  (面板 {}x{}，设备可能自行缩放)",
                profile.panel.width, profile.panel.height
            );
        }
        println!();
    }
    println!(
        "  分包 {} 数据 + 2 头尾 = {} 包 × {} 字节 = {} 字节",
        count,
        packets,
        H623_PACKET_LEN,
        packets * H623_PACKET_LEN
    );
    println!(
        "  sum16=0x{sum:04X}  图像端点 0x{:02X}  OUT",
        profile
            .stream
            .map(|s| s.out)
            .expect("ASSASSIN V VISION 档案必须有图像端点")
    );

    if !has(rest, "--yes") {
        println!(
            "\n将保持推流 {seconds} 秒（0 = 直到 Ctrl+C），{fps} fps。确认后加 --yes。\n\
             注意: 官方 DeepCool 应用会独占设备，先退出它。\n\
             屏幕是实时镜像 sink：推流期间显示该图像，进程退出/断开后恢复官方画面。"
        );
        return Ok(());
    }

    let opened = usb::open(DEFAULT_VID, DEFAULT_PID, None, 0)?;
    let mut transport = opened.transport;
    let mut proto = H623::new();
    let timeouts = Timeouts::default();
    let frame = EncodedFrame::new(FrameKind::Still, data, 0);

    println!("\n== 推送 ==");
    proto.begin_session(&mut transport, profile, timeouts)?;
    println!(
        "  → 0x{:02X} 开流命令（{} 字节，cmd=0x{:02X}）",
        profile.command.out,
        deepcool_assassin_v::H623_CMD_LEN,
        deepcool_assassin_v::H623_CMD_START_STREAM
    );

    let mut total_bytes = 0;
    let mut total_packets = 0;
    let started_all = Instant::now();
    let target = Duration::from_secs_f64(1.0 / fps as f64);
    // seconds=0 表示不设上限，直到进程被 Ctrl+C 终止。
    let limit = if seconds == 0 {
        None
    } else {
        Some(seconds.max(1).saturating_mul(fps as u64) as usize)
    };

    let mut sent = 0usize;
    let mut last_log = Instant::now();
    loop {
        if let Some(n) = limit {
            if sent >= n {
                break;
            }
        }

        let tick = Instant::now();
        let report = proto.upload(&mut transport, profile, &frame, timeouts)?;
        total_bytes += report.bytes;
        total_packets += report.packets;
        sent += 1;

        if last_log.elapsed() >= Duration::from_secs(1) {
            let secs = started_all.elapsed().as_secs_f64().max(0.001);
            println!(
                "  已推 {sent} 帧 / {:.1}s  ({} 包, {:.1} MB/s)",
                started_all.elapsed().as_secs_f64(),
                total_packets,
                total_bytes as f64 / secs / 1_048_576.0
            );
            last_log = Instant::now();
        }

        let elapsed = tick.elapsed();
        if elapsed < target {
            std::thread::sleep(target - elapsed);
        }
    }

    let secs = started_all.elapsed().as_secs_f64().max(0.000_001);
    println!(
        "\n完成: {} 帧 / {} 包 / {} 字节  总耗时 {:.1} s  ({:.1} MB/s, {:.1} fps)",
        sent,
        total_packets,
        total_bytes,
        started_all.elapsed().as_secs_f64(),
        total_bytes as f64 / secs / 1_048_576.0,
        sent as f64 / secs
    );
    println!("推流已停止，屏幕会恢复官方画面。");
    Ok(())
}

/// 从 JPEG 的 SOF 段读出宽高，仅用于展示与尺寸提醒。
fn jpeg_size(data: &[u8]) -> Option<(u16, u16)> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return None;
    }
    let mut i = 2;
    while i + 4 <= data.len() {
        if data[i] != 0xFF {
            i += 1;
            continue;
        }
        let marker = data[i + 1];
        if marker == 0xD8 || marker == 0xD9 || (0xD0..=0xD7).contains(&marker) {
            i += 2;
            continue;
        }
        let len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
        if len < 2 {
            return None;
        }
        if (0xC0..=0xCF).contains(&marker) && marker != 0xC4 && marker != 0xC8 && marker != 0xCC {
            if i + 9 >= data.len() {
                return None;
            }
            let h = u16::from_be_bytes([data[i + 5], data[i + 6]]);
            let w = u16::from_be_bytes([data[i + 7], data[i + 8]]);
            return Some((w, h));
        }
        i += 2 + len;
    }
    None
}

// ---------------------------------------------------------------- selftest

fn cmd_selftest(rest: &[String]) -> Result<()> {
    let frames: usize = flag(rest, "-n").and_then(|s| s.parse().ok()).unwrap_or(24);
    let size: usize = flag(rest, "-s")
        .and_then(|s| s.parse().ok())
        .unwrap_or(90 * 1024);
    if frames == 0 {
        // 下面用 frames 做除数与"每帧"统计，0 帧没有意义。
        return Err(Error::Protocol("selftest 至少需要 1 帧（-n N，N ≥ 1）"));
    }

    let profile = lookup(DEFAULT_VID, DEFAULT_PID).expect("ASSASSIN V VISION 必须在档案表里");
    let timeouts = Timeouts::default();
    let mut dev = LoopbackTransport::new(profile.vid, profile.pid);
    let mut proto = H623::new();

    let count = h623_packet_count(size.max(64));
    let expected_packets = 1 + count + 1;

    println!("== 自检（内存假设备，无需硬件）==");
    println!(
        "  型号 {}  协议 {:?}  每帧 {} 字节 → {} 个 trans 包",
        profile.model, profile.protocol, size, count
    );

    proto.begin_session(&mut dev, profile, Timeouts::default())?;
    if dev.written.len() != 1
        || dev.written[0].0 != profile.command.out
        || dev.written[0].1 != deepcool_assassin_v::h623_start_stream_packet()
    {
        return Err(Error::Protocol(
            "开流命令必须是在 0x04 上的一条 46 字节报文",
        ));
    }

    let started = Instant::now();
    let mut total_bytes = 0usize;
    let mut total_packets = 0usize;

    for seq in 0..frames {
        let data = fake_jpeg(size, seq as u32 + 1);
        let frame = EncodedFrame::new(FrameKind::Still, data.clone(), seq as u32);

        dev.clear();
        let report = proto.upload(&mut dev, profile, &frame, timeouts)?;
        total_bytes += report.bytes;
        total_packets += report.packets;

        if dev.written.len() != expected_packets {
            return Err(Error::Protocol("分包数量与预期不符"));
        }
        if dev
            .written
            .iter()
            .any(|(ep, pkt)| *ep != 0x02 || pkt.len() != 512)
        {
            return Err(Error::Protocol("所有写入都必须是 0x02 上的 512 字节包"));
        }

        let start = &dev.written[0].1;
        if &start[0..5] != b"Start" {
            return Err(Error::Protocol("Start 包魔数错误"));
        }
        let declared = u32::from_le_bytes([start[6], start[7], start[8], start[9]]) as usize;
        if declared != data.len() {
            return Err(Error::Protocol("Start 长度字段与实际不符"));
        }
        if u16::from_le_bytes([start[10], start[11]]) != deepcool_assassin_v::checksum16(&data) {
            return Err(Error::Protocol("Start 校验和字段不符"));
        }
        if u16::from_le_bytes([start[12], start[13]]) != count as u16 {
            return Err(Error::Protocol("Start 包数字段不符"));
        }

        let mut body = Vec::new();
        for (i, (_, pkt)) in dev.written[1..1 + count].iter().enumerate() {
            if &pkt[0..5] != b"trans" {
                return Err(Error::Protocol("数据包魔数错误"));
            }
            if u16::from_le_bytes([pkt[5], pkt[6]]) != (i + 1) as u16 {
                return Err(Error::Protocol("数据包序号不连续"));
            }
            body.extend_from_slice(&pkt[7..]);
        }
        if body[..data.len()] != data[..] {
            return Err(Error::Protocol("拼包后与原始帧不一致"));
        }
        if &dev.written.last().unwrap().1[..10] != b"DCLdfinish" {
            return Err(Error::Protocol("缺少结束包"));
        }
    }

    let elapsed = started.elapsed();
    // 帧很小、跑得很快时 elapsed 可能为 0；别让统计除零。
    let secs = elapsed.as_secs_f64().max(1e-9);

    println!("\n== 结果 ==");
    println!("  全部 {} 帧校验通过", frames);
    println!(
        "  分包: 每帧 {} 包（1 Start + {} trans + 1 finish）",
        expected_packets, count
    );
    println!("  总写入 {} 包 / {} 字节", total_packets, total_bytes);
    println!(
        "  内存吞吐 {:.1} MB/s   {:.0} 帧/s",
        total_bytes as f64 / secs / 1_048_576.0,
        frames as f64 / secs
    );
    // USB 2.0 高速实测可用带宽约 40 MB/s（协议开销后），给出传输时间量级参考
    let bus_limit_mb_s = 40.0_f64;
    println!(
        "  按 {} MB/s 有效带宽估算，一帧 {} KB 的传输下限约 {:.1} ms",
        bus_limit_mb_s,
        size / 1024,
        (total_bytes / frames) as f64 / (bus_limit_mb_s * 1_048_576.0) * 1000.0
    );
    println!("\n注：自检只验证包结构与分包，不验证设备端显示效果。");
    Ok(())
}

// ---------------------------------------------------------------- raw（原始字节）

fn cmd_raw(rest: &[String]) -> Result<()> {
    let Some(hex) = flag(rest, "--hex") else {
        println!("用法: deepcool-assassin-v raw --hex AABBCC [--ep 0x02] [--read-ms 500] [--yes]");
        return Ok(());
    };
    let payload = hex_bytes(&hex)?;
    if payload.is_empty() {
        return Err(Error::Usage("--hex 解析为空".into()));
    }
    let ep_out = match flag(rest, "--ep") {
        None => 0x02,
        Some(raw) => {
            let value = hex_u16(&raw).ok_or_else(|| {
                Error::Usage(format!("--ep 需要十六进制字节（如 0x02），收到 `{raw}`"))
            })?;
            u8::try_from(value).map_err(|_| {
                Error::Usage(format!("--ep 超出单字节端点范围：`{raw}`"))
            })?
        }
    };
    let read_ms: u64 = flag(rest, "--read-ms")
        .and_then(|s| s.parse().ok())
        .unwrap_or(500);
    let repeat: usize = flag(rest, "--repeat")
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);

    if !has(rest, "--yes") {
        println!(
            "将向端点 0x{ep_out:02X} 写 {} 字节：{}",
            payload.len(),
            hex_dump(&payload)
        );
        println!("确认后加 --yes");
        return Ok(());
    }

    let profile = lookup(DEFAULT_VID, DEFAULT_PID).expect("ASSASSIN V VISION 必须在档案表里");
    let opened = usb::open(DEFAULT_VID, DEFAULT_PID, None, 0)?;
    let mut transport = opened.transport;

    println!("→ 0x{ep_out:02X}  {} 字节", payload.len());
    println!("  {}", hex_dump(&payload));
    let mut buf = vec![0u8; 1024];
    for round in 0..repeat.max(1) {
        transport.write_bulk(ep_out, &payload, Timeouts::default().bulk)?;
        match transport.read_bulk(
            profile.command.in_,
            &mut buf,
            Duration::from_millis(read_ms),
        ) {
            Ok(0) => println!("← [{}] 0 字节", round + 1),
            Ok(n) => {
                println!("← [{}] {} 字节: {}", round + 1, n, hex_dump(&buf[..n]));
            }
            Err(e) => println!("← [{}] 读取失败: {e}", round + 1),
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Ok(())
}

/// 把 "AABBCC" / "AA BB CC" / "0xAA,0xBB" 解析成字节。
///
/// 显式拒绝半字节与非法字符：早期实现会过滤掉所有非十六进制字符再两位一切，
/// `0xAA` 因此变成 `0A` 并静默丢掉半个字节——调试命令最不能这样。
fn hex_bytes(s: &str) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    for token in s.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let t = token
            .strip_prefix("0x")
            .or_else(|| token.strip_prefix("0X"))
            .unwrap_or(token);
        if t.is_empty() || t.len() % 2 != 0 || !t.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(Error::Usage(format!(
                "`{token}` 不是偶数字节的十六进制串（示例：AABB 或 AA BB 或 0xAA,0xBB）"
            )));
        }
        for pair in t.as_bytes().chunks(2) {
            let byte = u8::from_str_radix(std::str::from_utf8(pair).expect("ascii hex"), 16)
                .map_err(|_| Error::Usage(format!("`{token}` 含非法十六进制")))?;
            out.push(byte);
        }
    }
    Ok(out)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_bytes_accepts_compact_spaced_and_prefixed() {
        assert_eq!(hex_bytes("AABBCC").unwrap(), vec![0xAA, 0xBB, 0xCC]);
        assert_eq!(hex_bytes("AA BB CC").unwrap(), vec![0xAA, 0xBB, 0xCC]);
        assert_eq!(hex_bytes("0xAA,0xBB").unwrap(), vec![0xAA, 0xBB]);
        assert!(hex_bytes("  ").unwrap().is_empty());
    }

    #[test]
    fn hex_bytes_rejects_half_byte_instead_of_dropping_it() {
        // 旧实现会把 "0xAA" 过滤成 "0AA" 再切成 "0A"+"A"，静默丢掉半个字节。
        assert!(matches!(hex_bytes("0xAA"), Ok(v) if v == vec![0xAA]));
        assert!(hex_bytes("ABC").is_err());
        assert!(hex_bytes("ZZ").is_err());
    }

    #[test]
    fn hex_option_rejects_invalid_values() {
        let args = vec!["--vid".to_string(), "nope".to_string()];
        assert!(matches!(
            hex_option(&args, "--vid", 0x3633),
            Err(Error::Usage(_))
        ));
        assert_eq!(hex_option(&[], "--vid", 0x3633).unwrap(), 0x3633);
    }

    #[test]
    fn endpoint_must_fit_in_one_byte() {
        // 解析逻辑在 cmd_raw 里；这里直接验证取舍规则：u16 -> u8 必须检查。
        assert!(u8::try_from(0x102u16).is_err());
        assert_eq!(u8::try_from(0x02u16).unwrap(), 0x02);
    }
}
