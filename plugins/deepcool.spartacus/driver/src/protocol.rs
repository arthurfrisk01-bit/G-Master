//! 线协议。
//!
//! 目前实现两种，差别很大，不能混用：
//!
//! ## `L086` — DeepCool SPARTACUS（已真机抓包确认）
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
//! * 每一帧的 `seq` 都从 1 重新开始，因此接收端可以按包计数校验完整性。
//! * 一轮传输固定是 `1 + count + 1` 个 512 字节写。
//!
//! 以上字段在 289 帧真机抓包上逐帧校验通过（见 `docs/protocol-l086.md`）。
//!
//! ## `DeepCool`（48 字节命令帧）— MYSTIQUE 参考实现，未确认
//!
//! MYSTIQUE 公开逆向资料里的格式：`AA 2E | cmd | payload(39) | "HIDC" | sum16`。
//! 仅作为同厂协议对照保留，**不用于 SPARTACUS**。

use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::frame::{EncodedFrame, UploadStats};
use crate::profile::Profile;
use crate::transport::{Timeouts, Transport};

// ---------------------------------------------------------------- L086 (SPARTACUS)

/// L086 的 USB 传输单元：固定 512 字节（High-Speed bulk 的 max packet size）。
pub const L086_PACKET_LEN: usize = 512;
/// 每个 `trans` 包能携带的图像字节数：512 - 5(magic) - 2(seq)。
pub const L086_DATA_LEN: usize = L086_PACKET_LEN - 7;
/// 头部版本/格式字节，抓包中恒为 1。
pub const L086_VERSION: u8 = 1;
pub const L086_START_MAGIC: [u8; 5] = *b"Start";
pub const L086_CHUNK_MAGIC: [u8; 5] = *b"trans";
pub const L086_FINISH_MAGIC: [u8; 10] = *b"DCLdfinish";

/// 一帧需要的 `trans` 包个数。
pub fn l086_packet_count(len: usize) -> usize {
    len.div_ceil(L086_DATA_LEN)
}

/// 组 `Start` 包：长度 + 校验 + 包数，其余补零。
pub fn l086_start_packet(len: usize, sum16: u16, count: u16) -> [u8; L086_PACKET_LEN] {
    let mut out = [0u8; L086_PACKET_LEN];
    out[0..5].copy_from_slice(&L086_START_MAGIC);
    out[5] = L086_VERSION;
    out[6..10].copy_from_slice(&(len as u32).to_le_bytes());
    out[10..12].copy_from_slice(&sum16.to_le_bytes());
    out[12..14].copy_from_slice(&count.to_le_bytes());
    out
}

/// 组一个 `trans` 数据包；`chunk` 超过 505 字节会被截断，不足则补零。
pub fn l086_data_packet(seq: u16, chunk: &[u8]) -> [u8; L086_PACKET_LEN] {
    let mut out = [0u8; L086_PACKET_LEN];
    out[0..5].copy_from_slice(&L086_CHUNK_MAGIC);
    out[5..7].copy_from_slice(&seq.to_le_bytes());
    let n = chunk.len().min(L086_DATA_LEN);
    out[7..7 + n].copy_from_slice(&chunk[..n]);
    out
}

/// 组结束包。
pub fn l086_finish_packet() -> [u8; L086_PACKET_LEN] {
    let mut out = [0u8; L086_PACKET_LEN];
    out[..L086_FINISH_MAGIC.len()].copy_from_slice(&L086_FINISH_MAGIC);
    out
}

/// 字节累加和（16 位回绕）。L086 的 `Start` 报文字段就是它。
pub fn checksum16(bytes: &[u8]) -> u16 {
    bytes
        .iter()
        .fold(0u16, |acc, b| acc.wrapping_add(*b as u16))
}

// ---------------------------------------------------------------- L086 命令通道（0x04）

/// 通用命令帧长度：`AA 2E | cmd | payload(41) | sum16`。
pub const L086_CMD_LEN: usize = 46;
pub const L086_CMD_PAYLOAD_LEN: usize = L086_CMD_LEN - 2 - 1 - 2;
pub const L086_CMD_MAGIC: [u8; 2] = [0xAA, 0x2E];

/// 官方应用在开流前发一次的启动命令。
pub const L086_CMD_START_STREAM: u8 = 0x05;

/// 组一条 46 字节通用命令。校验和覆盖前 44 字节。
pub fn l086_command(cmd: u8, payload: &[u8]) -> [u8; L086_CMD_LEN] {
    let mut out = [0u8; L086_CMD_LEN];
    out[0..2].copy_from_slice(&L086_CMD_MAGIC);
    out[2] = cmd;
    let n = payload.len().min(L086_CMD_PAYLOAD_LEN);
    out[3..3 + n].copy_from_slice(&payload[..n]);
    let sum = checksum16(&out[..L086_CMD_LEN - 2]);
    out[L086_CMD_LEN - 2..].copy_from_slice(&sum.to_le_bytes());
    out
}

/// 开流命令的报文（抓包样本：`AA 2E 05 01 00… DE 00`）。
pub fn l086_start_stream_packet() -> [u8; L086_CMD_LEN] {
    l086_command(L086_CMD_START_STREAM, &[0x01])
}

/// DeepCool SPARTACUS / L086 协议。
#[derive(Debug, Default)]
pub struct L086 {
    session_started: bool,
}

impl L086 {
    pub const fn new() -> Self {
        Self {
            session_started: false,
        }
    }
}

impl ScreenProtocol for L086 {
    fn handshake(
        &mut self,
        _transport: &mut dyn Transport,
        _profile: &Profile,
        _timeouts: Timeouts,
    ) -> Result<Handshake> {
        // 抓包里没有设备主动推送；不读端点，避免 probe 白等 500ms。
        Ok(Handshake::default())
    }

    /// 官方应用打开设备后先向 0x04 发一条 `05 01`，再开始向 0x02 推帧。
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
        let packet = l086_start_stream_packet();
        let n = transport.write_bulk(profile.command.out, &packet, timeouts.bulk)?;
        if n != L086_CMD_LEN {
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
        let count = l086_packet_count(data.len());
        if count > u16::MAX as usize {
            return Err(Error::Protocol("frame too large for L086 (count > u16)"));
        }
        let Some(stream) = profile.stream else {
            return Err(Error::Protocol("L086 profile has no image endpoint"));
        };

        let started = Instant::now();
        let ep = stream.out;
        let mut bytes = 0;
        let mut packets = 0;

        let mut write = |payload: &[u8; L086_PACKET_LEN]| -> Result<()> {
            let n = transport.write_bulk(ep, payload, timeouts.bulk)?;
            if n != L086_PACKET_LEN {
                return Err(Error::Transport(
                    "short bulk write (expected 512-byte packet)".into(),
                ));
            }
            bytes += n;
            packets += 1;
            Ok(())
        };

        write(&l086_start_packet(
            data.len(),
            checksum16(data),
            count as u16,
        ))?;
        for (i, chunk) in data.chunks(L086_DATA_LEN).enumerate() {
            // count <= u16::MAX，循环内 i+1 不会溢出。
            write(&l086_data_packet((i + 1) as u16, chunk))?;
        }
        write(&l086_finish_packet())?;

        Ok(UploadReport {
            bytes,
            packets,
            elapsed: started.elapsed(),
        })
    }
}

// ---------------------------------------------------------------- 48 字节命令帧（MYSTIQUE 参考）

pub const CMD_LEN: usize = 48;
pub const MAGIC: [u8; 2] = [0xAA, 0x2E];
pub const TAG: [u8; 4] = *b"HIDC";
/// 48 - 2(magic) - 1(cmd) - 4(tag) - 2(sum16)
pub const PAYLOAD_LEN: usize = CMD_LEN - 2 - 1 - 4 - 2;
pub const TAG_OFFSET: usize = 2 + 1 + PAYLOAD_LEN;
pub const SUM_OFFSET: usize = TAG_OFFSET + 4;

pub const IMAGE_MAGIC: [u8; 4] = *b"DCLd";
pub const IMAGE_DONE: &[u8] = b"dcldfinish";
pub const IMAGE_HEADER_LEN: usize = 64;

/// 组一条 48 字节命令帧（MYSTIQUE 风格）。
pub fn build_command(cmd: u8, payload: &[u8]) -> [u8; CMD_LEN] {
    let mut out = [0u8; CMD_LEN];
    out[0..2].copy_from_slice(&MAGIC);
    out[2] = cmd;
    let n = payload.len().min(PAYLOAD_LEN);
    out[3..3 + n].copy_from_slice(&payload[..n]);
    out[TAG_OFFSET..TAG_OFFSET + 4].copy_from_slice(&TAG);
    let sum = checksum16(&out[..SUM_OFFSET]);
    out[SUM_OFFSET..].copy_from_slice(&sum.to_le_bytes());
    out
}

/// 设备回帧（同样是 48 字节布局）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reply {
    pub cmd: u8,
    pub payload: [u8; PAYLOAD_LEN],
}

pub fn parse_reply(buf: &[u8]) -> Result<Reply> {
    if buf.len() < CMD_LEN {
        return Err(Error::Protocol("reply shorter than 48 bytes"));
    }
    if buf[0..2] != MAGIC {
        return Err(Error::Protocol("bad magic in reply"));
    }
    if buf[TAG_OFFSET..TAG_OFFSET + 4] != TAG {
        return Err(Error::Protocol("bad tag in reply"));
    }
    let expected = u16::from_le_bytes([buf[SUM_OFFSET], buf[SUM_OFFSET + 1]]);
    let actual = checksum16(&buf[..SUM_OFFSET]);
    if expected != actual {
        return Err(Error::Checksum { expected, actual });
    }
    let mut payload = [0u8; PAYLOAD_LEN];
    payload.copy_from_slice(&buf[3..3 + PAYLOAD_LEN]);
    Ok(Reply {
        cmd: buf[2],
        payload,
    })
}

/// 图像上传头（MYSTIQUE 风格，字段顺序未在真机确认）。
pub fn image_header(len: usize, checksum: u16, id: u16) -> [u8; IMAGE_HEADER_LEN] {
    let mut out = [0u8; IMAGE_HEADER_LEN];
    out[0..4].copy_from_slice(&IMAGE_MAGIC);
    out[4..8].copy_from_slice(&(len as u32).to_le_bytes());
    out[8..10].copy_from_slice(&checksum.to_le_bytes());
    out[10..12].copy_from_slice(&id.to_le_bytes());
    out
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

/// 48 字节命令帧协议（MYSTIQUE 参考）。
#[derive(Debug, Default)]
pub struct DeepCool {
    next_id: u16,
}

impl DeepCool {
    pub const fn new() -> Self {
        Self { next_id: 1 }
    }

    fn take_id(&mut self) -> u16 {
        let id = self.next_id.max(1);
        self.next_id = id.wrapping_add(1);
        if self.next_id == 0 {
            self.next_id = 1;
        }
        id
    }
}

impl ScreenProtocol for DeepCool {
    fn handshake(
        &mut self,
        transport: &mut dyn Transport,
        profile: &Profile,
        timeouts: Timeouts,
    ) -> Result<Handshake> {
        let Some(stream) = profile.stream else {
            return Ok(Handshake::default());
        };
        let mut buf = vec![0u8; profile.max_packet.max(64)];
        match transport.read_bulk(stream.in_, &mut buf, timeouts.bulk) {
            Ok(0) => Ok(Handshake::default()),
            Ok(n) => {
                buf.truncate(n);
                Ok(Handshake {
                    pushed: n,
                    sample: buf,
                })
            }
            // 设备不主动推数据是常态，不是错误。
            Err(Error::Timeout { .. }) => Ok(Handshake::default()),
            Err(e) => Err(e),
        }
    }

    fn upload(
        &mut self,
        transport: &mut dyn Transport,
        profile: &Profile,
        frame: &EncodedFrame,
        timeouts: Timeouts,
    ) -> Result<UploadReport> {
        let started = Instant::now();
        let mut bytes = 0;
        let mut packets = 0;
        let ep = profile.command.out;

        let id = self.take_id();
        let header = image_header(frame.len(), checksum16(&frame.data), id);
        bytes += transport.write_bulk(ep, &header, timeouts.bulk)?;
        packets += 1;

        for part in frame.data.chunks(profile.chunk.max(1)) {
            bytes += transport.write_bulk(ep, part, timeouts.bulk)?;
            packets += 1;
        }

        bytes += transport.write_bulk(ep, IMAGE_DONE, timeouts.bulk)?;
        packets += 1;

        Ok(UploadReport {
            bytes,
            packets,
            elapsed: started.elapsed(),
        })
    }

    fn send_command(
        &mut self,
        transport: &mut dyn Transport,
        profile: &Profile,
        cmd: u8,
        payload: &[u8],
        timeouts: Timeouts,
    ) -> Result<usize> {
        let packet = build_command(cmd, payload);
        transport.write_bulk(profile.command.out, &packet, timeouts.bulk)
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

    // ---------------------------------------------------------------- L086

    #[test]
    fn l086_checksum_wraps_at_16_bits() {
        assert_eq!(checksum16(&[0xFF; 4]), 0x03FC);
        assert_eq!(checksum16(&[0x01, 0x02, 0x03]), 6);
    }

    /// 抓包里的开流命令（0x04 端点，46 字节）：
    /// `AA 2E 05 01 00…00 DE 00`。
    #[test]
    fn l086_start_stream_command_matches_capture() {
        let pkt = l086_start_stream_packet();
        assert_eq!(pkt.len(), 46);
        assert_eq!(&pkt[0..4], &[0xAA, 0x2E, 0x05, 0x01]);
        assert!(pkt[4..44].iter().all(|b| *b == 0));
        assert_eq!(u16::from_le_bytes([pkt[44], pkt[45]]), 0x00DE);
    }

    #[test]
    fn l086_begin_session_writes_once_on_command_endpoint() {
        let profile = lookup(0x3633, 0x0027).unwrap();
        let mut dev = LoopbackTransport::new(profile.vid, profile.pid);
        let mut proto = L086::new();

        proto
            .begin_session(&mut dev, profile, Timeouts::default())
            .unwrap();
        proto
            .begin_session(&mut dev, profile, Timeouts::default())
            .unwrap();

        assert_eq!(dev.written.len(), 1);
        assert_eq!(dev.written[0].0, 0x04);
        assert_eq!(dev.written[0].1.len(), 46);
        assert_eq!(dev.written[0].1, l086_start_stream_packet());
    }

    #[test]
    fn l086_packet_count_rounds_up() {
        assert_eq!(l086_packet_count(0), 0);
        assert_eq!(l086_packet_count(1), 1);
        assert_eq!(l086_packet_count(505), 1);
        assert_eq!(l086_packet_count(506), 2);
        assert_eq!(l086_packet_count(90264), 179);
    }

    /// 用真机抓到的第一帧（frame-0000.jpg）的字段做黄金样本：
    /// len=90264, sum16=0x8414, count=179。
    #[test]
    fn l086_start_packet_matches_capture() {
        let pkt = l086_start_packet(90264, 0x8414, 179);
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
    fn l086_data_packet_layout_and_padding() {
        let chunk: Vec<u8> = (0..505).map(|i| i as u8).collect();
        let pkt = l086_data_packet(1, &chunk);
        assert_eq!(&pkt[0..5], b"trans");
        assert_eq!(u16::from_le_bytes([pkt[5], pkt[6]]), 1);
        assert_eq!(&pkt[7..], &chunk[..]);

        // 短包补零
        let short = l086_data_packet(2, &[0xAA, 0xBB]);
        assert_eq!(u16::from_le_bytes([short[5], short[6]]), 2);
        assert_eq!(&short[7..9], &[0xAA, 0xBB]);
        assert!(short[9..].iter().all(|b| *b == 0));
    }

    #[test]
    fn l086_finish_packet_layout() {
        let pkt = l086_finish_packet();
        assert_eq!(&pkt[..10], b"DCLdfinish");
        assert!(pkt[10..].iter().all(|b| *b == 0));
    }

    #[test]
    fn l086_upload_writes_exact_packet_sequence() {
        let profile = lookup(0x3633, 0x0027).unwrap();
        let frame = sample_frame(); // 1002 字节 → 2 个 trans 包
        let mut dev = LoopbackTransport::new(profile.vid, profile.pid);
        let mut proto = L086::new();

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
    fn l086_upload_rejects_empty_frame() {
        let profile = lookup(0x3633, 0x0027).unwrap();
        let frame = EncodedFrame::new(crate::frame::FrameKind::Still, Vec::new(), 1);
        let mut dev = LoopbackTransport::new(profile.vid, profile.pid);
        let mut proto = L086::new();
        assert!(matches!(
            proto.upload(&mut dev, profile, &frame, Timeouts::default()),
            Err(Error::Protocol(_))
        ));
        assert!(dev.written.is_empty());
    }

    #[test]
    fn l086_upload_sequence_restarts_each_frame() {
        let profile = lookup(0x3633, 0x0027).unwrap();
        let frame = sample_frame();
        let mut dev = LoopbackTransport::new(profile.vid, profile.pid);
        let mut proto = L086::new();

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
    fn l086_handshake_is_read_only() {
        let profile = lookup(0x3633, 0x0027).unwrap();
        let mut dev = LoopbackTransport::new(profile.vid, profile.pid);
        let mut proto = L086::new();
        let hs = proto
            .handshake(&mut dev, profile, Timeouts::default())
            .unwrap();
        assert_eq!(hs.pushed, 0);
        assert!(dev.written.is_empty());
    }

    // ---------------------------------------------------------------- MYSTIQUE 参考协议

    #[test]
    fn command_layout_is_exact() {
        let pkt = build_command(0x05, &[0x11, 0x22]);
        assert_eq!(pkt.len(), 48);
        assert_eq!(&pkt[0..2], &[0xAA, 0x2E]);
        assert_eq!(pkt[2], 0x05);
        assert_eq!(&pkt[3..5], &[0x11, 0x22]);
        // 剩余 payload 零填充
        assert!(pkt[5..42].iter().all(|b| *b == 0));
        assert_eq!(&pkt[42..46], b"HIDC");
        let sum = u16::from_le_bytes([pkt[46], pkt[47]]);
        assert_eq!(sum, checksum16(&pkt[..46]));
    }

    #[test]
    fn long_payload_is_truncated_to_39() {
        let payload = [0xABu8; 100];
        let pkt = build_command(1, &payload);
        assert_eq!(&pkt[3..42], &[0xAB; 39]);
    }

    #[test]
    fn reply_roundtrip() {
        let mut pkt = build_command(0x33, &[1, 2, 3]);
        let reply = parse_reply(&pkt).unwrap();
        assert_eq!(reply.cmd, 0x33);
        assert_eq!(&reply.payload[..3], &[1, 2, 3]);

        pkt[SUM_OFFSET] ^= 0xFF;
        assert!(matches!(parse_reply(&pkt), Err(Error::Checksum { .. })));
    }

    #[test]
    fn reply_rejects_bad_magic_and_short_buffers() {
        assert!(matches!(parse_reply(&[0u8; 47]), Err(Error::Protocol(_))));
        let mut pkt = build_command(1, &[]);
        pkt[0] = 0x00;
        assert!(matches!(parse_reply(&pkt), Err(Error::Protocol(_))));
    }

    #[test]
    fn mystique_image_header_fields() {
        let h = image_header(0x1234, 0xBEEF, 9);
        assert_eq!(&h[0..4], b"DCLd");
        assert_eq!(u32::from_le_bytes([h[4], h[5], h[6], h[7]]), 0x1234);
        assert_eq!(u16::from_le_bytes([h[8], h[9]]), 0xBEEF);
        assert_eq!(u16::from_le_bytes([h[10], h[11]]), 9);
        assert!(h[12..].iter().all(|b| *b == 0));
    }

    #[test]
    fn mystique_upload_writes_header_body_and_terminator() {
        let profile = lookup(0x3633, 0x0009).unwrap();
        let frame = sample_frame();
        let mut dev = LoopbackTransport::new(profile.vid, profile.pid);
        let mut proto = DeepCool::new();

        let report = proto
            .upload(&mut dev, profile, &frame, Timeouts::default())
            .unwrap();

        let expected_packets = 1 + 1002usize.div_ceil(profile.chunk) + 1;
        assert_eq!(report.packets, expected_packets);
        assert_eq!(report.bytes, 64 + 1002 + IMAGE_DONE.len());

        assert_eq!(dev.written.first().unwrap().1.len(), IMAGE_HEADER_LEN);
        assert_eq!(&dev.written.first().unwrap().1[0..4], b"DCLd");
        assert_eq!(dev.written.last().unwrap().1, IMAGE_DONE);

        let mut body = Vec::new();
        for (_, part) in &dev.written[1..dev.written.len() - 1] {
            assert!(part.len() <= profile.chunk);
            body.extend_from_slice(part);
        }
        assert_eq!(body, frame.data);
    }

    #[test]
    fn mystique_upload_ids_increment_and_wrap() {
        let profile = lookup(0x3633, 0x0009).unwrap();
        let mut proto = DeepCool::new();
        proto.next_id = u16::MAX;
        let frame = sample_frame();
        let mut dev = LoopbackTransport::new(profile.vid, profile.pid);

        proto
            .upload(&mut dev, profile, &frame, Timeouts::default())
            .unwrap();
        proto
            .upload(&mut dev, profile, &frame, Timeouts::default())
            .unwrap();

        let id1 = u16::from_le_bytes([dev.written[0].1[10], dev.written[0].1[11]]);
        let second_header = &dev.written[dev.written.len() / 2..]
            .iter()
            .find(|(_, d)| d.len() == IMAGE_HEADER_LEN)
            .unwrap()
            .1;
        let id2 = u16::from_le_bytes([second_header[10], second_header[11]]);
        assert_eq!(id1, u16::MAX);
        assert_eq!(id2, 1);
    }

    #[test]
    fn mystique_send_command_emits_single_48_byte_frame() {
        let profile = lookup(0x3633, 0x0009).unwrap();
        let mut dev = LoopbackTransport::new(profile.vid, profile.pid);
        let mut proto = DeepCool::new();
        let n = proto
            .send_command(&mut dev, profile, 0x0A, &[0x99], Timeouts::default())
            .unwrap();
        assert_eq!(n, 48);
        assert_eq!(dev.written.len(), 1);
        assert_eq!(dev.written[0].0, profile.command.out);
    }

    #[test]
    fn default_send_command_is_unsupported_for_l086() {
        let profile = lookup(0x3633, 0x0027).unwrap();
        let mut dev = LoopbackTransport::new(profile.vid, profile.pid);
        let mut proto = L086::new();
        assert!(matches!(
            proto.send_command(&mut dev, profile, 0x01, &[], Timeouts::default()),
            Err(Error::Unsupported(_))
        ));
    }
}
