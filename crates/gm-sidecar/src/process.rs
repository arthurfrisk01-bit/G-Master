//! One sidecar process and the request/response loop on top of its stdio.
//!
//! The process is a child, not a library: a panic, a crash or a hung read can
//! only take down that plugin. Reads happen on a helper thread so the caller's
//! device worker never blocks forever on a broken pipe; every call has a
//! timeout, and a timeout kills the process instead of leaving the stream
//! desynchronised.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use gm_core::error::{Error, Result};
use gm_json::Value;

use crate::protocol;

/// How long a single request may take before the sidecar is killed.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);

/// How to start a sidecar.
#[derive(Clone, Debug)]
pub struct SidecarOptions {
    pub executable: PathBuf,
    pub args: Vec<String>,
    /// Extra environment variables (the child inherits the host environment).
    pub env: Vec<(String, String)>,
    pub timeout: Duration,
}

impl SidecarOptions {
    pub fn new(executable: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            args: Vec::new(),
            env: Vec::new(),
            timeout: DEFAULT_TIMEOUT,
        }
    }
}

enum LineEvent {
    Line(String),
    Eof,
    Failed(String),
}

/// A running sidecar with its stdio pipe.
pub struct Sidecar {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<LineEvent>,
    reader: Option<JoinHandle<()>>,
    next_id: u64,
    timeout: Duration,
    name: String,
    dead: Option<String>,
}

impl Sidecar {
    /// Start the executable and prepare the pipe. Does not send `hello` yet.
    pub fn spawn(options: &SidecarOptions) -> Result<Self> {
        let mut command = Command::new(&options.executable);
        command
            .args(&options.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // Plugin logs belong on the host's stderr; stdout is protocol only.
            .stderr(Stdio::inherit());
        for (key, value) in &options.env {
            command.env(key, value);
        }
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            // Plugins are console programs and the desktop host is a GUI
            // binary, so an un-flagged spawn would open a console window every
            // time a driver starts.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn().map_err(|error| {
            Error::Transport(format!(
                "无法启动 sidecar {}: {error}",
                options.executable.display()
            ))
        })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| Error::Transport("sidecar 没有 stdin 管道".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| Error::Transport("sidecar 没有 stdout 管道".into()))?;

        let (sender, lines) = mpsc::channel();
        let reader = thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(0) => {
                        let _ = sender.send(LineEvent::Eof);
                        return;
                    }
                    Ok(_) => {
                        let trimmed = line.trim_end_matches(['\r', '\n']);
                        if trimmed.is_empty() {
                            continue;
                        }
                        if trimmed.len() > protocol::MAX_LINE_BYTES {
                            let _ = sender.send(LineEvent::Failed(format!(
                                "sidecar 响应行超过 {} 字节",
                                protocol::MAX_LINE_BYTES
                            )));
                            return;
                        }
                        if sender.send(LineEvent::Line(trimmed.to_string())).is_err() {
                            return;
                        }
                    }
                    Err(error) => {
                        let _ = sender
                            .send(LineEvent::Failed(format!("读取 sidecar 输出失败: {error}")));
                        return;
                    }
                }
            }
        });

        Ok(Self {
            child,
            stdin,
            lines,
            reader: Some(reader),
            next_id: 1,
            timeout: options.timeout,
            name: options
                .executable
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| "sidecar".into()),
            dead: None,
        })
    }

    /// Spawn and run the `hello` handshake, checking the protocol version.
    pub fn start(options: &SidecarOptions, driver_id: &str) -> Result<Self> {
        let mut sidecar = Self::spawn(options)?;
        sidecar.handshake(driver_id)?;
        Ok(sidecar)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// `None` while healthy; the reason once the process was killed.
    pub fn failure(&self) -> Option<&str> {
        self.dead.as_deref()
    }

    /// Version and identity exchange. A sidecar that does not answer with the
    /// protocol version this host speaks is rejected before any device call.
    pub fn handshake(&mut self, driver_id: &str) -> Result<()> {
        let params = Value::object([
            ("protocol", Value::number(protocol::PROTOCOL_VERSION as f64)),
            ("driver", Value::string(driver_id)),
        ]);
        let result = self.call("hello", params)?;
        let version = result
            .get("protocol")
            .and_then(Value::as_u64)
            .ok_or_else(|| Error::Driver("sidecar 的 hello 缺少 protocol 字段".into()))?;
        if version != protocol::PROTOCOL_VERSION as u64 {
            let message = format!(
                "sidecar 使用协议版本 {version}，host 只支持 {}",
                protocol::PROTOCOL_VERSION
            );
            self.fail(&message);
            return Err(Error::Driver(message));
        }
        if let Some(name) = result.get("name").and_then(Value::as_str) {
            self.name = name.to_string();
        }
        Ok(())
    }

    /// Send one request and wait for its reply.
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        if let Some(reason) = &self.dead {
            return Err(Error::Transport(format!("sidecar 已停止: {reason}")));
        }
        let id = self.next_id;
        self.next_id += 1;

        let mut line = protocol::request_line(id, method, params);
        line.push('\n');
        if let Err(error) = self
            .stdin
            .write_all(line.as_bytes())
            .and_then(|()| self.stdin.flush())
        {
            // A failed write usually means the child is already gone. Report it
            // as an exit so the caller sees one story whichever of "write
            // fails" or "EOF" the kernel reports first — the two race when a
            // sidecar dies immediately, and a flaky message is a flaky test.
            let message = format!("无法写入 sidecar，进程可能已退出: {error}");
            self.fail(&message);
            return Err(Error::Transport(message));
        }

        match self.lines.recv_timeout(self.timeout) {
            Ok(LineEvent::Line(text)) => match protocol::parse_response(&text) {
                Ok((reply_id, payload)) if reply_id == id => payload,
                Ok((reply_id, _)) => {
                    let message = format!("sidecar 响应 id {reply_id} 与请求 {id} 不匹配");
                    self.fail(&message);
                    Err(Error::Driver(message))
                }
                Err(message) => {
                    self.fail(&message);
                    Err(Error::Driver(format!("sidecar 协议错误: {message}")))
                }
            },
            Ok(LineEvent::Eof) => {
                let message = format!("sidecar 在 `{method}` 时退出");
                self.fail(&message);
                Err(Error::Transport(message))
            }
            Ok(LineEvent::Failed(error)) => {
                self.fail(&error);
                Err(Error::Transport(error))
            }
            Err(RecvTimeoutError::Timeout) => {
                let message = format!(
                    "等待 sidecar `{method}` 响应超时（{} ms）",
                    self.timeout.as_millis()
                );
                self.fail(&message);
                Err(Error::Transport(message))
            }
            Err(RecvTimeoutError::Disconnected) => {
                let message = format!("sidecar 读取线程已结束（`{method}`）");
                self.fail(&message);
                Err(Error::Transport(message))
            }
        }
    }

    /// Wait for the child to exit on its own for at most `timeout`.
    pub fn wait_for_exit(&mut self, timeout: Duration) -> Option<std::process::ExitStatus> {
        let deadline = Instant::now() + timeout;
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => return Some(status),
                Ok(None) if Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(10));
                }
                _ => return None,
            }
        }
    }

    fn fail(&mut self, reason: &str) {
        if self.dead.is_none() {
            self.dead = Some(reason.to_string());
        }
        let _ = self.child.kill();
    }
}

impl Drop for Sidecar {
    fn drop(&mut self) {
        // Closing stdin lets a cooperative sidecar exit by itself; kill covers
        // the rest. Never leave an orphaned plugin process behind.
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}
