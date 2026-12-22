//! Community marketplace client: catalog, download, verification and install.
//!
//! The public server contract lives in `docs/marketplace.md`. This module is
//! the desktop-side adapter: network access stays in Rust (the WebView CSP
//! never talks to the market), the frontend only passes resource identifiers,
//! and every package is re-verified locally before it reaches the user plugin
//! directory.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

/// Default public market API base. Override with `GMASTER_MARKET_URL`; setting
/// it to an empty string disables the community source.
pub const DEFAULT_MARKET_URL: &str = "https://g-master.teacross.cc/v1/market";
pub const MARKET_URL_ENV: &str = "GMASTER_MARKET_URL";

pub const MAX_PACKAGE_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_UNCOMPRESSED_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_ENTRIES: usize = 2048;
pub const MAX_PREVIEW_BYTES: u64 = 2 * 1024 * 1024;
const MAX_MANIFEST_BYTES: u64 = 256 * 1024;
const MAX_PATH_BYTES: usize = 512;
const MAX_COMPONENT_CHARS: usize = 128;
const STAGING_DIR: &str = ".gm-staging";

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

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ResourceKind {
    Theme,
    Scene,
    Driver,
}

impl ResourceKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "theme" => Some(Self::Theme),
            "scene" => Some(Self::Scene),
            "driver" => Some(Self::Driver),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Theme => "theme",
            Self::Scene => "scene",
            Self::Driver => "driver",
        }
    }

    fn from_plugin(kind: gm_plugin::PluginKind) -> Option<Self> {
        match kind {
            gm_plugin::PluginKind::Theme => Some(Self::Theme),
            gm_plugin::PluginKind::Scene => Some(Self::Scene),
            gm_plugin::PluginKind::Driver => Some(Self::Driver),
            gm_plugin::PluginKind::Provider => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ResourceRef {
    pub id: String,
    pub version: String,
    pub kind: ResourceKind,
}

impl ResourceRef {
    fn same(&self, other: &Self) -> bool {
        self.id == other.id && self.version == other.version && self.kind == other.kind
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceItem {
    pub id: String,
    pub version: String,
    pub kind: ResourceKind,
    pub name: String,
    pub publisher: String,
    pub description: String,
    pub api_version: u32,
    pub platforms: Vec<String>,
    #[serde(default)]
    pub preview_key: Option<String>,
    pub package_size: u64,
    pub sha256: String,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub changelog: Option<String>,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub compatible: bool,
    #[serde(default)]
    pub reason: Option<String>,
}

impl ResourceItem {
    pub fn reference(&self) -> ResourceRef {
        ResourceRef {
            id: self.id.clone(),
            version: self.version.clone(),
            kind: self.kind,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResourceListResponse {
    #[serde(default)]
    items: Vec<ResourceItem>,
    #[serde(default)]
    next_cursor: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourcePage {
    pub items: Vec<ResourceItem>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Downloading,
    Verifying,
    Ready,
    Installing,
    Installed,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadJob {
    pub id: String,
    pub resource: ResourceRef,
    pub name: String,
    pub status: JobStatus,
    pub downloaded: u64,
    pub total: u64,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
struct Job {
    view: DownloadJob,
    item: ResourceItem,
    package_path: PathBuf,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledResource {
    pub id: String,
    pub version: String,
    pub kind: ResourceKind,
    pub name: String,
    pub dir: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallResult {
    pub installed: InstalledResource,
    /// Whether the user needs to restart the application manually.
    pub restart_required: bool,
}

#[derive(Clone, Default)]
pub struct Community {
    jobs: Arc<Mutex<HashMap<String, Job>>>,
}

impl Community {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn job(&self, id: &str) -> Result<DownloadJob, String> {
        self.jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(id)
            .map(|job| job.view.clone())
            .ok_or_else(|| "下载任务不存在或已过期".to_string())
    }

    pub fn start_download(
        &self,
        base: &Url,
        item: &ResourceItem,
        plugin_root: &Path,
    ) -> Result<DownloadJob, String> {
        validate_item(item)?;
        let mut jobs = self
            .jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // Repeated clicks on the same resource reuse the in-flight or ready
        // job instead of racing two downloads into the same staging file.
        if let Some(existing) = jobs.values().find(|job| {
            job.view.resource.same(&item.reference())
                && matches!(
                    job.view.status,
                    JobStatus::Downloading
                        | JobStatus::Verifying
                        | JobStatus::Ready
                        | JobStatus::Installing
                )
        }) {
            return Ok(existing.view.clone());
        }

        let id = format!("job-{}-{}", process_stamp(), next_id());
        let package_path = plugin_root
            .join(STAGING_DIR)
            .join("downloads")
            .join(format!("{id}.zip"));
        let view = DownloadJob {
            id: id.clone(),
            resource: item.reference(),
            name: item.name.clone(),
            status: JobStatus::Downloading,
            downloaded: 0,
            total: item.package_size,
            error: None,
        };
        jobs.insert(
            id.clone(),
            Job {
                view: view.clone(),
                item: item.clone(),
                package_path: package_path.clone(),
            },
        );
        drop(jobs);

        let jobs = Arc::clone(&self.jobs);
        let base = base.clone();
        let item = item.clone();
        let job_id = id.clone();
        std::thread::Builder::new()
            .name("gm-market-download".to_string())
            .spawn(move || {
                if let Err(error) = download_verified(&base, &item, &package_path, &jobs, &job_id) {
                    let _ = fs::remove_file(&package_path);
                    update_job(&jobs, &job_id, |job| {
                        job.view.status = JobStatus::Failed;
                        job.view.error = Some(error);
                    });
                }
            })
            .map_err(|error| format!("无法启动下载任务: {error}"))?;
        Ok(view)
    }

    /// Validate and install a previously downloaded package. The old plugin
    /// directory is only replaced after the archive and manifest pass local
    /// checks; a failed replacement restores the backup.
    pub fn install(
        &self,
        job_id: &str,
        plugin_root: &Path,
        confirmed_driver: bool,
        commit: impl FnOnce(ResourceKind, &Path, &str) -> Result<(), String>,
    ) -> Result<InstallResult, String> {
        let (job, package_path) = {
            let mut jobs = self
                .jobs
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let job = jobs
                .get_mut(job_id)
                .ok_or_else(|| "下载任务不存在或已过期".to_string())?;
            match job.view.status {
                JobStatus::Ready => {}
                JobStatus::Installed => return Err("该资源已经安装完成".to_string()),
                JobStatus::Failed => {
                    return Err(job
                        .view
                        .error
                        .clone()
                        .unwrap_or_else(|| "下载失败，请重试".to_string()))
                }
                JobStatus::Downloading | JobStatus::Verifying => {
                    return Err("下载尚未完成，请稍候".to_string())
                }
                JobStatus::Installing => return Err("该资源正在安装".to_string()),
            }
            if job.item.kind == ResourceKind::Driver && !confirmed_driver {
                return Err(
                    "安装驱动前需要明确确认：驱动会以当前用户身份运行第三方程序".to_string()
                );
            }
            // Claim the job before releasing the mutex so two clicks cannot
            // race through verification and replace the same driver twice.
            job.view.status = JobStatus::Installing;
            job.view.error = None;
            (job.clone(), job.package_path.clone())
        };
        let item = &job.item;
        let result = (|| {
            if !package_path.is_file() {
                return Err("下载包已不在暂存区，请重新下载".to_string());
            }
            let bytes =
                fs::read(&package_path).map_err(|error| format!("读取下载包失败: {error}"))?;
            verify_package(&bytes, item)?;
            let staging_root = plugin_root.join(STAGING_DIR);
            fs::create_dir_all(&staging_root)
                .map_err(|error| format!("无法创建暂存目录: {error}"))?;
            let staged = staging_root.join(format!("{}-{}", item.id, process_stamp()));
            fs::create_dir_all(&staged).map_err(|error| format!("无法创建暂存目录: {error}"))?;
            let manifest = match extract_validated(&bytes, &staged, item) {
                Ok(manifest) => manifest,
                Err(error) => {
                    let _ = fs::remove_dir_all(&staged);
                    return Err(error);
                }
            };
            if let Err(error) = commit(item.kind, &staged, &item.id) {
                let _ = fs::remove_dir_all(&staged);
                return Err(error);
            }
            let _ = fs::remove_file(&package_path);
            Ok(manifest)
        })();
        match result {
            Ok(manifest) => {
                set_job_status(&self.jobs, job_id, JobStatus::Installed, None);
                Ok(InstallResult {
                    installed: InstalledResource {
                        id: manifest.id,
                        version: manifest.version,
                        kind: item.kind,
                        name: manifest.name,
                        dir: plugin_root.join(&item.id).display().to_string(),
                    },
                    restart_required: false,
                })
            }
            Err(error) => {
                set_job_status(&self.jobs, job_id, JobStatus::Ready, Some(error.clone()));
                Err(error)
            }
        }
    }
}

fn set_job_status(
    jobs: &Arc<Mutex<HashMap<String, Job>>>,
    id: &str,
    status: JobStatus,
    error: Option<String>,
) {
    update_job(jobs, id, |job| {
        job.view.status = status;
        job.view.error = error;
    });
}

fn update_job(jobs: &Arc<Mutex<HashMap<String, Job>>>, id: &str, update: impl FnOnce(&mut Job)) {
    let mut guard = jobs.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(job) = guard.get_mut(id) {
        update(job);
    }
}

fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

fn process_stamp() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{}-{}", std::process::id(), nanos)
}

/// Resolve the configured community API base. An empty `GMASTER_MARKET_URL`
/// means the user disabled the market (the UI must say so, not fall back to a
/// fake local catalog).
pub fn market_base() -> Result<Url, String> {
    let raw = std::env::var(MARKET_URL_ENV).unwrap_or_else(|_| DEFAULT_MARKET_URL.to_string());
    let raw = raw.trim().trim_end_matches('/');
    if raw.is_empty() {
        return Err("未配置社区源：请设置 GMASTER_MARKET_URL（留空表示禁用社区）".to_string());
    }
    let url = Url::parse(raw).map_err(|error| format!("社区源地址无效：{error}"))?;
    if !matches!(url.scheme(), "https" | "http") {
        return Err("社区源地址必须以 https:// 或 http:// 开头".to_string());
    }
    if url.host_str().is_none() {
        return Err("社区源地址缺少主机名".to_string());
    }
    Ok(url)
}

/// Human-readable source for the UI, `None` when explicitly disabled.
pub fn market_source() -> Option<String> {
    let raw = std::env::var(MARKET_URL_ENV).unwrap_or_else(|_| DEFAULT_MARKET_URL.to_string());
    let raw = raw.trim().trim_end_matches('/');
    if raw.is_empty() {
        None
    } else {
        Some(raw.to_string())
    }
}

/// Current platform token understood by the market, e.g. `windows-x64`.
pub fn platform_token() -> Option<String> {
    let os = match std::env::consts::OS {
        "windows" => "windows",
        "linux" => "linux",
        "macos" => "macos",
        _ => return None,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return None,
    };
    Some(format!("{os}-{arch}"))
}

fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .user_agent(format!("G-Master/{}", env!("CARGO_PKG_VERSION")))
        .build();
    config.into()
}

fn endpoint(base: &Url, segments: &[&str]) -> Result<Url, String> {
    let mut url = base.clone();
    {
        let mut path = url
            .path_segments_mut()
            .map_err(|_| "社区源地址无效".to_string())?;
        for segment in segments {
            path.push(segment);
        }
    }
    Ok(url)
}

fn add_compat_query(url: &mut Url, platform: Option<&str>) {
    let mut pairs = url.query_pairs_mut();
    if let Some(platform) = platform {
        pairs.append_pair("platform", platform);
    }
    pairs.append_pair("apiVersion", &gm_plugin::API_VERSION.to_string());
}

fn get_bytes(url: &Url, limit: u64) -> Result<Vec<u8>, String> {
    let agent = agent();
    let mut response = agent
        .get(url.as_str())
        .call()
        .map_err(|error| format!("无法访问社区源：{error}"))?;
    let status = response.status().as_u16();
    let mut body = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(limit + 1)
        .read_to_end(&mut body)
        .map_err(|error| format!("读取社区响应失败：{error}"))?;
    if status >= 400 {
        return Err(http_error(status, &body));
    }
    if body.len() as u64 > limit {
        return Err("社区响应超过大小上限".to_string());
    }
    Ok(body)
}

fn http_error(status: u16, body: &[u8]) -> String {
    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) {
        if let Some(message) = value
            .get("error")
            .and_then(|error| error.get("message"))
            .and_then(|message| message.as_str())
        {
            return format!("社区源返回错误（HTTP {status}）：{message}");
        }
    }
    format!("社区源返回错误（HTTP {status}）")
}

fn get_json<T: serde::de::DeserializeOwned>(url: &Url, limit: u64) -> Result<T, String> {
    let body = get_bytes(url, limit)?;
    serde_json::from_slice(&body).map_err(|error| format!("社区响应格式无效：{error}"))
}

pub fn list(
    base: &Url,
    kind: Option<ResourceKind>,
    query: Option<&str>,
    cursor: Option<&str>,
    platform: Option<&str>,
) -> Result<ResourcePage, String> {
    let query = query.map(str::trim).filter(|value| !value.is_empty());
    if let Some(query) = query {
        if query.chars().count() > 100 {
            return Err("搜索关键词最多 100 个字符".to_string());
        }
    }
    let mut url = endpoint(base, &["resources"])?;
    {
        let mut pairs = url.query_pairs_mut();
        if let Some(kind) = kind {
            pairs.append_pair("kind", kind.as_str());
        }
        if let Some(query) = query {
            pairs.append_pair("q", query);
        }
        if let Some(cursor) = cursor.map(str::trim).filter(|value| !value.is_empty()) {
            pairs.append_pair("cursor", cursor);
        }
        if let Some(platform) = platform {
            pairs.append_pair("platform", platform);
        }
        pairs.append_pair("apiVersion", &gm_plugin::API_VERSION.to_string());
    }
    let response: ResourceListResponse = get_json(&url, 4 * 1024 * 1024)?;
    Ok(ResourcePage {
        items: response.items,
        next_cursor: response.next_cursor,
    })
}

pub fn detail(
    base: &Url,
    kind: ResourceKind,
    id: &str,
    version: &str,
    platform: Option<&str>,
) -> Result<ResourceItem, String> {
    validate_ref(kind, id, version)?;
    let mut url = endpoint(base, &["resources", kind.as_str(), id, version])?;
    add_compat_query(&mut url, platform);
    let item: ResourceItem = get_json(&url, 2 * 1024 * 1024)?;
    if item.id != id || item.version != version || item.kind != kind {
        return Err("社区详情与请求的资源标识不一致".to_string());
    }
    Ok(item)
}

pub fn preview(base: &Url, key: &str) -> Result<String, String> {
    if key.len() != 64 || !key.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err("预览标识无效".to_string());
    }
    let url = endpoint(base, &["previews", key])?;
    let bytes = get_bytes(&url, MAX_PREVIEW_BYTES)?;
    let mime = detect_image_kind(&bytes).ok_or_else(|| "预览图格式无效".to_string())?;
    let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &bytes);
    Ok(format!("data:image/{mime};base64,{encoded}"))
}

pub fn validate_item(item: &ResourceItem) -> Result<(), String> {
    validate_ref(item.kind, &item.id, &item.version)?;
    if item.api_version != gm_plugin::API_VERSION {
        return Err(format!(
            "资源需要 API 版本 {}，当前客户端为 {}",
            item.api_version,
            gm_plugin::API_VERSION
        ));
    }
    if item.package_size == 0 || item.package_size > MAX_PACKAGE_BYTES {
        return Err("包体大小超出允许范围".to_string());
    }
    if item.sha256.len() != 64 || !item.sha256.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err("资源摘要格式无效".to_string());
    }
    Ok(())
}

fn validate_ref(kind: ResourceKind, id: &str, version: &str) -> Result<(), String> {
    if let Some(parsed) = ResourceKind::parse(kind.as_str()) {
        debug_assert_eq!(parsed, kind);
    }
    if !valid_plugin_id(id) {
        return Err(format!("资源 id 无效：{id}"));
    }
    if !valid_version(version) {
        return Err(format!("资源版本无效：{version}"));
    }
    Ok(())
}

fn valid_plugin_id(id: &str) -> bool {
    id.len() <= 64
        && id.contains('.')
        && !id.starts_with('.')
        && !id.ends_with('.')
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}

fn valid_version(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 3 && parts.iter().all(|part| part.parse::<u32>().is_ok())
}

pub fn verify_package(bytes: &[u8], item: &ResourceItem) -> Result<(), String> {
    if bytes.len() as u64 != item.package_size {
        return Err(format!(
            "下载包大小不符：期望 {} 字节，实际 {} 字节",
            item.package_size,
            bytes.len()
        ));
    }
    if bytes.len() as u64 > MAX_PACKAGE_BYTES {
        return Err("下载包超过大小上限".to_string());
    }
    let digest = hex::encode(Sha256::digest(bytes));
    if !digest.eq_ignore_ascii_case(&item.sha256) {
        return Err("下载包 SHA-256 与市场清单不一致，已拒绝安装".to_string());
    }
    Ok(())
}

fn download_verified(
    base: &Url,
    item: &ResourceItem,
    package_path: &Path,
    jobs: &Arc<Mutex<HashMap<String, Job>>>,
    job_id: &str,
) -> Result<(), String> {
    if let Some(parent) = package_path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("无法创建下载目录：{error}"))?;
    }
    let mut url = endpoint(
        base,
        &[
            "resources",
            item.kind.as_str(),
            &item.id,
            &item.version,
            "download",
        ],
    )?;
    // No query needed for the download route, but keep the URL canonical.
    url.set_query(None);
    let agent = agent();
    let mut response = agent
        .get(url.as_str())
        .call()
        .map_err(|error| format!("下载失败：{error}"))?;
    let status = response.status().as_u16();
    if status >= 400 {
        let mut body = Vec::new();
        let _ = response
            .body_mut()
            .as_reader()
            .take(64 * 1024)
            .read_to_end(&mut body);
        return Err(http_error(status, &body));
    }

    let mut file =
        fs::File::create(package_path).map_err(|error| format!("无法写入暂存包：{error}"))?;
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut reader = response.body_mut().as_reader();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|error| format!("下载中断：{error}"))?;
        if read == 0 {
            break;
        }
        downloaded += read as u64;
        if downloaded > item.package_size || downloaded > MAX_PACKAGE_BYTES {
            return Err("下载包超过清单声明的大小".to_string());
        }
        hasher.update(&buffer[..read]);
        file.write_all(&buffer[..read])
            .map_err(|error| format!("写入暂存包失败：{error}"))?;
        update_job(jobs, job_id, |job| {
            job.view.downloaded = downloaded;
            job.view.status = JobStatus::Downloading;
        });
    }
    file.flush()
        .map_err(|error| format!("写入暂存包失败：{error}"))?;
    drop(file);
    update_job(jobs, job_id, |job| {
        job.view.status = JobStatus::Verifying;
    });
    if downloaded != item.package_size {
        return Err(format!(
            "下载包大小不符：期望 {} 字节，实际 {} 字节",
            item.package_size, downloaded
        ));
    }
    if !hex::encode(hasher.finalize()).eq_ignore_ascii_case(&item.sha256) {
        return Err("下载包 SHA-256 与市场清单不一致，已拒绝安装".to_string());
    }
    update_job(jobs, job_id, |job| {
        job.view.status = JobStatus::Ready;
        job.view.downloaded = downloaded;
        job.view.error = None;
    });
    Ok(())
}

// ---------------------------------------------------------------------------
// Local package validation and installation
// ---------------------------------------------------------------------------

fn extract_validated(
    bytes: &[u8],
    dest: &Path,
    expected: &ResourceItem,
) -> Result<gm_plugin::Manifest, String> {
    if bytes.is_empty() {
        return Err("下载包为空".to_string());
    }
    if bytes.len() as u64 > MAX_PACKAGE_BYTES {
        return Err("下载包超过大小上限".to_string());
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| format!("不是有效的 ZIP 包：{error}"))?;
    if archive.len() > MAX_ENTRIES {
        return Err(format!("ZIP 条目过多（最多 {MAX_ENTRIES} 个）"));
    }
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut total: u64 = 0;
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
        let remaining = MAX_UNCOMPRESSED_BYTES.saturating_sub(total);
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
        total += data.len() as u64;
        if path == "plugin.toml" && data.len() as u64 > MAX_MANIFEST_BYTES {
            return Err("plugin.toml 过大（上限 256 KiB）".to_string());
        }
        if files.insert(path.clone(), data).is_some() {
            return Err(format!("ZIP 内存在重复条目：{path}"));
        }
    }
    if files.is_empty() {
        return Err("ZIP 包为空".to_string());
    }
    check_tree(files.keys().map(String::as_str))?;
    let manifest_bytes = files
        .get("plugin.toml")
        .ok_or_else(|| "ZIP 根目录缺少 plugin.toml（市场包应为规范化包）".to_string())?;
    let manifest_text = std::str::from_utf8(manifest_bytes)
        .map_err(|_| "plugin.toml 必须是 UTF-8 文本".to_string())?;
    let manifest = gm_plugin::parse_manifest(manifest_text)
        .map_err(|error| format!("plugin.toml 无效：{error}"))?;
    let kind = ResourceKind::from_plugin(manifest.kind)
        .ok_or_else(|| "市场客户端只接受 theme / scene / driver".to_string())?;

    if manifest.id != expected.id {
        return Err(format!(
            "清单 id `{}` 与市场资源 id `{}` 不一致",
            manifest.id, expected.id
        ));
    }
    if manifest.version != expected.version {
        return Err(format!(
            "清单版本 `{}` 与市场版本 `{}` 不一致",
            manifest.version, expected.version
        ));
    }
    if kind != expected.kind {
        return Err(format!(
            "清单类型 `{}` 与市场类型 `{}` 不一致",
            kind.as_str(),
            expected.kind.as_str()
        ));
    }
    if manifest.api_version != expected.api_version
        || manifest.api_version != gm_plugin::API_VERSION
    {
        return Err(format!(
            "清单 API 版本 {} 与客户端不兼容",
            manifest.api_version
        ));
    }

    let mut executable: Option<String> = None;
    match kind {
        ResourceKind::Theme | ResourceKind::Scene => {
            for path in files.keys() {
                if !DATA_FILE_ALLOWLIST.contains(&path.as_str()) {
                    return Err(format!(
                        "数据包包含不允许的文件 `{path}`；主题/场景只允许 plugin.toml、README/LICENSE/CHANGELOG/NOTICE 与 preview.*"
                    ));
                }
            }
        }
        ResourceKind::Driver => {
            let driver = manifest
                .driver
                .as_ref()
                .ok_or_else(|| "驱动清单缺少 [driver]".to_string())?;
            let path = normalize_manifest_executable(
                driver
                    .executable
                    .to_str()
                    .ok_or_else(|| "executable 必须是 UTF-8 路径".to_string())?,
            )?;
            if path == "plugin.toml" {
                return Err("executable 不能指向 plugin.toml".to_string());
            }
            if !files.contains_key(&path) {
                return Err(format!("清单中的驱动可执行文件 `{path}` 不在包内"));
            }
            executable = Some(path);
        }
    }
    validate_preview_entry(&files)?;

    // All checks passed; only now touch the staging directory.
    fs::create_dir_all(dest).map_err(|error| format!("无法创建暂存目录：{error}"))?;
    for (path, data) in &files {
        let target = dest.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("无法创建目录：{error}"))?;
        }
        fs::write(&target, data).map_err(|error| format!("写入 {path} 失败：{error}"))?;
        set_file_mode(&target, executable.as_deref() == Some(path.as_str()))?;
    }
    Ok(manifest)
}

fn validate_preview_entry(files: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let candidates: Vec<(&str, &str)> = [
        ("preview.png", "png"),
        ("preview.jpg", "jpeg"),
        ("preview.jpeg", "jpeg"),
        ("preview.webp", "webp"),
    ]
    .into_iter()
    .filter(|(name, _)| files.contains_key(*name))
    .collect();
    if candidates.len() > 1 {
        return Err("包内只能包含一个 preview.png / preview.jpg / preview.webp".to_string());
    }
    if let Some((name, expected)) = candidates.first() {
        let data = files.get(*name).expect("candidate exists");
        if data.len() as u64 > MAX_PREVIEW_BYTES {
            return Err("预览图过大（上限 2 MiB）".to_string());
        }
        let detected = detect_image_kind(data).ok_or_else(|| format!("{name} 不是有效的图片"))?;
        if detected != *expected {
            return Err(format!("{name} 的内容与扩展名不一致"));
        }
    }
    Ok(())
}

#[cfg(unix)]
fn set_file_mode(path: &Path, executable: bool) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mode = if executable { 0o755 } else { 0o644 };
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|error| format!("设置文件权限失败：{error}"))
}

#[cfg(not(unix))]
fn set_file_mode(_path: &Path, _executable: bool) -> Result<(), String> {
    Ok(())
}

pub(super) fn install_staged(staged: &Path, plugin_root: &Path, id: &str) -> Result<(), String> {
    fs::create_dir_all(plugin_root).map_err(|error| format!("无法创建插件目录：{error}"))?;
    let target = plugin_root.join(id);
    let staging_root = plugin_root.join(STAGING_DIR);
    fs::create_dir_all(&staging_root).map_err(|error| format!("无法创建暂存目录：{error}"))?;
    let backup = staging_root.join(format!("{id}-backup-{}", process_stamp()));
    let had_existing = fs::symlink_metadata(&target).is_ok();
    if had_existing {
        fs::rename(&target, &backup).map_err(|error| format!("无法暂存旧版本：{error}"))?;
    }
    match fs::rename(staged, &target) {
        Ok(()) => {
            if had_existing {
                let _ = fs::remove_dir_all(&backup);
            }
            Ok(())
        }
        Err(error) => {
            if had_existing {
                let _ = fs::rename(&backup, &target);
            }
            Err(format!("安装插件失败：{error}"))
        }
    }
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
    if part
        .chars()
        .any(|ch| ch.is_control() || matches!(ch, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
    {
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

pub fn installed(plugin_root: &Path) -> Vec<InstalledResource> {
    let set = gm_plugin::discover(plugin_root);
    set.manifests
        .into_iter()
        .filter_map(|manifest| {
            let kind = ResourceKind::from_plugin(manifest.kind)?;
            let dir = manifest
                .dir
                .as_ref()
                .map(|dir| dir.display().to_string())
                .unwrap_or_default();
            Some(InstalledResource {
                id: manifest.id,
                version: manifest.version,
                kind,
                name: manifest.name,
                dir,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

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
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            writer.start_file(*path, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    fn item(kind: ResourceKind, id: &str, version: &str, bytes: &[u8]) -> ResourceItem {
        ResourceItem {
            id: id.to_string(),
            version: version.to_string(),
            kind,
            name: id.to_string(),
            publisher: "ACME".to_string(),
            description: "test".to_string(),
            api_version: 1,
            platforms: vec!["any".to_string()],
            preview_key: None,
            package_size: bytes.len() as u64,
            sha256: hex::encode(Sha256::digest(bytes)),
            source_url: None,
            license: None,
            changelog: None,
            published_at: String::new(),
            compatible: true,
            reason: None,
        }
    }

    fn theme_item(extra: &[(&str, &[u8])]) -> (ResourceItem, Vec<u8>) {
        let mut files: Vec<(&str, &[u8])> = vec![("plugin.toml", THEME.as_bytes())];
        files.extend_from_slice(extra);
        let bytes = zip_files(&files);
        (
            item(ResourceKind::Theme, "acme.synthwave", "1.0.0", &bytes),
            bytes,
        )
    }

    #[test]
    fn verifies_size_and_digest() {
        let (expected, bytes) = theme_item(&[]);
        verify_package(&bytes, &expected).unwrap();

        let mut wrong = expected.clone();
        wrong.sha256 = "0".repeat(64);
        assert!(verify_package(&bytes, &wrong)
            .unwrap_err()
            .contains("SHA-256"));

        let mut wrong = expected.clone();
        wrong.package_size += 1;
        assert!(verify_package(&bytes, &wrong).unwrap_err().contains("大小"));
    }

    #[test]
    fn rejects_traversal_backslash_and_absolute_paths() {
        let (expected, bytes) = theme_item(&[("../evil.txt", b"x")]);
        let temp = TempDir::new().unwrap();
        assert!(extract_validated(&bytes, temp.path(), &expected)
            .unwrap_err()
            .contains("非法段"));
        let (expected, bytes) = theme_item(&[("a\\b", b"x")]);
        assert!(extract_validated(&bytes, temp.path(), &expected).is_err());
        let (expected, bytes) = theme_item(&[("/a", b"x")]);
        assert!(extract_validated(&bytes, temp.path(), &expected).is_err());
    }

    #[test]
    fn data_package_rejects_extra_executable() {
        let (expected, bytes) = theme_item(&[("bin/panel.py", b"#!/bin/sh\n")]);
        let temp = TempDir::new().unwrap();
        assert!(extract_validated(&bytes, temp.path(), &expected)
            .unwrap_err()
            .contains("不允许"));
    }

    #[test]
    fn rejects_case_insensitive_duplicates_and_bad_preview() {
        let (expected, bytes) = theme_item(&[("README.md", b"a"), ("readme.md", b"b")]);
        let temp = TempDir::new().unwrap();
        assert!(extract_validated(&bytes, temp.path(), &expected)
            .unwrap_err()
            .contains("重名"));
        let (expected, bytes) = theme_item(&[("preview.png", b"not a png")]);
        assert!(extract_validated(&bytes, temp.path(), &expected).is_err());
    }

    #[test]
    fn checks_manifest_identity_and_type() {
        let (mut expected, bytes) = theme_item(&[]);
        expected.version = "2.0.0".to_string();
        let temp = TempDir::new().unwrap();
        assert!(extract_validated(&bytes, temp.path(), &expected)
            .unwrap_err()
            .contains("版本"));
        let (mut expected, bytes) = theme_item(&[]);
        expected.kind = ResourceKind::Scene;
        assert!(extract_validated(&bytes, temp.path(), &expected)
            .unwrap_err()
            .contains("类型"));
    }

    #[test]
    fn driver_requires_executable_and_installs() {
        let bytes = zip_files(&[("plugin.toml", DRIVER.as_bytes())]);
        let expected = item(ResourceKind::Driver, "acme.sidecar", "1.0.0", &bytes);
        let temp = TempDir::new().unwrap();
        assert!(extract_validated(&bytes, temp.path(), &expected)
            .unwrap_err()
            .contains("不在包内"));

        let bytes = zip_files(&[
            ("plugin.toml", DRIVER.as_bytes()),
            ("bin/panel.py", b"#!/bin/sh\n"),
        ]);
        let expected = item(ResourceKind::Driver, "acme.sidecar", "1.0.0", &bytes);
        let staged = temp.path().join("staged");
        let manifest = extract_validated(&bytes, &staged, &expected).unwrap();
        assert_eq!(manifest.kind, gm_plugin::PluginKind::Driver);
        assert!(staged.join("bin/panel.py").is_file());

        let root = temp.path().join("plugins");
        install_staged(&staged, &root, "acme.sidecar").unwrap();
        assert!(root.join("acme.sidecar/plugin.toml").is_file());
        let found = installed(&root);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, ResourceKind::Driver);
    }

    #[test]
    fn install_replaces_old_version_and_bad_package_keeps_it() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("plugins");
        let (expected, bytes) = theme_item(&[]);
        let staged = temp.path().join("staged");
        extract_validated(&bytes, &staged, &expected).unwrap();
        install_staged(&staged, &root, "acme.synthwave").unwrap();
        assert!(root.join("acme.synthwave/plugin.toml").is_file());

        // A package that fails validation must not touch the installed copy.
        let (bad_expected, bad_bytes) = theme_item(&[("bin/evil.sh", b"#!/bin/sh\n")]);
        let bad_staged = temp.path().join("bad-staged");
        assert!(extract_validated(&bad_bytes, &bad_staged, &bad_expected).is_err());
        assert!(root.join("acme.synthwave/plugin.toml").is_file());

        // Install a replacement over the existing version; the update succeeds.
        let staged2 = temp.path().join("staged2");
        let (new_expected, new_bytes) = theme_item(&[("README.md", b"updated")]);
        extract_validated(&new_bytes, &staged2, &new_expected).unwrap();
        install_staged(&staged2, &root, "acme.synthwave").unwrap();
        assert!(root.join("acme.synthwave/README.md").is_file());
        assert!(installed(&root).len() == 1);
    }

    fn spawn_mock_market(package: Vec<u8>, item: &ResourceItem) -> String {
        use std::io::{Read as IoRead, Write as IoWrite};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let list_body = serde_json::to_vec(&serde_json::json!({
            "schemaVersion": 1,
            "items": [item],
        }))
        .unwrap();
        let detail_body = serde_json::to_vec(item).unwrap();
        let package = package.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut buffer = [0u8; 4096];
                let Ok(read) = stream.read(&mut buffer) else {
                    continue;
                };
                let request = String::from_utf8_lossy(&buffer[..read]);
                let path = request
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let not_found: &[u8] =
                    b"{\"error\":{\"code\":\"not_found\",\"message\":\"not found\"}}";
                let (status, content_type, body): (&str, &str, &[u8]) =
                    if path.contains("/download") {
                        ("200 OK", "application/zip", &package)
                    } else if path.starts_with("/v1/market/resources?") {
                        ("200 OK", "application/json", &list_body)
                    } else if path.contains("/resources/theme/acme.synthwave/1.0.0") {
                        ("200 OK", "application/json", &detail_body)
                    } else {
                        ("404 Not Found", "application/json", not_found)
                    };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body);
                let _ = stream.flush();
            }
        });
        format!("http://{addr}/v1/market")
    }

    fn insert_ready_job(
        community: &Community,
        item: &ResourceItem,
        root: &Path,
        bytes: &[u8],
    ) -> String {
        let package_path = root
            .join(STAGING_DIR)
            .join("tests")
            .join(format!("{}.zip", item.id));
        fs::create_dir_all(package_path.parent().unwrap()).unwrap();
        fs::write(&package_path, bytes).unwrap();
        let id = format!("test-{}", next_id());
        let view = DownloadJob {
            id: id.clone(),
            resource: item.reference(),
            name: item.name.clone(),
            status: JobStatus::Ready,
            downloaded: bytes.len() as u64,
            total: item.package_size,
            error: None,
        };
        community.jobs.lock().unwrap().insert(
            id.clone(),
            Job {
                view,
                item: item.clone(),
                package_path,
            },
        );
        id
    }

    #[test]
    fn driver_install_needs_confirmation_and_commits_only_once() {
        let bytes = zip_files(&[
            ("plugin.toml", DRIVER.as_bytes()),
            ("bin/panel.py", b"#!/bin/sh\n"),
        ]);
        let expected = item(ResourceKind::Driver, "acme.sidecar", "1.0.0", &bytes);
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("plugins");
        let community = Community::new();
        let job_id = insert_ready_job(&community, &expected, &root, &bytes);

        let error = community
            .install(&job_id, &root, false, |_, _, _| unreachable!())
            .unwrap_err();
        assert!(error.contains("确认"), "{error}");
        let error = community
            .install(&job_id, &root, true, |kind, staged, _| {
                assert_eq!(kind, ResourceKind::Driver);
                assert!(staged.join("plugin.toml").is_file());
                assert!(community
                    .install(&job_id, &root, true, |_, _, _| unreachable!())
                    .is_err());
                Err("模拟替换失败".into())
            })
            .unwrap_err();
        assert!(error.contains("替换失败"), "{error}");
        assert!(!root.join("acme.sidecar").exists());

        let result = community
            .install(&job_id, &root, true, |_, dir, id| {
                install_staged(dir, &root, id)
            })
            .unwrap();
        assert_eq!(result.installed.kind, ResourceKind::Driver);
        assert!(root.join("acme.sidecar/plugin.toml").is_file());
    }

    #[test]
    fn tampered_package_keeps_the_installed_version() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("plugins");
        let (expected, bytes) = theme_item(&[]);
        let staged = temp.path().join("staged");
        extract_validated(&bytes, &staged, &expected).unwrap();
        install_staged(&staged, &root, "acme.synthwave").unwrap();

        let community = Community::new();
        let job_id = insert_ready_job(&community, &expected, &root, &bytes);
        // Corrupt the staged package after it was downloaded.
        let package_path = root
            .join(STAGING_DIR)
            .join("tests")
            .join("acme.synthwave.zip");
        let mut tampered = bytes.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0xff;
        fs::write(&package_path, &tampered).unwrap();

        let error = community
            .install(&job_id, &root, false, |_, _, _| unreachable!())
            .unwrap_err();
        assert!(
            error.contains("SHA-256") || error.contains("大小"),
            "{error}"
        );
        assert!(root.join("acme.synthwave/plugin.toml").is_file());
        assert_eq!(community.job(&job_id).unwrap().status, JobStatus::Ready);
    }

    #[test]
    fn lists_downloads_verifies_and_installs_from_a_market() {
        let (expected, bytes) = theme_item(&[]);
        let base = Url::parse(&spawn_mock_market(bytes.clone(), &expected)).unwrap();

        let page = list(
            &base,
            Some(ResourceKind::Theme),
            None,
            None,
            Some("linux-x64"),
        )
        .unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "acme.synthwave");

        let detail = detail(
            &base,
            ResourceKind::Theme,
            "acme.synthwave",
            "1.0.0",
            Some("linux-x64"),
        )
        .unwrap();
        assert_eq!(detail.sha256, expected.sha256);

        let temp = TempDir::new().unwrap();
        let root = temp.path().join("plugins");
        let community = Community::new();
        let job = community.start_download(&base, &detail, &root).unwrap();
        // A repeated request reuses the same job instead of racing a second download.
        let duplicate = community.start_download(&base, &detail, &root).unwrap();
        assert_eq!(duplicate.id, job.id);

        let started = std::time::Instant::now();
        loop {
            let current = community.job(&job.id).unwrap();
            match current.status {
                JobStatus::Ready => break,
                JobStatus::Failed => panic!("download failed: {:?}", current.error),
                _ if started.elapsed() > Duration::from_secs(10) => panic!("download timed out"),
                _ => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        let result = community
            .install(&job.id, &root, false, |_, dir, id| {
                install_staged(dir, &root, id)
            })
            .unwrap();
        assert_eq!(result.installed.id, "acme.synthwave");
        assert_eq!(result.installed.kind, ResourceKind::Theme);
        assert!(!result.restart_required);
        assert!(root.join("acme.synthwave/plugin.toml").is_file());
        assert_eq!(community.job(&job.id).unwrap().status, JobStatus::Installed);
        assert_eq!(installed(&root).len(), 1);
    }

    #[test]
    #[ignore = "requires network access to the public market"]
    fn live_market_downloads_and_installs_a_windows_driver_package() {
        let base = market_base().unwrap();
        let detail = detail(
            &base,
            ResourceKind::Driver,
            "deepcool.spartacus",
            "1.1.0",
            Some("windows-x64"),
        )
        .unwrap();
        assert!(detail.compatible, "{:?}", detail.reason);

        let temp = TempDir::new().unwrap();
        let root = temp.path().join("plugins");
        let community = Community::new();
        let job = community.start_download(&base, &detail, &root).unwrap();
        let started = std::time::Instant::now();
        loop {
            let current = community.job(&job.id).unwrap();
            match current.status {
                JobStatus::Ready => break,
                JobStatus::Failed => panic!("download failed: {:?}", current.error),
                _ if started.elapsed() > Duration::from_secs(60) => panic!("download timed out"),
                _ => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        let result = community
            .install(&job.id, &root, true, |_, dir, id| {
                install_staged(dir, &root, id)
            })
            .unwrap();
        assert_eq!(result.installed.id, "deepcool.spartacus");
        assert_eq!(result.installed.version, "1.1.0");
        assert!(root
            .join("deepcool.spartacus/bin/deepcool-spartacus.exe")
            .is_file());
        let manifest =
            gm_plugin::load_manifest(&root.join("deepcool.spartacus/plugin.toml")).unwrap();
        assert_eq!(manifest.kind, gm_plugin::PluginKind::Driver);
        assert_eq!(
            manifest.driver.unwrap().executable.to_string_lossy(),
            "bin/deepcool-spartacus.exe"
        );
    }

    #[test]
    fn marketplace_url_validation_and_query() {
        let base = Url::parse("https://g-master.teacross.cc/v1/market").unwrap();
        let url = endpoint(&base, &["resources", "acme.x", "1.0.0"]).unwrap();
        assert_eq!(url.path(), "/v1/market/resources/acme.x/1.0.0");
        let url = endpoint(&base, &["previews", "abc"]).unwrap();
        assert_eq!(url.path(), "/v1/market/previews/abc");
    }
}
