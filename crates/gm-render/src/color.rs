//! Straight RGBA8 colour with integer alpha blending.
//!
//! Integer maths keeps rendered frames bit-identical across platforms, which is
//! what makes golden tests and "same input, same JPEG" possible.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const TRANSPARENT: Self = Self::new(0, 0, 0, 0);
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// `0xRRGGBB`, with full opacity.
    pub const fn hex(value: u32) -> Self {
        Self::rgb(
            ((value >> 16) & 0xFF) as u8,
            ((value >> 8) & 0xFF) as u8,
            (value & 0xFF) as u8,
        )
    }

    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    /// Scale opacity by `factor` in `0.0..=1.0`.
    pub fn faded(self, factor: f32) -> Self {
        let a = (self.a as f32 * factor.clamp(0.0, 1.0)).round();
        self.with_alpha(a.clamp(0.0, 255.0) as u8)
    }

    /// Source-over compositing: `self` on top of `dst`.
    pub fn over(self, dst: Self) -> Self {
        if self.a == 255 {
            return self;
        }
        if self.a == 0 {
            return dst;
        }
        let sa = self.a as u32;
        let da = dst.a as u32;
        let inv = 255 - sa;
        let out_a = sa + da * inv / 255;
        if out_a == 0 {
            return Self::TRANSPARENT;
        }
        let mix = |s: u8, d: u8| -> u8 {
            (((s as u32 * sa + d as u32 * da * inv / 255) + out_a / 2) / out_a) as u8
        };
        Self::new(
            mix(self.r, dst.r),
            mix(self.g, dst.g),
            mix(self.b, dst.b),
            out_a as u8,
        )
    }

    pub fn lerp(a: Self, b: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let mix = |x: u8, y: u8| -> u8 {
            (x as f32 + (y as f32 - x as f32) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Self::new(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b), mix(a.a, b.a))
    }

    /// `#rrggbb` / `#rrggbbaa`, mainly for themes and diagnostics.
    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_source_replaces_destination() {
        let out = Rgba::hex(0x112233).over(Rgba::hex(0xffffff));
        assert_eq!(out, Rgba::hex(0x112233));
    }

    #[test]
    fn transparent_source_keeps_destination() {
        let dst = Rgba::hex(0x336699);
        assert_eq!(Rgba::TRANSPARENT.over(dst), dst);
    }

    #[test]
    fn half_alpha_midpoint_is_rounded() {
        let out = Rgba::WHITE.with_alpha(128).over(Rgba::BLACK);
        // 128/255 alpha over black: ~128, not 127 or 129.
        assert_eq!(out.r, 128);
        assert_eq!(out.r, out.g);
        assert_eq!(out.g, out.b);
    }

    #[test]
    fn hex_round_trips() {
        assert_eq!(Rgba::hex(0x0a0b0c).to_hex(), "#0a0b0c");
        assert_eq!(Rgba::new(10, 11, 12, 13).to_hex(), "#0a0b0c0d");
    }
}
