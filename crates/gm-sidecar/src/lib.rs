//! # gm-sidecar
//!
//! Driver plugins as **separate processes**: the host speaks line-delimited
//! JSON over a child's stdio instead of loading a dynamic library. This is the
//! M6 decision from the architecture doc — it keeps Rust ABI out of the plugin
//! boundary, isolates crashes, and lets a plugin be written in any language.
//!
//! ```text
//! ~/.local/share/g-master/plugins/acme.panel/
//!   plugin.toml            kind = "driver", [driver] executable = "bin/acme-panel"
//!   bin/acme-panel         any executable speaking the protocol
//! ```
//!
//! The wire protocol is specified in `docs/protocol-sidecar.md`; the reference
//! implementation is `gm-sidecar-demo` (this crate's `src/bin/demo.rs`).
//!
//! Plugin side: a Rust driver plugin implements `gm_core::DisplayDriver` and
//! calls [`serve`] from `main`; the helper owns the envelope, handshake, base64
//! and error codes, and knows nothing about any device.
//!
//! Design rules:
//!
//! 1. **One request in flight.** No ids to reorder, no multiplexing; a mismatched
//!    reply is a fatal protocol error.
//! 2. **Every call has a timeout.** A hung plugin is killed, not waited on; the
//!    device worker sees `Error::Transport` and the session goes to recovery.
//! 3. **The host owns the lifecycle.** Sidecars never open USB handles directly;
//!    they receive encoded frames and return receipts/capabilities.
//! 4. **Strict on input.** Unknown pixel formats, bad capabilities and oversized
//!    lines are rejected instead of being trusted.
//!
//! ```no_run
//! use gm_plugin::{discover, default_dir};
//! use gm_sidecar::from_plugins;
//!
//! if let Some(dir) = default_dir() {
//!     let set = discover(&dir);
//!     let (factories, errors) = from_plugins(&set);
//!     println!("{} 个 sidecar 驱动，{} 个错误", factories.len(), errors.len());
//! }
//! ```

use std::path::PathBuf;

use gm_plugin::{PluginError, PluginSet};

mod driver;
mod process;
pub mod protocol;
mod serve;

pub use driver::{MatchRule, SidecarDriver, SidecarFactory};
pub use process::{Sidecar, SidecarOptions, DEFAULT_TIMEOUT};
pub use serve::{serve, serve_io};

/// Turn every driver manifest in `set` into a factory, resolving each
/// executable inside its own plugin directory.
///
/// A bad driver (missing binary, symlink escaping the directory) becomes a
/// [`PluginError`] and never blocks the other plugins or the host.
pub fn from_plugins(set: &PluginSet) -> (Vec<SidecarFactory>, Vec<PluginError>) {
    let mut factories = Vec::new();
    let mut errors = Vec::new();
    for manifest in set.drivers() {
        let Some(spec) = manifest.driver.as_ref() else {
            continue;
        };
        // Layered discovery records where each manifest came from; a set built
        // by hand falls back to `<root>/<id>`.
        let plugin_dir = match (&manifest.dir, set.root.as_deref()) {
            (Some(dir), _) => dir.clone(),
            (None, Some(root)) => root.join(&manifest.id),
            (None, None) => {
                errors.push(PluginError {
                    path: PathBuf::from(&manifest.id),
                    message: "插件集没有根目录，无法解析驱动可执行文件".into(),
                });
                continue;
            }
        };
        match gm_plugin::resolve_executable(&plugin_dir, spec) {
            Ok(executable) => factories.push(SidecarFactory::new(&manifest.id, executable, spec)),
            Err(message) => errors.push(PluginError {
                path: plugin_dir,
                message,
            }),
        }
    }
    (factories, errors)
}
