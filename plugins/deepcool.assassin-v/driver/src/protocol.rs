//! 线协议：DeepCool H623（ASSASSIN V VISION 的 480×854 竖屏）。
//!
//! 报文布局与同厂 L086 显示固件族一致，已在真机上验证可用；本文件只描述
//! **这台设备**的线上字节，不引用任何平台默认值。
//!
//! 图像以 512 字节定长包发送，端点为 `0x02`（OUT bulk），主机只写不读：
//!
//! ```text
//! Start  包（512 字节，一次图像传输的头部）
//!   "Start" | 01 | len u32 LE | sum16 u16 LE | count u16 LE | 0 填充
//!   0..5      5    6..10        10..12         12..14
//!
//! trans  包（每个数据包 512 字节）
//!   "trans" | seq u16 LE(从 1 开始) | 505 字节图像数据（最后一包补 0）
//!   0..5       5..7                    7..512
//!
//! finish 包（512 字节）
//!   "DCLdfinish" | 0 填充
//! ```
//!
//! * `len` = JPEG 字节数；`sum16` = 全部字节的 16 位回绕和；
//!   `count` = `ceil(len / 505)` = 数据包个数。
//! * 每一帧的 `seq` 都从 1 重新开始。
//! * 一轮传输固定是 `1 + count + 1` 个 512 字节写。
//!
//! 证据：官方 `resources/H623/AssassinV.node`（Rust + rusb 写的 native addon，
//! 导出 `sendImageData`）反汇编显示：`Start` 包按 `"Start"+01+len(u32)+sum16(u16)+
//! count(u16)+498×00` 组装、`trans` 包为 `"trans"+seq(u16)+505 字节`、结束包为
//! `"DCLdfinish"+502×00`，分包大小常量 0x1F9 = 505；真机推流目视确认可用。
//!
//! 命令通道（`0x04`，46 字节）与 L086 同族：`AA 2E | cmd | payload(41) | sum16`。
//! 开流前发一条 `cmd=0x05, payload=0x01`（与 L086 抓包样本一致）。

use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::frame::{EncodedFrame, UploadStats};
use crate::profile::Profile;
use crate::transport::{Timeouts, Transport};

/// 单次 USB 传输单元：固定 512 字节（High-Speed bulk 的 max packet size）。
pub const H623_PACKET_LEN: usize = 512;
/// 每个 `trans` 包能携带的图像字节数：512 - 5(magic) - 2(seq)。
pub const H623_DATA_LEN: usize = H623_PACKET_LEN - 7;
/// 头部版本/格式字节。
pub const H623_VERSION: u8 = 1;
pub const H623_START_MAGIC: [u8; 5] = *b"Start";
pub const H623_CHUNK_MAGIC: [u8; 5] = *b"trans";
pub const H623_FINISH_MAGIC: [u8; 10] = *b"DCLdfinish";

/// 一帧需要的 `trans` 包个数。
pub fn h623_packet_count(len: usize) -> usize {
    len.div_ceil(H623_DATA_LEN)
}

/// 组 `Start` 包：长度 + 校验 + 包数，其余补零。
pub fn h623_start_packet(len: usize, sum16: u16, count: u16) -> [u8; H623_PACKET_LEN] {
    let mut out = [0u8; H623_PACKET_LEN];
    out[0..5].copy_from_slice(&H623_START_MAGIC);
    out[5] = H623_VERSION;
    out[6..10].copy_from_slice(&(len as u32).to_le_bytes());
    out[10..12].copy_from_slice(&sum16.to_le_bytes());
    out[12..14].copy_from_slice(&count.to_le_bytes());
    out
}

/// 组一个 `trans` 数据包；`chunk` 超过 505 字节会被截断，不足则补零。
pub fn h623_data_packet(seq: u16, chunk: &[u8]) -> [u8; H623_PACKET_LEN] {
    let mut out = [0u8; H623_PACKET_LEN];
    out[0..5].copy_from_slice(&H623_CHUNK_MAGIC);
    out[5..7].copy_from_slice(&seq.to_le_bytes());
    let n = chunk.len().min(H623_DATA_LEN);
    out[7..7 + n].copy_from_slice(&chunk[..n]);
    out
}

/// 组结束包。
pub fn h623_finish_packet() -> [u8; H623_PACKET_LEN] {
    let mut out = [0u8; H623_PACKET_LEN];
    out[..H623_FINISH_MAGIC.len()].copy_from_slice(&H623_FINISH_MAGIC);
    out
}

/// 字节累加和（16 位回绕）。`Start` 与命令帧都用它。
pub fn checksum16(bytes: &[u8]) -> u16 {
    bytes
        .iter()
        .fold(0u16, |acc, b| acc.wrapping_add(*b as u16))
}

// ---------------------------------------------------------------- 命令通道（0x04）

/// 通用命令帧长度：`AA 2E | cmd | payload(41) | sum16`。
pub const H623_CMD_LEN: usize = 46;
pub const H623_CMD_PAYLOAD_LEN: usize = H623_CMD_LEN - 2 - 1 - 2;
pub const H623_CMD_MAGIC: [u8; 2] = [0xAA, 0x2E];

/// 开流前发一次的启动命令。
pub const H623_CMD_START_STREAM: u8 = 0x05;

/// 组一条 46 字节通用命令。校验和覆盖前 44 字节。
pub fn h623_command(cmd: u8, payload: &[u8]) -> [u8; H623_CMD_LEN] {
    let mut out = [0u8; H623_CMD_LEN];
    out[0..2].copy_from_slice(&H623_CMD_MAGIC);
    out[2] = cmd;
    let n = payload.len().min(H623_CMD_PAYLOAD_LEN);
    out[3..3 + n].copy_from_slice(&payload[..n]);
    let sum = checksum16(&out[..H623_CMD_LEN - 2]);
    out[H623_CMD_LEN - 2..].copy_from_slice(&sum.to_le_bytes());
    out
}

/// 开流命令的报文（`AA 2E 05 01 00… DE 00`）。
pub fn h623_start_stream_packet() -> [u8; H623_CMD_LEN] {
    h623_command(H623_CMD_START_STREAM, &[0x01])
}

/// DeepCool H623 协议。
#[derive(Debug, Default)]
pub struct H623 {
    session_started: bool,
}

impl H623 {
    pub const fn new() -> Self {
        Self {
            session_started: false,
        }
    }
}

impl ScreenProtocol for H623 {
    fn handshake(
        &mut self,
        _transport: &mut dyn Transport,
        _profile: &Profile,
        _timeouts: Timeouts,
    ) -> Result<Handshake> {
        // 设备不主动推送；不读端点，避免 probe 白等。
        Ok(Handshake::default())
    }

    /// 打开设备后先向 0x04 发一条 `05 01`，再开始向 0x02 推帧。
    /// 同一个会话里只发一次。
    fn begin_session(
        &mut self,
        transport: &mut dyn Transport,
        profile: &Profile,
        timeouts: Timeouts,
    ) -> Result<()> {
        if self.session_started {
            return Ok(());
        }
        let packet = h623_start_stream_packet();
        let n = transport.write_bulk(profile.command.out, &packet, timeouts.bulk)?;
        if n != H623_CMD_LEN {
            return Err(Error::Transport(
                "short bulk write (expected 46-byte command)".into(),
            ));
        }
        self.session_started = true;
        Ok(())
    }

    fn upload(
        &mut self,
        transport: &mut dyn Transport,
        profile: &Profile,
        frame: &EncodedFrame,
        timeouts: Timeouts,
    ) -> Result<UploadReport> {
        let data = &frame.data;
        if data.is_empty() {
            return Err(Error::Protocol("empty frame"));
        }
        let count = h623_packet_count(data.len());
        if count > u16::MAX as usize {
            return Err(Error::Protocol("frame too large for H623 (count > u16)"));
        }
        let Some(stream) = profile.stream else {
            return Err(Error::Protocol("H623 profile has no image endpoint"));
        };

        let started = Instant::now();
        let ep = stream.out;
        let mut bytes = 0;
        let mut packets = 0;

        let mut write = |payload: &[u8; H623_PACKET_LEN]| -> Result<()> {
            let n = transport.write_bulk(ep, payload, timeouts.bulk)?;
            if n != H623_PACKET_LEN {
                return Err(Error::Transport(
                    "short bulk write (expected 512-byte packet)".into(),
                ));
            }
            bytes += n;
            packets += 1;
            Ok(())
        };

        write(&h623_start_packet(
            data.len(),
            checksum16(data),
            count as u16,
        ))?;
        for (i, chunk) in data.chunks(H623_DATA_LEN).enumerate() {
            // count <= u16::MAX，循环内 i+1 不会溢出。
            write(&h623_data_packet((i + 1) as u16, chunk))?;
        }
        write(&h623_finish_packet())?;

        Ok(UploadReport {
            bytes,
            packets,
            elapsed: started.elapsed(),
        })
    }
}

// ---------------------------------------------------------------- 公共类型

/// 握手结果。只读，不改变设备状态。
#[derive(Clone, Debug, Default)]
pub struct Handshake {
    /// 设备主动推送的字节数（0 表示它不推，等命令）。
    pub pushed: usize,
    /// 推送内容样本，供协议确认用。
    pub sample: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct UploadReport {
    pub bytes: usize,
    pub packets: usize,
    pub elapsed: Duration,
}

impl UploadReport {
    pub fn stats(&self) -> UploadStats {
        UploadStats {
            bytes: self.bytes,
            packets: self.packets,
            elapsed_us: self.elapsed.as_micros(),
        }
    }
}

/// 一种屏幕协议。新增厂商 = 新增一个实现。
pub trait ScreenProtocol {
    /// 建立一次会话（打开设备之后、推帧之前调用）。默认什么都不做。
    fn begin_session(
        &mut self,
        _transport: &mut dyn Transport,
        _profile: &Profile,
        _timeouts: Timeouts,
    ) -> Result<()> {
        Ok(())
    }

    /// 只读探测：不向设备写任何东西。用于"这个口到底通不通"。
    fn handshake(
        &mut self,
        transport: &mut dyn Transport,
        profile: &Profile,
        timeouts: Timeouts,
    ) -> Result<Handshake>;

    /// 上传一帧。
    fn upload(
        &mut self,
        transport: &mut dyn Transport,
        profile: &Profile,
        frame: &EncodedFrame,
        timeouts: Timeouts,
    ) -> Result<UploadReport>;

    /// 发一条裸命令（仅对实现了命令通道的协议有意义）。默认不支持。
    fn send_command(
        &mut self,
        _transport: &mut dyn Transport,
        _profile: &Profile,
        _cmd: u8,
        _payload: &[u8],
        _timeouts: Timeouts,
    ) -> Result<usize> {
        Err(Error::Unsupported("send_command"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::lookup;
    use crate::testing::LoopbackTransport;

    fn sample_frame() -> EncodedFrame {
        let mut data = vec![0xFFu8, 0xD8];
        data.extend((0..1000).map(|i| (i % 251) as u8));
        EncodedFrame::new(crate::frame::FrameKind::Still, data, 7)
    }

    #[test]
    fn checksum_wraps_at_16_bits() {
        assert_eq!(checksum16(&[0xFF; 4]), 0x03FC);
        assert_eq!(checksum16(&[0x01, 0x02, 0x03]), 6);
    }

    /// 开流命令：`AA 2E 05 01 00…00 DE 00`（与同厂 L086 抓包样本逐字节一致）。
    #[test]
    fn start_stream_command_matches_capture() {
        let pkt = h623_start_stream_packet();
        assert_eq!(pkt.len(), 46);
        assert_eq!(&pkt[0..4], &[0xAA, 0x2E, 0x05, 0x01]);
        assert!(pkt[4..44].iter().all(|b| *b == 0));
        assert_eq!(u16::from_le_bytes([pkt[44], pkt[45]]), 0x00DE);
    }

    #[test]
    fn begin_session_writes_once_on_command_endpoint() {
        let profile = lookup(0x3633, 0x0033).unwrap();
        let mut dev = LoopbackTransport::new(profile.vid, profile.pid);
        let mut proto = H623::new();

        proto
            .begin_session(&mut dev, profile, Timeouts::default())
            .unwrap();
        proto
            .begin_session(&mut dev, profile, Timeouts::default())
            .unwrap();

        assert_eq!(dev.written.len(), 1);
        assert_eq!(dev.written[0].0, 0x04);
        assert_eq!(dev.written[0].1.len(), 46);
        assert_eq!(dev.written[0].1, h623_start_stream_packet());
    }

    #[test]
    fn packet_count_rounds_up() {
        assert_eq!(h623_packet_count(0), 0);
        assert_eq!(h623_packet_count(1), 1);
        assert_eq!(h623_packet_count(505), 1);
        assert_eq!(h623_packet_count(506), 2);
        assert_eq!(h623_packet_count(90264), 179);
    }

    #[test]
    fn start_packet_layout() {
        let pkt = h623_start_packet(90264, 0x8414, 179);
        assert_eq!(
            &pkt[..16],
            &[
                0x53, 0x74, 0x61, 0x72, 0x74, // "Start"
                0x01, // version
                0x98, 0x60, 0x01, 0x00, // len = 90264 LE
                0x14, 0x84, // sum16 = 0x8414 LE
                0xb3, 0x00, // count = 179 LE
                0x00, 0x00,
            ]
        );
        assert_eq!(pkt.len(), 512);
        assert!(pkt[14..].iter().all(|b| *b == 0));
    }

    #[test]
    fn data_packet_layout_and_padding() {
        let chunk: Vec<u8> = (0..505).map(|i| i as u8).collect();
        let pkt = h623_data_packet(1, &chunk);
        assert_eq!(&pkt[0..5], b"trans");
        assert_eq!(u16::from_le_bytes([pkt[5], pkt[6]]), 1);
        assert_eq!(&pkt[7..], &chunk[..]);

        // 短包补零
        let short = h623_data_packet(2, &[0xAA, 0xBB]);
        assert_eq!(u16::from_le_bytes([short[5], short[6]]), 2);
        assert_eq!(&short[7..9], &[0xAA, 0xBB]);
        assert!(short[9..].iter().all(|b| *b == 0));
    }

    #[test]
    fn finish_packet_layout() {
        let pkt = h623_finish_packet();
        assert_eq!(&pkt[..10], b"DCLdfinish");
        assert!(pkt[10..].iter().all(|b| *b == 0));
    }

    #[test]
    fn upload_writes_exact_packet_sequence() {
        let profile = lookup(0x3633, 0x0033).unwrap();
        let frame = sample_frame(); // 1002 字节 → 2 个 trans 包
        let mut dev = LoopbackTransport::new(profile.vid, profile.pid);
        let mut proto = H623::new();

        let report = proto
            .upload(&mut dev, profile, &frame, Timeouts::default())
            .unwrap();

        let expected_packets = 1 + 2 + 1;
        assert_eq!(report.packets, expected_packets);
        assert_eq!(report.bytes, expected_packets * 512);
        assert_eq!(dev.written.len(), expected_packets);
        assert!(dev
            .written
            .iter()
            .all(|(ep, d)| *ep == 0x02 && d.len() == 512));

        let start = &dev.written[0].1;
        assert_eq!(&start[0..5], b"Start");
        assert_eq!(
            u32::from_le_bytes([start[6], start[7], start[8], start[9]]) as usize,
            frame.len()
        );
        assert_eq!(
            u16::from_le_bytes([start[10], start[11]]),
            checksum16(&frame.data)
        );
        assert_eq!(u16::from_le_bytes([start[12], start[13]]), 2);

        // 数据包序号 1..=2，拼回来与原始 JPEG 一致
        let mut body = Vec::new();
        for (i, (_, pkt)) in dev.written[1..3].iter().enumerate() {
            assert_eq!(&pkt[0..5], b"trans");
            assert_eq!(u16::from_le_bytes([pkt[5], pkt[6]]), (i + 1) as u16);
            body.extend_from_slice(&pkt[7..]);
        }
        assert_eq!(&body[..frame.len()], &frame.data[..]);

        assert_eq!(&dev.written.last().unwrap().1[..10], b"DCLdfinish");
    }

    #[test]
    fn upload_rejects_empty_frame() {
        let profile = lookup(0x3633, 0x0033).unwrap();
        let frame = EncodedFrame::new(crate::frame::FrameKind::Still, Vec::new(), 1);
        let mut dev = LoopbackTransport::new(profile.vid, profile.pid);
        let mut proto = H623::new();
        assert!(matches!(
            proto.upload(&mut dev, profile, &frame, Timeouts::default()),
            Err(Error::Protocol(_))
        ));
        assert!(dev.written.is_empty());
    }

    #[test]
    fn upload_sequence_restarts_each_frame() {
        let profile = lookup(0x3633, 0x0033).unwrap();
        let frame = sample_frame();
        let mut dev = LoopbackTransport::new(profile.vid, profile.pid);
        let mut proto = H623::new();

        proto
            .upload(&mut dev, profile, &frame, Timeouts::default())
            .unwrap();
        let first_frame_packets = dev.written.len();
        dev.clear();
        proto
            .upload(&mut dev, profile, &frame, Timeouts::default())
            .unwrap();

        assert_eq!(dev.written.len(), first_frame_packets);
        // 第二帧的第一个数据包仍然是 seq=1
        let first_data = &dev.written[1].1;
        assert_eq!(u16::from_le_bytes([first_data[5], first_data[6]]), 1);
    }

    #[test]
    fn handshake_is_read_only() {
        let profile = lookup(0x3633, 0x0033).unwrap();
        let mut dev = LoopbackTransport::new(profile.vid, profile.pid);
        let mut proto = H623::new();
        let hs = proto
            .handshake(&mut dev, profile, Timeouts::default())
            .unwrap();
        assert_eq!(hs.pushed, 0);
        assert!(dev.written.is_empty());
    }

    #[test]
    fn default_send_command_is_unsupported() {
        let profile = lookup(0x3633, 0x0033).unwrap();
        let mut dev = LoopbackTransport::new(profile.vid, profile.pid);
        let mut proto = H623::new();
        assert!(matches!(
            proto.send_command(&mut dev, profile, 0x01, &[], Timeouts::default()),
            Err(Error::Unsupported(_))
        ));
    }
}
