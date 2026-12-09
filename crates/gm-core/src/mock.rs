//! 测试替身驱动。
//!
//! `MockDisplayDriver` 把一次连接的生命周期完整记录下来，让状态机、
//! 能力协商和提交路径都能在没有 USB、没有 Windows 的机器上验证。
//! 它与真实适配器的唯一区别是 `connect` 不碰任何 IO——这正是 UI 与测试
//! 必须能区分 mock 和真机的原因（`DeviceInfo::mock`）。

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use crate::capability::DisplayCapabilities;
use crate::device::{DeviceDescriptor, MatchConfidence, UsbId};
use crate::driver::{DisplayDriver, DriverFactory, MatchResult};
use crate::error::{Error, Result};
use crate::frame::{DisplayFrame, FrameKind, FrameReceipt};

/// 一条被记录下来的驱动调用，按发生顺序排列。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MockCall {
    Connect {
        vid: u16,
        pid: u16,
    },
    BeginSession,
    Submit {
        len: usize,
        seq: u64,
        kind: FrameKind,
    },
    Command {
        name: String,
        payload_len: usize,
    },
    Disconnect,
}

/// 注入式故障：让下一次指定调用失败，用于测错误路径与恢复。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MockFault {
    None,
    Connect,
    BeginSession,
    Submit,
    Disconnect,
}

#[derive(Debug, Default)]
struct MockShared {
    calls: Vec<MockCall>,
    /// 本次连接内成功提交的帧数，`connect` 时清零。
    session_submitted: u64,
    /// 生命周期累计（统计用，不清零）。
    submitted: u64,
    bytes: u64,
}

/// 无硬件假驱动。默认报告一块 480x480 JPEG 面板。
#[derive(Debug)]
pub struct MockDisplayDriver {
    shared: Arc<std::sync::Mutex<MockShared>>,
    capabilities: DisplayCapabilities,
    fault: std::cell::Cell<MockFault>,
    /// 提交第 n 帧后注入故障（1-based，0 = 不注入）。
    fail_after_frames: std::cell::Cell<u64>,
    /// 一次性故障：第一次提交时失败并清掉标记，用于测"故障后恢复成功"。
    fail_once: Option<Arc<AtomicBool>>,
    connected: std::cell::Cell<bool>,
}

impl MockDisplayDriver {
    pub fn new(capabilities: DisplayCapabilities) -> Self {
        Self {
            shared: Arc::new(std::sync::Mutex::new(MockShared::default())),
            capabilities,
            fault: std::cell::Cell::new(MockFault::None),
            fail_after_frames: std::cell::Cell::new(0),
            fail_once: None,
            connected: std::cell::Cell::new(false),
        }
    }

    /// 一个 480x480 JPEG 面板的假实现，只用于状态机测试。
    /// 它不是平台默认设备，也不代表任何一款产品的协议。
    pub fn panel_like() -> Self {
        Self::new(DisplayCapabilities::jpeg_panel(480, 480, 24))
    }

    pub fn with_fault(self, fault: MockFault) -> Self {
        self.fault.set(fault);
        self
    }

    /// 连续成功提交 `n` 帧后让 submit 失败，模拟推流中途断连。
    pub fn fail_submit_after(self, n: u64) -> Self {
        self.fail_after_frames.set(n);
        self
    }

    /// 第一次提交失败、之后恢复正常，模拟可恢复的一次性传输错误。
    pub fn fail_submit_once(mut self, flag: Arc<AtomicBool>) -> Self {
        self.fail_once = Some(flag);
        self
    }

    /// 当前已记录的调用序列（克隆共享记录，不清空）。
    pub fn calls(&self) -> Vec<MockCall> {
        self.shared
            .lock()
            .map(|s| s.calls.clone())
            .unwrap_or_default()
    }

    pub fn submitted_frames(&self) -> u64 {
        self.shared.lock().map(|s| s.submitted).unwrap_or(0)
    }

    pub fn submitted_bytes(&self) -> u64 {
        self.shared.lock().map(|s| s.bytes).unwrap_or(0)
    }

    fn record(&self, call: MockCall) {
        if let Ok(mut s) = self.shared.lock() {
            s.calls.push(call);
        }
    }

    fn fault(&self, which: MockFault) -> Result<()> {
        if self.fault.get() == which {
            return Err(Error::Driver(format!("injected mock fault: {which:?}")));
        }
        Ok(())
    }
}

/// `Arc` 上的记录无法按 `&self` 拿走，测试通过克隆驱动句柄读取。
impl Clone for MockDisplayDriver {
    fn clone(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
            capabilities: self.capabilities.clone(),
            fault: std::cell::Cell::new(self.fault.get()),
            fail_after_frames: std::cell::Cell::new(self.fail_after_frames.get()),
            fail_once: self.fail_once.clone(),
            connected: std::cell::Cell::new(self.connected.get()),
        }
    }
}

impl DisplayDriver for MockDisplayDriver {
    fn name(&self) -> &str {
        "mock"
    }

    fn connect(&mut self, descriptor: &DeviceDescriptor) -> Result<()> {
        self.fault(MockFault::Connect)?;
        self.record(MockCall::Connect {
            vid: descriptor.usb.vid,
            pid: descriptor.usb.pid,
        });
        // 新的物理会话：per-session 计数清零（模拟换了个新句柄）。
        // 构造注入的 fault 保持不变——它描述这块"驱动"的固有缺陷；
        // recover 场景请用 fail_submit_after（按会话计数）而不是 with_fault。
        if let Ok(mut s) = self.shared.lock() {
            s.session_submitted = 0;
        }
        self.connected.set(true);
        Ok(())
    }

    fn capabilities(&self) -> Result<DisplayCapabilities> {
        Ok(self.capabilities.clone())
    }

    fn begin_session(&mut self) -> Result<()> {
        self.fault(MockFault::BeginSession)?;
        self.record(MockCall::BeginSession);
        Ok(())
    }

    fn submit(&mut self, frame: &DisplayFrame) -> Result<FrameReceipt> {
        self.fault(MockFault::Submit)?;
        if let Some(flag) = &self.fail_once {
            if flag.swap(false, Ordering::SeqCst) {
                self.connected.set(false);
                return Err(Error::Transport("mock one-shot transport failure".into()));
            }
        }
        if !self.connected.get() {
            return Err(Error::NotReady {
                device: "mock".into(),
                state: "not connected".into(),
            });
        }
        if let Ok(s) = self.shared.lock() {
            let limit = self.fail_after_frames.get();
            if limit > 0 && s.session_submitted + 1 > limit {
                // 模拟断连：句柄失效，重连前所有提交都失败。
                self.connected.set(false);
                return Err(Error::Transport("mock transport died mid-stream".into()));
            }
        }
        self.record(MockCall::Submit {
            len: frame.bytes.len(),
            seq: frame.seq,
            kind: frame.kind,
        });
        if let Ok(mut s) = self.shared.lock() {
            s.session_submitted += 1;
            s.submitted += 1;
            s.bytes += frame.bytes.len() as u64;
        }
        Ok(FrameReceipt {
            bytes: frame.bytes.len(),
            packets: 1,
            elapsed_us: 0,
            acknowledged: false,
        })
    }

    fn disconnect(&mut self) -> Result<()> {
        self.fault(MockFault::Disconnect)?;
        self.record(MockCall::Disconnect);
        self.connected.set(false);
        Ok(())
    }
}

/// 注册进 `DriverRegistry` 的工厂。匹配任何描述符（低置信度），
/// 这样测试无需为每个 VID/PID 写一条真实适配器。
///
/// `named` + `fail_after` / `fail_submit_once` 让一个寄存器里同时放
/// "健康 mock" 和 "故障 mock"，用于验证单设备故障不影响其他设备。
pub struct MockFactory {
    usb: UsbId,
    capabilities: DisplayCapabilities,
    confidence: MatchConfidence,
    name: String,
    fail_after: u64,
    fail_once: Option<Arc<AtomicBool>>,
}

impl MockFactory {
    pub fn any() -> Self {
        Self {
            usb: UsbId::new(0, 0),
            capabilities: DisplayCapabilities::jpeg_panel(480, 480, 24),
            confidence: MatchConfidence::Low,
            name: "mock".into(),
            fail_after: 0,
            fail_once: None,
        }
    }

    pub fn for_usb(usb: UsbId) -> Self {
        Self {
            usb,
            capabilities: DisplayCapabilities::jpeg_panel(480, 480, 24),
            confidence: MatchConfidence::High,
            name: "mock".into(),
            fail_after: 0,
            fail_once: None,
        }
    }

    /// 同一寄存器里注册多个 mock 工厂时必须用不同名字。
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// 每个新建驱动在成功提交 n 帧后开始失败（按会话计数）。
    pub fn fail_after(mut self, frames: u64) -> Self {
        self.fail_after = frames;
        self
    }

    /// 每个新建驱动第一次提交失败，之后恢复。
    pub fn fail_submit_once(mut self) -> Self {
        self.fail_once = Some(Arc::new(AtomicBool::new(true)));
        self
    }

    pub fn with_capabilities(mut self, capabilities: DisplayCapabilities) -> Self {
        self.capabilities = capabilities;
        self
    }

    pub fn with_confidence(mut self, confidence: MatchConfidence) -> Self {
        self.confidence = confidence;
        self
    }

    fn usb_matches(&self, descriptor: &DeviceDescriptor) -> bool {
        self.usb.vid == 0
            || (self.usb.vid == descriptor.usb.vid && self.usb.pid == descriptor.usb.pid)
    }
}

impl DriverFactory for MockFactory {
    fn name(&self) -> &str {
        &self.name
    }

    fn matches(&self, descriptor: &DeviceDescriptor) -> Option<MatchResult> {
        if !self.usb_matches(descriptor) {
            return None;
        }
        Some(MatchResult::new(
            self.name.clone(),
            self.confidence,
            "in-memory test driver",
        ))
    }

    fn is_mock(&self) -> bool {
        true
    }

    fn create(&self) -> Box<dyn crate::driver::DisplayDriver> {
        let mut driver = MockDisplayDriver::new(self.capabilities.clone());
        driver.fail_after_frames.set(self.fail_after);
        if let Some(flag) = &self.fail_once {
            driver = driver.fail_submit_once(Arc::clone(flag));
        }
        Box::new(driver)
    }
}

/// 供测试断言提交总量的独立计数器（跨驱动实例共享时使用 Arc）。
pub static MOCK_SUBMIT_TOTAL: AtomicU64 = AtomicU64::new(0);

/// 便捷函数：把 `MOCK_SUBMIT_TOTAL` 加一并返回新值。
pub fn bump_submit_total() -> u64 {
    MOCK_SUBMIT_TOTAL.fetch_add(1, Ordering::Relaxed) + 1
}
