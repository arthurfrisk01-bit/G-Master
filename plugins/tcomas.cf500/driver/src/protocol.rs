//! CF500 图像帧的线协议（真机抓包，2026-12-04）。
//!
//! 每帧 JPEG 按 1020 字节切片，每片加 5 字节头，写成一个 1025 字节 HID 报告：
//!
//! ```text
//! [0x00][0x08][seq][0x00][flag] + JPEG chunk (<=1020 B, 最后一包补 0)
//!   seq  : 第 0 包 = 本帧总包数 N；第 i 包（i >= 1）= i
//!   flag : 第 0 包 = 0x80（起帧）；其余 = 0x00
//! ```
//!
//! `seq` 只有一个字节，所以一帧最多 255 包 = 260,100 字节 JPEG；此处的上限
//! 是设备协议约束，不是平台参数。

use gm_core::error::{Error, Result};

/// 图像通道的 HID 输出报告长度。
pub const REPORT_LEN: usize = 1025;
/// 帧头长度：`[0x00][0x08][seq][0x00][flag]`。
pub const HEADER_LEN: usize = 5;
/// 每个报告携带的图像字节数。
pub const CHUNK_LEN: usize = REPORT_LEN - HEADER_LEN;
/// 单字节 `seq` 允许的最大包数。
pub const MAX_PACKETS: usize = 255;
/// 一帧允许的最大 JPEG 字节数。
pub const MAX_JPEG_BYTES: usize = MAX_PACKETS * CHUNK_LEN;

const HEADER_0: u8 = 0x00;
const HEADER_1: u8 = 0x08;
const START_FLAG: u8 = 0x80;

/// 一帧 JPEG 需要多少个 1025 字节报告。
pub fn packet_count(jpeg_len: usize) -> usize {
    if jpeg_len == 0 {
        0
    } else {
        jpeg_len.div_ceil(CHUNK_LEN)
    }
}

/// 检查帧是否满足设备约束：非空、JPEG（SOI `FFD8`）、不超过 255 包。
pub fn validate_jpeg(jpeg: &[u8]) -> Result<()> {
    if jpeg.is_empty() {
        return Err(Error::Capability("empty frame".into()));
    }
    if jpeg.len() > MAX_JPEG_BYTES {
        return Err(Error::Capability(format!(
            "JPEG frame too large for CF500: {} bytes > {} (255 packets)",
            jpeg.len(),
            MAX_JPEG_BYTES
        )));
    }
    if jpeg.len() < 2 || jpeg[0] != 0xFF || jpeg[1] != 0xD8 {
        return Err(Error::Capability(
            "frame is not a JPEG stream (missing 0xFFD8 SOI)".into(),
        ));
    }
    Ok(())
}

/// 组一个 1025 字节报告。`packet_index` 从 0 开始，`total_packets` 是整帧包数。
pub fn build_report(packet_index: usize, total_packets: usize, chunk: &[u8]) -> [u8; REPORT_LEN] {
    debug_assert!(total_packets > 0 && total_packets <= MAX_PACKETS);
    debug_assert!(packet_index < total_packets);
    let mut out = [0u8; REPORT_LEN];
    out[0] = HEADER_0;
    out[1] = HEADER_1;
    out[2] = if packet_index == 0 {
        total_packets as u8
    } else {
        packet_index as u8
    };
    out[3] = 0x00;
    out[4] = if packet_index == 0 { START_FLAG } else { 0x00 };
    let n = chunk.len().min(CHUNK_LEN);
    out[HEADER_LEN..HEADER_LEN + n].copy_from_slice(&chunk[..n]);
    out
}

/// 把一帧 JPEG 编成完整的报告序列。
pub fn encode_frame(jpeg: &[u8]) -> Result<Vec<[u8; REPORT_LEN]>> {
    validate_jpeg(jpeg)?;
    let total = packet_count(jpeg.len());
    let mut reports = Vec::with_capacity(total);
    for (index, chunk) in jpeg.chunks(CHUNK_LEN).enumerate() {
        reports.push(build_report(index, total, chunk));
    }
    Ok(reports)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_count_rounds_up_and_respects_the_byte_sequence_limit() {
        assert_eq!(packet_count(0), 0);
        assert_eq!(packet_count(1), 1);
        assert_eq!(packet_count(CHUNK_LEN), 1);
        assert_eq!(packet_count(CHUNK_LEN + 1), 2);
        assert_eq!(packet_count(MAX_JPEG_BYTES), MAX_PACKETS);
        assert_eq!(packet_count(MAX_JPEG_BYTES + 1), MAX_PACKETS + 1);
    }

    #[test]
    fn first_packet_carries_total_count_and_start_flag() {
        let report = build_report(0, 3, &[0xAA, 0xBB]);
        assert_eq!(&report[..HEADER_LEN], &[0x00, 0x08, 3, 0x00, 0x80]);
        assert_eq!(&report[HEADER_LEN..HEADER_LEN + 2], &[0xAA, 0xBB]);
        assert!(report[HEADER_LEN + 2..].iter().all(|b| *b == 0));
    }

    #[test]
    fn later_packets_carry_their_index_and_no_start_flag() {
        let report = build_report(2, 3, &[0xCC]);
        assert_eq!(&report[..HEADER_LEN], &[0x00, 0x08, 2, 0x00, 0x00]);
        assert_eq!(report[HEADER_LEN], 0xCC);
    }

    #[test]
    fn encode_frame_reassembles_original_jpeg() {
        let mut jpeg = vec![0xFF, 0xD8];
        jpeg.extend((0..2500).map(|i| (i % 251) as u8));
        let reports = encode_frame(&jpeg).unwrap();
        assert_eq!(reports.len(), jpeg.len().div_ceil(CHUNK_LEN));
        let joined: Vec<u8> = reports
            .iter()
            .flat_map(|r| r[HEADER_LEN..].iter().copied())
            .take(jpeg.len())
            .collect();
        assert_eq!(joined, jpeg);
    }

    #[test]
    fn rejects_empty_non_jpeg_and_oversized_frames() {
        assert!(matches!(validate_jpeg(&[]), Err(Error::Capability(_))));
        assert!(matches!(
            validate_jpeg(&[0x00, 0x01]),
            Err(Error::Capability(_))
        ));
        let mut too_big = vec![0x00u8; MAX_JPEG_BYTES + 1];
        too_big[0] = 0xFF;
        too_big[1] = 0xD8;
        assert!(matches!(
            validate_jpeg(&too_big),
            Err(Error::Capability(_))
        ));
    }
}
