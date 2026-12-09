//! An RGBA8 canvas with anti-aliased primitives.
//!
//! Everything the render engine draws goes through here: the layout code never
//! touches pixels, and the canvas never knows what a widget is. That split is
//! what lets a scene be rendered to a PNG for review and to a JPEG for a
//! driver without two drawing implementations.

use crate::color::Rgba;
use crate::geom::Rect;

/// Encoder failures are reported separately from layout problems: a bad scene
/// is a programming error, a failed encode is an environment/IO problem.
#[derive(Debug)]
pub enum EncodeError {
    Png(String),
    Jpeg(String),
}

impl std::fmt::Display for EncodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EncodeError::Png(m) => write!(f, "png encode: {m}"),
            EncodeError::Jpeg(m) => write!(f, "jpeg encode: {m}"),
        }
    }
}

impl std::error::Error for EncodeError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Canvas {
    width: u32,
    height: u32,
    pixels: Vec<Rgba>,
}

impl Canvas {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![Rgba::TRANSPARENT; (width as usize) * (height as usize)],
        }
    }

    pub fn filled(width: u32, height: u32, color: Rgba) -> Self {
        let mut canvas = Self::new(width, height);
        canvas.clear(color);
        canvas
    }

    /// Wrap an existing RGBA buffer, e.g. a screenshot composited by a native
    /// window. Returns `None` when the buffer length does not match the size, so
    /// a bad call cannot produce a canvas with torn rows.
    pub fn from_rgba(width: u32, height: u32, pixels: Vec<Rgba>) -> Option<Self> {
        if pixels.len() != (width as usize).checked_mul(height as usize)? {
            return None;
        }
        Some(Self {
            width,
            height,
            pixels,
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn size(&self) -> crate::geom::Size {
        crate::geom::Size::new(self.width, self.height)
    }

    pub fn pixels(&self) -> &[Rgba] {
        &self.pixels
    }

    pub fn pixel(&self, x: u32, y: u32) -> Option<Rgba> {
        if x >= self.width || y >= self.height {
            return None;
        }
        Some(self.pixels[(y as usize) * (self.width as usize) + x as usize])
    }

    /// Replace one pixel, ignoring bounds.
    pub fn put(&mut self, x: u32, y: u32, color: Rgba) {
        if x < self.width && y < self.height {
            let index = (y as usize) * (self.width as usize) + x as usize;
            self.pixels[index] = color;
        }
    }

    pub fn blend(&mut self, x: u32, y: u32, color: Rgba) {
        if color.a == 0 || x >= self.width || y >= self.height {
            return;
        }
        let index = (y as usize) * (self.width as usize) + x as usize;
        let dst = self.pixels[index];
        self.pixels[index] = color.over(dst);
    }

    pub fn clear(&mut self, color: Rgba) {
        if color.a == 255 {
            self.pixels.fill(color);
        } else {
            for pixel in &mut self.pixels {
                *pixel = color.over(*pixel);
            }
        }
    }

    pub fn fill_rect(&mut self, rect: Rect, color: Rgba) {
        self.fill_round_rect(rect, 0, color);
    }

    /// Anti-aliased rounded rectangle fill using a signed distance field.
    pub fn fill_round_rect(&mut self, rect: Rect, radius: u32, color: Rgba) {
        if color.a == 0 {
            return;
        }
        let Some((x0, y0, x1, y1)) = self.clip_bounds(rect) else {
            return;
        };
        let radius = radius.min(rect.width / 2).min(rect.height / 2) as f32;
        for y in y0..y1 {
            for x in x0..x1 {
                let coverage = round_rect_coverage(x as f32 + 0.5, y as f32 + 0.5, rect, radius);
                if coverage > 0.0 {
                    let alpha = (color.a as f32 * coverage).round() as u8;
                    self.blend(x, y, color.with_alpha(alpha));
                }
            }
        }
    }

    /// Vertical linear gradient; `rect` is clipped like every other primitive.
    pub fn fill_vertical_gradient(&mut self, rect: Rect, top: Rgba, bottom: Rgba) {
        let Some((x0, y0, x1, y1)) = self.clip_bounds(rect) else {
            return;
        };
        let height = rect.height.max(1) as f32;
        for y in y0..y1 {
            let t = ((y as f32 + 0.5) - rect.y as f32) / height;
            let color = Rgba::lerp(top, bottom, t);
            for x in x0..x1 {
                self.blend(x, y, color);
            }
        }
    }

    /// Rounded rectangle outline of `width` pixels.
    pub fn stroke_round_rect(&mut self, rect: Rect, radius: u32, width: u32, color: Rgba) {
        if width == 0 || color.a == 0 {
            return;
        }
        let Some((x0, y0, x1, y1)) = self.clip_bounds(rect) else {
            return;
        };
        let radius = radius.min(rect.width / 2).min(rect.height / 2) as f32;
        let half = width as f32 / 2.0;
        for y in y0..y1 {
            for x in x0..x1 {
                let distance = round_rect_sdf(x as f32 + 0.5, y as f32 + 0.5, rect, radius);
                let coverage = (0.5 - (distance.abs() - half)).clamp(0.0, 1.0);
                if coverage > 0.0 {
                    self.blend(x, y, color.with_alpha((color.a as f32 * coverage) as u8));
                }
            }
        }
    }

    pub fn draw_line(&mut self, from: (i32, i32), to: (i32, i32), width: u32, color: Rgba) {
        if width == 0 || color.a == 0 {
            return;
        }
        let radius = width as f32 / 2.0;
        let pad = radius.ceil() as i32 + 1;
        let x0 = (from.0.min(to.0) - pad).max(0);
        let y0 = (from.1.min(to.1) - pad).max(0);
        let x1 = (from.0.max(to.0) + pad).min(self.width as i32 - 1);
        let y1 = (from.1.max(to.1) + pad).min(self.height as i32 - 1);
        if x1 < x0 || y1 < y0 {
            return;
        }
        for y in y0..=y1 {
            for x in x0..=x1 {
                let distance = segment_distance(
                    x as f32 + 0.5,
                    y as f32 + 0.5,
                    (from.0 as f32 + 0.5, from.1 as f32 + 0.5),
                    (to.0 as f32 + 0.5, to.1 as f32 + 0.5),
                );
                let coverage = (radius + 0.5 - distance).clamp(0.0, 1.0);
                if coverage > 0.0 {
                    self.blend(
                        x as u32,
                        y as u32,
                        color.with_alpha((color.a as f32 * coverage) as u8),
                    );
                }
            }
        }
    }

    /// Arc in radians, `0.0` at 3 o'clock, growing clockwise (screen y down).
    pub fn draw_arc(
        &mut self,
        center: (f32, f32),
        radius: f32,
        width: u32,
        start: f32,
        end: f32,
        color: Rgba,
    ) {
        let span = (end - start).abs();
        let steps = ((span * radius / 2.0).ceil() as usize).clamp(2, 720);
        let mut previous: Option<(i32, i32)> = None;
        for step in 0..=steps {
            let angle = start + (end - start) * (step as f32 / steps as f32);
            let point = (
                (center.0 + radius * angle.cos()).round() as i32,
                (center.1 + radius * angle.sin()).round() as i32,
            );
            if let Some(prev) = previous {
                self.draw_line(prev, point, width, color);
            }
            previous = Some(point);
        }
    }

    /// Copy `source` at `(x, y)` with source-over blending.
    pub fn draw_canvas(&mut self, source: &Canvas, x: i32, y: i32) {
        for sy in 0..source.height {
            for sx in 0..source.width {
                let Some(color) = source.pixel(sx, sy) else {
                    continue;
                };
                let dx = x + sx as i32;
                let dy = y + sy as i32;
                if dx < 0 || dy < 0 {
                    continue;
                }
                self.blend(dx as u32, dy as u32, color);
            }
        }
    }

    /// Drop the alpha channel by compositing over an opaque background.
    pub fn flatten(&self, background: Rgba) -> Canvas {
        let mut out = Canvas::filled(self.width, self.height, background.with_alpha(255));
        out.draw_canvas(self, 0, 0);
        out
    }

    pub fn encode_png(&self) -> Result<Vec<u8>, EncodeError> {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder
                .write_header()
                .map_err(|e| EncodeError::Png(e.to_string()))?;
            let mut data = Vec::with_capacity(self.pixels.len() * 4);
            for pixel in &self.pixels {
                data.extend_from_slice(&[pixel.r, pixel.g, pixel.b, pixel.a]);
            }
            writer
                .write_image_data(&data)
                .map_err(|e| EncodeError::Png(e.to_string()))?;
        }
        Ok(bytes)
    }

    /// Encode as baseline JPEG. Alpha is ignored: callers flatten onto the
    /// background first (rendered scenes are opaque by construction).
    pub fn encode_jpeg(&self, quality: u8) -> Result<Vec<u8>, EncodeError> {
        let mut rgb = Vec::with_capacity(self.pixels.len() * 3);
        for pixel in &self.pixels {
            rgb.extend_from_slice(&[pixel.r, pixel.g, pixel.b]);
        }
        let mut bytes = Vec::new();
        let encoder = jpeg_encoder::Encoder::new(&mut bytes, quality.clamp(1, 100));
        encoder
            .encode(
                &rgb,
                self.width as u16,
                self.height as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .map_err(|e| EncodeError::Jpeg(e.to_string()))?;
        Ok(bytes)
    }

    fn clip_bounds(&self, rect: Rect) -> Option<(u32, u32, u32, u32)> {
        let x0 = rect.x.max(0);
        let y0 = rect.y.max(0);
        let x1 = rect.right().min(self.width as i32);
        let y1 = rect.bottom().min(self.height as i32);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        Some((x0 as u32, y0 as u32, x1 as u32, y1 as u32))
    }
}

fn round_rect_sdf(px: f32, py: f32, rect: Rect, radius: f32) -> f32 {
    let half_w = rect.width as f32 / 2.0;
    let half_h = rect.height as f32 / 2.0;
    let center = (rect.x as f32 + half_w, rect.y as f32 + half_h);
    let qx = (px - center.0).abs() - (half_w - radius);
    let qy = (py - center.1).abs() - (half_h - radius);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - radius
}

fn round_rect_coverage(px: f32, py: f32, rect: Rect, radius: f32) -> f32 {
    (0.5 - round_rect_sdf(px, py, rect, radius)).clamp(0.0, 1.0)
}

fn segment_distance(px: f32, py: f32, from: (f32, f32), to: (f32, f32)) -> f32 {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let length_sq = dx * dx + dy * dy;
    if length_sq <= f32::EPSILON {
        return ((px - from.0).powi(2) + (py - from.1).powi(2)).sqrt();
    }
    let t = (((px - from.0) * dx + (py - from.1) * dy) / length_sq).clamp(0.0, 1.0);
    let cx = from.0 + dx * t;
    let cy = from.1 + dy * t;
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_rect_is_clipped_at_edges() {
        let mut canvas = Canvas::new(10, 10);
        canvas.fill_rect(Rect::new(-5, -5, 20, 20), Rgba::WHITE);
        assert_eq!(canvas.pixel(0, 0), Some(Rgba::WHITE));
        assert_eq!(canvas.pixel(9, 9), Some(Rgba::WHITE));
        assert_eq!(canvas.pixel(10, 10), None);
    }

    #[test]
    fn rounded_corner_stays_transparent() {
        let mut canvas = Canvas::new(40, 40);
        canvas.fill_round_rect(Rect::new(0, 0, 40, 40), 16, Rgba::WHITE);
        assert_eq!(canvas.pixel(0, 0).unwrap().a, 0, "corner must be cut");
        assert_eq!(canvas.pixel(20, 20).unwrap().a, 255);
        // The centre of a rounded edge is solid, the extreme corner is not.
        assert_eq!(canvas.pixel(20, 0).unwrap().a, 255);
    }

    #[test]
    fn from_rgba_rejects_mismatched_lengths() {
        let ok = Canvas::from_rgba(2, 2, vec![Rgba::WHITE; 4]).expect("2x2 buffer fits");
        assert_eq!(ok.width(), 2);
        assert_eq!(ok.pixel(1, 1), Some(Rgba::WHITE));
        assert!(Canvas::from_rgba(2, 2, vec![Rgba::WHITE; 3]).is_none());
    }

    #[test]
    fn blend_respects_alpha() {
        let mut canvas = Canvas::filled(1, 1, Rgba::BLACK);
        canvas.blend(0, 0, Rgba::WHITE.with_alpha(128));
        let pixel = canvas.pixel(0, 0).unwrap();
        assert_eq!(pixel.r, 128);
        assert_eq!(pixel.a, 255);
    }

    #[test]
    fn gradient_spans_top_to_bottom() {
        let mut canvas = Canvas::new(1, 10);
        canvas.fill_vertical_gradient(Rect::new(0, 0, 1, 10), Rgba::BLACK, Rgba::WHITE);
        assert_eq!(canvas.pixel(0, 0).unwrap().r, 13);
        assert_eq!(canvas.pixel(0, 9).unwrap().r, 242);
    }

    #[test]
    fn png_and_jpeg_have_valid_signatures() {
        let canvas = Canvas::filled(8, 8, Rgba::hex(0x123456));
        let png = canvas.encode_png().unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let jpeg = canvas.encode_jpeg(80).unwrap();
        assert_eq!(&jpeg[..2], [0xFF, 0xD8]);
        assert_eq!(&jpeg[jpeg.len() - 2..], [0xFF, 0xD9]);
    }

    #[test]
    fn flatten_makes_transparency_opaque() {
        let canvas = Canvas::new(2, 2);
        let flat = canvas.flatten(Rgba::hex(0x010203));
        assert_eq!(flat.pixel(0, 0), Some(Rgba::hex(0x010203)));
    }
}
