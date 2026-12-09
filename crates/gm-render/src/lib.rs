//! # gm-render
//!
//! G-Master's render engine: everything between "a widget tree" and "a JPEG the
//! adapter can ship". It knows nothing about USB, devices or the runtime, and
//! depends on no OS APIs — the same scene renders identically on Windows, Linux
//! and in a test.
//!
//! ```text
//! Sample + Theme ──▶ Widget tree ──▶ Canvas (RGBA) ──┬──▶ PNG (preview)
//!                                                    └──▶ JPEG (panel frame)
//! ```
//!
//! The engine is deliberately small: an RGBA canvas with anti-aliased
//! primitives, one 8×8 bitmap font, and a layout model with intrinsic sizes,
//! weighted growth and cross-axis alignment.
//!
//! ```no_run
//! use gm_render::{Catalog, DemoProvider, Size, Theme};
//!
//! let catalog = Catalog::builtin();
//! let sample = DemoProvider::new().sample_at(12.0);
//! let theme = Theme::dark();
//! let canvas = catalog
//!     .render("dashboard", Size::square(480), &sample, &theme)
//!     .unwrap();
//! let jpeg = canvas.encode_jpeg(82).unwrap();
//! assert_eq!(&jpeg[..2], [0xFF, 0xD8]);
//! ```

pub mod canvas;
pub mod catalog;
pub mod color;
pub mod geom;
pub mod layout;
pub mod sample;
mod scene_pixel;
pub mod scene_spec;
mod scenes;
pub mod text;
pub mod theme;
pub mod time;
pub mod widgets;

pub use canvas::{Canvas, EncodeError};
pub use catalog::{Catalog, CatalogError, SceneBuilder};
pub use color::Rgba;
pub use geom::{Align, Rect, Size};
pub use layout::{
    Backdrop, Card, Column, Ctx, Divider, FitText, Item, Row, Spacer, Text, TextSource, Widget,
};
pub use sample::{format_duration, unix_now, DemoProvider, Sample, SampleSource, DEMO_WALL_SECS};
pub use scene_spec::{Metric, SceneSpec, TileSpec, MAX_TILES};
pub use theme::Theme;
pub use time::{month_name, weekday_name, UtcTime};
pub use widgets::{Meter, Ring, Series, Sparkline};
