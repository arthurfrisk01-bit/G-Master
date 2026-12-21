use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use crate::archive::{process_upload, ParsedPackage, MAX_PACKAGE_BYTES};
use crate::auth::{
    authenticate, generate_publisher_token, require_admin, token_hash, token_prefix, Caller,
};
use crate::config::Config;
use crate::error::ApiError;
use crate::model::{
    valid_platforms, Kind, Publisher, Release, State as MarketState, Submission,
    SubmissionStatus, API_VERSION,
    KINDS, PLATFORMS, STATE_SCHEMA_VERSION,
};
use crate::store::Market;
use crate::util::{
    iso_from_ms, now_ms, validate_optional_text, validate_source_url, validate_text,
};
use crate::web;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub market: Arc<Market>,
}

impl AppState {
    pub fn new(config: Config) -> Result<Self, String> {
        let market = Market::open(config.data_dir.clone())?;
        Ok(Self {
            config: Arc::new(config),
            market: Arc::new(market),
        })
    }
}

pub fn router(state: AppState) -> Router {
    // 市场 API 统一挂在 /v1/market 下；同一域名下的其他服务以后可以加在
    // /v1/<name>，静态市场页面则在 /market。
    let market_api = Router::new()
        .route("/health", get(health))
        .route("/meta", get(meta))
        .route("/resources", get(list_resources))
        .route("/resources/{kind}/{id}", get(get_latest))
        .route("/resources/{kind}/{id}/versions", get(list_versions))
        .route("/resources/{kind}/{id}/{version}", get(get_version))
        .route("/resources/{kind}/{id}/{version}/download", get(download))
        .route("/previews/{key}", get(preview))
        .route("/submissions", get(list_submissions).post(submit))
        .route("/submissions/{id}", get(get_submission))
        .route("/submissions/{id}/withdraw", post(withdraw_submission))
        .route(
            "/admin/publishers",
            get(list_publishers).post(create_publisher),
        )
        .route(
            "/admin/publishers/{id}/disable",
            post(disable_publisher),
        )
        .route("/admin/publishers/{id}/enable", post(enable_publisher))
        .route(
            "/admin/submissions/{id}/approve",
            post(approve_submission),
        )
        .route(
            "/admin/submissions/{id}/reject",
            post(reject_submission),
        )
        .route(
            "/admin/submissions/{id}/package",
            get(admin_submission_package),
        )
        .route(
            "/admin/submissions/{id}/preview",
            get(admin_submission_preview),
        )
        .route(
            "/admin/releases/{kind}/{id}/{version}/yank",
            post(yank_release),
        )
        .route(
            "/admin/releases/{kind}/{id}/{version}/unyank",
            post(unyank_release),
        )
        .fallback(api_not_found)
        .layer(DefaultBodyLimit::max(MAX_PACKAGE_BYTES))
        .with_state(state);

    Router::new()
        .route("/", get(root_redirect))
        .route("/market", get(web::index))
        .route("/market/", get(web::index))
        .route("/market/submit", get(web::index))
        .route("/market/admin", get(web::index))
        .route("/market/app.js", get(web::app_js))
        .route("/market/styles.css", get(web::styles_css))
        .route("/market/favicon.svg", get(web::favicon_svg))
        .route("/robots.txt", get(web::robots_txt))
        .nest("/v1/market", market_api)
        .fallback(fallback)
}

async fn root_redirect() -> Redirect {
    Redirect::to("/market")
}

async fn api_not_found() -> Response {
    ApiError::not_found("接口不存在").into_response()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HealthResponse {
    ok: bool,
    service: &'static str,
    version: &'static str,
    api_version: u32,
    time: String,
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        ok: true,
        service: "gm-market",
        version: env!("CARGO_PKG_VERSION"),
        api_version: API_VERSION,
        time: iso_from_ms(now_ms()),
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MetaResponse {
    schema_version: u32,
    api_version: u32,
    kinds: [&'static str; 3],
    platforms: [&'static str; 7],
    max_package_bytes: usize,
}

async fn meta() -> Json<MetaResponse> {
    Json(MetaResponse {
        schema_version: STATE_SCHEMA_VERSION,
        api_version: API_VERSION,
        kinds: KINDS,
        platforms: PLATFORMS,
        max_package_bytes: MAX_PACKAGE_BYTES,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResourceQuery {
    kind: Option<String>,
    q: Option<String>,
    cursor: Option<String>,
    limit: Option<u32>,
    platform: Option<String>,
    api_version: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CompatQuery {
    platform: Option<String>,
    api_version: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ResourceItem {
    id: String,
    version: String,
    kind: Kind,
    name: String,
    publisher: String,
    description: String,
    api_version: u32,
    platforms: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    preview_key: Option<String>,
    package_size: u64,
    sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    license: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    changelog: Option<String>,
    published_at: String,
    compatible: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ResourceList {
    schema_version: u32,
    items: Vec<ResourceItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_cursor: Option<String>,
}

fn resource_item(
    state: &MarketState,
    release: &Release,
    platform: Option<&str>,
    api_version: Option<u32>,
) -> ResourceItem {
    let (compatible, reason) = compatibility(release, platform, api_version);
    ResourceItem {
        id: release.plugin_id.clone(),
        version: release.version.clone(),
        kind: release.kind,
        name: release.name.clone(),
        publisher: state.publisher_name(release.publisher_id).to_string(),
        description: release.description.clone(),
        api_version: release.api_version,
        platforms: release.platforms.clone(),
        preview_key: release.preview_key.clone(),
        package_size: release.package_size,
        sha256: release.sha256.clone(),
        source_url: release.source_url.clone(),
        license: release.license.clone(),
        changelog: release.changelog.clone(),
        published_at: iso_from_ms(release.published_at_ms),
        compatible,
        reason,
    }
}

fn compatibility(
    release: &Release,
    platform: Option<&str>,
    api_version: Option<u32>,
) -> (bool, Option<String>) {
    let mut reasons = Vec::new();
    if let Some(client_api) = api_version {
        if client_api != release.api_version {
            reasons.push(format!(
                "需要客户端 API 版本 {}，当前为 {}",
                release.api_version, client_api
            ));
        }
    }
    if let Some(platform) = platform {
        if !release
            .platforms
            .iter()
            .any(|value| value == "any" || value == platform)
        {
            reasons.push(format!("仅支持 {}", release.platforms.join("、")));
        }
    }
    if reasons.is_empty() {
        (true, None)
    } else {
        (false, Some(reasons.join("；")))
    }
}

fn parse_kind(value: &str) -> Result<Kind, ApiError> {
    Kind::parse(value).ok_or_else(|| ApiError::bad_request(format!("未知资源类型：{value}")))
}

fn validate_platform_param(platform: Option<&str>) -> Result<Option<&str>, ApiError> {
    match platform {
        None => Ok(None),
        Some("") => Ok(None),
        Some(value) if PLATFORMS.contains(&value) => Ok(Some(value)),
        Some(value) => Err(ApiError::bad_request(format!("未知平台：{value}"))),
    }
}

fn parse_limit(limit: Option<u32>, default: u32, max: u32) -> Result<usize, ApiError> {
    let limit = limit.unwrap_or(default);
    if limit == 0 || limit > max {
        return Err(ApiError::bad_request(format!(
            "limit 必须在 1 到 {max} 之间"
        )));
    }
    Ok(limit as usize)
}

struct ResourceCursor {
    published_at_ms: i64,
    kind: Kind,
    plugin_id: String,
}

fn encode_resource_cursor(release: &Release) -> String {
    URL_SAFE_NO_PAD.encode(format!(
        "{}|{}|{}",
        release.published_at_ms,
        release.kind.as_str(),
        release.plugin_id
    ))
}

fn decode_resource_cursor(raw: &str) -> Result<ResourceCursor, ApiError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(raw)
        .map_err(|_| ApiError::bad_request("无效的 cursor"))?;
    let text = String::from_utf8(bytes).map_err(|_| ApiError::bad_request("无效的 cursor"))?;
    let mut parts = text.splitn(3, '|');
    let published_at_ms = parts
        .next()
        .and_then(|value| value.parse::<i64>().ok())
        .ok_or_else(|| ApiError::bad_request("无效的 cursor"))?;
    let kind = parts
        .next()
        .and_then(Kind::parse)
        .ok_or_else(|| ApiError::bad_request("无效的 cursor"))?;
    let plugin_id = parts
        .next()
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| ApiError::bad_request("无效的 cursor"))?;
    Ok(ResourceCursor {
        published_at_ms,
        kind,
        plugin_id,
    })
}

fn release_is_after_cursor(release: &Release, cursor: &ResourceCursor) -> bool {
    release.published_at_ms < cursor.published_at_ms
        || (release.published_at_ms == cursor.published_at_ms
            && (release.kind.as_str() > cursor.kind.as_str()
                || (release.kind.as_str() == cursor.kind.as_str()
                    && release.plugin_id > cursor.plugin_id)))
}

async fn list_resources(
    State(state): State<AppState>,
    Query(query): Query<ResourceQuery>,
) -> Result<Json<ResourceList>, ApiError> {
    let kind = match query.kind.as_deref().filter(|value| !value.is_empty()) {
        Some(value) => Some(parse_kind(value)?),
        None => None,
    };
    let platform = validate_platform_param(query.platform.as_deref())?;
    let cursor = match query.cursor.as_deref().filter(|value| !value.is_empty()) {
        Some(value) => Some(decode_resource_cursor(value)?),
        None => None,
    };
    let limit = parse_limit(query.limit, 24, 100)?;
    let search = match query.q.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => {
            if value.chars().count() > 100 {
                return Err(ApiError::bad_request("q 最多 100 个字符"));
            }
            Some(value.to_lowercase())
        }
        None => None,
    };

    let snapshot = state.market.snapshot();
    let mut releases = snapshot.latest_releases();
    releases.retain(|release| kind.is_none_or(|kind| release.kind == kind));
    if let Some(search) = &search {
        releases.retain(|release| {
            let publisher = snapshot.publisher_name(release.publisher_id).to_lowercase();
            release.plugin_id.to_lowercase().contains(search)
                || release.name.to_lowercase().contains(search)
                || release.description.to_lowercase().contains(search)
                || publisher.contains(search)
        });
    }
    releases.sort_by(|a, b| {
        b.published_at_ms
            .cmp(&a.published_at_ms)
            .then_with(|| a.kind.as_str().cmp(b.kind.as_str()))
            .then_with(|| a.plugin_id.cmp(&b.plugin_id))
    });
    if let Some(cursor) = &cursor {
        releases.retain(|release| release_is_after_cursor(release, cursor));
    }
    let has_more = releases.len() > limit;
    let page: Vec<&Release> = releases.into_iter().take(limit).collect();
    let next_cursor = if has_more {
        page.last().map(|release| encode_resource_cursor(release))
    } else {
        None
    };
    let items = page
        .into_iter()
        .map(|release| resource_item(&snapshot, release, platform, query.api_version))
        .collect();
    Ok(Json(ResourceList {
        schema_version: STATE_SCHEMA_VERSION,
        items,
        next_cursor,
    }))
}

async fn get_latest(
    State(state): State<AppState>,
    Path((kind, id)): Path<(String, String)>,
    Query(query): Query<CompatQuery>,
) -> Result<Json<ResourceItem>, ApiError> {
    let kind = parse_kind(&kind)?;
    let platform = validate_platform_param(query.platform.as_deref())?;
    let snapshot = state.market.snapshot();
    let release = snapshot
        .latest_release(kind, &id)
        .ok_or_else(|| ApiError::not_found("资源不存在"))?;
    Ok(Json(resource_item(
        &snapshot,
        release,
        platform,
        query.api_version,
    )))
}

async fn list_versions(
    State(state): State<AppState>,
    Path((kind, id)): Path<(String, String)>,
    Query(query): Query<CompatQuery>,
) -> Result<Json<ResourceList>, ApiError> {
    let kind = parse_kind(&kind)?;
    let platform = validate_platform_param(query.platform.as_deref())?;
    let snapshot = state.market.snapshot();
    let versions = snapshot.release_versions(kind, &id);
    if versions.is_empty() {
        return Err(ApiError::not_found("资源不存在"));
    }
    let items = versions
        .into_iter()
        .map(|release| resource_item(&snapshot, release, platform, query.api_version))
        .collect();
    Ok(Json(ResourceList {
        schema_version: STATE_SCHEMA_VERSION,
        items,
        next_cursor: None,
    }))
}

async fn get_version(
    State(state): State<AppState>,
    Path((kind, id, version)): Path<(String, String, String)>,
    Query(query): Query<CompatQuery>,
) -> Result<Json<ResourceItem>, ApiError> {
    let kind = parse_kind(&kind)?;
    let platform = validate_platform_param(query.platform.as_deref())?;
    let snapshot = state.market.snapshot();
    let release = snapshot
        .release(kind, &id, &version)
        .filter(|release| !release.yanked)
        .ok_or_else(|| ApiError::not_found("资源版本不存在"))?;
    Ok(Json(resource_item(
        &snapshot,
        release,
        platform,
        query.api_version,
    )))
}

async fn download(
    State(state): State<AppState>,
    Path((kind, id, version)): Path<(String, String, String)>,
) -> Result<Response, ApiError> {
    let kind = parse_kind(&kind)?;
    let snapshot = state.market.snapshot();
    let release = snapshot
        .release(kind, &id, &version)
        .filter(|release| !release.yanked)
        .ok_or_else(|| ApiError::not_found("资源版本不存在"))?;
    let path = state.market.package_path(&release.sha256);
    let file = tokio::fs::File::open(&path)
        .await
        .map_err(|error| ApiError::internal(format!("打开包 {} 失败: {error}", path.display())))?;
    let stream = ReaderStream::new(file);
    let body = Body::from_stream(stream);
    let mut response = Response::new(body);
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    headers.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&release.package_size.to_string())
            .map_err(|_| ApiError::internal("无效的包大小"))?,
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!(
            "attachment; filename=\"{}-{}.zip\"",
            release.plugin_id, release.version
        ))
        .map_err(|_| ApiError::internal("无效的下载文件名"))?,
    );
    headers.insert(
        header::ETAG,
        HeaderValue::from_str(&format!("\"{}\"", release.sha256))
            .map_err(|_| ApiError::internal("无效的 ETag"))?,
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=31536000, immutable"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    Ok(response)
}

async fn preview(
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> Result<Response, ApiError> {
    if key.len() != 64 || !key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(ApiError::not_found("预览图不存在"));
    }
    let snapshot = state.market.snapshot();
    let kind = snapshot
        .releases
        .iter()
        .filter(|release| !release.yanked)
        .find(|release| release.preview_key.as_deref() == Some(key.as_str()))
        .and_then(|release| release.preview_kind.clone())
        .ok_or_else(|| ApiError::not_found("预览图不存在"))?;
    let path = state.market.preview_path(&key);
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|error| ApiError::internal(format!("读取预览图 {} 失败: {error}", path.display())))?;
    image_response(bytes, &kind, "public, max-age=31536000, immutable")
}

fn image_content_type(kind: &str) -> Option<&'static str> {
    match kind {
        "png" => Some("image/png"),
        "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

fn image_response(bytes: Vec<u8>, kind: &str, cache_control: &'static str) -> Result<Response, ApiError> {
    let content_type = image_content_type(kind).ok_or_else(|| ApiError::internal("未知图片类型"))?;
    let mut response = Response::new(Body::from(bytes));
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(cache_control),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    Ok(response)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubmitQuery {
    platforms: Option<String>,
    source_url: Option<String>,
    license: Option<String>,
    changelog: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SubmissionCreated {
    id: String,
    status: SubmissionStatus,
    kind: Kind,
    plugin_id: String,
    version: String,
    name: String,
    sha256: String,
    package_size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    preview_key: Option<String>,
}

async fn submit(
    State(state): State<AppState>,
    Query(query): Query<SubmitQuery>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(StatusCode, Json<SubmissionCreated>), ApiError> {
    let publisher = match authenticate(&state.market, &state.config.admin_token_hash, &headers)? {
        Caller::Publisher(publisher) => publisher,
        Caller::Admin => return Err(ApiError::forbidden("投稿请使用发布者令牌")),
    };
    if body.len() > MAX_PACKAGE_BYTES {
        return Err(ApiError::too_large("包体超过大小上限"));
    }
    let market = state.market.clone();
    let result = tokio::task::spawn_blocking(move || {
        submit_sync(&market, publisher, query, body.as_ref())
    })
    .await
    .map_err(ApiError::internal)??;
    Ok((StatusCode::CREATED, Json(result)))
}

fn submit_sync(
    market: &Market,
    publisher: Publisher,
    query: SubmitQuery,
    body: &[u8],
) -> Result<SubmissionCreated, ApiError> {
    let parsed = process_upload(body).map_err(ApiError::invalid)?;
    let ParsedPackage {
        kind,
        plugin_id,
        version,
        name,
        description,
        api_version,
        package,
        preview,
    } = parsed;

    let platforms = resolve_platforms(kind, query.platforms.as_deref())?;
    let source_url = match query.source_url.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        Some(value) => Some(validate_source_url(value).map_err(ApiError::invalid)?),
        None => None,
    };
    let license = validate_optional_text("许可证", query.license.as_deref(), 64, false)
        .map_err(ApiError::invalid)?;
    let changelog = validate_optional_text("更新日志", query.changelog.as_deref(), 500, true)
        .map_err(ApiError::invalid)?;

    // 在这里之后才碰文件与状态：cleanup_if_unreferenced 持有同一把锁。
    let _mutation = market.lock_mutation();
    let snapshot = market.snapshot();
    if snapshot.id_used_by_other_kind(kind, &plugin_id) {
        return Err(ApiError::conflict(
            "该插件 id 已被用于其他资源类型；同一个 id 只能属于一种资源类型",
        ));
    }
    if let Some(existing) = snapshot.blocking_submission(kind, &plugin_id, &version) {
        let message = if existing.status == SubmissionStatus::Approved {
            "该版本已经发布，不能覆盖"
        } else {
            "该版本已在待审核队列中"
        };
        return Err(ApiError::conflict(format!("{message}（投稿 {}）", existing.id)));
    }

    let (sha256, package_size) = market.store_package(&package)?;
    let (preview_key, preview_kind) = match preview {
        Some(preview) => (
            Some(market.store_preview(&preview.bytes)?),
            Some(preview.kind.to_string()),
        ),
        None => (None, None),
    };

    let submission_id = Uuid::new_v4().to_string();
    let submitted_at_ms = now_ms();
    let submission = Submission {
        id: submission_id.clone(),
        publisher_id: publisher.id,
        kind,
        plugin_id: plugin_id.clone(),
        version: version.clone(),
        name: name.clone(),
        description,
        api_version,
        platforms,
        source_url,
        license,
        changelog,
        sha256: sha256.clone(),
        package_size,
        preview_key: preview_key.clone(),
        preview_kind,
        status: SubmissionStatus::Pending,
        status_note: None,
        submitted_at_ms,
        reviewed_at_ms: None,
    };

    let result = market.update(|state| {
        if state.id_used_by_other_kind(kind, &plugin_id) {
            return Err(ApiError::conflict(
                "该插件 id 已被用于其他资源类型；同一个 id 只能属于一种资源类型",
            ));
        }
        if let Some(existing) = state.blocking_submission(kind, &plugin_id, &version) {
            return Err(ApiError::conflict(format!(
                "该版本已在待审核队列或已发布（投稿 {}）",
                existing.id
            )));
        }
        state.submissions.push(submission.clone());
        Ok(())
    });

    if let Err(error) = result {
        // 先释放串行化锁，再走 cleanup（cleanup 自己会重新加锁并按状态复查）。
        drop(_mutation);
        market.cleanup_if_unreferenced(&sha256, preview_key.as_deref());
        return Err(error);
    }
    drop(_mutation);

    Ok(SubmissionCreated {
        id: submission_id,
        status: SubmissionStatus::Pending,
        kind,
        plugin_id,
        version,
        name,
        sha256,
        package_size,
        preview_key,
    })
}

fn resolve_platforms(kind: Kind, raw: Option<&str>) -> Result<Vec<String>, ApiError> {
    let mut platforms: Vec<String> = Vec::new();
    if let Some(raw) = raw {
        for value in raw.split(',').map(str::trim).filter(|value| !value.is_empty()) {
            if !PLATFORMS.contains(&value) {
                return Err(ApiError::invalid(format!("未知平台：{value}")));
            }
            if !platforms.iter().any(|existing| existing == value) {
                platforms.push(value.to_string());
            }
        }
    }
    if platforms.is_empty() {
        if kind == Kind::Driver {
            return Err(ApiError::invalid(
                "驱动插件必须声明至少一个具体平台（如 windows-x64）",
            ));
        }
        platforms.push("any".to_string());
    }
    if platforms.iter().any(|value| value == "any") {
        if kind == Kind::Driver {
            return Err(ApiError::invalid("驱动插件不能声明平台 any"));
        }
        if platforms.len() > 1 {
            return Err(ApiError::invalid("平台 any 不能与其他平台同时声明"));
        }
    }
    if !valid_platforms(&platforms) {
        return Err(ApiError::invalid("平台列表无效"));
    }
    Ok(platforms)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubmissionListQuery {
    status: Option<String>,
    cursor: Option<String>,
    limit: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SubmissionItem {
    id: String,
    status: SubmissionStatus,
    kind: Kind,
    plugin_id: String,
    version: String,
    name: String,
    description: String,
    publisher: String,
    api_version: u32,
    platforms: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    license: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    changelog: Option<String>,
    sha256: String,
    package_size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    preview_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status_note: Option<String>,
    submitted_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reviewed_at: Option<String>,
}

fn submission_item(state: &MarketState, submission: &Submission) -> SubmissionItem {
    SubmissionItem {
        id: submission.id.clone(),
        status: submission.status,
        kind: submission.kind,
        plugin_id: submission.plugin_id.clone(),
        version: submission.version.clone(),
        name: submission.name.clone(),
        description: submission.description.clone(),
        publisher: state.publisher_name(submission.publisher_id).to_string(),
        api_version: submission.api_version,
        platforms: submission.platforms.clone(),
        source_url: submission.source_url.clone(),
        license: submission.license.clone(),
        changelog: submission.changelog.clone(),
        sha256: submission.sha256.clone(),
        package_size: submission.package_size,
        preview_key: submission.preview_key.clone(),
        status_note: submission.status_note.clone(),
        submitted_at: iso_from_ms(submission.submitted_at_ms),
        reviewed_at: submission.reviewed_at_ms.map(iso_from_ms),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SubmissionList {
    schema_version: u32,
    items: Vec<SubmissionItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_cursor: Option<String>,
}

struct SubmissionCursor {
    submitted_at_ms: i64,
    id: String,
}

fn encode_submission_cursor(submission: &Submission) -> String {
    URL_SAFE_NO_PAD.encode(format!("{}|{}", submission.submitted_at_ms, submission.id))
}

fn decode_submission_cursor(raw: &str) -> Result<SubmissionCursor, ApiError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(raw)
        .map_err(|_| ApiError::bad_request("无效的 cursor"))?;
    let text = String::from_utf8(bytes).map_err(|_| ApiError::bad_request("无效的 cursor"))?;
    let (submitted_at_ms, id) = text
        .split_once('|')
        .ok_or_else(|| ApiError::bad_request("无效的 cursor"))?;
    let submitted_at_ms = submitted_at_ms
        .parse::<i64>()
        .map_err(|_| ApiError::bad_request("无效的 cursor"))?;
    if id.is_empty() {
        return Err(ApiError::bad_request("无效的 cursor"));
    }
    Ok(SubmissionCursor {
        submitted_at_ms,
        id: id.to_string(),
    })
}

async fn list_submissions(
    State(state): State<AppState>,
    Query(query): Query<SubmissionListQuery>,
    headers: HeaderMap,
) -> Result<Json<SubmissionList>, ApiError> {
    let caller = authenticate(&state.market, &state.config.admin_token_hash, &headers)?;
    let status = match query.status.as_deref().filter(|value| !value.is_empty()) {
        Some(value) => Some(
            SubmissionStatus::parse(value)
                .ok_or_else(|| ApiError::bad_request(format!("未知状态：{value}")))?,
        ),
        None => None,
    };
    let cursor = match query.cursor.as_deref().filter(|value| !value.is_empty()) {
        Some(value) => Some(decode_submission_cursor(value)?),
        None => None,
    };
    let limit = parse_limit(query.limit, 50, 200)?;
    let snapshot = state.market.snapshot();
    let mut submissions: Vec<&Submission> = snapshot
        .submissions
        .iter()
        .filter(|submission| match &caller {
            Caller::Admin => true,
            Caller::Publisher(publisher) => submission.publisher_id == publisher.id,
        })
        .filter(|submission| status.is_none_or(|status| submission.status == status))
        .collect();
    submissions.sort_by(|a, b| {
        b.submitted_at_ms
            .cmp(&a.submitted_at_ms)
            .then_with(|| a.id.cmp(&b.id))
    });
    if let Some(cursor) = &cursor {
        submissions.retain(|submission| {
            submission.submitted_at_ms < cursor.submitted_at_ms
                || (submission.submitted_at_ms == cursor.submitted_at_ms
                    && submission.id > cursor.id)
        });
    }
    let has_more = submissions.len() > limit;
    let page: Vec<&Submission> = submissions.into_iter().take(limit).collect();
    let next_cursor = if has_more {
        page.last().map(|submission| encode_submission_cursor(submission))
    } else {
        None
    };
    let items = page
        .into_iter()
        .map(|submission| submission_item(&snapshot, submission))
        .collect();
    Ok(Json(SubmissionList {
        schema_version: STATE_SCHEMA_VERSION,
        items,
        next_cursor,
    }))
}

async fn get_submission(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<SubmissionItem>, ApiError> {
    let caller = authenticate(&state.market, &state.config.admin_token_hash, &headers)?;
    let snapshot = state.market.snapshot();
    let submission = snapshot
        .submission(&id)
        .ok_or_else(|| ApiError::not_found("投稿不存在"))?;
    if let Caller::Publisher(publisher) = caller {
        if submission.publisher_id != publisher.id {
            return Err(ApiError::not_found("投稿不存在"));
        }
    }
    Ok(Json(submission_item(&snapshot, submission)))
}

async fn withdraw_submission(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<SubmissionItem>, ApiError> {
    let publisher = match authenticate(&state.market, &state.config.admin_token_hash, &headers)? {
        Caller::Publisher(publisher) => publisher,
        Caller::Admin => return Err(ApiError::forbidden("撤回投稿请使用发布者令牌")),
    };
    let (sha256, preview_key) = state.market.update(|state| {
        let submission = state
            .submissions
            .iter_mut()
            .find(|submission| submission.id == id && submission.publisher_id == publisher.id)
            .ok_or_else(|| ApiError::not_found("投稿不存在"))?;
        if submission.status != SubmissionStatus::Pending {
            return Err(ApiError::conflict("只有待审核的投稿可以撤回"));
        }
        submission.status = SubmissionStatus::Withdrawn;
        submission.status_note = Some("发布者已撤回".to_string());
        Ok((submission.sha256.clone(), submission.preview_key.clone()))
    })?;
    state
        .market
        .cleanup_if_unreferenced(&sha256, preview_key.as_deref());
    let snapshot = state.market.snapshot();
    let submission = snapshot
        .submission(&id)
        .ok_or_else(|| ApiError::internal("投稿状态丢失"))?;
    Ok(Json(submission_item(&snapshot, submission)))
}

#[derive(Deserialize)]
struct CreatePublisherRequest {
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CreatePublisherResponse {
    id: u64,
    name: String,
    token: String,
    token_prefix: String,
    created_at: String,
}

async fn create_publisher(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<CreatePublisherRequest>,
) -> Result<(StatusCode, Json<CreatePublisherResponse>), ApiError> {
    require_admin(&state.config.admin_token_hash, &headers)?;
    let name = validate_text("发布者名称", &request.name, 80, false).map_err(ApiError::invalid)?;
    if name.is_empty() {
        return Err(ApiError::invalid("发布者名称不能为空"));
    }
    let token = generate_publisher_token();
    let hash = token_hash(&token);
    let prefix = token_prefix(&token);
    let created_at_ms = now_ms();
    let publisher = state.market.update(|state| {
        if state
            .publishers
            .iter()
            .any(|publisher| publisher.name.eq_ignore_ascii_case(&name))
        {
            return Err(ApiError::conflict("同名发布者已存在"));
        }
        let id = state.next_publisher_id;
        state.next_publisher_id += 1;
        let publisher = Publisher {
            id,
            name: name.clone(),
            token_hash: hash.clone(),
            token_prefix: prefix.clone(),
            disabled: false,
            created_at_ms,
        };
        state.publishers.push(publisher.clone());
        Ok(publisher)
    })?;
    Ok((
        StatusCode::CREATED,
        Json(CreatePublisherResponse {
            id: publisher.id,
            name: publisher.name,
            token,
            token_prefix: publisher.token_prefix,
            created_at: iso_from_ms(publisher.created_at_ms),
        }),
    ))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PublisherItem {
    id: u64,
    name: String,
    token_prefix: String,
    disabled: bool,
    created_at: String,
}

impl PublisherItem {
    fn from_publisher(publisher: &Publisher) -> Self {
        Self {
            id: publisher.id,
            name: publisher.name.clone(),
            token_prefix: publisher.token_prefix.clone(),
            disabled: publisher.disabled,
            created_at: iso_from_ms(publisher.created_at_ms),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PublisherList {
    schema_version: u32,
    items: Vec<PublisherItem>,
}

async fn list_publishers(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<PublisherList>, ApiError> {
    require_admin(&state.config.admin_token_hash, &headers)?;
    let snapshot = state.market.snapshot();
    let mut publishers: Vec<&Publisher> = snapshot.publishers.iter().collect();
    publishers.sort_by_key(|publisher| publisher.id);
    Ok(Json(PublisherList {
        schema_version: STATE_SCHEMA_VERSION,
        items: publishers
            .into_iter()
            .map(PublisherItem::from_publisher)
            .collect(),
    }))
}

async fn disable_publisher(
    State(state): State<AppState>,
    Path(id): Path<u64>,
    headers: HeaderMap,
) -> Result<Json<PublisherItem>, ApiError> {
    set_publisher_disabled(&state, &headers, id, true).await
}

async fn enable_publisher(
    State(state): State<AppState>,
    Path(id): Path<u64>,
    headers: HeaderMap,
) -> Result<Json<PublisherItem>, ApiError> {
    set_publisher_disabled(&state, &headers, id, false).await
}

async fn set_publisher_disabled(
    state: &AppState,
    headers: &HeaderMap,
    id: u64,
    disabled: bool,
) -> Result<Json<PublisherItem>, ApiError> {
    require_admin(&state.config.admin_token_hash, headers)?;
    let publisher = state.market.update(|state| {
        let publisher = state
            .publishers
            .iter_mut()
            .find(|publisher| publisher.id == id)
            .ok_or_else(|| ApiError::not_found("发布者不存在"))?;
        publisher.disabled = disabled;
        Ok(publisher.clone())
    })?;
    Ok(Json(PublisherItem::from_publisher(&publisher)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApproveRequest {
    #[serde(default)]
    note: Option<String>,
}

async fn approve_submission(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(request): Json<ApproveRequest>,
) -> Result<Json<ResourceItem>, ApiError> {
    require_admin(&state.config.admin_token_hash, &headers)?;
    let note = validate_optional_text("审核备注", request.note.as_deref(), 1000, true)
        .map_err(ApiError::invalid)?;
    let market = state.market.clone();
    let release = state.market.update(move |state| {
        let submission = state
            .submission(&id)
            .ok_or_else(|| ApiError::not_found("投稿不存在"))?
            .clone();
        if submission.status != SubmissionStatus::Pending {
            return Err(ApiError::conflict("投稿不是待审核状态"));
        }
        if state
            .release(submission.kind, &submission.plugin_id, &submission.version)
            .is_some()
        {
            return Err(ApiError::conflict("该版本已有发布记录"));
        }
        if state.id_used_by_other_kind(submission.kind, &submission.plugin_id) {
            return Err(ApiError::conflict(
                "该插件 id 已被用于其他资源类型；同一个 id 只能属于一种资源类型",
            ));
        }
        if !market.package_path(&submission.sha256).is_file() {
            return Err(ApiError::internal("待审核包文件缺失"));
        }
        if let Some(preview_key) = submission.preview_key.as_deref() {
            if !market.preview_path(preview_key).is_file() {
                return Err(ApiError::internal("待审核预览图文件缺失"));
            }
        }
        let now = now_ms();
        let release = Release {
            kind: submission.kind,
            plugin_id: submission.plugin_id.clone(),
            version: submission.version.clone(),
            submission_id: submission.id.clone(),
            publisher_id: submission.publisher_id,
            name: submission.name.clone(),
            description: submission.description.clone(),
            api_version: submission.api_version,
            platforms: submission.platforms.clone(),
            source_url: submission.source_url.clone(),
            license: submission.license.clone(),
            changelog: submission.changelog.clone(),
            sha256: submission.sha256.clone(),
            package_size: submission.package_size,
            preview_key: submission.preview_key.clone(),
            preview_kind: submission.preview_kind.clone(),
            published_at_ms: now,
            yanked: false,
            yanked_reason: None,
        };
        let submission_mut = state
            .submissions
            .iter_mut()
            .find(|value| value.id == id)
            .expect("submission exists");
        submission_mut.status = SubmissionStatus::Approved;
        submission_mut.status_note = note;
        submission_mut.reviewed_at_ms = Some(now);
        state.releases.push(release.clone());
        Ok(release)
    })?;
    let snapshot = state.market.snapshot();
    let release = snapshot
        .release(release.kind, &release.plugin_id, &release.version)
        .ok_or_else(|| ApiError::internal("发布记录丢失"))?;
    Ok(Json(resource_item(&snapshot, release, None, None)))
}

#[derive(Deserialize)]
struct RejectRequest {
    reason: String,
}

async fn reject_submission(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(request): Json<RejectRequest>,
) -> Result<Json<SubmissionItem>, ApiError> {
    require_admin(&state.config.admin_token_hash, &headers)?;
    let reason = validate_text("拒绝原因", &request.reason, 1000, true).map_err(ApiError::invalid)?;
    if reason.is_empty() {
        return Err(ApiError::invalid("拒绝原因不能为空"));
    }
    let (sha256, preview_key) = state.market.update(|state| {
        let submission = state
            .submissions
            .iter_mut()
            .find(|submission| submission.id == id)
            .ok_or_else(|| ApiError::not_found("投稿不存在"))?;
        if submission.status != SubmissionStatus::Pending {
            return Err(ApiError::conflict("投稿不是待审核状态"));
        }
        submission.status = SubmissionStatus::Rejected;
        submission.status_note = Some(reason);
        submission.reviewed_at_ms = Some(now_ms());
        Ok((submission.sha256.clone(), submission.preview_key.clone()))
    })?;
    state
        .market
        .cleanup_if_unreferenced(&sha256, preview_key.as_deref());
    let snapshot = state.market.snapshot();
    let submission = snapshot
        .submission(&id)
        .ok_or_else(|| ApiError::internal("投稿状态丢失"))?;
    Ok(Json(submission_item(&snapshot, submission)))
}

async fn admin_submission_package(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    require_admin(&state.config.admin_token_hash, &headers)?;
    let snapshot = state.market.snapshot();
    let submission = snapshot
        .submission(&id)
        .ok_or_else(|| ApiError::not_found("投稿不存在"))?;
    let path = state.market.package_path(&submission.sha256);
    let file = tokio::fs::File::open(&path)
        .await
        .map_err(|error| ApiError::internal(format!("打开包 {} 失败: {error}", path.display())))?;
    let stream = ReaderStream::new(file);
    let mut response = Response::new(Body::from_stream(stream));
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    headers.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&submission.package_size.to_string())
            .map_err(|_| ApiError::internal("无效的包大小"))?,
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!(
            "attachment; filename=\"{}-{}.zip\"",
            submission.plugin_id, submission.version
        ))
        .map_err(|_| ApiError::internal("无效的下载文件名"))?,
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    Ok(response)
}

async fn admin_submission_preview(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    require_admin(&state.config.admin_token_hash, &headers)?;
    let snapshot = state.market.snapshot();
    let submission = snapshot
        .submission(&id)
        .ok_or_else(|| ApiError::not_found("投稿不存在"))?;
    let (Some(key), Some(kind)) = (
        submission.preview_key.as_deref(),
        submission.preview_kind.as_deref(),
    ) else {
        return Err(ApiError::not_found("该投稿没有预览图"));
    };
    let path = state.market.preview_path(key);
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|error| ApiError::internal(format!("读取预览图 {} 失败: {error}", path.display())))?;
    image_response(bytes, kind, "private, no-store")
}

#[derive(Deserialize)]
struct YankRequest {
    reason: String,
}

async fn yank_release(
    State(state): State<AppState>,
    Path((kind, id, version)): Path<(String, String, String)>,
    headers: HeaderMap,
    Json(request): Json<YankRequest>,
) -> Result<Json<YankResponse>, ApiError> {
    require_admin(&state.config.admin_token_hash, &headers)?;
    let kind = parse_kind(&kind)?;
    let reason = validate_text("撤回原因", &request.reason, 500, true).map_err(ApiError::invalid)?;
    if reason.is_empty() {
        return Err(ApiError::invalid("撤回原因不能为空"));
    }
    state.market.update(|state| {
        let release = state
            .releases
            .iter_mut()
            .find(|release| {
                release.kind == kind && release.plugin_id == id && release.version == version
            })
            .ok_or_else(|| ApiError::not_found("资源版本不存在"))?;
        release.yanked = true;
        release.yanked_reason = Some(reason);
        Ok(())
    })?;
    Ok(Json(YankResponse {
        schema_version: STATE_SCHEMA_VERSION,
        kind,
        id,
        version,
        yanked: true,
    }))
}

async fn unyank_release(
    State(state): State<AppState>,
    Path((kind, id, version)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Result<Json<YankResponse>, ApiError> {
    require_admin(&state.config.admin_token_hash, &headers)?;
    let kind = parse_kind(&kind)?;
    state.market.update(|state| {
        let release = state
            .releases
            .iter_mut()
            .find(|release| {
                release.kind == kind && release.plugin_id == id && release.version == version
            })
            .ok_or_else(|| ApiError::not_found("资源版本不存在"))?;
        release.yanked = false;
        release.yanked_reason = None;
        Ok(())
    })?;
    Ok(Json(YankResponse {
        schema_version: STATE_SCHEMA_VERSION,
        kind,
        id,
        version,
        yanked: false,
    }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct YankResponse {
    schema_version: u32,
    kind: Kind,
    id: String,
    version: String,
    yanked: bool,
}

async fn fallback(method: Method, uri: Uri) -> Response {
    if method == Method::GET && (uri.path() == "/market" || uri.path().starts_with("/market/")) {
        return web::index_response();
    }
    ApiError::not_found("接口不存在").into_response()
}
