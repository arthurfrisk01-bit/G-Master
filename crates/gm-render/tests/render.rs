//! End-to-end rendering checks: the same pipeline the CLI and the runtime use,
//! asserted on real encoded bytes rather than on internal counters.

use gm_render::{Catalog, DemoProvider, Size, Theme};

fn jpeg_dimensions(data: &[u8]) -> Option<(u16, u16)> {
    assert_eq!(&data[..2], [0xFF, 0xD8], "missing SOI");
    let mut index = 2;
    while index + 4 <= data.len() {
        if data[index] != 0xFF {
            index += 1;
            continue;
        }
        let marker = data[index + 1];
        if marker == 0xD8 || marker == 0xD9 {
            index += 2;
            continue;
        }
        let length = u16::from_be_bytes([data[index + 2], data[index + 3]]) as usize;
        // SOF0..SOF3 carry the frame size.
        if (0xC0..=0xC3).contains(&marker) {
            let height = u16::from_be_bytes([data[index + 5], data[index + 6]]);
            let width = u16::from_be_bytes([data[index + 7], data[index + 8]]);
            return Some((width, height));
        }
        index += 2 + length;
    }
    None
}

#[test]
fn dashboard_encodes_a_480_square_jpeg() {
    let theme = Theme::dark();
    let catalog = Catalog::builtin();
    let sample = DemoProvider::new().sample_at(7.5);
    let canvas = catalog
        .render("dashboard", Size::square(480), &sample, &theme)
        .unwrap();
    let jpeg = canvas.encode_jpeg(82).unwrap();

    assert_eq!(jpeg_dimensions(&jpeg), Some((480, 480)));
    assert_eq!(&jpeg[jpeg.len() - 2..], [0xFF, 0xD9], "missing EOI");
    // A dashboard frame must stay well under the driver/frame budget.
    assert!(
        jpeg.len() < 120 * 1024,
        "frame grew to {} bytes; check the scene for noise",
        jpeg.len()
    );
}

#[test]
fn rendering_is_deterministic_for_a_given_sample() {
    let theme = Theme::dark();
    let provider = DemoProvider::new();
    let sample = provider.sample_at(3.25);

    let catalog = Catalog::builtin();
    let first = catalog
        .render("dashboard", Size::square(480), &sample, &theme)
        .unwrap();
    let second = catalog
        .render("dashboard", Size::square(480), &sample, &theme)
        .unwrap();
    assert_eq!(first.pixels(), second.pixels());
    assert_eq!(
        first.encode_jpeg(82).unwrap(),
        second.encode_jpeg(82).unwrap()
    );
}

#[test]
fn another_sample_changes_the_frame() {
    let theme = Theme::dark();
    let provider = DemoProvider::new();
    let catalog = Catalog::builtin();
    let a = catalog
        .render(
            "dashboard",
            Size::square(480),
            &provider.sample_at(1.0),
            &theme,
        )
        .unwrap();
    let b = catalog
        .render(
            "dashboard",
            Size::square(480),
            &provider.sample_at(19.0),
            &theme,
        )
        .unwrap();
    assert_ne!(a.pixels(), b.pixels());
}

#[test]
fn png_round_trips_through_the_decoder() {
    let theme = Theme::dark();
    let sample = DemoProvider::new().sample_at(11.0);
    let canvas = Catalog::builtin()
        .render("minimal", Size::square(320), &sample, &theme)
        .unwrap();
    let png = canvas.encode_png().unwrap();

    let decoder = png::Decoder::new(std::io::Cursor::new(&png));
    let mut reader = decoder.read_info().unwrap();
    let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buffer).unwrap();

    assert_eq!((info.width, info.height), (320, 320));
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert!(buffer.chunks_exact(4).all(|pixel| pixel[3] == 255));
}

#[test]
fn a_rendered_frame_passes_the_core_frame_contract() {
    use gm_core::capability::DisplayCapabilities;
    use gm_core::frame::{DisplayFrame, FrameKind};

    let theme = Theme::dark();
    let sample = DemoProvider::new().sample_at(5.0);
    let canvas = Catalog::builtin()
        .render("dashboard", Size::square(480), &sample, &theme)
        .unwrap();
    let frame = DisplayFrame::new(FrameKind::Video, canvas.encode_jpeg(82).unwrap(), 1);

    let caps = DisplayCapabilities::jpeg_panel(480, 480, 24);
    frame.validate_for(&caps).unwrap();
    assert!(frame.is_jpeg());
}
