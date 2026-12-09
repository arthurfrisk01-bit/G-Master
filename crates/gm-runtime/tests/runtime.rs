//! End-to-end tests for the supervisor: real threads, real queues, mock or
//! gated drivers. No USB and no Windows required.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use gm_core::capability::DisplayCapabilities;
use gm_core::device::{DeviceDescriptor, UsbId};
use gm_core::driver::{DisplayDriver, DriverFactory, DriverRegistry, MatchResult};
use gm_core::error::Result;
use gm_core::frame::{DisplayFrame, FrameKind, FrameReceipt};
use gm_core::manager::DeviceState;
use gm_core::mock::MockFactory;
use gm_runtime::{OverflowPolicy, PushResult, Runtime, RuntimeConfig};

fn test_config() -> RuntimeConfig {
    RuntimeConfig {
        queue_capacity: 8,
        tick: Duration::from_millis(2),
        keepalive: None,
        backoff_initial: Duration::from_millis(2),
        backoff_max: Duration::from_millis(20),
        ..RuntimeConfig::default()
    }
}

fn panel(serial: &str) -> DeviceDescriptor {
    DeviceDescriptor::new(UsbId::new(0x1209, 0x0001), "Acme", "TestPanel", 0).with_serial(serial)
}

fn frame(seq: u64) -> DisplayFrame {
    DisplayFrame::new(FrameKind::Video, vec![0xFF, 0xD8, seq as u8, 0x00], seq)
}

fn still(seq: u64) -> DisplayFrame {
    DisplayFrame::new(FrameKind::Still, vec![0xFF, 0xD8, seq as u8, 0x00], seq)
}

fn wait_until(timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    condition()
}

fn mock_registry() -> DriverRegistry {
    let mut registry = DriverRegistry::new();
    registry.register(Box::new(MockFactory::any()));
    registry
}

#[test]
fn two_devices_stream_concurrently() {
    let mut cfg = test_config();
    // Big enough that a synchronous burst is not mistaken for back pressure;
    // the drop policy is covered by the gated-driver test.
    cfg.queue_capacity = 64;
    let mut runtime = Runtime::with_config(mock_registry(), cfg);
    let a = runtime.attach(panel("A")).expect("attach A");
    let b = runtime.attach(panel("B")).expect("attach B");

    // Pace one frame per worker tick: a synchronous burst is legitimately
    // coalesced to the newest frame, which the gated-driver test covers.
    for seq in 1..=25 {
        runtime.submit(&a, frame(seq)).expect("submit A");
        runtime.submit(&b, frame(seq)).expect("submit B");
        assert!(wait_until(Duration::from_secs(1), || {
            runtime.snapshot(&a).unwrap().device.frames >= seq
                && runtime.snapshot(&b).unwrap().device.frames >= seq
        }));
    }

    assert!(
        wait_until(Duration::from_secs(3), || {
            let snap = runtime.snapshot(&a).unwrap();
            snap.device.frames == 25
        }),
        "device A did not consume its frames: {:?}",
        runtime.snapshot(&a).unwrap()
    );
    assert!(
        wait_until(Duration::from_secs(3), || {
            runtime.snapshot(&b).unwrap().device.frames == 25
        }),
        "device B did not consume its frames"
    );

    let snap = runtime.snapshot(&a).unwrap();
    assert_eq!(snap.device.state, DeviceState::Streaming);
    assert_eq!(snap.device.adapter, "mock");
    assert!(snap.device.mock);
    assert_eq!(snap.dropped, 0);
    assert_eq!(snap.recoveries, 0);
}

#[test]
fn a_failing_device_does_not_affect_its_neighbour() {
    let mut registry = DriverRegistry::new();
    // 0x1111:0001 gets a driver that dies after one frame; everything else
    // falls through to the healthy mock.
    registry.register(Box::new(
        MockFactory::for_usb(UsbId::new(0x1111, 0x0001))
            .named("mock-flaky")
            .fail_after(1),
    ));
    registry.register(Box::new(MockFactory::any()));

    let mut cfg = test_config();
    cfg.auto_recover = false;
    cfg.queue_capacity = 64;
    let mut runtime = Runtime::with_config(registry, cfg);

    let flaky = runtime
        .attach_with(
            DeviceDescriptor::new(UsbId::new(0x1111, 0x0001), "Acme", "FLAKY", 0),
            "mock-flaky",
        )
        .expect("attach flaky");
    let healthy = runtime.attach(panel("H")).expect("attach healthy");

    // `Still` frames are never coalesced away, so both reach the driver:
    // frame 1 succeeds, frame 2 trips the injected transport failure.
    runtime.submit(&flaky, still(1)).unwrap();
    runtime.submit(&flaky, still(2)).unwrap();
    for seq in 1..=30 {
        runtime.submit(&healthy, still(seq)).unwrap();
    }

    assert!(
        wait_until(Duration::from_secs(3), || {
            runtime.snapshot(&flaky).unwrap().device.state == DeviceState::Error
        }),
        "flaky device should end up in Error: {:?}",
        runtime.snapshot(&flaky).unwrap()
    );
    assert!(
        wait_until(Duration::from_secs(3), || {
            runtime.snapshot(&healthy).unwrap().device.frames == 30
        }),
        "healthy device must keep streaming despite its neighbour failing: {:?}",
        runtime.snapshot(&healthy).unwrap()
    );

    let flaky_snap = runtime.snapshot(&flaky).unwrap();
    assert!(flaky_snap.device.last_error.is_some());
    assert_eq!(flaky_snap.recoveries, 0);
    assert_eq!(
        runtime.snapshot(&healthy).unwrap().device.state,
        DeviceState::Streaming
    );
}

#[test]
fn recovers_from_a_one_shot_transport_failure() {
    let mut registry = DriverRegistry::new();
    registry.register(Box::new(MockFactory::any().fail_submit_once()));

    let mut cfg = test_config();
    cfg.auto_recover = true;
    cfg.queue_capacity = 16;
    cfg.max_recover_attempts = 4;
    let mut runtime = Runtime::with_config(registry, cfg);
    let id = runtime.attach(panel("R")).expect("attach");

    for seq in 1..=10 {
        runtime.submit(&id, still(seq)).unwrap();
    }

    assert!(
        wait_until(Duration::from_secs(5), || {
            let snap = runtime.snapshot(&id).unwrap();
            snap.recoveries >= 1 && snap.device.frames >= 8
        }),
        "worker should reconnect and keep the pending frames flowing"
    );
    let snap = runtime.snapshot(&id).unwrap();
    assert_eq!(snap.device.state, DeviceState::Streaming);
    assert!(snap.recoveries >= 1);
}

#[test]
fn bounded_queue_drops_stale_frames_under_back_pressure() {
    // A driver whose submit blocks until the test opens the gate: the worker
    // gets stuck on one frame while the producer overruns the queue.
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    struct GatedDriver {
        gate: Arc<(Mutex<bool>, Condvar)>,
    }
    impl DisplayDriver for GatedDriver {
        fn name(&self) -> &str {
            "gated"
        }
        fn connect(&mut self, _descriptor: &DeviceDescriptor) -> Result<()> {
            Ok(())
        }
        fn capabilities(&self) -> Result<DisplayCapabilities> {
            Ok(DisplayCapabilities::jpeg_panel(480, 480, 24))
        }
        fn begin_session(&mut self) -> Result<()> {
            Ok(())
        }
        fn submit(&mut self, frame: &DisplayFrame) -> Result<FrameReceipt> {
            let (lock, cv) = &*self.gate;
            let mut open = lock.lock().unwrap();
            while !*open {
                open = cv.wait(open).unwrap();
            }
            Ok(FrameReceipt {
                bytes: frame.bytes.len(),
                packets: 1,
                elapsed_us: 0,
                acknowledged: false,
            })
        }
        fn disconnect(&mut self) -> Result<()> {
            Ok(())
        }
    }
    struct GatedFactory {
        gate: Arc<(Mutex<bool>, Condvar)>,
    }
    impl DriverFactory for GatedFactory {
        fn name(&self) -> &str {
            "gated"
        }
        fn matches(&self, _descriptor: &DeviceDescriptor) -> Option<MatchResult> {
            Some(MatchResult::new(
                "gated",
                gm_core::device::MatchConfidence::High,
                "test gate",
            ))
        }
        fn create(&self) -> Box<dyn DisplayDriver> {
            Box::new(GatedDriver {
                gate: Arc::clone(&self.gate),
            })
        }
    }

    let mut cfg = test_config();
    cfg.queue_capacity = 3;
    cfg.overflow = OverflowPolicy::DropOldest;
    let mut registry = DriverRegistry::new();
    registry.register(Box::new(GatedFactory {
        gate: Arc::clone(&gate),
    }));
    let mut runtime = Runtime::with_config(registry, cfg);
    let id = runtime.attach(panel("G")).expect("attach gated");

    let mut overflowed = 0;
    for seq in 1..=10 {
        if runtime.submit(&id, frame(seq)).unwrap() == PushResult::DroppedOldest {
            overflowed += 1;
        }
    }
    assert!(
        overflowed >= 7,
        "queue must overflow while the driver is blocked"
    );

    // Release the driver; only the newest frame should ever reach the panel.
    {
        let (lock, cv) = &*gate;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }
    assert!(
        wait_until(Duration::from_secs(3), || {
            let snap = runtime.snapshot(&id).unwrap();
            snap.device.frames == 1 && snap.queue_depth == 0 && snap.dropped == 9
        }),
        "exactly one frame should survive, the rest are dropped: {:?}",
        runtime.snapshot(&id).unwrap()
    );
}

#[test]
fn pause_stops_frames_and_resume_restarts_them() {
    let mut runtime = Runtime::with_config(mock_registry(), test_config());
    let id = runtime.attach(panel("P")).expect("attach");

    runtime.submit(&id, frame(1)).unwrap();
    assert!(wait_until(Duration::from_secs(2), || {
        runtime.snapshot(&id).unwrap().device.frames == 1
    }));

    runtime.pause(&id).unwrap();
    assert!(wait_until(Duration::from_secs(2), || {
        runtime.snapshot(&id).unwrap().device.state == DeviceState::Ready
    }));
    let frames_at_pause = runtime.snapshot(&id).unwrap().device.frames;

    for seq in 2..=6 {
        runtime.submit(&id, frame(seq)).unwrap();
    }
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(
        runtime.snapshot(&id).unwrap().device.frames,
        frames_at_pause,
        "paused device must not receive frames"
    );

    runtime.resume(&id).unwrap();
    runtime.submit(&id, still(7)).unwrap();
    assert!(
        wait_until(Duration::from_secs(2), || {
            runtime.snapshot(&id).unwrap().device.frames > frames_at_pause
        }),
        "resume must restart the stream"
    );
}

#[test]
fn keepalive_resends_the_last_frame() {
    let mut cfg = test_config();
    cfg.keepalive = Some(Duration::from_millis(15));
    let mut runtime = Runtime::with_config(mock_registry(), cfg);
    let id = runtime.attach(panel("K")).expect("attach");

    runtime.submit(&id, frame(1)).unwrap();
    assert!(
        wait_until(Duration::from_secs(2), || {
            runtime.snapshot(&id).unwrap().device.frames >= 4
        }),
        "keep-alive should resubmit the last frame when the queue is idle"
    );
}

#[test]
fn detach_joins_the_worker_and_releases_the_device() {
    let mut runtime = Runtime::with_config(mock_registry(), test_config());
    let id = runtime.attach(panel("D")).expect("attach");
    runtime.submit(&id, frame(1)).unwrap();
    assert!(wait_until(Duration::from_secs(2), || {
        runtime.snapshot(&id).unwrap().device.frames == 1
    }));

    let final_snapshot = runtime.detach(&id).expect("detach");
    assert_eq!(final_snapshot.device.state, DeviceState::Disconnected);
    assert!(runtime.snapshots().is_empty());
    assert!(runtime.submit(&id, frame(2)).is_err());
    runtime.shutdown();
}
