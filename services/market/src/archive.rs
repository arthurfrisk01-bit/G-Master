use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read, Write};

use zip::read::ZipArchive;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use crate::model::Kind;
use crate::util::validate_text;

pub const MAX_PACKAGE_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_UNCOMPRESSED_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_ENTRIES: usize = 2048;
pub const MAX_PREVIEW_BYTES: usize = 2 * 1024 * 1024;
const MAX_MANIFEST_BYTES: u64 = 256 * 1024;
const MAX_PATH_BYTES: usize = 512;
const MAX_COMPONENT_CHARS: usize = 128;

const DATA_FILE_ALLOWLIST: &[&str] = &[
    "plugin.toml",
    "README.md",
    "LICENSE",
    "LICENSE.md",
    "CHANGELOG.md",
    "NOTICE",
    "preview.png",
    "preview.jpg",
    "preview.jpeg",
    "preview.webp",
];

struct Entry {
    data: Vec<u8>,
    unix_mode: u32,
}

#[derive(Debug)]
pub struct Preview {
    pub bytes: Vec<u8>,
    pub kind: &'static str,
}

#[derive(Debug)]
pub struct ParsedPackage {
    pub kind: Kind,
    pub plugin_id: String,
    pub version: String,
    pub name: String,
    pub description: String,
    pub api_version: u32,
    /// 规范化后的包：`plugin.toml` 在根，条目按路径排序，不含目录条目与额外元数据。
    pub package: Vec<u8>,
    pub preview: Option<Preview>,
}

pub fn process_upload(bytes: &[u8]) -> Result<ParsedPackage, String> {
    if bytes.is_empty() {
        return Err("上传内容为空".to_string());
    }
    if bytes.len() > MAX_PACKAGE_BYTES {
        return Err(format!(
            "包体过大（{} MB 上限）",
            MAX_PACKAGE_BYTES / 1024 / 1024
        ));
    }

    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| format!("不是有效的 ZIP 包：{error}"))?;
    if archive.len() > MAX_ENTRIES {
        return Err(format!("ZIP 条目过多（最多 {MAX_ENTRIES} 个）"));
    }

    let mut files: BTreeMap<String, Entry> = BTreeMap::new();
    let mut total_uncompressed: u64 = 0;

    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("无法读取 ZIP 条目 #{index}：{error}"))?;
        if entry.encrypted() {
            return Err("不支持加密的 ZIP 条目".to_string());
        }
        let raw_name = std::str::from_utf8(entry.name_raw())
            .map_err(|_| "ZIP 条目名必须是 UTF-8".to_string())?;
        let is_dir = entry.is_dir();
        let path = normalize_path(raw_name, is_dir)?;
        if is_dir {
            continue;
        }

        let unix_mode = entry.unix_mode().unwrap_or(0o644);
        let file_type = unix_mode & 0o170000;
        if file_type != 0 && file_type != 0o100000 {
            return Err(format!("{path} 不是普通文件（不允许符号链接或设备文件）"));
        }

        let remaining = MAX_UNCOMPRESSED_BYTES.saturating_sub(total_uncompressed);
        if entry.size() > remaining {
            return Err(format!(
                "解压后体积超过上限（{} MB）",
                MAX_UNCOMPRESSED_BYTES / 1024 / 1024
            ));
        }
        let mut data = Vec::new();
        entry
            .by_ref()
            .take(remaining + 1)
            .read_to_end(&mut data)
            .map_err(|error| format!("解压 {path} 失败：{error}"))?;
        if data.len() as u64 > remaining {
            return Err(format!(
                "解压后体积超过上限（{} MB）",
                MAX_UNCOMPRESSED_BYTES / 1024 / 1024
            ));
        }
        total_uncompressed += data.len() as u64;

        if path == "plugin.toml" && data.len() as u64 > MAX_MANIFEST_BYTES {
            return Err("plugin.toml 过大（上限 256 KiB）".to_string());
        }
        if files.contains_key(&path) {
            return Err(format!("ZIP 内存在重复条目：{path}"));
        }
        files.insert(
            path,
            Entry {
                data,
                unix_mode: unix_mode & 0o777,
            },
        );
    }

    if files.is_empty() {
        return Err("ZIP 包为空".to_string());
    }

    let mut files = strip_single_root_directory(files)?;
    check_tree(files.keys().map(String::as_str))?;

    let manifest_bytes = files
        .get("plugin.toml")
        .ok_or_else(|| "ZIP 根目录缺少 plugin.toml".to_string())?;
    let manifest_text = std::str::from_utf8(&manifest_bytes.data)
        .map_err(|_| "plugin.toml 必须是 UTF-8 文本".to_string())?;
    let manifest = gm_plugin::parse_manifest(manifest_text)
        .map_err(|error| format!("plugin.toml 无效：{error}"))?;
    let kind = Kind::from_plugin(manifest.kind)
        .ok_or_else(|| "市场第一版只接受 theme / scene / driver".to_string())?;

    let name = validate_text("名称", &manifest.name, 120, false)?;
    if name.is_empty() {
        return Err("名称不能为空".to_string());
    }
    let description = validate_text("描述", &manifest.description, 2000, true)?;

    match kind {
        Kind::Theme | Kind::Scene => {
            for path in files.keys() {
                if !DATA_FILE_ALLOWLIST.contains(&path.as_str()) {
                    return Err(format!(
                        "{kind:?} 包包含不允许的文件 `{path}`；数据包只允许 plugin.toml、README/LICENSE/CHANGELOG/NOTICE 与 preview.*"
                    ));
                }
            }
        }
        Kind::Driver => {
            let driver = manifest
                .driver
                .as_ref()
                .ok_or_else(|| "驱动清单缺少 [driver]".to_string())?;
            let executable = normalize_manifest_executable(
                driver
                    .executable
                    .to_str()
                    .ok_or_else(|| "executable 必须是 UTF-8 路径".to_string())?,
            )?;
            if executable == "plugin.toml" {
                return Err("executable 不能指向 plugin.toml".to_string());
            }
            if !files.contains_key(&executable) {
                return Err(format!(
                    "清单中的驱动可执行文件 `{executable}` 不在包内"
                ));
            }
            // Windows 上打包往往会丢失 Unix 可执行位。清单已经明确这个文件
            // 是驱动入口，规范化时补上执行位，Linux/macOS 宿主才能直接启动。
            if let Some(entry) = files.get_mut(&executable) {
                entry.unix_mode |= 0o111;
            }
        }
    }

    let preview = detect_preview(&files)?;

    let package = build_canonical_zip(&files)?;
    if package.len() > MAX_PACKAGE_BYTES {
        return Err(format!(
            "规范化后的包体过大（{} MB 上限）",
            MAX_PACKAGE_BYTES / 1024 / 1024
        ));
    }

    Ok(ParsedPackage {
        kind,
        plugin_id: manifest.id,
        version: manifest.version,
        name,
        description,
        api_version: manifest.api_version,
        package,
        preview,
    })
}

fn strip_single_root_directory(
    files: BTreeMap<String, Entry>,
) -> Result<BTreeMap<String, Entry>, String> {
    if files.contains_key("plugin.toml") {
        return Ok(files);
    }
    let prefixes: std::collections::BTreeSet<&str> = files
        .keys()
        .filter_map(|path| path.split('/').next())
        .collect();
    if prefixes.len() != 1 {
        return Err(
            "ZIP 根目录必须包含 plugin.toml，或只有一个顶层目录且其中包含 plugin.toml".to_string(),
        );
    }
    let prefix = prefixes.into_iter().next().unwrap_or("");
    let manifest_path = format!("{prefix}/plugin.toml");
    if !files.contains_key(&manifest_path) {
        return Err(format!(
            "ZIP 顶层目录 `{prefix}` 中缺少 plugin.toml"
        ));
    }
    let strip_prefix = format!("{prefix}/");
    let mut stripped = BTreeMap::new();
    for (path, entry) in files {
        let rest = path
            .strip_prefix(&strip_prefix)
            .ok_or_else(|| format!("条目 `{path}` 不在唯一的顶层目录中"))?;
        if stripped.insert(rest.to_string(), entry).is_some() {
            return Err(format!("去除顶层目录后出现重复条目：{rest}"));
        }
    }
    Ok(stripped)
}

/// 同时检查大小写不敏感的重名，以及文件/目录同名冲突——客户端在 Windows
/// 上解压时这些路径会互相覆盖或直接解压失败。
fn check_tree<'a>(paths: impl Iterator<Item = &'a str>) -> Result<(), String> {
    let mut seen: HashMap<String, bool> = HashMap::new();
    for path in paths {
        let parts: Vec<&str> = path.split('/').collect();
        for index in 0..parts.len() {
            let is_file = index + 1 == parts.len();
            let prefix = parts[..=index].join("/").to_lowercase();
            match seen.get(&prefix) {
                Some(existing_is_file) if *existing_is_file != is_file => {
                    return Err(format!(
                        "ZIP 内路径冲突：`{path}` 与另一条目同时占用文件/目录位置"
                    ));
                }
                Some(_) if is_file => {
                    return Err(format!("ZIP 内存在大小写不敏感的重名条目：{path}"));
                }
                _ => {
                    seen.insert(prefix, is_file);
                }
            }
        }
    }
    Ok(())
}

fn normalize_path(raw: &str, is_dir: bool) -> Result<String, String> {
    if raw.contains('\\') {
        return Err(format!("路径 `{raw}` 不允许包含反斜杠"));
    }
    if raw.starts_with('/') {
        return Err(format!("路径 `{raw}` 不允许是绝对路径"));
    }
    if !is_dir && raw.ends_with('/') {
        return Err(format!("文件条目 `{raw}` 不能以 / 结尾"));
    }
    let raw = raw.strip_suffix('/').unwrap_or(raw);
    if raw.is_empty() {
        return Err("ZIP 条目名为空".to_string());
    }
    let parts: Vec<&str> = raw.split('/').collect();
    if parts.len() > 16 {
        return Err(format!("路径层级过深：{raw}"));
    }
    for part in &parts {
        validate_component(part, raw)?;
    }
    let path = parts.join("/");
    if path.len() > MAX_PATH_BYTES {
        return Err(format!("路径过长（最多 {MAX_PATH_BYTES} 字节）：{raw}"));
    }
    Ok(path)
}

fn validate_component(part: &str, full: &str) -> Result<(), String> {
    if part.is_empty() || part == "." || part == ".." {
        return Err(format!("路径 `{full}` 包含非法段"));
    }
    if part.chars().count() > MAX_COMPONENT_CHARS {
        return Err(format!("路径段过长：{part}"));
    }
    if part.chars().any(|ch| {
        ch.is_control() || matches!(ch, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
    }) {
        return Err(format!("路径段 `{part}` 包含不允许的字符"));
    }
    if part.ends_with('.') || part.ends_with(' ') {
        return Err(format!("路径段 `{part}` 不能以点或空格结尾"));
    }
    let stem = part.split('.').next().unwrap_or(part).to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0');
    if reserved {
        return Err(format!("路径段 `{part}` 是 Windows 保留名"));
    }
    Ok(())
}

fn normalize_manifest_executable(raw: &str) -> Result<String, String> {
    if raw.contains('\\') {
        return Err("清单中的 executable 必须使用 / 分隔路径".to_string());
    }
    let mut parts = Vec::new();
    for part in raw.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err("清单中的 executable 不能包含 ..".to_string());
        }
        parts.push(part);
    }
    if parts.is_empty() {
        return Err("清单中的 executable 为空".to_string());
    }
    Ok(parts.join("/"))
}

fn detect_preview(files: &BTreeMap<String, Entry>) -> Result<Option<Preview>, String> {
    let candidates: Vec<(&str, &'static str)> = [
        ("preview.png", "png"),
        ("preview.jpg", "jpeg"),
        ("preview.jpeg", "jpeg"),
        ("preview.webp", "webp"),
    ]
    .into_iter()
    .filter(|(name, _)| files.contains_key(*name))
    .collect();
    if candidates.is_empty() {
        return Ok(None);
    }
    if candidates.len() > 1 {
        return Err("包内只能包含一个 preview.png / preview.jpg / preview.webp".to_string());
    }
    let (name, expected_kind) = candidates[0];
    let entry = files.get(name).expect("candidate exists");
    if entry.data.len() > MAX_PREVIEW_BYTES {
        return Err(format!("预览图过大（上限 {} MB）", MAX_PREVIEW_BYTES / 1024 / 1024));
    }
    let Some(detected) = detect_image_kind(&entry.data) else {
        return Err(format!("{name} 不是有效的 PNG / JPEG / WebP 图片"));
    };
    if detected != expected_kind {
        return Err(format!("{name} 的内容与扩展名不一致"));
    }
    Ok(Some(Preview {
        bytes: entry.data.clone(),
        kind: detected,
    }))
}

fn detect_image_kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("jpeg");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("webp");
    }
    None
}

fn build_canonical_zip(files: &BTreeMap<String, Entry>) -> Result<Vec<u8>, String> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (path, entry) in files {
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .last_modified_time(DateTime::default())
            .unix_permissions(entry.unix_mode);
        writer
            .start_file(path.as_str(), options)
            .map_err(|error| format!("无法写入规范化包 {path}：{error}"))?;
        writer
            .write_all(&entry.data)
            .map_err(|error| format!("无法写入规范化包 {path}：{error}"))?;
    }
    let cursor = writer
        .finish()
        .map_err(|error| format!("无法完成规范化包：{error}"))?;
    Ok(cursor.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const THEME: &str = r##"id = "acme.synthwave"
name = "Synthwave"
version = "1.0.0"
kind = "theme"
api_version = 1
description = "Neon grid"

[theme]
background_top = "#0b0221"
background_bottom = "#1a0b2e"
panel = "#20123a"
panel_raised = "#2a1850"
panel_border = "#3d2a66"
text = "#f5e9ff"
text_muted = "#b9a6d9"
text_faint = "#7c6a9e"
accent = "#ff2fb3"
temp = "#ff8a5c"
memory = "#7aa2ff"
fan = "#b388ff"
good = "#6fe39a"
warn = "#ffc857"
track = "#2d2145"
"##;

    const DRIVER: &str = r#"id = "acme.sidecar"
name = "ACME Sidecar"
version = "1.0.0"
kind = "driver"
api_version = 1
description = "Sidecar"

[driver]
executable = "bin/panel.py"
transport = "stdio"
match_any = true
confidence = "low"
"#;

    fn zip_files(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (path, data) in files {
            let options = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated);
            writer.start_file(*path, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    fn theme_zip(extra: &[(&str, &[u8])]) -> Vec<u8> {
        let mut files: Vec<(&str, &[u8])> = vec![("plugin.toml", THEME.as_bytes())];
        files.extend_from_slice(extra);
        zip_files(&files)
    }

    #[test]
    fn normalizes_wrapper_directory() {
        let bytes = zip_files(&[
            ("acme.synthwave/plugin.toml", THEME.as_bytes()),
            ("acme.synthwave/README.md", b"hello"),
        ]);
        let parsed = process_upload(&bytes).unwrap();
        assert_eq!(parsed.kind, Kind::Theme);
        assert_eq!(parsed.plugin_id, "acme.synthwave");
        let mut archive = ZipArchive::new(Cursor::new(parsed.package)).unwrap();
        assert!(archive.by_name("plugin.toml").is_ok());
        assert!(archive.by_name("README.md").is_ok());
    }

    #[test]
    fn rejects_path_traversal() {
        let bytes = zip_files(&[
            ("plugin.toml", THEME.as_bytes()),
            ("../evil.txt", b"x"),
        ]);
        assert!(process_upload(&bytes).unwrap_err().contains("非法段"));
    }

    #[test]
    fn rejects_backslash_and_absolute_paths() {
        let bytes = zip_files(&[("plugin.toml", THEME.as_bytes()), ("a\\b", b"x")]);
        assert!(process_upload(&bytes).is_err());
        let bytes = zip_files(&[("plugin.toml", THEME.as_bytes()), ("/a", b"x")]);
        assert!(process_upload(&bytes).is_err());
    }

    #[test]
    fn rejects_data_bundle_with_executable_file() {
        let bytes = theme_zip(&[("bin/panel.py", b"#!/usr/bin/env python3\n")]);
        assert!(process_upload(&bytes).unwrap_err().contains("不允许"));
    }

    #[test]
    fn driver_requires_executable_in_archive() {
        let bytes = zip_files(&[("plugin.toml", DRIVER.as_bytes())]);
        assert!(process_upload(&bytes).unwrap_err().contains("不在包内"));
        let bytes = zip_files(&[
            ("plugin.toml", DRIVER.as_bytes()),
            ("bin/panel.py", b"..."),
        ]);
        let parsed = process_upload(&bytes).unwrap();
        assert_eq!(parsed.kind, Kind::Driver);
    }

    #[test]
    fn rejects_case_insensitive_duplicates() {
        let bytes = theme_zip(&[("README.md", b"a"), ("readme.md", b"b")]);
        assert!(process_upload(&bytes).unwrap_err().contains("重名"));
    }

    #[test]
    fn rejects_unknown_preview_bytes() {
        let bytes = theme_zip(&[("preview.png", b"not a png")]);
        assert!(process_upload(&bytes).unwrap_err().contains("不是有效"));
    }

    #[test]
    fn accepts_valid_preview() {
        let bytes = theme_zip(&[("preview.png", b"\x89PNG\r\n\x1a\nrest")]);
        let parsed = process_upload(&bytes).unwrap();
        assert_eq!(parsed.preview.unwrap().kind, "png");
    }

    #[test]
    fn wrapper_must_contain_manifest() {
        let bytes = zip_files(&[("wrapped/README.md", b"x")]);
        assert!(process_upload(&bytes).unwrap_err().contains("plugin.toml"));
    }
}
