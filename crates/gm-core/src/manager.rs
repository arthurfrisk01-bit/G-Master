//! Device lifecycle.
//!
//! One `DeviceSession` per physical device: its descriptor, its driver, its
//! state, its last error. A failure in one session never changes another
//! session, and the manager never blocks on IO — it only calls one driver at a
//! time, from the caller's thread.
//!
//! ```text
//! Discovered -> Matched -> Connecting -> Initializing -> Ready -> Streaming
//!                                       |                |         |
//!                                       +---- Error <----+---------+
//!                                                |
//!                                           Recovering -> Connecting
//! ```
//!
//! `Disconnecting` and `Disconnected` are reachable from every live state.

use std::collections::BTreeMap;

use crate::capability::DisplayCapabilities;
use crate::device::{DeviceDescriptor, DeviceId, DeviceInfo, MatchConfidence};
use crate::driver::{DisplayDriver, DriverRegistry, Selection};
use crate::error::{Error, Result};
use crate::frame::{DisplayFrame, FrameReceipt};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceState {
    /// Enumerated, not claimed yet.
    Discovered,
    /// A driver claimed it, nothing opened.
    Matched,
    /// Opening the handle.
    Connecting,
    /// Handle open, running the session handshake.
    Initializing,
    /// Handshake done, can accept frames.
    Ready,
    /// Frames pushed, stays until stopped.
    Streaming,
    /// Releasing the handle.
    Disconnecting,
    /// Handle released on purpose.
    Disconnected,
    /// Something failed; `last_error` says what.
    Error,
    /// Backoff before a reconnect attempt.
    Recovering,
}

impl DeviceState {
    /// States in which a device may accept a frame.
    pub fn accepts_frames(self) -> bool {
        matches!(self, DeviceState::Ready | DeviceState::Streaming)
    }

    /// States that hold an open handle.
    pub fn holds_handle(self) -> bool {
        matches!(
            self,
            DeviceState::Initializing
                | DeviceState::Ready
                | DeviceState::Streaming
                | DeviceState::Error
        )
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, DeviceState::Disconnected)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            DeviceState::Discovered => "discovered",
            DeviceState::Matched => "matched",
            DeviceState::Connecting => "connecting",
            DeviceState::Initializing => "initializing",
            DeviceState::Ready => "ready",
            DeviceState::Streaming => "streaming",
            DeviceState::Disconnecting => "disconnecting",
            DeviceState::Disconnected => "disconnected",
            DeviceState::Error => "error",
            DeviceState::Recovering => "recovering",
        }
    }

    /// Allowed successor states. Keeping this explicit is what stops the
    /// manager from silently accepting nonsense like Discovered -> Streaming.
    pub fn allows(self, next: DeviceState) -> bool {
        use DeviceState::*;
        match self {
            Discovered => matches!(next, Matched | Disconnecting | Error),
            Matched => matches!(next, Connecting | Disconnecting | Error),
            Connecting => matches!(next, Initializing | Error | Disconnecting),
            Initializing => matches!(next, Ready | Error | Disconnecting),
            Ready => matches!(next, Streaming | Initializing | Disconnecting | Error),
            Streaming => matches!(next, Ready | Initializing | Disconnecting | Error),
            Disconnecting => matches!(next, Disconnected | Error),
            Disconnected => matches!(next, Connecting | Recovering),
            Error => matches!(next, Recovering | Disconnecting | Connecting),
            Recovering => matches!(next, Connecting | Disconnecting | Error),
        }
    }
}

/// One state change, kept for diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateChange {
    pub from: DeviceState,
    pub to: DeviceState,
}

/// A managed device.
pub struct DeviceSession {
    info: DeviceInfo,
    driver: Box<dyn DisplayDriver>,
    state: DeviceState,
    last_error: Option<String>,
    history: Vec<StateChange>,
    frames: u64,
    bytes: u64,
}

impl DeviceSession {
    pub fn info(&self) -> &DeviceInfo {
        &self.info
    }

    pub fn state(&self) -> DeviceState {
        self.state
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn history(&self) -> &[StateChange] {
        &self.history
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    pub fn capabilities(&self) -> &DisplayCapabilities {
        &self.info.capabilities
    }

    fn transition(&mut self, next: DeviceState) -> Result<()> {
        if self.state == next {
            return Ok(());
        }
        if !self.state.allows(next) {
            return Err(Error::NotReady {
                device: self.info.id.to_string(),
                state: format!("{} -> {}", self.state.as_str(), next.as_str()),
            });
        }
        self.history.push(StateChange {
            from: self.state,
            to: next,
        });
        self.state = next;
        Ok(())
    }

    fn fail(&mut self, err: &Error) {
        self.last_error = Some(err.to_string());
        // Error is reachable from every live state; from Disconnected we stay put.
        if self.state.allows(DeviceState::Error) {
            let _ = self.transition(DeviceState::Error);
        }
    }

    /// Open the handle and run the session handshake.
    pub fn connect(&mut self) -> Result<()> {
        self.transition(DeviceState::Connecting)?;
        if let Err(e) = self.driver.connect(&self.info.descriptor) {
            self.fail(&e);
            return Err(e);
        }
        if let Err(e) = self.transition(DeviceState::Initializing) {
            let _ = self.driver.disconnect();
            self.fail(&e);
            return Err(e);
        }
        if let Err(e) = self.driver.begin_session() {
            let _ = self.driver.disconnect();
            self.fail(&e);
            return Err(e);
        }
        let caps = match self.driver.capabilities() {
            Ok(c) => c,
            Err(e) => {
                let _ = self.driver.disconnect();
                self.fail(&e);
                return Err(e);
            }
        };
        if let Err(e) = caps.validate() {
            let _ = self.driver.disconnect();
            self.fail(&e);
            return Err(e);
        }
        self.info.capabilities = caps;
        self.last_error = None;
        self.transition(DeviceState::Ready)
    }

    /// Push one frame. Refuses frames in states that cannot take them.
    pub fn submit(&mut self, frame: &DisplayFrame) -> Result<FrameReceipt> {
        if !self.state.accepts_frames() {
            return Err(Error::NotReady {
                device: self.info.id.to_string(),
                state: self.state.as_str().to_string(),
            });
        }
        frame.validate_for(&self.info.capabilities)?;
        let receipt = match self.driver.submit(frame) {
            Ok(r) => r,
            Err(e) => {
                self.fail(&e);
                return Err(e);
            }
        };
        if self.state == DeviceState::Ready {
            self.transition(DeviceState::Streaming)?;
        }
        self.frames += 1;
        self.bytes += receipt.bytes as u64;
        Ok(receipt)
    }

    /// Stop pushing, keep the handle. Used when a stream is paused.
    pub fn pause(&mut self) -> Result<()> {
        self.transition(DeviceState::Ready)
    }

    /// Attempt a recovery: leave Error, reconnect, re-run the handshake.
    pub fn recover(&mut self) -> Result<()> {
        if self.state != DeviceState::Error {
            return Err(Error::NotReady {
                device: self.info.id.to_string(),
                state: self.state.as_str().to_string(),
            });
        }
        self.transition(DeviceState::Recovering)?;
        let _ = self.driver.disconnect();
        self.connect()
    }

    /// Release the handle. Safe from any state.
    pub fn disconnect(&mut self) -> Result<()> {
        if self.state == DeviceState::Disconnected {
            return Ok(());
        }
        let _ = self.transition(DeviceState::Disconnecting);
        let result = self.driver.disconnect();
        let _ = self.transition(DeviceState::Disconnected);
        result
    }

    /// Driver-level command. Never exposes raw USB to callers outside an adapter.
    pub fn command(&mut self, name: &str, payload: &[u8]) -> Result<Vec<u8>> {
        if !self.state.accepts_frames() {
            return Err(Error::NotReady {
                device: self.info.id.to_string(),
                state: self.state.as_str().to_string(),
            });
        }
        self.driver.command(name, payload)
    }
}

/// Owns every session. Deliberately single-threaded: callers on different
/// threads must wrap it, and the isolated per-device state means one bad device
/// cannot poison the rest.
pub struct DeviceManager {
    registry: DriverRegistry,
    sessions: BTreeMap<DeviceId, DeviceSession>,
}

impl DeviceManager {
    pub fn new(registry: DriverRegistry) -> Self {
        Self {
            registry,
            sessions: BTreeMap::new(),
        }
    }

    pub fn registry(&self) -> &DriverRegistry {
        &self.registry
    }

    /// Match a descriptor against the registry without opening anything.
    pub fn claim(&mut self, descriptor: DeviceDescriptor) -> Result<DeviceId> {
        let selection = self.registry.select(&descriptor).ok_or_else(|| {
            Error::NotFound(format!(
                "{:04x}:{:04x}",
                descriptor.usb.vid, descriptor.usb.pid
            ))
        })?;
        self.claim_with_selection(descriptor, &selection)
    }

    /// Claim with an explicit driver override. Used by tests, `--mock` runs
    /// and manual driver pinning in the UI; normal callers use `claim`.
    pub fn claim_with(&mut self, descriptor: DeviceDescriptor, driver: &str) -> Result<DeviceId> {
        let match_result = self
            .registry
            .matches(&descriptor)
            .into_iter()
            .find(|m| m.driver == driver)
            .ok_or_else(|| Error::NotFound(driver.to_string()))?;
        self.claim_with_selection(
            descriptor,
            &Selection {
                driver: match_result.driver,
                confidence: match_result.confidence,
                contested: false,
            },
        )
    }

    fn claim_with_selection(
        &mut self,
        descriptor: DeviceDescriptor,
        selection: &Selection,
    ) -> Result<DeviceId> {
        let id = descriptor.local_id();
        if self.sessions.contains_key(&id) {
            return Err(Error::AlreadyKnown(id.to_string()));
        }
        let driver = self
            .registry
            .create(&selection.driver)
            .ok_or_else(|| Error::NotFound(selection.driver.clone()))?;
        let caps = DisplayCapabilities::jpeg_panel(1, 1, 1);
        let session = DeviceSession {
            info: DeviceInfo {
                id: id.clone(),
                descriptor,
                adapter: selection.driver.clone(),
                confidence: selection.confidence,
                capabilities: caps,
                mock: self.registry.is_mock(&selection.driver),
            },
            driver,
            state: DeviceState::Discovered,
            last_error: None,
            history: Vec::new(),
            frames: 0,
            bytes: 0,
        };
        self.sessions.insert(id.clone(), session);
        let session = self.sessions.get_mut(&id).expect("just inserted");
        session.transition(DeviceState::Matched)?;
        Ok(id)
    }

    /// Claim then connect in one step.
    pub fn attach(&mut self, descriptor: DeviceDescriptor) -> Result<DeviceId> {
        let id = self.claim(descriptor)?;
        self.session_mut(&id)?.connect()?;
        Ok(id)
    }

    pub fn session(&self, id: &DeviceId) -> Option<&DeviceSession> {
        self.sessions.get(id)
    }

    pub fn session_mut(&mut self, id: &DeviceId) -> Result<&mut DeviceSession> {
        self.sessions
            .get_mut(id)
            .ok_or_else(|| Error::NotFound(id.to_string()))
    }

    pub fn ids(&self) -> Vec<DeviceId> {
        self.sessions.keys().cloned().collect()
    }

    pub fn info(&self) -> Vec<DeviceInfo> {
        self.sessions.values().map(|s| s.info.clone()).collect()
    }

    /// Snapshot of one device, for per-device workers that do not want to
    /// clone every sibling's counters on each frame.
    pub fn snapshot_of(&self, id: &DeviceId) -> Option<DeviceSnapshot> {
        self.sessions.get(id).map(|s| DeviceSnapshot {
            id: s.info.id.clone(),
            adapter: s.info.adapter.clone(),
            model: s.info.descriptor.model.clone(),
            confidence: s.info.confidence,
            mock: s.info.mock,
            state: s.state,
            frames: s.frames,
            bytes: s.bytes,
            last_error: s.last_error.clone(),
        })
    }

    /// Snapshot for the UI / IPC contract.
    pub fn snapshot(&self) -> Vec<DeviceSnapshot> {
        self.sessions
            .values()
            .map(|s| DeviceSnapshot {
                id: s.info.id.clone(),
                adapter: s.info.adapter.clone(),
                model: s.info.descriptor.model.clone(),
                confidence: s.info.confidence,
                mock: s.info.mock,
                state: s.state,
                frames: s.frames,
                bytes: s.bytes,
                last_error: s.last_error.clone(),
            })
            .collect()
    }

    pub fn disconnect_all(&mut self) {
        for session in self.sessions.values_mut() {
            let _ = session.disconnect();
        }
    }

    pub fn remove(&mut self, id: &DeviceId) -> Result<()> {
        if let Some(mut session) = self.sessions.remove(id) {
            let _ = session.disconnect();
            Ok(())
        } else {
            Err(Error::NotFound(id.to_string()))
        }
    }
}

/// Flattened view of a device for the IPC layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceSnapshot {
    pub id: DeviceId,
    pub adapter: String,
    pub model: String,
    pub confidence: MatchConfidence,
    /// True when a mock adapter backs this device; never present it as hardware.
    pub mock: bool,
    pub state: DeviceState,
    pub frames: u64,
    pub bytes: u64,
    pub last_error: Option<String>,
}
