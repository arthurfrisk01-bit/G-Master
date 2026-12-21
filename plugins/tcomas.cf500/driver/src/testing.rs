//! 测试替身：一台完全在内存里的假 HID 设备。

use std::time::Duration;

use gm_core::error::{Error, Result};

use crate::transport::ReportTransport;
use crate::protocol::REPORT_LEN;

/// 记录每次写入的假设备。
#[derive(Debug, Default)]
pub struct LoopbackTransport {
    pub written: Vec<Vec<u8>>,
    /// 设置后，下一次写直接失败。
    pub fail_next_write: bool,
}

impl LoopbackTransport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn failing() -> Self {
        Self {
            written: Vec::new(),
            fail_next_write: true,
        }
    }

    pub fn bytes_written(&self) -> usize {
        self.written.iter().map(Vec::len).sum()
    }

    pub fn packets_written(&self) -> usize {
        self.written.len()
    }
}

impl ReportTransport for LoopbackTransport {
    fn write_report(&mut self, report: &[u8], _timeout: Duration) -> Result<usize> {
        if report.len() != REPORT_LEN {
            return Err(Error::Transport(format!(
                "unexpected report length {} (expected {REPORT_LEN})",
                report.len()
            )));
        }
        if self.fail_next_write {
            self.fail_next_write = false;
            return Err(Error::Transport("injected write failure".into()));
        }
        self.written.push(report.to_vec());
        Ok(report.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_packets_and_injects_one_failure() {
        let mut dev = LoopbackTransport::failing();
        let report = [0u8; REPORT_LEN];
        assert!(dev.write_report(&report, Duration::from_millis(1)).is_err());
        dev.write_report(&report, Duration::from_millis(1)).unwrap();
        assert_eq!(dev.packets_written(), 1);
        assert_eq!(dev.bytes_written(), REPORT_LEN);
    }

    #[test]
    fn rejects_wrong_report_size() {
        let mut dev = LoopbackTransport::new();
        assert!(dev
            .write_report(&[0u8; REPORT_LEN - 1], Duration::from_millis(1))
            .is_err());
    }
}
