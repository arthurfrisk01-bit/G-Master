//! # gm-config
//!
//! One place that answers "what should G-Master run" — scene, theme, frame
//! budget, metric cadence and the local web console address.
//!
//! The file format is a deliberately small TOML subset, parsed by hand:
//! sections, `key = value`, double-quoted strings, integers, floats. No
//! dependency, no `serde`, no hidden defaults from another ecosystem. That
//! matches the rest of the project, and keeps a config file readable after ten
//! years even if the parser is replaced.
//!
//! ```no_run
//! use gm_config::{Config, load_from};
//!
//! let loaded = load_from(None).unwrap();
//! for warning in &loaded.warnings {
//!     eprintln!("配置: {warning}");
//! }
//! println!("scene = {}", loaded.config.display.scene);
//! ```
//!
//! Rules:
//!
//! 1. **Invalid config never half-applies.** The file is parsed into a
//!    candidate, validated, and only then becomes the result.
//! 2. **Unknown keys are warnings, not failures.** A newer config file should
//!    not brick an older build; the warning is printed, the rest still loads.
//! 3. **Saves are atomic.** Write to a sibling temp file, then rename.
//! 4. **The path is explicit.** `--config` wins, then `GMASTER_CONFIG`, then the
//!    per-OS config directory.

use std::fmt;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use gm_render::{Catalog, Theme};

/// Schema version written by this build.
pub const VERSION: u32 = 1;

/// `display.width` / `display.height` 必须成对出现；解析中途允许暂时只设一个。
const WIDTH_HEIGHT_PAIR: &str =
    "display.width 与 display.height 必须一起设置（正方形面板用 display.size）";
/// File name inside the per-user config directory.
pub const FILE_NAME: &str = "config.toml";
/// Directory name inside the per-user config directory.
pub const APP_DIR: &str = "g-master";

/// Everything the CLI, runtime and web console read at startup.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub version: u32,
    pub display: DisplayConfig,
    pub metrics: MetricsConfig,
    pub web: WebConfig,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DisplayConfig {
    /// Built-in scene name, validated against `gm_render::scene_names()`.
    pub scene: String,
    /// `dark` or `midnight`.
    pub theme: String,
    /// Target frames per second for streaming and preview loops.
    pub fps: u32,
    /// JPEG quality for panel frames.
    pub quality: u8,
    /// Square canvas size in pixels. Used when `width`/`height` are unset.
    pub size: u32,
    /// Panel width in pixels for non-square panels (user-supplied, never a
    /// platform default). Must be given together with `height`.
    pub width: Option<u32>,
    /// Panel height in pixels; see `width`.
    pub height: Option<u32>,
}

impl DisplayConfig {
    /// Canvas to render at: the explicit `width` x `height` when both are set,
    /// otherwise the square `size`.
    pub fn canvas(&self) -> (u32, u32) {
        match (self.width, self.height) {
            (Some(width), Some(height)) => (width, height),
            _ => (self.size, self.size),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MetricsConfig {
    /// Seconds between OS sensor polls. The frame loop reuses the cache.
    pub poll_seconds: f32,
    /// Sparkline length.
    pub history: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WebConfig {
    /// `IP:PORT` for the local console. Loopback by default.
    pub bind: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: VERSION,
            display: DisplayConfig {
                scene: "dashboard".into(),
                theme: "dark".into(),
                fps: 24,
                quality: 82,
                size: 480,
                width: None,
                height: None,
            },
            metrics: MetricsConfig {
                poll_seconds: 1.0,
                history: 48,
            },
            web: WebConfig {
                bind: "127.0.0.1:3088".into(),
            },
        }
    }
}

impl DisplayConfig {
    pub fn theme(&self) -> Theme {
        if self.theme == "midnight" {
            Theme::midnight()
        } else {
            Theme::dark()
        }
    }
}

/// A config file that was read (or deliberately not found).
#[derive(Clone, Debug)]
pub struct Loaded {
    pub config: Config,
    /// Non-fatal problems: unknown keys, missing file, missing config dir.
    pub warnings: Vec<String>,
    /// `None` when no config directory could be determined.
    pub path: Option<PathBuf>,
    /// True when the path did not exist and defaults were used.
    pub missing: bool,
}

impl Loaded {
    pub fn file_exists(&self) -> bool {
        self.path
            .as_ref()
            .map(|path| path.exists())
            .unwrap_or(false)
    }
}

/// A validation or parse failure. `line` is `None` for values set in code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigError {
    line: Option<usize>,
    message: String,
}

impl ConfigError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            line: None,
            message: message.into(),
        }
    }

    fn at(line: usize, message: impl Into<String>) -> Self {
        Self {
            line: Some(line),
            message: message.into(),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn line(&self) -> Option<usize> {
        self.line
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "第 {line} 行: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    /// Parse config text against the built-in catalog.
    pub fn parse(text: &str) -> Result<(Self, Vec<String>), ConfigError> {
        Self::parse_with(text, &Catalog::builtin())
    }

    /// Parse config text against a catalog that may contain plugin scenes/themes.
    pub fn parse_with(text: &str, catalog: &Catalog) -> Result<(Self, Vec<String>), ConfigError> {
        let mut config = Self::default();
        let mut warnings = Vec::new();
        let mut section: Option<&str> = None;
        let mut skipping = false;

        for (index, raw) in text.lines().enumerate() {
            let line_no = index + 1;
            let line = strip_comment(raw).trim();
            if line.is_empty() {
                continue;
            }
            if let Some(inner) = line
                .strip_prefix('[')
                .and_then(|rest| rest.strip_suffix(']'))
            {
                let name = inner.trim();
                if is_section(name) {
                    section = Some(name);
                    skipping = false;
                } else {
                    warnings.push(format!("第 {line_no} 行: 未知配置段 [{name}]，整段已忽略"));
                    section = None;
                    skipping = true;
                }
                continue;
            }
            if skipping {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(ConfigError::at(line_no, "缺少等号，应为 key = value"));
            };
            let key = key.trim();
            let value = value.trim();
            if key.is_empty() || value.is_empty() {
                return Err(ConfigError::at(line_no, "配置项名或值不能为空"));
            }
            match config.set_field(section, key, value, line_no, catalog)? {
                true => {}
                false => {
                    let qualified = match section {
                        Some(section) => format!("{section}.{key}"),
                        None => key.to_string(),
                    };
                    warnings.push(format!("第 {line_no} 行: 未知配置项 {qualified}，已忽略"));
                }
            }
        }

        config.validate_with(catalog)?;
        Ok((config, warnings))
    }

    /// Set one field from CLI-shaped input (`clock`, `30`, `1.5`). String fields
    /// are quoted automatically; numeric fields are parsed strictly.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), ConfigError> {
        self.set_with(key, value, &Catalog::builtin())
    }

    /// Set one field, validating scene/theme ids against `catalog`.
    pub fn set_with(
        &mut self,
        key: &str,
        value: &str,
        catalog: &Catalog,
    ) -> Result<(), ConfigError> {
        let (section, field) = key.split_once('.').ok_or_else(|| {
            ConfigError::new(format!("配置项需要 section.key 形式，得到 `{key}`"))
        })?;
        let raw = match (section, field) {
            ("display", "scene") | ("display", "theme") | ("web", "bind") => {
                format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
            }
            _ => value.to_string(),
        };
        if self.set_field(Some(section), field, &raw, 0, catalog)? {
            Ok(())
        } else {
            Err(ConfigError::new(format!("未知配置项 `{key}`")))
        }
    }

    /// Re-check every field against the built-in catalog.
    pub fn validate(&self) -> Result<(), ConfigError> {
        self.validate_with(&Catalog::builtin())
    }

    /// Re-check every field. Used after parsing and before saving.
    pub fn validate_with(&self, catalog: &Catalog) -> Result<(), ConfigError> {
        if self.version != VERSION {
            return Err(ConfigError::new(format!(
                "不支持的配置版本 {}（当前构建支持 {VERSION}）",
                self.version
            )));
        }
        if !catalog.has_scene(&self.display.scene) {
            return Err(ConfigError::new(format!(
                "display.scene = {:?} 不是已知场景，可选: {}",
                self.display.scene,
                catalog.scene_names().join(", ")
            )));
        }
        if !catalog.has_theme(&self.display.theme) {
            return Err(ConfigError::new(format!(
                "display.theme = {:?} 不支持，可选: {}",
                self.display.theme,
                catalog.theme_names().join(", ")
            )));
        }
        if !(1..=60).contains(&self.display.fps) {
            return Err(ConfigError::new("display.fps 必须在 1..=60 之间"));
        }
        if !(1..=100).contains(&self.display.quality) {
            return Err(ConfigError::new("display.quality 必须在 1..=100 之间"));
        }
        if !(120..=1024).contains(&self.display.size) {
            return Err(ConfigError::new("display.size 必须在 120..=1024 之间"));
        }
        match (self.display.width, self.display.height) {
            (Some(width), Some(height)) => {
                if !(120..=1024).contains(&width) {
                    return Err(ConfigError::new("display.width 必须在 120..=1024 之间"));
                }
                if !(120..=1024).contains(&height) {
                    return Err(ConfigError::new("display.height 必须在 120..=1024 之间"));
                }
            }
            (None, None) => {}
            _ => return Err(ConfigError::new(WIDTH_HEIGHT_PAIR)),
        }
        if !(0.1..=60.0).contains(&self.metrics.poll_seconds) {
            return Err(ConfigError::new(
                "metrics.poll_seconds 必须在 0.1..=60.0 之间（秒）",
            ));
        }
        if !(2..=512).contains(&self.metrics.history) {
            return Err(ConfigError::new("metrics.history 必须在 2..=512 之间"));
        }
        if self.web.bind.parse::<std::net::SocketAddr>().is_err() {
            return Err(ConfigError::new(format!(
                "web.bind = {:?} 不是合法地址，示例: 127.0.0.1:3088",
                self.web.bind
            )));
        }
        Ok(())
    }

    /// Canonical, human-editable serialization.
    pub fn to_toml(&self) -> String {
        let mut out = String::from("# G-Master configuration\n");
        out.push_str("# 修改后重启 cooler 生效；未知项会被忽略并在启动时提示。\n\n");
        let _ = writeln!(out, "version = {}", self.version);
        out.push_str("\n[display]\n");
        let _ = writeln!(out, "scene = \"{}\"", escape(&self.display.scene));
        let _ = writeln!(out, "theme = \"{}\"", escape(&self.display.theme));
        let _ = writeln!(out, "fps = {}", self.display.fps);
        let _ = writeln!(out, "quality = {}", self.display.quality);
        let _ = writeln!(out, "size = {}", self.display.size);
        if let (Some(width), Some(height)) = (self.display.width, self.display.height) {
            out.push_str("# 非正方形面板：宽高一起写，覆盖 size。\n");
            let _ = writeln!(out, "width = {width}");
            let _ = writeln!(out, "height = {height}");
        }
        out.push_str("\n[metrics]\n");
        let _ = writeln!(out, "poll_seconds = {:?}", self.metrics.poll_seconds);
        let _ = writeln!(out, "history = {}", self.metrics.history);
        out.push_str("\n[web]\n");
        let _ = writeln!(out, "bind = \"{}\"", escape(&self.web.bind));
        out
    }

    fn set_field(
        &mut self,
        section: Option<&str>,
        key: &str,
        raw: &str,
        line: usize,
        catalog: &Catalog,
    ) -> Result<bool, ConfigError> {
        let mut candidate = self.clone();
        let known = match (section, key) {
            (None, "version") => {
                candidate.version = parse_u32(raw, line, "version")?;
                true
            }
            (Some("display"), "scene") => {
                candidate.display.scene = parse_string(raw, line, "display.scene")?;
                true
            }
            (Some("display"), "theme") => {
                candidate.display.theme = parse_string(raw, line, "display.theme")?;
                true
            }
            (Some("display"), "fps") => {
                candidate.display.fps = parse_u32(raw, line, "display.fps")?;
                true
            }
            (Some("display"), "quality") => {
                candidate.display.quality = parse_u8(raw, line, "display.quality")?;
                true
            }
            (Some("display"), "size") => {
                candidate.display.size = parse_u32(raw, line, "display.size")?;
                true
            }
            (Some("display"), "width") => {
                candidate.display.width = Some(parse_u32(raw, line, "display.width")?);
                true
            }
            (Some("display"), "height") => {
                candidate.display.height = Some(parse_u32(raw, line, "display.height")?);
                true
            }
            (Some("metrics"), "poll_seconds") => {
                candidate.metrics.poll_seconds = parse_f32(raw, line, "metrics.poll_seconds")?;
                true
            }
            (Some("metrics"), "history") => {
                candidate.metrics.history = parse_usize(raw, line, "metrics.history")?;
                true
            }
            (Some("web"), "bind") => {
                candidate.web.bind = parse_string(raw, line, "web.bind")?;
                true
            }
            _ => false,
        };
        if !known {
            return Ok(false);
        }
        if let Err(error) = candidate.validate_with(catalog) {
            // width/height 在文件里先后出现：解析中途允许只有一个，真正的
            // 半设配置由 parse 末尾的整体 validate 拦住。
            let pair_pending =
                matches!(key, "width" | "height") && error.message == WIDTH_HEIGHT_PAIR;
            if !pair_pending {
                return Err(ConfigError::at(line, error.message));
            }
        }
        *self = candidate;
        Ok(true)
    }
}

impl Loaded {
    /// Save the resolved config back to `path` (or the loaded path).
    pub fn save(&self) -> Result<PathBuf, ConfigError> {
        self.save_with(&Catalog::builtin())
    }

    /// Save, validating against a catalog that may contain plugin entries.
    pub fn save_with(&self, catalog: &Catalog) -> Result<PathBuf, ConfigError> {
        let Some(path) = &self.path else {
            return Err(ConfigError::new(
                "没有可写路径：请用 --config 指定，或设置 GMASTER_CONFIG",
            ));
        };
        save_to_with(&self.config, path, catalog)?;
        Ok(path.clone())
    }
}

/// Read the config at an explicit path, or the default location.
pub fn load_from(explicit: Option<PathBuf>) -> Result<Loaded, ConfigError> {
    load_from_with(explicit, &Catalog::builtin())
}

/// Catalog-aware [`load_from`].
pub fn load_from_with(explicit: Option<PathBuf>, catalog: &Catalog) -> Result<Loaded, ConfigError> {
    match explicit.or_else(default_path) {
        Some(path) => load_with(&path, catalog),
        None => Ok(Loaded {
            config: Config::default(),
            warnings: vec![
                "无法确定配置目录（缺少 HOME / XDG_CONFIG_HOME / APPDATA），使用默认值".into(),
            ],
            path: None,
            missing: true,
        }),
    }
}

/// Read one config file. A missing file is not an error: it yields defaults.
pub fn load(path: &Path) -> Result<Loaded, ConfigError> {
    load_with(path, &Catalog::builtin())
}

/// Catalog-aware [`load`].
pub fn load_with(path: &Path, catalog: &Catalog) -> Result<Loaded, ConfigError> {
    match fs::read_to_string(path) {
        Ok(text) => {
            let (config, warnings) = Config::parse_with(&text, catalog)?;
            config.validate_with(catalog)?;
            Ok(Loaded {
                config,
                warnings,
                path: Some(path.to_path_buf()),
                missing: false,
            })
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Loaded {
            config: Config::default(),
            warnings: vec![format!(
                "配置文件 {} 不存在，使用默认值（运行 `cooler config init` 生成）",
                path.display()
            )],
            path: Some(path.to_path_buf()),
            missing: true,
        }),
        Err(error) => Err(ConfigError::new(format!(
            "读取 {} 失败: {error}",
            path.display()
        ))),
    }
}

/// Write atomically against the built-in catalog.
pub fn save_to(config: &Config, path: &Path) -> Result<(), ConfigError> {
    save_to_with(config, path, &Catalog::builtin())
}

/// Catalog-aware [`save_to`].
pub fn save_to_with(config: &Config, path: &Path, catalog: &Catalog) -> Result<(), ConfigError> {
    config.validate_with(catalog)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            ConfigError::new(format!("创建配置目录 {} 失败: {error}", parent.display()))
        })?;
    }
    use std::io::Write as _;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    // Each writer owns its staging file, even across desktop and CLI processes.
    let (temp, mut file) = loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let temp = path.with_file_name(format!(".gm-{}-{n}.tmp", std::process::id()));
        if temp == path {
            continue;
        }
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
        {
            Ok(file) => break (temp, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(ConfigError::new(format!(
                    "创建 {} 失败: {error}",
                    temp.display()
                )))
            }
        }
    };
    let written = file.write_all(config.to_toml().as_bytes());
    drop(file);
    // Never unlink the last good configuration if replacement fails.
    written
        .and_then(|()| fs::rename(&temp, path))
        .map_err(|error| {
            let _ = fs::remove_file(&temp);
            ConfigError::new(format!("保存 {} 失败: {error}", path.display()))
        })
}

/// Default config path: `GMASTER_CONFIG`, then the per-OS config directory.
pub fn default_path() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("GMASTER_CONFIG") {
        if !explicit.trim().is_empty() {
            return Some(PathBuf::from(explicit));
        }
    }
    config_dir().map(|dir| dir.join(APP_DIR).join(FILE_NAME))
}

fn config_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME") {
            if !dir.is_empty() {
                return Some(PathBuf::from(dir));
            }
        }
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config"))
    }
}

fn is_section(name: &str) -> bool {
    matches!(name, "display" | "metrics" | "web")
}

fn parse_u32(raw: &str, line: usize, key: &str) -> Result<u32, ConfigError> {
    raw.parse()
        .map_err(|_| ConfigError::at(line, format!("{key} 需要整数，得到 {raw:?}")))
}

fn parse_u8(raw: &str, line: usize, key: &str) -> Result<u8, ConfigError> {
    raw.parse()
        .map_err(|_| ConfigError::at(line, format!("{key} 需要 0..=255 的整数，得到 {raw:?}")))
}

fn parse_usize(raw: &str, line: usize, key: &str) -> Result<usize, ConfigError> {
    raw.parse()
        .map_err(|_| ConfigError::at(line, format!("{key} 需要非负整数，得到 {raw:?}")))
}

fn parse_f32(raw: &str, line: usize, key: &str) -> Result<f32, ConfigError> {
    raw.parse()
        .map_err(|_| ConfigError::at(line, format!("{key} 需要小数，得到 {raw:?}")))
}

fn parse_string(raw: &str, line: usize, key: &str) -> Result<String, ConfigError> {
    let Some(inner) = raw
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    else {
        return Err(ConfigError::at(
            line,
            format!("{key} 需要双引号字符串，例如 \"{raw}\""),
        ));
    };
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    return Err(ConfigError::at(
                        line,
                        format!("{key}: 不支持的转义 \\{other}"),
                    ))
                }
                None => {
                    return Err(ConfigError::at(line, format!("{key}: 字符串以反斜杠结尾")));
                }
            },
            '"' => {
                return Err(ConfigError::at(
                    line,
                    format!("{key}: 字符串内出现未转义的双引号"),
                ))
            }
            other => out.push(other),
        }
    }
    Ok(out)
}

fn strip_comment(line: &str) -> &str {
    let mut in_string = false;
    let mut escaped = false;
    for (index, ch) in line.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
        } else if ch == '"' {
            in_string = true;
        } else if ch == '#' {
            return &line[..index];
        }
    }
    line
}

fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> (Config, Vec<String>) {
        Config::parse(text).expect("should parse")
    }

    #[test]
    fn defaults_are_valid() {
        Config::default().validate().unwrap();
        assert_eq!(Config::default().display.scene, "dashboard");
    }

    #[test]
    fn canonical_serialization_round_trips() {
        let config = Config {
            display: DisplayConfig {
                scene: "clock".into(),
                theme: "midnight".into(),
                fps: 10,
                quality: 90,
                size: 320,
                width: None,
                height: None,
            },
            metrics: MetricsConfig {
                poll_seconds: 2.5,
                history: 32,
            },
            web: WebConfig {
                bind: "127.0.0.1:9000".into(),
            },
            ..Config::default()
        };
        let text = config.to_toml();
        let (parsed, warnings) = parse(&text);
        assert_eq!(parsed, config);
        assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    }

    #[test]
    fn non_square_canvas_round_trips() {
        let mut config = Config::default();
        config.display.width = Some(1024);
        config.display.height = Some(600);
        config.validate().unwrap();
        assert_eq!(config.display.canvas(), (1024, 600));

        // 未设置时退回正方形 size。
        assert_eq!(Config::default().display.canvas(), (480, 480));

        let text = config.to_toml();
        let (parsed, warnings) = parse(&text);
        assert_eq!(parsed, config);
        assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    }

    #[test]
    fn width_and_height_must_come_together() {
        let mut config = Config::default();
        config.display.width = Some(1024);
        assert!(config.validate().is_err());

        config.display.height = Some(600);
        config.validate().unwrap();

        config.display.height = Some(99);
        assert!(config.validate().is_err());
    }

    #[test]
    fn width_and_height_are_settable_from_text() {
        let (config, warnings) = parse("[display]\nwidth = 1024\nheight = 600\n");
        assert_eq!(config.display.canvas(), (1024, 600));
        assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    }

    #[test]
    fn comments_and_whitespace_are_ignored() {
        let text = r#"
            # top comment
            version = 1
            [display]   # trailing comment
              scene = "dual"   # another
              size = 480
            [web]
              bind = "127.0.0.1:3088" # a '#' in a comment is fine
        "#;
        let (config, warnings) = parse(text);
        assert_eq!(config.display.scene, "dual");
        assert_eq!(config.display.size, 480);
        assert!(warnings.is_empty());
    }

    #[test]
    fn hash_inside_strings_is_not_a_comment() {
        let mut config = Config::default();
        config.web.bind = "127.0.0.1:3088".into();
        let text = "[web]\nbind = \"127.0.0.1:3088#1\"\n";
        // Invalid SocketAddr should be rejected, proving the '#' stayed in the value.
        let error = Config::parse(text).unwrap_err();
        assert!(error.message().contains("合法地址"), "{error}");
    }

    #[test]
    fn unknown_sections_and_keys_only_warn() {
        let text = r#"
            [display]
            scene = "minimal"
            future_option = 42
            [future]
            anything = "yes"
        "#;
        let (config, warnings) = parse(text);
        assert_eq!(config.display.scene, "minimal");
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings.iter().any(|w| w.contains("future_option")));
        assert!(warnings.iter().any(|w| w.contains("[future]")));
    }

    #[test]
    fn invalid_values_report_the_line_number() {
        let error = Config::parse("[display]\nscene = \"nope\"\n").unwrap_err();
        assert_eq!(error.line(), Some(2));
        assert!(error.message().contains("不是已知场景"));

        let error = Config::parse("[metrics]\nhistory = 1\n").unwrap_err();
        assert_eq!(error.line(), Some(2));
        assert!(error.message().contains("history"));
    }

    #[test]
    fn unsupported_version_is_rejected() {
        let error = Config::parse("version = 2\n").unwrap_err();
        assert!(error.message().contains("版本"), "{error}");
    }

    #[test]
    fn strings_need_quotes_and_support_escapes() {
        let (config, _) = parse("[display]\nscene = \"dashboard\"\n");
        assert_eq!(config.display.scene, "dashboard");

        let error = Config::parse("[display]\nscene = dashboard\n").unwrap_err();
        assert!(error.message().contains("双引号"), "{error}");

        let (config, _) = parse("[web]\nbind = \"127.0.0.1:3088\"\n");
        assert_eq!(config.web.bind, "127.0.0.1:3088");
    }

    #[test]
    fn set_updates_fields_and_rejects_bad_keys() {
        let mut config = Config::default();
        config.set("display.scene", "clock").unwrap();
        config.set("display.fps", "12").unwrap();
        config.set("metrics.poll_seconds", "0.5").unwrap();
        assert_eq!(config.display.scene, "clock");
        assert_eq!(config.display.fps, 12);
        assert_eq!(config.metrics.poll_seconds, 0.5);

        assert!(config.set("display.scene", "missing").is_err());
        assert!(config.set("display.fps", "0").is_err());
        assert!(config.set("nope.key", "1").is_err());
        assert!(config.set("scene", "clock").is_err());
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = std::env::temp_dir().join(format!(
            "gm-config-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("config.toml");
        let mut config = Config::default();
        config.display.scene = "compact".into();
        save_to(&config, &path).unwrap();
        assert!(path.exists());

        let loaded = load(&path).unwrap();
        assert_eq!(loaded.config.display.scene, "compact");
        assert!(!loaded.missing);
        assert!(loaded.warnings.is_empty());

        // Saving twice must replace, not append.
        config.display.scene = "dual".into();
        save_to(&config, &path).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(loaded.config.display.scene, "dual");

        let sibling = path.with_extension("toml.tmp");
        fs::write(&sibling, "unrelated").unwrap();
        save_to(&config, &path).unwrap();
        assert_eq!(fs::read_to_string(&sibling).unwrap(), "unrelated");

        let blocked = dir.join("blocked");
        fs::create_dir(&blocked).unwrap();
        assert!(save_to(&config, &blocked).is_err());
        assert!(blocked.is_dir());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_file_loads_defaults_with_a_warning() {
        let path = std::env::temp_dir().join(format!(
            "gm-config-missing-{}-{}.toml",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let loaded = load(&path).unwrap();
        assert!(loaded.missing);
        assert_eq!(loaded.config, Config::default());
        assert_eq!(loaded.warnings.len(), 1);
        assert!(loaded.warnings[0].contains("不存在"));
    }
}
