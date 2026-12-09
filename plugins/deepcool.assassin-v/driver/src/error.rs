//! 错误类型：一个枚举覆盖传输层、协议层与配置错误，避免给调用方制造嵌套错误树。

use std::fmt;

/// 驱动层统一错误。
#[derive(Debug)]
pub enum Error {
    /// 底层 IO / 驱动错误（Windows 上是 WinUSB，Linux 上是 usbfs）。
    Transport(String),
    /// 超时。`op` 是发生超时的操作名，便于日志定位。
    Timeout { op: &'static str, millis: u64 },
    /// 设备返回的数据不符合协议（坏魔数、坏长度、坏校验）。
    Protocol(&'static str),
    /// 诊断子命令的命令行参数错误。
    Usage(String),
    /// 校验和不匹配。
    Checksum { expected: u16, actual: u16 },
    /// 该型号/该操作尚未实现或未验证。
    Unsupported(&'static str),
    /// 设备拒绝或状态异常。
    Device(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Transport(m) => write!(f, "transport: {m}"),
            Error::Timeout { op, millis } => write!(f, "timeout: {op} after {millis}ms"),
            Error::Protocol(m) => write!(f, "protocol: {m}"),
            Error::Usage(m) => write!(f, "usage: {m}"),
            Error::Checksum { expected, actual } => {
                write!(
                    f,
                    "checksum mismatch: expected {expected:#06x}, got {actual:#06x}"
                )
            }
            Error::Unsupported(m) => write!(f, "unsupported: {m}"),
            Error::Device(m) => write!(f, "device: {m}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
