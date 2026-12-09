//! Geometry primitives shared by the canvas and the layout engine.
//!
//! Coordinates are `i32` so layout maths can overshoot a panel edge without
//! wrapping; every drawing primitive clips to the canvas.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    pub const ZERO: Self = Self::new(0, 0);

    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    pub const fn square(edge: u32) -> Self {
        Self::new(edge, edge)
    }

    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// Component-wise maximum, used when a container measures its children.
    pub fn max(self, other: Self) -> Self {
        Self::new(self.width.max(other.width), self.height.max(other.height))
    }

    /// Never exceed `limit`, component-wise.
    pub fn clamp(self, limit: Self) -> Self {
        Self::new(self.width.min(limit.width), self.height.min(limit.height))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn from_size(x: i32, y: i32, size: Size) -> Self {
        Self::new(x, y, size.width, size.height)
    }

    pub const fn size(self) -> Size {
        Size::new(self.width, self.height)
    }

    pub const fn right(self) -> i32 {
        self.x + self.width as i32
    }

    pub const fn bottom(self) -> i32 {
        self.y + self.height as i32
    }

    pub const fn center(self) -> (i32, i32) {
        (
            self.x + self.width as i32 / 2,
            self.y + self.height as i32 / 2,
        )
    }

    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    pub fn inset(self, all: u32) -> Self {
        self.inset_parts(all, all, all, all)
    }

    pub fn inset_parts(self, left: u32, top: u32, right: u32, bottom: u32) -> Self {
        let width = self.width.saturating_sub(left + right);
        let height = self.height.saturating_sub(top + bottom);
        Self::new(self.x + left as i32, self.y + top as i32, width, height)
    }

    pub fn with_height(self, height: u32) -> Self {
        Self::new(self.x, self.y, self.width, height)
    }

    pub fn with_width(self, width: u32) -> Self {
        Self::new(self.x, self.y, width, self.height)
    }

    pub fn translate(self, dx: i32, dy: i32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.width, self.height)
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// Overlap of two rectangles; empty when they do not touch.
    pub fn intersect(self, other: Self) -> Self {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        if right <= x || bottom <= y {
            return Self::default();
        }
        Self::new(x, y, (right - x) as u32, (bottom - y) as u32)
    }
}

/// Cross-axis placement inside a `Row` / `Column`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    Start,
    #[default]
    Center,
    End,
    /// Fill the cross axis (the default for column children).
    Stretch,
}

impl Align {
    /// Offset for a child of `child` size inside `available` pixels.
    pub fn offset(self, available: u32, child: u32) -> i32 {
        let slack = available.saturating_sub(child) as i32;
        match self {
            Align::Start | Align::Stretch => 0,
            Align::Center => slack / 2,
            Align::End => slack,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inset_never_underflows() {
        let rect = Rect::new(10, 10, 20, 20).inset(50);
        assert_eq!(rect, Rect::new(60, 60, 0, 0));
        assert!(rect.is_empty());
    }

    #[test]
    fn intersect_returns_empty_for_disjoint_rects() {
        let a = Rect::new(0, 0, 10, 10);
        let b = Rect::new(20, 20, 5, 5);
        assert!(a.intersect(b).is_empty());
    }

    #[test]
    fn align_centers_and_ends() {
        assert_eq!(Align::Center.offset(100, 40), 30);
        assert_eq!(Align::End.offset(100, 40), 60);
        assert_eq!(Align::Start.offset(100, 40), 0);
        assert_eq!(Align::Center.offset(10, 40), 0);
    }
}
