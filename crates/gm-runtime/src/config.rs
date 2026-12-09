//! Runtime-wide defaults. Per-device tuning can be added later without
//! touching the worker logic: the worker only reads `RuntimeConfig`.

use std::time::Duration;

/// What happens when a device's frame queue is full.
///
/// A display is a "latest frame wins" sink, so `DropOldest` is the default:
/// showing a stale frame is worse than skipping it. `Still` frames are
/// preferred over `Video` frames when the queue has to discard something.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverflowPolicy {
    /// Drop the oldest queued video frame to make room (default).
    #[default]
    DropOldest,
    /// Reject the incoming frame; the queue keeps what it already has.
    DropNewest,
    /// Block the producer until the worker frees a slot. Only safe for
    /// offline/batch producers — never call this from a UI thread.
    Block,
}

#[derive(Clone, Debug)]
pub struct RuntimeConfig {
    /// Frames buffered per device. Minimum 1.
    pub queue_capacity: usize,
    pub overflow: OverflowPolicy,
    /// Automatically reconnect after a transport/driver failure.
    pub auto_recover: bool,
    /// Give up after this many consecutive failed reconnects.
    pub max_recover_attempts: u32,
    pub backoff_initial: Duration,
    pub backoff_max: Duration,
    /// Re-send the last frame when the queue has been idle this long.
    ///
    /// Some panels revert to their built-in picture when the host stops
    /// pushing, so a real device may need a keep-alive. The 1 s value in
    /// `realtime_display` is *unverified*: the only measured reference is a
    /// ~24 fps official app. `None` disables keep-alive.
    pub keepalive: Option<Duration>,
    /// Worker wake-up granularity; bounds shutdown latency.
    pub tick: Duration,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            queue_capacity: 4,
            overflow: OverflowPolicy::DropOldest,
            auto_recover: true,
            max_recover_attempts: 8,
            backoff_initial: Duration::from_millis(250),
            backoff_max: Duration::from_secs(5),
            keepalive: None,
            // Small enough to preserve a 24 fps producer's frames, large
            // enough that an idle device costs ~100 wake-ups/s.
            tick: Duration::from_millis(10),
        }
    }
}

impl RuntimeConfig {
    /// A preset for a 24 fps realtime flow: keep-alive every second, recover
    /// with exponential backoff. 24 fps is one measured device's rate, not a
    /// platform guarantee.
    pub fn realtime_display() -> Self {
        Self {
            keepalive: Some(Duration::from_secs(1)),
            ..Self::default()
        }
    }

    /// Clamp values that would make the worker spin or allocate unbounded.
    pub(crate) fn normalized(mut self) -> Self {
        self.queue_capacity = self.queue_capacity.max(1);
        self.max_recover_attempts = self.max_recover_attempts.max(1);
        self.tick = self.tick.max(Duration::from_millis(1));
        if self.backoff_initial > self.backoff_max {
            self.backoff_max = self.backoff_initial;
        }
        self
    }
}
