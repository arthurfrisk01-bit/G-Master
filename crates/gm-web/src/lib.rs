//! # gm-web
//!
//! G-Master's local Studio console: a dependency-free HTTP server, a small JSON
//! API, and a browser UI embedded in the binary.
//!
//! ```text
//! gm-metrics ─┐
//! gm-config  ─┼─▶ render loop ──▶ latest PNG ──▶ GET /preview.png
//! gm-render  ─┘        │
//!                      └──▶ state ──▶ GET /api/status ──▶ console (app.js)
//! ```
//!
//! Why not Tauri: the UI is plain HTML/JS served from `127.0.0.1`, so it works
//! on any machine with a browser and the same JSON API can later be consumed by
//! a native shell. It also means the console is testable in CI with `TcpStream`
//! and a headless browser, which a webview app is not.
//!
//! Design rules:
//!
//! 1. **Loopback by default.** The bind address comes from `[web] bind`; the CLI
//!    warns when it is not a loopback address.
//! 2. **The render loop owns freshness.** HTTP handlers only read the latest
//!    frame and sample; they never block on rendering or USB.
//! 3. **Mutations are explicit.** `POST /api/scene` and `POST /api/theme` change
//!    the running session; persistence stays with `cooler config`.
//! 4. **The console is static.** No CDN, no build step, no inline script: three
//!    files embedded with `include_str!`.
//!
//! ```no_run
//! use gm_config::Config;
//! use gm_render::Catalog;
//! use gm_web::{Server, Settings};
//!
//! let server = Server::start(Settings {
//!     config: Config::default(),
//!     config_path: None,
//!     config_warnings: Vec::new(),
//!     catalog: Catalog::builtin(),
//!     real_metrics: false,
//! })
//! .unwrap();
//! println!("open {}", server.url());
//! std::thread::sleep(std::time::Duration::from_secs(30));
//! ```

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use gm_json::Value;
use gm_render::{Catalog, Sample};

const INDEX_HTML: &str = include_str!("../assets/index.html");
const STYLE_CSS: &str = include_str!("../assets/style.css");
const APP_JS: &str = include_str!("../assets/app.js");

/// Everything the server needs to start. Built by the CLI from config + flags.
#[derive(Clone, Debug)]
pub struct Settings {
    pub config: gm_config::Config,
    pub config_path: Option<PathBuf>,
    pub config_warnings: Vec<String>,
    /// Scenes/themes available to this console (built-ins plus plugins).
    pub catalog: Catalog,
    /// Use `gm-metrics` instead of the deterministic demo provider.
    pub real_metrics: bool,
}

/// A running console server. Dropping it stops the accept and render threads.
pub struct Server {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
    renderer: Option<JoinHandle<()>>,
}

impl Server {
    /// Bind and start rendering. `config.web.bind` may use port 0 for tests.
    pub fn start(settings: Settings) -> std::io::Result<Self> {
        if settings.real_metrics && !gm_metrics::SystemProvider::supported() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "真实指标采集目前只在 Linux 实现；Windows 后端（PDH/WMI）还没做",
            ));
        }
        let listener = TcpListener::bind(&settings.config.web.bind)?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;

        let scene = settings.config.display.scene.clone();
        let theme = settings.config.display.theme.clone();
        let preview_fps = settings.config.display.fps.clamp(1, 15);
        let source = if settings.real_metrics {
            "真实系统指标（Linux /proc + sysfs）"
        } else {
            "演示数据（确定性曲线）"
        };
        let state = Arc::new(Mutex::new(State {
            settings,
            scene,
            theme,
            frame: None,
            frames: 0,
            preview_fps,
            sample: Sample::default(),
            source,
            last_error: None,
            started: Instant::now(),
        }));

        let stop = Arc::new(AtomicBool::new(false));
        let accept_state = state.clone();
        let accept_stop = stop.clone();
        let accept = thread::spawn(move || accept_loop(listener, accept_state, accept_stop));
        let renderer = spawn_renderer(state, stop.clone());
        Ok(Self {
            addr,
            stop,
            accept: Some(accept),
            renderer: Some(renderer),
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// `http://127.0.0.1:PORT` — ready to paste into a browser.
    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// Stop both threads. Called automatically on drop.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.accept.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.renderer.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

struct State {
    settings: Settings,
    scene: String,
    theme: String,
    /// Latest encoded PNG. `None` until the first frame is ready.
    frame: Option<Vec<u8>>,
    frames: u64,
    /// Console preview cadence: config fps capped so PNG encoding stays cheap.
    preview_fps: u32,
    sample: Sample,
    source: &'static str,
    last_error: Option<String>,
    started: Instant,
}

impl State {
    fn config(&self) -> &gm_config::Config {
        &self.settings.config
    }
}

fn lock(state: &Arc<Mutex<State>>) -> MutexGuard<'_, State> {
    match state.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn spawn_renderer(state: Arc<Mutex<State>>, stop: Arc<AtomicBool>) -> JoinHandle<()> {
    thread::spawn(move || {
        let (real, poll_seconds, history, fps, size) = {
            let state = lock(&state);
            (
                state.settings.real_metrics,
                state.settings.config.metrics.poll_seconds,
                state.settings.config.metrics.history,
                state.preview_fps,
                state.settings.config.display.canvas(),
            )
        };
        let catalog = lock(&state).settings.catalog.clone();
        let mut demo = gm_render::DemoProvider::new();
        let mut real = real.then(|| {
            gm_metrics::SystemProvider::new()
                .with_poll_interval(Duration::from_secs_f32(poll_seconds))
                .with_history_len(history)
        });
        let interval = Duration::from_millis(1000 / fps as u64);

        while !stop.load(Ordering::Relaxed) {
            let begin = Instant::now();
            let sample = match real.as_mut() {
                Some(provider) => provider.sample(),
                None => demo.sample(),
            };
            let (scene_name, theme_name) = {
                let state = lock(&state);
                (state.scene.clone(), state.theme.clone())
            };
            let theme = catalog
                .theme(&theme_name)
                .unwrap_or_else(gm_render::Theme::dark);
            let canvas = catalog.render(
                &scene_name,
                gm_render::Size::new(size.0, size.1),
                &sample,
                &theme,
            );
            match canvas {
                Some(canvas) => match canvas.encode_png() {
                    Ok(png) => {
                        let mut state = lock(&state);
                        state.frame = Some(png);
                        state.sample = sample;
                        state.frames += 1;
                    }
                    Err(error) => {
                        lock(&state).last_error = Some(format!("PNG 编码失败: {error}"));
                    }
                },
                None => {
                    lock(&state).last_error = Some(format!("未知场景 `{scene_name}`"));
                }
            }

            let elapsed = begin.elapsed();
            if elapsed < interval {
                thread::sleep(interval - elapsed);
            } else {
                // The machine cannot keep up at this FPS; yield instead of
                // spinning so the HTTP threads stay responsive.
                thread::sleep(Duration::from_millis(5));
            }
        }
    })
}

fn accept_loop(listener: TcpListener, state: Arc<Mutex<State>>, stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                let state = state.clone();
                thread::spawn(move || handle_connection(stream, state));
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => thread::sleep(Duration::from_millis(50)),
        }
    }
}

struct Request {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    host: Option<String>,
    origin: Option<String>,
}

/// 回环主机名判定，接受 `localhost`、`127.0.0.x` 与 `::1`，忽略端口与大小写。
fn is_loopback_host(host: &str) -> bool {
    let host = host.trim();
    // 去掉端口：`[::1]:3088` 走方括号，`127.0.0.1:3088` 走单冒号；裸 `::1` 不动。
    let host = if let Some(rest) = host.strip_prefix('[') {
        match rest.split_once(']') {
            Some((inner, _)) => inner,
            None => return false,
        }
    } else if host.matches(':').count() == 1 {
        host.split_once(':').map_or(host, |(name, _)| name)
    } else {
        host
    };
    let host = host.to_ascii_lowercase();
    if host == "localhost" || host == "::1" {
        return true;
    }
    let mut parts = host.split('.');
    parts.next() == Some("127")
        && parts.clone().count() == 3
        && parts.all(|part| part.parse::<u8>().is_ok())
}

impl Request {
    /// 控制台只服务本机：
    /// - `Host` 不是回环 → 拒绝，挡 DNS rebinding；
    /// - 带 `Origin` 且不是回环（含 `null`）→ 拒绝，挡跨站写入。
    ///
    /// `strict_host` 为关时（控制台被显式绑到非回环地址）只保留 `Origin` 检查。
    fn is_trusted(&self, strict_host: bool) -> bool {
        if strict_host {
            if let Some(host) = &self.host {
                if !is_loopback_host(host) {
                    return false;
                }
            }
        }
        match &self.origin {
            None => true,
            Some(origin) => {
                let origin = origin.trim();
                let rest = origin
                    .strip_prefix("http://")
                    .or_else(|| origin.strip_prefix("https://"));
                match rest {
                    Some(rest) => {
                        let authority = rest.split('/').next().unwrap_or("");
                        is_loopback_host(authority)
                    }
                    None => false,
                }
            }
        }
    }
}

fn handle_connection(mut stream: TcpStream, state: Arc<Mutex<State>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let Some(request) = read_request(&mut stream) else {
        let _ = respond_json(
            &mut stream,
            400,
            &Value::object([
                ("ok", Value::bool(false)),
                ("error", Value::string("无法解析 HTTP 请求")),
            ]),
        );
        return;
    };
    let strict_host = state
        .lock()
        .map(|state| is_loopback_host(&state.settings.config.web.bind))
        .unwrap_or(true);
    if !request.is_trusted(strict_host) {
        let _ = respond_json(
            &mut stream,
            403,
            &Value::object([
                ("ok", Value::bool(false)),
                (
                    "error",
                    Value::string("控制台只接受本机来源（Host/Origin 必须是回环地址）"),
                ),
            ]),
        );
        return;
    }
    route(stream, request, state);
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut raw = Vec::new();
    let mut buffer = [0u8; 1024];
    loop {
        let read = stream.read(&mut buffer).ok()?;
        if read == 0 {
            return None;
        }
        raw.extend_from_slice(&buffer[..read]);
        if raw.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
        if raw.len() > 16 * 1024 {
            return None;
        }
    }
    let text = String::from_utf8_lossy(&raw);
    let line = text.lines().next()?.trim_end();
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let version = parts.next()?;
    if !version.starts_with("HTTP/1.") || !target.starts_with('/') {
        return None;
    }
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path.to_string(), parse_query(query)),
        None => (target, Vec::new()),
    };
    let mut host = None;
    let mut origin = None;
    for line in text.lines().skip(1) {
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            match name.to_ascii_lowercase().as_str() {
                "host" if host.is_none() => host = Some(value.trim().to_string()),
                "origin" if origin.is_none() => origin = Some(value.trim().to_string()),
                _ => {}
            }
        }
    }
    Some(Request {
        method,
        path,
        query,
        host,
        origin,
    })
}

fn parse_query(raw: &str) -> Vec<(String, String)> {
    raw.split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => (percent_decode(key), percent_decode(value)),
            None => (percent_decode(pair), String::new()),
        })
        .collect()
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = &input[index + 1..index + 3];
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        out.push(byte);
                        index += 3;
                    }
                    Err(_) => {
                        out.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_param<'a>(query: &'a [(String, String)], name: &str) -> Option<&'a str> {
    query
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn route(mut stream: TcpStream, request: Request, state: Arc<Mutex<State>>) {
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/") => {
            let _ = respond(
                &mut stream,
                200,
                "text/html; charset=utf-8",
                INDEX_HTML.as_bytes(),
            );
        }
        ("GET", "/style.css") => {
            let _ = respond(
                &mut stream,
                200,
                "text/css; charset=utf-8",
                STYLE_CSS.as_bytes(),
            );
        }
        ("GET", "/app.js") => {
            let _ = respond(
                &mut stream,
                200,
                "application/javascript; charset=utf-8",
                APP_JS.as_bytes(),
            );
        }
        ("GET", "/api/health") => {
            let body = health_json(&lock(&state));
            let _ = respond_json(&mut stream, 200, &body);
        }
        ("GET", "/api/status") => {
            let body = status_json(&lock(&state));
            let _ = respond_json(&mut stream, 200, &body);
        }
        ("GET", "/api/metrics") => {
            let body = metrics_json(&lock(&state).sample);
            let _ = respond_json(&mut stream, 200, &body);
        }
        ("GET", "/api/scenes") => {
            let state = lock(&state);
            let body = Value::object([
                ("ok", Value::bool(true)),
                ("current", Value::string(&state.scene)),
                (
                    "scenes",
                    Value::array(
                        state
                            .settings
                            .catalog
                            .scene_names()
                            .iter()
                            .map(|name| Value::string(*name)),
                    ),
                ),
                (
                    "themes",
                    Value::array(
                        state
                            .settings
                            .catalog
                            .theme_names()
                            .iter()
                            .map(|name| Value::string(*name)),
                    ),
                ),
            ]);
            let _ = respond_json(&mut stream, 200, &body);
        }
        ("GET", "/api/themes") => {
            let state = lock(&state);
            let body = Value::object([
                ("ok", Value::bool(true)),
                ("current", Value::string(&state.theme)),
                (
                    "themes",
                    Value::array(
                        state
                            .settings
                            .catalog
                            .theme_names()
                            .iter()
                            .map(|name| Value::string(*name)),
                    ),
                ),
            ]);
            let _ = respond_json(&mut stream, 200, &body);
        }
        ("GET", "/api/config") => {
            let body = config_json(&lock(&state));
            let _ = respond_json(&mut stream, 200, &body);
        }
        ("GET", "/preview.png") => {
            let frame = lock(&state).frame.clone();
            match frame {
                Some(png) => {
                    let _ = respond(&mut stream, 200, "image/png", &png);
                }
                None => {
                    let _ = respond_json(
                        &mut stream,
                        503,
                        &Value::object([
                            ("ok", Value::bool(false)),
                            ("error", Value::string("首帧尚未渲染完成")),
                        ]),
                    );
                }
            }
        }
        ("POST", "/api/scene") => match query_param(&request.query, "name") {
            Some(name) => match set_scene(&state, name) {
                Ok(()) => {
                    let body =
                        Value::object([("ok", Value::bool(true)), ("scene", Value::string(name))]);
                    let _ = respond_json(&mut stream, 200, &body);
                }
                Err(message) => {
                    let _ = respond_json(&mut stream, 400, &error_json(&message));
                }
            },
            None => {
                let _ = respond_json(
                    &mut stream,
                    400,
                    &error_json("缺少 name 参数，例如 POST /api/scene?name=clock"),
                );
            }
        },
        ("POST", "/api/theme") => match query_param(&request.query, "name") {
            Some(name) => match set_theme(&state, name) {
                Ok(()) => {
                    let body =
                        Value::object([("ok", Value::bool(true)), ("theme", Value::string(name))]);
                    let _ = respond_json(&mut stream, 200, &body);
                }
                Err(message) => {
                    let _ = respond_json(&mut stream, 400, &error_json(&message));
                }
            },
            None => {
                let _ = respond_json(
                    &mut stream,
                    400,
                    &error_json("缺少 name 参数，例如 POST /api/theme?name=midnight"),
                );
            }
        },
        ("GET", "/favicon.ico") => {
            let _ = respond(&mut stream, 204, "image/x-icon", &[]);
        }
        _ => {
            let _ = respond_json(
                &mut stream,
                404,
                &Value::object([
                    ("ok", Value::bool(false)),
                    ("error", Value::string("接口不存在")),
                ]),
            );
        }
    }
}

fn set_scene(state: &Arc<Mutex<State>>, name: &str) -> Result<(), String> {
    let mut state = lock(state);
    if !state.settings.catalog.has_scene(name) {
        return Err(format!(
            "未知场景 `{name}`，可选: {}",
            state.settings.catalog.scene_names().join(", ")
        ));
    }
    state.scene = name.to_string();
    state.settings.config.display.scene = name.to_string();
    Ok(())
}

fn set_theme(state: &Arc<Mutex<State>>, name: &str) -> Result<(), String> {
    let mut state = lock(state);
    if !state.settings.catalog.has_theme(name) {
        return Err(format!(
            "未知主题 `{name}`，可选: {}",
            state.settings.catalog.theme_names().join(", ")
        ));
    }
    state.theme = name.to_string();
    state.settings.config.display.theme = name.to_string();
    Ok(())
}

fn error_json(message: &str) -> Value {
    Value::object([
        ("ok", Value::bool(false)),
        ("error", Value::string(message)),
    ])
}

fn health_json(state: &State) -> Value {
    Value::object([
        ("ok", Value::bool(true)),
        ("version", Value::string(env!("CARGO_PKG_VERSION"))),
        ("frames", Value::number(state.frames as f64)),
        (
            "uptime_secs",
            Value::number(state.started.elapsed().as_secs() as f64),
        ),
        ("real_metrics", Value::bool(state.settings.real_metrics)),
    ])
}

fn status_json(state: &State) -> Value {
    Value::object([
        ("ok", Value::bool(true)),
        ("version", Value::string(env!("CARGO_PKG_VERSION"))),
        ("scene", Value::string(&state.scene)),
        ("theme", Value::string(&state.theme)),
        ("fps", Value::number(state.preview_fps as f64)),
        (
            "size",
            Value::number(state.config().display.canvas().0 as f64),
        ),
        (
            "height",
            Value::number(state.config().display.canvas().1 as f64),
        ),
        ("frames", Value::number(state.frames as f64)),
        (
            "uptime_secs",
            Value::number(state.started.elapsed().as_secs() as f64),
        ),
        ("source", Value::string(state.source)),
        (
            "device",
            Value::object([
                ("name", Value::string("PANEL 480×480")),
                ("state", Value::string("preview")),
                ("mock", Value::bool(true)),
            ]),
        ),
        ("metrics", metrics_json(&state.sample)),
        (
            "config_path",
            match &state.settings.config_path {
                Some(path) => Value::string(path.display().to_string()),
                None => Value::null(),
            },
        ),
        (
            "warnings",
            Value::array(state.settings.config_warnings.iter().map(Value::string)),
        ),
        (
            "last_error",
            match &state.last_error {
                Some(error) => Value::string(error),
                None => Value::null(),
            },
        ),
    ])
}

fn metrics_json(sample: &Sample) -> Value {
    Value::object([
        ("cpu_percent", Value::number(sample.cpu_percent as f64)),
        ("cpu_temp_c", Value::number(sample.cpu_temp_c as f64)),
        ("gpu_percent", Value::number(sample.gpu_percent as f64)),
        ("gpu_temp_c", Value::number(sample.gpu_temp_c as f64)),
        ("mem_used_gib", Value::number(sample.mem_used_gib as f64)),
        ("mem_total_gib", Value::number(sample.mem_total_gib as f64)),
        ("fan_rpm", Value::number(sample.fan_rpm as f64)),
        ("net_down_mbps", Value::number(sample.net_down_mbps as f64)),
        ("net_up_mbps", Value::number(sample.net_up_mbps as f64)),
        ("uptime_secs", Value::number(sample.uptime_secs as f64)),
        ("cpu_history", numbers(&sample.cpu_history)),
        ("gpu_history", numbers(&sample.gpu_history)),
        ("net_history", numbers(&sample.net_history)),
    ])
}

fn numbers(values: &[f32]) -> Value {
    Value::array(values.iter().map(|value| Value::number(*value as f64)))
}

fn config_json(state: &State) -> Value {
    let config = state.config();
    Value::object([
        (
            "path",
            match &state.settings.config_path {
                Some(path) => Value::string(path.display().to_string()),
                None => Value::null(),
            },
        ),
        (
            "exists",
            Value::bool(
                state
                    .settings
                    .config_path
                    .as_ref()
                    .map(|path| path.exists())
                    .unwrap_or(false),
            ),
        ),
        (
            "warnings",
            Value::array(state.settings.config_warnings.iter().map(Value::string)),
        ),
        (
            "config",
            Value::object([
                (
                    "display",
                    Value::object([
                        ("scene", Value::string(&config.display.scene)),
                        ("theme", Value::string(&config.display.theme)),
                        ("fps", Value::number(config.display.fps as f64)),
                        ("quality", Value::number(config.display.quality as f64)),
                        ("size", Value::number(config.display.size as f64)),
                        ("width", Value::number(config.display.canvas().0 as f64)),
                        ("height", Value::number(config.display.canvas().1 as f64)),
                    ]),
                ),
                (
                    "metrics",
                    Value::object([
                        (
                            "poll_seconds",
                            Value::number(config.metrics.poll_seconds as f64),
                        ),
                        ("history", Value::number(config.metrics.history as f64)),
                    ]),
                ),
                (
                    "web",
                    Value::object([("bind", Value::string(&config.web.bind))]),
                ),
            ]),
        ),
    ])
}

fn respond_json(stream: &mut TcpStream, status: u16, value: &Value) -> std::io::Result<()> {
    respond(
        stream,
        status,
        "application/json; charset=utf-8",
        value.to_json().as_bytes(),
    )
}

fn respond(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        404 => "Not Found",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Unknown",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Content-Security-Policy: default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self'; frame-ancestors 'none'\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpStream;

    fn test_settings() -> Settings {
        let mut config = gm_config::Config::default();
        config.web.bind = "127.0.0.1:0".into();
        config.display.fps = 15;
        Settings {
            config,
            config_path: Some(PathBuf::from("/tmp/gm-web-test.toml")),
            config_warnings: Vec::new(),
            catalog: Catalog::builtin(),
            real_metrics: false,
        }
    }

    struct HttpResponse {
        status: u16,
        body: Vec<u8>,
    }

    impl HttpResponse {
        fn text(&self) -> String {
            String::from_utf8_lossy(&self.body).into_owned()
        }
    }

    fn request(addr: SocketAddr, method: &str, path: &str) -> HttpResponse {
        request_with(addr, method, path, &[])
    }

    fn request_with(
        addr: SocketAddr,
        method: &str,
        path: &str,
        extra_headers: &[(&str, &str)],
    ) -> HttpResponse {
        let mut stream = TcpStream::connect(addr).expect("connect");
        let mut head = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
        if !extra_headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("host"))
        {
            head.push_str("Host: localhost\r\n");
        }
        for (name, value) in extra_headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes()).unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        let split = raw
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .expect("complete response")
            + 4;
        let head = String::from_utf8_lossy(&raw[..split]).to_string();
        let status = head
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        HttpResponse {
            status,
            body: raw[split..].to_vec(),
        }
    }

    fn wait_for_frame(addr: SocketAddr) {
        for _ in 0..100 {
            let response = request(addr, "GET", "/api/health");
            if response.text().contains("\"frames\":0") {
                // still priming
            } else {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        panic!("renderer did not produce a frame in time");
    }

    #[test]
    fn serves_console_health_and_scenes() {
        let server = Server::start(test_settings()).unwrap();
        let addr = server.addr();

        let index = request(addr, "GET", "/");
        assert_eq!(index.status, 200);
        assert!(index.text().contains("G-MASTER"));

        let css = request(addr, "GET", "/style.css");
        assert_eq!(css.status, 200);
        assert!(css.text().contains("--accent"));

        let health = request(addr, "GET", "/api/health");
        assert_eq!(health.status, 200);
        assert!(health.text().contains("\"ok\":true"));

        let scenes = request(addr, "GET", "/api/scenes");
        assert_eq!(scenes.status, 200);
        let catalog = Catalog::builtin();
        for scene in catalog.scene_names() {
            assert!(scenes.text().contains(&format!("\"{scene}\"")));
        }
    }

    #[test]
    fn renders_a_png_preview() {
        let server = Server::start(test_settings()).unwrap();
        let addr = server.addr();
        wait_for_frame(addr);

        let preview = request(addr, "GET", "/preview.png");
        assert_eq!(preview.status, 200);
        assert_eq!(&preview.body[..4], b"\x89PNG", "preview must be a PNG");
    }

    #[test]
    fn switches_scene_and_theme_and_rejects_unknown() {
        let server = Server::start(test_settings()).unwrap();
        let addr = server.addr();

        let response = request(addr, "POST", "/api/scene?name=clock");
        assert_eq!(response.status, 200, "{}", response.text());
        let status = request(addr, "GET", "/api/status").text();
        assert!(status.contains("\"scene\":\"clock\""), "{status}");

        let bad = request(addr, "POST", "/api/scene?name=nope");
        assert_eq!(bad.status, 400);
        assert!(bad.text().contains("未知场景"));

        let theme = request(addr, "POST", "/api/theme?name=midnight");
        assert_eq!(theme.status, 200);
        let status = request(addr, "GET", "/api/status").text();
        assert!(status.contains("\"theme\":\"midnight\""), "{status}");

        let bad_theme = request(addr, "POST", "/api/theme?name=neon");
        assert_eq!(bad_theme.status, 400);
    }

    #[test]
    fn serves_status_config_and_404() {
        let server = Server::start(test_settings()).unwrap();
        let addr = server.addr();

        let status = request(addr, "GET", "/api/status").text();
        assert!(status.contains("\"device\""), "{status}");
        assert!(status.contains("\"scene\":\"dashboard\""), "{status}");
        assert!(status.contains("\"cpu_history\""), "{status}");

        let config = request(addr, "GET", "/api/config").text();
        assert!(config.contains("\"bind\":\"127.0.0.1:0\""), "{config}");
        assert!(config.contains("\"scene\":\"dashboard\""), "{config}");

        let missing = request(addr, "GET", "/nope");
        assert_eq!(missing.status, 404);
        assert!(missing.text().contains("接口不存在"));
    }

    #[test]
    fn serves_plugin_theme_from_catalog() {
        use gm_render::Theme;
        let mut settings = test_settings();
        let mut theme = Theme::dark();
        theme.accent = gm_render::Rgba::hex(0xff2fb3);
        settings
            .catalog
            .register_theme("acme.synthwave", theme)
            .unwrap();
        let server = Server::start(settings).unwrap();
        let addr = server.addr();

        let themes = request(addr, "GET", "/api/themes");
        assert_eq!(themes.status, 200);
        assert!(
            themes.text().contains("acme.synthwave"),
            "{}",
            themes.text()
        );

        let response = request(addr, "POST", "/api/theme?name=acme.synthwave");
        assert_eq!(response.status, 200, "{}", response.text());
        let status = request(addr, "GET", "/api/status").text();
        assert!(status.contains("\"theme\":\"acme.synthwave\""), "{status}");
    }

    #[test]
    fn decodes_query_values() {
        let pairs = parse_query("name=deep%20cool&raw=a+b&empty=");
        assert_eq!(query_param(&pairs, "name"), Some("deep cool"));
        assert_eq!(query_param(&pairs, "raw"), Some("a b"));
        assert_eq!(query_param(&pairs, "empty"), Some(""));
        assert_eq!(query_param(&pairs, "missing"), None);
    }

    #[test]
    fn rejects_malformed_requests() {
        let server = Server::start(test_settings()).unwrap();
        let mut stream = TcpStream::connect(server.addr()).unwrap();
        stream.write_all(b"garbage\r\n\r\n").unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        let text = String::from_utf8_lossy(&raw);
        assert!(text.starts_with("HTTP/1.1 400"), "{text}");
    }

    #[test]
    fn stop_releases_threads() {
        let mut server = Server::start(test_settings()).unwrap();
        let addr = server.addr();
        server.stop();
        // Port is free again; binding the same address succeeds.
        assert!(TcpListener::bind(addr).is_ok());
    }

    #[test]
    fn loopback_host_detection() {
        for host in [
            "localhost",
            "localhost:3088",
            "LOCALHOST:1",
            "127.0.0.1",
            "127.0.0.1:3088",
            "127.0.1.9:80",
            "[::1]",
            "[::1]:3088",
            "::1",
        ] {
            assert!(is_loopback_host(host), "{host} 应当被认作回环");
        }
        for host in [
            "",
            "0.0.0.0:3088",
            "192.168.1.10",
            "evil.example",
            "localhost.evil.example",
            "127.0.0.1.nip.io",
            "[::]:80",
        ] {
            assert!(!is_loopback_host(host), "{host} 不应当被认作回环");
        }
    }

    #[test]
    fn rejects_dns_rebinding_host_header() {
        let server = Server::start(test_settings()).unwrap();
        let addr = server.addr();
        let response = request_with(addr, "GET", "/api/status", &[("Host", "evil.example")]);
        assert_eq!(response.status, 403, "{}", response.text());
        // 回环 Host 正常放行。
        let ok = request_with(addr, "GET", "/api/health", &[("Host", "127.0.0.1:3088")]);
        assert_eq!(ok.status, 200, "{}", ok.text());
    }

    #[test]
    fn rejects_cross_site_writes() {
        let server = Server::start(test_settings()).unwrap();
        let addr = server.addr();
        for origin in [
            "https://evil.example",
            "http://127.0.0.1.nip.io",
            "null",
            "file:///tmp/x.html",
        ] {
            let response = request_with(
                addr,
                "POST",
                "/api/theme?name=midnight",
                &[("Origin", origin)],
            );
            assert_eq!(response.status, 403, "Origin {origin}: {}", response.text());
        }
        // 控制台自己的来源可以写。
        let ok = request_with(
            addr,
            "POST",
            "/api/theme?name=midnight",
            &[("Origin", "http://127.0.0.1:3088")],
        );
        assert_eq!(ok.status, 200, "{}", ok.text());
    }

    #[test]
    fn non_loopback_bind_skips_host_check() {
        let mut settings = test_settings();
        // 显式绑到非回环地址时允许用该地址访问，但跨站来源依旧被挡。
        settings.config.web.bind = "0.0.0.0:0".into();
        let server = Server::start(settings).unwrap();
        // 0.0.0.0 不能直接连，按端口走回环。
        let addr: SocketAddr = format!("127.0.0.1:{}", server.addr().port())
            .parse()
            .unwrap();
        let response = request_with(addr, "GET", "/api/health", &[("Host", "192.168.1.10:3088")]);
        assert_eq!(response.status, 200, "{}", response.text());
        let blocked = request_with(
            addr,
            "POST",
            "/api/theme?name=midnight",
            &[("Origin", "https://evil.example")],
        );
        assert_eq!(blocked.status, 403, "{}", blocked.text());
    }
}
