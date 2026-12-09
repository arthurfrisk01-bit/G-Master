//! # gm-runtime
//!
//! The threaded half of G-Master: a supervisor that runs **one worker thread
//! and one bounded frame queue per device** on top of `gm-core`.
//!
//! Why a separate crate: `gm-core` must stay portable, deterministic and free
//! of threads/sleeps so adapters and CI can reason about it. Everything that
//! blocks — USB writes, reconnects, backoff — lives here.
//!
//! ```text
//! caller ──submit──▶ bounded queue ──▶ worker thread ──▶ DeviceManager ──▶ adapter
//!                         │                 │
//!                    drop policy       snapshot/stats
//! ```
//!
//! Design rules encoded by this crate:
//!
//! 1. devices are isolated: one thread each, one queue each, one error state each;
//! 2. queues are bounded and drop stale video frames rather than growing;
//! 3. recovery is explicit, backed off and bounded;
//! 4. shutdown joins every worker and releases every handle.
//!
//! ```no_run
//! use gm_core::driver::DriverRegistry;
//! use gm_runtime::Runtime;
//!
//! let mut runtime = Runtime::new(DriverRegistry::new());
//! // runtime.attach(descriptor)?;  // needs a registered adapter
//! runtime.shutdown();
//! ```

mod config;
mod queue;
mod report;
mod runtime;

pub use config::{OverflowPolicy, RuntimeConfig};
pub use queue::PushResult;
pub use report::RuntimeSnapshot;
pub use runtime::Runtime;
