//! GDI+ drawing surface for the workbench.
//!
//! A tiny retained drawing layer, not a widget toolkit: the pages compute
//! rectangles, this module turns them into anti-aliased shapes, typography and
//! images, and the window code owns input. Everything is drawn in **logical
//! units** (a 96-DPI pixel); [`Renderer::begin`] installs one world transform so
//! the same layout works on a 100 %, 150 % or 200 % display.
//!
//! # Safety
//!
//! The `Renderer` owns the GDI+ graphics and every GDI+ object it creates, and
//! frees them before `end`/drop. Drawing calls are only issued between `begin`
//! and `end`, on the thread that created the window. Bitmaps keep their pixel
//! buffer alive for as long as GDI+ can reference it (field order matters in
//! [`Image`]).

#![allow(clippy::too_many_arguments)]

use std::collections::HashMap;
use std::ffi::c_void;

use super::ffi::*;

/// Linear interpolation between two opaque-ish colours (alpha is lerped too).
pub fn mix(from: u32, to: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let f = |shift: u32| {
        let a = ((from >> shift) & 0xFF) as f32;
        let b = ((to >> shift) & 0xFF) as f32;
        (a + (b - a) * t).round() as u32
    };
    (f(24) << 24) | (f(16) << 16) | (f(8) << 8) | f(0)
}

/// Replace the alpha channel of a colour.
pub const fn with_alpha(color: u32, a: u8) -> u32 {
    (color & 0x00FF_FFFF) | ((a as u32) << 24)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Ui,
    Display,
    Mono,
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

impl Align {
    fn raw(self) -> i32 {
        match self {
            Align::Left => 0,
            Align::Center => 1,
            Align::Right => 2,
        }
    }
}

/// One GDI+ drawing pass. `begin`/`end` bracket a frame; drop shuts GDI+ down
/// (the token must outlive every GDI+ object, so it is released last).
pub struct Renderer {
    token: usize,
    graphics: *mut c_void,
    font_ui: *mut c_void,
    font_display: *mut c_void,
    font_mono: *mut c_void,
    fonts: HashMap<(u8, i32, bool), *mut c_void>,
    solid: *mut c_void,
    scale: f32,
}

// GDI+ objects are only touched from the window thread, which owns the
// renderer. Sending it across threads is never required.
impl Renderer {
    pub fn new() -> Result<Self, String> {
        let mut token = 0usize;
        let input = GdiplusStartupInput::default();
        // SAFETY: `input` lives for the call; `token` is a valid out-pointer.
        let status = unsafe { GdiplusStartup(&mut token, &input, std::ptr::null_mut()) };
        if status != 0 {
            return Err(format!("GdiplusStartup 失败 (status {status})"));
        }
        let mut solid = std::ptr::null_mut();
        // SAFETY: GDI+ is started; the out-pointer is valid.
        unsafe { GdipCreateSolidFill(0, &mut solid) };

        Ok(Self {
            token,
            graphics: std::ptr::null_mut(),
            font_ui: load_family(&["Microsoft YaHei UI", "Microsoft YaHei", "Segoe UI"]),
            font_display: load_family(&[
                "Segoe UI Variable Display",
                "Segoe UI",
                "Microsoft YaHei UI",
            ]),
            font_mono: load_family(&["Cascadia Mono", "Consolas", "Courier New"]),
            fonts: HashMap::new(),
            solid,
            scale: 1.0,
        })
    }

    pub fn begin(&mut self, hdc: Hdc, scale: f32) {
        // SAFETY: `hdc` is a live DC for the duration of the frame.
        unsafe {
            if !self.graphics.is_null() {
                GdipDeleteGraphics(self.graphics);
            }
            self.graphics = std::ptr::null_mut();
            GdipCreateFromHDC(hdc, &mut self.graphics);
            if self.graphics.is_null() {
                return;
            }
            GdipSetPageUnit(self.graphics, 2); // UnitPixel
            GdipScaleWorldTransform(self.graphics, scale, scale, 0); // Prepend
            GdipSetSmoothingMode(self.graphics, 4); // AntiAlias
            GdipSetInterpolationMode(self.graphics, 7); // HighQualityBicubic
            GdipSetPixelOffsetMode(self.graphics, 2); // HighQuality
            GdipSetCompositingQuality(self.graphics, 2); // HighQuality
            GdipSetCompositingMode(self.graphics, 0); // SourceOver
            GdipSetTextRenderingHint(self.graphics, 5); // ClearTypeGridFit
        }
        self.scale = scale;
    }

    pub fn end(&mut self) {
        if self.graphics.is_null() {
            return;
        }
        // SAFETY: graphics is live; flush forces the DC to be filled before the
        // caller blits or reads the pixel buffer.
        unsafe {
            GdipFlush(self.graphics, 1); // FlushIntentionSync
            GdipDeleteGraphics(self.graphics);
        }
        self.graphics = std::ptr::null_mut();
    }

    fn g(&self) -> *mut c_void {
        self.graphics
    }

    fn family(&self, family: Family) -> *mut c_void {
        match family {
            Family::Ui => self.font_ui,
            Family::Display => self.font_display,
            Family::Mono => self.font_mono,
        }
    }

    /// Reuse one solid brush for every flat fill; the colour is replaced per
    /// call and the brush is never held across a draw.
    fn solid(&mut self, color: u32) -> *mut c_void {
        // SAFETY: the brush exists and is only used on this thread.
        unsafe {
            GdipSetSolidFillColor(self.solid, color);
        }
        self.solid
    }

    fn font(&mut self, size: f32, bold: bool, family: Family) -> *mut c_void {
        let key = (
            match family {
                Family::Ui => 0u8,
                Family::Display => 1,
                Family::Mono => 2,
            },
            (size * 10.0).round() as i32,
            bold,
        );
        if let Some(ptr) = self.fonts.get(&key) {
            return *ptr;
        }
        let family = self.family(family);
        let mut font = std::ptr::null_mut();
        // SAFETY: GDI+ is started and the family handle is owned by self.
        unsafe {
            GdipCreateFont(family, size, i32::from(bold), 2, &mut font); // UnitPixel
        }
        if font.is_null() {
            return std::ptr::null_mut();
        }
        self.fonts.insert(key, font);
        font
    }

    fn format(&self, align: Align, vcenter: bool, wrap: bool) -> *mut c_void {
        let mut format = std::ptr::null_mut();
        // SAFETY: GDI+ is started; the out-pointer is valid.
        unsafe {
            GdipCreateStringFormat(0, 0, &mut format);
            if format.is_null() {
                return format;
            }
            GdipSetStringFormatAlign(format, align.raw());
            GdipSetStringFormatLineAlign(format, i32::from(vcenter));
            GdipSetStringFormatTrimming(format, 3); // EllipsisCharacter
            if !wrap {
                GdipSetStringFormatFlags(format, 0x1000); // NoWrap
            }
        }
        format
    }

    // ---------------------------------------------------------------- shapes

    pub fn fill_rect(&mut self, rect: RectF, color: u32) {
        if self.graphics.is_null() || color >> 24 == 0 {
            return;
        }
        let brush = self.solid(color);
        // SAFETY: live graphics + brush.
        unsafe { GdipFillRectangle(self.g(), brush, rect.x, rect.y, rect.width, rect.height) };
    }

    pub fn fill_round(&mut self, rect: RectF, radius: f32, color: u32) {
        if self.graphics.is_null() || color >> 24 == 0 {
            return;
        }
        let brush = self.solid(color);
        let path = round_path(rect, radius);
        if path.is_null() {
            return;
        }
        // SAFETY: live graphics, brush and path.
        unsafe {
            GdipFillPath(self.g(), brush, path);
            GdipDeletePath(path);
        }
    }

    pub fn stroke_round(&mut self, rect: RectF, radius: f32, width: f32, color: u32) {
        if self.graphics.is_null() || width <= 0.0 || color >> 24 == 0 {
            return;
        }
        let pen = match self.pen(color, width) {
            Some(pen) => pen,
            None => return,
        };
        let path = round_path(rect, radius);
        if path.is_null() {
            delete_pen(pen);
            return;
        }
        // SAFETY: live graphics, pen and path.
        unsafe {
            GdipDrawPath(self.g(), pen, path);
            GdipDeletePath(path);
        }
        delete_pen(pen);
    }

    /// Vertical gradient inside a rounded rectangle.
    ///
    /// GDI+ 1.1 refuses the line-gradient constructors on some systems
    /// (`InvalidParameter`), so the gradient is painted as a small number of
    /// scanline bands clipped by the shape. At 64 bands on a dark surface the
    /// steps are below one RGB level and invisible, and it keeps the result
    /// identical across Windows versions.
    pub fn fill_round_gradient(&mut self, rect: RectF, radius: f32, top: u32, bottom: u32) {
        if self.graphics.is_null() || rect.height <= 0.0 {
            return;
        }
        let path = round_path(rect, radius);
        if path.is_null() {
            return;
        }
        // SAFETY: live graphics + path; the clip is reset before the path dies.
        unsafe {
            GdipSetClipPath(self.g(), path, 0);
        }
        let bands = (rect.height / 6.0).ceil().clamp(2.0, 64.0) as u32;
        for band in 0..bands {
            let t0 = band as f32 / bands as f32;
            let t1 = (band + 1) as f32 / bands as f32;
            let y0 = rect.y + rect.height * t0;
            let y1 = rect.y + rect.height * t1;
            // Overlap by a quarter pixel to avoid seams between bands.
            let color = mix(top, bottom, (t0 + t1) * 0.5);
            self.fill_rect(RectF::new(rect.x, y0, rect.width, y1 - y0 + 0.5), color);
        }
        // SAFETY: live graphics; clip and path are released here.
        unsafe {
            GdipResetClip(self.g());
            GdipDeletePath(path);
        }
    }

    /// A soft glow built from concentric filled ellipses.
    ///
    /// A path gradient would be one call, but its inner/outer colour behaviour
    /// varies with the path's point count; stacked ellipses are predictable at
    /// any size and cost nothing at 1–2 glows per frame.
    pub fn glow(&mut self, center: (f32, f32), radius: f32, color: u32) {
        if self.graphics.is_null() || radius <= 0.0 || color >> 24 == 0 {
            return;
        }
        let base_alpha = (color >> 24) as f32;
        let layers = 14;
        for layer in (1..=layers).rev() {
            let t = layer as f32 / layers as f32;
            let ring = radius * (0.18 + 0.82 * t);
            let weight = (1.0 - t).powf(1.7);
            let alpha = (base_alpha * weight / layers as f32 * 2.2).clamp(0.0, 255.0) as u8;
            if alpha == 0 {
                continue;
            }
            self.fill_circle(center.0, center.1, ring, with_alpha(color, alpha));
        }
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, color: u32) {
        if self.graphics.is_null() || color >> 24 == 0 {
            return;
        }
        let brush = self.solid(color);
        // SAFETY: live graphics + brush.
        unsafe {
            GdipFillEllipse(
                self.g(),
                brush,
                cx - radius,
                cy - radius,
                radius * 2.0,
                radius * 2.0,
            )
        };
    }

    pub fn stroke_circle(&mut self, cx: f32, cy: f32, radius: f32, width: f32, color: u32) {
        let Some(pen) = self.pen(color, width) else {
            return;
        };
        // SAFETY: live graphics + pen.
        unsafe {
            GdipDrawEllipse(
                self.g(),
                pen,
                cx - radius,
                cy - radius,
                radius * 2.0,
                radius * 2.0,
            )
        };
        delete_pen(pen);
    }

    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), width: f32, color: u32) {
        let Some(pen) = self.pen(color, width) else {
            return;
        };
        // SAFETY: live graphics + pen.
        unsafe { GdipDrawLine(self.g(), pen, from.0, from.1, to.0, to.1) };
        delete_pen(pen);
    }

    pub fn polyline(&mut self, points: &[(f32, f32)], width: f32, color: u32) {
        let Some(pen) = self.pen(color, width) else {
            return;
        };
        for pair in points.windows(2) {
            // SAFETY: live graphics + pen.
            unsafe { GdipDrawLine(self.g(), pen, pair[0].0, pair[0].1, pair[1].0, pair[1].1) };
        }
        delete_pen(pen);
    }

    pub fn arc(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        start_deg: f32,
        sweep_deg: f32,
        width: f32,
        color: u32,
    ) {
        let Some(pen) = self.pen(color, width) else {
            return;
        };
        // SAFETY: live graphics + pen.
        unsafe {
            GdipDrawArc(
                self.g(),
                pen,
                cx - radius,
                cy - radius,
                radius * 2.0,
                radius * 2.0,
                start_deg,
                sweep_deg,
            )
        };
        delete_pen(pen);
    }

    pub fn fill_triangle(&mut self, points: [(f32, f32); 3], color: u32) {
        if self.graphics.is_null() || color >> 24 == 0 {
            return;
        }
        let brush = self.solid(color);
        let mut path = std::ptr::null_mut();
        // SAFETY: all three points are valid and the path is freed below.
        unsafe {
            if GdipCreatePath(0, &mut path) != 0 || path.is_null() {
                return;
            }
            GdipAddPathLine(path, points[0].0, points[0].1, points[1].0, points[1].1);
            GdipAddPathLine(path, points[1].0, points[1].1, points[2].0, points[2].1);
            GdipAddPathLine(path, points[2].0, points[2].1, points[0].0, points[0].1);
            GdipClosePathFigure(path);
            GdipFillPath(self.g(), brush, path);
            GdipDeletePath(path);
        }
    }

    fn pen(&mut self, color: u32, width: f32) -> Option<*mut c_void> {
        if self.graphics.is_null() || width <= 0.0 || color >> 24 == 0 {
            return None;
        }
        let mut pen = std::ptr::null_mut();
        // SAFETY: GDI+ is started; the out-pointer is valid.
        unsafe {
            if GdipCreatePen1(color, width, 2, &mut pen) != 0 || pen.is_null() {
                return None;
            }
            GdipSetPenLineCap197819(pen, 2, 2, 0); // Round caps
            GdipSetPenLineJoin(pen, 2); // Round join
        }
        Some(pen)
    }

    // ---------------------------------------------------------------- images

    pub fn image(&mut self, image: &Image, rect: RectF) {
        if self.graphics.is_null() {
            return;
        }
        // SAFETY: the image is alive and its pixel buffer is owned by it.
        unsafe {
            GdipDrawImageRectI(
                self.g(),
                image.ptr,
                rect.x.round() as i32,
                rect.y.round() as i32,
                rect.width.round() as i32,
                rect.height.round() as i32,
            )
        };
    }

    pub fn clip_round(&mut self, rect: RectF, radius: f32) {
        let path = round_path(rect, radius);
        if path.is_null() {
            return;
        }
        // SAFETY: live graphics + path; the caller resets the clip.
        unsafe {
            GdipSetClipPath(self.g(), path, 0);
            GdipDeletePath(path);
        }
    }

    pub fn clip_reset(&mut self) {
        if self.graphics.is_null() {
            return;
        }
        // SAFETY: live graphics.
        unsafe { GdipResetClip(self.g()) };
    }

    // ---------------------------------------------------------------- text

    /// Single line, vertically centred, ellipsised. The primary label primitive.
    pub fn text(
        &mut self,
        rect: RectF,
        text: &str,
        size: f32,
        bold: bool,
        color: u32,
        align: Align,
    ) {
        self.text_in(rect, text, size, bold, color, align, Family::Ui, false);
    }

    /// Text using the display face (Segoe UI Variable) — for big numbers only.
    pub fn number(
        &mut self,
        rect: RectF,
        text: &str,
        size: f32,
        bold: bool,
        color: u32,
        align: Align,
    ) {
        self.text_in(rect, text, size, bold, color, align, Family::Display, false);
    }

    /// Monospace line for logs, identifiers and hex values.
    pub fn mono(&mut self, rect: RectF, text: &str, size: f32, color: u32, align: Align) {
        self.text_in(rect, text, size, false, color, align, Family::Mono, false);
    }

    fn text_in(
        &mut self,
        rect: RectF,
        text: &str,
        size: f32,
        bold: bool,
        color: u32,
        align: Align,
        family: Family,
        wrap: bool,
    ) {
        if self.graphics.is_null() || text.is_empty() || color >> 24 == 0 {
            return;
        }
        let font = self.font(size, bold, family);
        if font.is_null() {
            return;
        }
        let format = self.format(align, !wrap, wrap);
        if format.is_null() {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let brush = self.solid(color);
        // SAFETY: text buffer and rect are valid for the call; format/font/brush
        // are alive; graphics is live.
        unsafe {
            GdipDrawString(
                self.g(),
                wide.as_ptr(),
                wide.len() as i32,
                font,
                &rect,
                format,
                brush,
            );
            GdipDeleteStringFormat(format);
        }
    }

    /// Width of a single line in logical units.
    pub fn measure(&mut self, text: &str, size: f32, bold: bool, family: Family) -> f32 {
        if self.graphics.is_null() || text.is_empty() {
            return 0.0;
        }
        let font = self.font(size, bold, family);
        if font.is_null() {
            return 0.0;
        }
        let format = self.format(Align::Left, false, false);
        if format.is_null() {
            return 0.0;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let layout = RectF::new(0.0, 0.0, 4000.0, 4000.0);
        let mut bounds = RectF::default();
        let mut fitted = 0i32;
        let mut lines = 0i32;
        // SAFETY: all pointers are valid for the duration of the call.
        unsafe {
            GdipMeasureString(
                self.g(),
                wide.as_ptr(),
                wide.len() as i32,
                font,
                &layout,
                format,
                &mut bounds,
                &mut fitted,
                &mut lines,
            );
            GdipDeleteStringFormat(format);
        }
        bounds.width
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // SAFETY: every pointer is either null or owned by this renderer; GDI+
        // shutdown happens after all objects are released.
        unsafe {
            self.end();
            for (_, font) in self.fonts.drain() {
                GdipDeleteFont(font);
            }
            if !self.solid.is_null() {
                GdipDeleteBrush(self.solid);
            }
            if !self.font_ui.is_null() {
                GdipDeleteFontFamily(self.font_ui);
            }
            if !self.font_display.is_null() {
                GdipDeleteFontFamily(self.font_display);
            }
            if !self.font_mono.is_null() {
                GdipDeleteFontFamily(self.font_mono);
            }
            GdiplusShutdown(self.token);
        }
    }
}

fn load_family(names: &[&str]) -> *mut c_void {
    for name in names {
        let wide = wide(name);
        let mut family = std::ptr::null_mut();
        // SAFETY: GDI+ is started and `wide` is NUL-terminated.
        unsafe {
            if GdipCreateFontFamilyFromName(wide.as_ptr(), std::ptr::null_mut(), &mut family) == 0
                && !family.is_null()
            {
                return family;
            }
        }
    }
    std::ptr::null_mut()
}

fn round_path(rect: RectF, radius: f32) -> *mut c_void {
    let mut path = std::ptr::null_mut();
    // SAFETY: GDI+ is started; the out-pointer is valid.
    unsafe {
        if GdipCreatePath(0, &mut path) != 0 || path.is_null() {
            return std::ptr::null_mut();
        }
        let r = radius.min(rect.width * 0.5).min(rect.height * 0.5).max(0.0);
        if r <= 0.5 {
            GdipAddPathLine(path, rect.x, rect.y, rect.x + rect.width, rect.y);
            GdipAddPathLine(
                path,
                rect.x + rect.width,
                rect.y,
                rect.x + rect.width,
                rect.y + rect.height,
            );
            GdipAddPathLine(
                path,
                rect.x + rect.width,
                rect.y + rect.height,
                rect.x,
                rect.y + rect.height,
            );
            GdipAddPathLine(path, rect.x, rect.y + rect.height, rect.x, rect.y);
            GdipClosePathFigure(path);
            return path;
        }
        let d = r * 2.0;
        GdipAddPathArc(path, rect.x, rect.y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, rect.x + rect.width - d, rect.y, d, d, 270.0, 90.0);
        GdipAddPathArc(
            path,
            rect.x + rect.width - d,
            rect.y + rect.height - d,
            d,
            d,
            0.0,
            90.0,
        );
        GdipAddPathArc(path, rect.x, rect.y + rect.height - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
    }
    path
}

fn delete_pen(pen: *mut c_void) {
    // SAFETY: the pen was created by GDI+ in this thread and is no longer used.
    unsafe { GdipDeletePen(pen) };
}

/// A GDI+ bitmap plus the BGRA buffer it points at.
///
/// Field order is load-bearing: `pixels` must be dropped **after** `Drop` has
/// released the bitmap (`Drop` runs before fields are dropped).
pub struct Image {
    ptr: *mut c_void,
    /// Kept alive because GDI+ holds a pointer into it (see the struct docs).
    #[allow(dead_code)]
    pixels: Vec<u8>,
}

impl Image {
    pub fn from_bgra(width: u32, height: u32, bgra: Vec<u8>) -> Option<Self> {
        if width == 0 || height == 0 || bgra.len() != (width * height * 4) as usize {
            return None;
        }
        let mut pixels = bgra;
        let stride = (width * 4) as i32;
        let mut ptr = std::ptr::null_mut();
        // SAFETY: `pixels` is a live buffer of exactly stride * height bytes and
        // outlives the bitmap (see the struct docs). PixelFormat32bppARGB is
        // GDI+'s BGRA layout.
        unsafe {
            if GdipCreateBitmapFromScan0(
                width as i32,
                height as i32,
                stride,
                0x0026_200A,
                pixels.as_mut_ptr(),
                &mut ptr,
            ) != 0
                || ptr.is_null()
            {
                return None;
            }
        }
        Some(Self { ptr, pixels })
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        // SAFETY: the bitmap is owned and released before `pixels` (field order).
        unsafe {
            if !self.ptr.is_null() {
                GdipDisposeImage(self.ptr);
            }
        }
    }
}

// -------------------------------------------------------------------- icons

/// Stroke icons drawn from primitives, Lucide-style: 1.6 px, round caps, no
/// icon font and no image assets.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Overview,
    Scenes,
    Devices,
    Settings,
    Play,
    Stop,
    Refresh,
    Cpu,
    Gpu,
    Memory,
    Net,
    Clock,
    Check,
    Info,
    Power,
    Screen,
}

impl Renderer {
    pub fn icon(&mut self, icon: Icon, rect: RectF, color: u32, width: f32) {
        let (cx, cy) = rect.center();
        let s = rect.width.min(rect.height);
        let half = s * 0.5;
        match icon {
            Icon::Overview => {
                let gap = s * 0.10;
                let cell = (s - gap) * 0.5;
                for (dx, dy) in [
                    (0.0, 0.0),
                    (cell + gap, 0.0),
                    (0.0, cell + gap),
                    (cell + gap, cell + gap),
                ] {
                    self.stroke_round(
                        RectF::new(rect.x + dx, rect.y + dy, cell, cell),
                        2.0,
                        width,
                        color,
                    );
                }
            }
            Icon::Scenes => {
                self.stroke_round(rect, 3.0, width, color);
                self.fill_circle(cx - half * 0.35, cy - half * 0.35, s * 0.06, color);
                self.polyline(
                    &[
                        (rect.x + s * 0.14, rect.y + s * 0.80),
                        (rect.x + s * 0.42, rect.y + s * 0.48),
                        (rect.x + s * 0.62, rect.y + s * 0.68),
                        (rect.x + s * 0.78, rect.y + s * 0.52),
                        (rect.x + s * 0.90, rect.y + s * 0.64),
                    ],
                    width,
                    color,
                );
            }
            Icon::Devices => {
                let screen = RectF::new(rect.x, rect.y + s * 0.10, s, s * 0.62);
                self.stroke_round(screen, 2.5, width, color);
                self.line((cx, screen.bottom()), (cx, rect.y + s * 0.90), width, color);
                self.line(
                    (cx - s * 0.24, rect.y + s * 0.90),
                    (cx + s * 0.24, rect.y + s * 0.90),
                    width,
                    color,
                );
            }
            Icon::Settings => {
                for (i, y) in [0.26f32, 0.5, 0.74].iter().enumerate() {
                    let y = rect.y + s * y;
                    self.line((rect.x, y), (rect.x + s, y), width, color);
                    let knob = if i == 1 { 0.30 } else { 0.66 };
                    self.fill_circle(rect.x + s * knob, y, s * 0.075, color);
                }
            }
            Icon::Play => {
                self.fill_triangle(
                    [
                        (cx - s * 0.22, cy - s * 0.30),
                        (cx + s * 0.30, cy),
                        (cx - s * 0.22, cy + s * 0.30),
                    ],
                    color,
                );
            }
            Icon::Stop => {
                self.fill_round(
                    RectF::new(cx - s * 0.26, cy - s * 0.26, s * 0.52, s * 0.52),
                    2.5,
                    color,
                );
            }
            Icon::Refresh => {
                self.arc(cx, cy, half * 0.78, 40.0, 260.0, width, color);
                let angle = 40f32.to_radians();
                let tip = (
                    cx + half * 0.78 * angle.cos(),
                    cy + half * 0.78 * angle.sin(),
                );
                self.polyline(
                    &[
                        (tip.0 - s * 0.16, tip.1 - s * 0.02),
                        tip,
                        (tip.0 + s * 0.02, tip.1 + s * 0.16),
                    ],
                    width,
                    color,
                );
            }
            Icon::Cpu => {
                self.stroke_round(rect.inset(s * 0.16), 2.0, width, color);
                for i in 0..3 {
                    let t = rect.x + s * (0.30 + 0.20 * i as f32);
                    self.line((t, rect.y + s * 0.02), (t, rect.y + s * 0.16), width, color);
                    self.line((t, rect.y + s * 0.84), (t, rect.y + s * 0.98), width, color);
                    self.line((rect.x + s * 0.02, t), (rect.x + s * 0.16, t), width, color);
                    self.line((rect.x + s * 0.84, t), (rect.x + s * 0.98, t), width, color);
                }
            }
            Icon::Gpu => {
                self.stroke_round(
                    RectF::new(rect.x, rect.y + s * 0.10, s * 0.86, s * 0.62),
                    3.0,
                    width,
                    color,
                );
                self.fill_circle(cx - s * 0.08, cy - s * 0.05, s * 0.13, color);
                self.line(
                    (rect.x + s * 0.86, rect.y + s * 0.26),
                    (rect.x + s, rect.y + s * 0.26),
                    width,
                    color,
                );
                self.line(
                    (rect.x + s * 0.86, rect.y + s * 0.56),
                    (rect.x + s, rect.y + s * 0.56),
                    width,
                    color,
                );
            }
            Icon::Memory => {
                for (i, x) in [0.18f32, 0.46, 0.74].iter().enumerate() {
                    let x = rect.x + s * x;
                    let top = rect.y + s * if i == 1 { 0.08 } else { 0.20 };
                    self.stroke_round(
                        RectF::new(x, top, s * 0.12, rect.bottom() - s * 0.06 - top),
                        2.0,
                        width,
                        color,
                    );
                }
            }
            Icon::Net => {
                for (i, r) in [0.28f32, 0.52, 0.76].iter().enumerate() {
                    let start = 205.0;
                    let sweep = 130.0;
                    if i == 2 {
                        self.fill_circle(cx, cy + s * 0.30, s * 0.05, color);
                    }
                    self.arc(cx, cy + s * 0.28, half * r, start, sweep, width, color);
                }
            }
            Icon::Clock => {
                self.stroke_circle(cx, cy, half * 0.82, width, color);
                self.polyline(
                    &[
                        (cx, cy - s * 0.32),
                        (cx, cy),
                        (cx + s * 0.24, cy + s * 0.14),
                    ],
                    width,
                    color,
                );
            }
            Icon::Check => {
                self.polyline(
                    &[
                        (rect.x + s * 0.14, cy),
                        (rect.x + s * 0.40, rect.y + s * 0.74),
                        (rect.x + s * 0.88, rect.y + s * 0.22),
                    ],
                    width,
                    color,
                );
            }
            Icon::Info => {
                self.stroke_circle(cx, cy, half * 0.86, width, color);
                self.fill_circle(cx, cy - s * 0.30, s * 0.055, color);
                self.line((cx, cy - s * 0.04), (cx, cy + s * 0.32), width, color);
            }
            Icon::Power => {
                self.arc(cx, cy + s * 0.06, half * 0.72, 120.0, 300.0, width, color);
                self.line((cx, cy - s * 0.42), (cx, cy + s * 0.02), width, color);
            }
            Icon::Screen => {
                self.stroke_round(rect, 3.0, width, color);
                self.line(
                    (rect.x + s * 0.18, rect.y + s * 0.34),
                    (rect.x + s * 0.44, rect.y + s * 0.60),
                    width,
                    color,
                );
            }
        }
    }
}
