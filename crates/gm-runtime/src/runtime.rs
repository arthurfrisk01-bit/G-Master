//! The supervisor: one worker thread and one bounded queue per device.
//!
//! `gm-core` deliberately owns no threads and never sleeps. This crate is the
//! other half of the boundary: it may block, spawn and retry, but it only ever
//! touches a device through `DeviceManager`, so it cannot bypass an adapter or
//! the state machine.
//!
//! Invariants:
//!
//! - a device is driven by exactly one worker thread, so `DisplayDriver`'s
//!   `&mut self` contract holds without a per-device mutex;
//! - a failure in one worker never blocks another worker or the caller;
//! - queues are bounded, so a dead device cannot grow memory;
//! - `Drop`/`shutdown` stop every worker and release every handle.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use gm_core::device::{DeviceDescriptor, DeviceId};
use gm_core::driver::DriverRegistry;
use gm_core::error::{Error, Result};
use gm_core::frame::DisplayFrame;
use gm_core::manager::DeviceManager;

use crate::config::RuntimeConfig;
use crate::queue::{FrameQueue, PushResult};
use crate::report::{lock, Report, RuntimeSnapshot, SharedReport};

struct Worker {
    queue: Arc<FrameQueue>,
    report: SharedReport,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

/// Owns every device worker. Cheap to keep around; all IO happens off-thread.
pub struct Runtime {
    registry: Arc<DriverRegistry>,
    config: RuntimeConfig,
    devices: BTreeMap<DeviceId, Worker>,
}

impl Runtime {
    pub fn new(registry: DriverRegistry) -> Self {
        Self::with_config(registry, RuntimeConfig::default())
    }

    pub fn with_config(registry: DriverRegistry, config: RuntimeConfig) -> Self {
        Self {
            registry: Arc::new(registry),
            config: config.normalized(),
            devices: BTreeMap::new(),
        }
    }

    pub fn registry(&self) -> &DriverRegistry {
        &self.registry
    }

    pub fn config(&self) -> &RuntimeConfig {
        &self.config
    }

    pub fn len(&self) -> usize {
        self.devices.len()
    }

    pub fn is_empty(&self) -> bool {
        self.devices.is_empty()
    }

    pub fn ids(&self) -> Vec<DeviceId> {
        self.devices.keys().cloned().collect()
    }

    /// Match and connect a device on the caller's thread, then hand it to its
    /// worker. Connecting before spawning keeps "cannot open device" a normal
    /// error at the call site instead of an async surprise.
    pub fn attach(&mut self, descriptor: DeviceDescriptor) -> Result<DeviceId> {
        let selection = self.registry.select(&descriptor).ok_or_else(|| {
            Error::NotFound(format!(
                "{:04x}:{:04x}",
                descriptor.usb.vid, descriptor.usb.pid
            ))
        })?;
        self.attach_with(descriptor, &selection.driver)
    }

    /// Attach with an explicit driver (tests, `--mock`, manual pinning).
    pub fn attach_with(&mut self, descriptor: DeviceDescriptor, driver: &str) -> Result<DeviceId> {
        let id = descriptor.local_id();
        if self.devices.contains_key(&id) {
            return Err(Error::AlreadyKnown(id.to_string()));
        }

        let mut manager = DeviceManager::new((*self.registry).clone());
        manager.claim_with(descriptor, driver)?;
        if let Err(err) = manager.session_mut(&id).and_then(|s| s.connect()) {
            let _ = manager.remove(&id);
            return Err(err);
        }
        let device = manager
            .snapshot_of(&id)
            .ok_or_else(|| Error::NotFound(id.to_string()))?;

        let queue = FrameQueue::new(self.config.queue_capacity, self.config.overflow);
        let report = Arc::new(Mutex::new(Report {
            device,
            pushed: 0,
            dropped: 0,
            recoveries: 0,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));

        let cfg = self.config.clone();
        let worker_id = id.clone();
        let worker_queue = Arc::clone(&queue);
        let worker_report = Arc::clone(&report);
        let worker_stop = Arc::clone(&stop);
        let worker_paused = Arc::clone(&paused);
        let join = thread::Builder::new()
            .name(format!("gm-device-{worker_id}"))
            .spawn(move || {
                worker(
                    manager,
                    worker_id,
                    worker_queue,
                    worker_report,
                    worker_stop,
                    worker_paused,
                    cfg,
                )
            })
            .map_err(|e| Error::Driver(format!("cannot spawn device worker: {e}")))?;

        self.devices.insert(
            id.clone(),
            Worker {
                queue,
                report,
                stop,
                paused,
                join: Some(join),
            },
        );
        Ok(id)
    }

    /// Enqueue a frame. Never blocks except under `OverflowPolicy::Block`.
    pub fn submit(&self, id: &DeviceId, frame: DisplayFrame) -> Result<PushResult> {
        let worker = self
            .devices
            .get(id)
            .ok_or_else(|| Error::NotFound(id.to_string()))?;
        match worker.queue.push(frame) {
            PushResult::Closed => Err(Error::NotReady {
                device: id.to_string(),
                state: "worker stopped".into(),
            }),
            other => Ok(other),
        }
    }

    /// Ask the worker to pause: the state returns to `Ready` and frames are
    /// discarded until `resume`. The device handle stays open.
    pub fn pause(&self, id: &DeviceId) -> Result<()> {
        self.worker(id)?.paused.store(true, Ordering::SeqCst);
        Ok(())
    }

    pub fn resume(&self, id: &DeviceId) -> Result<()> {
        self.worker(id)?.paused.store(false, Ordering::SeqCst);
        Ok(())
    }

    pub fn is_paused(&self, id: &DeviceId) -> Result<bool> {
        Ok(self.worker(id)?.paused.load(Ordering::SeqCst))
    }

    fn worker(&self, id: &DeviceId) -> Result<&Worker> {
        self.devices
            .get(id)
            .ok_or_else(|| Error::NotFound(id.to_string()))
    }

    pub fn snapshot(&self, id: &DeviceId) -> Result<RuntimeSnapshot> {
        Ok(snapshot_of(self.worker(id)?))
    }

    pub fn snapshots(&self) -> Vec<RuntimeSnapshot> {
        self.devices.values().map(snapshot_of).collect()
    }

    /// Stop one device, join its worker and return its final snapshot.
    pub fn detach(&mut self, id: &DeviceId) -> Result<RuntimeSnapshot> {
        let mut worker = self
            .devices
            .remove(id)
            .ok_or_else(|| Error::NotFound(id.to_string()))?;
        worker.stop.store(true, Ordering::SeqCst);
        worker.queue.close();
        if let Some(join) = worker.join.take() {
            let _ = join.join();
        }
        Ok(snapshot_of(&worker))
    }

    /// Stop every worker. Safe to call twice (and from `Drop`).
    pub fn shutdown(&mut self) {
        let ids: Vec<DeviceId> = self.devices.keys().cloned().collect();
        for id in ids {
            let _ = self.detach(&id);
        }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn snapshot_of(worker: &Worker) -> RuntimeSnapshot {
    let report = lock(&worker.report);
    RuntimeSnapshot {
        device: report.device.clone(),
        queue_depth: worker.queue.depth(),
        pushed: report.pushed,
        dropped: report.dropped,
        recoveries: report.recoveries,
    }
}

fn refresh(manager: &DeviceManager, id: &DeviceId, queue: &FrameQueue, report: &SharedReport) {
    let Some(device) = manager.snapshot_of(id) else {
        return;
    };
    let mut report = lock(report);
    report.device = device;
    report.pushed = queue.pushed();
    report.dropped = queue.dropped();
}

fn submit_one(
    manager: &mut DeviceManager,
    id: &DeviceId,
    frame: &DisplayFrame,
    queue: &FrameQueue,
    report: &SharedReport,
) -> Result<()> {
    let result = manager
        .session_mut(id)
        .and_then(|session| session.submit(frame))
        .map(|_| ());
    refresh(manager, id, queue, report);
    result
}

fn attempt_recovery(
    manager: &mut DeviceManager,
    id: &DeviceId,
    queue: &FrameQueue,
    report: &SharedReport,
    stop: &AtomicBool,
    cfg: &RuntimeConfig,
) -> bool {
    let mut backoff = cfg.backoff_initial;
    for _ in 0..cfg.max_recover_attempts {
        if !sleep_interruptible(backoff, stop) {
            return false;
        }
        let result = manager
            .session_mut(id)
            .and_then(|session| session.recover());
        refresh(manager, id, queue, report);
        match result {
            Ok(()) => {
                lock(report).recoveries += 1;
                return true;
            }
            Err(_) => backoff = backoff.saturating_mul(2).min(cfg.backoff_max),
        }
    }
    false
}

/// Sleep in small slices so shutdown does not wait out a 5 s backoff.
fn sleep_interruptible(duration: Duration, stop: &AtomicBool) -> bool {
    let deadline = Instant::now() + duration;
    while Instant::now() < deadline {
        if stop.load(Ordering::SeqCst) {
            return false;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        thread::sleep(remaining.min(Duration::from_millis(10)));
    }
    !stop.load(Ordering::SeqCst)
}

fn park_until_stop(stop: &AtomicBool, tick: Duration) {
    while !stop.load(Ordering::SeqCst) {
        thread::sleep(tick);
    }
}

fn worker(
    mut manager: DeviceManager,
    id: DeviceId,
    queue: Arc<FrameQueue>,
    report: SharedReport,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    cfg: RuntimeConfig,
) {
    let mut pending: VecDeque<DisplayFrame> = VecDeque::new();
    let mut last_frame: Option<DisplayFrame> = None;
    let mut last_submit = Instant::now();
    let mut needs_recover = false;
    let mut was_paused = false;
    // Consecutive recoveries without a successful frame. A permanently broken
    // device must not reconnect forever.
    let mut failure_streak: u32 = 0;

    while !stop.load(Ordering::SeqCst) {
        if paused.load(Ordering::SeqCst) {
            queue.discard_all();
            pending.clear();
            if !was_paused {
                if let Ok(session) = manager.session_mut(&id) {
                    let _ = session.pause();
                }
                was_paused = true;
                refresh(&manager, &id, &queue, &report);
            }
            thread::sleep(cfg.tick);
            continue;
        }
        was_paused = false;

        if needs_recover {
            failure_streak += 1;
            if !cfg.auto_recover
                || failure_streak > cfg.max_recover_attempts
                || !attempt_recovery(&mut manager, &id, &queue, &report, &stop, &cfg)
            {
                // Park the device in Error: the handle stays open for
                // diagnostics, new frames are refused instead of looping.
                queue.close();
                park_until_stop(&stop, cfg.tick);
                break;
            }
            needs_recover = false;
            last_submit = Instant::now();
            continue;
        }

        let next = if let Some(frame) = pending.pop_front() {
            Some(frame)
        } else {
            let mut batch = queue.pop_batch(cfg.tick).into_iter();
            let first = batch.next();
            if first.is_some() {
                pending.extend(batch);
            }
            first
        };
        let Some(frame) = next else {
            if cfg
                .keepalive
                .map(|interval| last_submit.elapsed() >= interval)
                .unwrap_or(false)
            {
                let can_send = manager
                    .session(&id)
                    .map(|session| session.state().accepts_frames())
                    .unwrap_or(false);
                if can_send {
                    if let Some(frame) = last_frame.clone() {
                        match submit_one(&mut manager, &id, &frame, &queue, &report) {
                            Ok(()) => last_submit = Instant::now(),
                            Err(_) => needs_recover = true,
                        }
                    }
                }
            }
            continue;
        };

        last_frame = Some(frame.clone());
        match submit_one(&mut manager, &id, &frame, &queue, &report) {
            Ok(()) => {
                last_submit = Instant::now();
                failure_streak = 0;
            }
            Err(_) => needs_recover = true,
        }
    }

    if let Ok(session) = manager.session_mut(&id) {
        let _ = session.disconnect();
    }
    refresh(&manager, &id, &queue, &report);
    queue.close();
}
