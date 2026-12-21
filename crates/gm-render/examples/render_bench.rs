//! Micro-benchmark for the built-in scenes: render and JPEG encode timings.
//!
//! Run in release mode so the numbers reflect what the runtime ships:
//!
//! ```text
//! cargo run --release -p gm-render --example render_bench
//! cargo run --release -p gm-render --example render_bench -- 480 20
//! ```
//!
//! The first positional argument overrides the panel size (default: 480, 320
//! and 240), the second overrides the iteration count (default: 15). Medians
//! absorb scheduler noise; the pixel hash is a cheap regression anchor for
//! "the optimisation did not change what is drawn".

use std::time::{Duration, Instant};

use gm_render::{Canvas, Catalog, DemoProvider, Size, Theme};

const JPEG_QUALITY: u8 = 82;
const DEFAULT_SIZES: [u32; 3] = [480, 320, 240];
const DEFAULT_ITERATIONS: usize = 15;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

fn fnv_bytes(mut hash: u64, bytes: &[u8]) -> u64 {
    for &byte in bytes {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

fn canvas_hash(canvas: &Canvas) -> u64 {
    let mut hash = FNV_OFFSET;
    for pixel in canvas.pixels() {
        hash = fnv_bytes(hash, &[pixel.r, pixel.g, pixel.b, pixel.a]);
    }
    hash
}

fn median(samples: &mut [Duration]) -> Duration {
    samples.sort_unstable();
    samples[samples.len() / 2]
}

fn mean(samples: &[Duration]) -> Duration {
    let total: Duration = samples.iter().copied().sum();
    total / samples.len() as u32
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn parse_number<T: std::str::FromStr>(raw: &str, what: &str) -> T
where
    T::Err: std::fmt::Display,
{
    raw.parse()
        .unwrap_or_else(|error| panic!("invalid {what} `{raw}`: {error}"))
}

fn main() {
    let mut args = std::env::args().skip(1);
    let sizes = match args.next() {
        Some(raw) => vec![parse_number::<u32>(&raw, "size")],
        None => DEFAULT_SIZES.to_vec(),
    };
    let iterations: usize = match args.next() {
        Some(raw) => parse_number(&raw, "iteration count"),
        None => DEFAULT_ITERATIONS,
    };
    assert!(iterations > 0, "iteration count must be positive");
    assert!(
        sizes.iter().all(|&size| size > 0),
        "panel size must be positive"
    );

    let catalog = Catalog::builtin();
    let theme = Theme::dark();
    let sample = DemoProvider::new().sample_at(7.5);

    println!(
        "{:<10} {:>5} {:>10} {:>10} {:>10} {:>10} {:>10} {:>8} {:>16}",
        "scene",
        "size",
        "render_ms",
        "jpeg_ms",
        "total_ms",
        "mean_ms",
        "min_ms",
        "jpeg_kb",
        "pixel_hash"
    );
    for size in sizes {
        for scene in catalog.scene_names() {
            let panel = Size::square(size);
            // Warm up allocator and any lazy tables before timing.
            let mut canvas = catalog
                .render(scene, panel, &sample, &theme)
                .unwrap_or_else(|| panic!("scene {scene} should render"));
            let mut jpeg = canvas
                .encode_jpeg(JPEG_QUALITY)
                .expect("warm-up JPEG should encode");

            let mut render_times = Vec::with_capacity(iterations);
            let mut jpeg_times = Vec::with_capacity(iterations);
            let mut total_times = Vec::with_capacity(iterations);
            for _ in 0..iterations {
                let start = Instant::now();
                canvas = catalog
                    .render(scene, panel, &sample, &theme)
                    .unwrap_or_else(|| panic!("scene {scene} should render"));
                let rendered = start.elapsed();
                let start = Instant::now();
                jpeg = canvas
                    .encode_jpeg(JPEG_QUALITY)
                    .expect("JPEG should encode");
                let encoded = start.elapsed();
                render_times.push(rendered);
                jpeg_times.push(encoded);
                total_times.push(rendered + encoded);
            }

            let render_median = median(&mut render_times);
            let jpeg_median = median(&mut jpeg_times);
            let total_median = median(&mut total_times);
            let total_mean = mean(&total_times);
            let min_total = total_times.iter().copied().min().unwrap_or_default();
            println!(
                "{:<10} {:>5} {:>10.2} {:>10.2} {:>10.2} {:>10.2} {:>10.2} {:>8.1} {:>16x}",
                scene,
                size,
                millis(render_median),
                millis(jpeg_median),
                millis(total_median),
                millis(total_mean),
                millis(min_total),
                jpeg.len() as f64 / 1024.0,
                canvas_hash(&canvas),
            );
        }
    }
}
