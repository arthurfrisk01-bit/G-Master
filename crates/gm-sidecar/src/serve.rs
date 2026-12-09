//! 插件侧的通用服务循环：把 sidecar 协议 v1 的请求映射到一个 `DisplayDriver`。
//!
//! 用 Rust 写驱动插件时，只需实现 `gm_core::DisplayDriver`，然后在 `main` 里调用
//! [`serve`]；握手、信封、base64、错误码都在这里处理。这是平台的通用能力，
//! 不包含任何设备知识：方法与 `DisplayDriver` 一一对应。
//!
//! ```text
//! hello         → 返回 protocol + name（不调用驱动）
//! connect       → DisplayDriver::connect(descriptor)
//! capabilities  → DisplayDriver::capabilities()
//! begin_session → DisplayDriver::begin_session()
//! submit        → DisplayDriver::submit(frame) → receipt
//! command       → DisplayDriver::command(name, payload) → {"reply": base64}
//! disconnect    → DisplayDriver::disconnect()
//! ```
//!
//! stdout 只写协议行；日志请写 stderr。

use std::io::{self, BufRead, Write};

use gm_core::driver::DisplayDriver;
use gm_core::error::Error;
use gm_json::Value;

use crate::protocol;

/// 在当前进程的 stdin/stdout 上讲协议，直到 stdin 关闭。
pub fn serve(driver: &mut dyn DisplayDriver, name: &str) -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    serve_io(driver, name, stdin.lock(), stdout.lock())
}

/// 与 [`serve`] 相同，但输入输出由调用方提供（便于测试）。
///
/// 空行忽略；不是 JSON 或没有整数 `id` 的行无法应答，记到 stderr 后跳过。
/// stdin 关闭时，若驱动仍连着设备，会尽力调用一次 `disconnect` 释放句柄。
pub fn serve_io<R: BufRead, W: Write>(
    driver: &mut dyn DisplayDriver,
    name: &str,
    input: R,
    mut output: W,
) -> io::Result<()> {
    let mut connected = false;
    for line in input.lines() {
        let line = line?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line.len() > protocol::MAX_LINE_BYTES {
            eprintln!(
                "{name}: 请求超过 {} 字节上限，已忽略",
                protocol::MAX_LINE_BYTES
            );
            continue;
        }
        let request = match gm_json::parse(line) {
            Ok(request) => request,
            Err(error) => {
                eprintln!("{name}: 请求不是合法 JSON: {error}");
                continue;
            }
        };
        let Some(id) = request.get("id").and_then(Value::as_u64) else {
            eprintln!("{name}: 请求缺少整数 id，无法应答");
            continue;
        };
        let method = request.get("method").and_then(Value::as_str).unwrap_or("");
        let params = request.get("params").cloned().unwrap_or(Value::Null);
        let result = dispatch(driver, name, method, &params, &mut connected);
        let reply = match result {
            Ok(result) => Value::object([("id", Value::number(id as f64)), ("result", result)]),
            Err(error) => Value::object([
                ("id", Value::number(id as f64)),
                ("error", protocol::error_value(&error)),
            ]),
        };
        writeln!(output, "{}", reply.to_json())?;
        output.flush()?;
    }
    if connected {
        let _ = driver.disconnect();
    }
    Ok(())
}

fn dispatch(
    driver: &mut dyn DisplayDriver,
    name: &str,
    method: &str,
    params: &Value,
    connected: &mut bool,
) -> Result<Value, Error> {
    match method {
        "hello" => {
            let protocol_version = params.get("protocol").and_then(Value::as_u64);
            if let Some(version) = protocol_version {
                if version != protocol::PROTOCOL_VERSION as u64 {
                    return Err(Error::Driver(format!(
                        "不支持协议版本 {version}（本插件只讲 {}）",
                        protocol::PROTOCOL_VERSION
                    )));
                }
            }
            Ok(Value::object([
                ("protocol", Value::number(protocol::PROTOCOL_VERSION as f64)),
                ("name", Value::string(name)),
            ]))
        }
        "connect" => {
            let descriptor = params
                .get("descriptor")
                .ok_or_else(|| Error::Driver("connect 缺少 descriptor".into()))
                .and_then(|value| protocol::descriptor_from_value(value).map_err(Error::Driver))?;
            driver.connect(&descriptor)?;
            *connected = true;
            Ok(Value::Null)
        }
        "capabilities" => Ok(protocol::capabilities_value(&driver.capabilities()?)),
        "begin_session" => {
            driver.begin_session()?;
            Ok(Value::Null)
        }
        "submit" => {
            let frame = params
                .get("frame")
                .ok_or_else(|| Error::Driver("submit 缺少 frame".into()))
                .and_then(|value| protocol::frame_from_value(value).map_err(Error::Driver))?;
            Ok(protocol::receipt_value(&driver.submit(&frame)?))
        }
        "command" => {
            let command = params
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| Error::Driver("command 缺少 name".into()))?;
            let payload = params
                .get("payload")
                .and_then(Value::as_str)
                .map(protocol::base64_decode)
                .transpose()
                .map_err(Error::Driver)?
                .unwrap_or_default();
            let reply = driver.command(command, &payload)?;
            Ok(Value::object([(
                "reply",
                Value::string(protocol::base64_encode(&reply)),
            )]))
        }
        "disconnect" => {
            *connected = false;
            driver.disconnect()?;
            Ok(Value::Null)
        }
        other => Err(Error::Unsupported(format!("未知方法 `{other}`"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gm_core::capability::DisplayCapabilities;
    use gm_core::device::DeviceDescriptor;
    use gm_core::error::Result;
    use gm_core::frame::{DisplayFrame, FrameReceipt};

    #[derive(Default)]
    struct Recorder {
        calls: Vec<String>,
    }

    impl DisplayDriver for Recorder {
        fn name(&self) -> &str {
            "recorder"
        }
        fn connect(&mut self, descriptor: &DeviceDescriptor) -> Result<()> {
            self.calls.push(format!(
                "connect {:04x}:{:04x}",
                descriptor.usb.vid, descriptor.usb.pid
            ));
            Ok(())
        }
        fn capabilities(&self) -> Result<DisplayCapabilities> {
            Ok(DisplayCapabilities::jpeg_panel(64, 32, 10).unverified())
        }
        fn begin_session(&mut self) -> Result<()> {
            self.calls.push("begin_session".into());
            Ok(())
        }
        fn submit(&mut self, frame: &DisplayFrame) -> Result<FrameReceipt> {
            self.calls.push(format!("submit {}", frame.bytes.len()));
            Ok(FrameReceipt {
                bytes: frame.bytes.len(),
                packets: 1,
                elapsed_us: 0,
                acknowledged: false,
            })
        }
        fn disconnect(&mut self) -> Result<()> {
            self.calls.push("disconnect".into());
            Ok(())
        }
    }

    fn run(driver: &mut Recorder, input: &str) -> Vec<Value> {
        let mut out = Vec::new();
        serve_io(driver, "test", input.as_bytes(), &mut out).unwrap();
        String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|line| gm_json::parse(line).unwrap())
            .collect()
    }

    #[test]
    fn maps_every_method_onto_the_driver() {
        let mut driver = Recorder::default();
        let input = concat!(
            r#"{"id":1,"method":"hello","params":{"protocol":1,"driver":"x.y"}}"#,
            "\n",
            r#"{"id":2,"method":"connect","params":{"descriptor":{"vid":4617,"pid":1,"interface":0,"vendor":"Acme","model":"TestPanel","serial":null,"revision":null}}}"#,
            "\n",
            r#"{"id":3,"method":"capabilities","params":{}}"#,
            "\n",
            r#"{"id":4,"method":"begin_session","params":{}}"#,
            "\n",
            r#"{"id":5,"method":"submit","params":{"frame":{"kind":"video","seq":1,"data":"AQID"}}}"#,
            "\n",
            r#"{"id":6,"method":"command","params":{"name":"x","payload":""}}"#,
            "\n",
            r#"{"id":7,"method":"disconnect","params":{}}"#,
            "\n",
        );
        let replies = run(&mut driver, input);
        assert_eq!(replies.len(), 7);
        for (index, reply) in replies.iter().enumerate() {
            assert_eq!(
                reply.get("id").and_then(Value::as_u64),
                Some(index as u64 + 1)
            );
        }
        assert_eq!(
            replies[0]
                .get("result")
                .and_then(|r| r.get("name"))
                .and_then(Value::as_str),
            Some("test")
        );
        let caps = protocol::capabilities_from_value(replies[2].get("result").unwrap()).unwrap();
        assert!(caps.unverified);
        let receipt = protocol::receipt_from_value(replies[4].get("result").unwrap()).unwrap();
        assert_eq!(receipt.bytes, 3);
        assert!(!receipt.acknowledged);
        // 驱动没实现 command：默认 Unsupported 原样透传成错误码。
        assert_eq!(
            replies[5]
                .get("error")
                .and_then(|e| e.get("code"))
                .and_then(Value::as_str),
            Some("unsupported")
        );
        assert_eq!(
            driver.calls,
            vec![
                "connect 1209:0001",
                "begin_session",
                "submit 3",
                "disconnect"
            ]
        );
    }

    #[test]
    fn bad_lines_are_skipped_and_eof_releases_the_device() {
        let mut driver = Recorder::default();
        let input = concat!(
            "not json\n",
            "\n",
            r#"{"method":"hello"}"#,
            "\n",
            r#"{"id":9,"method":"connect","params":{"descriptor":{"vid":1,"pid":2}}}"#,
            "\n",
            r#"{"id":10,"method":"nope","params":{}}"#,
            "\n",
        );
        let replies = run(&mut driver, input);
        assert_eq!(replies.len(), 2);
        assert_eq!(
            replies[1]
                .get("error")
                .and_then(|e| e.get("code"))
                .and_then(Value::as_str),
            Some("unsupported")
        );
        // stdin 关闭时仍连着：尽力断开一次。
        assert_eq!(driver.calls, vec!["connect 0001:0002", "disconnect"]);
    }

    #[test]
    fn hello_rejects_other_protocol_versions() {
        let mut driver = Recorder::default();
        let replies = run(
            &mut driver,
            "{\"id\":1,\"method\":\"hello\",\"params\":{\"protocol\":2}}\n",
        );
        assert!(replies[0].get("error").is_some());
    }
}
