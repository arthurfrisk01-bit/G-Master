//! The first built-in scenes.
//!
//! A scene is a widget tree, nothing more. The dashboard is the reference
//! layout for a 480×480 cooler panel; `minimal` proves the same primitives
//! compose into a completely different look without a single new draw call.

use crate::color::Rgba;
use crate::geom::Align;
use crate::layout::{Backdrop, Card, Column, FitText, Item, Row, Spacer, Text, Widget};
use crate::sample::{format_duration, Sample};
use crate::theme::Theme;
use crate::time::UtcTime;
use crate::widgets::{Meter, Ring, Series, Sparkline};

pub(crate) fn dashboard(theme: &Theme) -> Box<dyn Widget> {
    let header = Row::new(vec![
        Item::fixed(Text::new("G-MASTER").scale(2).color(theme.accent)),
        Item::fixed(Text::new("RUNTIME").scale(1).color(theme.text_faint)),
        Item::grow(Spacer::flexible(), 1),
        Item::fixed(
            Text::dynamic(|sample| format!("UP {}", format_duration(sample.uptime_secs)))
                .scale(1)
                .color(theme.text_muted),
        ),
    ])
    .gap(8)
    .align(Align::Center);

    let ring_panel = Card::new(Column::new(vec![
        Item::grow(Spacer::flexible(), 1),
        Item::fixed(
            Ring::new(|sample| sample.cpu_percent, "CPU LOAD")
                .size(184)
                .thickness(13)
                .color(theme.accent)
                .track(theme.track),
        ),
        Item::grow(Spacer::flexible(), 1),
    ]))
    .background(theme.panel)
    .border(theme.panel_border)
    .padding(10)
    .shadow(false);

    let stats = Column::new(vec![
        Item::grow(
            stat_card(
                theme,
                "CPU TEMP",
                |sample| format!("{:.0}", sample.cpu_temp_c),
                "C",
                theme.temp,
                Meter::new(|sample| sample.cpu_temp_c)
                    .max(100.0)
                    .fill(theme.temp)
                    .fill_to(theme.warn),
                4,
            ),
            1,
        ),
        Item::grow(
            stat_card(
                theme,
                "MEMORY",
                |sample| format!("{:.1}", sample.mem_used_gib),
                "GB",
                theme.memory,
                Meter::new(|sample| sample.mem_fraction() * 100.0)
                    .max(100.0)
                    .fill(theme.memory)
                    .fill_to(theme.accent),
                4,
            ),
            1,
        ),
        Item::grow(
            stat_card(
                theme,
                "FAN SPEED",
                |sample| format!("{}", sample.fan_rpm),
                "RPM",
                theme.fan,
                Meter::new(|sample| sample.fan_rpm as f32)
                    .max(2400.0)
                    .fill(theme.fan)
                    .fill_to(theme.memory),
                4,
            ),
            1,
        ),
    ])
    .gap(10);

    let middle = Row::new(vec![Item::fixed(ring_panel), Item::grow(stats, 1)])
        .gap(14)
        .align(Align::Stretch);

    let load_card = Card::new(
        Column::new(vec![
            Item::fixed(
                Row::new(vec![
                    Item::fixed(Text::new("CPU HISTORY").scale(1).color(theme.text_muted)),
                    Item::grow(Spacer::flexible(), 1),
                    Item::fixed(
                        Text::dynamic(|sample| {
                            format!(
                                "AVG {:.0}%  NOW {:.0}%",
                                sample.cpu_average(),
                                sample.cpu_percent
                            )
                        })
                        .scale(1)
                        .color(theme.text_faint),
                    ),
                ])
                .align(Align::Center),
            ),
            Item::grow(
                Sparkline::new(Series::Cpu)
                    .range(0.0, 100.0)
                    .color(theme.accent)
                    .height(64),
                1,
            ),
        ])
        .gap(8),
    )
    .background(theme.panel)
    .border(theme.panel_border)
    .padding(10)
    .shadow(false);

    let footer = Row::new(vec![
        Item::fixed(Text::new("G-MASTER").scale(1).color(theme.text_faint)),
        Item::grow(Spacer::flexible(), 1),
        Item::fixed(
            Text::new("480X480  24 FPS")
                .scale(1)
                .color(theme.text_faint),
        ),
    ])
    .align(Align::Center);

    Box::new(Backdrop::new(
        theme.background_top,
        theme.background_bottom,
        18,
        Column::new(vec![
            Item::fixed(header),
            Item::grow(middle, 1),
            Item::fixed(load_card),
            Item::fixed(footer),
        ])
        .gap(12),
    ))
}

fn stat_card(
    theme: &Theme,
    label: &'static str,
    value: fn(&Sample) -> String,
    unit: &'static str,
    color: Rgba,
    meter: Meter,
    value_scale: u8,
) -> Card {
    Card::new(
        Column::new(vec![
            Item::fixed(Text::new(label).scale(1).color(theme.text_muted)),
            Item::grow(
                Row::new(vec![
                    Item::fixed(Text::dynamic(value).scale(value_scale).color(color)),
                    Item::fixed(Text::new(unit).scale(2).color(theme.text_faint)),
                ])
                .gap(4)
                .align(Align::End),
                1,
            ),
            Item::fixed(meter.track(theme.track)),
        ])
        .gap(6),
    )
    .background(theme.panel)
    .border(theme.panel_border)
    .padding(10)
    .shadow(false)
}

pub(crate) fn clock(theme: &Theme) -> Box<dyn Widget> {
    let header = Row::new(vec![
        Item::fixed(Text::new("G-MASTER").scale(2).color(theme.accent)),
        Item::grow(Spacer::flexible(), 1),
        Item::fixed(Text::new("TIME").scale(1).color(theme.text_faint)),
    ])
    .align(Align::Center);

    let time = FitText::dynamic(|sample| UtcTime::from_unix(sample.wall_secs).hhmm())
        .max_scale(16)
        .min_scale(4)
        .color(theme.text)
        .align(Align::Center);
    let seconds =
        Text::dynamic(|sample| format!("{} SEC", UtcTime::from_unix(sample.wall_secs).seconds()))
            .scale(2)
            .color(theme.accent)
            .align(Align::Center);
    let date = Text::dynamic(|sample| UtcTime::from_unix(sample.wall_secs).date_label())
        .scale(2)
        .color(theme.text_muted)
        .align(Align::Center);

    let stats = Row::new(vec![
        Item::fixed(
            Text::dynamic(|sample| format!("CPU {:.0}%", sample.cpu_percent))
                .scale(1)
                .color(theme.text_muted),
        ),
        Item::grow(Spacer::flexible(), 1),
        Item::fixed(
            Text::dynamic(|sample| format!("{:.0} C", sample.cpu_temp_c))
                .scale(1)
                .color(theme.text_muted),
        ),
        Item::grow(Spacer::flexible(), 1),
        Item::fixed(
            Text::dynamic(|sample| format!("{} RPM", sample.fan_rpm))
                .scale(1)
                .color(theme.text_muted),
        ),
    ])
    .align(Align::Center);

    Box::new(Backdrop::new(
        theme.background_top,
        theme.background_bottom,
        24,
        Column::new(vec![
            Item::fixed(header),
            Item::grow(Spacer::flexible(), 1),
            Item::fixed(
                Text::new("SYSTEM CLOCK")
                    .scale(1)
                    .color(theme.text_faint)
                    .align(Align::Center),
            ),
            Item::fixed(time),
            Item::fixed(seconds),
            Item::fixed(date),
            Item::grow(Spacer::flexible(), 1),
            Item::fixed(stats),
            Item::fixed(Spacer::new(12)),
            Item::fixed(
                Sparkline::new(Series::Cpu)
                    .range(0.0, 100.0)
                    .color(theme.accent)
                    .height(64)
                    .area_alpha(24),
            ),
        ])
        .gap(6)
        .align(Align::Stretch),
    ))
}

pub(crate) fn compact(theme: &Theme) -> Box<dyn Widget> {
    let header = Row::new(vec![
        Item::fixed(Text::new("G-MASTER").scale(2).color(theme.accent)),
        Item::fixed(Text::new("COMPACT").scale(1).color(theme.text_faint)),
        Item::grow(Spacer::flexible(), 1),
        Item::fixed(
            Text::dynamic(|sample| UtcTime::from_unix(sample.wall_secs).hhmm())
                .scale(2)
                .color(theme.text_muted),
        ),
    ])
    .gap(8)
    .align(Align::Center);

    let first_row = Row::new(vec![
        Item::grow(
            tile(
                theme,
                "CPU",
                |sample| format!("{:.0}", sample.cpu_percent),
                "%",
                theme.accent,
                Meter::new(|sample| sample.cpu_percent)
                    .max(100.0)
                    .fill(theme.accent),
            ),
            1,
        ),
        Item::grow(
            tile(
                theme,
                "CPU TEMP",
                |sample| format!("{:.0}", sample.cpu_temp_c),
                "C",
                theme.temp,
                Meter::new(|sample| sample.cpu_temp_c)
                    .max(100.0)
                    .fill(theme.temp)
                    .fill_to(theme.warn),
            ),
            1,
        ),
    ])
    .gap(10)
    .align(Align::Stretch);

    let second_row = Row::new(vec![
        Item::grow(
            tile(
                theme,
                "MEMORY",
                |sample| format!("{:.1}", sample.mem_used_gib),
                "GB",
                theme.memory,
                Meter::new(|sample| sample.mem_fraction() * 100.0)
                    .max(100.0)
                    .fill(theme.memory)
                    .fill_to(theme.accent),
            ),
            1,
        ),
        Item::grow(
            tile(
                theme,
                "FAN",
                |sample| format!("{}", sample.fan_rpm),
                "RPM",
                theme.fan,
                Meter::new(|sample| sample.fan_rpm as f32)
                    .max(2400.0)
                    .fill(theme.fan)
                    .fill_to(theme.memory),
            ),
            1,
        ),
    ])
    .gap(10)
    .align(Align::Stretch);

    let history = Card::new(
        Column::new(vec![
            Item::fixed(
                Row::new(vec![
                    Item::fixed(Text::new("CPU HISTORY").scale(1).color(theme.text_muted)),
                    Item::grow(Spacer::flexible(), 1),
                    Item::fixed(
                        Text::dynamic(|sample| {
                            format!(
                                "AVG {:.0}%  NOW {:.0}%",
                                sample.cpu_average(),
                                sample.cpu_percent
                            )
                        })
                        .scale(1)
                        .color(theme.text_faint),
                    ),
                ])
                .align(Align::Center),
            ),
            Item::grow(
                Sparkline::new(Series::Cpu)
                    .range(0.0, 100.0)
                    .color(theme.accent)
                    .height(48),
                1,
            ),
        ])
        .gap(6),
    )
    .background(theme.panel)
    .border(theme.panel_border)
    .padding(10)
    .shadow(false);

    Box::new(Backdrop::new(
        theme.background_top,
        theme.background_bottom,
        18,
        Column::new(vec![
            Item::fixed(header),
            Item::grow(first_row, 1),
            Item::grow(second_row, 1),
            Item::fixed(history),
            Item::fixed(footer(theme)),
        ])
        .gap(10),
    ))
}

pub(crate) fn dual(theme: &Theme) -> Box<dyn Widget> {
    let header = Row::new(vec![
        Item::fixed(Text::new("G-MASTER").scale(2).color(theme.accent)),
        Item::grow(Spacer::flexible(), 1),
        Item::fixed(Text::new("DUAL").scale(1).color(theme.text_faint)),
    ])
    .align(Align::Center);

    let rings = Row::new(vec![
        Item::grow(
            ring_card(
                theme,
                Ring::new(|sample| sample.cpu_percent, "CPU LOAD")
                    .size(150)
                    .thickness(12)
                    .color(theme.accent)
                    .track(theme.track),
            ),
            1,
        ),
        Item::grow(
            ring_card(
                theme,
                Ring::new(|sample| sample.gpu_percent, "GPU LOAD")
                    .size(150)
                    .thickness(12)
                    .color(theme.memory)
                    .track(theme.track),
            ),
            1,
        ),
    ])
    .gap(12)
    .align(Align::Stretch);

    let temps = Row::new(vec![
        Item::grow(
            tile(
                theme,
                "CPU TEMP",
                |sample| format!("{:.0}", sample.cpu_temp_c),
                "C",
                theme.temp,
                Meter::new(|sample| sample.cpu_temp_c)
                    .max(100.0)
                    .fill(theme.temp)
                    .fill_to(theme.warn),
            ),
            1,
        ),
        Item::grow(
            tile(
                theme,
                "GPU TEMP",
                |sample| format!("{:.0}", sample.gpu_temp_c),
                "C",
                theme.warn,
                Meter::new(|sample| sample.gpu_temp_c)
                    .max(100.0)
                    .fill(theme.warn)
                    .fill_to(theme.temp),
            ),
            1,
        ),
    ])
    .gap(12);

    let history = Card::new(
        Column::new(vec![
            Item::fixed(
                Row::new(vec![
                    Item::fixed(Text::new("GPU HISTORY").scale(1).color(theme.text_muted)),
                    Item::grow(Spacer::flexible(), 1),
                    Item::fixed(
                        Text::dynamic(|sample| format!("AVG {:.0}%", sample.gpu_percent))
                            .scale(1)
                            .color(theme.text_faint),
                    ),
                ])
                .align(Align::Center),
            ),
            Item::grow(
                Sparkline::new(Series::Gpu)
                    .range(0.0, 100.0)
                    .color(theme.memory)
                    .height(48),
                1,
            ),
        ])
        .gap(6),
    )
    .background(theme.panel)
    .border(theme.panel_border)
    .padding(10)
    .shadow(false);

    Box::new(Backdrop::new(
        theme.background_top,
        theme.background_bottom,
        18,
        Column::new(vec![
            Item::fixed(header),
            Item::grow(rings, 1),
            Item::fixed(temps),
            Item::fixed(history),
            Item::fixed(footer(theme)),
        ])
        .gap(10),
    ))
}

fn ring_card(theme: &Theme, ring: Ring) -> Card {
    Card::new(Column::new(vec![
        Item::grow(Spacer::flexible(), 1),
        Item::fixed(ring),
        Item::grow(Spacer::flexible(), 1),
    ]))
    .background(theme.panel)
    .border(theme.panel_border)
    .padding(10)
    .shadow(false)
}

fn tile(
    theme: &Theme,
    label: &'static str,
    value: fn(&Sample) -> String,
    unit: &'static str,
    color: Rgba,
    meter: Meter,
) -> Card {
    Card::new(
        Column::new(vec![
            Item::fixed(Text::new(label).scale(1).color(theme.text_muted)),
            Item::grow(Spacer::flexible(), 1),
            Item::fixed(
                Row::new(vec![
                    Item::fixed(Text::dynamic(value).scale(4).color(color)),
                    Item::fixed(Text::new(unit).scale(2).color(theme.text_faint)),
                ])
                .gap(4)
                .align(Align::End),
            ),
            Item::grow(Spacer::flexible(), 1),
            Item::fixed(meter.track(theme.track).height(4)),
        ])
        .gap(6),
    )
    .background(theme.panel)
    .border(theme.panel_border)
    .padding(10)
    .shadow(false)
}

fn footer(theme: &Theme) -> Row {
    Row::new(vec![
        Item::fixed(Text::new("G-MASTER").scale(1).color(theme.text_faint)),
        Item::grow(Spacer::flexible(), 1),
        Item::fixed(
            Text::new("G-MASTER RUNTIME")
                .scale(1)
                .color(theme.text_faint),
        ),
    ])
    .align(Align::Center)
}

pub(crate) fn minimal(theme: &Theme) -> Box<dyn Widget> {
    let header = Row::new(vec![
        Item::fixed(Text::new("G-MASTER").scale(2).color(theme.accent)),
        Item::grow(Spacer::flexible(), 1),
        Item::fixed(Text::new("MINIMAL").scale(1).color(theme.text_faint)),
    ])
    .align(Align::Center);

    let big_value = Row::new(vec![
        Item::fixed(
            Text::dynamic(|sample| format!("{:.0}", sample.cpu_temp_c))
                .scale(14)
                .color(theme.temp),
        ),
        Item::fixed(Text::new("C").scale(4).color(theme.text_muted)),
    ])
    .gap(8)
    .align(Align::End);

    let footer = Row::new(vec![
        Item::fixed(
            Text::dynamic(|sample| format!("CPU {:.0}%", sample.cpu_percent))
                .scale(1)
                .color(theme.text_muted),
        ),
        Item::grow(Spacer::flexible(), 1),
        Item::fixed(
            Text::dynamic(|sample| format!("FAN {} RPM", sample.fan_rpm))
                .scale(1)
                .color(theme.text_muted),
        ),
    ])
    .align(Align::Center);

    Box::new(Backdrop::new(
        theme.background_top,
        theme.background_bottom,
        24,
        Column::new(vec![
            Item::fixed(header),
            Item::grow(Spacer::flexible(), 1),
            Item::fixed(
                Text::new("CPU TEMPERATURE")
                    .scale(1)
                    .color(theme.text_muted),
            ),
            Item::fixed(big_value),
            Item::fixed(Spacer::new(8)),
            Item::grow(
                Sparkline::new(Series::Cpu)
                    .range(20.0, 100.0)
                    .color(theme.temp)
                    .height(90)
                    .line_width(2)
                    .area_alpha(30),
                1,
            ),
            Item::fixed(Spacer::new(8)),
            Item::fixed(footer),
        ])
        .gap(10),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Size;
    use crate::sample::DemoProvider;

    #[test]
    fn every_scene_renders_opaque_pixels() {
        let catalog = crate::catalog::Catalog::builtin();
        let theme = Theme::dark();
        let sample = DemoProvider::new().sample_at(7.25);
        for name in catalog.scene_names() {
            let canvas = catalog
                .render(name, Size::square(480), &sample, &theme)
                .unwrap();
            assert_eq!(canvas.width(), 480);
            assert!(
                canvas.pixels().iter().all(|pixel| pixel.a == 255),
                "{name} left transparent pixels; the adapter needs an opaque frame"
            );
        }
    }

    #[test]
    fn unknown_scene_is_rejected() {
        let catalog = crate::catalog::Catalog::builtin();
        let theme = Theme::dark();
        let sample = DemoProvider::new().sample_at(1.0);
        assert!(catalog
            .render("nope", Size::square(480), &sample, &theme)
            .is_none());
    }

    #[test]
    fn clock_changes_with_the_wall_clock() {
        let catalog = crate::catalog::Catalog::builtin();
        let theme = Theme::dark();
        let mut sample = DemoProvider::new().sample_at(0.0);
        let a = catalog
            .render("clock", Size::square(480), &sample, &theme)
            .unwrap();
        sample.wall_secs += 61;
        let b = catalog
            .render("clock", Size::square(480), &sample, &theme)
            .unwrap();
        assert_ne!(a.pixels(), b.pixels());
    }

    #[test]
    fn scenes_fit_a_320_panel() {
        let catalog = crate::catalog::Catalog::builtin();
        let theme = Theme::dark();
        let sample = DemoProvider::new().sample_at(3.0);
        for name in catalog.scene_names() {
            let canvas = catalog
                .render(name, crate::geom::Size::square(320), &sample, &theme)
                .unwrap();
            assert_eq!(canvas.size(), crate::geom::Size::square(320));
        }
    }
}
