//! Declarative scene specs for plugin content packs.
//!
//! This is deliberately not a general layout language: a spec describes a
//! branded header/footer and one to four metric tiles. That is enough for
//! "content products" (vendor dashboards) without opening a second drawing
//! path, and it keeps the format small enough to validate strictly.

use crate::color::Rgba;
use crate::geom::Align;
use crate::layout::{Backdrop, Card, Column, Item, Row, Spacer, Text, Widget};
use crate::sample::{format_duration, Sample};
use crate::theme::Theme;
use crate::time::UtcTime;
use crate::widgets::Meter;

/// Maximum tiles a scene pack may declare.
pub const MAX_TILES: usize = 4;

/// A metric a scene pack may bind to a tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric {
    CpuPercent,
    CpuTemp,
    GpuPercent,
    GpuTemp,
    MemUsed,
    MemPercent,
    FanRpm,
    NetDown,
    NetUp,
    Uptime,
}

impl Metric {
    pub fn parse(id: &str) -> Option<Self> {
        Some(match id {
            "cpu_percent" => Self::CpuPercent,
            "cpu_temp" => Self::CpuTemp,
            "gpu_percent" => Self::GpuPercent,
            "gpu_temp" => Self::GpuTemp,
            "mem_used" => Self::MemUsed,
            "mem_percent" => Self::MemPercent,
            "fan_rpm" => Self::FanRpm,
            "net_down" => Self::NetDown,
            "net_up" => Self::NetUp,
            "uptime" => Self::Uptime,
            _ => return None,
        })
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::CpuPercent => "cpu_percent",
            Self::CpuTemp => "cpu_temp",
            Self::GpuPercent => "gpu_percent",
            Self::GpuTemp => "gpu_temp",
            Self::MemUsed => "mem_used",
            Self::MemPercent => "mem_percent",
            Self::FanRpm => "fan_rpm",
            Self::NetDown => "net_down",
            Self::NetUp => "net_up",
            Self::Uptime => "uptime",
        }
    }

    pub fn all_ids() -> &'static [&'static str] {
        &[
            "cpu_percent",
            "cpu_temp",
            "gpu_percent",
            "gpu_temp",
            "mem_used",
            "mem_percent",
            "fan_rpm",
            "net_down",
            "net_up",
            "uptime",
        ]
    }

    pub fn unit(self) -> &'static str {
        match self {
            Self::CpuPercent
            | Self::GpuPercent
            | Self::MemPercent
            | Self::NetDown
            | Self::NetUp => "%",
            Self::CpuTemp | Self::GpuTemp => "C",
            Self::MemUsed => "GB",
            Self::FanRpm => "RPM",
            Self::Uptime => "",
        }
    }

    pub fn default_max(self) -> f32 {
        match self {
            Self::CpuPercent | Self::GpuPercent | Self::MemPercent => 100.0,
            Self::CpuTemp | Self::GpuTemp => 100.0,
            Self::MemUsed => 64.0,
            Self::FanRpm => 2400.0,
            Self::NetDown | Self::NetUp => 100.0,
            Self::Uptime => 86_400.0,
        }
    }

    pub fn value(self, sample: &Sample) -> f32 {
        match self {
            Self::CpuPercent => sample.cpu_percent,
            Self::CpuTemp => sample.cpu_temp_c,
            Self::GpuPercent => sample.gpu_percent,
            Self::GpuTemp => sample.gpu_temp_c,
            Self::MemUsed => sample.mem_used_gib,
            Self::MemPercent => sample.mem_fraction() * 100.0,
            Self::FanRpm => sample.fan_rpm as f32,
            Self::NetDown => sample.net_down_mbps,
            Self::NetUp => sample.net_up_mbps,
            Self::Uptime => sample.uptime_secs as f32,
        }
    }

    pub fn format(self, sample: &Sample) -> String {
        match self {
            Self::CpuPercent | Self::GpuPercent | Self::MemPercent => {
                format!("{:.0}", self.value(sample))
            }
            Self::CpuTemp | Self::GpuTemp => format!("{:.1}", self.value(sample)),
            Self::MemUsed => format!("{:.1}", self.value(sample)),
            Self::FanRpm => format!("{}", sample.fan_rpm),
            Self::NetDown | Self::NetUp => format!("{:.1}", self.value(sample)),
            Self::Uptime => format_duration(sample.uptime_secs),
        }
    }
}

/// One metric tile inside a scene pack.
#[derive(Clone, Debug, PartialEq)]
pub struct TileSpec {
    pub label: String,
    pub metric: Metric,
    pub unit: String,
    pub max: f32,
    pub color: Option<Rgba>,
}

impl TileSpec {
    pub fn new(label: impl Into<String>, metric: Metric) -> Self {
        Self {
            label: label.into(),
            metric,
            unit: metric.unit().to_string(),
            max: metric.default_max(),
            color: None,
        }
    }
}

/// A complete declarative scene.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneSpec {
    pub title: String,
    pub subtitle: String,
    pub footer: String,
    pub accent: Option<Rgba>,
    pub tiles: Vec<TileSpec>,
}

impl SceneSpec {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            subtitle: "CUSTOM".into(),
            footer: "G-MASTER PLUGIN".into(),
            accent: None,
            tiles: Vec::new(),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.title.is_empty() || self.title.len() > 20 {
            return Err("title 长度必须为 1..=20".into());
        }
        if self.subtitle.len() > 32 {
            return Err("subtitle 最长 32 个字符".into());
        }
        if self.footer.len() > 48 {
            return Err("footer 最长 48 个字符".into());
        }
        if !(1..=MAX_TILES).contains(&self.tiles.len()) {
            return Err(format!("tile 数量必须在 1..={MAX_TILES} 之间"));
        }
        for tile in &self.tiles {
            if tile.label.is_empty() || tile.label.len() > 24 {
                return Err("tile.label 长度必须为 1..=24".into());
            }
            if !tile.max.is_finite() || tile.max <= 0.0 {
                return Err(format!("tile `{}` 的 max 必须大于 0", tile.label));
            }
            if tile.unit.len() > 8 {
                return Err("tile.unit 最长 8 个字符".into());
            }
        }
        Ok(())
    }

    /// Build the widget tree. Callers validate first; this still tolerates an
    /// empty tile list so a hot-reload bug cannot panic the render thread.
    pub fn build(&self, theme: &Theme) -> Box<dyn Widget> {
        let accent = self.accent.unwrap_or(theme.accent);
        let header = Row::new(vec![
            Item::fixed(Text::new(self.title.clone()).scale(2).color(accent)),
            Item::fixed(
                Text::new(self.subtitle.clone())
                    .scale(1)
                    .color(theme.text_faint),
            ),
            Item::grow(Spacer::flexible(), 1),
            Item::fixed(
                Text::dynamic(|sample| UtcTime::from_unix(sample.wall_secs).hhmm())
                    .scale(2)
                    .color(theme.text_muted),
            ),
        ])
        .gap(8)
        .align(Align::Center);

        let mut children = vec![Item::fixed(header)];
        for chunk in self.tiles.chunks(2) {
            let mut cells: Vec<Item> = Vec::new();
            for tile in chunk {
                cells.push(Item::grow(tile_card(theme, accent, tile), 1));
            }
            children.push(Item::grow(Row::new(cells).gap(10).align(Align::Stretch), 1));
        }
        children.push(Item::fixed(footer(theme, &self.footer)));

        Box::new(Backdrop::new(
            theme.background_top,
            theme.background_bottom,
            18,
            Column::new(children).gap(10),
        ))
    }
}

fn tile_card(theme: &Theme, accent: Rgba, tile: &TileSpec) -> Card {
    let metric = tile.metric;
    let unit = tile.unit.clone();
    let color = tile.color.unwrap_or(accent);
    let max = tile.max;
    Card::new(
        Column::new(vec![
            Item::fixed(
                Text::new(tile.label.clone())
                    .scale(1)
                    .color(theme.text_muted),
            ),
            Item::grow(Spacer::flexible(), 1),
            Item::fixed(
                Row::new(vec![
                    Item::fixed(
                        Text::dynamic(move |sample| metric.format(sample))
                            .scale(4)
                            .color(color),
                    ),
                    Item::fixed(Text::new(unit).scale(2).color(theme.text_faint)),
                ])
                .gap(4)
                .align(Align::End),
            ),
            Item::grow(Spacer::flexible(), 1),
            Item::fixed(
                Meter::new(move |sample| metric.value(sample))
                    .max(max)
                    .fill(color)
                    .fill_to(theme.warn)
                    .track(theme.track)
                    .height(4),
            ),
        ])
        .gap(6),
    )
    .background(theme.panel)
    .border(theme.panel_border)
    .padding(10)
    .shadow(false)
}

fn footer(theme: &Theme, text: &str) -> Row {
    Row::new(vec![
        Item::fixed(Text::new(text.to_string()).scale(1).color(theme.text_faint)),
        Item::grow(Spacer::flexible(), 1),
        Item::fixed(
            Text::new("G-MASTER RUNTIME")
                .scale(1)
                .color(theme.text_faint),
        ),
    ])
    .align(Align::Center)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Size;
    use crate::layout::Ctx;
    use crate::sample::DemoProvider;

    fn spec() -> SceneSpec {
        let mut spec = SceneSpec::new("ACME STATION");
        spec.subtitle = "PLUGIN".into();
        spec.tiles = vec![
            TileSpec::new("CPU", Metric::CpuPercent),
            TileSpec::new("TEMP", Metric::CpuTemp),
            TileSpec::new("MEM", Metric::MemUsed),
        ];
        spec
    }

    #[test]
    fn metrics_round_trip_and_format() {
        for id in Metric::all_ids() {
            let metric = Metric::parse(id).unwrap_or_else(|| panic!("{id}"));
            assert_eq!(metric.id(), *id);
        }
        let sample = DemoProvider::new().sample_at(1.0);
        assert_eq!(
            Metric::CpuPercent.format(&sample),
            format!("{:.0}", sample.cpu_percent)
        );
        assert!(Metric::Uptime.format(&sample).contains(':'));
        assert_eq!(Metric::MemUsed.unit(), "GB");
    }

    #[test]
    fn validates_tiles_and_labels() {
        let mut spec = spec();
        spec.validate().unwrap();
        spec.tiles.clear();
        assert!(spec.validate().is_err());
        spec.tiles = (0..=MAX_TILES)
            .map(|_| TileSpec::new("X", Metric::CpuPercent))
            .collect();
        assert!(spec.validate().is_err());
        spec.tiles = vec![TileSpec::new("", Metric::CpuPercent)];
        assert!(spec.validate().is_err());
    }

    #[test]
    fn renders_opaque_pixels_at_480() {
        let spec = spec();
        let theme = Theme::dark();
        let sample = DemoProvider::new().sample_at(4.0);
        let mut canvas = crate::canvas::Canvas::new(480, 480);
        let ctx = Ctx {
            sample: &sample,
            theme: &theme,
        };
        spec.build(&theme).draw(
            &mut canvas,
            crate::geom::Rect::from_size(0, 0, Size::square(480)),
            &ctx,
        );
        assert!(canvas.pixels().iter().all(|pixel| pixel.a == 255));
        assert!(canvas.encode_png().unwrap().len() > 1000);
    }
}
