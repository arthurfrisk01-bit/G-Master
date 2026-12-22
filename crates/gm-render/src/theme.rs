//! Colour palette for the built-in scenes.
//!
//! Scenes ask the theme for colours instead of hard-coding them, so a future
//! Studio can ship themes without touching widget code.

use crate::color::Rgba;

#[derive(Clone, Debug)]
pub struct Theme {
    pub background_top: Rgba,
    pub background_bottom: Rgba,
    pub panel: Rgba,
    pub panel_raised: Rgba,
    pub panel_border: Rgba,
    pub text: Rgba,
    pub text_muted: Rgba,
    pub text_faint: Rgba,
    pub accent: Rgba,
    pub temp: Rgba,
    pub memory: Rgba,
    pub fan: Rgba,
    pub good: Rgba,
    pub warn: Rgba,
    pub track: Rgba,
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            background_top: Rgba::hex(0x0a0d12),
            background_bottom: Rgba::hex(0x121a24),
            panel: Rgba::hex(0x151b24),
            panel_raised: Rgba::hex(0x1b2431),
            panel_border: Rgba::hex(0x27313f),
            text: Rgba::hex(0xe9eef6),
            text_muted: Rgba::hex(0x93a0b4),
            text_faint: Rgba::hex(0x5c6879),
            accent: Rgba::hex(0x3ddbd0),
            temp: Rgba::hex(0xff8a5c),
            memory: Rgba::hex(0x7aa2ff),
            fan: Rgba::hex(0xb388ff),
            good: Rgba::hex(0x6fe39a),
            warn: Rgba::hex(0xffc857),
            track: Rgba::hex(0x232d3b),
        }
    }

    /// A lower-glare variant for the minimal scene.
    pub fn midnight() -> Self {
        let mut theme = Self::dark();
        theme.background_top = Rgba::hex(0x05070a);
        theme.background_bottom = Rgba::hex(0x0b1119);
        theme.panel = Rgba::hex(0x0f141c);
        theme.panel_border = Rgba::hex(0x1d2633);
        theme.accent = Rgba::hex(0xb6a3ff);
        theme.memory = Rgba::hex(0x76d4ed);
        theme.temp = Rgba::hex(0xff9bae);
        theme.fan = Rgba::hex(0x7adab9);
        theme
    }
}
