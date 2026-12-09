//! Frames and receipts.
//!
//! A frame is already encoded for the panel. The core never compresses, scales
//! or converts: that belongs to the render engine, and staying out of it keeps
//! the core free of image dependencies.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameKind {
    /// Must not be dropped.
    Still,
    /// May be dropped under back pressure.
    Video,
}

/// One encoded frame ready for an adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayFrame {
    pub kind: FrameKind,
    pub bytes: Vec<u8>,
    /// Monotonic per-device sequence number.
    pub seq: u64,
}

impl DisplayFrame {
    pub fn new(kind: FrameKind, bytes: Vec<u8>, seq: u64) -> Self {
        Self { kind, bytes, seq }
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn is_jpeg(&self) -> bool {
        self.bytes.len() >= 2 && self.bytes[0] == 0xFF && self.bytes[1] == 0xD8
    }

    /// Check the frame against what the device claims it accepts.
    pub fn validate_for(&self, caps: &crate::capability::DisplayCapabilities) -> crate::Result<()> {
        if self.bytes.is_empty() {
            return Err(crate::Error::Capability("empty frame".into()));
        }
        if self.bytes.len() > u32::MAX as usize {
            return Err(crate::Error::Capability("frame exceeds 4 GiB".into()));
        }
        if !caps.supports(crate::capability::PixelFormat::Jpeg) && self.is_jpeg() {
            return Err(crate::Error::Capability(
                "device does not accept JPEG frames".into(),
            ));
        }
        Ok(())
    }
}

/// What the adapter reports back after pushing a frame.
///
/// Some displays (write-only panels) never acknowledge a frame, so `accepted`
/// means "every byte was handed to the transport", not "the panel shows it".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameReceipt {
    pub bytes: usize,
    pub packets: usize,
    pub elapsed_us: u128,
    /// False when the adapter cannot know whether the device consumed the frame.
    pub acknowledged: bool,
}

impl FrameReceipt {
    pub fn throughput_kbps(&self) -> f64 {
        if self.elapsed_us == 0 {
            return 0.0;
        }
        (self.bytes as f64 / 1024.0) / (self.elapsed_us as f64 / 1_000_000.0)
    }
}
