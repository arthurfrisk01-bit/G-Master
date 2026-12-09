//! Device identity and descriptors.
//!
//! Identification never relies on the brand or product string alone: the USB
//! triple plus the adapter's own rules decide, and the answer carries a
//! confidence instead of a boolean. The same VID/PID can be sold with different
//! firmware, so a match is a claim, not a proof.

use std::fmt;

use crate::capability::DisplayCapabilities;

/// Local, stable id for one physical device (two identical coolers on one box
/// must not collapse into one entry).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeviceId(String);

impl DeviceId {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UsbId {
    pub vid: u16,
    pub pid: u16,
}

impl UsbId {
    pub const fn new(vid: u16, pid: u16) -> Self {
        Self { vid, pid }
    }
}

/// What the enumerator can tell about a device before any driver touches it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceDescriptor {
    pub usb: UsbId,
    pub vendor: String,
    pub model: String,
    /// Interface number the adapter is expected to claim.
    pub interface: u8,
    pub serial: Option<String>,
    /// Firmware revision, when the device exposes one.
    pub revision: Option<String>,
}

impl DeviceDescriptor {
    pub fn new(
        usb: UsbId,
        vendor: impl Into<String>,
        model: impl Into<String>,
        interface: u8,
    ) -> Self {
        Self {
            usb,
            vendor: vendor.into(),
            model: model.into(),
            interface,
            serial: None,
            revision: None,
        }
    }

    pub fn with_serial(mut self, serial: impl Into<String>) -> Self {
        self.serial = Some(serial.into());
        self
    }

    pub fn with_revision(mut self, revision: impl Into<String>) -> Self {
        self.revision = Some(revision.into());
        self
    }

    /// Stable local id: USB triple first, serial only as a tie breaker.
    pub fn local_id(&self) -> DeviceId {
        let mut id = format!(
            "{:04x}:{:04x}/{}",
            self.usb.vid, self.usb.pid, self.interface
        );
        if let Some(serial) = &self.serial {
            id.push('#');
            id.push_str(serial);
        }
        DeviceId::new(id)
    }
}

/// How strongly an adapter claims a descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MatchConfidence {
    /// Parameters inferred from a sibling model. Never advertised as supported.
    Low,
    Medium,
    High,
    /// Confirmed on real hardware (capture or successful display).
    Verified,
}

/// A managed device: descriptor + the adapter that claimed it + what it can do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    pub id: DeviceId,
    pub descriptor: DeviceDescriptor,
    pub adapter: String,
    pub confidence: MatchConfidence,
    pub capabilities: DisplayCapabilities,
    /// True when a mock adapter, not hardware, backs this device.
    pub mock: bool,
}
