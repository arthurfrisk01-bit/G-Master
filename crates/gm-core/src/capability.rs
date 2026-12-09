//! What a device can do, as reported by its adapter.
//!
//! Rules that keep this honest:
//! - `max_fps` must come from a measurement or from reliable vendor material,
//!   never from the panel size or the controller model.
//! - `partial_update` and `video` are opt-in flags, not inferred defaults.
//! - Anything unmeasured is marked `unverified` instead of being rounded up to
//!   "supported".

use crate::error::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    /// 16-bit RGB, packed 5-6-5.
    Rgb565,
    /// 24-bit packed RGB.
    Rgb888,
    /// The device decodes JPEG itself; the host only compresses and ships it.
    Jpeg,
}

impl PixelFormat {
    pub fn is_encoded(self) -> bool {
        matches!(self, PixelFormat::Jpeg)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayCapabilities {
    pub schema_version: u16,
    pub width: u16,
    pub height: u16,
    pub formats: Vec<PixelFormat>,
    /// Rotations the panel accepts.
    pub orientation: Vec<u16>,
    pub preferred_fps: u32,
    /// Measured or documented ceiling. Zero means "unknown", not "unlimited".
    pub max_fps: u32,
    pub supports_partial_update: bool,
    pub still_image: bool,
    pub animation: bool,
    pub video: bool,
    pub brightness: bool,
    /// Set when at least one field above is a guess rather than a measurement.
    pub unverified: bool,
}

impl DisplayCapabilities {
    pub const SCHEMA_VERSION: u16 = 1;

    /// Capabilities for a JPEG-passthrough panel measured on real hardware.
    pub fn jpeg_panel(width: u16, height: u16, max_fps: u32) -> Self {
        Self {
            schema_version: Self::SCHEMA_VERSION,
            width,
            height,
            formats: vec![PixelFormat::Jpeg],
            orientation: vec![0],
            preferred_fps: max_fps.min(24),
            max_fps,
            supports_partial_update: false,
            still_image: true,
            animation: true,
            video: false,
            brightness: false,
            unverified: false,
        }
    }

    /// Same panel, but the numbers are inherited from a sibling model.
    pub fn unverified(mut self) -> Self {
        self.unverified = true;
        self
    }

    /// Reject nonsense before it reaches a frame queue.
    pub fn validate(&self) -> Result<()> {
        if self.schema_version != Self::SCHEMA_VERSION {
            return Err(Error::Capability(format!(
                "unsupported schema_version {}",
                self.schema_version
            )));
        }
        if self.width == 0 || self.height == 0 {
            return Err(Error::Capability("panel must have a non-zero size".into()));
        }
        if self.formats.is_empty() {
            return Err(Error::Capability(
                "panel must declare a pixel format".into(),
            ));
        }
        if self.max_fps == 0 {
            return Err(Error::Capability(
                "max_fps must be measured, not zero".into(),
            ));
        }
        if self.preferred_fps > self.max_fps {
            return Err(Error::Capability(
                "preferred_fps must not exceed max_fps".into(),
            ));
        }
        if self.video && !self.animation {
            return Err(Error::Capability("video implies animation".into()));
        }
        Ok(())
    }

    pub fn supports(&self, format: PixelFormat) -> bool {
        self.formats.contains(&format)
    }

    pub fn supports_rotation(&self, degrees: u16) -> bool {
        self.orientation.contains(&degrees)
    }
}
