//! The adapter contract.
//!
//! An adapter owns everything device specific: handshake, initialisation
//! commands, framing, checksums, packetisation. The runtime only ever sees
//! `DisplayCapabilities`, `DisplayFrame` and `FrameReceipt`.
//!
//! Adding a device must never require touching this trait. If it does, the
//! abstraction is wrong.

use std::sync::Arc;

use crate::capability::DisplayCapabilities;
use crate::device::{DeviceDescriptor, MatchConfidence};
use crate::error::{Error, Result};
use crate::frame::{DisplayFrame, FrameReceipt};

/// How well a driver claims a descriptor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchResult {
    pub driver: String,
    pub confidence: MatchConfidence,
    /// Human readable reason, surfaced in diagnostics.
    pub reason: String,
}

impl MatchResult {
    pub fn new(
        driver: impl Into<String>,
        confidence: MatchConfidence,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            driver: driver.into(),
            confidence,
            reason: reason.into(),
        }
    }
}

/// Which driver won, and how sure it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub driver: String,
    pub confidence: MatchConfidence,
    /// True when more than one driver claimed the device.
    pub contested: bool,
}

/// Builds a fresh driver instance. Kept separate from `DisplayDriver` so a
/// manager can hold factories while devices are opened and closed.
pub trait DriverFactory: Send + Sync {
    fn name(&self) -> &str;

    fn matches(&self, descriptor: &DeviceDescriptor) -> Option<MatchResult>;

    fn create(&self) -> Box<dyn DisplayDriver>;

    /// True only for in-memory test drivers. The runtime uses this to keep
    /// "mock passed" from ever being presented as "hardware verified".
    fn is_mock(&self) -> bool {
        false
    }
}

/// One open device.
///
/// Every method is &mut self: a device has exactly one command stream, and the
/// manager guarantees a device is only driven by one task at a time.
pub trait DisplayDriver: Send {
    fn name(&self) -> &str;

    /// Open the device. Must be idempotent-safe to call once per session.
    fn connect(&mut self, descriptor: &DeviceDescriptor) -> Result<()>;

    /// What the panel can do. Called after `connect`.
    fn capabilities(&self) -> Result<DisplayCapabilities>;

    /// Per-session initialisation, called once after `connect` and again after
    /// every reconnect. Must not be called per frame.
    fn begin_session(&mut self) -> Result<()>;

    /// Push one encoded frame.
    fn submit(&mut self, frame: &DisplayFrame) -> Result<FrameReceipt>;

    /// Drop the device handle. Must be safe to call in every state.
    fn disconnect(&mut self) -> Result<()>;

    /// Send a driver-level command. Adapters that have no command channel
    /// return `Error::Unsupported` here — the UI must never bypass this.
    fn command(&mut self, _name: &str, _payload: &[u8]) -> Result<Vec<u8>> {
        Err(Error::Unsupported("command".into()))
    }
}

/// All adapters known to this runtime, in registration order.
///
/// Factories are held behind `Arc` so a registry can be cheaply cloned into a
/// per-device worker (M3) while the caller keeps its own handle for match
/// diagnostics and future hot-reload.
#[derive(Default, Clone)]
pub struct DriverRegistry {
    factories: Vec<Arc<dyn DriverFactory>>,
}

impl DriverRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, factory: Box<dyn DriverFactory>) -> &mut Self {
        self.factories.push(Arc::from(factory));
        self
    }

    /// Register an already shared factory. Useful when the same instance must
    /// observe calls from several device workers (e.g. fault injection).
    pub fn register_shared(&mut self, factory: Arc<dyn DriverFactory>) -> &mut Self {
        self.factories.push(factory);
        self
    }

    pub fn len(&self) -> usize {
        self.factories.len()
    }

    pub fn is_empty(&self) -> bool {
        self.factories.is_empty()
    }

    pub fn names(&self) -> Vec<&str> {
        self.factories.iter().map(|f| f.name()).collect()
    }

    /// All claims for a descriptor, strongest first.
    pub fn matches(&self, descriptor: &DeviceDescriptor) -> Vec<MatchResult> {
        let mut out: Vec<MatchResult> = self
            .factories
            .iter()
            .filter_map(|f| f.matches(descriptor))
            .collect();
        out.sort_by(|a, b| {
            b.confidence
                .cmp(&a.confidence)
                .then(a.driver.cmp(&b.driver))
        });
        out
    }

    /// Pick the strongest claim. Ties break on registration order so the result
    /// is deterministic.
    pub fn select(&self, descriptor: &DeviceDescriptor) -> Option<Selection> {
        let claims = self.matches(descriptor);
        let best = claims.first()?;
        Some(Selection {
            driver: best.driver.clone(),
            confidence: best.confidence,
            contested: claims.len() > 1,
        })
    }

    /// Whether the named factory is a mock/test driver.
    pub fn is_mock(&self, name: &str) -> bool {
        self.factories
            .iter()
            .find(|f| f.name() == name)
            .map(|f| f.is_mock())
            .unwrap_or(false)
    }

    /// Instantiate the chosen driver.
    pub fn create(&self, name: &str) -> Option<Box<dyn DisplayDriver>> {
        self.factories
            .iter()
            .find(|f| f.name() == name)
            .map(|f| f.create())
    }
}
