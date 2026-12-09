//! # gm-json
//!
//! A tiny JSON **builder and parser** — enough to serve the local API, write
//! machine readable diagnostics and talk to driver sidecars, without pulling
//! `serde` into a workspace that has deliberately stayed dependency-free.
//!
//! The parser exists because the sidecar protocol is line-delimited JSON: the
//! host must read replies from a third-party process. It is strict (no trailing
//! commas, no comments, no duplicate-free shortcuts), depth limited and returns
//! byte offsets so a broken plugin is debuggable.
//!
//! ```rust
//! use gm_json::{parse, Value};
//!
//! let value = Value::object([
//!     ("ok", Value::bool(true)),
//!     ("cpu", Value::number(42.0)),
//!     ("scene", Value::string("dashboard")),
//! ]);
//! assert_eq!(value.to_json(), r#"{"ok":true,"cpu":42,"scene":"dashboard"}"#);
//! assert_eq!(parse(r#"{"cpu":42}"#).unwrap().get("cpu").and_then(Value::as_f64), Some(42.0));
//! ```

use std::fmt;
use std::fmt::Write as _;

/// A JSON value. Objects keep insertion order so output is deterministic.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Value>),
    Object(Vec<(String, Value)>),
}

impl Value {
    pub fn null() -> Self {
        Self::Null
    }

    pub fn bool(value: bool) -> Self {
        Self::Bool(value)
    }

    pub fn number(value: impl Into<f64>) -> Self {
        Self::Number(value.into())
    }

    pub fn string(value: impl Into<String>) -> Self {
        Self::String(value.into())
    }

    pub fn array(values: impl IntoIterator<Item = Value>) -> Self {
        Self::Array(values.into_iter().collect())
    }

    pub fn object(pairs: impl IntoIterator<Item = (impl Into<String>, Value)>) -> Self {
        Self::Object(
            pairs
                .into_iter()
                .map(|(key, value)| (key.into(), value))
                .collect(),
        )
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Self::Object(pairs) => pairs
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(value) => Some(*value),
            _ => None,
        }
    }

    /// Integer view of a number. `42.0` is accepted, `42.5` is not.
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Number(value) if value.is_finite() && *value >= 0.0 => {
                let rounded = value.trunc();
                if rounded == *value && rounded <= u64::MAX as f64 {
                    Some(rounded as u64)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Self::Array(values) => Some(values),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&[(String, Value)]> {
        match self {
            Self::Object(pairs) => Some(pairs),
            _ => None,
        }
    }

    /// Compact serialization, suitable for HTTP responses.
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        self.write_json(&mut out, None, 0);
        out
    }

    /// Two-space indented serialization, suitable for human-readable output.
    pub fn to_json_pretty(&self) -> String {
        let mut out = String::new();
        self.write_json(&mut out, Some(2), 0);
        out
    }

    fn write_json(&self, out: &mut String, indent: Option<usize>, depth: usize) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
            Self::Number(value) => out.push_str(&format_number(*value)),
            Self::String(value) => write_string(out, value),
            Self::Array(values) => {
                if values.is_empty() {
                    out.push_str("[]");
                    return;
                }
                out.push('[');
                for (index, value) in values.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    newline(out, indent, depth + 1);
                    value.write_json(out, indent, depth + 1);
                }
                newline(out, indent, depth);
                out.push(']');
            }
            Self::Object(pairs) => {
                if pairs.is_empty() {
                    out.push_str("{}");
                    return;
                }
                out.push('{');
                for (index, (key, value)) in pairs.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    newline(out, indent, depth + 1);
                    write_string(out, key);
                    out.push(':');
                    if indent.is_some() {
                        out.push(' ');
                    }
                    value.write_json(out, indent, depth + 1);
                }
                newline(out, indent, depth);
                out.push('}');
            }
        }
    }
}

fn newline(out: &mut String, indent: Option<usize>, depth: usize) {
    let Some(spaces) = indent else {
        return;
    };
    out.push('\n');
    for _ in 0..spaces * depth {
        out.push(' ');
    }
}

fn format_number(value: f64) -> String {
    if !value.is_finite() {
        // JSON has no NaN / Infinity.
        return "null".into();
    }
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        let mut text = format!("{value}");
        if text.contains('e') || text.contains('E') {
            // Keep exponent form valid JSON (Rust already emits `1e-5`).
            text = text.replace('E', "e");
        }
        text
    }
}

fn write_string(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            ch if (ch as u32) < 0x20 => {
                // Other control characters must be escaped as \u00XX.
                let _ = write!(out, "\\u{:04x}", ch as u32);
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
}

/// Maximum nesting depth accepted by [`parse`]. Deeper input is rejected rather
/// than risking a stack overflow from a hostile sidecar.
pub const MAX_DEPTH: usize = 64;

/// Where and why [`parse`] rejected a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    /// Byte offset into the input.
    pub offset: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "JSON 解析失败（第 {} 字节）: {}",
            self.offset, self.message
        )
    }
}

impl std::error::Error for ParseError {}

/// Parse one complete JSON document (RFC 8259 subset: no comments, no trailing
/// commas, no non-standard literals).
///
/// Numbers become `f64`; objects keep insertion order and reject duplicate
/// keys. The whole input must be consumed: trailing bytes are an error.
pub fn parse(text: &str) -> Result<Value, ParseError> {
    let mut parser = Parser {
        text,
        bytes: text.as_bytes(),
        pos: 0,
    };
    parser.skip_ws();
    let value = parser.value(0)?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(parser.error("JSON 之后还有多余内容"));
    }
    Ok(value)
}

struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn error(&self, message: impl Into<String>) -> ParseError {
        ParseError {
            offset: self.pos,
            message: message.into(),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn expect_word(&mut self, word: &[u8], value: Value) -> Result<Value, ParseError> {
        let end = self.pos + word.len();
        if self.bytes.get(self.pos..end) == Some(word) {
            self.pos = end;
            Ok(value)
        } else {
            Err(self.error(format!(
                "无法识别的字面量（期望 `{}`）",
                String::from_utf8_lossy(word)
            )))
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, ParseError> {
        if depth > MAX_DEPTH {
            return Err(self.error(format!("嵌套超过 {MAX_DEPTH} 层")));
        }
        match self.peek() {
            Some(b'{') => {
                self.pos += 1;
                self.object(depth)
            }
            Some(b'[') => {
                self.pos += 1;
                self.array(depth)
            }
            Some(b'"') => {
                self.pos += 1;
                Ok(Value::String(self.string()?))
            }
            Some(b't') => self.expect_word(b"true", Value::Bool(true)),
            Some(b'f') => self.expect_word(b"false", Value::Bool(false)),
            Some(b'n') => self.expect_word(b"null", Value::Null),
            Some(b'-' | b'0'..=b'9') => Ok(Value::Number(self.number()?)),
            Some(_) => Err(self.error("这里需要一个 JSON 值")),
            None => Err(self.error("内容意外结束，缺少 JSON 值")),
        }
    }

    fn object(&mut self, depth: usize) -> Result<Value, ParseError> {
        let mut pairs: Vec<(String, Value)> = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Value::Object(pairs));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(self.error("对象的键必须是字符串"));
            }
            self.pos += 1;
            let key = self.string()?;
            if pairs.iter().any(|(existing, _)| *existing == key) {
                return Err(self.error(format!("对象里有重复的键 `{key}`")));
            }
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(self.error("键之后需要冒号"));
            }
            self.pos += 1;
            self.skip_ws();
            let value = self.value(depth + 1)?;
            pairs.push((key, value));
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Value::Object(pairs));
                }
                _ => return Err(self.error("对象里需要逗号或右花括号")),
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Value, ParseError> {
        let mut values = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Value::Array(values));
        }
        loop {
            self.skip_ws();
            values.push(self.value(depth + 1)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Value::Array(values));
                }
                _ => return Err(self.error("数组里需要逗号或右方括号")),
            }
        }
    }

    /// Called with the opening quote already consumed.
    fn string(&mut self) -> Result<String, ParseError> {
        let mut out = String::new();
        loop {
            let Some(byte) = self.peek() else {
                return Err(self.error("字符串没有闭合"));
            };
            match byte {
                b'"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.pos += 1;
                    self.escape(&mut out)?;
                }
                0x00..=0x1f => {
                    return Err(self.error("字符串里不允许未转义的控制字符"));
                }
                _ => {
                    let ch = self.text[self.pos..]
                        .chars()
                        .next()
                        .expect("pos points at a UTF-8 character");
                    out.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
    }

    fn escape(&mut self, out: &mut String) -> Result<(), ParseError> {
        let Some(byte) = self.peek() else {
            return Err(self.error("转义序列没有结束"));
        };
        self.pos += 1;
        match byte {
            b'"' => out.push('"'),
            b'\\' => out.push('\\'),
            b'/' => out.push('/'),
            b'b' => out.push('\u{08}'),
            b'f' => out.push('\u{0c}'),
            b'n' => out.push('\n'),
            b'r' => out.push('\r'),
            b't' => out.push('\t'),
            b'u' => {
                let high = self.hex4()?;
                let code = if (0xd800..=0xdbff).contains(&high) {
                    if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                        return Err(self.error("高位代理项后必须跟低位代理项"));
                    }
                    self.pos += 2;
                    let low = self.hex4()?;
                    if !(0xdc00..=0xdfff).contains(&low) {
                        return Err(self.error("低位代理项不在 0xDC00..=0xDFFF"));
                    }
                    0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00)
                } else if (0xdc00..=0xdfff).contains(&high) {
                    return Err(self.error("孤立的低位代理项"));
                } else {
                    high
                };
                let ch = char::from_u32(code)
                    .ok_or_else(|| self.error(format!("非法 Unicode 码点 U+{code:04X}")))?;
                out.push(ch);
            }
            _ => return Err(self.error("未知的转义字符")),
        }
        Ok(())
    }

    fn hex4(&mut self) -> Result<u32, ParseError> {
        let Some(slice) = self.bytes.get(self.pos..self.pos + 4) else {
            return Err(self.error("\\u 后需要 4 个十六进制数字"));
        };
        let text = std::str::from_utf8(slice).map_err(|_| self.error("\\u 转义不是 ASCII"))?;
        if !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(self.error("\\u 后需要 4 个十六进制数字"));
        }
        let code = u32::from_str_radix(text, 16).map_err(|_| self.error("非法 \\u 转义"))?;
        self.pos += 4;
        Ok(code)
    }

    fn number(&mut self) -> Result<f64, ParseError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => {
                self.pos += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(self.error("数字不能有前导零"));
                }
            }
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(self.error("数字缺少整数部分")),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.error("小数点后需要数字"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.error("指数部分需要数字"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let text = &self.text[start..self.pos];
        text.parse::<f64>()
            .map_err(|_| self.error(format!("非法数字 {text:?}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_objects_and_arrays_in_order() {
        let value = Value::object([
            ("ok", Value::bool(true)),
            ("cpu", Value::number(42.0)),
            ("scene", Value::string("dashboard")),
            (
                "temps",
                Value::array([Value::number(61.5), Value::number(58.0)]),
            ),
        ]);
        assert_eq!(
            value.to_json(),
            r#"{"ok":true,"cpu":42,"scene":"dashboard","temps":[61.5,58]}"#
        );
    }

    #[test]
    fn escapes_strings_and_control_characters() {
        let value = Value::string("a\"b\\c\nd\te\u{1}");
        assert_eq!(value.to_json(), r#""a\"b\\c\nd\te\u0001""#);
    }

    #[test]
    fn handles_non_finite_numbers_as_null() {
        assert_eq!(Value::number(f64::NAN).to_json(), "null");
        assert_eq!(Value::number(f64::INFINITY).to_json(), "null");
        assert_eq!(Value::number(-0.5).to_json(), "-0.5");
    }

    #[test]
    fn pretty_output_is_indented_and_valid() {
        let value = Value::object([
            ("ok", Value::bool(false)),
            ("nested", Value::object([("x", Value::null())])),
        ]);
        assert_eq!(
            value.to_json_pretty(),
            "{\n  \"ok\": false,\n  \"nested\": {\n    \"x\": null\n  }\n}"
        );
    }

    #[test]
    fn empty_containers_stay_compact() {
        assert_eq!(Value::array(std::iter::empty::<Value>()).to_json(), "[]");
        assert_eq!(Value::object(Vec::<(String, Value)>::new()).to_json(), "{}");
    }

    #[test]
    fn get_reads_object_fields() {
        let value = Value::object([("scene", Value::string("clock"))]);
        assert_eq!(
            value.get("scene").and_then(|v| match v {
                Value::String(text) => Some(text.as_str()),
                _ => None,
            }),
            Some("clock")
        );
        assert!(value.get("missing").is_none());
        assert!(Value::Null.get("x").is_none());
    }

    // ---------------------------------------------------------------- parser

    #[test]
    fn parses_scalars_and_containers() {
        assert_eq!(parse("null").unwrap(), Value::Null);
        assert_eq!(parse(" true ").unwrap(), Value::Bool(true));
        assert_eq!(parse("-1.5e2").unwrap(), Value::Number(-150.0));
        assert_eq!(parse(r#""hi""#).unwrap(), Value::string("hi"));
        let value = parse(r#"{"a":[1,2,{"b":false}],"c":null}"#).unwrap();
        assert_eq!(value.get("a").and_then(Value::as_array).unwrap().len(), 3);
        assert_eq!(
            value
                .get("a")
                .and_then(Value::as_array)
                .and_then(|items| items[2].get("b"))
                .and_then(Value::as_bool),
            Some(false)
        );
    }

    #[test]
    fn round_trips_through_builder() {
        let value = Value::object([
            ("ok", Value::bool(true)),
            ("cpu", Value::number(42.0)),
            ("name", Value::string("a\"b\\c\nd\te\u{1}")),
            (
                "nested",
                Value::array([Value::Null, Value::number(-0.5), Value::string("")]),
            ),
        ]);
        let text = value.to_json();
        assert_eq!(parse(&text).unwrap(), value);
    }

    #[test]
    fn decodes_escapes_and_surrogate_pairs() {
        assert_eq!(
            parse(r#""\u4f60\u597d\n\t\"\\\/""#).unwrap(),
            Value::string("你好\n\t\"\\/")
        );
        // U+1F600 = surrogate pair D83D DE00.
        assert_eq!(parse(r#""\uD83D\uDE00""#).unwrap(), Value::string("😀"));
    }

    #[test]
    fn accepts_numeric_forms() {
        for (text, expected) in [
            ("0", 0.0),
            ("-0", 0.0),
            ("1", 1.0),
            ("-12", -12.0),
            ("0.25", 0.25),
            ("1e3", 1000.0),
            ("1E-3", 0.001),
            ("2.5e+2", 250.0),
        ] {
            assert_eq!(parse(text).unwrap(), Value::Number(expected), "{text}");
        }
    }

    #[test]
    fn rejects_malformed_documents() {
        for text in [
            "",
            "   ",
            "{",
            "[1,]",
            "{\"a\":1,}",
            "{\"a\" 1}",
            "{\"a\":}",
            "01",
            "1.",
            ".5",
            "+1",
            "1 2",
            "truefalse",
            "nul",
            r#""unterminated"#,
            r#""bad\q""#,
            r#""\u12""#,
            r#""\uD800""#,
            "{\"a\":1,\"a\":2}",
            "\"\u{1}\"",
            "{1:2}",
        ] {
            assert!(parse(text).is_err(), "should reject {text:?}");
        }
    }

    #[test]
    fn reports_offsets_and_limits_depth() {
        let error = parse("{\"a\": ]").unwrap_err();
        assert_eq!(error.offset, 6);
        assert!(error.to_string().contains("第 6 字节"));

        let deep = format!("{}{}", "[".repeat(MAX_DEPTH + 2), "]".repeat(MAX_DEPTH + 2));
        let error = parse(&deep).unwrap_err();
        assert!(error.message.contains("嵌套超过"), "{error}");
    }

    #[test]
    fn accessors_are_strict() {
        assert_eq!(Value::number(42.0).as_u64(), Some(42));
        assert_eq!(Value::number(42.5).as_u64(), None);
        assert_eq!(Value::number(-1.0).as_u64(), None);
        assert_eq!(Value::string("x").as_f64(), None);
        assert_eq!(
            Value::object([("k", Value::Null)])
                .as_object()
                .map(|p| p.len()),
            Some(1)
        );
        assert_eq!(Value::Null.as_array().map(|a| a.len()), None);
    }
}
