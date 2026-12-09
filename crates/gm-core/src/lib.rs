//! # gm-core
//!
//! G-Master runtime core: the half of the platform that knows nothing about
//! USB, Windows, files or threads.
//!
//! Adapters depend on this crate. The desktop UI never does — it talks to the
//! runtime over IPC. Keeping that rule means the same core can be tested with a
//! mock adapter on CI and driven by a real one on a machine with hardware.
//!
//! ```text
//! DeviceDescriptor -> DriverRegistry -> DisplayDriver
//!                          |
//!                    DeviceManager (per-device state and isolation)
//! ```

pub mod capability;
pub mod device;
pub mod driver;
pub mod error;
pub mod frame;
pub mod manager;

#[cfg(any(test, feature = "testing"))]
pub mod mock;

pub use capability::{DisplayCapabilities, PixelFormat};
pub use device::{DeviceDescriptor, DeviceId, DeviceInfo, MatchConfidence, UsbId};
pub use driver::{DisplayDriver, DriverFactory, DriverRegistry, MatchResult, Selection};
pub use error::{Error, Result};
pub use frame::{DisplayFrame, FrameKind, FrameReceipt};
pub use manager::{DeviceManager, DeviceSession, DeviceState};
