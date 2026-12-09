//! The workbench's visual language and its four pages.
//!
//! Everything is composed from [`Renderer`] primitives: no widget library, no
//! layout engine. Each page draws into logical units and registers its hit
//! rectangles, which the window procedure turns into hover/click behaviour.
//!
//! Visual rules: one dark surface ramp, one teal→violet accent, 18 px cards,
//! 1 px hairline borders, generous whitespace, and motion only where it explains
//! state (hover, live pulse, running runtime).

use gm_render::format_duration;

use super::ffi::RectF;
use super::gfx::{mix, with_alpha, Align, Icon, Renderer};
use super::{Hit, Page, State, SIDEBAR_WIDTH, TITLEBAR_HEIGHT};

// ------------------------------------------------------------------ palette

const BG_TOP: u32 = rgba(5, 7, 11, 255);
const BG_BOTTOM: u32 = rgba(10, 14, 21, 255);
const SURFACE: u32 = rgba(15, 19, 27, 255);
const SURFACE_TOP: u32 = rgba(21, 26, 36, 255);
const BORDER: u32 = rgba(255, 255, 255, 16);
const BORDER_SOFT: u32 = rgba(255, 255, 255, 9);
const TEXT: u32 = rgba(236, 241, 249, 255);
const MUTED: u32 = rgba(150, 162, 182, 255);
const FAINT: u32 = rgba(96, 108, 128, 255);
const ACCENT: u32 = rgba(92, 225, 214, 255);
const ACCENT_2: u32 = rgba(124, 140, 255, 255);
const GOOD: u32 = rgba(92, 227, 156, 255);
const WARN: u32 = rgba(255, 196, 107, 255);
const DANGER: u32 = rgba(255, 110, 126, 255);
const INK: u32 = rgba(6, 17, 23, 255);
const WHITE: u32 = rgba(255, 255, 255, 255);

const fn rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | b as u32
}

fn alpha(color: u32, a: u8) -> u32 {
    with_alpha(color, a)
}

// ------------------------------------------------------------------ canvas

/// BGRA backdrop computed once per window size: a vertical ramp plus two
/// off-screen radial glows (teal top-left, violet bottom-right). Served to the
/// renderer as a cached image, so the per-frame cost is one blit.
pub fn background_pixels(width: u32, height: u32) -> Vec<u8> {
    let mut out = vec![0u8; width as usize * height as usize * 4];
    if width == 0 || height == 0 {
        return out;
    }
    let w = width as f32;
    let h = height as f32;
    let teal = (
        0.10 * w,
        -0.06 * h,
        0.66 * w,
        24.0f32,
        (92.0f32, 225.0f32, 214.0f32),
    );
    let violet = (
        1.02 * w,
        1.02 * h,
        0.62 * w,
        30.0f32,
        (124.0f32, 140.0f32, 255.0f32),
    );
    let sheen = (
        0.55 * w,
        -0.55 * h,
        0.55 * w,
        9.0f32,
        (235.0f32, 241.0f32, 255.0f32),
    );
    for y in 0..height {
        let t = y as f32 / h.max(1.0);
        let base = mix(BG_TOP, BG_BOTTOM, t);
        let (br, bg, bb) = (base >> 16 & 0xFF, base >> 8 & 0xFF, base & 0xFF);
        for x in 0..width {
            let (mut r, mut g, mut b) = (br as f32, bg as f32, bb as f32);
            for (cx, cy, radius, strength, tint) in [teal, violet, sheen] {
                let dx = x as f32 - cx;
                let dy = y as f32 - cy;
                let distance = (dx * dx + dy * dy).sqrt();
                if distance >= radius {
                    continue;
                }
                let falloff = 1.0 - distance / radius;
                let a = strength * falloff.powf(2.3);
                if a <= 0.01 {
                    continue;
                }
                r += (tint.0 - r) * a / 255.0;
                g += (tint.1 - g) * a / 255.0;
                b += (tint.2 - b) * a / 255.0;
            }
            let index = ((y as usize * width as usize) + x as usize) * 4;
            out[index] = b.clamp(0.0, 255.0) as u8;
            out[index + 1] = g.clamp(0.0, 255.0) as u8;
            out[index + 2] = r.clamp(0.0, 255.0) as u8;
            out[index + 3] = 255;
        }
    }
    out
}

// ------------------------------------------------------------------ titlebar

pub fn titlebar(g: &mut Renderer, st: &mut State, width: f32) {
    // Logo mark: accent gradient tile with a monogram.
    let logo = RectF::new(22.0, 11.0, 28.0, 28.0);
    g.fill_round_gradient(logo, 9.0, ACCENT, ACCENT_2);
    g.text(
        RectF::new(logo.x, logo.y - 0.5, logo.width, logo.height),
        "G",
        15.0,
        true,
        rgba(7, 14, 20, 255),
        Align::Center,
    );

    g.text(
        RectF::new(60.0, 11.0, 120.0, 28.0),
        "G-Master",
        15.0,
        true,
        TEXT,
        Align::Left,
    );
    let name_w = g.measure("G-Master", 15.0, true, super::gfx::Family::Ui);
    g.text(
        RectF::new(60.0 + name_w + 10.0, 11.0, 100.0, 28.0),
        "Workbench",
        11.0,
        false,
        FAINT,
        Align::Left,
    );

    // Live runtime pill, left of the window buttons.
    let running = st.runtime.running();
    let pill = RectF::new(width - 160.0 - 16.0 - 122.0, 12.0, 122.0, 24.0);
    g.fill_round(pill, 12.0, rgba(255, 255, 255, 6));
    g.stroke_round(pill, 12.0, 1.0, BORDER_SOFT);
    let pulse = 0.5 + 0.5 * (st.started.elapsed().as_secs_f32() * 3.0).sin();
    let dot = if running { GOOD } else { FAINT };
    g.fill_circle(pill.x + 15.0, pill.center().1, 3.0, alpha(dot, 220));
    if running {
        g.fill_circle(
            pill.x + 15.0,
            pill.center().1,
            3.0 + pulse * 2.6,
            alpha(GOOD, (60.0 * (1.0 - pulse)) as u8),
        );
    }
    g.text(
        RectF::new(pill.x + 26.0, pill.y, 90.0, pill.height),
        if running { "推流中" } else { "待机" },
        11.5,
        false,
        if running { TEXT } else { MUTED },
        Align::Left,
    );

    let btn_h = 30.0;
    let btn_w = 44.0;
    let y = (TITLEBAR_HEIGHT - btn_h) * 0.5;
    let close = RectF::new(width - 12.0 - btn_w, y, btn_w, btn_h);
    let maximize = RectF::new(close.x - 4.0 - btn_w, y, btn_w, btn_h);
    let minimize = RectF::new(maximize.x - 4.0 - btn_w, y, btn_w, btn_h);
    window_button(g, st, minimize, Hit::Minimize, WindowGlyph::Minimize);
    window_button(g, st, maximize, Hit::Maximize, WindowGlyph::Maximize);
    window_button(g, st, close, Hit::Close, WindowGlyph::Close);
    g.line(
        (0.0, TITLEBAR_HEIGHT),
        (width, TITLEBAR_HEIGHT),
        1.0,
        BORDER_SOFT,
    );
}

enum WindowGlyph {
    Minimize,
    Maximize,
    Close,
}

fn window_button(g: &mut Renderer, st: &mut State, rect: RectF, hit: Hit, glyph: WindowGlyph) {
    let hover = st.hover_of(hit);
    let active = st.pressed == Some(hit);
    let close = matches!(glyph, WindowGlyph::Close);
    if hover > 0.01 || active {
        let base = if close { DANGER } else { WHITE };
        let amount = if active { 0.24 } else { 0.10 * hover };
        g.fill_round(rect, 8.0, alpha(base, (255.0 * amount) as u8));
    }
    let color = if close && hover > 0.3 {
        WHITE
    } else {
        rgba(206, 214, 228, 235)
    };
    let (cx, cy) = rect.center();
    match glyph {
        WindowGlyph::Minimize => {
            g.line((cx - 5.5, cy + 0.5), (cx + 5.5, cy + 0.5), 1.2, color);
        }
        WindowGlyph::Maximize => {
            g.stroke_round(RectF::new(cx - 5.0, cy - 5.0, 10.0, 10.0), 1.6, 1.2, color);
        }
        WindowGlyph::Close => {
            g.line((cx - 5.0, cy - 5.0), (cx + 5.0, cy + 5.0), 1.2, color);
            g.line((cx + 5.0, cy - 5.0), (cx - 5.0, cy + 5.0), 1.2, color);
        }
    }
    st.register(rect, hit);
}

// ------------------------------------------------------------------ sidebar

pub fn sidebar(g: &mut Renderer, st: &mut State, height: f32) {
    g.fill_rect(
        RectF::new(
            0.0,
            TITLEBAR_HEIGHT,
            SIDEBAR_WIDTH,
            height - TITLEBAR_HEIGHT,
        ),
        rgba(0, 0, 0, 22),
    );
    g.line(
        (SIDEBAR_WIDTH, TITLEBAR_HEIGHT),
        (SIDEBAR_WIDTH, height),
        1.0,
        BORDER_SOFT,
    );

    g.text(
        RectF::new(26.0, TITLEBAR_HEIGHT + 24.0, 160.0, 16.0),
        "工作区",
        10.5,
        false,
        FAINT,
        Align::Left,
    );

    let items = [
        (Page::Overview, Icon::Overview, "概览"),
        (Page::Scenes, Icon::Scenes, "场景"),
        (Page::Devices, Icon::Devices, "设备"),
        (Page::Settings, Icon::Settings, "设置"),
    ];
    let mut y = TITLEBAR_HEIGHT + 50.0;
    for (page, icon, label) in items {
        nav_item(g, st, RectF::new(16.0, y, 200.0, 42.0), page, icon, label);
        y += 46.0;
    }

    // Runtime summary card doubles as a start/stop control.
    let panel = RectF::new(16.0, height - 16.0 - 96.0, 200.0, 96.0);
    card(g, panel, 14.0);
    let running = st.runtime.running();
    let hover = st.hover_of(Hit::Runtime);
    if hover > 0.01 {
        g.fill_round(panel, 14.0, alpha(WHITE, (5.0 * hover) as u8));
    }
    let pulse = 0.5 + 0.5 * (st.started.elapsed().as_secs_f32() * 3.0).sin();
    let dot = if running { GOOD } else { FAINT };
    g.fill_circle(panel.x + 21.0, panel.y + 24.0, 3.5, dot);
    g.fill_circle(
        panel.x + 21.0,
        panel.y + 24.0,
        3.5 + pulse * 3.0,
        alpha(dot, (40.0 * (1.0 - pulse)) as u8),
    );
    g.text(
        RectF::new(panel.x + 34.0, panel.y + 12.0, 150.0, 24.0),
        if running {
            "推流中"
        } else {
            "运行时待机"
        },
        12.5,
        true,
        TEXT,
        Align::Left,
    );
    g.text(
        RectF::new(panel.x + 20.0, panel.y + 42.0, 160.0, 18.0),
        &format!("{} fps · {}×{}", st.fps, st.panel.0, st.panel.1),
        10.5,
        false,
        MUTED,
        Align::Left,
    );
    g.line(
        (panel.x + 16.0, panel.y + 66.0),
        (panel.x + panel.width - 16.0, panel.y + 66.0),
        1.0,
        BORDER_SOFT,
    );
    g.text(
        RectF::new(panel.x + 20.0, panel.y + 70.0, 170.0, 18.0),
        if running {
            "点击停止"
        } else {
            "点击启动"
        },
        10.5,
        false,
        if running { GOOD } else { FAINT },
        Align::Left,
    );
    st.register(panel, Hit::Runtime);
}

fn nav_item(g: &mut Renderer, st: &mut State, rect: RectF, page: Page, icon: Icon, label: &str) {
    let active = st.page == page;
    let hover = st.hover_of(Hit::Nav(page));
    if active {
        g.fill_round(rect, 11.0, rgba(255, 255, 255, 10));
        g.fill_round(
            RectF::new(rect.x + 1.0, rect.y + 11.0, 3.0, 20.0),
            1.5,
            ACCENT,
        );
    } else if hover > 0.01 {
        g.fill_round(rect, 11.0, alpha(WHITE, (6.0 * hover) as u8));
    }
    let color = if active {
        ACCENT
    } else {
        super::gfx::mix(FAINT, TEXT, hover * 0.9)
    };
    g.icon(
        icon,
        RectF::new(rect.x + 16.0, rect.y + 12.0, 18.0, 18.0),
        color,
        1.5,
    );
    g.text(
        RectF::new(rect.x + 46.0, rect.y, 140.0, rect.height),
        label,
        13.0,
        active,
        if active { TEXT } else { MUTED },
        Align::Left,
    );
    if active {
        g.fill_circle(rect.right() - 16.0, rect.center().1, 2.5, ACCENT);
    }
    st.register(rect, Hit::Nav(page));
}

// ------------------------------------------------------------------ shared

/// A card surface with a hairline border and a one-pixel top sheen.
fn card(g: &mut Renderer, rect: RectF, radius: f32) {
    g.fill_round_gradient(rect, radius, SURFACE_TOP, SURFACE);
    g.stroke_round(rect, radius, 1.0, BORDER);
    g.line(
        (rect.x + radius, rect.y + 1.5),
        (rect.right() - radius, rect.y + 1.5),
        1.0,
        rgba(255, 255, 255, 10),
    );
}

fn primary_button(
    g: &mut Renderer,
    st: &mut State,
    rect: RectF,
    hit: Hit,
    label: &str,
    icon: Icon,
    running: bool,
) {
    let hover = st.hover_of(hit);
    let pressed = st.pressed == Some(hit);
    let top = if running {
        rgba(255, 143, 143, 255)
    } else {
        ACCENT
    };
    let bottom = if running { DANGER } else { ACCENT_2 };
    if hover > 0.01 {
        g.glow(
            (rect.center().0, rect.center().1 + 4.0),
            rect.width * 0.62,
            alpha(
                if running { DANGER } else { ACCENT_2 },
                (34.0 * hover) as u8,
            ),
        );
    }
    let shrink = if pressed { 1.0 } else { 0.0 };
    let body = rect.inset(shrink);
    g.fill_round_gradient(body, 11.0, top, bottom);
    g.fill_round(body, 11.0, alpha(WHITE, (16.0 * hover) as u8));
    let ink = if running { WHITE } else { INK };
    let icon_rect = RectF::new(body.x + 16.0, body.center().1 - 8.0, 16.0, 16.0);
    g.icon(icon, icon_rect, ink, 1.7);
    g.text(
        RectF::new(body.x + 38.0, body.y, body.width - 48.0, body.height),
        label,
        12.5,
        true,
        ink,
        Align::Left,
    );
    st.register(rect, hit);
}

fn ghost_button(
    g: &mut Renderer,
    st: &mut State,
    rect: RectF,
    hit: Hit,
    label: &str,
    icon: Option<Icon>,
) {
    let hover = st.hover_of(hit);
    g.fill_round(rect, 10.0, alpha(WHITE, (5.0 + 7.0 * hover) as u8));
    g.stroke_round(rect, 10.0, 1.0, alpha(WHITE, (14.0 + 10.0 * hover) as u8));
    let color = super::gfx::mix(MUTED, TEXT, hover);
    let mut x = rect.x + 15.0;
    if let Some(icon) = icon {
        g.icon(
            icon,
            RectF::new(x, rect.center().1 - 7.5, 15.0, 15.0),
            color,
            1.5,
        );
        x += 21.0;
    }
    g.text(
        RectF::new(x, rect.y, rect.right() - x - 12.0, rect.height),
        label,
        11.5,
        false,
        color,
        Align::Left,
    );
    st.register(rect, hit);
}

fn chip(g: &mut Renderer, rect: RectF, text: &str, color: u32) {
    g.fill_round(rect, rect.height * 0.5, alpha(color, 22));
    g.stroke_round(rect, rect.height * 0.5, 1.0, alpha(color, 60));
    g.text(rect, text, 9.5, true, color, Align::Center);
}

fn live_dot(g: &mut Renderer, x: f32, y: f32, color: u32, time: f32) {
    let pulse = 0.5 + 0.5 * (time * 2.6).sin();
    g.fill_circle(x, y, 3.0, color);
    g.fill_circle(
        x,
        y,
        3.0 + pulse * 4.0,
        alpha(color, (46.0 * (1.0 - pulse)) as u8),
    );
}

// ------------------------------------------------------------------ overview

pub fn overview(g: &mut Renderer, st: &mut State, area: RectF) {
    let x = area.x + 32.0;
    let right = area.right() - 32.0;
    let width = right - x;
    let header_y = area.y + 22.0;

    g.text(
        RectF::new(x, header_y, 480.0, 36.0),
        "概览",
        25.0,
        true,
        TEXT,
        Align::Left,
    );
    g.text(
        RectF::new(x, header_y + 36.0, 560.0, 20.0),
        "面板预览、系统指标与运行时状态，一屏掌握",
        11.5,
        false,
        MUTED,
        Align::Left,
    );

    let running = st.runtime.running();
    primary_button(
        g,
        st,
        RectF::new(right - 132.0, header_y + 2.0, 132.0, 40.0),
        Hit::Runtime,
        if running {
            "停止推流"
        } else {
            "启动推流"
        },
        if running { Icon::Stop } else { Icon::Play },
        running,
    );
    ghost_button(
        g,
        st,
        RectF::new(right - 132.0 - 10.0 - 92.0, header_y + 2.0, 92.0, 40.0),
        Hit::Refresh,
        "刷新",
        Some(Icon::Refresh),
    );

    let top = header_y + 74.0;
    let hero_h = 470.0;
    let gap = 18.0;
    let preview_w = (width * 0.615).clamp(420.0, 760.0);
    let preview = RectF::new(x, top, preview_w, hero_h);
    let side_w = width - preview_w - gap;
    preview_card(g, st, preview);
    metrics_card(g, st, RectF::new(preview.right() + gap, top, side_w, 252.0));
    config_card(
        g,
        st,
        RectF::new(
            preview.right() + gap,
            top + 252.0 + gap,
            side_w,
            hero_h - 252.0 - gap,
        ),
    );

    let bottom_y = top + hero_h + gap;
    let bottom_h = (area.bottom() - 26.0 - bottom_y).max(120.0);
    let stat_w = (width - 2.0 * gap) / 3.0;
    let driver_hint = if st.driver_names.is_empty() {
        "未安装驱动".to_string()
    } else {
        st.driver_names.join(" · ")
    };
    let device_value = if st.scanning && st.devices.is_empty() {
        "…".to_string()
    } else {
        st.devices.len().to_string()
    };
    let claimed = st.devices.iter().filter(|row| row.driver.is_some()).count();
    let driver_rows = [
        ("已注册", format!("{} 个", st.driver_names.len())),
        ("来源", "plugins/".to_string()),
    ];
    let device_rows = [
        ("已认领", format!("{claimed} 台")),
        (
            "枚举",
            if st.scanning { "扫描中" } else { "就绪" }.to_string(),
        ),
    ];
    let runtime_rows = [
        ("场景", st.scene_label(&st.scene)),
        ("帧率", format!("{} fps", st.fps)),
    ];
    stat_card(
        g,
        st,
        RectF::new(x, bottom_y, stat_w, bottom_h),
        Icon::Devices,
        "驱动插件",
        &st.driver_names.len().to_string(),
        &driver_hint,
        ACCENT,
        &driver_rows,
    );
    stat_card(
        g,
        st,
        RectF::new(x + stat_w + gap, bottom_y, stat_w, bottom_h),
        Icon::Screen,
        "USB 显示设备",
        &device_value,
        if st.scanning {
            "正在扫描"
        } else if st.device_error.is_some() {
            "枚举失败"
        } else {
            "已枚举"
        },
        ACCENT_2,
        &device_rows,
    );
    let uptime = st
        .runtime
        .started
        .map(|start| format_duration(start.elapsed().as_secs()))
        .unwrap_or_else(|| "—".to_string());
    stat_card(
        g,
        st,
        RectF::new(x + (stat_w + gap) * 2.0, bottom_y, stat_w, bottom_h),
        Icon::Clock,
        "运行时",
        if running { "运行中" } else { "待机" },
        &uptime,
        if running { GOOD } else { FAINT },
        &runtime_rows,
    );
}

fn preview_card(g: &mut Renderer, st: &State, rect: RectF) {
    card(g, rect, 20.0);
    let pad = 20.0;
    g.text(
        RectF::new(rect.x + pad, rect.y + 16.0, 200.0, 22.0),
        "面板预览",
        13.0,
        true,
        TEXT,
        Align::Left,
    );
    let running = st.runtime.running();
    live_dot(
        g,
        rect.x + pad + 78.0,
        rect.y + 27.0,
        if running { GOOD } else { FAINT },
        st.started.elapsed().as_secs_f32(),
    );
    chip(
        g,
        RectF::new(rect.right() - pad - 66.0, rect.y + 15.0, 66.0, 20.0),
        if running { "LIVE" } else { "PREVIEW" },
        if running { GOOD } else { FAINT },
    );

    let footer = 52.0;
    let image_area = RectF::new(
        rect.x + pad,
        rect.y + 50.0,
        rect.width - pad * 2.0,
        rect.height - 50.0 - footer - 8.0,
    );
    let panel_w = st.panel.0.max(1) as f32;
    let panel_h = st.panel.1.max(1) as f32;
    let scale = (image_area.width / panel_w).min(image_area.height / panel_h);
    let iw = panel_w * scale;
    let ih = panel_h * scale;
    let image = RectF::new(
        image_area.center().0 - iw * 0.5,
        image_area.center().1 - ih * 0.5,
        iw,
        ih,
    );

    g.glow(
        (image.center().0, image.center().1 + 10.0),
        image.width.max(image.height) * 0.62,
        rgba(0, 0, 0, 90),
    );
    if let Some(preview) = st.preview.image.as_ref() {
        g.clip_round(image, 12.0);
        g.image(preview, image);
        g.clip_reset();
    } else {
        g.fill_round(image, 12.0, rgba(255, 255, 255, 5));
    }
    g.stroke_round(image, 12.0, 1.0, alpha(WHITE, 22));

    let footer_rect = RectF::new(
        rect.x + pad,
        rect.bottom() - footer + 4.0,
        rect.width - pad * 2.0,
        footer - 8.0,
    );
    g.text(
        RectF::new(footer_rect.x, footer_rect.y, 220.0, 20.0),
        &st.scene_label(&st.scene),
        13.0,
        true,
        TEXT,
        Align::Left,
    );
    g.mono(
        RectF::new(footer_rect.x, footer_rect.y + 22.0, 220.0, 18.0),
        &format!("{} × {} · {} 场景", st.panel.0, st.panel.1, st.scene),
        10.0,
        FAINT,
        Align::Left,
    );
    chip(
        g,
        RectF::new(footer_rect.right() - 74.0, footer_rect.y + 8.0, 74.0, 24.0),
        &format!("{} fps", st.fps),
        ACCENT,
    );
}

fn metrics_card(g: &mut Renderer, st: &State, rect: RectF) {
    card(g, rect, 18.0);
    let pad = 20.0;
    g.text(
        RectF::new(rect.x + pad, rect.y + 16.0, 180.0, 20.0),
        "实时指标",
        13.0,
        true,
        TEXT,
        Align::Left,
    );
    chip(
        g,
        RectF::new(rect.right() - pad - 46.0, rect.y + 15.0, 46.0, 19.0),
        if st.demo { "DEMO" } else { "1s" },
        if st.demo { WARN } else { FAINT },
    );

    let cpu = st.sample.cpu_percent.clamp(0.0, 100.0);
    g.number(
        RectF::new(rect.x + pad, rect.y + 46.0, 130.0, 44.0),
        &format!("{cpu:.0}"),
        34.0,
        true,
        TEXT,
        Align::Left,
    );
    let number_w = g.measure(
        &format!("{cpu:.0}"),
        34.0,
        true,
        super::gfx::Family::Display,
    );
    g.text(
        RectF::new(rect.x + pad + number_w + 4.0, rect.y + 58.0, 30.0, 20.0),
        "%",
        13.0,
        false,
        MUTED,
        Align::Left,
    );
    g.text(
        RectF::new(rect.x + pad, rect.y + 92.0, 120.0, 18.0),
        "CPU 占用",
        10.5,
        false,
        MUTED,
        Align::Left,
    );

    // Sparkline of the provider's CPU history in the free top-right corner.
    let spark = RectF::new(
        rect.x + 150.0,
        rect.y + 48.0,
        rect.width - 150.0 - pad,
        54.0,
    );
    sparkline(g, spark, &st.sample.cpu_history, ACCENT);

    let divider_y = rect.y + 120.0;
    g.line(
        (rect.x + pad, divider_y),
        (rect.right() - pad, divider_y),
        1.0,
        BORDER_SOFT,
    );

    let rows = [
        (
            Icon::Gpu,
            "GPU",
            format!("{:.0}%", st.sample.gpu_percent),
            format!("{:.0}°C", st.sample.gpu_temp_c),
            ACCENT_2,
        ),
        (
            Icon::Memory,
            "内存",
            format!("{:.1} GiB", st.sample.mem_used_gib),
            format!("{:.0}%", st.sample.mem_fraction() * 100.0),
            rgba(122, 162, 255, 255),
        ),
        (
            Icon::Net,
            "网络",
            format!("↓ {:.1}", st.sample.net_down_mbps),
            format!("↑ {:.1} MB/s", st.sample.net_up_mbps),
            WARN,
        ),
    ];
    let mut y = divider_y + 12.0;
    for (icon, label, value, hint, color) in rows {
        let row = RectF::new(rect.x + pad, y, rect.width - pad * 2.0, 28.0);
        g.icon(
            icon,
            RectF::new(row.x, row.center().1 - 7.0, 14.0, 14.0),
            color,
            1.4,
        );
        g.text(
            RectF::new(row.x + 24.0, row.y, 90.0, row.height),
            label,
            11.5,
            false,
            MUTED,
            Align::Left,
        );
        g.text(
            RectF::new(row.x + 90.0, row.y, row.width - 90.0 - 92.0, row.height),
            &value,
            11.5,
            true,
            TEXT,
            Align::Left,
        );
        g.mono(
            RectF::new(row.right() - 92.0, row.y, 92.0, row.height),
            &hint,
            10.0,
            FAINT,
            Align::Right,
        );
        y += 30.0;
    }
}

fn sparkline(g: &mut Renderer, rect: RectF, series: &[f32], color: u32) {
    if series.len() < 2 {
        return;
    }
    let max = series.iter().cloned().fold(1.0f32, f32::max);
    let step = rect.width / (series.len() - 1) as f32;
    let mut points = Vec::with_capacity(series.len());
    for (index, value) in series.iter().enumerate() {
        let x = rect.x + step * index as f32;
        let y = rect.bottom() - (value / max).clamp(0.0, 1.0) * rect.height;
        points.push((x, y));
    }
    for pair in points.windows(2) {
        g.line(pair[0], pair[1], 1.6, alpha(color, 200));
    }
    // Endpoint marker shows "now".
    if let Some(last) = points.last() {
        g.fill_circle(last.0, last.1, 2.4, color);
        g.fill_circle(last.0, last.1, 5.0, alpha(color, 40));
    }
}

fn config_card(g: &mut Renderer, st: &mut State, rect: RectF) {
    card(g, rect, 18.0);
    let pad = 20.0;
    g.text(
        RectF::new(rect.x + pad, rect.y + 14.0, 200.0, 20.0),
        "当前场景",
        12.0,
        true,
        TEXT,
        Align::Left,
    );
    g.text(
        RectF::new(rect.x + pad, rect.y + 40.0, rect.width - pad * 2.0, 26.0),
        &st.scene_label(&st.scene),
        17.0,
        true,
        TEXT,
        Align::Left,
    );
    g.mono(
        RectF::new(rect.x + pad, rect.y + 66.0, rect.width - pad * 2.0, 18.0),
        &format!(
            "{} · {} · {}×{}",
            st.scene, st.theme_name, st.panel.0, st.panel.1
        ),
        9.5,
        FAINT,
        Align::Left,
    );
    let rows = [
        ("主题", st.theme_name.clone()),
        ("分辨率", format!("{}×{}", st.panel.0, st.panel.1)),
        ("帧率", format!("{} fps", st.fps)),
    ];
    let mut y = rect.y + 96.0;
    for (key, value) in rows {
        g.text(
            RectF::new(rect.x + pad, y, 80.0, 18.0),
            key,
            10.0,
            false,
            FAINT,
            Align::Left,
        );
        g.mono(
            RectF::new(rect.x + pad + 80.0, y, rect.width - pad * 2.0 - 80.0, 18.0),
            &value,
            9.5,
            MUTED,
            Align::Right,
        );
        y += 22.0;
    }
    let browse = RectF::new(rect.x + pad, rect.bottom() - 38.0, 104.0, 26.0);
    ghost_button(g, st, browse, Hit::Nav(Page::Scenes), "浏览场景", None);
}

#[allow(clippy::too_many_arguments)]
fn stat_card(
    g: &mut Renderer,
    _st: &State,
    rect: RectF,
    icon: Icon,
    label: &str,
    value: &str,
    hint: &str,
    color: u32,
    rows: &[(&'static str, String)],
) {
    card(g, rect, 18.0);
    let pad = 18.0;
    g.fill_round(
        RectF::new(rect.x + pad, rect.y + pad, 32.0, 32.0),
        9.0,
        alpha(color, 22),
    );
    g.icon(
        icon,
        RectF::new(rect.x + pad + 8.0, rect.y + pad + 8.0, 16.0, 16.0),
        color,
        1.5,
    );
    g.text(
        RectF::new(
            rect.x + pad + 44.0,
            rect.y + pad + 4.0,
            rect.width - 70.0,
            24.0,
        ),
        label,
        11.5,
        false,
        MUTED,
        Align::Left,
    );
    g.number(
        RectF::new(
            rect.x + pad,
            rect.y + pad + 46.0,
            rect.width - pad * 2.0,
            40.0,
        ),
        value,
        26.0,
        true,
        TEXT,
        Align::Left,
    );
    g.text(
        RectF::new(
            rect.x + pad,
            rect.y + pad + 84.0,
            rect.width - pad * 2.0,
            18.0,
        ),
        hint,
        10.0,
        false,
        FAINT,
        Align::Left,
    );
    let divider = rect.y + pad + 112.0;
    if divider + 40.0 < rect.bottom() - 10.0 {
        g.line(
            (rect.x + pad, divider),
            (rect.right() - pad, divider),
            1.0,
            BORDER_SOFT,
        );
        let mut y = divider + 10.0;
        for (key, value) in rows {
            g.text(
                RectF::new(rect.x + pad, y, 90.0, 18.0),
                key,
                10.0,
                false,
                FAINT,
                Align::Left,
            );
            g.mono(
                RectF::new(rect.x + pad + 86.0, y, rect.width - pad * 2.0 - 86.0, 18.0),
                value,
                9.5,
                MUTED,
                Align::Right,
            );
            y += 22.0;
        }
    }
}

// ------------------------------------------------------------------ scenes

pub fn scenes(g: &mut Renderer, st: &mut State, area: RectF) {
    let x = area.x + 32.0;
    let right = area.right() - 32.0;
    let width = right - x;
    let header_y = area.y + 22.0;
    g.text(
        RectF::new(x, header_y, 400.0, 36.0),
        "场景库",
        25.0,
        true,
        TEXT,
        Align::Left,
    );
    g.text(
        RectF::new(x, header_y + 36.0, 620.0, 20.0),
        "选择一个场景渲染到面板；缩略图由同一渲染引擎实时生成",
        11.5,
        false,
        MUTED,
        Align::Left,
    );

    // Theme switcher in the header.
    let chip_y = header_y + 4.0;
    let midnight = RectF::new(right - 92.0, chip_y, 92.0, 32.0);
    let dark = RectF::new(midnight.x - 8.0 - 76.0, chip_y, 76.0, 32.0);
    theme_chip(g, st, dark, 0, "Dark", "dark");
    theme_chip(g, st, midnight, 1, "Midnight", "midnight");
    g.text(
        RectF::new(x, header_y + 66.0, 500.0, 18.0),
        &format!(
            "面板 {}×{} · {} fps · 共 {} 个场景",
            st.panel.0,
            st.panel.1,
            st.fps,
            st.scenes.len()
        ),
        10.0,
        false,
        FAINT,
        Align::Left,
    );

    let grid_top = header_y + 92.0;
    let gap = 20.0;
    let cols = 3.0;
    let cell_w = (width - gap * (cols - 1.0)) / cols;
    let rows = 2.0;
    let cell_h = (area.bottom() - 28.0 - grid_top - gap * (rows - 1.0)) / rows;
    let aspect = st.panel.0.max(1) as f32 / st.panel.1.max(1) as f32;
    let footer = 74.0;
    let thumb_h = (cell_h - footer).max(90.0);
    let thumb_w = (thumb_h * aspect).min(cell_w - 24.0);
    let thumb_h = thumb_w / aspect;

    st.ensure_thumbs();
    for index in 0..st.scenes.len().min(6) {
        let col = index % 3;
        let row = index / 3;
        let cell = RectF::new(
            x + col as f32 * (cell_w + gap),
            grid_top + row as f32 * (cell_h + gap),
            cell_w,
            cell_h,
        );
        scene_card(g, st, cell, index, thumb_w, thumb_h);
    }
    if st.scenes.len() > 6 {
        g.text(
            RectF::new(x, area.bottom() - 24.0, width, 18.0),
            &format!("另有 {} 个插件场景未显示", st.scenes.len() - 6),
            10.0,
            false,
            FAINT,
            Align::Left,
        );
    }
}

fn theme_chip(g: &mut Renderer, st: &mut State, rect: RectF, index: usize, label: &str, id: &str) {
    let active = st.theme_name == id;
    let hover = st.hover_of(Hit::Theme(index));
    let fill = if active {
        alpha(ACCENT, 26)
    } else {
        alpha(WHITE, (4.0 + 6.0 * hover) as u8)
    };
    g.fill_round(rect, 9.0, fill);
    g.stroke_round(
        rect,
        9.0,
        1.0,
        if active { alpha(ACCENT, 120) } else { BORDER },
    );
    if active {
        g.fill_circle(rect.x + 14.0, rect.center().1, 3.0, ACCENT);
    }
    g.text(
        RectF::new(
            rect.x + if active { 24.0 } else { 14.0 },
            rect.y,
            rect.width - 20.0,
            rect.height,
        ),
        label,
        11.0,
        active,
        if active { ACCENT } else { MUTED },
        Align::Left,
    );
    st.register(rect, Hit::Theme(index));
}

fn scene_card(
    g: &mut Renderer,
    st: &mut State,
    cell: RectF,
    index: usize,
    thumb_w: f32,
    thumb_h: f32,
) {
    let selected = st.scene_index() == index;
    let hover = st.hover_of(Hit::Scene(index));
    let lift = if selected { 0.0 } else { 1.0 };
    let body = RectF::new(
        cell.x,
        cell.y + (cell.height - (thumb_h + 74.0)) * 0.5 + lift,
        cell.width,
        thumb_h + 74.0,
    );
    g.glow(
        (body.center().0, body.center().1 + 8.0),
        body.width * 0.55,
        rgba(0, 0, 0, if selected { 70 } else { 45 }),
    );
    card(g, body, 18.0);
    if selected {
        g.stroke_round(body.inset(-0.5), 18.5, 1.6, alpha(ACCENT, 190));
        g.glow(
            (body.center().0, body.center().1 + 10.0),
            body.width * 0.55,
            rgba(92, 225, 214, 18),
        );
    }
    let image = RectF::new(
        body.center().0 - thumb_w * 0.5,
        body.y + 16.0,
        thumb_w,
        thumb_h,
    );
    g.clip_round(image, 12.0);
    if let Some(thumb) = st.thumbs.get(index).and_then(Option::as_ref) {
        g.image(thumb, image);
    } else {
        g.fill_round(image, 12.0, rgba(255, 255, 255, 5));
    }
    g.clip_reset();
    g.stroke_round(image, 12.0, 1.0, alpha(WHITE, 18));

    let name = st.scenes.get(index).cloned().unwrap_or_default();
    g.text(
        RectF::new(
            body.x + 16.0,
            image.bottom() + 12.0,
            body.width - 60.0,
            22.0,
        ),
        &st.scene_label(&name),
        12.5,
        true,
        if selected { TEXT } else { MUTED },
        Align::Left,
    );
    g.mono(
        RectF::new(
            body.x + 16.0,
            image.bottom() + 32.0,
            body.width - 60.0,
            16.0,
        ),
        &name,
        9.5,
        FAINT,
        Align::Left,
    );
    if selected {
        g.fill_circle(
            body.right() - 24.0,
            image.bottom() + 24.0,
            9.0,
            alpha(ACCENT, 28),
        );
        g.icon(
            Icon::Check,
            RectF::new(body.right() - 31.0, image.bottom() + 17.0, 14.0, 14.0),
            ACCENT,
            1.6,
        );
    } else if hover > 0.01 {
        g.text(
            RectF::new(body.right() - 64.0, image.bottom() + 14.0, 48.0, 20.0),
            "应用",
            10.0,
            false,
            alpha(ACCENT, (160.0 * hover) as u8),
            Align::Right,
        );
    }
    st.register(body, Hit::Scene(index));
}

// ------------------------------------------------------------------ devices

pub fn devices(g: &mut Renderer, st: &mut State, area: RectF) {
    let x = area.x + 32.0;
    let right = area.right() - 32.0;
    let width = right - x;
    let header_y = area.y + 22.0;
    g.text(
        RectF::new(x, header_y, 400.0, 36.0),
        "设备",
        25.0,
        true,
        TEXT,
        Align::Left,
    );
    g.text(
        RectF::new(x, header_y + 36.0, 640.0, 20.0),
        "USB 枚举结果与驱动认领情况；宿主不认识具体型号，认领完全来自插件清单",
        11.5,
        false,
        MUTED,
        Align::Left,
    );
    ghost_button(
        g,
        st,
        RectF::new(right - 104.0, header_y + 2.0, 104.0, 38.0),
        Hit::Refresh,
        if st.scanning {
            "扫描中"
        } else {
            "重新扫描"
        },
        Some(Icon::Refresh),
    );

    let list = RectF::new(x, header_y + 76.0, width, 384.0);
    card(g, list, 18.0);
    let pad = 20.0;
    let header_row = RectF::new(list.x + pad, list.y + 16.0, list.width - pad * 2.0, 22.0);
    g.text(
        RectF::new(header_row.x, header_row.y, 320.0, header_row.height),
        "设备",
        9.5,
        true,
        FAINT,
        Align::Left,
    );
    g.text(
        RectF::new(
            header_row.x + header_row.width - 330.0,
            header_row.y,
            96.0,
            header_row.height,
        ),
        "标识",
        9.5,
        true,
        FAINT,
        Align::Left,
    );
    g.text(
        RectF::new(
            header_row.x + header_row.width - 214.0,
            header_row.y,
            130.0,
            header_row.height,
        ),
        "驱动",
        9.5,
        true,
        FAINT,
        Align::Left,
    );
    g.text(
        RectF::new(
            header_row.x + header_row.width - 84.0,
            header_row.y,
            84.0,
            header_row.height,
        ),
        "速率",
        9.5,
        true,
        FAINT,
        Align::Right,
    );
    g.line(
        (list.x + pad, list.y + 44.0),
        (list.right() - pad, list.y + 44.0),
        1.0,
        BORDER_SOFT,
    );

    if st.devices.is_empty() {
        let empty = RectF::new(list.x + pad, list.y + 64.0, list.width - pad * 2.0, 250.0);
        g.icon(
            Icon::Devices,
            RectF::new(empty.center().0 - 18.0, empty.y + 34.0, 36.0, 36.0),
            alpha(FAINT, 160),
            1.5,
        );
        g.text(
            RectF::new(empty.x, empty.y + 86.0, empty.width, 24.0),
            if st.scanning {
                "正在枚举 USB 设备…"
            } else if st.device_error.is_some() {
                "USB 枚举失败"
            } else {
                "没有发现可用的 USB 设备"
            },
            12.5,
            false,
            MUTED,
            Align::Center,
        );
        if let Some(error) = st.device_error.as_ref() {
            g.mono(
                RectF::new(empty.x + 40.0, empty.y + 112.0, empty.width - 80.0, 40.0),
                error,
                9.5,
                FAINT,
                Align::Center,
            );
        } else {
            g.text(
                RectF::new(empty.x, empty.y + 110.0, empty.width, 20.0),
                "插入设备后点击右上角重新扫描",
                10.5,
                false,
                FAINT,
                Align::Center,
            );
        }
    } else {
        let mut y = list.y + 52.0;
        for row in st.devices.iter().take(7) {
            device_row(
                g,
                &list,
                RectF::new(list.x + pad, y, list.width - pad * 2.0, 42.0),
                row,
            );
            y += 42.0;
        }
        if st.devices.len() > 7 {
            g.text(
                RectF::new(list.x + pad, y + 2.0, list.width - pad * 2.0, 20.0),
                &format!("另有 {} 台设备未显示", st.devices.len() - 7),
                10.0,
                false,
                FAINT,
                Align::Left,
            );
        }
    }

    // Runtime console.
    let log = RectF::new(
        x,
        list.bottom() + 18.0,
        width,
        (area.bottom() - 26.0 - list.bottom() - 18.0).max(120.0),
    );
    card(g, log, 18.0);
    let running = st.runtime.running();
    g.text(
        RectF::new(log.x + pad, log.y + 14.0, 200.0, 22.0),
        "运行时日志",
        12.5,
        true,
        TEXT,
        Align::Left,
    );
    live_dot(
        g,
        log.x + pad + 74.0,
        log.y + 25.0,
        if running { GOOD } else { FAINT },
        st.started.elapsed().as_secs_f32(),
    );
    let lines = st.runtime.lines();
    let status = if running {
        "sidecar 推流中"
    } else if st.runtime.last_error.is_some() || !lines.is_empty() {
        "已停止"
    } else {
        "未启动"
    };
    g.mono(
        RectF::new(log.right() - pad - 160.0, log.y + 16.0, 160.0, 18.0),
        status,
        9.5,
        if running { GOOD } else { FAINT },
        Align::Right,
    );
    g.line(
        (log.x + pad, log.y + 44.0),
        (log.right() - pad, log.y + 44.0),
        1.0,
        BORDER_SOFT,
    );
    if lines.is_empty() {
        g.text(
            RectF::new(log.x + pad, log.y + 60.0, log.width - pad * 2.0, 20.0),
            "启动推流后，sidecar 的 stdout / stderr 会出现在这里",
            10.5,
            false,
            FAINT,
            Align::Left,
        );
    } else {
        let visible = (log.height as usize - 58) / 18;
        let start = lines.len().saturating_sub(visible.max(1));
        let mut y = log.y + 56.0;
        for line in &lines[start..] {
            g.mono(
                RectF::new(log.x + pad, y, log.width - pad * 2.0, 17.0),
                line,
                9.5,
                if line.starts_with('!') { WARN } else { MUTED },
                Align::Left,
            );
            y += 18.0;
        }
    }
}

fn device_row(g: &mut Renderer, list: &RectF, rect: RectF, row: &super::DeviceRow) {
    g.line(
        (list.x + 20.0, rect.bottom()),
        (list.right() - 20.0, rect.bottom()),
        1.0,
        rgba(255, 255, 255, 5),
    );
    let claimed = row.driver.is_some();
    g.fill_circle(
        rect.x + 5.0,
        rect.center().1,
        3.0,
        if claimed { GOOD } else { FAINT },
    );
    g.text(
        RectF::new(rect.x + 18.0, rect.y + 2.0, 260.0, 20.0),
        &row.name,
        12.0,
        true,
        TEXT,
        Align::Left,
    );
    g.mono(
        RectF::new(rect.x + 18.0, rect.y + 22.0, 260.0, 15.0),
        &row.serial,
        8.5,
        FAINT,
        Align::Left,
    );
    g.mono(
        RectF::new(rect.x + rect.width - 330.0, rect.y, 96.0, rect.height),
        format!("{:04X}:{:04X}", row.vid, row.pid).as_str(),
        10.0,
        MUTED,
        Align::Left,
    );
    if let Some(driver) = row.driver.as_ref() {
        chip(
            g,
            RectF::new(
                rect.x + rect.width - 214.0,
                rect.center().1 - 10.0,
                20.0 + driver.len() as f32 * 6.0,
                20.0,
            ),
            &format!("● {driver}"),
            GOOD,
        );
    } else {
        g.text(
            RectF::new(rect.x + rect.width - 214.0, rect.y, 120.0, rect.height),
            "未认领",
            10.0,
            false,
            FAINT,
            Align::Left,
        );
    }
    g.mono(
        RectF::new(rect.right() - 84.0, rect.y, 84.0, rect.height),
        &row.speed,
        9.5,
        FAINT,
        Align::Right,
    );
}

// ------------------------------------------------------------------ settings

pub fn settings(g: &mut Renderer, st: &mut State, area: RectF) {
    let x = area.x + 32.0;
    let right = area.right() - 32.0;
    let width = right - x;
    let header_y = area.y + 22.0;
    g.text(
        RectF::new(x, header_y, 400.0, 36.0),
        "设置",
        25.0,
        true,
        TEXT,
        Align::Left,
    );
    g.text(
        RectF::new(x, header_y + 36.0, 620.0, 20.0),
        "启动行为、数据源与配置位置",
        11.5,
        false,
        MUTED,
        Align::Left,
    );

    let top = header_y + 76.0;
    let left_w = (width * 0.56).max(420.0);
    let left = RectF::new(x, top, left_w, 560.0);
    card(g, left, 18.0);
    g.text(
        RectF::new(left.x + 22.0, left.y + 18.0, 240.0, 22.0),
        "常规",
        12.5,
        true,
        TEXT,
        Align::Left,
    );

    let mut y = left.y + 56.0;
    setting_toggle(
        g,
        st,
        RectF::new(left.x + 22.0, y, left.width - 44.0, 56.0),
        Icon::Power,
        "登录时自动启动运行时",
        "写入计划任务，登录后自动推流",
        st.autostart,
        Hit::Autostart,
    );
    y += 70.0;
    setting_info(
        g,
        RectF::new(left.x + 22.0, y, left.width - 44.0, 54.0),
        Icon::Cpu,
        "指标来源",
        if st.demo {
            "演示数据（未检测到平台采集器）"
        } else {
            "Windows 真实系统指标（PDH / WMI）"
        },
    );
    y += 66.0;
    setting_info(
        g,
        RectF::new(left.x + 22.0, y, left.width - 44.0, 54.0),
        Icon::Screen,
        "面板画布",
        &format!(
            "{}×{} · {} fps · JPEG 质量 {}",
            st.panel.0, st.panel.1, st.fps, st.quality
        ),
    );
    y += 66.0;
    let config = st
        .config_path
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "默认配置（首次运行自动生成）".into());
    setting_info(
        g,
        RectF::new(left.x + 22.0, y, left.width - 44.0, 54.0),
        Icon::Info,
        "配置文件",
        &config,
    );
    y += 62.0;
    g.text(
        RectF::new(left.x + 22.0, y + 2.0, 120.0, 20.0),
        "面板主题",
        12.0,
        true,
        TEXT,
        Align::Left,
    );
    let dark = RectF::new(left.x + 142.0, y - 3.0, 76.0, 30.0);
    theme_chip(g, st, dark, 0, "Dark", "dark");
    theme_chip(
        g,
        st,
        RectF::new(dark.right() + 8.0, y - 3.0, 92.0, 30.0),
        1,
        "Midnight",
        "midnight",
    );
    y += 44.0;
    setting_info(
        g,
        RectF::new(left.x + 22.0, y, left.width - 44.0, 54.0),
        Icon::Devices,
        "USB 后端",
        "nusb · WinUSB（不依赖 libusb DLL）",
    );
    y += 66.0;
    ghost_button(
        g,
        st,
        RectF::new(left.x + 22.0, y, 124.0, 30.0),
        Hit::OpenConfig,
        "打开配置目录",
        Some(Icon::Info),
    );
    g.text(
        RectF::new(left.x + 22.0, left.bottom() - 34.0, left.width - 44.0, 18.0),
        "修改配置后重新启动 cooler 生效",
        9.5,
        false,
        FAINT,
        Align::Left,
    );

    let right_w = width - left_w - 18.0;
    let about = RectF::new(left.right() + 18.0, top, right_w, 560.0);
    card(g, about, 18.0);
    let pad = 22.0;
    g.fill_round_gradient(
        RectF::new(about.x + pad, about.y + pad, 36.0, 36.0),
        11.0,
        ACCENT,
        ACCENT_2,
    );
    g.text(
        RectF::new(about.x + pad, about.y + pad - 1.0, 36.0, 36.0),
        "G",
        18.0,
        true,
        INK,
        Align::Center,
    );
    g.text(
        RectF::new(
            about.x + pad + 48.0,
            about.y + pad + 1.0,
            about.width - pad * 2.0 - 48.0,
            24.0,
        ),
        "G-Master",
        15.0,
        true,
        TEXT,
        Align::Left,
    );
    g.mono(
        RectF::new(
            about.x + pad + 48.0,
            about.y + pad + 22.0,
            about.width - pad * 2.0 - 48.0,
            18.0,
        ),
        &format!("workbench v{} · native", env!("CARGO_PKG_VERSION")),
        9.5,
        FAINT,
        Align::Left,
    );
    g.text(
        RectF::new(about.x + pad, about.y + 78.0, about.width - pad * 2.0, 22.0),
        "通用 USB 显示设备运行时：设备由 sidecar 插件驱动，",
        11.0,
        false,
        MUTED,
        Align::Left,
    );
    g.text(
        RectF::new(about.x + pad, about.y + 98.0, about.width - pad * 2.0, 22.0),
        "宿主不内置任何型号知识。桌面窗口用 Win32 + GDI+ 绘制，",
        11.0,
        false,
        MUTED,
        Align::Left,
    );
    g.text(
        RectF::new(
            about.x + pad,
            about.y + 118.0,
            about.width - pad * 2.0,
            22.0,
        ),
        "不依赖浏览器或 WebView。",
        11.0,
        false,
        MUTED,
        Align::Left,
    );
    let shortcuts = [
        ("1 – 6", "切换场景"),
        ("空格", "启动 / 停止推流"),
        ("Tab", "切换页面"),
        ("F5", "重新扫描设备"),
    ];
    let mut sy = about.y + 176.0;
    g.text(
        RectF::new(about.x + pad, sy, 200.0, 18.0),
        "快捷键",
        10.0,
        true,
        FAINT,
        Align::Left,
    );
    sy += 24.0;
    for (key, action) in shortcuts {
        g.mono(
            RectF::new(about.x + pad, sy, 70.0, 18.0),
            key,
            9.5,
            MUTED,
            Align::Left,
        );
        g.text(
            RectF::new(
                about.x + pad + 76.0,
                sy,
                about.width - pad * 2.0 - 76.0,
                18.0,
            ),
            action,
            10.0,
            false,
            FAINT,
            Align::Left,
        );
        sy += 22.0;
    }
    sy += 16.0;
    g.line(
        (about.x + pad, sy),
        (about.right() - pad, sy),
        1.0,
        BORDER_SOFT,
    );
    sy += 14.0;
    g.text(
        RectF::new(about.x + pad, sy, 200.0, 18.0),
        "已注册驱动",
        10.0,
        true,
        FAINT,
        Align::Left,
    );
    sy += 24.0;
    if st.driver_names.is_empty() {
        g.text(
            RectF::new(about.x + pad, sy, about.width - pad * 2.0, 18.0),
            "未安装驱动插件 · 用 `cooler plugin new` 生成骨架",
            10.0,
            false,
            MUTED,
            Align::Left,
        );
    } else {
        for name in st.driver_names.iter().take(4) {
            g.fill_circle(about.x + pad + 4.0, sy + 9.0, 2.5, GOOD);
            g.mono(
                RectF::new(
                    about.x + pad + 16.0,
                    sy,
                    about.width - pad * 2.0 - 16.0,
                    18.0,
                ),
                name,
                9.5,
                MUTED,
                Align::Left,
            );
            sy += 22.0;
        }
    }
    g.text(
        RectF::new(
            about.x + pad,
            about.bottom() - 34.0,
            about.width - pad * 2.0,
            18.0,
        ),
        "MIT OR Apache-2.0 · 本地构建",
        9.5,
        false,
        FAINT,
        Align::Left,
    );
}

#[allow(clippy::too_many_arguments)]
fn setting_toggle(
    g: &mut Renderer,
    st: &mut State,
    rect: RectF,
    icon: Icon,
    title: &str,
    hint: &str,
    on: bool,
    hit: Hit,
) {
    let hover = st.hover_of(hit);
    if hover > 0.01 {
        g.fill_round(rect.inset(-8.0), 12.0, alpha(WHITE, (4.0 * hover) as u8));
    }
    g.icon(
        icon,
        RectF::new(rect.x, rect.center().1 - 9.0, 18.0, 18.0),
        if on { ACCENT } else { MUTED },
        1.5,
    );
    g.text(
        RectF::new(rect.x + 30.0, rect.y + 1.0, rect.width - 100.0, 20.0),
        title,
        12.0,
        true,
        TEXT,
        Align::Left,
    );
    g.text(
        RectF::new(rect.x + 30.0, rect.y + 22.0, rect.width - 100.0, 18.0),
        hint,
        10.0,
        false,
        FAINT,
        Align::Left,
    );
    // Switch
    let track = RectF::new(rect.right() - 46.0, rect.center().1 - 11.0, 40.0, 22.0);
    let t = if on { 1.0 } else { 0.0 };
    let fill = super::gfx::mix(rgba(255, 255, 255, 28), ACCENT, t);
    g.fill_round(track, 11.0, fill);
    let knob_x = track.x + 11.0 + (track.width - 22.0) * t;
    g.fill_circle(
        knob_x,
        track.center().1,
        8.0,
        if on {
            rgba(6, 20, 20, 255)
        } else {
            rgba(210, 216, 228, 255)
        },
    );
    st.register(rect, hit);
}

fn setting_info(g: &mut Renderer, rect: RectF, icon: Icon, title: &str, value: &str) {
    g.icon(
        icon,
        RectF::new(rect.x, rect.center().1 - 9.0, 18.0, 18.0),
        MUTED,
        1.5,
    );
    g.text(
        RectF::new(rect.x + 30.0, rect.y + 1.0, rect.width - 30.0, 20.0),
        title,
        12.0,
        true,
        TEXT,
        Align::Left,
    );
    g.mono(
        RectF::new(rect.x + 30.0, rect.y + 22.0, rect.width - 30.0, 20.0),
        value,
        9.5,
        FAINT,
        Align::Left,
    );
}

// ------------------------------------------------------------------ toast

pub fn toast(g: &mut Renderer, st: &State, width: f32, height: f32) {
    let Some((message, _)) = st.toast.as_ref() else {
        return;
    };
    let text_w = g.measure(message, 11.0, false, super::gfx::Family::Ui);
    let w = (text_w + 62.0).clamp(180.0, width - 80.0);
    let rect = RectF::new((width - w) * 0.5, height - 62.0, w, 36.0);
    g.glow(
        (rect.center().0, rect.center().1 + 6.0),
        rect.width * 0.55,
        rgba(0, 0, 0, 80),
    );
    g.fill_round(rect, 18.0, rgba(20, 26, 36, 246));
    g.stroke_round(rect, 18.0, 1.0, alpha(ACCENT, 40));
    g.fill_circle(rect.x + 18.0, rect.center().1, 3.0, ACCENT);
    g.text(
        RectF::new(rect.x + 30.0, rect.y, rect.width - 40.0, rect.height),
        message,
        11.0,
        false,
        TEXT,
        Align::Left,
    );
}

// Keep the module's palette private; nothing outside pages draws UI.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_buffer_is_opaque_bgra() {
        let pixels = background_pixels(8, 4);
        assert_eq!(pixels.len(), 8 * 4 * 4);
        assert!(pixels.chunks_exact(4).all(|px| px[3] == 255));
        // The two glows make the backdrop non-uniform rather than a flat fill.
        assert!(pixels.chunks_exact(4).any(|px| px[..3] != pixels[..3]));
    }

    #[test]
    fn page_ids_round_trip() {
        for (id, page) in [
            ("overview", Page::Overview),
            ("scenes", Page::Scenes),
            ("devices", Page::Devices),
            ("settings", Page::Settings),
        ] {
            assert_eq!(Page::from_id(id), Some(page));
        }
        assert_eq!(Page::from_id("nope"), None);
    }
}
