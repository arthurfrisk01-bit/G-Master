//! 帧与分片。
//!
//! 屏幕驱动最热的路径就是"一帧图像 → 一串 USB 写"。这里刻意不引入
//! 编码器抽象：画面先由调用方编码成 JPEG 字节，驱动只负责搬运与节奏。

use std::time::Instant;

/// 帧类型。视频帧允许丢，静态帧不允许。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameKind {
    Still,
    Video,
}

/// 一帧已编码的画面。
#[derive(Clone, Debug)]
pub struct EncodedFrame {
    pub kind: FrameKind,
    /// JPEG（或其他面板原生格式）字节。
    pub data: Vec<u8>,
    /// 单调递增序号，用于设备端去重与丢帧判断。
    pub seq: u32,
}

impl EncodedFrame {
    pub fn new(kind: FrameKind, data: Vec<u8>, seq: u32) -> Self {
        Self { kind, data, seq }
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// 是否为 JPEG 流（SOI 0xFFD8）。用来在下载/编码出错时尽早失败。
    pub fn is_jpeg(&self) -> bool {
        self.data.len() >= 2 && self.data[0] == 0xFF && self.data[1] == 0xD8
    }
}

/// 按固定大小切分，最后一片可短。
pub fn chunk_iter(data: &[u8], chunk: usize) -> impl Iterator<Item = &[u8]> {
    let chunk = chunk.max(1);
    data.chunks(chunk)
}

/// 上行统计，供 CLI 与接口层展示瞬时帧率/带宽。
#[derive(Clone, Copy, Debug, Default)]
pub struct UploadStats {
    pub bytes: usize,
    pub packets: usize,
    pub elapsed_us: u128,
}

impl UploadStats {
    pub fn throughput_kbps(&self) -> f64 {
        if self.elapsed_us == 0 {
            return 0.0;
        }
        (self.bytes as f64 / 1024.0) / (self.elapsed_us as f64 / 1_000_000.0)
    }

    pub fn packets_per_sec(&self) -> f64 {
        if self.elapsed_us == 0 {
            return 0.0;
        }
        self.packets as f64 / (self.elapsed_us as f64 / 1_000_000.0)
    }
}

/// 轻量节流器：保证两次提交之间至少间隔 `min_interval`。
#[derive(Debug)]
pub struct Pacer {
    min_interval_us: u128,
    last: Option<Instant>,
}

impl Pacer {
    pub fn new(fps: u32) -> Self {
        let min_interval_us = if fps == 0 { 0 } else { 1_000_000 / fps as u128 };
        Self {
            min_interval_us,
            last: None,
        }
    }

    /// 返回为达标还需等待的时长；同时更新内部时间戳。
    pub fn tick(&mut self) -> Option<std::time::Duration> {
        let now = Instant::now();
        let wait = match self.last {
            Some(prev) => {
                let elapsed = now.duration_since(prev).as_micros();
                if elapsed < self.min_interval_us {
                    Some(std::time::Duration::from_micros(
                        (self.min_interval_us - elapsed) as u64,
                    ))
                } else {
                    None
                }
            }
            None => None,
        };
        self.last = Some(now + wait.unwrap_or_default());
        wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_cover_all_bytes_once() {
        let data: Vec<u8> = (0..1000).map(|i| (i % 256) as u8).collect();
        let parts: Vec<&[u8]> = chunk_iter(&data, 64).collect();
        assert_eq!(parts.len(), 16); // 15*64 + 40
        assert_eq!(parts.iter().map(|p| p.len()).sum::<usize>(), 1000);
        assert_eq!(parts.last().unwrap().len(), 40);
        // 拼接后与原始数据一致
        let joined: Vec<u8> = parts.concat();
        assert_eq!(joined, data);
    }

    #[test]
    fn chunk_size_zero_does_not_hang() {
        let data = [1u8, 2, 3];
        assert_eq!(chunk_iter(&data, 0).count(), 3);
    }

    #[test]
    fn jpeg_detection() {
        let f = EncodedFrame::new(FrameKind::Still, vec![0xFF, 0xD8, 0xFF, 0xE0], 1);
        assert!(f.is_jpeg());
        let bad = EncodedFrame::new(FrameKind::Still, vec![0x00, 0x01], 2);
        assert!(!bad.is_jpeg());
    }

    #[test]
    fn pacer_enforces_interval() {
        let mut p = Pacer::new(60);
        assert!(p.tick().is_none()); // 第一次不等
                                     // 紧接着第二次应要求等待
        assert!(p.tick().is_some());
    }

    #[test]
    fn stats_throughput() {
        let s = UploadStats {
            bytes: 1024 * 100,
            packets: 200,
            elapsed_us: 1_000_000,
        };
        assert!((s.throughput_kbps() - 100.0).abs() < 0.001);
        assert!((s.packets_per_sec() - 200.0).abs() < 0.001);
    }
}
