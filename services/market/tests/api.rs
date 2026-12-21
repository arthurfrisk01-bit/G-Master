use std::io::{Cursor, Write};

use axum::body::Body;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::Value;
use tempfile::TempDir;
use tower::ServiceExt;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use gm_market::{router, AppState, Config};

const ADMIN: &str = "test-admin-token-123456";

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

fn setup() -> (Router, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let config = Config::new(
        "127.0.0.1:0".parse().unwrap(),
        dir.path().to_path_buf(),
        ADMIN,
    )
    .unwrap();
    let state = AppState::new(config).unwrap();
    (router(state), dir)
}

fn zip_bytes(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (path, data) in files {
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        writer.start_file(*path, options).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<Vec<u8>>,
    content_type: Option<&str>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    if let Some(content_type) = content_type {
        builder = builder.header(header::CONTENT_TYPE, content_type);
    }
    let body = body.map(Body::from).unwrap_or_else(Body::empty);
    let response = app
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, headers, bytes)
}

fn json(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

async fn create_publisher(app: &Router, name: &str) -> String {
    let (status, _, body) = call(
        app,
        Method::POST,
        "/v1/market/admin/publishers",
        Some(ADMIN),
        Some(serde_json::to_vec(&serde_json::json!({ "name": name })).unwrap()),
        Some("application/json"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    json(&body)["token"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn health_and_meta_are_public() {
    let (app, _dir) = setup();
    let (status, _, body) = call(&app, Method::GET, "/v1/market/health", None, None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json(&body)["ok"], true);

    let (status, _, body) = call(&app, Method::GET, "/v1/market/meta", None, None, None).await;
    assert_eq!(status, StatusCode::OK);
    let meta = json(&body);
    assert_eq!(meta["apiVersion"], 1);
    assert_eq!(meta["kinds"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn web_routes_and_route_namespace() {
    let (app, _dir) = setup();

    let (status, headers, _) = call(&app, Method::GET, "/", None, None, None).await;
    assert!(status.is_redirection());
    assert_eq!(headers[header::LOCATION], "/market");

    for path in ["/market", "/market/", "/market/submit", "/market/admin"] {
        let (status, _, body) = call(&app, Method::GET, path, None, None, None).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert!(String::from_utf8_lossy(&body).contains("/market/app.js"));
    }
    let (status, _, body) = call(&app, Method::GET, "/market/app.js", None, None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&body).contains("/v1/market/"));

    let (status, _, body) = call(&app, Method::GET, "/v1/market/nope", None, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(String::from_utf8_lossy(&body).contains("not_found"));

    let (status, _, _) = call(&app, Method::GET, "/v1/nope", None, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn publish_download_preview_and_yank() {
    let (app, dir) = setup();
    let token = create_publisher(&app, "ACME Labs").await;
    let package = zip_bytes(&[
        ("plugin.toml", THEME.as_bytes()),
        ("preview.png", b"\x89PNG\r\n\x1a\npreview"),
        ("README.md", b"hello"),
    ]);

    let (status, _, body) = call(
        &app,
        Method::POST,
        "/v1/market/submissions?platforms=any&sourceUrl=https%3A%2F%2Fexample.com%2Facme",
        Some(&token),
        Some(package.clone()),
        Some("application/zip"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{}", String::from_utf8_lossy(&body));
    let created = json(&body);
    let submission_id = created["id"].as_str().unwrap().to_string();
    assert_eq!(created["status"], "pending");
    let sha = created["sha256"].as_str().unwrap().to_string();

    let (status, _, _) = call(&app, Method::GET, "/v1/market/resources", None, None, None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, body) = call(&app, Method::GET, "/v1/market/resources", None, None, None).await;
    assert_eq!(json(&body)["items"].as_array().unwrap().len(), 0);

    let (status, _, body) = call(
        &app,
        Method::GET,
        "/v1/market/submissions?status=pending",
        Some(ADMIN),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json(&body)["items"].as_array().unwrap().len(), 1);

    let (status, _, body) = call(
        &app,
        Method::POST,
        &format!("/v1/market/admin/submissions/{submission_id}/approve"),
        Some(ADMIN),
        Some(b"{}".to_vec()),
        Some("application/json"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert_eq!(json(&body)["id"], "acme.synthwave");

    let (status, _, body) = call(
        &app,
        Method::GET,
        "/v1/market/resources?platform=windows-x64&apiVersion=1",
        None,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let list = json(&body);
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    let item = &list["items"][0];
    assert_eq!(item["id"], "acme.synthwave");
    assert_eq!(item["publisher"], "ACME Labs");
    assert_eq!(item["compatible"], true);
    let preview_key = item["previewKey"].as_str().unwrap().to_string();

    // 同版本的再次投稿被拒绝。
    let (status, _, _) = call(
        &app,
        Method::POST,
        "/v1/market/submissions?platforms=any",
        Some(&token),
        Some(package.clone()),
        Some("application/zip"),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, headers, body) = call(
        &app,
        Method::GET,
        "/v1/market/resources/theme/acme.synthwave/1.0.0/download",
        None,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "application/zip");
    assert_eq!(
        headers[header::ETAG].to_str().unwrap(),
        format!("\"{sha}\"")
    );
    let mut archive = zip::ZipArchive::new(Cursor::new(body)).unwrap();
    assert!(archive.by_name("plugin.toml").is_ok());
    assert!(archive.by_name("README.md").is_ok());

    let (status, headers, preview) = call(
        &app,
        Method::GET,
        &format!("/v1/market/previews/{preview_key}"),
        None,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "image/png");
    assert!(preview.starts_with(b"\x89PNG"));

    // 撤回后目录与下载都不可见，恢复后重新可见。
    let (status, _, _) = call(
        &app,
        Method::POST,
        "/v1/market/admin/releases/theme/acme.synthwave/1.0.0/yank",
        Some(ADMIN),
        Some(br#"{"reason":"test"}"#.to_vec()),
        Some("application/json"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, body) = call(&app, Method::GET, "/v1/market/resources", None, None, None).await;
    assert_eq!(json(&body)["items"].as_array().unwrap().len(), 0);
    let (status, _, _) = call(
        &app,
        Method::GET,
        "/v1/market/resources/theme/acme.synthwave/1.0.0/download",
        None,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _, _) = call(
        &app,
        Method::POST,
        "/v1/market/admin/releases/theme/acme.synthwave/1.0.0/unyank",
        Some(ADMIN),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, body) = call(&app, Method::GET, "/v1/market/resources", None, None, None).await;
    assert_eq!(json(&body)["items"].as_array().unwrap().len(), 1);

    let _ = dir;
}

#[tokio::test]
async fn driver_requires_platform_and_reject_cleans_up() {
    let (app, dir) = setup();
    let token = create_publisher(&app, "Drivers Inc").await;
    let package = zip_bytes(&[
        ("plugin.toml", DRIVER.as_bytes()),
        ("bin/panel.py", b"print('hi')"),
    ]);

    let (status, _, body) = call(
        &app,
        Method::POST,
        "/v1/market/submissions",
        Some(&token),
        Some(package.clone()),
        Some("application/zip"),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(String::from_utf8_lossy(&body).contains("平台"));

    let (status, _, body) = call(
        &app,
        Method::POST,
        "/v1/market/submissions?platforms=windows-x64",
        Some(&token),
        Some(package),
        Some("application/zip"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = json(&body)["id"].as_str().unwrap().to_string();

    let (status, _, _) = call(
        &app,
        Method::POST,
        &format!("/v1/market/admin/submissions/{id}/reject"),
        Some(ADMIN),
        Some(r#"{"reason":"测试拒绝"}"#.as_bytes().to_vec()),
        Some("application/json"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, _, body) = call(
        &app,
        Method::GET,
        "/v1/market/submissions?status=pending",
        Some(ADMIN),
        None,
        None,
    )
    .await;
    assert_eq!(json(&body)["items"].as_array().unwrap().len(), 0);
    let (_, _, body) = call(
        &app,
        Method::GET,
        "/v1/market/submissions?status=rejected",
        Some(ADMIN),
        None,
        None,
    )
    .await;
    assert_eq!(json(&body)["items"].as_array().unwrap().len(), 1);
    // 被拒绝的投稿不是公开发布。
    let (_, _, body) = call(&app, Method::GET, "/v1/market/resources", None, None, None).await;
    assert_eq!(json(&body)["items"].as_array().unwrap().len(), 0);

    let _ = dir;
}

#[tokio::test]
async fn publisher_tokens_cannot_review_and_disabled_tokens_fail() {
    let (app, _dir) = setup();
    let token = create_publisher(&app, "ACME Labs").await;

    let (status, _, _) = call(
        &app,
        Method::GET,
        "/v1/market/admin/publishers",
        Some(&token),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, _, body) = call(
        &app,
        Method::GET,
        "/v1/market/admin/publishers",
        Some(ADMIN),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let id = json(&body)["items"][0]["id"].as_u64().unwrap();

    let (status, _, _) = call(
        &app,
        Method::POST,
        &format!("/v1/market/admin/publishers/{id}/disable"),
        Some(ADMIN),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let package = zip_bytes(&[("plugin.toml", THEME.as_bytes())]);
    let (status, _, _) = call(
        &app,
        Method::POST,
        "/v1/market/submissions",
        Some(&token),
        Some(package),
        Some("application/zip"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _, _) = call(&app, Method::GET, "/v1/market/health", None, None, None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn list_paginates_and_searches() {
    let (app, _dir) = setup();
    let token = create_publisher(&app, "Pager").await;
    for (index, name) in ["Alpha", "Beta", "Gamma"].iter().enumerate() {
        let manifest = THEME
            .replace("acme.synthwave", &format!("acme.theme{index}"))
            .replace("Synthwave", name);
        let package = zip_bytes(&[("plugin.toml", manifest.as_bytes())]);
        let (status, _, body) = call(
            &app,
            Method::POST,
            "/v1/market/submissions?platforms=any",
            Some(&token),
            Some(package),
            Some("application/zip"),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{}", String::from_utf8_lossy(&body));
        let id = json(&body)["id"].as_str().unwrap().to_string();
        let (status, _, _) = call(
            &app,
            Method::POST,
            &format!("/v1/market/admin/submissions/{id}/approve"),
            Some(ADMIN),
            Some(b"{}".to_vec()),
            Some("application/json"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    let (_, _, body) = call(
        &app,
        Method::GET,
        "/v1/market/resources?limit=2",
        None,
        None,
        None,
    )
    .await;
    let first = json(&body);
    assert_eq!(first["items"].as_array().unwrap().len(), 2);
    let cursor = first["nextCursor"].as_str().unwrap();
    let (_, _, body) = call(
        &app,
        Method::GET,
        &format!("/v1/market/resources?limit=2&cursor={cursor}"),
        None,
        None,
        None,
    )
    .await;
    let second = json(&body);
    assert_eq!(second["items"].as_array().unwrap().len(), 1);
    assert!(second.get("nextCursor").is_none());

    let (_, _, body) = call(
        &app,
        Method::GET,
        "/v1/market/resources?q=beta",
        None,
        None,
        None,
    )
    .await;
    let search = json(&body);
    assert_eq!(search["items"].as_array().unwrap().len(), 1);
    assert_eq!(search["items"][0]["name"], "Beta");
}

#[tokio::test]
async fn ids_are_global_and_platform_is_reported() {
    let (app, _dir) = setup();
    let token = create_publisher(&app, "Types").await;

    let theme = zip_bytes(&[("plugin.toml", THEME.as_bytes())]);
    let (status, _, body) = call(
        &app,
        Method::POST,
        "/v1/market/submissions?platforms=any",
        Some(&token),
        Some(theme),
        Some("application/zip"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = json(&body)["id"].as_str().unwrap().to_string();
    let (status, _, _) = call(
        &app,
        Method::POST,
        &format!("/v1/market/admin/submissions/{id}/approve"),
        Some(ADMIN),
        Some(b"{}".to_vec()),
        Some("application/json"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // 同一个 id 不能再作为驱动投稿。
    let driver_same_id = DRIVER
        .replace("acme.sidecar", "acme.synthwave")
        .replace("ACME Sidecar", "Same ID");
    let package = zip_bytes(&[
        ("plugin.toml", driver_same_id.as_bytes()),
        ("bin/panel.py", b"print('hi')"),
    ]);
    let (status, _, _) = call(
        &app,
        Method::POST,
        "/v1/market/submissions?platforms=windows-x64",
        Some(&token),
        Some(package),
        Some("application/zip"),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // 平台不匹配时目录会给出 compatible=false 和原因。
    let package = zip_bytes(&[
        ("plugin.toml", DRIVER.as_bytes()),
        ("bin/panel.py", b"print('hi')"),
    ]);
    let (status, _, body) = call(
        &app,
        Method::POST,
        "/v1/market/submissions?platforms=windows-x64",
        Some(&token),
        Some(package),
        Some("application/zip"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = json(&body)["id"].as_str().unwrap().to_string();
    let (status, _, _) = call(
        &app,
        Method::POST,
        &format!("/v1/market/admin/submissions/{id}/approve"),
        Some(ADMIN),
        Some(b"{}".to_vec()),
        Some("application/json"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, _, body) = call(
        &app,
        Method::GET,
        "/v1/market/resources?platform=linux-x64&apiVersion=1",
        None,
        None,
        None,
    )
    .await;
    let list = json(&body);
    let driver = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "acme.sidecar")
        .unwrap();
    assert_eq!(driver["compatible"], false);
    assert!(driver["reason"].as_str().unwrap().contains("windows-x64"));
}
