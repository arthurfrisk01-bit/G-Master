//! A small, explicit layout engine.
//!
//! Why not a general layout crate: the panel is 480×480, the widget set is
//! small, and every abstraction has to keep `gm-core` free of UI assumptions.
//! This engine implements exactly three things — intrinsic measurement,
//! weighted growth along one axis, and cross-axis alignment — and the scenes
//! are built from those primitives.
//!
//! ```text
//! Backdrop( Column( Row( Text, Spacer(grow), Text ), Card( Meter ), ... ) )
//! ```

use std::sync::Arc;

use crate::canvas::Canvas;
use crate::color::Rgba;
use crate::geom::{Align, Rect, Size};
use crate::sample::Sample;
use crate::text;
use crate::theme::Theme;

/// Everything a widget may read while measuring and drawing.
#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    pub sample: &'a Sample,
    pub theme: &'a Theme,
}

/// A renderable node. Widgets are stateless: all changing data comes from `Ctx`.
pub trait Widget: Send + Sync {
    /// Preferred size given the available space. Containers use this to lay
    /// children out; the root is always drawn into the full canvas.
    fn measure(&self, ctx: &Ctx, available: Size) -> Size;

    fn draw(&self, canvas: &mut Canvas, rect: Rect, ctx: &Ctx);
}

/// Text that is either fixed or derived from the current sample.
#[derive(Clone)]
pub enum TextSource {
    Fixed(String),
    /// `Arc<dyn Fn>` instead of a bare function pointer so plugin scene specs
    /// can capture their tile configuration.
    Dynamic(Arc<dyn Fn(&Sample) -> String + Send + Sync>),
}

impl TextSource {
    pub fn resolve(&self, sample: &Sample) -> String {
        match self {
            TextSource::Fixed(value) => value.clone(),
            TextSource::Dynamic(function) => function(sample),
        }
    }
}

pub struct Text {
    source: TextSource,
    scale: u8,
    color: Rgba,
    align: Align,
}

impl Text {
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            source: TextSource::Fixed(value.into()),
            scale: 1,
            color: Rgba::WHITE,
            align: Align::Start,
        }
    }

    pub fn dynamic(function: impl Fn(&Sample) -> String + Send + Sync + 'static) -> Self {
        Self {
            source: TextSource::Dynamic(Arc::new(function)),
            scale: 1,
            color: Rgba::WHITE,
            align: Align::Start,
        }
    }

    pub fn scale(mut self, scale: u8) -> Self {
        self.scale = scale.max(1);
        self
    }

    pub fn color(mut self, color: Rgba) -> Self {
        self.color = color;
        self
    }

    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }
}

impl Widget for Text {
    fn measure(&self, ctx: &Ctx, _available: Size) -> Size {
        let value = self.source.resolve(ctx.sample);
        let width = value
            .split('\n')
            .map(|line| text::text_width(line, self.scale))
            .max()
            .unwrap_or(0);
        let lines = value.split('\n').count().max(1) as u32;
        Size::new(width, lines * text::line_height(self.scale))
    }

    fn draw(&self, canvas: &mut Canvas, rect: Rect, ctx: &Ctx) {
        let value = self.source.resolve(ctx.sample);
        let line_height = text::line_height(self.scale) as i32;
        for (index, line) in value.split('\n').enumerate() {
            let y = rect.y + index as i32 * line_height;
            let width = text::text_width(line, self.scale) as i32;
            let x = rect.x + self.align.offset(rect.width, width.max(0) as u32);
            text::draw_text(canvas, x, y, line, self.scale, self.color);
        }
    }
}

/// Text that shrinks its scale until it fits the width it is given.
///
/// Used for the clock, where the same scene has to look right on a 480×480
/// panel and on a smaller one without a second layout.
pub struct FitText {
    source: TextSource,
    max_scale: u8,
    min_scale: u8,
    color: Rgba,
    align: Align,
}

impl FitText {
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            source: TextSource::Fixed(value.into()),
            max_scale: 8,
            min_scale: 2,
            color: Rgba::WHITE,
            align: Align::Start,
        }
    }

    pub fn dynamic(function: impl Fn(&Sample) -> String + Send + Sync + 'static) -> Self {
        Self {
            source: TextSource::Dynamic(Arc::new(function)),
            max_scale: 8,
            min_scale: 2,
            color: Rgba::WHITE,
            align: Align::Start,
        }
    }

    pub fn max_scale(mut self, scale: u8) -> Self {
        self.max_scale = scale.max(1);
        self
    }

    pub fn min_scale(mut self, scale: u8) -> Self {
        self.min_scale = scale.max(1);
        self
    }

    pub fn color(mut self, color: Rgba) -> Self {
        self.color = color;
        self
    }

    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    fn scale_for(&self, text: &str, width: u32) -> u8 {
        let mut scale = self.max_scale;
        while scale > self.min_scale && text::text_width(text, scale) > width {
            scale -= 1;
        }
        scale
    }
}

impl Widget for FitText {
    fn measure(&self, ctx: &Ctx, available: Size) -> Size {
        let value = self.source.resolve(ctx.sample);
        let scale = self.scale_for(&value, available.width);
        Size::new(text::text_width(&value, scale), text::line_height(scale))
    }

    fn draw(&self, canvas: &mut Canvas, rect: Rect, ctx: &Ctx) {
        let value = self.source.resolve(ctx.sample);
        let scale = self.scale_for(&value, rect.width);
        let width = text::text_width(&value, scale);
        let x = rect.x + self.align.offset(rect.width, width.min(rect.width));
        text::draw_text(canvas, x, rect.y, &value, scale, self.color);
    }
}

/// Empty space; give it `grow` in a `Row` to push siblings apart.
pub struct Spacer {
    height: u32,
}

impl Spacer {
    pub fn new(height: u32) -> Self {
        Self { height }
    }

    pub fn flexible() -> Self {
        Self::new(0)
    }
}

impl Widget for Spacer {
    fn measure(&self, _ctx: &Ctx, _available: Size) -> Size {
        // A spacer has no intrinsic width: returning the available width would
        // make every container that holds one claim the whole row.
        Size::new(0, self.height)
    }

    fn draw(&self, _canvas: &mut Canvas, _rect: Rect, _ctx: &Ctx) {}
}

pub struct Divider {
    color: Rgba,
    thickness: u32,
}

impl Divider {
    pub fn new(color: Rgba) -> Self {
        Self {
            color,
            thickness: 1,
        }
    }
}

impl Widget for Divider {
    fn measure(&self, _ctx: &Ctx, _available: Size) -> Size {
        Size::new(0, self.thickness)
    }

    fn draw(&self, canvas: &mut Canvas, rect: Rect, _ctx: &Ctx) {
        canvas.fill_rect(
            Rect::new(rect.x, rect.y, rect.width, self.thickness),
            self.color,
        );
    }
}

/// Panel with padding, optional border and a subtle drop shadow.
pub struct Card {
    background: Rgba,
    border: Option<Rgba>,
    radius: u32,
    padding: u32,
    shadow: bool,
    child: Box<dyn Widget>,
}

impl Card {
    pub fn new(child: impl Widget + 'static) -> Self {
        Self {
            background: Rgba::hex(0x151b24),
            border: None,
            radius: 12,
            padding: 12,
            shadow: true,
            child: Box::new(child),
        }
    }

    pub fn background(mut self, color: Rgba) -> Self {
        self.background = color;
        self
    }

    pub fn border(mut self, color: Rgba) -> Self {
        self.border = Some(color);
        self
    }

    pub fn radius(mut self, radius: u32) -> Self {
        self.radius = radius;
        self
    }

    pub fn padding(mut self, padding: u32) -> Self {
        self.padding = padding;
        self
    }

    pub fn shadow(mut self, shadow: bool) -> Self {
        self.shadow = shadow;
        self
    }
}

impl Widget for Card {
    fn measure(&self, ctx: &Ctx, available: Size) -> Size {
        let inner_available = Size::new(
            available.width.saturating_sub(self.padding * 2),
            available.height.saturating_sub(self.padding * 2),
        );
        let inner = self.child.measure(ctx, inner_available);
        Size::new(
            inner.width + self.padding * 2,
            inner.height + self.padding * 2,
        )
    }

    fn draw(&self, canvas: &mut Canvas, rect: Rect, ctx: &Ctx) {
        if self.shadow {
            canvas.fill_round_rect(
                rect.translate(0, 4),
                self.radius,
                Rgba::BLACK.with_alpha(70),
            );
        }
        canvas.fill_round_rect(rect, self.radius, self.background);
        if let Some(border) = self.border {
            canvas.stroke_round_rect(rect, self.radius, 1, border);
        }
        let inner = rect.inset(self.padding);
        self.child.draw(canvas, inner, ctx);
    }
}

/// Full-panel background: vertical gradient plus padding for the root column.
pub struct Backdrop {
    top: Rgba,
    bottom: Rgba,
    padding: u32,
    child: Box<dyn Widget>,
}

impl Backdrop {
    pub fn new(top: Rgba, bottom: Rgba, padding: u32, child: impl Widget + 'static) -> Self {
        Self {
            top,
            bottom,
            padding,
            child: Box::new(child),
        }
    }
}

impl Widget for Backdrop {
    fn measure(&self, ctx: &Ctx, available: Size) -> Size {
        let inner = self.child.measure(
            ctx,
            Size::new(
                available.width.saturating_sub(self.padding * 2),
                available.height.saturating_sub(self.padding * 2),
            ),
        );
        Size::new(
            inner.width + self.padding * 2,
            inner.height + self.padding * 2,
        )
    }

    fn draw(&self, canvas: &mut Canvas, rect: Rect, ctx: &Ctx) {
        canvas.fill_vertical_gradient(rect, self.top, self.bottom);
        self.child.draw(canvas, rect.inset(self.padding), ctx);
    }
}

/// One child of a `Row` or `Column`.
pub struct Item {
    widget: Box<dyn Widget>,
    grow: u32,
}

impl Item {
    /// Takes its intrinsic size; never absorbs leftover space.
    pub fn fixed(widget: impl Widget + 'static) -> Self {
        Self {
            widget: Box::new(widget),
            grow: 0,
        }
    }

    /// Absorbs leftover space along the main axis, proportional to `weight`.
    pub fn grow(widget: impl Widget + 'static, weight: u32) -> Self {
        Self {
            widget: Box::new(widget),
            grow: weight.max(1),
        }
    }
}

pub struct Row {
    gap: u32,
    align: Align,
    children: Vec<Item>,
}

impl Row {
    pub fn new(children: Vec<Item>) -> Self {
        Self {
            gap: 0,
            align: Align::Center,
            children,
        }
    }

    pub fn gap(mut self, gap: u32) -> Self {
        self.gap = gap;
        self
    }

    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }
}

pub struct Column {
    gap: u32,
    align: Align,
    children: Vec<Item>,
}

impl Column {
    pub fn new(children: Vec<Item>) -> Self {
        Self {
            gap: 0,
            align: Align::Stretch,
            children,
        }
    }

    pub fn gap(mut self, gap: u32) -> Self {
        self.gap = gap;
        self
    }

    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }
}

/// Shared main-axis distribution: intrinsic sizes first, leftovers by weight.
fn distribute(intrinsic: &[u32], grow: &[u32], available: u32, gap: u32) -> Vec<u32> {
    let count = intrinsic.len();
    if count == 0 {
        return Vec::new();
    }
    let gaps = gap as i64 * (count.saturating_sub(1)) as i64;
    let total_intrinsic: i64 = intrinsic.iter().map(|value| *value as i64).sum();
    let extra = available as i64 - gaps - total_intrinsic;
    let total_weight: u32 = grow.iter().sum();
    intrinsic
        .iter()
        .zip(grow)
        .map(|(base, weight)| {
            if *weight == 0 || extra <= 0 || total_weight == 0 {
                *base
            } else {
                base + (extra * (*weight as i64) / total_weight as i64) as u32
            }
        })
        .collect()
}

fn offsets(sizes: &[u32], gap: u32, start: i32) -> Vec<i32> {
    let mut cursor = start;
    let mut out = Vec::with_capacity(sizes.len());
    for size in sizes {
        out.push(cursor);
        cursor += *size as i32 + gap as i32;
    }
    out
}

impl Widget for Row {
    fn measure(&self, ctx: &Ctx, available: Size) -> Size {
        let mut width = 0;
        let mut height = 0;
        for (index, item) in self.children.iter().enumerate() {
            let child = item.widget.measure(ctx, available);
            width += child.width;
            height = height.max(child.height);
            if index + 1 < self.children.len() {
                width += self.gap;
            }
        }
        Size::new(width, height)
    }

    fn draw(&self, canvas: &mut Canvas, rect: Rect, ctx: &Ctx) {
        let measured: Vec<Size> = self
            .children
            .iter()
            .map(|item| item.widget.measure(ctx, rect.size()))
            .collect();
        let intrinsic: Vec<u32> = measured.iter().map(|size| size.width).collect();
        let weights: Vec<u32> = self.children.iter().map(|item| item.grow).collect();
        let widths = distribute(&intrinsic, &weights, rect.width, self.gap);
        let xs = offsets(&widths, self.gap, rect.x);
        for (index, item) in self.children.iter().enumerate() {
            let child_height = measured[index].height.min(rect.height);
            let height = if self.align == Align::Stretch {
                rect.height
            } else {
                child_height
            };
            let y = rect.y + self.align.offset(rect.height, height);
            item.widget
                .draw(canvas, Rect::new(xs[index], y, widths[index], height), ctx);
        }
    }
}

impl Widget for Column {
    fn measure(&self, ctx: &Ctx, available: Size) -> Size {
        let mut width = 0;
        let mut height = 0;
        for (index, item) in self.children.iter().enumerate() {
            let child = item.widget.measure(ctx, available);
            width = width.max(child.width);
            height += child.height;
            if index + 1 < self.children.len() {
                height += self.gap;
            }
        }
        Size::new(width, height)
    }

    fn draw(&self, canvas: &mut Canvas, rect: Rect, ctx: &Ctx) {
        let measured: Vec<Size> = self
            .children
            .iter()
            .map(|item| item.widget.measure(ctx, rect.size()))
            .collect();
        let intrinsic: Vec<u32> = measured.iter().map(|size| size.height).collect();
        let weights: Vec<u32> = self.children.iter().map(|item| item.grow).collect();
        let heights = distribute(&intrinsic, &weights, rect.height, self.gap);
        let ys = offsets(&heights, self.gap, rect.y);
        for (index, item) in self.children.iter().enumerate() {
            let child_width = measured[index].width.min(rect.width);
            let width = if self.align == Align::Stretch {
                rect.width
            } else {
                child_width
            };
            let x = rect.x + self.align.offset(rect.width, width);
            item.widget
                .draw(canvas, Rect::new(x, ys[index], width, heights[index]), ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::Sample;

    fn ctx() -> (Sample, Theme) {
        (Sample::default(), Theme::dark())
    }

    #[test]
    fn distribute_gives_extra_to_grow_items() {
        let sizes = distribute(&[10, 20, 10], &[0, 1, 0], 100, 5);
        assert_eq!(sizes, vec![10, 70, 10]);
    }

    #[test]
    fn distribute_keeps_intrinsic_when_space_is_short() {
        let sizes = distribute(&[80, 80], &[1, 1], 100, 10);
        assert_eq!(sizes, vec![80, 80]);
    }

    #[test]
    fn row_stacks_children_with_gap() {
        let (sample, theme) = ctx();
        let ctx = Ctx {
            sample: &sample,
            theme: &theme,
        };
        let row = Row::new(vec![
            Item::fixed(Text::new("A").scale(2)),
            Item::fixed(Text::new("B").scale(2)),
        ])
        .gap(4);
        assert_eq!(row.measure(&ctx, Size::new(200, 50)), Size::new(36, 16));
    }

    #[test]
    fn card_adds_padding_to_measurement() {
        let (sample, theme) = ctx();
        let ctx = Ctx {
            sample: &sample,
            theme: &theme,
        };
        let card = Card::new(Text::new("A").scale(2)).padding(10);
        assert_eq!(card.measure(&ctx, Size::new(200, 200)), Size::new(36, 36));
    }

    #[test]
    fn fit_text_shrinks_until_it_fits() {
        let (sample, theme) = ctx();
        let ctx = Ctx {
            sample: &sample,
            theme: &theme,
        };
        let text = FitText::new("21:47").max_scale(16).min_scale(2);
        assert_eq!(
            text.measure(&ctx, Size::new(1000, 100)).width,
            text::text_width("21:47", 16)
        );
        // 200px / (5 chars * 8px) = scale 5.
        assert_eq!(text.measure(&ctx, Size::new(200, 100)).width, 200);
    }

    #[test]
    fn column_grows_last_item_to_fill_height() {
        let (sample, theme) = ctx();
        let ctx = Ctx {
            sample: &sample,
            theme: &theme,
        };
        let column = Column::new(vec![
            Item::fixed(Text::new("A")),
            Item::grow(Spacer::new(0), 1),
        ]);
        let mut canvas = Canvas::new(100, 100);
        column.draw(&mut canvas, Rect::new(0, 0, 100, 100), &ctx);
        assert_eq!(column.measure(&ctx, Size::new(100, 100)).height, 8);
    }
}
