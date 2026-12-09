//! Pixel-art console scene for wide (roughly 16:9 to 16:10) panels.
//!
//! The scene is laid out on a fixed design grid (`DESIGN_W` x `DESIGN_H`) and
//! then scaled nearest-neighbour onto whatever canvas the device asks for, so
//! it carries no device resolution. Panels with a very different aspect ratio
//! get a letterboxed result rather than a broken layout.
//!
//! Unlike the widget-tree scenes this one paints freehand: everything is built
//! from axis-aligned rectangles and the 8x8 bitmap font, so it keeps the crisp
//! pixel look at any integer scale and costs nothing to render.

use crate::canvas::Canvas;
use crate::color::Rgba;
use crate::geom::{Rect, Size};
use crate::layout::{Ctx, Widget};
use crate::sample::{format_duration, Sample};
use crate::text::{char_width, draw_text, line_height, text_width};
use crate::theme::Theme;

const BG: Rgba = Rgba::rgb(9, 12, 22);
const BG_STRIPE: Rgba = Rgba::rgb(12, 16, 28);
const PANEL: Rgba = Rgba::rgb(16, 23, 40);
const BORDER: Rgba = Rgba::rgb(36, 48, 78);
const CYAN: Rgba = Rgba::rgb(52, 222, 232);
const GREEN: Rgba = Rgba::rgb(122, 232, 106);
const AMBER: Rgba = Rgba::rgb(255, 194, 74);
const RED: Rgba = Rgba::rgb(255, 92, 92);
const DIM: Rgba = Rgba::rgb(104, 120, 158);
const FAINT: Rgba = Rgba::rgb(44, 56, 88);
const WHITE: Rgba = Rgba::rgb(236, 244, 255);

pub(crate) fn pixel(_theme: &Theme) -> Box<dyn Widget> {
    Box::new(PixelConsole)
}

struct PixelConsole;

impl Widget for PixelConsole {
    fn measure(&self, _ctx: &Ctx, available: Size) -> Size {
        available
    }

    fn draw(&self, target: &mut Canvas, _rect: Rect, ctx: &Ctx) {
        let mut grid = Canvas::new(DESIGN_W, DESIGN_H);
        draw_design(&mut grid, ctx.sample);
        blit_scaled(&grid, target);
    }
}

/// Internal layout grid. A design-space unit, not a device parameter.
const DESIGN_W: u32 = 1024;
const DESIGN_H: u32 = 600;

/// Nearest-neighbour scale preserving aspect ratio, centred, letterboxed in `BG`.
fn blit_scaled(src: &Canvas, dst: &mut Canvas) {
    let (sw, sh) = (src.width(), src.height());
    let (dw, dh) = (dst.width(), dst.height());
    if dw == 0 || dh == 0 {
        return;
    }
    if (sw, sh) == (dw, dh) {
        dst.draw_canvas(src, 0, 0);
        return;
    }
    // fit: scale = min(dw/sw, dh/sh), in fixed point to stay integer-only
    let (ow, oh) = if dw as u64 * sh as u64 <= dh as u64 * sw as u64 {
        (dw, ((dw as u64 * sh as u64) / sw as u64).max(1) as u32)
    } else {
        (((dh as u64 * sw as u64) / sh as u64).max(1) as u32, dh)
    };
    let (ox, oy) = ((dw - ow) / 2, (dh - oh) / 2);
    dst.fill_rect(Rect::new(0, 0, dw, dh), BG);
    let px = src.pixels();
    for y in 0..oh {
        let sy = (y as u64 * sh as u64 / oh as u64) as u32;
        for x in 0..ow {
            let sx = (x as u64 * sw as u64 / ow as u64) as u32;
            dst.put(ox + x, oy + y, px[(sy * sw + sx) as usize]);
        }
    }
}

fn draw_design(canvas: &mut Canvas, s: &Sample) {
    let w = canvas.width() as i32;
    let h = canvas.height() as i32;

    background(canvas, w, h);
    frame(canvas, w, h);
    header(canvas, w, s);

    let content_top = 104;
    cpu_panel(canvas, 36, content_top, 460, 366, s);
    mem_panel(canvas, 516, content_top, 472, 172, s);
    gpu_panel(canvas, 516, content_top + 188, 472, 178, s);

    footer(canvas, 36, 486, 952, 86, s);
}

// ---------------------------------------------------------------- background

fn background(canvas: &mut Canvas, w: i32, h: i32) {
    canvas.fill_rect(Rect::new(0, 0, w as u32, h as u32), BG);
    // CRT-ish scanlines
    let mut y = 0;
    while y < h {
        canvas.fill_rect(Rect::new(0, y, w as u32, 1), BG_STRIPE);
        y += 3;
    }
    // pixel grid dust in the corners
    for (gx, gy) in [(w - 120, 24), (24, h - 48)] {
        for i in 0..6 {
            for j in 0..3 {
                canvas.put((gx + i * 12) as u32, (gy + j * 12) as u32, FAINT);
            }
        }
    }
}

fn frame(canvas: &mut Canvas, w: i32, h: i32) {
    let pad = 8;
    canvas.fill_rect(Rect::new(pad, pad, (w - pad * 2) as u32, 2), BORDER);
    canvas.fill_rect(Rect::new(pad, h - pad - 2, (w - pad * 2) as u32, 2), BORDER);
    canvas.fill_rect(Rect::new(pad, pad, 2, (h - pad * 2) as u32), BORDER);
    canvas.fill_rect(Rect::new(w - pad - 2, pad, 2, (h - pad * 2) as u32), BORDER);
    // corner ticks
    for (cx, cy, dx, dy) in [
        (pad, pad, 1, 1),
        (w - pad - 18, pad, 1, 1),
        (pad, h - pad - 4, 1, -1),
        (w - pad - 18, h - pad - 4, 1, -1),
    ] {
        canvas.fill_rect(Rect::new(cx, cy, 18, 4), CYAN);
        let _ = (dx, dy);
    }
}

// -------------------------------------------------------------------- header

fn header(canvas: &mut Canvas, w: i32, s: &Sample) {
    draw_text(canvas, 36, 26, "G-MASTER", 4, CYAN);
    draw_text(canvas, 40, 68, "PIXEL CONSOLE", 1, DIM);

    // blinking block cursor after the wordmark
    if s.uptime_secs % 2 == 0 {
        canvas.fill_rect(
            Rect::new(36 + text_width("G-MASTER", 4) as i32 + 8, 30, 12, 24),
            CYAN,
        );
    }

    let up = format!("UP {}", format_duration(s.uptime_secs));
    let width = text_width(&up, 3) as i32;
    draw_text(canvas, w - 36 - width, 34, &up, 3, WHITE);

    canvas.fill_rect(Rect::new(36, 90, (w - 72) as u32, 1), FAINT);
}

// -------------------------------------------------------------------- panels

fn panel(canvas: &mut Canvas, x: i32, y: i32, w: u32, h: u32) {
    canvas.fill_rect(Rect::new(x, y, w, h), PANEL);
    canvas.fill_rect(Rect::new(x, y, w, 2), BORDER);
    canvas.fill_rect(Rect::new(x, y + h as i32 - 2, w, 2), BORDER);
    canvas.fill_rect(Rect::new(x, y, 2, h), BORDER);
    canvas.fill_rect(Rect::new(x + w as i32 - 2, y, 2, h), BORDER);
    // notch in the top-left corner, like an old LCD bezel
    canvas.fill_rect(Rect::new(x + 2, y + 2, 14, 4), CYAN);
}

fn cpu_panel(canvas: &mut Canvas, x: i32, y: i32, w: u32, h: u32, s: &Sample) {
    panel(canvas, x, y, w, h);
    draw_text(canvas, x + 22, y + 18, "CPU LOAD", 2, DIM);

    let value = format!("{:.0}", s.cpu_percent.clamp(0.0, 100.0));
    let color = load_color(s.cpu_percent);
    draw_text(canvas, x + 22, y + 46, &value, 10, color);
    let vw = text_width(&value, 10) as i32;
    draw_text(canvas, x + 34 + vw, y + 74, "%", 3, color);

    // segmented LED bar
    let cells = 20u32;
    let ratio = (s.cpu_percent / 100.0).clamp(0.0, 1.0);
    let lit = (ratio * cells as f32).round() as u32;
    for i in 0..cells {
        let cx = x + 22 + (i as i32) * 21;
        let filled = i < lit;
        let c = if filled { color } else { FAINT };
        canvas.fill_rect(Rect::new(cx, y + 156, 16, 20), c);
    }
    draw_text(canvas, x + 22, y + 186, "0", 1, DIM);
    let hundred = "100";
    let hw = text_width(hundred, 1) as i32;
    draw_text(canvas, x + w as i32 - 22 - hw, y + 186, hundred, 1, DIM);

    // history as pixel columns
    draw_text(canvas, x + 22, y + 214, "60s HISTORY", 1, DIM);
    sparkline(
        canvas,
        x + 22,
        y + 234,
        w as i32 - 44,
        108,
        &s.cpu_history,
        color,
    );
}

fn mem_panel(canvas: &mut Canvas, x: i32, y: i32, w: u32, h: u32, s: &Sample) {
    panel(canvas, x, y, w, h);
    draw_text(canvas, x + 22, y + 16, "MEMORY", 2, DIM);
    let value = format!("{:.1} / {:.1} GB", s.mem_used_gib, s.mem_total_gib);
    draw_text(canvas, x + 22, y + 44, &value, 3, WHITE);

    let ratio = if s.mem_total_gib > 0.0 {
        (s.mem_used_gib / s.mem_total_gib).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cells = 14u32;
    let lit = (ratio * cells as f32).round() as u32;
    let color = load_color(ratio * 100.0);
    for i in 0..cells {
        let cx = x + 22 + (i as i32) * 30;
        canvas.fill_rect(
            Rect::new(cx, y + 106, 24, 22),
            if i < lit { color } else { FAINT },
        );
    }
    let pct = format!("{:.0}%", ratio * 100.0);
    let pw = text_width(&pct, 2) as i32;
    draw_text(canvas, x + w as i32 - 22 - pw, y + 140, &pct, 2, color);
}

fn gpu_panel(canvas: &mut Canvas, x: i32, y: i32, w: u32, h: u32, s: &Sample) {
    panel(canvas, x, y, w, h);
    draw_text(canvas, x + 22, y + 16, "GPU", 2, DIM);

    let temp = format!("{:.0}C", s.gpu_temp_c);
    draw_text(canvas, x + 22, y + 42, &temp, 4, temp_color(s.gpu_temp_c));
    let load = format!("LOAD {:.0}%", s.gpu_percent);
    draw_text(canvas, x + 260, y + 48, &load, 2, WHITE);

    let ratio = (s.gpu_temp_c / 100.0).clamp(0.0, 1.0);
    let cells = 14u32;
    let lit = (ratio * cells as f32).round() as u32;
    let color = temp_color(s.gpu_temp_c);
    for i in 0..cells {
        let cx = x + 22 + (i as i32) * 30;
        canvas.fill_rect(
            Rect::new(cx, y + 106, 24, 22),
            if i < lit { color } else { FAINT },
        );
    }
    let pct = format!("{:.0}%", ratio * 100.0);
    let pw = text_width(&pct, 2) as i32;
    draw_text(canvas, x + w as i32 - 22 - pw, y + 140, &pct, 2, color);
}

// -------------------------------------------------------------------- footer

fn footer(canvas: &mut Canvas, x: i32, y: i32, w: u32, h: u32, s: &Sample) {
    panel(canvas, x, y, w, h);

    // network: two rows, arrow + rate, so nothing can overlap the next column
    draw_text(canvas, x + 22, y + 12, "NETWORK", 2, DIM);
    arrow(canvas, x + 22, y + 40, false, CYAN);
    draw_text(
        canvas,
        x + 42,
        y + 38,
        &format!("{:.1} Mbps", s.net_down_mbps),
        2,
        WHITE,
    );
    arrow(canvas, x + 22, y + 62, true, GREEN);
    draw_text(
        canvas,
        x + 42,
        y + 60,
        &format!("{:.1} Mbps", s.net_up_mbps),
        2,
        GREEN,
    );

    // fan
    draw_text(canvas, x + 320, y + 12, "FAN", 2, DIM);
    let fan = if s.fan_rpm > 0 {
        format!("{}", s.fan_rpm)
    } else {
        "--".to_string()
    };
    let fan_color = if s.fan_rpm > 0 { WHITE } else { DIM };
    draw_text(canvas, x + 320, y + 36, &fan, 4, fan_color);
    if s.fan_rpm > 0 {
        draw_text(
            canvas,
            x + 320 + text_width(&fan, 4) as i32 + 8,
            y + 52,
            "RPM",
            1,
            DIM,
        );
    }

    // device link
    draw_text(canvas, x + 520, y + 12, "LINK", 2, DIM);
    draw_text(canvas, x + 520, y + 36, "1A2C:1529", 2, CYAN);
    if s.uptime_secs % 2 == 0 {
        canvas.fill_rect(Rect::new(x + 520, y + 62, 8, 8), GREEN);
    }
    draw_text(canvas, x + 536, y + 60, "STREAMING", 1, DIM);

    // clock + cpu temp, right aligned inside the same bar
    let clock = format_duration(s.uptime_secs);
    let cw = text_width(&clock, 2) as i32;
    draw_text(canvas, x + w as i32 - 22 - cw, y + 34, &clock, 2, WHITE);
    draw_text(canvas, x + w as i32 - 22 - cw, y + 12, "UPTIME", 1, DIM);
}

// ------------------------------------------------------------------ drawing

fn sparkline(canvas: &mut Canvas, x: i32, y: i32, w: i32, h: i32, values: &[f32], color: Rgba) {
    canvas.fill_rect(Rect::new(x, y, w as u32, h as u32), Rgba::rgb(12, 17, 30));
    // baseline grid
    for g in 0..3 {
        let gy = y + h - 1 - (g + 1) * h / 4;
        canvas.fill_rect(Rect::new(x, gy, w as u32, 1), FAINT);
    }

    if values.is_empty() || w <= 0 || h <= 0 {
        return;
    }
    let bar = (w / values.len() as i32).max(1);
    let gap = if bar > 2 { 1 } else { 0 };
    for (i, value) in values.iter().enumerate() {
        let v = (value / 100.0).clamp(0.0, 1.0);
        let bh = ((h - 2) as f32 * v) as i32;
        if bh <= 0 {
            continue;
        }
        let bx = x + i as i32 * bar;
        canvas.fill_rect(
            Rect::new(bx, y + h - 1 - bh, (bar - gap) as u32, bh as u32),
            color,
        );
    }
}

fn arrow(canvas: &mut Canvas, x: i32, y: i32, up: bool, color: Rgba) {
    let steps = [14i32, 10, 6, 2];
    for (row, width) in steps.iter().enumerate() {
        let row_y = if up {
            y + row as i32 * 3
        } else {
            y + 9 - row as i32 * 3
        };
        canvas.fill_rect(
            Rect::new(x + (14 - width) / 2, row_y, *width as u32, 3),
            color,
        );
    }
    let stem_y = if up { y + 12 } else { y };
    canvas.fill_rect(Rect::new(x + 6, stem_y, 2, 6), color);
}

fn load_color(percent: f32) -> Rgba {
    if percent >= 85.0 {
        RED
    } else if percent >= 60.0 {
        AMBER
    } else {
        GREEN
    }
}

fn temp_color(celsius: f32) -> Rgba {
    if celsius >= 85.0 {
        RED
    } else if celsius >= 70.0 {
        AMBER
    } else {
        CYAN
    }
}

// Silence unused warnings for helpers kept for upcoming scenes.
#[allow(dead_code)]
const _: fn(u8) -> u32 = char_width;
#[allow(dead_code)]
const _: fn(u8) -> u32 = line_height;

#[cfg(test)]
mod tests {
    use crate::{Catalog, DemoProvider, Size, Theme};

    #[test]
    fn pixel_scene_renders_at_any_size() {
        let catalog = Catalog::builtin();
        let sample = DemoProvider::new().sample_at(12.0);
        // native grid, half, a 16:9 panel, a square panel (letterboxed), degenerate
        for (w, h) in [(1024, 600), (512, 300), (1280, 720), (480, 480), (1, 1)] {
            let canvas = catalog
                .render("pixel", Size::new(w, h), &sample, &Theme::dark())
                .expect("pixel scene");
            assert_eq!((canvas.width(), canvas.height()), (w, h));
            canvas.encode_png().expect("png");
        }
    }

    #[test]
    fn letterbox_keeps_content_centred() {
        let catalog = Catalog::builtin();
        let sample = DemoProvider::new().sample_at(12.0);
        let canvas = catalog
            .render("pixel", Size::new(480, 480), &sample, &Theme::dark())
            .expect("pixel scene");
        // top row is letterbox background, the middle row carries the scene
        assert_eq!(canvas.pixel(240, 0), Some(super::BG));
        let mid: Vec<_> = (0..480).filter_map(|x| canvas.pixel(x, 240)).collect();
        assert!(mid.iter().any(|&c| c != super::BG));
    }
}
