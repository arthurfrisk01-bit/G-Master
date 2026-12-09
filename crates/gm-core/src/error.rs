//! Errors raised by the runtime core and by adapters.
//!
//! Deliberately tiny: no IO error types leak in, so the core stays portable and
//! adapters translate whatever their transport gives them into these variants.

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// No adapter claimed this descriptor.
    NotFound(String),
    /// The adapter itself failed (protocol, device reply, checksum, ...).
    Driver(String),
    /// Byte-level transport failure.
    Transport(String),
    /// The adapter does not implement this operation.
    Unsupported(String),
    /// The frame or the reported capabilities violate the capability model.
    Capability(String),
    /// The device is not in a state that allows the operation.
    NotReady { device: String, state: String },
    /// A device with the same local id is already managed.
    AlreadyKnown(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotFound(m) => write!(f, "not found: {m}"),
            Error::Driver(m) => write!(f, "driver: {m}"),
            Error::Transport(m) => write!(f, "transport: {m}"),
            Error::Unsupported(m) => write!(f, "unsupported: {m}"),
            Error::Capability(m) => write!(f, "capability: {m}"),
            Error::NotReady { device, state } => {
                write!(f, "device {device} is not ready ({state})")
            }
            Error::AlreadyKnown(m) => write!(f, "already known: {m}"),
        }
    }
}

impl std::error::Error for Error {}
