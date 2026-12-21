//! Wire format between the host and a driver sidecar.
//!
//! One JSON object per line, UTF-8, no framing beyond `\n`. The host sends
//! requests; the sidecar answers with the same `id`. There is exactly one
//! in-flight request per process, so a reply with a different id is a protocol
//! error rather than something to reorder.
//!
//! ```text
//! host   -> {"id":1,"method":"hello","params":{"protocol":1,"driver":"acme.panel"}}
//! plugin -> {"id":1,"result":{"protocol":1,"name":"ACME panel"}}
//!
//! host   -> {"id":2,"method":"submit","params":{"frame":{"kind":"video","seq":7,"data":"/9j/..."}}}
//! plugin -> {"id":2,"result":{"bytes":30123,"packets":60,"elapsed_us":1500,"acknowledged":false}}
//!
//! plugin -> {"id":3,"error":{"code":"unsupported","message":"command `fan` is not implemented"}}
//! ```

use gm_core::capability::{DisplayCapabilities, PixelFormat};
use gm_core::device::{DeviceDescriptor, UsbId};
use gm_core::error::Error;
use gm_core::frame::{DisplayFrame, FrameKind, FrameReceipt};
use gm_json::Value;

/// Protocol revision understood by this build.
pub const PROTOCOL_VERSION: u32 = 1;

/// Longest line the host accepts from a sidecar. A broken plugin must not make
/// the host allocate without bound.
pub const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;

/// Encode one request as a JSON line (without the trailing newline).
pub fn request_line(id: u64, method: &str, params: Value) -> String {
    Value::object([
        ("id", Value::number(id as f64)),
        ("method", Value::string(method)),
        ("params", params),
    ])
    .to_json()
}

/// Parse a reply line into `(id, result-or-error)`.
///
/// Unknown fields are ignored (forward compatibility), but a missing id, a
/// missing payload or a malformed error object is rejected.
pub fn parse_response(line: &str) -> Result<(u64, Result<Value, Error>), String> {
    if line.len() > MAX_LINE_BYTES {
        return Err(format!("sidecar 响应超过 {} 字节上限", MAX_LINE_BYTES));
    }
    let value =
        gm_json::parse(line).map_err(|error| format!("sidecar 响应不是合法 JSON: {error}"))?;
    if value.as_object().is_none() {
        return Err("sidecar 响应必须是 JSON 对象".into());
    }
    let id = value
        .get("id")
        .and_then(Value::as_u64)
        .ok_or_else(|| "sidecar 响应缺少整数 id".to_string())?;
    match (value.get("result"), value.get("error")) {
        (Some(result), None) => Ok((id, Ok(result.clone()))),
        (None, Some(error)) => Ok((id, Err(error_from_value(error)))),
        (Some(_), Some(_)) => Err("sidecar 响应同时包含 result 和 error".into()),
        (None, None) => Err("sidecar 响应既没有 result 也没有 error".into()),
    }
}

// ------------------------------------------------------------- descriptors

pub fn descriptor_value(descriptor: &DeviceDescriptor) -> Value {
    Value::object([
        ("vid", Value::number(descriptor.usb.vid as f64)),
        ("pid", Value::number(descriptor.usb.pid as f64)),
        ("interface", Value::number(descriptor.interface as f64)),
        ("vendor", Value::string(&descriptor.vendor)),
        ("model", Value::string(&descriptor.model)),
        (
            "serial",
            match &descriptor.serial {
                Some(serial) => Value::string(serial),
                None => Value::Null,
            },
        ),
        (
            "revision",
            match &descriptor.revision {
                Some(revision) => Value::string(revision),
                None => Value::Null,
            },
        ),
    ])
}

/// Decode `connect` params. Used by sidecars and by tests, so both sides agree
/// on defaults (interface 0, empty strings).
pub fn descriptor_from_value(value: &Value) -> Result<DeviceDescriptor, String> {
    let vid = usb_field(value, "vid")?;
    let pid = usb_field(value, "pid")?;
    let interface = value
        .get("interface")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .try_into()
        .map_err(|_| "interface 超出 u8 范围".to_string())?;
    let text = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let optional = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
    let mut descriptor = DeviceDescriptor::new(
        UsbId::new(vid, pid),
        text("vendor"),
        text("model"),
        interface,
    );
    if let Some(serial) = optional("serial") {
        descriptor = descriptor.with_serial(serial);
    }
    if let Some(revision) = optional("revision") {
        descriptor = descriptor.with_revision(revision);
    }
    Ok(descriptor)
}

fn usb_field(value: &Value, key: &str) -> Result<u16, String> {
    let number = value
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("descriptor 缺少整数 {key}"))?;
    number
        .try_into()
        .map_err(|_| format!("descriptor.{key} 超出 u16 范围"))
}

// ------------------------------------------------------------ capabilities

pub fn capabilities_value(caps: &DisplayCapabilities) -> Value {
    Value::object([
        ("schema_version", Value::number(caps.schema_version as f64)),
        ("width", Value::number(caps.width as f64)),
        ("height", Value::number(caps.height as f64)),
        (
            "formats",
            Value::array(caps.formats.iter().map(|format| {
                Value::string(match format {
                    PixelFormat::Rgb565 => "rgb565",
                    PixelFormat::Rgb888 => "rgb888",
                    PixelFormat::Jpeg => "jpeg",
                })
            })),
        ),
        (
            "orientation",
            Value::array(
                caps.orientation
                    .iter()
                    .map(|degrees| Value::number(*degrees as f64)),
            ),
        ),
        ("preferred_fps", Value::number(caps.preferred_fps as f64)),
        ("max_fps", Value::number(caps.max_fps as f64)),
        (
            "supports_partial_update",
            Value::bool(caps.supports_partial_update),
        ),
        ("still_image", Value::bool(caps.still_image)),
        ("animation", Value::bool(caps.animation)),
        ("video", Value::bool(caps.video)),
        ("brightness", Value::bool(caps.brightness)),
        ("unverified", Value::bool(caps.unverified)),
    ])
}

/// Decode a capability object. Unknown fields and unknown pixel formats are
/// rejected: a sidecar must not smuggle in a format the host cannot check.
pub fn capabilities_from_value(value: &Value) -> Result<DisplayCapabilities, String> {
    let number = |key: &str| -> Result<u32, String> {
        value
            .get(key)
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("capabilities 缺少整数 {key}"))
            .and_then(|n| {
                n.try_into()
                    .map_err(|_| format!("capabilities.{key} 超出 u32 范围"))
            })
    };
    let schema_version: u16 = number("schema_version")?
        .try_into()
        .map_err(|_| "schema_version 超出 u16 范围".to_string())?;
    let width: u16 = number("width")?
        .try_into()
        .map_err(|_| "width 超出 u16 范围".to_string())?;
    let height: u16 = number("height")?
        .try_into()
        .map_err(|_| "height 超出 u16 范围".to_string())?;
    let formats = value
        .get("formats")
        .and_then(Value::as_array)
        .ok_or_else(|| "capabilities 缺少 formats 数组".to_string())?
        .iter()
        .map(|item| match item.as_str() {
            Some("rgb565") => Ok(PixelFormat::Rgb565),
            Some("rgb888") => Ok(PixelFormat::Rgb888),
            Some("jpeg") => Ok(PixelFormat::Jpeg),
            Some(other) => Err(format!("未知像素格式 `{other}`")),
            None => Err("formats 里需要字符串".to_string()),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let orientation = match value.get("orientation") {
        Some(items) => items
            .as_array()
            .ok_or_else(|| "orientation 需要数组".to_string())?
            .iter()
            .map(|item| {
                item.as_u64()
                    .and_then(|n| u16::try_from(n).ok())
                    .ok_or_else(|| "orientation 需要 0..=65535 的整数".to_string())
            })
            .collect::<Result<Vec<_>, _>>()?,
        None => vec![0],
    };
    let flag =
        |key: &str, default: bool| value.get(key).and_then(Value::as_bool).unwrap_or(default);
    let caps = DisplayCapabilities {
        schema_version,
        width,
        height,
        formats,
        orientation,
        preferred_fps: number("preferred_fps")?,
        max_fps: number("max_fps")?,
        supports_partial_update: flag("supports_partial_update", false),
        still_image: flag("still_image", true),
        animation: flag("animation", true),
        video: flag("video", false),
        brightness: flag("brightness", false),
        unverified: flag("unverified", true),
    };
    caps.validate().map_err(|error| error.to_string())?;
    Ok(caps)
}

// ------------------------------------------------------------------ frames

/// `submit` params.
pub fn submit_params(frame: &DisplayFrame) -> Value {
    Value::object([("frame", frame_value(frame))])
}

pub fn frame_value(frame: &DisplayFrame) -> Value {
    Value::object([
        (
            "kind",
            Value::string(match frame.kind {
                FrameKind::Still => "still",
                FrameKind::Video => "video",
            }),
        ),
        ("seq", Value::number(frame.seq as f64)),
        ("data", Value::string(base64_encode(&frame.bytes))),
    ])
}

pub fn frame_from_value(value: &Value) -> Result<DisplayFrame, String> {
    let kind = match value.get("kind").and_then(Value::as_str) {
        Some("still") | None => FrameKind::Still,
        Some("video") => FrameKind::Video,
        Some(other) => return Err(format!("未知帧类型 `{other}`")),
    };
    let seq = value.get("seq").and_then(Value::as_u64).unwrap_or(0);
    let data = value
        .get("data")
        .and_then(Value::as_str)
        .ok_or_else(|| "帧缺少 data 字符串".to_string())?;
    let bytes = base64_decode(data)?;
    if bytes.is_empty() {
        return Err("帧数据为空".into());
    }
    Ok(DisplayFrame::new(kind, bytes, seq))
}

pub fn receipt_value(receipt: &FrameReceipt) -> Value {
    Value::object([
        ("bytes", Value::number(receipt.bytes as f64)),
        ("packets", Value::number(receipt.packets as f64)),
        ("elapsed_us", Value::number(receipt.elapsed_us as f64)),
        ("acknowledged", Value::bool(receipt.acknowledged)),
    ])
}

pub fn receipt_from_value(value: &Value) -> Result<FrameReceipt, String> {
    let number = |key: &str| value.get(key).and_then(Value::as_u64).unwrap_or(0);
    Ok(FrameReceipt {
        bytes: number("bytes") as usize,
        packets: number("packets") as usize,
        elapsed_us: number("elapsed_us") as u128,
        acknowledged: value
            .get("acknowledged")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

// ------------------------------------------------------------------ errors

pub fn error_value(error: &Error) -> Value {
    let code = match error {
        Error::NotFound(_) => "not_found",
        Error::Driver(_) => "driver",
        Error::Transport(_) => "transport",
        Error::Unsupported(_) => "unsupported",
        Error::Capability(_) => "capability",
        Error::NotReady { .. } => "not_ready",
        Error::AlreadyKnown(_) => "already_known",
    };
    let mut fields = vec![
        ("code", Value::string(code)),
        ("message", Value::string(error.to_string())),
    ];
    // `NotReady` carries structured `device`/`state`; emit them as optional
    // fields so hosts can rebuild the exact error. Older peers ignore unknown
    // fields, and `message` still holds the full human-readable text.
    if let Error::NotReady { device, state } = error {
        fields.push(("device", Value::string(device)));
        fields.push(("state", Value::string(state)));
    }
    Value::object(fields)
}

/// Decode an `error` object. An unknown code degrades to `Driver` so a newer
/// sidecar still produces a useful message instead of being unreadable.
///
/// `not_ready` and `already_known` map to their dedicated variants per the
/// protocol table. A `not_ready` object may carry optional `device`/`state`
/// fields; older or non-Rust sidecars that only send `code` + `message` are
/// still decoded from the canonical `device … is not ready (…)` text.
pub fn error_from_value(value: &Value) -> Error {
    let message = value
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("sidecar 未提供错误信息")
        .to_string();
    match value.get("code").and_then(Value::as_str) {
        Some("not_found") => Error::NotFound(message),
        Some("driver") => Error::Driver(message),
        Some("transport") => Error::Transport(message),
        Some("unsupported") => Error::Unsupported(message),
        Some("capability") => Error::Capability(message),
        Some("not_ready") => not_ready_from_value(value, message),
        Some("already_known") => Error::AlreadyKnown(message),
        Some("protocol") => Error::Driver(format!("sidecar 协议错误: {message}")),
        _ => Error::Driver(message),
    }
}

/// Rebuild `Error::NotReady` without losing the diagnostic text.
///
/// Structured `device`/`state` fields win. If a sidecar only sent `message`,
/// parse the format `Error::Display` produces; any other message is kept as
/// the state with an empty device.
fn not_ready_from_value(value: &Value, message: String) -> Error {
    let field = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
    let parsed = message
        .strip_prefix("device ")
        .and_then(|rest| rest.split_once(" is not ready ("))
        .and_then(|(device, state)| state.strip_suffix(')').map(|state| (device, state)))
        .map(|(device, state)| (device.to_string(), state.to_string()));
    let (device, state) = parsed.unwrap_or_else(|| (String::new(), message));
    Error::NotReady {
        device: field("device").unwrap_or(device),
        state: field("state").unwrap_or(state),
    }
}

// ------------------------------------------------------------------ base64

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[(triple >> 18) as usize & 0x3f] as char);
        out.push(ALPHABET[(triple >> 12) as usize & 0x3f] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(triple >> 6) as usize & 0x3f] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[triple as usize & 0x3f] as char
        } else {
            '='
        });
    }
    out
}

pub fn base64_decode(text: &str) -> Result<Vec<u8>, String> {
    let bytes = text.as_bytes();
    if bytes.len() % 4 != 0 {
        return Err("base64 长度必须是 4 的倍数".into());
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for (index, chunk) in bytes.chunks(4).enumerate() {
        let last = index + 1 == bytes.len() / 4;
        let padding = chunk.iter().rev().take_while(|byte| **byte == b'=').count();
        if padding > 2 || (!last && padding > 0) {
            return Err("base64 填充位置非法".into());
        }
        let mut triple = 0u32;
        for (offset, byte) in chunk.iter().enumerate() {
            let value = if *byte == b'=' {
                if offset < 4 - padding {
                    return Err("base64 填充前出现非填充字符".into());
                }
                0
            } else {
                decode_char(*byte).ok_or_else(|| "base64 含非法字符".to_string())?
            };
            triple = (triple << 6) | value;
        }
        let decoded = [(triple >> 16) as u8, (triple >> 8) as u8, triple as u8];
        out.extend_from_slice(&decoded[..3 - padding]);
    }
    Ok(out)
}

fn decode_char(byte: u8) -> Option<u32> {
    match byte {
        b'A'..=b'Z' => Some((byte - b'A') as u32),
        b'a'..=b'z' => Some((byte - b'a' + 26) as u32),
        b'0'..=b'9' => Some((byte - b'0' + 52) as u32),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_lines_are_single_line_objects() {
        let line = request_line(
            7,
            "submit",
            submit_params(&DisplayFrame::new(
                FrameKind::Video,
                vec![0xff, 0xd8, 0x01],
                3,
            )),
        );
        assert!(!line.contains('\n'));
        let value = gm_json::parse(&line).unwrap();
        assert_eq!(value.get("id").and_then(Value::as_u64), Some(7));
        assert_eq!(value.get("method").and_then(Value::as_str), Some("submit"));
        assert_eq!(
            value
                .get("params")
                .and_then(|p| p.get("frame"))
                .and_then(|f| f.get("kind"))
                .and_then(Value::as_str),
            Some("video")
        );
    }

    #[test]
    fn parses_results_and_errors() {
        let (id, payload) = parse_response(r#"{"id":2,"result":{"ok":true}}"#).unwrap();
        assert_eq!(id, 2);
        assert_eq!(
            payload.unwrap().get("ok").and_then(Value::as_bool),
            Some(true)
        );

        let (id, payload) =
            parse_response(r#"{"id":3,"error":{"code":"unsupported","message":"nope"}}"#).unwrap();
        assert_eq!(id, 3);
        assert_eq!(payload.unwrap_err(), Error::Unsupported("nope".into()));

        assert!(parse_response("[]").is_err());
        assert!(parse_response(r#"{"id":1}"#).is_err());
        assert!(parse_response(r#"{"id":1,"result":null,"error":{"message":"x"}}"#).is_err());
        assert!(parse_response(r#"{"result":1}"#).is_err());
        assert!(parse_response(r#"{"id":1,"error":{"code":"transport"}}"#).is_ok());
    }

    #[test]
    fn descriptors_round_trip() {
        let descriptor = DeviceDescriptor::new(UsbId::new(0x2e3c, 1), "ACME", "ST-9", 2)
            .with_serial("S1")
            .with_revision("1.2");
        let value = descriptor_value(&descriptor);
        assert_eq!(descriptor_from_value(&value).unwrap(), descriptor);

        // Optional fields may be absent; interface defaults to 0.
        let minimal = gm_json::parse(r#"{"vid":1,"pid":2}"#).unwrap();
        let parsed = descriptor_from_value(&minimal).unwrap();
        assert_eq!(parsed.usb, UsbId::new(1, 2));
        assert_eq!(parsed.interface, 0);
        assert!(descriptor_from_value(&gm_json::parse(r#"{"vid":1}"#).unwrap()).is_err());
    }

    #[test]
    fn capabilities_round_trip_and_validate() {
        let caps = DisplayCapabilities::jpeg_panel(480, 480, 24);
        let value = capabilities_value(&caps);
        let parsed = capabilities_from_value(&value).unwrap();
        assert_eq!(parsed, caps);

        let mut bad = capabilities_value(&caps);
        if let Value::Object(pairs) = &mut bad {
            for (key, value) in pairs.iter_mut() {
                if key == "max_fps" {
                    *value = Value::number(0.0);
                }
            }
        }
        assert!(capabilities_from_value(&bad)
            .unwrap_err()
            .contains("max_fps"));
    }

    #[test]
    fn frames_and_receipts_round_trip() {
        let jpeg = vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46];
        let frame = DisplayFrame::new(FrameKind::Still, jpeg.clone(), 9);
        let params = submit_params(&frame);
        let decoded = frame_from_value(params.get("frame").unwrap()).unwrap();
        assert_eq!(decoded, frame);

        let receipt = FrameReceipt {
            bytes: 8,
            packets: 2,
            elapsed_us: 123,
            acknowledged: true,
        };
        assert_eq!(
            receipt_from_value(&receipt_value(&receipt)).unwrap(),
            receipt
        );
    }

    #[test]
    fn base64_round_trips_all_lengths() {
        for len in 0..32usize {
            let bytes: Vec<u8> = (0..len).map(|i| (i * 37 % 256) as u8).collect();
            let encoded = base64_encode(&bytes);
            assert_eq!(base64_decode(&encoded).unwrap(), bytes, "len {len}");
            assert_eq!(encoded.len(), len.div_ceil(3) * 4);
        }
        assert_eq!(base64_encode(b"hello"), "aGVsbG8=");
        assert_eq!(base64_decode("aGVsbG8=").unwrap(), b"hello");
    }

    #[test]
    fn base64_rejects_garbage() {
        for text in ["a", "ab", "abc", "a===", "!!!!", "ab=c"] {
            assert!(base64_decode(text).is_err(), "{text}");
        }
    }

    #[test]
    fn errors_map_to_stable_codes() {
        for (error, code) in [
            (Error::NotFound("x".into()), "not_found"),
            (Error::Driver("x".into()), "driver"),
            (Error::Transport("x".into()), "transport"),
            (Error::Unsupported("x".into()), "unsupported"),
            (Error::Capability("x".into()), "capability"),
            (Error::AlreadyKnown("x".into()), "already_known"),
        ] {
            let value = error_value(&error);
            assert_eq!(value.get("code").and_then(Value::as_str), Some(code));
            assert!(error_from_value(&value).to_string().contains('x'));
        }
        let unknown = gm_json::parse(r#"{"code":"future","message":"hi"}"#).unwrap();
        assert_eq!(error_from_value(&unknown), Error::Driver("hi".into()));
    }

    #[test]
    fn error_codes_round_trip() {
        // The wire carries `Error::Display` as `message`, so string variants
        // keep their payload as a substring rather than byte-for-byte
        // equality; `not_ready` is exact because device/state travel as fields.
        let cases = [
            (Error::NotFound("missing".into()), "not_found", "missing"),
            (Error::Driver("boom".into()), "driver", "boom"),
            (Error::Transport("io".into()), "transport", "io"),
            (Error::Unsupported("nope".into()), "unsupported", "nope"),
            (
                Error::Capability("bad frame".into()),
                "capability",
                "bad frame",
            ),
            (
                Error::NotReady {
                    device: "acme panel".into(),
                    state: "session not open".into(),
                },
                "not_ready",
                "session not open",
            ),
            (
                Error::AlreadyKnown("acme:0001".into()),
                "already_known",
                "acme:0001",
            ),
        ];
        for (error, code, payload) in cases {
            let value = error_value(&error);
            assert_eq!(value.get("code").and_then(Value::as_str), Some(code));
            let decoded = error_from_value(&value);
            assert_eq!(
                std::mem::discriminant(&decoded),
                std::mem::discriminant(&error),
                "variant for {code}"
            );
            assert!(
                decoded.to_string().contains(payload),
                "payload for {code}: {decoded}"
            );
            if let Error::NotReady { device, state } = error {
                assert_eq!(
                    decoded,
                    Error::NotReady { device, state },
                    "not_ready round trip"
                );
            }
        }
    }

    #[test]
    fn error_codes_decode_from_bare_messages() {
        // Sidecars written against the bare {code, message} shape (including
        // the Python example and older Rust builds) must still decode.
        let cases = [
            (
                r#"{"code":"not_found","message":"m"}"#,
                Error::NotFound("m".into()),
            ),
            (
                r#"{"code":"driver","message":"m"}"#,
                Error::Driver("m".into()),
            ),
            (
                r#"{"code":"transport","message":"m"}"#,
                Error::Transport("m".into()),
            ),
            (
                r#"{"code":"unsupported","message":"m"}"#,
                Error::Unsupported("m".into()),
            ),
            (
                r#"{"code":"capability","message":"m"}"#,
                Error::Capability("m".into()),
            ),
            (
                r#"{"code":"already_known","message":"m"}"#,
                Error::AlreadyKnown("m".into()),
            ),
            (
                r#"{"code":"not_ready","message":"device acme panel is not ready (session not open)"}"#,
                Error::NotReady {
                    device: "acme panel".into(),
                    state: "session not open".into(),
                },
            ),
            (
                r#"{"code":"protocol","message":"bad envelope"}"#,
                Error::Driver("sidecar 协议错误: bad envelope".into()),
            ),
            (
                r#"{"code":"future","message":"hi"}"#,
                Error::Driver("hi".into()),
            ),
        ];
        for (line, expected) in cases {
            let value = gm_json::parse(line).unwrap();
            assert_eq!(error_from_value(&value), expected, "decode {line}");
        }
    }

    #[test]
    fn not_ready_keeps_unstructured_messages() {
        // A sidecar may send free-form text with no device/state; keep it as
        // the state so the diagnostic is never dropped.
        let value = gm_json::parse(r#"{"code":"not_ready","message":"设备尚未连接"}"#).unwrap();
        let error = error_from_value(&value);
        assert_eq!(
            error,
            Error::NotReady {
                device: String::new(),
                state: "设备尚未连接".into(),
            }
        );
        assert!(error.to_string().contains("设备尚未连接"));

        // Structured fields win over the message text when both are present.
        let value = gm_json::parse(
            r#"{"code":"not_ready","message":"ignored","device":"dev","state":"busy"}"#,
        )
        .unwrap();
        assert_eq!(
            error_from_value(&value),
            Error::NotReady {
                device: "dev".into(),
                state: "busy".into(),
            }
        );
    }
}
