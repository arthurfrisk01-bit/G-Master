//! 测试替身：一台完全在内存里的假设备。
//!
//! 有了它，协议、分片、节流、错误处理都能在没插硬件、没装官方软件的
//! 机器上跑（CI 也能跑）。这是"先测逻辑"的基础设施。

use std::collections::VecDeque;
use std::time::Duration;

use crate::error::{Error, Result};
use crate::transport::{ControlRequest, Identity, Transport};

/// 记录写入、按需返回推送数据的假设备。
#[derive(Debug)]
pub struct LoopbackTransport {
    identity: Identity,
    /// 每次 write_bulk 的 (端点, 数据) 记录，按顺序。
    pub written: Vec<(u8, Vec<u8>)>,
    /// 待读出的推送帧。
    pending: VecDeque<Vec<u8>>,
    /// 模拟设备一次只能收 n 字节（用于测部分写）。
    pub max_write: Option<usize>,
    /// 设置后，下一次写直接失败。
    pub fail_next_write: bool,
}

impl LoopbackTransport {
    pub fn new(vid: u16, pid: u16) -> Self {
        Self {
            identity: Identity {
                vid,
                pid,
                serial: Some("LOOPBACK-0001".into()),
                product: Some("Loopback Panel".into()),
                manufacturer: Some("deepcool-assassin-v-testing".into()),
            },
            written: Vec::new(),
            pending: VecDeque::new(),
            max_write: None,
            fail_next_write: false,
        }
    }

    pub fn push_frame(&mut self, data: Vec<u8>) {
        self.pending.push_back(data);
    }

    /// 清空写入记录，便于逐帧校验。
    pub fn clear(&mut self) {
        self.written.clear();
    }

    pub fn bytes_written(&self) -> usize {
        self.written.iter().map(|(_, d)| d.len()).sum()
    }

    pub fn packets_written(&self) -> usize {
        self.written.len()
    }

    /// 把一次上传的所有写入拼回字节流（用于校验时序）。
    pub fn reassemble(&self) -> Vec<u8> {
        self.written
            .iter()
            .flat_map(|(_, d)| d.iter().copied())
            .collect()
    }
}

impl Transport for LoopbackTransport {
    fn identity(&self) -> &Identity {
        &self.identity
    }

    fn write_bulk(&mut self, endpoint: u8, data: &[u8], _timeout: Duration) -> Result<usize> {
        if self.fail_next_write {
            self.fail_next_write = false;
            return Err(Error::Transport("injected failure".into()));
        }
        let take = self
            .max_write
            .map(|n| n.min(data.len()))
            .unwrap_or(data.len());
        if take == 0 {
            return Ok(0);
        }
        self.written.push((endpoint, data[..take].to_vec()));
        Ok(take)
    }

    fn read_bulk(&mut self, _endpoint: u8, buf: &mut [u8], timeout: Duration) -> Result<usize> {
        match self.pending.pop_front() {
            Some(mut frame) => {
                let n = frame.len().min(buf.len());
                buf[..n].copy_from_slice(&frame[..n]);
                frame.drain(..n);
                if !frame.is_empty() {
                    self.pending.push_front(frame);
                }
                Ok(n)
            }
            None => Err(Error::Timeout {
                op: "read_bulk",
                millis: timeout.as_millis() as u64,
            }),
        }
    }

    fn control_in(
        &mut self,
        _request: ControlRequest,
        _buf: &mut [u8],
        timeout: Duration,
    ) -> Result<usize> {
        Err(Error::Timeout {
            op: "control_in",
            millis: timeout.as_millis() as u64,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_writes_and_counts_bytes() {
        let mut dev = LoopbackTransport::new(0x3633, 0x0033);
        dev.write_bulk(0x02, &[1, 2, 3], Duration::from_millis(10))
            .unwrap();
        assert_eq!(dev.packets_written(), 1);
        assert_eq!(dev.bytes_written(), 3);
        assert_eq!(dev.reassemble(), vec![1, 2, 3]);
    }

    #[test]
    fn partial_write_is_reported() {
        let mut dev = LoopbackTransport::new(0x3633, 0x0033);
        dev.max_write = Some(2);
        let n = dev
            .write_bulk(0x02, &[1, 2, 3, 4], Duration::from_millis(10))
            .unwrap();
        assert_eq!(n, 2);
        assert_eq!(dev.reassemble(), vec![1, 2]);
    }

    #[test]
    fn empty_device_times_out() {
        let mut dev = LoopbackTransport::new(0x3633, 0x0033);
        let mut buf = [0u8; 8];
        assert!(matches!(
            dev.read_bulk(0x83, &mut buf, Duration::from_millis(5)),
            Err(Error::Timeout { .. })
        ));
    }

    #[test]
    fn injected_failure_fires_once() {
        let mut dev = LoopbackTransport::new(0x3633, 0x0033);
        dev.fail_next_write = true;
        assert!(dev
            .write_bulk(0x02, &[1], Duration::from_millis(1))
            .is_err());
        assert!(dev.write_bulk(0x02, &[1], Duration::from_millis(1)).is_ok());
    }
}
