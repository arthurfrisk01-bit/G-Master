//! # gm-plugin
//!
//! Plugin **manifest** handling for G-Master: discovery, strict parsing and the
//! first content kind (declarative theme packs).
//!
//! ```text
//! ~/.local/share/g-master/plugins/
//!   acme.synthwave/
//!     plugin.toml        <- id/version/kind + [theme] palette
//!   acme.dashboard/
//!     plugin.toml        <- kind = "scene" (metadata only for now)
//! ```
//!
//! Design rules:
//!
//! 1. **No code execution in v0.** A manifest is data. Drivers and scenes are
//!    reserved kinds that currently only appear in `cooler plugin list`.
//! 2. **Strict, fail closed.** Unknown keys, missing colours and bad ids are
//!    errors, not warnings: a theme pack with a typo should not silently
//!    half-render.
//! 3. **Namespaced ids.** Plugin ids must look like `vendor.name`; built-in
//!    ids (`dashboard`, `dark`, …) have no dot, so collisions are impossible.
//! 4. **Cheap discovery.** One directory level, sorted, no recursion, no
//!    dependency on a TOML crate. A broken plugin never blocks the others.
//!
//! ```no_run
//! use gm_plugin::{discover, default_dir};
//!
//! if let Some(dir) = default_dir() {
//!     let set = discover(&dir);
//!     for manifest in &set.manifests {
//!         println!("{} ({:?})", manifest.id, manifest.kind);
//!     }
//! }
//! ```

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};

use gm_render::{Catalog, Metric, Rgba, SceneSpec, Theme, TileSpec};

/// Manifest schema version this build understands.
pub const API_VERSION: u32 = 1;
/// File name inside a plugin directory.
pub const MANIFEST: &str = "plugin.toml";
/// Environment variable that overrides the plugin directory.
pub const DIR_ENV: &str = "GMASTER_PLUGIN_DIR";
/// Environment variable that overrides the bundled plugin directory (the one
/// shipped next to the executable). An empty value disables it.
pub const BUNDLED_DIR_ENV: &str = "GMASTER_BUNDLED_PLUGIN_DIR";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginKind {
    Theme,
    Scene,
    Driver,
    Provider,
}

impl PluginKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Theme => "theme",
            Self::Scene => "scene",
            Self::Driver => "driver",
            Self::Provider => "provider",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "theme" => Some(Self::Theme),
            "scene" => Some(Self::Scene),
            "driver" => Some(Self::Driver),
            "provider" => Some(Self::Provider),
            _ => None,
        }
    }
}

/// How strongly a driver plugin claims a device.
///
/// There is deliberately no `verified`: only real-hardware evidence may set
/// that, and a manifest is written by the plugin author, not by the lab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriverConfidence {
    Low,
    Medium,
    High,
}

impl DriverConfidence {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// Transport a driver plugin speaks. Only stdio JSON-RPC exists in v1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriverTransport {
    Stdio,
}

impl DriverTransport {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stdio => "stdio",
        }
    }
}

/// `[driver]` section of a `kind = "driver"` manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriverSpec {
    /// Executable path relative to the plugin directory. Absolute paths and
    /// `..` components are rejected at parse time.
    pub executable: PathBuf,
    pub transport: DriverTransport,
    /// Claim every enumerated device. Intended for simulators and tests; a
    /// real product driver must name at least one USB id.
    pub match_any: bool,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub confidence: DriverConfidence,
}

/// One parsed `plugin.toml`.
#[derive(Clone, Debug)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: PluginKind,
    pub api_version: u32,
    pub description: String,
    /// Present for `kind = "theme"` only.
    pub theme: Option<Theme>,
    /// Present for `kind = "scene"` only.
    pub scene: Option<SceneSpec>,
    /// Present for `kind = "driver"` only.
    pub driver: Option<DriverSpec>,
    /// Directory the manifest was discovered in (`None` when parsed from text).
    /// Driver executables resolve against it.
    pub dir: Option<PathBuf>,
}

/// A plugin that failed to parse; discovery keeps going.
#[derive(Clone, Debug)]
pub struct PluginError {
    pub path: PathBuf,
    pub message: String,
}

impl fmt::Display for PluginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.message)
    }
}

impl std::error::Error for PluginError {}

/// Result of scanning one plugin directory.
#[derive(Clone, Debug, Default)]
pub struct PluginSet {
    /// Highest-priority root (the user directory when layered).
    pub root: Option<PathBuf>,
    /// Every root that was scanned, highest priority first.
    pub roots: Vec<PathBuf>,
    pub manifests: Vec<Manifest>,
    pub errors: Vec<PluginError>,
    /// Plugin directories hidden by a same-id plugin in a higher-priority root.
    pub shadowed: Vec<PathBuf>,
}

impl PluginSet {
    pub fn is_empty(&self) -> bool {
        self.manifests.is_empty() && self.errors.is_empty()
    }

    pub fn themes(&self) -> impl Iterator<Item = &Manifest> {
        self.manifests
            .iter()
            .filter(|manifest| manifest.kind == PluginKind::Theme)
    }

    pub fn scenes(&self) -> impl Iterator<Item = &Manifest> {
        self.manifests
            .iter()
            .filter(|manifest| manifest.kind == PluginKind::Scene)
    }

    pub fn drivers(&self) -> impl Iterator<Item = &Manifest> {
        self.manifests
            .iter()
            .filter(|manifest| manifest.kind == PluginKind::Driver)
    }

    /// Register every theme pack into `catalog`. Duplicate ids or invalid
    /// palettes were already rejected at parse time; conflicts with another
    /// plugin are reported here and skipped.
    pub fn register_themes(&self, catalog: &mut Catalog) -> Vec<PluginError> {
        let mut errors = Vec::new();
        for manifest in self.themes() {
            let Some(theme) = &manifest.theme else {
                continue;
            };
            if let Err(error) = catalog.register_theme(&manifest.id, theme.clone()) {
                errors.push(PluginError {
                    path: self
                        .root
                        .clone()
                        .unwrap_or_else(|| PathBuf::from("."))
                        .join(&manifest.id),
                    message: error.to_string(),
                });
            }
        }
        errors
    }

    /// Register every declarative scene into `catalog`.
    pub fn register_scenes(&self, catalog: &mut Catalog) -> Vec<PluginError> {
        let mut errors = Vec::new();
        for manifest in self.scenes() {
            let Some(spec) = &manifest.scene else {
                continue;
            };
            if let Err(error) = catalog.register_scene_spec(&manifest.id, spec.clone()) {
                errors.push(PluginError {
                    path: self
                        .root
                        .clone()
                        .unwrap_or_else(|| PathBuf::from("."))
                        .join(&manifest.id),
                    message: error.to_string(),
                });
            }
        }
        errors
    }

    /// Register all content kinds this build understands (themes + scenes).
    pub fn register_content(&self, catalog: &mut Catalog) -> Vec<PluginError> {
        let mut errors = self.register_themes(catalog);
        errors.extend(self.register_scenes(catalog));
        errors
    }

    /// Human readable one-line summary for diagnostics.
    pub fn summary(&self) -> String {
        format!(
            "{} 个插件（{} 主题 / {} 场景 / {} 驱动），{} 个错误",
            self.manifests.len(),
            self.themes().count(),
            self.scenes().count(),
            self.drivers().count(),
            self.errors.len()
        )
    }
}

/// Resolve a driver executable against its plugin directory and refuse anything
/// that escapes it.
///
/// The manifest parser already rejects absolute paths and `..`, but a symlink
/// can still point outside the plugin directory, so the canonical path is
/// checked against the canonical root here. A driver that is not an executable
/// regular file is a configuration error, not a crash.
pub fn resolve_executable(root: &Path, spec: &DriverSpec) -> Result<PathBuf, String> {
    let candidate = root.join(&spec.executable);
    let root_canonical = root
        .canonicalize()
        .map_err(|error| format!("无法解析插件目录 {}: {error}", root.display()))?;
    let canonical = candidate
        .canonicalize()
        .map_err(|error| format!("无法解析驱动可执行文件 {}: {error}", candidate.display()))?;
    if !canonical.starts_with(&root_canonical) {
        return Err(format!(
            "驱动可执行文件 {} 指向插件目录之外",
            canonical.display()
        ));
    }
    if !canonical.is_file() {
        return Err(format!(
            "驱动可执行文件 {} 不是普通文件",
            canonical.display()
        ));
    }
    Ok(canonical)
}

/// Default plugin directory: `GMASTER_PLUGIN_DIR`, then the per-OS data dir.
pub fn default_dir() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var(DIR_ENV) {
        if !explicit.trim().is_empty() {
            return Some(PathBuf::from(explicit));
        }
    }
    if cfg!(windows) {
        return std::env::var_os("APPDATA")
            .map(|dir| PathBuf::from(dir).join("g-master").join("plugins"));
    }
    if let Some(dir) = std::env::var_os("XDG_DATA_HOME") {
        if !dir.is_empty() {
            return Some(PathBuf::from(dir).join("g-master").join("plugins"));
        }
    }
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share/g-master/plugins"))
}

/// Bundled plugin directory: plugins shipped with the release next to the
/// executable, i.e. `<exe dir>/../plugins` (`bin/cooler` → `plugins/`).
///
/// `GMASTER_BUNDLED_PLUGIN_DIR` overrides it (empty disables it). Returns
/// `None` when the directory does not exist, so a development build without a
/// bundle simply has no bundled plugins.
pub fn bundled_dir() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os(BUNDLED_DIR_ENV) {
        if explicit.is_empty() {
            return None;
        }
        return Some(PathBuf::from(explicit));
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.parent()?.join("plugins");
    dir.is_dir().then_some(dir)
}

/// Scan several roots, **highest priority first**, and merge them into one set.
///
/// A plugin id found in an earlier root hides the same id in later roots (the
/// hidden directory is recorded in [`PluginSet::shadowed`], not as an error):
/// this is how a user-installed plugin overrides a bundled one. Duplicate ids
/// inside one root stay errors, as with [`discover`].
pub fn discover_all(roots: &[PathBuf]) -> PluginSet {
    let mut merged = PluginSet {
        root: roots.first().cloned(),
        roots: roots.to_vec(),
        ..PluginSet::default()
    };
    for root in roots {
        let set = discover(root);
        merged.errors.extend(set.errors);
        for manifest in set.manifests {
            if merged.manifests.iter().any(|known| known.id == manifest.id) {
                merged.shadowed.push(
                    manifest
                        .dir
                        .clone()
                        .unwrap_or_else(|| root.join(&manifest.id)),
                );
            } else {
                merged.manifests.push(manifest);
            }
        }
    }
    merged
}

/// Scan `root` for `<name>/plugin.toml`, sorted for deterministic output.
/// A missing directory is not an error: it simply means "no plugins".
pub fn discover(root: &Path) -> PluginSet {
    let mut set = PluginSet {
        root: Some(root.to_path_buf()),
        roots: vec![root.to_path_buf()],
        ..PluginSet::default()
    };
    let Ok(entries) = fs::read_dir(root) else {
        return set;
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();

    for dir in dirs {
        let path = dir.join(MANIFEST);
        if !path.is_file() {
            continue;
        }
        match load_manifest(&path) {
            Ok(mut manifest) => {
                manifest.dir = Some(dir.clone());
                set.manifests.push(manifest)
            }
            Err(error) => set.errors.push(error),
        }
    }

    // Duplicate ids: keep the first (sorted path order) and report the rest.
    let mut seen: Vec<String> = Vec::new();
    let mut unique = Vec::new();
    for manifest in set.manifests {
        if seen.contains(&manifest.id) {
            set.errors.push(PluginError {
                path: root.join(&manifest.id),
                message: format!("重复的插件 id `{}`", manifest.id),
            });
        } else {
            seen.push(manifest.id.clone());
            unique.push(manifest);
        }
    }
    set.manifests = unique;
    set
}

/// Parse one manifest file. Errors carry the line number when possible.
pub fn load_manifest(path: &Path) -> Result<Manifest, PluginError> {
    let text = fs::read_to_string(path).map_err(|error| PluginError {
        path: path.to_path_buf(),
        message: format!("读取失败: {error}"),
    })?;
    parse_manifest(&text).map_err(|error| PluginError {
        path: path.to_path_buf(),
        message: error.to_string(),
    })
}

/// Strict manifest parser. Deliberately not a general TOML parser: only the
/// keys below are accepted, so typos fail loudly instead of being ignored.
pub fn parse_manifest(text: &str) -> Result<Manifest, ManifestError> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Section {
        None,
        Theme,
        Scene,
        Tile,
        Driver,
    }

    let mut top: BTreeMap<String, (String, usize)> = BTreeMap::new();
    let mut theme: BTreeMap<String, (String, usize)> = BTreeMap::new();
    let mut scene: BTreeMap<String, (String, usize)> = BTreeMap::new();
    let mut tiles: Vec<BTreeMap<String, (String, usize)>> = Vec::new();
    let mut driver: BTreeMap<String, (String, usize)> = BTreeMap::new();
    let mut section = Section::None;

    for (index, raw) in text.lines().enumerate() {
        let line_no = index + 1;
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(inner) = line
            .strip_prefix("[[")
            .and_then(|rest| rest.strip_suffix("]]"))
        {
            let name = inner.trim();
            if name != "tile" {
                return Err(ManifestError::at(line_no, format!("未知数组段 [[{name}]]")));
            }
            section = Section::Tile;
            tiles.push(BTreeMap::new());
            continue;
        }
        if let Some(inner) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            let name = inner.trim();
            section = match name {
                "theme" => Section::Theme,
                "scene" => Section::Scene,
                "driver" => Section::Driver,
                other => {
                    return Err(ManifestError::at(line_no, format!("未知配置段 [{other}]")));
                }
            };
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(ManifestError::at(line_no, "缺少等号，应为 key = value"));
        };
        let key = key.trim();
        let value = value.trim();
        if key.is_empty() || value.is_empty() {
            return Err(ManifestError::at(line_no, "配置项名或值不能为空"));
        }
        let target: &mut BTreeMap<String, (String, usize)> = match section {
            Section::None => &mut top,
            Section::Theme => &mut theme,
            Section::Scene => &mut scene,
            Section::Driver => &mut driver,
            Section::Tile => tiles
                .last_mut()
                .expect("[[tile]] always creates a map before keys are parsed"),
        };
        let allowed: &[&str] = match section {
            Section::None => &TOP_LEVEL,
            Section::Theme => &THEME_KEYS,
            Section::Scene => &SCENE_KEYS,
            Section::Driver => &DRIVER_KEYS,
            Section::Tile => &TILE_KEYS,
        };
        if !allowed.contains(&key) {
            let zone = match section {
                Section::None => "顶层",
                Section::Theme => "主题",
                Section::Scene => "场景",
                Section::Driver => "驱动",
                Section::Tile => "tile",
            };
            return Err(ManifestError::at(
                line_no,
                format!("未知{zone}配置项 `{key}`"),
            ));
        }
        if target
            .insert(key.to_string(), (value.to_string(), line_no))
            .is_some()
        {
            return Err(ManifestError::at(line_no, format!("重复的配置项 `{key}`")));
        }
    }

    let id = required_string(&top, "id")?;
    if !valid_id(&id) {
        return Err(ManifestError::at(
            top["id"].1,
            "id 必须是 `vendor.name` 形式：字母/数字/`.`/`_`/`-`，长度 1..=64",
        ));
    }
    let name = required_string(&top, "name")?;
    let version = required_string(&top, "version")?;
    validate_version(&version).map_err(|message| ManifestError::at(top["version"].1, message))?;
    let kind_raw = required_string(&top, "kind")?;
    let Some(kind) = PluginKind::parse(&kind_raw) else {
        return Err(ManifestError::at(
            top["kind"].1,
            format!("未知 kind `{kind_raw}`，可选: theme / scene / driver / provider"),
        ));
    };
    let api_version = parse_u32(required_raw(&top, "api_version")?)?;
    if api_version != API_VERSION {
        return Err(ManifestError::at(
            top["api_version"].1,
            format!("不支持的 api_version {api_version}（当前 {API_VERSION}）"),
        ));
    }
    let description = match top.get("description") {
        Some((raw, line)) => parse_string(raw, *line)?,
        None => String::new(),
    };

    let theme = if kind == PluginKind::Theme {
        if !scene.is_empty() || !tiles.is_empty() || !driver.is_empty() {
            return Err(ManifestError::at(
                1,
                r#"kind = "theme" 不能包含 [scene] / [[tile]] / [driver]"#,
            ));
        }
        Some(parse_theme(&theme)?)
    } else {
        if !theme.is_empty() {
            return Err(ManifestError::at(
                theme.values().next().map(|(_, line)| *line).unwrap_or(1),
                r#"只有 kind = "theme" 的插件可以包含 [theme]"#,
            ));
        }
        None
    };

    let scene = if kind == PluginKind::Scene {
        if scene.is_empty() {
            return Err(ManifestError::at(
                1,
                r#"kind = "scene" 需要 [scene] 配置段"#,
            ));
        }
        if !driver.is_empty() {
            return Err(ManifestError::at(1, r#"kind = "scene" 不能包含 [driver]"#));
        }
        Some(parse_scene_spec(&scene, &tiles)?)
    } else {
        if !scene.is_empty() || !tiles.is_empty() {
            return Err(ManifestError::at(
                1,
                r#"只有 kind = "scene" 的插件可以包含 [scene] / [[tile]]"#,
            ));
        }
        None
    };

    let driver = if kind == PluginKind::Driver {
        if driver.is_empty() {
            return Err(ManifestError::at(
                1,
                r#"kind = "driver" 需要 [driver] 配置段"#,
            ));
        }
        Some(parse_driver_spec(&driver)?)
    } else {
        if !driver.is_empty() {
            return Err(ManifestError::at(
                1,
                r#"只有 kind = "driver" 的插件可以包含 [driver]"#,
            ));
        }
        None
    };

    Ok(Manifest {
        id,
        name,
        version,
        kind,
        api_version,
        description,
        theme,
        scene,
        driver,
        dir: None,
    })
}

const TOP_LEVEL: [&str; 6] = [
    "id",
    "name",
    "version",
    "kind",
    "api_version",
    "description",
];

const THEME_KEYS: [&str; 15] = [
    "background_top",
    "background_bottom",
    "panel",
    "panel_raised",
    "panel_border",
    "text",
    "text_muted",
    "text_faint",
    "accent",
    "temp",
    "memory",
    "fan",
    "good",
    "warn",
    "track",
];

const SCENE_KEYS: [&str; 4] = ["title", "subtitle", "footer", "accent"];
const DRIVER_KEYS: [&str; 6] = [
    "executable",
    "transport",
    "match_any",
    "vid",
    "pid",
    "confidence",
];
const TILE_KEYS: [&str; 5] = ["label", "metric", "unit", "max", "color"];

fn parse_scene_spec(
    scene: &BTreeMap<String, (String, usize)>,
    tiles: &[BTreeMap<String, (String, usize)>],
) -> Result<SceneSpec, ManifestError> {
    let title = required_string(scene, "title")?;
    let subtitle = optional_string(scene, "subtitle")?.unwrap_or_else(|| "CUSTOM".into());
    let footer = optional_string(scene, "footer")?.unwrap_or_else(|| "G-MASTER PLUGIN".into());
    let accent = optional_color(scene, "accent")?;

    let mut specs = Vec::with_capacity(tiles.len());
    for (index, tile) in tiles.iter().enumerate() {
        let label = required_string(tile, "label")?;
        let metric_id = required_string(tile, "metric")?;
        let Some(metric) = Metric::parse(&metric_id) else {
            return Err(ManifestError::at(
                tile["metric"].1,
                format!(
                    "未知 metric `{metric_id}`，可选: {}",
                    Metric::all_ids().join(", ")
                ),
            ));
        };
        let unit = optional_string(tile, "unit")?.unwrap_or_else(|| metric.unit().to_string());
        let max = optional_f32(tile, "max")?.unwrap_or_else(|| metric.default_max());
        let color = optional_color(tile, "color")?;
        if !max.is_finite() || max <= 0.0 {
            return Err(ManifestError::at(
                tile["max"].1,
                format!("第 {} 个 tile 的 max 必须大于 0", index + 1),
            ));
        }
        specs.push(TileSpec {
            label,
            metric,
            unit,
            max,
            color,
        });
    }

    let spec = SceneSpec {
        title,
        subtitle,
        footer,
        accent,
        tiles: specs,
    };
    spec.validate()
        .map_err(|message| ManifestError::at(1, message))?;
    Ok(spec)
}

fn parse_driver_spec(
    fields: &BTreeMap<String, (String, usize)>,
) -> Result<DriverSpec, ManifestError> {
    let executable = required_string(fields, "executable")?;
    if executable.trim().is_empty() {
        return Err(ManifestError::at(
            fields["executable"].1,
            "executable 不能为空",
        ));
    }
    if executable.chars().any(char::is_control) {
        return Err(ManifestError::at(
            fields["executable"].1,
            "executable 不能包含控制字符",
        ));
    }
    let path = Path::new(&executable);
    if path.is_absolute()
        || path.components().any(|part| {
            matches!(
                part,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(ManifestError::at(
            fields["executable"].1,
            "executable 必须是插件目录内的相对路径（不允许绝对路径或 ..）",
        ));
    }

    let transport = match optional_string(fields, "transport")?.as_deref() {
        None | Some("stdio") => DriverTransport::Stdio,
        Some(other) => {
            return Err(ManifestError::at(
                fields["transport"].1,
                format!("不支持的 transport `{other}`，v1 只有 stdio"),
            ))
        }
    };

    let match_any = optional_bool(fields, "match_any")?.unwrap_or(false);
    let vid = optional_usb_id(fields, "vid")?;
    let pid = optional_usb_id(fields, "pid")?;
    if match_any && (vid.is_some() || pid.is_some()) {
        return Err(ManifestError::at(
            fields["match_any"].1,
            "match_any = true 时不能再声明 vid / pid",
        ));
    }
    if !match_any && vid.is_none() && pid.is_none() {
        return Err(ManifestError::at(
            fields.get("executable").map(|(_, line)| *line).unwrap_or(1),
            "驱动需要声明 vid / pid，或显式设置 match_any = true",
        ));
    }

    let confidence = match optional_string(fields, "confidence")?.as_deref() {
        None | Some("medium") => DriverConfidence::Medium,
        Some("low") => DriverConfidence::Low,
        Some("high") => DriverConfidence::High,
        Some("verified") => {
            return Err(ManifestError::at(
                fields["confidence"].1,
                "manifest 不能自称 verified：该等级只由真机证据授予",
            ))
        }
        Some(other) => {
            return Err(ManifestError::at(
                fields["confidence"].1,
                format!("未知 confidence `{other}`，可选: low / medium / high"),
            ))
        }
    };

    Ok(DriverSpec {
        executable: PathBuf::from(executable),
        transport,
        match_any,
        vid,
        pid,
        confidence,
    })
}

fn optional_bool(
    map: &BTreeMap<String, (String, usize)>,
    key: &str,
) -> Result<Option<bool>, ManifestError> {
    let Some((raw, line)) = map.get(key) else {
        return Ok(None);
    };
    match raw.as_str() {
        "true" => Ok(Some(true)),
        "false" => Ok(Some(false)),
        other => Err(ManifestError::at(
            *line,
            format!("{key} 需要 true 或 false，得到 {other:?}"),
        )),
    }
}

fn optional_usb_id(
    map: &BTreeMap<String, (String, usize)>,
    key: &str,
) -> Result<Option<u16>, ManifestError> {
    let Some((raw, line)) = map.get(key) else {
        return Ok(None);
    };
    // Accept both `vid = 0x2e3c` and `vid = "0x2e3c"`: the parser is strict
    // about keys, not about this one convenience.
    let value = if raw.starts_with('"') {
        parse_string(raw, *line)?
    } else {
        raw.to_string()
    };
    let digits = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"));
    let parsed = match digits {
        Some(hex) => u16::from_str_radix(hex, 16),
        None => value.parse::<u16>(),
    };
    parsed.map(Some).map_err(|_| {
        ManifestError::at(
            *line,
            format!("{key} 需要 0..=0xFFFF 的整数，得到 {value:?}"),
        )
    })
}

fn optional_string(
    map: &BTreeMap<String, (String, usize)>,
    key: &str,
) -> Result<Option<String>, ManifestError> {
    match map.get(key) {
        Some((raw, line)) => Ok(Some(parse_string(raw, *line)?)),
        None => Ok(None),
    }
}

fn optional_f32(
    map: &BTreeMap<String, (String, usize)>,
    key: &str,
) -> Result<Option<f32>, ManifestError> {
    match map.get(key) {
        Some((raw, line)) => raw
            .parse::<f32>()
            .map(Some)
            .map_err(|_| ManifestError::at(*line, format!("{key} 需要数字，得到 {raw:?}"))),
        None => Ok(None),
    }
}

fn optional_color(
    map: &BTreeMap<String, (String, usize)>,
    key: &str,
) -> Result<Option<Rgba>, ManifestError> {
    let Some((raw, line)) = map.get(key) else {
        return Ok(None);
    };
    let value = parse_string(raw, *line)?;
    parse_hex(&value)
        .map(Some)
        .map_err(|message| ManifestError::at(*line, format!("{key}: {message}")))
}

fn parse_theme(colors: &BTreeMap<String, (String, usize)>) -> Result<Theme, ManifestError> {
    let mut parsed: BTreeMap<&str, Rgba> = BTreeMap::new();
    for key in THEME_KEYS {
        let Some((raw, line)) = colors.get(key) else {
            return Err(ManifestError::at(1, format!("主题缺少颜色 `{key}`")));
        };
        let value = parse_string(raw, *line)?;
        let color = parse_hex(&value)
            .map_err(|message| ManifestError::at(*line, format!("{key}: {message}")))?;
        parsed.insert(key, color);
    }
    let get = |key: &str| parsed[key];
    Ok(Theme {
        background_top: get("background_top"),
        background_bottom: get("background_bottom"),
        panel: get("panel"),
        panel_raised: get("panel_raised"),
        panel_border: get("panel_border"),
        text: get("text"),
        text_muted: get("text_muted"),
        text_faint: get("text_faint"),
        accent: get("accent"),
        temp: get("temp"),
        memory: get("memory"),
        fan: get("fan"),
        good: get("good"),
        warn: get("warn"),
        track: get("track"),
    })
}

fn required_raw<'a>(
    map: &'a BTreeMap<String, (String, usize)>,
    key: &str,
) -> Result<&'a str, ManifestError> {
    match map.get(key) {
        Some((raw, _)) => Ok(raw),
        None => Err(ManifestError::at(1, format!("缺少必需配置项 `{key}`"))),
    }
}

fn required_string(
    map: &BTreeMap<String, (String, usize)>,
    key: &str,
) -> Result<String, ManifestError> {
    let (raw, line) = map
        .get(key)
        .ok_or_else(|| ManifestError::at(1, format!("缺少必需配置项 `{key}`")))?;
    parse_string(raw, *line)
}

fn parse_string(raw: &str, line: usize) -> Result<String, ManifestError> {
    let Some(inner) = raw
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    else {
        return Err(ManifestError::at(
            line,
            format!("需要双引号字符串，得到 {raw:?}"),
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
                    return Err(ManifestError::at(line, format!("不支持的转义 \\{other}")))
                }
                None => return Err(ManifestError::at(line, "字符串以反斜杠结尾")),
            },
            '"' => return Err(ManifestError::at(line, "字符串内出现未转义的双引号")),
            other => out.push(other),
        }
    }
    Ok(out)
}

fn parse_u32(raw: &str) -> Result<u32, ManifestError> {
    raw.parse()
        .map_err(|_| ManifestError::at(1, format!("api_version 需要整数，得到 {raw:?}")))
}

fn parse_hex(raw: &str) -> Result<Rgba, String> {
    let digits = raw.strip_prefix('#').unwrap_or(raw);
    if digits.len() != 6 || !digits.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(format!("颜色需要 #RRGGBB，得到 {raw:?}"));
    }
    let value = u32::from_str_radix(digits, 16).map_err(|_| format!("非法颜色 {raw:?}"))?;
    Ok(Rgba::hex(value))
}

fn valid_id(id: &str) -> bool {
    id.len() <= 64
        && id.contains('.')
        && !id.starts_with('.')
        && !id.ends_with('.')
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}

fn validate_version(version: &str) -> Result<(), String> {
    let parts: Vec<&str> = version.split('.').collect();
    if parts.len() != 3 || parts.iter().any(|part| part.parse::<u32>().is_err()) {
        return Err(format!("version 需要 x.y.z，得到 {version:?}"));
    }
    Ok(())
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestError {
    line: usize,
    message: String,
}

impl ManifestError {
    fn at(line: usize, message: impl Into<String>) -> Self {
        Self {
            line,
            message: message.into(),
        }
    }
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "第 {} 行: {}", self.line, self.message)
    }
}

impl std::error::Error for ManifestError {}

#[cfg(test)]
mod tests {
    use super::*;

    const THEME: &str = r##"
id = "acme.synthwave"
name = "Synthwave"
version = "1.0.0"
kind = "theme"
api_version = 1
description = "Neon grid palette"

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

    fn theme_manifest() -> Manifest {
        parse_manifest(THEME).expect("valid theme manifest")
    }

    #[test]
    fn parses_a_theme_manifest() {
        let manifest = theme_manifest();
        assert_eq!(manifest.id, "acme.synthwave");
        assert_eq!(manifest.name, "Synthwave");
        assert_eq!(manifest.version, "1.0.0");
        assert_eq!(manifest.kind, PluginKind::Theme);
        assert_eq!(manifest.api_version, 1);
        let theme = manifest.theme.unwrap();
        assert_eq!(theme.accent, Rgba::hex(0xff2fb3));
    }

    #[test]
    fn rejects_unknown_keys_and_sections() {
        let text = THEME.replace(
            "name = \"Synthwave\"",
            "name = \"Synthwave\"\nfoo = \"bar\"",
        );
        let error = parse_manifest(&text).unwrap_err();
        assert!(error.to_string().contains("未知顶层配置项"), "{error}");

        let text = THEME.replace("[theme]", "[colors]");
        let error = parse_manifest(&text).unwrap_err();
        assert!(error.to_string().contains("未知配置段 [colors]"), "{error}");
    }

    #[test]
    fn rejects_missing_colors_and_bad_hex() {
        let text = THEME.replace("accent = \"#ff2fb3\"\n", "");
        let error = parse_manifest(&text).unwrap_err();
        assert!(error.to_string().contains("缺少颜色 `accent`"), "{error}");

        let text = THEME.replace("#ff2fb3", "#gg2fb3");
        let error = parse_manifest(&text).unwrap_err();
        assert!(error.to_string().contains("颜色需要 #RRGGBB"), "{error}");
    }

    #[test]
    fn requires_namespaced_ids_and_semver() {
        let text = THEME.replace("acme.synthwave", "synthwave");
        let error = parse_manifest(&text).unwrap_err();
        assert!(error.to_string().contains("vendor.name"), "{error}");

        let text = THEME.replace("version = \"1.0.0\"", "version = \"1.0\"");
        let error = parse_manifest(&text).unwrap_err();
        assert!(error.to_string().contains("x.y.z"), "{error}");
    }

    #[test]
    fn rejects_unknown_kind_and_api_version() {
        let text = THEME.replace("kind = \"theme\"", "kind = \"wallpaper\"");
        let error = parse_manifest(&text).unwrap_err();
        assert!(error.to_string().contains("未知 kind"), "{error}");

        let text = THEME.replace("api_version = 1", "api_version = 2");
        let error = parse_manifest(&text).unwrap_err();
        assert!(error.to_string().contains("api_version"), "{error}");
    }

    #[test]
    fn metadata_only_kinds_carry_no_payload() {
        let text = r#"
id = "acme.metrics"
name = "Metric Pack"
version = "0.2.0"
kind = "provider"
api_version = 1
"#;
        let manifest = parse_manifest(text).unwrap();
        assert_eq!(manifest.kind, PluginKind::Provider);
        assert!(manifest.theme.is_none());
        assert!(manifest.scene.is_none());
        assert!(manifest.driver.is_none());
        assert!(manifest.description.is_empty());
    }

    #[test]
    fn comments_are_ignored_but_hashes_in_strings_are_kept() {
        let text = THEME.replace(
            "name = \"Synthwave\"",
            "name = \"Synth #wave\" # trailing comment",
        );
        let manifest = parse_manifest(&text).unwrap();
        assert_eq!(manifest.name, "Synth #wave");
    }

    #[test]
    fn discovery_isolates_broken_manifests() {
        let root = temp_dir("discover");
        write_plugin(&root, "acme.synthwave", THEME);
        write_plugin(
            &root,
            "acme.scene-pack",
            "id = \"acme.driver-pack\"\nname = \"D\"\nversion = \"0.1.0\"\nkind = \"driver\"\napi_version = 1\n\n[driver]\nexecutable = \"bin/demo\"\nvid = 0x2e3c\npid = 0x0001\n",
        );
        write_plugin(
            &root,
            "broken",
            "id = \"no-dot\"\nname = \"B\"\nversion = \"0.1.0\"\nkind = \"theme\"\napi_version = 1\n",
        );
        std::fs::create_dir_all(root.join("not-a-plugin")).unwrap();

        let set = discover(&root);
        assert_eq!(set.manifests.len(), 2, "{:?}", set.manifests);
        assert_eq!(set.errors.len(), 1, "{:?}", set.errors);
        assert_eq!(set.themes().count(), 1);
        assert!(set.summary().contains("2 个插件"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn registers_plugin_themes_into_a_catalog() {
        let root = temp_dir("register");
        write_plugin(&root, "acme.synthwave", THEME);
        write_plugin(&root, "acme.duplicate", THEME);
        let set = discover(&root);
        let mut catalog = Catalog::builtin();
        let errors = set.register_themes(&mut catalog);
        // The second manifest reuses the id, so discovery drops it first.
        assert!(errors.is_empty(), "{errors:?}");
        assert!(catalog.has_theme("acme.synthwave"));
        assert!(catalog.has_theme("dark"));
        std::fs::remove_dir_all(root).unwrap();
    }

    const SCENE: &str = r##"
id = "acme.station"
name = "Station"
version = "1.2.0"
kind = "scene"
api_version = 1
description = "Branded four-tile station"

[scene]
title = "ACME STATION"
subtitle = "PLUGIN"
accent = "#ff2fb3"

[[tile]]
label = "CPU"
metric = "cpu_percent"

[[tile]]
label = "TEMP"
metric = "cpu_temp"
unit = "C"
max = 95
color = "#ff8a5c"
"##;

    #[test]
    fn parses_a_scene_manifest() {
        let manifest = parse_manifest(SCENE).unwrap();
        assert_eq!(manifest.kind, PluginKind::Scene);
        let scene = manifest.scene.unwrap();
        assert_eq!(scene.title, "ACME STATION");
        assert_eq!(scene.tiles.len(), 2);
        assert_eq!(scene.tiles[0].unit, "%");
        assert_eq!(scene.tiles[1].max, 95.0);
        assert_eq!(scene.tiles[1].unit, "C");
        assert!(scene.accent.is_some());
    }

    #[test]
    fn rejects_bad_scene_specs() {
        let text = SCENE.replace("[scene]", "[wrong]");
        let error = parse_manifest(&text).unwrap_err();
        assert!(error.to_string().contains("未知配置段"), "{error}");

        let text = SCENE.replace("metric = \"cpu_temp\"", "metric = \"nope\"");
        let error = parse_manifest(&text).unwrap_err();
        assert!(error.to_string().contains("未知 metric"), "{error}");

        let no_scene = r#"
id = "acme.empty"
name = "Empty"
version = "1.0.0"
kind = "scene"
api_version = 1
"#;
        let error = parse_manifest(no_scene).unwrap_err();
        assert!(error.to_string().contains("需要 [scene]"), "{error}");
    }

    #[test]
    fn registers_scene_specs_into_a_catalog() {
        let root = temp_dir("scene-register");
        write_plugin(&root, "acme.station", SCENE);
        let set = discover(&root);
        let mut catalog = Catalog::builtin();
        let errors = set.register_content(&mut catalog);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(catalog.has_scene("acme.station"));
        assert!(catalog.has_scene("dashboard"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn earlier_roots_override_later_roots_by_id() {
        let user = temp_dir("layer-user");
        let bundled = temp_dir("layer-bundled");
        write_plugin(&user, "acme.synthwave", THEME);
        write_plugin(&bundled, "acme.synthwave", THEME);
        write_plugin(&bundled, "acme.station", SCENE);
        let set = discover_all(&[user.clone(), bundled.clone()]);
        assert!(set.errors.is_empty(), "{:?}", set.errors);
        assert_eq!(set.manifests.len(), 2);
        let theme = set
            .manifests
            .iter()
            .find(|m| m.id == "acme.synthwave")
            .unwrap();
        assert_eq!(
            theme.dir.as_deref(),
            Some(user.join("acme.synthwave").as_path())
        );
        let scene = set
            .manifests
            .iter()
            .find(|m| m.id == "acme.station")
            .unwrap();
        assert_eq!(
            scene.dir.as_deref(),
            Some(bundled.join("acme.station").as_path())
        );
        assert_eq!(set.shadowed, vec![bundled.join("acme.synthwave")]);
        assert_eq!(set.root.as_deref(), Some(user.as_path()));
        std::fs::remove_dir_all(user).unwrap();
        std::fs::remove_dir_all(bundled).unwrap();
    }

    #[test]
    fn missing_plugin_directory_is_not_an_error() {
        let root = temp_dir("missing").join("nope");
        let set = discover(&root);
        assert!(set.manifests.is_empty());
        assert!(set.errors.is_empty());
    }

    #[test]
    fn parses_driver_manifest() {
        let text = r#"
id = "acme.panel"
name = "ACME Panel"
version = "1.0.0"
kind = "driver"
api_version = 1
description = "USB panel driver"

[driver]
executable = "bin/acme-panel"
transport = "stdio"
vid = 0x2e3c
pid = "0x0002"
confidence = "high"
"#;
        let manifest = parse_manifest(text).unwrap();
        assert_eq!(manifest.kind, PluginKind::Driver);
        assert!(manifest.theme.is_none() && manifest.scene.is_none());
        let driver = manifest.driver.unwrap();
        assert_eq!(driver.executable, PathBuf::from("bin/acme-panel"));
        assert_eq!(driver.transport, DriverTransport::Stdio);
        assert_eq!(driver.vid, Some(0x2e3c));
        assert_eq!(driver.pid, Some(0x0002));
        assert_eq!(driver.confidence, DriverConfidence::High);
        assert!(!driver.match_any);
    }

    #[test]
    fn driver_matching_defaults_and_match_any() {
        let text = r#"
id = "acme.sim"
name = "Sim"
version = "1.0.0"
kind = "driver"
api_version = 1

[driver]
executable = "sim"
match_any = true
"#;
        let driver = parse_manifest(text).unwrap().driver.unwrap();
        assert!(driver.match_any);
        assert_eq!(driver.confidence, DriverConfidence::Medium);
        assert_eq!(driver.transport, DriverTransport::Stdio);
    }

    #[test]
    fn rejects_invalid_driver_manifests() {
        let cases = [
            (
                "kind = \"driver\"\napi_version = 1\n",
                "需要 [driver]",
            ),
            (
                "kind = \"driver\"\napi_version = 1\n[driver]\nexecutable = \"/abs/bin\"\nvid = 1\n",
                "相对路径",
            ),
            (
                "kind = \"driver\"\napi_version = 1\n[driver]\nexecutable = \"../escape\"\nvid = 1\n",
                "相对路径",
            ),
            (
                "kind = \"driver\"\napi_version = 1\n[driver]\nexecutable = \"bin/x\"\nvid = 1\ntransport = \"socket\"\n",
                "transport",
            ),
            (
                "kind = \"driver\"\napi_version = 1\n[driver]\nexecutable = \"bin/x\"\nvid = 1\nconfidence = \"verified\"\n",
                "verified",
            ),
            (
                "kind = \"driver\"\napi_version = 1\n[driver]\nexecutable = \"bin/x\"\n",
                "vid / pid",
            ),
            (
                "kind = \"driver\"\napi_version = 1\n[driver]\nexecutable = \"bin/x\"\nmatch_any = true\nvid = 3\n",
                "match_any",
            ),
            (
                "kind = \"driver\"\napi_version = 1\n[driver]\nexecutable = \"bin/x\"\nvid = 0x10000\n",
                "vid",
            ),
            (
                "kind = \"theme\"\napi_version = 1\n[driver]\nexecutable = \"x\"\n",
                "不能包含",
            ),
        ];
        for (body, needle) in cases {
            let text = format!("id = \"acme.x\"\nname = \"X\"\nversion = \"1.0.0\"\n{body}");
            let error = parse_manifest(&text).unwrap_err();
            assert!(
                error.to_string().contains(needle),
                "expected {needle:?} in {error}"
            );
        }
    }

    #[test]
    fn driver_summary_and_listing() {
        let root = temp_dir("driver-list");
        write_plugin(
            &root,
            "acme.sim",
            "id = \"acme.sim\"\nname = \"Sim\"\nversion = \"1.0.0\"\nkind = \"driver\"\napi_version = 1\n\n[driver]\nexecutable = \"sim\"\nmatch_any = true\n",
        );
        let set = discover(&root);
        assert_eq!(set.drivers().count(), 1);
        assert!(set.summary().contains("1 驱动"), "{}", set.summary());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn resolve_executable_rejects_escape_and_missing_files() {
        let root = temp_dir("resolve");
        let spec = DriverSpec {
            executable: PathBuf::from("bin/demo"),
            transport: DriverTransport::Stdio,
            match_any: true,
            vid: None,
            pid: None,
            confidence: DriverConfidence::Low,
        };
        assert!(resolve_executable(&root, &spec)
            .unwrap_err()
            .contains("无法解析"));

        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::write(root.join("bin/demo"), b"#!/bin/sh\n").unwrap();
        let resolved = resolve_executable(&root, &spec).unwrap();
        assert!(resolved.ends_with("demo"));

        // A symlink pointing outside the plugin directory must be refused.
        #[cfg(unix)]
        {
            let outside = root.parent().unwrap().join("gm-plugin-outside-file");
            std::fs::write(&outside, b"x").unwrap();
            let link = root.join("bin/link");
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(&outside, &link).unwrap();
            let spec = DriverSpec {
                executable: PathBuf::from("bin/link"),
                ..spec
            };
            assert!(resolve_executable(&root, &spec)
                .unwrap_err()
                .contains("插件目录之外"));
            std::fs::remove_file(&outside).ok();
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gm-plugin-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_plugin(root: &Path, name: &str, manifest: &str) {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(MANIFEST), manifest).unwrap();
    }
}
