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

/// Canvas-clipped integer bounds of a primitive, half-open on the right/bottom.
#[derive(Clone, Copy, Debug)]
struct Clip {
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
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
        if color.a == 0 {
            return;
        }
        let Some(clip) = self.clip_bounds(rect) else {
            return;
        };
        self.fill_rect_clipped(rect, clip, color);
    }

    /// Anti-aliased rounded rectangle fill.
    ///
    /// The signed distance field is only evaluated in the four corner squares;
    /// the straight edges and the interior are solid, so they are filled row
    /// by row. `radius == 0` (and everything the fast path cannot prove
    /// equivalent to the SDF) falls back to the reference SDF loop.
    pub fn fill_round_rect(&mut self, rect: Rect, radius: u32, color: Rgba) {
        if color.a == 0 {
            return;
        }
        let Some(clip) = self.clip_bounds(rect) else {
            return;
        };
        let radius = radius.min(rect.width / 2).min(rect.height / 2);
        if radius == 0 {
            self.fill_rect_clipped(rect, clip, color);
            return;
        }
        if !fast_path_safe(rect, radius) {
            self.fill_round_rect_sdf(rect, radius as f32, clip, color);
            return;
        }
        self.fill_round_rect_fast(rect, radius, clip, color);
    }

    /// Straight rectangle fill using bounds already clipped to the canvas.
    ///
    /// For a radius of zero every clipped pixel centre lies at least half a
    /// pixel inside the rect on both axes, so the reference SDF gives it full
    /// coverage. That holds even for one-pixel-thin rects, whose centres sit
    /// exactly on one axis' half-way line (`qx` or `qy == -0.5`).
    fn fill_rect_clipped(&mut self, rect: Rect, clip: Clip, color: Rgba) {
        if fast_path_safe(rect, 0) {
            for y in clip.y0..clip.y1 {
                self.blend_span(y, clip.x0, clip.x1, color);
            }
            return;
        }
        self.fill_round_rect_sdf(rect, 0.0, clip, color);
    }

    fn fill_round_rect_fast(&mut self, rect: Rect, radius: u32, clip: Clip, color: Rgba) {
        debug_assert!(radius > 0, "rounded fast path needs a non-zero radius");
        let r = radius as i32;
        let left_corner_end = rect.x + r;
        let right_corner_start = rect.right() - r;
        let top_corner_end = rect.y + r;
        let bottom_corner_start = rect.bottom() - r;
        let (x0i, x1i) = (clip.x0 as i32, clip.x1 as i32);
        let (y0i, y1i) = (clip.y0 as i32, clip.y1 as i32);
        let radius = radius as f32;

        for y in y0i..y1i {
            let yi = y as u32;
            let in_corner_row = y < top_corner_end || y >= bottom_corner_start;
            if !in_corner_row {
                self.blend_span(yi, clip.x0, clip.x1, color);
                continue;
            }
            let safe_x0 = x0i.max(left_corner_end);
            let safe_x1 = x1i.min(right_corner_start);
            if safe_x0 < safe_x1 {
                self.blend_span(yi, safe_x0 as u32, safe_x1 as u32, color);
                self.fill_round_rect_sdf_span(yi, clip.x0, safe_x0 as u32, rect, radius, color);
                self.fill_round_rect_sdf_span(yi, safe_x1 as u32, clip.x1, rect, radius, color);
            } else {
                self.fill_round_rect_sdf_span(yi, clip.x0, clip.x1, rect, radius, color);
            }
        }
    }

    /// Reference signed-distance fill; also used for degenerate or very large
    /// rects where the f32 fast-path equivalence proof does not hold.
    fn fill_round_rect_sdf(&mut self, rect: Rect, radius: f32, clip: Clip, color: Rgba) {
        for y in clip.y0..clip.y1 {
            self.fill_round_rect_sdf_span(y, clip.x0, clip.x1, rect, radius, color);
        }
    }

    fn fill_round_rect_sdf_span(
        &mut self,
        y: u32,
        x0: u32,
        x1: u32,
        rect: Rect,
        radius: f32,
        color: Rgba,
    ) {
        for x in x0..x1 {
            let coverage = round_rect_coverage(x as f32 + 0.5, y as f32 + 0.5, rect, radius);
            if coverage > 0.0 {
                let alpha = (color.a as f32 * coverage).round() as u8;
                self.blend(x, y, color.with_alpha(alpha));
            }
        }
    }

    /// Fill a horizontal span of pixels on an already-clipped row.
    fn blend_span(&mut self, y: u32, x0: u32, x1: u32, color: Rgba) {
        debug_assert!(x0 < x1, "empty span");
        debug_assert!(x1 <= self.width && y < self.height, "span outside canvas");
        let row_start = (y as usize) * (self.width as usize);
        let row = &mut self.pixels[row_start + x0 as usize..row_start + x1 as usize];
        if color.a == 255 {
            row.fill(color);
        } else if color.a != 0 {
            for pixel in row {
                *pixel = color.over(*pixel);
            }
        }
    }

    /// Vertical linear gradient; `rect` is clipped like every other primitive.
    pub fn fill_vertical_gradient(&mut self, rect: Rect, top: Rgba, bottom: Rgba) {
        let Some(clip) = self.clip_bounds(rect) else {
            return;
        };
        let height = rect.height.max(1) as f32;
        for y in clip.y0..clip.y1 {
            let t = ((y as f32 + 0.5) - rect.y as f32) / height;
            let color = Rgba::lerp(top, bottom, t);
            for x in clip.x0..clip.x1 {
                self.blend(x, y, color);
            }
        }
    }

    /// Rounded rectangle outline of `width` pixels.
    ///
    /// Only the border band contributes: the interior of a thick rounded rect
    /// is far from the outline and therefore transparent. The fast path fills
    /// the straight edge bands row by row and evaluates the SDF only inside
    /// the four corner squares, so a 1px outline on a card costs a few hundred
    /// SDF samples instead of one per card pixel. Thick outlines (where the
    /// band can reach across the whole rect) and radius 0 keep the reference
    /// loop.
    pub fn stroke_round_rect(&mut self, rect: Rect, radius: u32, width: u32, color: Rgba) {
        if width == 0 || color.a == 0 {
            return;
        }
        let Some(clip) = self.clip_bounds(rect) else {
            return;
        };
        let radius = radius.min(rect.width / 2).min(rect.height / 2);
        let half = width as f32 / 2.0;
        if radius > 0 && half + 0.5 <= radius as f32 && fast_path_safe(rect, radius) {
            self.stroke_round_rect_fast(rect, radius, half, clip, color);
            return;
        }
        let radius = radius as f32;
        for y in clip.y0..clip.y1 {
            for x in clip.x0..clip.x1 {
                let distance = round_rect_sdf(x as f32 + 0.5, y as f32 + 0.5, rect, radius);
                let coverage = (0.5 - (distance.abs() - half)).clamp(0.0, 1.0);
                if coverage > 0.0 {
                    self.blend(x, y, color.with_alpha((color.a as f32 * coverage) as u8));
                }
            }
        }
    }

    /// Fast `stroke_round_rect` for `radius > 0` and `half + 0.5 <= radius`.
    ///
    /// With that bound a pixel's SDF inside the straight bands is exactly the
    /// negative distance to the nearest edge (no square root), and only pixels
    /// within `half` of the outline can have non-zero coverage. Everything
    /// except the four corner squares is therefore a constant-coverage span.
    fn stroke_round_rect_fast(
        &mut self,
        rect: Rect,
        radius: u32,
        half: f32,
        clip: Clip,
        color: Rgba,
    ) {
        let r = radius as i32;
        let radius = radius as f32;
        // Number of pixel columns/rows from an edge that can be covered.
        let depth = (half.ceil() as i32).max(1);
        let left_corner_end = rect.x + r;
        let right_corner_start = rect.right() - r;
        let top_corner_end = rect.y + r;
        let bottom_corner_start = rect.bottom() - r;
        let left_band_end = rect.x + depth;
        let right_band_start = rect.right() - depth;
        let (x0i, x1i) = (clip.x0 as i32, clip.x1 as i32);
        let (y0i, y1i) = (clip.y0 as i32, clip.y1 as i32);

        for y in y0i..y1i {
            let yi = y as u32;
            let in_corner_row = y < top_corner_end || y >= bottom_corner_start;
            if in_corner_row {
                let dy = if y < top_corner_end {
                    (y - rect.y) as f32 + 0.5
                } else {
                    (rect.bottom() - 1 - y) as f32 + 0.5
                };
                // Pixels at least `radius` away from both vertical edges are
                // on the straight top/bottom edge: sdf == -dy.
                let central_x0 = x0i.max(left_corner_end);
                let central_x1 = x1i.min(right_corner_start);
                if central_x0 < central_x1 {
                    let coverage = (0.5 + half - dy).clamp(0.0, 1.0);
                    self.stroke_span(yi, central_x0 as u32, central_x1 as u32, coverage, color);
                }
                // The two corner squares still need the full SDF.
                let left_end = x0i.max(left_corner_end).min(x1i);
                for x in x0i..left_end {
                    self.stroke_round_pixel(x, yi, rect, radius, half, color);
                }
                let right_start = x0i.max(right_corner_start);
                for x in right_start..x1i {
                    self.stroke_round_pixel(x, yi, rect, radius, half, color);
                }
            } else {
                // Middle rows: away from the top/bottom edges the rounded
                // corners cannot contribute, so only the two vertical bands
                // are non-empty. The SDF there is exactly -dx.
                let left_end = x0i.max(left_band_end).min(x1i);
                for x in x0i..left_end {
                    let dx = (x - rect.x) as f32 + 0.5;
                    let coverage = (0.5 + half - dx).clamp(0.0, 1.0);
                    self.stroke_span(yi, x as u32, x as u32 + 1, coverage, color);
                }
                let right_start = x0i.max(right_band_start);
                for x in right_start..x1i {
                    let dx = (rect.right() - 1 - x) as f32 + 0.5;
                    let coverage = (0.5 + half - dx).clamp(0.0, 1.0);
                    self.stroke_span(yi, x as u32, x as u32 + 1, coverage, color);
                }
            }
        }
    }

    fn stroke_round_pixel(
        &mut self,
        x: i32,
        y: u32,
        rect: Rect,
        radius: f32,
        half: f32,
        color: Rgba,
    ) {
        let distance = round_rect_sdf(x as f32 + 0.5, y as f32 + 0.5, rect, radius);
        let coverage = (0.5 - (distance.abs() - half)).clamp(0.0, 1.0);
        if coverage > 0.0 {
            self.blend(
                x as u32,
                y,
                color.with_alpha((color.a as f32 * coverage) as u8),
            );
        }
    }

    fn stroke_span(&mut self, y: u32, x0: u32, x1: u32, coverage: f32, color: Rgba) {
        if coverage <= 0.0 || x0 >= x1 {
            return;
        }
        let alpha = (color.a as f32 * coverage) as u8;
        if alpha != 0 {
            self.blend_span(y, x0, x1, color.with_alpha(alpha));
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

    fn clip_bounds(&self, rect: Rect) -> Option<Clip> {
        let x0 = rect.x.max(0);
        let y0 = rect.y.max(0);
        let x1 = rect.right().min(self.width as i32);
        let y1 = rect.bottom().min(self.height as i32);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        Some(Clip {
            x0: x0 as u32,
            y0: y0 as u32,
            x1: x1 as u32,
            y1: y1 as u32,
        })
    }
}

/// Rect bounds up to this magnitude keep half-integer pixel centres and the
/// SDF inputs exact in `f32`; anything larger uses the reference SDF loop.
const FAST_PATH_LIMIT: i64 = 1 << 20;
/// In the straight-edge regions the SDF squares a half-integer up to `radius`.
/// Below 2048 those squares stay below `2^22`, where `f32` still represents
/// quarter steps, so `sqrt(q * q)` round-trips exactly and full coverage is
/// provable. Larger radii keep the reference loop.
const FAST_PATH_MAX_RADIUS: u32 = 2048;

fn fast_path_safe(rect: Rect, radius: u32) -> bool {
    let x = rect.x as i64;
    let y = rect.y as i64;
    let bounds_ok = x >= -FAST_PATH_LIMIT
        && y >= -FAST_PATH_LIMIT
        && x + rect.width as i64 <= FAST_PATH_LIMIT
        && y + rect.height as i64 <= FAST_PATH_LIMIT;
    bounds_ok && radius <= FAST_PATH_MAX_RADIUS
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

    /// The pre-optimisation implementation, kept verbatim as the reference the
    /// fast paths must match pixel for pixel.
    fn legacy_fill_round_rect(canvas: &mut Canvas, rect: Rect, radius: u32, color: Rgba) {
        if color.a == 0 {
            return;
        }
        let Some(clip) = canvas.clip_bounds(rect) else {
            return;
        };
        let radius = radius.min(rect.width / 2).min(rect.height / 2) as f32;
        for y in clip.y0..clip.y1 {
            for x in clip.x0..clip.x1 {
                let coverage = round_rect_coverage(x as f32 + 0.5, y as f32 + 0.5, rect, radius);
                if coverage > 0.0 {
                    let alpha = (color.a as f32 * coverage).round() as u8;
                    canvas.blend(x, y, color.with_alpha(alpha));
                }
            }
        }
    }

    fn legacy_fill_rect(canvas: &mut Canvas, rect: Rect, color: Rgba) {
        legacy_fill_round_rect(canvas, rect, 0, color);
    }

    #[test]
    fn fill_rect_fast_path_matches_legacy_sdf() {
        let backgrounds = [
            Rgba::TRANSPARENT,
            Rgba::rgb(14, 18, 26),
            Rgba::new(40, 60, 90, 140),
        ];
        let colors = [
            Rgba::new(220, 120, 40, 255),
            Rgba::new(220, 120, 40, 128),
            Rgba::new(220, 120, 40, 1),
            Rgba::new(220, 120, 40, 0),
        ];
        let sizes = [(12u32, 10u32), (7, 5), (1, 1), (2, 3)];
        let xs = [-4, -1, 0, 3, 9];
        let ys = [-3, 0, 2, 7];
        let widths = [0, 1, 2, 3, 7, 14];
        let heights = [0, 1, 2, 5, 11];
        for &(w, h) in &sizes {
            for &background in &backgrounds {
                for &x in &xs {
                    for &y in &ys {
                        for &width in &widths {
                            for &height in &heights {
                                for &color in &colors {
                                    let rect = Rect::new(x, y, width, height);
                                    let mut fast = Canvas::filled(w, h, background);
                                    fast.fill_rect(rect, color);
                                    let mut reference = Canvas::filled(w, h, background);
                                    legacy_fill_rect(&mut reference, rect, color);
                                    assert_eq!(
                                        fast.pixels(),
                                        reference.pixels(),
                                        "fill_rect mismatch: size=({w},{h}) \
                                         background={background:?} rect={rect:?} color={color:?}"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn fill_round_rect_fast_path_matches_legacy_sdf() {
        let backgrounds = [Rgba::TRANSPARENT, Rgba::new(30, 40, 55, 200)];
        let colors = [
            Rgba::new(200, 100, 50, 255),
            Rgba::new(200, 100, 50, 128),
            Rgba::new(200, 100, 50, 1),
        ];
        let sizes = [(12u32, 10u32), (7, 7)];
        let xs = [-4, -1, 0, 3, 9];
        let ys = [-3, 0, 2, 6];
        let widths = [0, 1, 2, 3, 5, 8, 12];
        let heights = [0, 1, 2, 3, 6, 10];
        let radii = [0, 1, 2, 3, 5, 10];
        for &(w, h) in &sizes {
            for &background in &backgrounds {
                for &x in &xs {
                    for &y in &ys {
                        for &width in &widths {
                            for &height in &heights {
                                for &radius in &radii {
                                    for &color in &colors {
                                        let rect = Rect::new(x, y, width, height);
                                        let mut fast = Canvas::filled(w, h, background);
                                        fast.fill_round_rect(rect, radius, color);
                                        let mut reference = Canvas::filled(w, h, background);
                                        legacy_fill_round_rect(&mut reference, rect, radius, color);
                                        assert_eq!(
                                            fast.pixels(),
                                            reference.pixels(),
                                            "fill_round_rect mismatch: size=({w},{h}) \
                                             background={background:?} rect={rect:?} \
                                             radius={radius} color={color:?}"
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn fill_rect_clipping_matches_legacy_sdf() {
        let color = Rgba::new(90, 160, 210, 180);
        let rects = [
            Rect::new(-20, -20, 10, 10), // fully outside, top-left
            Rect::new(30, 30, 5, 5),     // fully outside, bottom-right
            Rect::new(-5, -5, 8, 8),     // overlaps top-left corner
            Rect::new(8, 8, 20, 20),     // overlaps bottom-right corner
            Rect::new(-30, 0, 60, 10),   // wider than the canvas
            Rect::new(0, -30, 10, 60),   // taller than the canvas
            Rect::new(0, 0, 0, 10),      // empty
            Rect::new(0, 0, 10, 0),      // empty
            Rect::new(-30, -30, 15, 15), // only the far corner would overlap
        ];
        for &rect in &rects {
            let mut fast = Canvas::filled(10, 10, Rgba::rgb(10, 20, 30));
            fast.fill_rect(rect, color);
            let mut reference = Canvas::filled(10, 10, Rgba::rgb(10, 20, 30));
            legacy_fill_rect(&mut reference, rect, color);
            assert_eq!(fast.pixels(), reference.pixels(), "rect={rect:?}");
        }
    }

    #[test]
    fn fill_round_rect_clamps_radius_and_clips() {
        let color = Rgba::new(120, 60, 220, 210);
        let cases = [
            (Rect::new(0, 0, 40, 40), 16u32),
            (Rect::new(0, 0, 40, 40), 0),
            (Rect::new(0, 0, 40, 40), 1000),
            (Rect::new(0, 0, 40, 40), 20),
            (Rect::new(-12, -9, 30, 25), 8),
            (Rect::new(25, 30, 30, 30), 12),
            (Rect::new(-20, -20, 10, 10), 4),
            (Rect::new(0, 0, 1, 1), 5),
            (Rect::new(0, 0, 2, 2), 5),
            (Rect::new(0, 0, 3, 3), 5),
            (Rect::new(5, 5, 1, 8), 4),
            (Rect::new(5, 5, 8, 1), 4),
        ];
        // Semi-transparent destination so blending is exercised too.
        let background = Canvas::filled(40, 40, Rgba::new(20, 25, 35, 180));
        for &(rect, radius) in &cases {
            let mut fast = background.clone();
            fast.fill_round_rect(rect, radius, color);
            let mut reference = background.clone();
            legacy_fill_round_rect(&mut reference, rect, radius, color);
            assert_eq!(
                fast.pixels(),
                reference.pixels(),
                "rect={rect:?} radius={radius}"
            );
        }
    }

    #[test]
    fn one_pixel_thin_rects_stay_solid() {
        // A 1-pixel-thick rect has its pixel centres on the SDF's half-way
        // line (`qx` or `qy == -0.5`), which the reference SDF still maps to
        // full coverage. Scanlines in the pixel scene rely on this; the fast
        // path must keep them solid.
        for rect in [
            Rect::new(2, 3, 6, 1),
            Rect::new(2, 3, 1, 6),
            Rect::new(2, 3, 1, 1),
        ] {
            let mut fast = Canvas::filled(10, 10, Rgba::BLACK);
            fast.fill_rect(rect, Rgba::WHITE);
            let mut reference = Canvas::filled(10, 10, Rgba::BLACK);
            legacy_fill_rect(&mut reference, rect, Rgba::WHITE);
            assert_eq!(fast.pixels(), reference.pixels(), "rect={rect:?}");
            assert_eq!(fast.pixel(2, 3), Some(Rgba::WHITE));
        }

        let color = Rgba::WHITE.with_alpha(200);
        for rect in [Rect::new(0, 2, 6, 1), Rect::new(2, 0, 1, 6)] {
            let mut fast = Canvas::filled(6, 6, Rgba::BLACK);
            fast.fill_rect(rect, color);
            let mut reference = Canvas::filled(6, 6, Rgba::BLACK);
            legacy_fill_rect(&mut reference, rect, color);
            assert_eq!(fast.pixels(), reference.pixels(), "rect={rect:?}");
        }
    }

    #[test]
    fn large_rects_fall_back_to_sdf_without_drift() {
        let color = Rgba::new(180, 90, 40, 160);

        // Coordinates beyond the exact-f32 window take the reference loop.
        let rect = Rect::new(-2_000_000, 0, 2_000_010, 16);
        let mut fast = Canvas::filled(16, 16, Rgba::rgb(8, 9, 10));
        fast.fill_rect(rect, color);
        let mut reference = Canvas::filled(16, 16, Rgba::rgb(8, 9, 10));
        legacy_fill_rect(&mut reference, rect, color);
        assert_eq!(fast.pixels(), reference.pixels());

        // Radius beyond the exact-square bound (rect larger than 4096, clipped).
        let rect = Rect::new(-2_492, -2_492, 5_000, 5_000);
        let mut fast = Canvas::filled(16, 16, Rgba::rgb(8, 9, 10));
        fast.fill_round_rect(rect, 2_500, color);
        let mut reference = Canvas::filled(16, 16, Rgba::rgb(8, 9, 10));
        legacy_fill_round_rect(&mut reference, rect, 2_500, color);
        assert_eq!(fast.pixels(), reference.pixels());
    }

    /// The pre-optimisation stroke implementation, kept verbatim as reference.
    fn legacy_stroke_round_rect(
        canvas: &mut Canvas,
        rect: Rect,
        radius: u32,
        width: u32,
        color: Rgba,
    ) {
        if width == 0 || color.a == 0 {
            return;
        }
        let Some(clip) = canvas.clip_bounds(rect) else {
            return;
        };
        let radius = radius.min(rect.width / 2).min(rect.height / 2) as f32;
        let half = width as f32 / 2.0;
        for y in clip.y0..clip.y1 {
            for x in clip.x0..clip.x1 {
                let distance = round_rect_sdf(x as f32 + 0.5, y as f32 + 0.5, rect, radius);
                let coverage = (0.5 - (distance.abs() - half)).clamp(0.0, 1.0);
                if coverage > 0.0 {
                    canvas.blend(x, y, color.with_alpha((color.a as f32 * coverage) as u8));
                }
            }
        }
    }

    #[test]
    fn stroke_round_rect_fast_path_matches_legacy_sdf() {
        let backgrounds = [Rgba::TRANSPARENT, Rgba::new(30, 40, 55, 200)];
        let colors = [Rgba::new(200, 100, 50, 255), Rgba::new(200, 100, 50, 128)];
        let xs = [-4, 0, 4, 11];
        let ys = [-3, 0, 3, 8];
        let widths = [2, 3, 5, 8];
        let heights = [2, 3, 5, 8];
        let radii = [1, 2, 3, 5, 10];
        let stroke_widths = [1, 2, 3, 4];
        for &background in &backgrounds {
            for &color in &colors {
                for &x in &xs {
                    for &y in &ys {
                        for &width in &widths {
                            for &height in &heights {
                                for &radius in &radii {
                                    for &stroke_width in &stroke_widths {
                                        let rect = Rect::new(x, y, width, height);
                                        let mut fast = Canvas::filled(14, 12, background);
                                        fast.stroke_round_rect(rect, radius, stroke_width, color);
                                        let mut reference = Canvas::filled(14, 12, background);
                                        legacy_stroke_round_rect(
                                            &mut reference,
                                            rect,
                                            radius,
                                            stroke_width,
                                            color,
                                        );
                                        assert_eq!(
                                            fast.pixels(),
                                            reference.pixels(),
                                            "stroke mismatch: background={background:?} \
                                             rect={rect:?} radius={radius} \
                                             stroke_width={stroke_width} color={color:?}"
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn stroke_round_rect_clips_and_handles_tiny_shapes() {
        let background = Rgba::new(20, 25, 35, 180);
        let cases = [
            (Rect::new(-5, -5, 8, 8), 3u32, 1u32),
            (Rect::new(12, 12, 20, 20), 6, 2),
            (Rect::new(-30, 0, 60, 10), 4, 1),
            (Rect::new(0, -30, 10, 60), 4, 1),
            (Rect::new(0, 0, 0, 10), 4, 1),
            (Rect::new(0, 0, 1, 1), 1, 1),
            (Rect::new(0, 0, 1, 8), 4, 1),
            (Rect::new(0, 0, 8, 1), 4, 1),
            (Rect::new(2, 2, 2, 2), 5, 1),
            (Rect::new(2, 2, 3, 3), 5, 1),
            (Rect::new(3, 3, 10, 10), 0, 1),
            (Rect::new(3, 3, 10, 10), 0, 3),
            (Rect::new(3, 3, 10, 10), 4, 0),
            (Rect::new(3, 3, 10, 10), 4, 2),
            (Rect::new(-20, -20, 10, 10), 4, 1),
        ];
        for &(rect, radius, width) in &cases {
            let color = Rgba::new(140, 180, 220, 210);
            let mut fast = Canvas::filled(16, 16, background);
            fast.stroke_round_rect(rect, radius, width, color);
            let mut reference = Canvas::filled(16, 16, background);
            legacy_stroke_round_rect(&mut reference, rect, radius, width, color);
            assert_eq!(
                fast.pixels(),
                reference.pixels(),
                "rect={rect:?} radius={radius} width={width}"
            );
        }
    }

    #[test]
    fn stroke_round_rect_falls_back_for_thick_and_huge_inputs() {
        let color = Rgba::new(180, 90, 40, 160);
        let cases = [
            // Thick outline: half + 0.5 exceeds the corner radius.
            (Rect::new(2, 2, 20, 20), 2u32, 20u32),
            // Radius 0 always uses the reference loop.
            (Rect::new(2, 2, 20, 20), 0, 1),
            // Coordinates outside the exact-f32 window.
            (Rect::new(-2_000_000, 0, 2_000_010, 16), 1, 1),
            // Radius beyond the exact-square bound.
            (Rect::new(-2_492, -2_492, 5_000, 5_000), 2_500, 1),
        ];
        for &(rect, radius, width) in &cases {
            let mut fast = Canvas::filled(16, 16, Rgba::rgb(8, 9, 10));
            fast.stroke_round_rect(rect, radius, width, color);
            let mut reference = Canvas::filled(16, 16, Rgba::rgb(8, 9, 10));
            legacy_stroke_round_rect(&mut reference, rect, radius, width, color);
            assert_eq!(
                fast.pixels(),
                reference.pixels(),
                "rect={rect:?} radius={radius} width={width}"
            );
        }
    }
}
