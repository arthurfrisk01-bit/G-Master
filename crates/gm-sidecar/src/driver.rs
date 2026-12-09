//! `DriverFactory` / `DisplayDriver` implemented by proxying to a sidecar.
//!
//! The host never loads plugin code into its own address space: every call is a
//! JSON request. That costs a pipe round-trip per frame (~0.1 ms for 30 KB) and
//! buys crash isolation, a language-independent plugin boundary and the ability
//! to cap what a plugin can do (it receives frames, not USB handles).

use std::path::PathBuf;
use std::time::Duration;

use gm_core::capability::DisplayCapabilities;
use gm_core::device::{DeviceDescriptor, MatchConfidence};
use gm_core::driver::{DisplayDriver, DriverFactory, MatchResult};
use gm_core::error::{Error, Result};
use gm_core::frame::{DisplayFrame, FrameReceipt};
use gm_json::Value;
use gm_plugin::{DriverConfidence, DriverSpec, Manifest};

use crate::process::{Sidecar, SidecarOptions, DEFAULT_TIMEOUT};
use crate::protocol;

/// Which descriptors a driver claims.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatchRule {
    pub any: bool,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
}

impl MatchRule {
    pub fn matches(&self, descriptor: &DeviceDescriptor) -> bool {
        if self.any {
            return true;
        }
        // The manifest parser guarantees at least one of vid/pid is present.
        self.vid
            .map(|vid| descriptor.usb.vid == vid)
            .unwrap_or(true)
            && self
                .pid
                .map(|pid| descriptor.usb.pid == pid)
                .unwrap_or(true)
    }

    pub fn describe(&self) -> String {
        if self.any {
            return "任意设备".into();
        }
        match (self.vid, self.pid) {
            (Some(vid), Some(pid)) => format!("{vid:04x}:{pid:04x}"),
            (Some(vid), None) => format!("{vid:04x}:*"),
            (None, Some(pid)) => format!("*:{pid:04x}"),
            (None, None) => "无".into(),
        }
    }
}

fn confidence_of(confidence: DriverConfidence) -> MatchConfidence {
    match confidence {
        DriverConfidence::Low => MatchConfidence::Low,
        DriverConfidence::Medium => MatchConfidence::Medium,
        DriverConfidence::High => MatchConfidence::High,
    }
}

/// One discovered driver plugin. Cheap to clone: it holds paths, not processes.
#[derive(Clone, Debug)]
pub struct SidecarFactory {
    id: String,
    executable: PathBuf,
    rule: MatchRule,
    confidence: MatchConfidence,
    timeout: Duration,
}

impl SidecarFactory {
    pub fn new(id: impl Into<String>, executable: impl Into<PathBuf>, spec: &DriverSpec) -> Self {
        Self {
            id: id.into(),
            executable: executable.into(),
            rule: MatchRule {
                any: spec.match_any,
                vid: spec.vid,
                pid: spec.pid,
            },
            confidence: confidence_of(spec.confidence),
            timeout: DEFAULT_TIMEOUT,
        }
    }

    /// Build a factory from a manifest whose executable was already resolved
    /// with [`gm_plugin::resolve_executable`].
    pub fn from_manifest(manifest: &Manifest, executable: impl Into<PathBuf>) -> Option<Self> {
        manifest
            .driver
            .as_ref()
            .map(|spec| Self::new(&manifest.id, executable, spec))
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn executable(&self) -> &std::path::Path {
        &self.executable
    }

    pub fn rule(&self) -> MatchRule {
        self.rule
    }

    /// Override the per-request timeout (mainly for tests and diagnostics).
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    fn options(&self) -> SidecarOptions {
        SidecarOptions {
            executable: self.executable.clone(),
            args: Vec::new(),
            env: Vec::new(),
            timeout: self.timeout,
        }
    }
}

impl DriverFactory for SidecarFactory {
    fn name(&self) -> &str {
        &self.id
    }

    fn matches(&self, descriptor: &DeviceDescriptor) -> Option<MatchResult> {
        self.rule.matches(descriptor).then(|| {
            MatchResult::new(
                self.id.clone(),
                self.confidence,
                format!("sidecar 驱动 {}（{}）", self.id, self.rule.describe()),
            )
        })
    }

    fn create(&self) -> Box<dyn DisplayDriver> {
        Box::new(SidecarDriver {
            id: self.id.clone(),
            options: self.options(),
            process: None,
            capabilities: None,
            frames: 0,
        })
    }
}

/// One sidecar process, driven through the `DisplayDriver` contract.
pub struct SidecarDriver {
    id: String,
    options: SidecarOptions,
    process: Option<Sidecar>,
    capabilities: Option<DisplayCapabilities>,
    frames: u64,
}

fn no_params() -> Value {
    Value::object(Vec::<(String, Value)>::new())
}

impl SidecarDriver {
    /// Pid of the live child, for diagnostics and tests.
    pub fn pid(&self) -> Option<u32> {
        self.process.as_ref().map(Sidecar::pid)
    }

    fn process_mut(&mut self) -> Result<&mut Sidecar> {
        self.process.as_mut().ok_or_else(|| Error::NotReady {
            device: self.id.clone(),
            state: "sidecar 未启动".into(),
        })
    }
}

impl DisplayDriver for SidecarDriver {
    fn name(&self) -> &str {
        &self.id
    }

    fn connect(&mut self, descriptor: &DeviceDescriptor) -> Result<()> {
        // Reconnecting replaces the old process; dropping it kills the child.
        self.process = None;
        self.capabilities = None;
        let mut sidecar = Sidecar::start(&self.options, &self.id)?;
        sidecar.call(
            "connect",
            Value::object([("descriptor", protocol::descriptor_value(descriptor))]),
        )?;
        let caps = sidecar.call("capabilities", no_params())?;
        let caps = protocol::capabilities_from_value(&caps)
            .map_err(|message| Error::Capability(format!("sidecar 能力无效: {message}")))?;
        self.capabilities = Some(caps);
        self.process = Some(sidecar);
        Ok(())
    }

    fn capabilities(&self) -> Result<DisplayCapabilities> {
        self.capabilities.clone().ok_or_else(|| Error::NotReady {
            device: self.id.clone(),
            state: "未连接".into(),
        })
    }

    fn begin_session(&mut self) -> Result<()> {
        self.process_mut()?.call("begin_session", no_params())?;
        Ok(())
    }

    fn submit(&mut self, frame: &DisplayFrame) -> Result<FrameReceipt> {
        if frame.bytes.is_empty() {
            return Err(Error::Capability("sidecar 不能接收空帧".into()));
        }
        let reply = self
            .process_mut()?
            .call("submit", protocol::submit_params(frame))?;
        let receipt = protocol::receipt_from_value(&reply)
            .map_err(|message| Error::Driver(format!("sidecar 回执无效: {message}")))?;
        self.frames += 1;
        Ok(receipt)
    }

    fn disconnect(&mut self) -> Result<()> {
        // Best effort: the manager calls this on error paths too, where the
        // process may already be gone.
        if let Some(mut sidecar) = self.process.take() {
            let _ = sidecar.call("disconnect", no_params());
        }
        self.capabilities = None;
        Ok(())
    }

    fn command(&mut self, name: &str, payload: &[u8]) -> Result<Vec<u8>> {
        let reply = self.process_mut()?.call(
            "command",
            Value::object([
                ("name", Value::string(name)),
                ("payload", Value::string(protocol::base64_encode(payload))),
            ]),
        )?;
        match reply.get("reply").and_then(Value::as_str) {
            Some(encoded) => protocol::base64_decode(encoded)
                .map_err(|message| Error::Driver(format!("sidecar command 回包无效: {message}"))),
            None if matches!(reply, Value::Null) => Ok(Vec::new()),
            None => Err(Error::Driver("sidecar command 缺少 reply".into())),
        }
    }
}
