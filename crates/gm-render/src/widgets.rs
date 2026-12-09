//! Built-in widgets: meters, sparklines and the CPU ring.
//!
//! Each widget is a pure function of `(rect, sample, theme)`. Adding a scene is
//! therefore just composing these, not writing new drawing code.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;

use crate::canvas::Canvas;
use crate::color::Rgba;
use crate::geom::{Rect, Size};
use crate::layout::{Ctx, Widget};
use crate::sample::Sample;
use crate::text;

/// Numeric history a sparkline can plot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Series {
    Cpu,
    Gpu,
    Network,
}

impl Series {
    pub fn history(self, sample: &Sample) -> &[f32] {
        match self {
            Series::Cpu => &sample.cpu_history,
            Series::Gpu => &sample.gpu_history,
            Series::Network => &sample.net_history,
        }
    }
}

pub struct Meter {
    value: Arc<dyn Fn(&Sample) -> f32 + Send + Sync>,
    max: f32,
    height: u32,
    track: Rgba,
    fill: Rgba,
    fill_end: Option<Rgba>,
}

impl Meter {
    pub fn new(value: impl Fn(&Sample) -> f32 + Send + Sync + 'static) -> Self {
        Self {
            value: Arc::new(value),
            max: 100.0,
            height: 6,
            track: Rgba::hex(0x232d3b),
            fill: Rgba::WHITE,
            fill_end: None,
        }
    }

    pub fn max(mut self, max: f32) -> Self {
        self.max = max;
        self
    }

    pub fn height(mut self, height: u32) -> Self {
        self.height = height;
        self
    }

    pub fn track(mut self, color: Rgba) -> Self {
        self.track = color;
        self
    }

    pub fn fill(mut self, color: Rgba) -> Self {
        self.fill = color;
        self
    }

    pub fn fill_to(mut self, color: Rgba) -> Self {
        self.fill_end = Some(color);
        self
    }
}

impl Widget for Meter {
    fn measure(&self, _ctx: &Ctx, _available: Size) -> Size {
        // A meter stretches to the width its container gives it; claiming the
        // available width during measurement would inflate every parent.
        Size::new(0, self.height)
    }

    fn draw(&self, canvas: &mut Canvas, rect: Rect, ctx: &Ctx) {
        let height = self.height.min(rect.height);
        let track = Rect::new(rect.x, rect.y, rect.width, height);
        let radius = height / 2;
        canvas.fill_round_rect(track, radius, self.track);

        let fraction = (self.value)(ctx.sample) / self.max.max(0.001);
        let fraction = fraction.clamp(0.0, 1.0);
        if fraction <= 0.0 {
            return;
        }
        let width = ((rect.width as f32 * fraction).round() as u32).max(height);
        let fill = Rect::new(rect.x, rect.y, width.min(rect.width), height);
        // The fill shifts towards `fill_end` as the value rises, which reads as
        // a warning colour without needing a gradient-clipped clip stack.
        let color = self
            .fill_end
            .map(|end| Rgba::lerp(self.fill, end, fraction))
            .unwrap_or(self.fill);
        canvas.fill_round_rect(fill, radius, color);
    }
}

pub struct Sparkline {
    series: Series,
    min: f32,
    max: f32,
    color: Rgba,
    area_alpha: u8,
    height: u32,
    line_width: u32,
    grid: bool,
}

impl Sparkline {
    pub fn new(series: Series) -> Self {
        Self {
            series,
            min: 0.0,
            max: 100.0,
            color: Rgba::hex(0x3ddbd0),
            area_alpha: 46,
            height: 48,
            line_width: 2,
            grid: true,
        }
    }

    pub fn range(mut self, min: f32, max: f32) -> Self {
        self.min = min;
        self.max = max;
        self
    }

    pub fn color(mut self, color: Rgba) -> Self {
        self.color = color;
        self
    }

    pub fn height(mut self, height: u32) -> Self {
        self.height = height;
        self
    }

    pub fn line_width(mut self, width: u32) -> Self {
        self.line_width = width;
        self
    }

    pub fn area_alpha(mut self, alpha: u8) -> Self {
        self.area_alpha = alpha;
        self
    }

    pub fn grid(mut self, grid: bool) -> Self {
        self.grid = grid;
        self
    }
}

impl Widget for Sparkline {
    fn measure(&self, _ctx: &Ctx, _available: Size) -> Size {
        Size::new(0, self.height)
    }

    fn draw(&self, canvas: &mut Canvas, rect: Rect, ctx: &Ctx) {
        if rect.width < 2 || rect.height < 2 {
            return;
        }
        if self.grid {
            for step in 1..4 {
                let y = rect.y + (rect.height as f32 * step as f32 / 4.0) as i32;
                canvas.fill_rect(
                    Rect::new(rect.x, y, rect.width, 1),
                    Rgba::WHITE.with_alpha(12),
                );
            }
        }
        let values = self.series.history(ctx.sample);
        if values.len() < 2 {
            return;
        }
        let span = (self.max - self.min).max(0.001);
        let point = |index: usize| -> (i32, i32) {
            let fraction = ((values[index] - self.min) / span).clamp(0.0, 1.0);
            let x = rect.x
                + (index as f32 / (values.len() - 1) as f32 * (rect.width - 1) as f32).round()
                    as i32;
            let y = rect.bottom() - 1 - (fraction * (rect.height - 1) as f32).round() as i32;
            (x, y)
        };
        // Area: one column per pixel, interpolated between samples.
        let baseline = rect.bottom();
        for x in rect.x..rect.right() {
            let offset = (x - rect.x) as f32 / (rect.width - 1) as f32;
            let position = offset * (values.len() - 1) as f32;
            let left = position.floor() as usize;
            let right = (left + 1).min(values.len() - 1);
            let t = position - left as f32;
            let value = values[left] + (values[right] - values[left]) * t;
            let fraction = ((value - self.min) / span).clamp(0.0, 1.0);
            let y = rect.bottom() - (fraction * (rect.height - 1) as f32).round() as i32;
            if y < baseline {
                canvas.fill_rect(
                    Rect::new(x, y, 1, (baseline - y) as u32),
                    self.color.with_alpha(self.area_alpha),
                );
            }
        }
        for index in 0..values.len() - 1 {
            canvas.draw_line(point(index), point(index + 1), self.line_width, self.color);
        }
        let last = point(values.len() - 1);
        canvas.draw_line(last, last, self.line_width + 4, self.color.with_alpha(70));
    }
}

/// Circular gauge with a big percentage in the middle.
pub struct Ring {
    value: fn(&Sample) -> f32,
    caption: &'static str,
    size: u32,
    thickness: u32,
    color: Rgba,
    track: Rgba,
}

impl Ring {
    pub fn new(value: fn(&Sample) -> f32, caption: &'static str) -> Self {
        Self {
            value,
            caption,
            size: 160,
            thickness: 12,
            color: Rgba::hex(0x3ddbd0),
            track: Rgba::hex(0x232d3b),
        }
    }

    pub fn size(mut self, size: u32) -> Self {
        self.size = size;
        self
    }

    pub fn thickness(mut self, thickness: u32) -> Self {
        self.thickness = thickness;
        self
    }

    pub fn color(mut self, color: Rgba) -> Self {
        self.color = color;
        self
    }

    pub fn track(mut self, color: Rgba) -> Self {
        self.track = color;
        self
    }
}

impl Widget for Ring {
    fn measure(&self, _ctx: &Ctx, _available: Size) -> Size {
        Size::square(self.size)
    }

    fn draw(&self, canvas: &mut Canvas, rect: Rect, ctx: &Ctx) {
        let size = rect.width.min(rect.height);
        let (cx, cy) = rect.center();
        let center = (cx as f32 + 0.5, cy as f32 + 0.5);
        let radius = (size as f32 - self.thickness as f32) / 2.0 - 1.0;
        canvas.draw_arc(center, radius, self.thickness, 0.0, TAU, self.track);

        let percent = (self.value)(ctx.sample).clamp(0.0, 100.0);
        let sweep = TAU * percent / 100.0;
        if sweep > 0.0 {
            let start = -FRAC_PI_2;
            canvas.draw_arc(
                center,
                radius,
                self.thickness,
                start,
                start + sweep,
                self.color,
            );
            let tip = (
                cx as f32 + radius * (start + sweep).cos(),
                cy as f32 + radius * (start + sweep).sin(),
            );
            let tip = (tip.0.round() as i32, tip.1.round() as i32);
            canvas.draw_line(tip, tip, self.thickness + 4, self.color);
        }

        let label = format!("{:.0}%", percent);
        let inner = (size as f32 - self.thickness as f32 * 2.0 - 16.0).max(8.0) as u32;
        let mut scale = 8u8;
        while scale > 1 && text::text_width(&label, scale) > inner {
            scale -= 1;
        }
        let line_height = text::line_height(scale) as i32;
        text::draw_text_centered(
            canvas,
            cx,
            cy - line_height / 2 - 8,
            &label,
            scale,
            ctx.theme.text,
        );
        text::draw_text_centered(
            canvas,
            cx,
            cy + line_height / 2 + 2,
            self.caption,
            1,
            ctx.theme.text_muted,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Card, Column, Item, Text};
    use crate::sample::{DemoProvider, Sample};
    use crate::theme::Theme;

    fn ctx<'a>(sample: &'a Sample, theme: &'a Theme) -> Ctx<'a> {
        Ctx { sample, theme }
    }

    #[test]
    fn meter_measure_uses_available_width() {
        let sample = DemoProvider::new().sample_at(1.0);
        let theme = Theme::dark();
        let meter = Meter::new(|s| s.cpu_percent).height(8);
        assert_eq!(
            meter.measure(&ctx(&sample, &theme), Size::new(120, 30)),
            Size::new(0, 8)
        );
    }

    #[test]
    fn meter_clips_overflowing_values() {
        let sample = DemoProvider::new().sample_at(1.0);
        let theme = Theme::dark();
        let meter = Meter::new(|_| 200.0).max(100.0);
        let mut canvas = Canvas::new(100, 10);
        meter.draw(&mut canvas, Rect::new(0, 0, 100, 6), &ctx(&sample, &theme));
        // Right edge must stay inside the canvas and be filled to the end.
        assert!(
            canvas.pixel(99, 3).unwrap().a > 0,
            "fill reaches the right edge"
        );
        assert!(
            canvas.pixel(10, 3).unwrap().a > 0,
            "fill covers the requested width"
        );
    }

    #[test]
    fn ring_measure_is_square() {
        let sample = Sample::default();
        let theme = Theme::dark();
        let ring = Ring::new(|s| s.cpu_percent, "CPU").size(120);
        assert_eq!(
            ring.measure(&ctx(&sample, &theme), Size::new(300, 300)),
            Size::new(120, 120)
        );
    }

    #[test]
    fn fill_widgets_do_not_inflate_their_parent() {
        let sample = Sample::default();
        let theme = Theme::dark();
        let card = Card::new(Column::new(vec![
            Item::fixed(Text::new("CPU")),
            Item::fixed(Meter::new(|sample| sample.cpu_percent)),
            Item::fixed(Sparkline::new(Series::Cpu).height(40)),
        ]))
        .padding(10);
        let size = card.measure(&ctx(&sample, &theme), Size::new(444, 200));
        assert_eq!(size.width, 8 * 3 + 20);
    }

    #[test]
    fn sparkline_draws_inside_its_rect() {
        let sample = DemoProvider::new().sample_at(3.0);
        let theme = Theme::dark();
        let mut canvas = Canvas::filled(200, 60, Rgba::BLACK);
        Sparkline::new(Series::Cpu).draw(
            &mut canvas,
            Rect::new(0, 0, 200, 60),
            &ctx(&sample, &theme),
        );
        let painted = canvas.pixels().iter().filter(|p| p.a > 0).count();
        assert!(painted > 100);
        assert_eq!(canvas.pixel(0, 0).unwrap(), Rgba::BLACK);
    }
}
