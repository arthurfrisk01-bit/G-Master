//! Bitmap text.
//!
//! The engine ships one 8×8 pixel font (`font8x8`) instead of a font rasterizer.
//! Trade-off: no vector text, no CJK, but zero filesystem/OS dependencies and
//! pixel-exact output on every platform — which is what a 480×480 panel with a
//! fixed 24 fps budget actually needs for its first UI pass.

use font8x8::UnicodeFonts;

use crate::canvas::Canvas;
use crate::color::Rgba;

/// One glyph cell, in unscaled pixels.
pub const CELL: u32 = 8;

pub fn line_height(scale: u8) -> u32 {
    CELL * scale.max(1) as u32
}

pub fn char_width(scale: u8) -> u32 {
    CELL * scale.max(1) as u32
}

pub fn text_width(text: &str, scale: u8) -> u32 {
    text.chars().count() as u32 * char_width(scale)
}

/// Greedy wrap by character cells. Wide glyphs are never split: the engine
/// treats every character as one 8px cell, so this is exact and cheap.
pub fn wrap(text: &str, max_width: u32, scale: u8) -> Vec<String> {
    let per_line = (max_width / char_width(scale).max(1)).max(1) as usize;
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut current = String::new();
        for ch in paragraph.chars() {
            if current.chars().count() >= per_line {
                lines.push(std::mem::take(&mut current));
            }
            current.push(ch);
        }
        lines.push(current);
    }
    lines
}

/// Draw one line of text and return its advance width.
pub fn draw_text(canvas: &mut Canvas, x: i32, y: i32, text: &str, scale: u8, color: Rgba) -> u32 {
    let scale = scale.max(1) as u32;
    let mut cursor = x;
    for ch in text.chars() {
        if ch != ' ' {
            if let Some(glyph) = font8x8::BASIC_FONTS.get(ch) {
                draw_glyph(canvas, cursor, y, &glyph, scale, color);
            } else if ch != '\t' {
                if let Some(fallback) = font8x8::BASIC_FONTS.get('?') {
                    draw_glyph(canvas, cursor, y, &fallback, scale, color);
                }
            }
        }
        cursor += (CELL * scale) as i32;
    }
    text_width(text, scale as u8)
}

pub fn draw_text_centered(
    canvas: &mut Canvas,
    center_x: i32,
    y: i32,
    text: &str,
    scale: u8,
    color: Rgba,
) {
    let width = text_width(text, scale) as i32;
    draw_text(canvas, center_x - width / 2, y, text, scale, color);
}

pub fn draw_text_right(
    canvas: &mut Canvas,
    right: i32,
    y: i32,
    text: &str,
    scale: u8,
    color: Rgba,
) {
    let width = text_width(text, scale) as i32;
    draw_text(canvas, right - width, y, text, scale, color);
}

fn draw_glyph(canvas: &mut Canvas, x: i32, y: i32, glyph: &[u8; 8], scale: u32, color: Rgba) {
    for (row, bits) in glyph.iter().enumerate() {
        for column in 0..CELL {
            // font8x8 stores one byte per row, least significant bit first.
            if bits & (1 << column) == 0 {
                continue;
            }
            let px = x + (column * scale) as i32;
            let py = y + (row as u32 * scale) as i32;
            for dy in 0..scale {
                for dx in 0..scale {
                    let sx = px + dx as i32;
                    let sy = py + dy as i32;
                    if sx >= 0 && sy >= 0 {
                        canvas.blend(sx as u32, sy as u32, color);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn width_is_monospaced_per_cell() {
        assert_eq!(text_width("ABC", 2), 3 * 16);
        assert_eq!(char_width(3), 24);
        assert_eq!(line_height(3), 24);
    }

    #[test]
    fn wrap_breaks_on_cell_budget() {
        let lines = wrap("ABCDEFG", 32, 1);
        assert_eq!(lines, vec!["ABCD", "EFG"]);
        let lines = wrap("AB\nCD", 32, 1);
        assert_eq!(lines, vec!["AB", "CD"]);
    }

    #[test]
    fn draw_text_writes_pixels_for_visible_glyphs() {
        let mut canvas = Canvas::new(40, 16);
        let advance = draw_text(&mut canvas, 0, 0, "I", 1, Rgba::WHITE);
        assert_eq!(advance, 8);
        assert!(canvas.pixels().iter().any(|p| p.a > 0));
        assert!(
            canvas.pixels().iter().any(|p| p.a == 0),
            "glyph is not a solid block"
        );
    }

    #[test]
    fn space_advances_without_pixels() {
        let mut canvas = Canvas::new(16, 8);
        let advance = draw_text(&mut canvas, 0, 0, " ", 1, Rgba::WHITE);
        assert_eq!(advance, 8);
        assert!(canvas.pixels().iter().all(|p| p.a == 0));
    }

    #[test]
    fn unknown_glyph_falls_back_to_question_mark() {
        let mut canvas = Canvas::new(16, 16);
        draw_text(&mut canvas, 0, 0, "中", 1, Rgba::WHITE);
        assert!(canvas.pixels().iter().any(|p| p.a > 0));
    }
}
