use chrono::{SecondsFormat, TimeZone, Utc};

/// 当前 UTC 时间，毫秒。所有持久化时间戳都用它，展示时再格式化。
pub fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

pub fn iso_from_ms(ms: i64) -> String {
    Utc.timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.to_rfc3339_opts(SecondsFormat::Secs, true))
        .unwrap_or_else(|| "1970-01-01T00:00:00Z".to_string())
}

pub fn validate_version(version: &str) -> Option<(u32, u32, u32)> {
    let mut parts = version.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    let patch = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// 只接受 https 来源地址。这里不做完整 URL 解析；作用是把明显不是地址的
/// 内容挡在目录之外，展示时链接仍会被浏览器按 URL 规则处理。
pub fn validate_source_url(value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("来源地址不能为空".to_string());
    }
    if value.chars().count() > 512 {
        return Err("来源地址过长（最多 512 个字符）".to_string());
    }
    if !value.starts_with("https://") {
        return Err("来源地址必须是 https:// 开头的 URL".to_string());
    }
    if value.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return Err("来源地址不能包含空白或控制字符".to_string());
    }
    let authority = value["https://".len()..]
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    if host_port.is_empty() || host_port.starts_with(':') {
        return Err("来源地址缺少主机名".to_string());
    }
    Ok(value.to_string())
}

/// 校验并裁剪一段纯文本元数据。`allow_newlines` 为真时允许换行与制表符
/// （更新日志）；其余字段只允许单行文本。
pub fn validate_text(
    field: &str,
    value: &str,
    max_chars: usize,
    allow_newlines: bool,
) -> Result<String, String> {
    let value = value.trim();
    if value.chars().count() > max_chars {
        return Err(format!("{field}过长（最多 {max_chars} 个字符）"));
    }
    for ch in value.chars() {
        if ch.is_control() {
            let ok = allow_newlines && matches!(ch, '\n' | '\r' | '\t');
            if !ok {
                return Err(format!("{field}包含控制字符"));
            }
        }
    }
    Ok(value.to_string())
}

pub fn validate_optional_text(
    field: &str,
    value: Option<&str>,
    max_chars: usize,
    allow_newlines: bool,
) -> Result<Option<String>, String> {
    match value {
        None => Ok(None),
        Some(value) => {
            let value = validate_text(field, value, max_chars, allow_newlines)?;
            Ok(if value.is_empty() { None } else { Some(value) })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_round_trip() {
        assert_eq!(validate_version("1.2.3"), Some((1, 2, 3)));
        assert_eq!(validate_version("01.002.0003"), Some((1, 2, 3)));
        assert_eq!(validate_version("1.2"), None);
        assert_eq!(validate_version("1.2.3.4"), None);
        assert_eq!(validate_version("1.2.x"), None);
    }

    #[test]
    fn source_url_is_https_only() {
        assert!(validate_source_url("https://github.com/a/b").is_ok());
        assert!(validate_source_url("http://github.com/a/b").is_err());
        assert!(validate_source_url("https://").is_err());
        assert!(validate_source_url("https://?repo=example").is_err());
        assert!(validate_source_url("https://#readme").is_err());
        assert!(validate_source_url("https://:443/path").is_err());
        assert!(validate_source_url("https://[::1]:443?q=1#readme").is_ok());
        assert!(validate_source_url("https://github.com/a b").is_err());
    }

    #[test]
    fn text_control_chars_are_rejected() {
        assert!(validate_text("名称", "ok", 10, false).is_ok());
        assert!(validate_text("名称", "bad\u{0000}", 10, false).is_err());
        assert!(validate_text("更新日志", "line1\nline2", 100, true).is_ok());
        assert!(validate_text("名称", "line1\nline2", 100, false).is_err());
    }
}
