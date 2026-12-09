//! Flat Win32 / GDI+ / DWM bindings used by the native workbench.
//!
//! The workbench deliberately has **zero crate dependencies**: `cooler` ships as
//! a single static-ish binary, and the window must also cross-compile for the
//! `x86_64-pc-windows-gnu` clippy job on the Linux runner. Everything here is a
//! hand-declared `extern "system"` call, matching the Windows SDK signatures.
//!
//! # Safety
//!
//! Every function below is an FFI call. Callers must uphold the Win32/GDI+
//! contract for that call: live handles, correctly sized and aligned buffers,
//! NUL-terminated UTF-16 strings, and calls made on the owning thread. The safe
//! wrappers in [`super::gfx`] and [`super::app`] are the only users.

#![allow(non_snake_case)]
#![allow(dead_code)]

use std::ffi::c_void;

pub type Hwnd = *mut c_void;
pub type Hdc = *mut c_void;
pub type Hinstance = *mut c_void;
pub type Hicon = *mut c_void;
pub type Hcursor = *mut c_void;
pub type Hbrush = *mut c_void;
pub type Hbitmap = *mut c_void;
pub type Hrgn = *mut c_void;
pub type Hmenu = *mut c_void;
pub type WndProc = unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize;

pub const WM_DESTROY: u32 = 0x0002;
pub const WM_SIZE: u32 = 0x0005;
pub const WM_PAINT: u32 = 0x000F;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_ERASEBKGND: u32 = 0x0014;
pub const WM_GETMINMAXINFO: u32 = 0x0024;
pub const WM_NCCALCSIZE: u32 = 0x0083;
pub const WM_NCHITTEST: u32 = 0x0084;
pub const WM_NCACTIVATE: u32 = 0x0086;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_TIMER: u32 = 0x0113;
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_MOUSELEAVE: u32 = 0x02A3;
pub const WM_DPICHANGED: u32 = 0x02E0;
pub const WM_SETCURSOR: u32 = 0x0020;
pub const WM_ACTIVATE: u32 = 0x0006;

pub const HTCLIENT: isize = 1;
pub const HTCAPTION: isize = 2;
pub const HTLEFT: isize = 10;
pub const HTRIGHT: isize = 11;
pub const HTTOP: isize = 12;
pub const HTTOPLEFT: isize = 13;
pub const HTTOPRIGHT: isize = 14;
pub const HTBOTTOM: isize = 15;
pub const HTBOTTOMLEFT: isize = 16;
pub const HTBOTTOMRIGHT: isize = 17;
pub const HTNOWHERE: isize = 0;

pub const WS_POPUP: u32 = 0x8000_0000;
pub const WS_THICKFRAME: u32 = 0x0004_0000;
pub const WS_MINIMIZEBOX: u32 = 0x0002_0000;
pub const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
pub const WS_SYSMENU: u32 = 0x0008_0000;
pub const WS_EX_APPWINDOW: u32 = 0x0004_0000;
pub const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;

pub const SW_MINIMIZE: i32 = 6;
pub const SW_MAXIMIZE: i32 = 3;
pub const SW_RESTORE: i32 = 9;
pub const SW_SHOW: i32 = 5;

pub const CS_HREDRAW: u32 = 0x0002;
pub const CS_VREDRAW: u32 = 0x0001;

pub const IDC_ARROW: usize = 32512;
pub const IDC_HAND: usize = 32649;

pub const SM_CXSIZEFRAME: i32 = 32;
pub const SM_CYSIZEFRAME: i32 = 33;
pub const SM_CXPADDEDBORDER: i32 = 92;

pub const MONITOR_DEFAULTTONEAREST: u32 = 2;
pub const TME_LEAVE: u32 = 0x0000_0002;

pub const DIB_RGB_COLORS: u32 = 0;
pub const BI_RGB: u32 = 0;
pub const SRCCOPY: u32 = 0x00CC_0020;

pub const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
pub const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
pub const DWMWCP_ROUND: u32 = 2;

pub const CLR_NONE: u32 = 0xFFFF_FFFF;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[allow(dead_code)]
impl RectF {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    pub fn center(self) -> (f32, f32) {
        (self.x + self.width * 0.5, self.y + self.height * 0.5)
    }

    /// Shrink by `pad` on every side.
    pub fn inset(self, pad: f32) -> Self {
        Self::new(
            self.x + pad,
            self.y + pad,
            (self.width - pad * 2.0).max(0.0),
            (self.height - pad * 2.0).max(0.0),
        )
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    pub fn shifted(self, dx: f32, dy: f32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.width, self.height)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct PointF {
    pub x: f32,
    pub y: f32,
}

#[repr(C)]
pub struct WndClassExW {
    pub cb_size: u32,
    pub style: u32,
    pub wnd_proc: Option<WndProc>,
    pub cls_extra: i32,
    pub wnd_extra: i32,
    pub instance: Hinstance,
    pub icon: Hicon,
    pub cursor: Hcursor,
    pub background: Hbrush,
    pub menu_name: *const u16,
    pub class_name: *const u16,
    pub icon_small: Hicon,
}

#[repr(C)]
pub struct Msg {
    pub hwnd: Hwnd,
    pub message: u32,
    pub w_param: usize,
    pub l_param: isize,
    pub time: u32,
    pub pt: Point,
    pub private: u32,
}

#[repr(C)]
pub struct PaintStruct {
    pub hdc: Hdc,
    erase: i32,
    paint: Rect,
    restore: i32,
    inc_update: i32,
    reserved: [u8; 32],
}

impl Default for PaintStruct {
    fn default() -> Self {
        Self {
            hdc: std::ptr::null_mut(),
            erase: 0,
            paint: Rect::default(),
            restore: 0,
            inc_update: 0,
            reserved: [0; 32],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MinMaxInfo {
    reserved: Point,
    pub max_size: Point,
    pub max_position: Point,
    pub min_track: Point,
    pub max_track: Point,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MonitorInfo {
    pub size: u32,
    pub monitor: Rect,
    pub work: Rect,
    pub flags: u32,
}

#[repr(C)]
pub struct TrackMouseEvent {
    pub size: u32,
    pub flags: u32,
    pub track: Hwnd,
    pub hover_ms: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_pels: i32,
    y_pels: i32,
    clr_used: u32,
    clr_important: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct BitmapInfo {
    pub header: BitmapInfoHeader,
    colors: [u32; 3],
}

impl BitmapInfo {
    /// 32bpp top-down DIB: negative height means the first row is the top row,
    /// which is what the renderer and the pixel reader both expect.
    pub fn bgra(width: i32, height: i32) -> Self {
        Self {
            header: BitmapInfoHeader {
                size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                width,
                height: -height,
                planes: 1,
                bit_count: 32,
                compression: BI_RGB,
                size_image: 0,
                x_pels: 0,
                y_pels: 0,
                clr_used: 0,
                clr_important: 0,
            },
            colors: [0; 3],
        }
    }
}

#[repr(C)]
pub struct GdiplusStartupInput {
    version: u32,
    debug_callback: *mut c_void,
    suppress_background_thread: i32,
    suppress_external_codecs: i32,
}

impl Default for GdiplusStartupInput {
    fn default() -> Self {
        Self {
            version: 1,
            debug_callback: std::ptr::null_mut(),
            suppress_background_thread: 0,
            suppress_external_codecs: 0,
        }
    }
}

#[link(name = "user32")]
#[link(name = "gdi32")]
#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(name: *const u16) -> Hinstance;
    pub fn RegisterClassExW(class: *const WndClassExW) -> u16;
    pub fn CreateWindowExW(
        ex_style: u32,
        class_name: *const u16,
        window_name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Hwnd,
        menu: Hmenu,
        instance: Hinstance,
        param: *mut c_void,
    ) -> Hwnd;
    pub fn DefWindowProcW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
    pub fn ShowWindow(hwnd: Hwnd, cmd: i32) -> i32;
    pub fn UpdateWindow(hwnd: Hwnd) -> i32;
    pub fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
    pub fn TranslateMessage(msg: *const Msg) -> i32;
    pub fn DispatchMessageW(msg: *const Msg) -> isize;
    pub fn PostQuitMessage(code: i32);
    pub fn PostMessageW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> i32;
    pub fn DestroyWindow(hwnd: Hwnd) -> i32;
    pub fn SetTimer(hwnd: Hwnd, id: usize, ms: u32, proc: *mut c_void) -> usize;
    pub fn KillTimer(hwnd: Hwnd, id: usize) -> i32;
    pub fn InvalidateRect(hwnd: Hwnd, rect: *const Rect, erase: i32) -> i32;
    pub fn BeginPaint(hwnd: Hwnd, ps: *mut PaintStruct) -> Hdc;
    pub fn EndPaint(hwnd: Hwnd, ps: *const PaintStruct) -> i32;
    pub fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
    pub fn GetWindowRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
    pub fn SetWindowPos(
        hwnd: Hwnd,
        after: Hwnd,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
    pub fn LoadCursorW(instance: Hinstance, name: *const u16) -> Hcursor;
    pub fn SetCursor(cursor: Hcursor) -> Hcursor;
    pub fn SetWindowTextW(hwnd: Hwnd, text: *const u16) -> i32;
    pub fn IsZoomed(hwnd: Hwnd) -> i32;
    pub fn SetProcessDpiAwarenessContext(context: isize) -> i32;
    pub fn GetDpiForWindow(hwnd: Hwnd) -> u32;
    pub fn GetDpiForSystem() -> u32;
    pub fn GetSystemMetricsForDpi(index: i32, dpi: u32) -> i32;
    pub fn GetSystemMetrics(index: i32) -> i32;
    pub fn MonitorFromWindow(hwnd: Hwnd, flags: u32) -> *mut c_void;
    pub fn GetMonitorInfoW(monitor: *mut c_void, info: *mut MonitorInfo) -> i32;
    pub fn TrackMouseEvent(event: *mut TrackMouseEvent) -> i32;
    pub fn SetForegroundWindow(hwnd: Hwnd) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateCompatibleDC(hdc: Hdc) -> Hdc;
    pub fn DeleteDC(hdc: Hdc) -> i32;
    pub fn CreateDIBSection(
        hdc: Hdc,
        bmi: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: *mut c_void,
        offset: u32,
    ) -> Hbitmap;
    pub fn SelectObject(hdc: Hdc, object: *mut c_void) -> *mut c_void;
    pub fn DeleteObject(object: *mut c_void) -> i32;
    pub fn BitBlt(
        dest: Hdc,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        src: Hdc,
        src_x: i32,
        src_y: i32,
        rop: u32,
    ) -> i32;
}

#[link(name = "dwmapi")]
extern "system" {
    pub fn DwmSetWindowAttribute(
        hwnd: Hwnd,
        attribute: u32,
        value: *const c_void,
        size: u32,
    ) -> i32;
    pub fn DwmExtendFrameIntoClientArea(hwnd: Hwnd, margins: *const Rect) -> i32;
}

#[link(name = "gdiplus")]
extern "system" {
    pub fn GdiplusStartup(
        token: *mut usize,
        input: *const GdiplusStartupInput,
        output: *mut c_void,
    ) -> i32;
    pub fn GdiplusShutdown(token: usize);

    pub fn GdipCreateFromHDC(hdc: Hdc, graphics: *mut *mut c_void) -> i32;
    pub fn GdipDeleteGraphics(graphics: *mut c_void) -> i32;
    pub fn GdipSetSmoothingMode(graphics: *mut c_void, mode: i32) -> i32;
    pub fn GdipSetInterpolationMode(graphics: *mut c_void, mode: i32) -> i32;
    pub fn GdipSetPixelOffsetMode(graphics: *mut c_void, mode: i32) -> i32;
    pub fn GdipSetTextRenderingHint(graphics: *mut c_void, hint: i32) -> i32;
    pub fn GdipSetCompositingQuality(graphics: *mut c_void, quality: i32) -> i32;
    pub fn GdipSetCompositingMode(graphics: *mut c_void, mode: i32) -> i32;
    pub fn GdipSetPageUnit(graphics: *mut c_void, unit: i32) -> i32;
    pub fn GdipScaleWorldTransform(graphics: *mut c_void, sx: f32, sy: f32, order: i32) -> i32;
    pub fn GdipResetWorldTransform(graphics: *mut c_void) -> i32;
    pub fn GdipSetClipRect(
        graphics: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        combine: i32,
    ) -> i32;
    pub fn GdipSetClipPath(graphics: *mut c_void, path: *mut c_void, combine: i32) -> i32;
    pub fn GdipResetClip(graphics: *mut c_void) -> i32;
    pub fn GdipFlush(graphics: *mut c_void, intention: i32) -> i32;

    pub fn GdipCreateSolidFill(color: u32, brush: *mut *mut c_void) -> i32;
    pub fn GdipSetSolidFillColor(brush: *mut c_void, color: u32) -> i32;
    pub fn GdipDeleteBrush(brush: *mut c_void) -> i32;
    pub fn GdipCreateLineBrush(
        start: *const PointF,
        end: *const PointF,
        color1: u32,
        color2: u32,
        wrap: i32,
        brush: *mut *mut c_void,
    ) -> i32;
    pub fn GdipCreateLineBrushFromRect(
        rect: *const RectF,
        start: u32,
        end: u32,
        mode: i32,
        wrap: i32,
        brush: *mut *mut c_void,
    ) -> i32;
    pub fn GdipCreatePathGradientFromPath(path: *mut c_void, brush: *mut *mut c_void) -> i32;
    pub fn GdipGetPointCount(path: *mut c_void, count: *mut i32) -> i32;
    pub fn GdipSetPathGradientCenterColor(brush: *mut c_void, color: u32) -> i32;
    pub fn GdipSetPathGradientSurroundColorsWithCount(
        brush: *mut c_void,
        colors: *const u32,
        count: *mut i32,
    ) -> i32;

    pub fn GdipCreatePen1(color: u32, width: f32, unit: i32, pen: *mut *mut c_void) -> i32;
    pub fn GdipDeletePen(pen: *mut c_void) -> i32;
    pub fn GdipSetPenLineCap197819(pen: *mut c_void, start: i32, end: i32, dash: i32) -> i32;
    pub fn GdipSetPenLineJoin(pen: *mut c_void, join: i32) -> i32;

    pub fn GdipCreatePath(fill: i32, path: *mut *mut c_void) -> i32;
    pub fn GdipDeletePath(path: *mut c_void) -> i32;
    pub fn GdipAddPathArc(
        path: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        start: f32,
        sweep: f32,
    ) -> i32;
    pub fn GdipAddPathLine(path: *mut c_void, x1: f32, y1: f32, x2: f32, y2: f32) -> i32;
    pub fn GdipAddPathEllipse(path: *mut c_void, x: f32, y: f32, width: f32, height: f32) -> i32;
    pub fn GdipClosePathFigure(path: *mut c_void) -> i32;
    pub fn GdipFillPath(graphics: *mut c_void, brush: *mut c_void, path: *mut c_void) -> i32;
    pub fn GdipDrawPath(graphics: *mut c_void, pen: *mut c_void, path: *mut c_void) -> i32;

    pub fn GdipDrawLine(
        graphics: *mut c_void,
        pen: *mut c_void,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
    ) -> i32;
    pub fn GdipDrawRectangle(
        graphics: *mut c_void,
        pen: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> i32;
    pub fn GdipFillRectangle(
        graphics: *mut c_void,
        brush: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> i32;
    pub fn GdipDrawEllipse(
        graphics: *mut c_void,
        pen: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> i32;
    pub fn GdipFillEllipse(
        graphics: *mut c_void,
        brush: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> i32;
    pub fn GdipDrawArc(
        graphics: *mut c_void,
        pen: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        start: f32,
        sweep: f32,
    ) -> i32;

    pub fn GdipCreateBitmapFromScan0(
        width: i32,
        height: i32,
        stride: i32,
        format: i32,
        scan0: *mut u8,
        bitmap: *mut *mut c_void,
    ) -> i32;
    pub fn GdipDisposeImage(image: *mut c_void) -> i32;
    pub fn GdipDrawImageRectI(
        graphics: *mut c_void,
        image: *mut c_void,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> i32;

    pub fn GdipCreateFontFamilyFromName(
        name: *const u16,
        collection: *mut c_void,
        family: *mut *mut c_void,
    ) -> i32;
    pub fn GdipDeleteFontFamily(family: *mut c_void) -> i32;
    pub fn GdipCreateFont(
        family: *mut c_void,
        size: f32,
        style: i32,
        unit: i32,
        font: *mut *mut c_void,
    ) -> i32;
    pub fn GdipDeleteFont(font: *mut c_void) -> i32;

    pub fn GdipCreateStringFormat(flags: i32, language: u16, format: *mut *mut c_void) -> i32;
    pub fn GdipDeleteStringFormat(format: *mut c_void) -> i32;
    pub fn GdipSetStringFormatAlign(format: *mut c_void, align: i32) -> i32;
    pub fn GdipSetStringFormatLineAlign(format: *mut c_void, align: i32) -> i32;
    pub fn GdipSetStringFormatTrimming(format: *mut c_void, trimming: i32) -> i32;
    pub fn GdipSetStringFormatFlags(format: *mut c_void, flags: i32) -> i32;

    pub fn GdipDrawString(
        graphics: *mut c_void,
        text: *const u16,
        length: i32,
        font: *mut c_void,
        layout: *const RectF,
        format: *mut c_void,
        brush: *mut c_void,
    ) -> i32;
    pub fn GdipMeasureString(
        graphics: *mut c_void,
        text: *const u16,
        length: i32,
        font: *mut c_void,
        layout: *const RectF,
        format: *mut c_void,
        bounds: *mut RectF,
        codepoints: *mut i32,
        lines: *mut i32,
    ) -> i32;
}

/// Encode a Rust string as NUL-terminated UTF-16 (no interior NUL handling:
/// callers pass UI labels, which never contain one).
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `MAKEINTRESOURCE` for the predefined cursors.
pub fn make_int_resource(id: usize) -> *const u16 {
    id as *const u16
}
