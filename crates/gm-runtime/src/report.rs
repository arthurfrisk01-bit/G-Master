//! Per-device status shared between the worker thread and the caller.

use std::sync::{Arc, Mutex};

use gm_core::manager::DeviceSnapshot;

/// A device as seen at one instant, including runtime (not driver) counters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeSnapshot {
    /// Driver-level view: state, frames, bytes, last error.
    pub device: DeviceSnapshot,
    /// Frames currently waiting to be submitted.
    pub queue_depth: usize,
    /// Frames accepted into the queue over the device's lifetime.
    pub pushed: u64,
    /// Frames discarded (queue overflow, skipped stale video, paused).
    pub dropped: u64,
    /// Successful reconnects after an error.
    pub recoveries: u64,
}

pub(crate) struct Report {
    pub device: DeviceSnapshot,
    pub pushed: u64,
    pub dropped: u64,
    pub recoveries: u64,
}

pub(crate) type SharedReport = Arc<Mutex<Report>>;

pub(crate) fn lock(report: &SharedReport) -> std::sync::MutexGuard<'_, Report> {
    report.lock().unwrap_or_else(|e| e.into_inner())
}
