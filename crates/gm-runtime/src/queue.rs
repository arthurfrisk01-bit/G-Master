//! One bounded frame queue per device.
//!
//! Semantics that matter for a display sink:
//!
//! - the queue is **bounded**, so a stalled device cannot grow memory;
//! - the consumer takes a *batch*: every queued `Still` frame is kept, the
//!   older `Video` frames are skipped in favour of the newest one;
//! - overflow is policy-driven (`DropOldest` prefers dropping video frames);
//! - `close()` wakes both producers and the consumer so shutdown cannot hang.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use gm_core::frame::{DisplayFrame, FrameKind};

use crate::config::OverflowPolicy;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushResult {
    /// Stored as-is.
    Queued,
    /// Stored, but an older video frame was discarded to make room.
    DroppedOldest,
    /// Rejected; an older frame is still queued.
    DroppedNewest,
    /// The worker is gone; the frame will never be displayed.
    Closed,
}

struct Inner {
    frames: VecDeque<DisplayFrame>,
    capacity: usize,
    policy: OverflowPolicy,
    closed: bool,
    pushed: u64,
    dropped: u64,
}

pub(crate) struct FrameQueue {
    inner: Mutex<Inner>,
    space: Condvar,
}

impl FrameQueue {
    pub fn new(capacity: usize, policy: OverflowPolicy) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Inner {
                frames: VecDeque::new(),
                capacity: capacity.max(1),
                policy,
                closed: false,
                pushed: 0,
                dropped: 0,
            }),
            space: Condvar::new(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn push(&self, frame: DisplayFrame) -> PushResult {
        let mut inner = self.lock();
        loop {
            if inner.closed {
                return PushResult::Closed;
            }
            if inner.frames.len() < inner.capacity {
                inner.frames.push_back(frame);
                inner.pushed += 1;
                self.space.notify_all();
                return PushResult::Queued;
            }
            match inner.policy {
                OverflowPolicy::DropOldest => {
                    drop_oldest(&mut inner.frames);
                    inner.dropped += 1;
                    inner.frames.push_back(frame);
                    inner.pushed += 1;
                    self.space.notify_all();
                    return PushResult::DroppedOldest;
                }
                OverflowPolicy::DropNewest => {
                    inner.dropped += 1;
                    return PushResult::DroppedNewest;
                }
                OverflowPolicy::Block => {
                    inner = self.space.wait(inner).unwrap_or_else(|e| e.into_inner());
                }
            }
        }
    }

    /// Wait up to `timeout` for at least one frame, then drain the queue.
    ///
    /// Returns every queued `Still` frame plus the newest `Video` frame.
    /// Older video frames are counted as dropped. An empty result means the
    /// queue was closed (worker should stop) or the tick elapsed with no frame.
    pub fn pop_batch(&self, timeout: Duration) -> Vec<DisplayFrame> {
        let deadline = Instant::now() + timeout;
        let mut inner = self.lock();
        while inner.frames.is_empty() && !inner.closed {
            let now = Instant::now();
            if now >= deadline {
                return Vec::new();
            }
            let wait = deadline.saturating_duration_since(now);
            inner = self
                .space
                .wait_timeout(inner, wait)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        if inner.frames.is_empty() {
            return Vec::new();
        }

        let took = inner.frames.len();
        let mut batch = Vec::with_capacity(took);
        let mut newest_video = None;
        for frame in inner.frames.drain(..) {
            if frame.kind == FrameKind::Still {
                batch.push(frame);
            } else {
                newest_video = Some(frame);
            }
        }
        if let Some(frame) = newest_video {
            batch.push(frame);
        }
        inner.dropped += (took - batch.len()) as u64;
        self.space.notify_all();
        batch
    }

    /// Throw away every queued frame (used while the device is paused).
    /// Returns how many frames were discarded; they are counted as dropped.
    pub fn discard_all(&self) -> usize {
        let mut inner = self.lock();
        let count = inner.frames.len();
        inner.frames.clear();
        inner.dropped += count as u64;
        self.space.notify_all();
        count
    }

    pub fn close(&self) {
        let mut inner = self.lock();
        inner.closed = true;
        inner.frames.clear();
        self.space.notify_all();
    }

    pub fn depth(&self) -> usize {
        self.lock().frames.len()
    }

    pub fn pushed(&self) -> u64 {
        self.lock().pushed
    }

    pub fn dropped(&self) -> u64 {
        self.lock().dropped
    }
}

/// Drop the oldest video frame; fall back to the oldest frame when the queue
/// only holds `Still` frames (a full still queue must still make progress).
fn drop_oldest(frames: &mut VecDeque<DisplayFrame>) {
    if let Some(index) = frames.iter().position(|f| f.kind != FrameKind::Still) {
        frames.remove(index);
    } else {
        frames.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(kind: FrameKind, seq: u64) -> DisplayFrame {
        DisplayFrame::new(kind, vec![0xFF, 0xD8, seq as u8], seq)
    }

    fn video(seq: u64) -> DisplayFrame {
        frame(FrameKind::Video, seq)
    }

    fn still(seq: u64) -> DisplayFrame {
        frame(FrameKind::Still, seq)
    }

    #[test]
    fn queues_until_capacity_then_rejects_newest() {
        let queue = FrameQueue::new(2, OverflowPolicy::DropNewest);
        assert_eq!(queue.push(video(1)), PushResult::Queued);
        assert_eq!(queue.push(video(2)), PushResult::Queued);
        assert_eq!(queue.push(video(3)), PushResult::DroppedNewest);
        assert_eq!(queue.depth(), 2);
        assert_eq!(queue.dropped(), 1);
        assert_eq!(queue.pushed(), 2);
    }

    #[test]
    fn drop_oldest_prefers_video() {
        let queue = FrameQueue::new(2, OverflowPolicy::DropOldest);
        assert_eq!(queue.push(still(1)), PushResult::Queued);
        assert_eq!(queue.push(video(2)), PushResult::Queued);
        assert_eq!(queue.push(video(3)), PushResult::DroppedOldest);
        let batch = queue.pop_batch(Duration::from_millis(1));
        let seqs: Vec<u64> = batch.iter().map(|f| f.seq).collect();
        assert_eq!(seqs, vec![1, 3], "still kept, newest video kept");
        assert_eq!(queue.dropped(), 1);
    }

    #[test]
    fn pop_batch_keeps_stills_and_newest_video() {
        let queue = FrameQueue::new(8, OverflowPolicy::DropOldest);
        queue.push(video(1));
        queue.push(still(2));
        queue.push(video(3));
        queue.push(still(4));
        queue.push(video(5));
        let batch = queue.pop_batch(Duration::from_millis(1));
        let seqs: Vec<u64> = batch.iter().map(|f| f.seq).collect();
        assert_eq!(seqs, vec![2, 4, 5]);
        assert_eq!(queue.depth(), 0);
        assert_eq!(queue.dropped(), 2);
    }

    #[test]
    fn pop_batch_returns_nothing_when_idle() {
        let queue = FrameQueue::new(1, OverflowPolicy::DropOldest);
        assert!(queue.pop_batch(Duration::from_millis(5)).is_empty());
    }

    #[test]
    fn close_wakes_blocked_producer() {
        let queue = FrameQueue::new(1, OverflowPolicy::Block);
        queue.push(video(1));
        let producer_queue = Arc::clone(&queue);
        let handle = std::thread::spawn(move || producer_queue.push(video(2)));
        std::thread::sleep(Duration::from_millis(20));
        queue.close();
        assert_eq!(handle.join().unwrap(), PushResult::Closed);
    }

    #[test]
    fn close_wakes_consumer() {
        let queue = FrameQueue::new(1, OverflowPolicy::DropOldest);
        let consumer_queue = Arc::clone(&queue);
        let handle = std::thread::spawn(move || consumer_queue.pop_batch(Duration::from_secs(10)));
        std::thread::sleep(Duration::from_millis(20));
        queue.close();
        assert!(handle.join().unwrap().is_empty());
    }
}
