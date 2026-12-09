//! Reference driver sidecar.
//!
//! A deliberately boring implementation: a 480×480 JPEG panel that accepts any
//! non-empty frame, reports a fixed capability set, and echoes `ping` commands.
//! It exists so the protocol can be exercised end to end on a machine without
//! hardware, and so plugin authors have a starting point.
//!
//! The protocol loop itself is [`gm_sidecar::serve`]; this file only implements
//! `DisplayDriver`, which is all a Rust driver plugin has to do.
//!
//! Usage:
//!
//! ```text
//! gm-sidecar-demo            # speak the protocol on stdin/stdout
//! gm-sidecar-demo crash      # exit immediately (tests the dead-process path)
//! gm-sidecar-demo silent     # read requests but never answer (tests timeouts)
//! ```
//!
//! stdout is reserved for protocol lines; anything human readable goes to
//! stderr.

use std::io::{self, BufRead};

use gm_core::capability::DisplayCapabilities;
use gm_core::device::DeviceDescriptor;
use gm_core::driver::DisplayDriver;
use gm_core::error::{Error, Result};
use gm_core::frame::{DisplayFrame, FrameReceipt};

const NAME: &str = "gm-sidecar-demo";

#[derive(Default)]
struct Demo {
    connected: bool,
    sessions: u64,
    frames: u64,
    bytes: u64,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "crash") {
        eprintln!("{NAME}: crash requested");
        std::process::exit(1);
    }
    if args.iter().any(|arg| arg == "silent") {
        // 读完请求但从不应答，用来测宿主的超时与回收。
        for line in io::stdin().lock().lines() {
            if line.is_err() {
                break;
            }
        }
        return;
    }
    let mut demo = Demo::default();
    if let Err(error) = gm_sidecar::serve(&mut demo, NAME) {
        eprintln!("{NAME}: {error}");
    }
}

impl Demo {
    fn require_connected(&self) -> Result<()> {
        if self.connected {
            Ok(())
        } else {
            Err(Error::NotReady {
                device: "demo".into(),
                state: "disconnected".into(),
            })
        }
    }
}

impl DisplayDriver for Demo {
    fn name(&self) -> &str {
        NAME
    }

    fn connect(&mut self, descriptor: &DeviceDescriptor) -> Result<()> {
        eprintln!(
            "{NAME}: connect {:04x}:{:04x}",
            descriptor.usb.vid, descriptor.usb.pid
        );
        self.connected = true;
        Ok(())
    }

    fn capabilities(&self) -> Result<DisplayCapabilities> {
        Ok(DisplayCapabilities::jpeg_panel(480, 480, 24))
    }

    fn begin_session(&mut self) -> Result<()> {
        self.require_connected()?;
        self.sessions += 1;
        Ok(())
    }

    fn submit(&mut self, frame: &DisplayFrame) -> Result<FrameReceipt> {
        self.require_connected()?;
        self.frames += 1;
        self.bytes += frame.bytes.len() as u64;
        let packets = 1 + frame.bytes.len().div_ceil(504) + 1;
        Ok(FrameReceipt {
            bytes: frame.bytes.len(),
            packets,
            elapsed_us: 0,
            // The demo has no panel behind it, so it says so honestly.
            acknowledged: false,
        })
    }

    fn disconnect(&mut self) -> Result<()> {
        self.connected = false;
        Ok(())
    }

    fn command(&mut self, name: &str, payload: &[u8]) -> Result<Vec<u8>> {
        match name {
            "ping" => Ok(payload.to_vec()),
            "stats" => Ok(format!("{} frames / {} bytes", self.frames, self.bytes).into_bytes()),
            "fail" => Err(Error::Driver("demo 按命令要求失败".into())),
            other => Err(Error::Unsupported(format!("未知命令 `{other}`"))),
        }
    }
}
