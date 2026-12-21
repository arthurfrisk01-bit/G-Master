use axum::body::Body;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::Response;

const INDEX_HTML: &str = include_str!("../web/index.html");
const APP_JS: &str = include_str!("../web/app.js");
const STYLES_CSS: &str = include_str!("../web/styles.css");
const FAVICON_SVG: &str = include_str!("../web/favicon.svg");
const ROBOTS_TXT: &str = "User-agent: *\nDisallow: /\n";

const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' blob:; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'; upgrade-insecure-requests";

fn static_response(
    body: &'static str,
    content_type: &'static str,
    cache_control: &'static str,
) -> Response {
    let mut response = Response::new(Body::from(body));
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
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    response
}

pub fn index_response() -> Response {
    static_response(INDEX_HTML, "text/html; charset=utf-8", "no-cache")
}

pub async fn index() -> Response {
    index_response()
}

pub async fn app_js() -> Response {
    static_response(APP_JS, "text/javascript; charset=utf-8", "no-cache")
}

pub async fn styles_css() -> Response {
    static_response(STYLES_CSS, "text/css; charset=utf-8", "no-cache")
}

pub async fn favicon_svg() -> Response {
    static_response(FAVICON_SVG, "image/svg+xml", "public, max-age=86400")
}

pub async fn robots_txt() -> Response {
    static_response(ROBOTS_TXT, "text/plain; charset=utf-8", "no-cache")
}
