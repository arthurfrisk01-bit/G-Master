//! 画面方向修正。
//!
//! ASSASSIN V VISION 的屏在真机上是竖装 480×854，但面板相对图像坐标系转了
//! 180°：把一张正立的 480×854 JPEG 直接送进去，屏幕上是上下颠倒的；先转 180°
//! 再送就正了（2026-12-08 真机目视确认）。这是**这台设备**的属性，所以修正放在
//! 插件里，不改宿主渲染器，也不要求宿主支持"旋转"这个概念。
//!
//! 代价是每帧一次 JPEG 解码 + 重编码。桌面/仪表盘这类逐帧变化的画面约 20–40 ms；
//! 静态画面会命中一帧缓存（运行时会把同一张图重复推），几乎不花时间。

use crate::error::{Error, Result};

/// 重编码质量。原始帧一般是宿主按配置压出来的，这里只做一次几何变换，
/// 质量取高一点以减少二次压缩的可见损失。
const REQUALITY: u8 = 90;

/// 把 24bit RGB 像素缓冲转 180°（逐像素倒序，通道顺序不变）。
fn rotate_rgb180(src: &[u8], width: usize, height: usize) -> Vec<u8> {
    let pixels = width * height;
    let mut out = Vec::with_capacity(pixels * 3);
    for i in (0..pixels).rev() {
        out.extend_from_slice(&src[i * 3..i * 3 + 3]);
    }
    out
}

/// 把 8bit 灰度像素缓冲转 180°。
fn rotate_l8_180(src: &[u8]) -> Vec<u8> {
    let mut out = src.to_vec();
    out.reverse();
    out
}

/// 解码 → 转 180° → 重编码。非 RGB24 / L8 的 JPEG（如 CMYK）直接报错，
/// 不静默送出一张方向错误的图。
pub fn rotate180(jpeg: &[u8]) -> Result<Vec<u8>> {
    let mut decoder = jpeg_decoder::Decoder::new(jpeg);
    let pixels = decoder
        .decode()
        .map_err(|e| Error::Device(format!("rotate180: decode: {e}")))?;
    let info = decoder
        .info()
        .ok_or_else(|| Error::Device("rotate180: decode returned no info".into()))?;
    let width = info.width as usize;
    let height = info.height as usize;
    if width == 0 || height == 0 {
        return Err(Error::Device("rotate180: empty image".into()));
    }

    let mut out = Vec::new();
    let encoder = jpeg_encoder::Encoder::new(&mut out, REQUALITY);
    match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => {
            let rotated = rotate_rgb180(&pixels, width, height);
            encoder
                .encode(
                    &rotated,
                    info.width,
                    info.height,
                    jpeg_encoder::ColorType::Rgb,
                )
                .map_err(|e| Error::Device(format!("rotate180: encode: {e}")))?;
        }
        jpeg_decoder::PixelFormat::L8 => {
            let rotated = rotate_l8_180(&pixels);
            encoder
                .encode(
                    &rotated,
                    info.width,
                    info.height,
                    jpeg_encoder::ColorType::Luma,
                )
                .map_err(|e| Error::Device(format!("rotate180: encode: {e}")))?;
        }
        other => {
            return Err(Error::Device(format!(
                "rotate180: unsupported JPEG pixel format {other:?}"
            )))
        }
    }
    Ok(out)
}

/// 带一帧缓存的旋转器。
///
/// 运行时对静态画面会把同一份字节反复 `submit`，命中缓存就能省掉一次
/// 解码 + 重编码（480×854 约 20–40 ms）。
#[derive(Debug, Default)]
pub struct FrameRotator {
    last_input: Option<Vec<u8>>,
    last_output: Vec<u8>,
    pub frames: u64,
    pub cache_hits: u64,
}

impl FrameRotator {
    pub fn new() -> Self {
        Self::default()
    }

    /// 输入原样的 JPEG 字节，返回应该真正写到设备上的字节。
    pub fn rotate(&mut self, jpeg: &[u8]) -> Result<&[u8]> {
        if self.last_input.as_deref() == Some(jpeg) {
            self.cache_hits += 1;
            return Ok(&self.last_output);
        }
        let rotated = rotate180(jpeg)?;
        self.last_input = Some(jpeg.to_vec());
        self.last_output = rotated;
        self.frames += 1;
        Ok(&self.last_output)
    }

    /// 缓存命中率（0.0–1.0），日志与体检用。
    pub fn hit_rate(&self) -> f64 {
        let total = self.frames + self.cache_hits;
        if total == 0 {
            0.0
        } else {
            self.cache_hits as f64 / total as f64
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_jpeg(w: u16, h: u16, top: [u8; 3], bottom: [u8; 3]) -> Vec<u8> {
        // 上半天 top 色、下半天 bottom 色：转 180° 后上下应该对调。
        let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
        for y in 0..h {
            let c = if y < h / 2 { top } else { bottom };
            for _ in 0..w {
                rgb.extend_from_slice(&c);
            }
        }
        let mut out = Vec::new();
        jpeg_encoder::Encoder::new(&mut out, 95)
            .encode(&rgb, w, h, jpeg_encoder::ColorType::Rgb)
            .unwrap();
        out
    }

    fn decode_rgb(jpeg: &[u8]) -> (Vec<u8>, u16, u16) {
        let mut d = jpeg_decoder::Decoder::new(jpeg);
        let px = d.decode().unwrap();
        let info = d.info().unwrap();
        (px, info.width, info.height)
    }

    #[test]
    fn pixel_rotation_reverses_order() {
        let src = vec![1u8, 2, 3, 4, 5, 6];
        assert_eq!(rotate_rgb180(&src, 2, 1), vec![4, 5, 6, 1, 2, 3]);
    }

    #[test]
    fn pixel_rotation_handles_non_square_geometry() {
        // 3 列 × 2 行，每个像素用不同字节标记；180° 后应当整体倒序，
        // 既翻上下也翻左右——只做垂直翻转的错误实现过不了这个测试。
        let src: Vec<u8> = (0..(3 * 2 * 3)).map(|i| i as u8).collect();
        let out = rotate_rgb180(&src, 3, 2);
        let expected: Vec<u8> = (0..6u8).rev().flat_map(|p| [p * 3, p * 3 + 1, p * 3 + 2]).collect();
        assert_eq!(out, expected);
    }

    #[test]
    fn rotate180_flips_top_and_bottom() {
        let src = solid_jpeg(8, 8, [255, 0, 0], [0, 0, 255]);
        let out = rotate180(&src).unwrap();
        let (px, w, h) = decode_rgb(&out);
        assert_eq!((w, h), (8, 8));
        // 旋转后第一行应接近蓝色、最后一行接近红色。
        let first = &px[0..3];
        let last = &px[(px.len() - 3)..];
        assert!(first[2] > first[0], "top should be blue-ish: {first:?}");
        assert!(last[0] > last[2], "bottom should be red-ish: {last:?}");
    }

    #[test]
    fn rotator_caches_identical_frames() {
        let src = solid_jpeg(4, 4, [10, 20, 30], [40, 50, 60]);
        let mut r = FrameRotator::new();
        let a = r.rotate(&src).unwrap().to_vec();
        let b = r.rotate(&src).unwrap().to_vec();
        assert_eq!(a, b);
        assert_eq!(r.frames, 1);
        assert_eq!(r.cache_hits, 1);
        assert!((r.hit_rate() - 0.5).abs() < 1e-9);
    }

    #[test]
    fn rotator_handles_changing_frames() {
        let a = solid_jpeg(4, 4, [1, 2, 3], [4, 5, 6]);
        let b = solid_jpeg(4, 4, [7, 8, 9], [10, 11, 12]);
        let mut r = FrameRotator::new();
        r.rotate(&a).unwrap();
        r.rotate(&b).unwrap();
        assert_eq!(r.frames, 2);
        assert_eq!(r.cache_hits, 0);
    }

    #[test]
    fn rejects_non_jpeg() {
        assert!(rotate180(b"not a jpeg").is_err());
    }
}
