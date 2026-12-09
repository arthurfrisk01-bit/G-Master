//! The G-Master native workbench.
//!
//! A frameless Win32 window with a hand-drawn chrome: rounded corners and a
//! DWM shadow, a custom titlebar, a sidebar, live panel preview from
//! `gm-render`, real metrics from `gm-metrics` and runtime control through the
//! `cooler runtime` child process. No browser, no WebView, no UI toolkit — the
//! only dependencies are the Windows DLLs already on every machine.
//!
//! ```text
//!   Win32 message pump ──▶ State (page, hover, data) ──▶ GDI+ frame
//!            │                      ▲
//!            └── input ─────────────┘
//! ```
//!
//! The rendering path is shared with `--screenshot`, which paints the same
//! layout into an offscreen DIB and writes a PNG. That keeps review honest: the
//! image is the window, not a mock-up.
//!
//! # Safety
//!
//! The window procedure only touches state through the thread-local `APP` and
//! runs on the thread that created the window; see `ffi` and `gfx` for the FFI
//! contracts.

mod ffi;
mod gfx;
mod pages;

use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gm_core::driver::DriverRegistry;
use gm_metrics::SystemProvider;
use gm_render::{Canvas, Catalog, DemoProvider, Sample, Size, Theme};

use ffi::*;
use gfx::{Image, Renderer};

const DESIGN_WIDTH: f32 = 1320.0;
const DESIGN_HEIGHT: f32 = 860.0;
const MIN_WIDTH: f32 = 1080.0;
const MIN_HEIGHT: f32 = 720.0;
const TITLEBAR_HEIGHT: f32 = 48.0;
const SIDEBAR_WIDTH: f32 = 232.0;
const FRAME_MS: u32 = 33;
const PREVIEW_MS: u64 = 220;
const RUNTIME_TASK: &str = "G-Master Display Runtime";

/// Everything `cmd_gui` hands to the window: already-loaded host data, the
/// requested canvas, and the one-shot screenshot flags.
pub struct Init {
    pub catalog: Catalog,
    pub scene: String,
    pub theme: String,
    pub panel: (u32, u32),
    pub fps: u32,
    pub quality: u8,
    pub registry: DriverRegistry,
    pub driver_names: Vec<String>,
    pub config_path: Option<PathBuf>,
    /// User plugin directory the host resolved, forwarded to the runtime child
    /// so `--plugin-dir` behaves the same for both processes.
    pub plugin_dir: Option<PathBuf>,
    pub page: Option<String>,
    pub screenshot: Option<PathBuf>,
    pub demo: bool,
    pub hover: Option<(f32, f32)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Page {
    Overview,
    Scenes,
    Devices,
    Settings,
}

impl Page {
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "overview" | "home" => Some(Self::Overview),
            "scenes" | "studio" => Some(Self::Scenes),
            "devices" => Some(Self::Devices),
            "settings" => Some(Self::Settings),
            _ => None,
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Overview => 0,
            Self::Scenes => 1,
            Self::Devices => 2,
            Self::Settings => 3,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Hit {
    Nav(Page),
    Scene(usize),
    Theme(usize),
    Runtime,
    Refresh,
    Autostart,
    OpenConfig,
    Minimize,
    Maximize,
    Close,
}

pub struct DeviceRow {
    pub name: String,
    pub vid: u16,
    pub pid: u16,
    pub serial: String,
    pub speed: String,
    pub driver: Option<String>,
}

struct Runtime {
    child: Option<Child>,
    logs: Arc<Mutex<VecDeque<String>>>,
    started: Option<Instant>,
    last_error: Option<String>,
}

impl Runtime {
    fn new() -> Self {
        Self {
            child: None,
            logs: Arc::new(Mutex::new(VecDeque::new())),
            started: None,
            last_error: None,
        }
    }

    fn running(&self) -> bool {
        self.child.is_some()
    }

    fn log(&self, line: impl Into<String>) {
        if let Ok(mut logs) = self.logs.lock() {
            if logs.len() >= 200 {
                logs.pop_front();
            }
            logs.push_back(line.into());
        }
    }

    fn lines(&self) -> Vec<String> {
        self.logs
            .lock()
            .map(|logs| logs.iter().cloned().collect())
            .unwrap_or_default()
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.started = None;
        self.log("推流已停止");
    }

    fn start(
        &mut self,
        scene: &str,
        fps: u32,
        config: Option<&PathBuf>,
        plugin_dir: Option<&PathBuf>,
    ) -> Result<(), String> {
        if self.child.is_some() {
            return Ok(());
        }
        let exe = std::env::current_exe().map_err(|e| format!("定位 cooler.exe 失败: {e}"))?;
        let mut cmd = Command::new(exe);
        cmd.arg("runtime")
            .args(["--real", "--repeat", "100000000"])
            .arg("--scene")
            .arg(scene)
            .arg("--fps")
            .arg(fps.to_string());
        if let Some(path) = config {
            cmd.arg("--config").arg(path);
        }
        if let Some(dir) = plugin_dir {
            cmd.arg("--plugin-dir").arg(dir);
        }
        cmd.stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(Stdio::null());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn().map_err(|e| format!("启动运行时失败: {e}"))?;
        if let Some(out) = child.stdout.take() {
            let logs = Arc::clone(&self.logs);
            std::thread::spawn(move || {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    push_log(&logs, line);
                }
            });
        }
        if let Some(err) = child.stderr.take() {
            let logs = Arc::clone(&self.logs);
            std::thread::spawn(move || {
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    push_log(&logs, format!("! {line}"));
                }
            });
        }
        self.last_error = None;
        self.started = Some(Instant::now());
        self.child = Some(child);
        self.log(format!("已启动运行时 · 场景 {scene} · {fps} fps"));
        Ok(())
    }

    /// Stop once the child exits on its own, keeping the last error visible.
    fn poll(&mut self) {
        let Some(child) = self.child.as_mut() else {
            return;
        };
        match child.try_wait() {
            Ok(Some(status)) => {
                self.last_error = Some(format!("运行时已退出 ({status})"));
                self.child = None;
                self.started = None;
            }
            Ok(None) => {}
            Err(error) => {
                self.last_error = Some(format!("等待运行时失败: {error}"));
                self.child = None;
                self.started = None;
            }
        }
    }
}

impl Drop for Runtime {
    /// Closing the workbench must not leave a streaming child behind: the panel
    /// would keep showing the last frame with no window to stop it.
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn push_log(logs: &Arc<Mutex<VecDeque<String>>>, line: String) {
    if let Ok(mut logs) = logs.lock() {
        if logs.len() >= 200 {
            logs.pop_front();
        }
        logs.push_back(line);
    }
}

struct Preview {
    image: Option<Image>,
    size: (u32, u32),
    at: Option<Instant>,
}

struct State {
    pub page: Page,
    pub scene: String,
    pub scenes: Vec<String>,
    pub theme_name: String,
    pub theme: Theme,
    pub panel: (u32, u32),
    pub fps: u32,
    pub quality: u8,
    pub sample: Sample,
    pub demo: bool,
    pub provider: Option<SystemProvider>,
    pub preview: Preview,
    pub thumbs: Vec<Option<Image>>,
    pub hover: HashMap<Hit, f32>,
    pub hover_target: Option<Hit>,
    pub cursor_hand: bool,
    pub hits: Vec<(ffi::RectF, Hit)>,
    pub mouse: (f32, f32),
    pub pressed: Option<Hit>,
    pub devices: Vec<DeviceRow>,
    pub device_error: Option<String>,
    pub scanning: bool,
    pub device_rx: Option<Receiver<Result<Vec<DeviceRow>, String>>>,
    pub registry: DriverRegistry,
    pub driver_names: Vec<String>,
    pub config_path: Option<PathBuf>,
    pub plugin_dir: Option<PathBuf>,
    pub runtime: Runtime,
    pub autostart: bool,
    pub autostart_rx: Option<Receiver<bool>>,
    pub toast: Option<(String, Instant)>,
    pub started: Instant,
    pub last_preview: Instant,
    pub last_sample: Instant,
    pub width: f32,
    pub height: f32,
    pub catalog: Catalog,
    /// True while any hover animation is still easing; keeps the 33 ms timer
    /// running only when something is actually moving.
    pub animating: bool,
}

impl State {
    fn new(init: &Init, live: bool) -> Self {
        let mut scenes = Vec::new();
        for name in init.catalog.scene_names() {
            scenes.push(name.to_string());
        }
        let mut scene = init.scene.clone();
        if !init.catalog.has_scene(&scene) {
            scene = scenes
                .first()
                .cloned()
                .unwrap_or_else(|| "dashboard".into());
        }
        let theme_name = if init.catalog.has_theme(&init.theme) {
            init.theme.clone()
        } else {
            "dark".to_string()
        };
        let theme = init.catalog.theme(&theme_name).unwrap_or_else(Theme::dark);
        let demo_only = init.demo || !SystemProvider::supported();
        let mut provider = if demo_only {
            None
        } else {
            Some(SystemProvider::new())
        };
        let sample = if let Some(provider) = provider.as_mut() {
            provider.sample()
        } else {
            DemoProvider::new().sample_at(12.0)
        };
        let page = init
            .page
            .as_deref()
            .and_then(Page::from_id)
            .unwrap_or(Page::Overview);

        let mut state = Self {
            page,
            scene,
            scenes,
            theme_name,
            theme,
            panel: init.panel,
            fps: init.fps,
            quality: init.quality,
            sample,
            demo: demo_only,
            provider: provider.take(),
            preview: Preview {
                image: None,
                size: (0, 0),
                at: None,
            },
            thumbs: Vec::new(),
            hover: HashMap::new(),
            hover_target: None,
            cursor_hand: false,
            hits: Vec::new(),
            mouse: init.hover.unwrap_or((-100.0, -100.0)),
            pressed: None,
            devices: Vec::new(),
            device_error: None,
            scanning: false,
            device_rx: None,
            registry: init.registry.clone(),
            driver_names: init.driver_names.clone(),
            config_path: init.config_path.clone(),
            plugin_dir: init.plugin_dir.clone(),
            runtime: Runtime::new(),
            autostart: false,
            autostart_rx: None,
            toast: None,
            started: Instant::now(),
            last_preview: Instant::now() - Duration::from_secs(10),
            last_sample: Instant::now() - Duration::from_secs(10),
            width: DESIGN_WIDTH,
            height: DESIGN_HEIGHT,
            catalog: init.catalog.clone(),
            animating: false,
        };
        state.thumbs = (0..state.scenes.len()).map(|_| None).collect();
        state.refresh_preview();
        if live {
            state.scan_devices();
            state.query_autostart();
        }
        state
    }

    fn scene_label(&self, id: &str) -> String {
        match id {
            "dashboard" => "仪表盘".into(),
            "minimal" => "极简".into(),
            "clock" => "时钟".into(),
            "compact" => "紧凑".into(),
            "dual" => "双栏".into(),
            "pixel" => "像素".into(),
            other => other.to_string(),
        }
    }

    fn scene_index(&self) -> usize {
        self.scenes
            .iter()
            .position(|name| name == &self.scene)
            .unwrap_or(0)
    }

    fn set_scene(&mut self, index: usize) {
        if let Some(name) = self.scenes.get(index).cloned() {
            self.scene = name;
            self.refresh_preview();
            self.toast(format!("场景已切换为 {}", self.scene_label(&self.scene)));
        }
    }

    fn set_theme(&mut self, name: &str) {
        if let Some(theme) = self.catalog.theme(name) {
            self.theme_name = name.to_string();
            self.theme = theme;
            self.refresh_preview();
            self.toast(format!("主题已切换为 {name}"));
        }
    }

    fn begin_frame(&mut self) {
        self.hover_target = self.hit_at(self.mouse.0, self.mouse.1);
        self.cursor_hand = self.hover_target.is_some();
        self.hits.clear();
    }

    fn hit_at(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, hit)| *hit)
    }

    fn register(&mut self, rect: ffi::RectF, hit: Hit) {
        self.hits.push((rect, hit));
    }

    fn hover_of(&self, hit: Hit) -> f32 {
        self.hover.get(&hit).copied().unwrap_or(0.0)
    }

    fn toast(&mut self, message: impl Into<String>) {
        self.toast = Some((message.into(), Instant::now() + Duration::from_secs(3)));
    }

    fn refresh_preview(&mut self) {
        let width = 620u32;
        let height = ((width as f32) * self.panel.1 as f32 / self.panel.0.max(1) as f32).round();
        let height = height.clamp(120.0, 620.0) as u32;
        let Some(canvas) = self.catalog.render(
            &self.scene,
            Size::new(width, height),
            &self.sample,
            &self.theme,
        ) else {
            return;
        };
        self.preview.image = bgra_image(&canvas);
        self.preview.size = (width, height);
        self.preview.at = Some(Instant::now());
    }

    fn ensure_thumbs(&mut self) {
        for index in 0..self.scenes.len() {
            if self.thumbs.get(index).map(Option::is_some).unwrap_or(false) {
                continue;
            }
            let name = self.scenes[index].clone();
            // Scenes lay out at the panel's size; below ~480 px the built-in
            // dashboards start clipping, so thumbnails render at panel size
            // (capped) and the UI scales them down.
            let source_w = self.panel.0.clamp(160, 480);
            let source_h = ((source_w as f32 * self.panel.1 as f32 / self.panel.0.max(1) as f32)
                .round() as u32)
                .clamp(120, 480);
            let Some(canvas) = self.catalog.render(
                &name,
                Size::new(source_w, source_h),
                &self.sample,
                &self.theme,
            ) else {
                continue;
            };
            if index < self.thumbs.len() {
                self.thumbs[index] = bgra_image(&canvas);
            }
        }
    }

    fn scan_devices(&mut self) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        let (tx, rx) = mpsc::channel();
        self.device_rx = Some(rx);
        let registry = self.registry.clone();
        std::thread::spawn(move || {
            let result = gm_host::Host::usb_candidates()
                .map(|devices| {
                    devices
                        .into_iter()
                        .map(|candidate| DeviceRow {
                            name: candidate
                                .device
                                .product
                                .clone()
                                .or_else(|| candidate.device.manufacturer.clone())
                                .unwrap_or_else(|| "USB 设备".into()),
                            vid: candidate.device.vid,
                            pid: candidate.device.pid,
                            serial: candidate
                                .device
                                .serial
                                .clone()
                                .unwrap_or_else(|| "—".into()),
                            speed: candidate.device.speed.to_string(),
                            driver: registry
                                .select(&candidate.descriptor)
                                .map(|selection| selection.driver),
                        })
                        .collect()
                })
                .map_err(|error| error.to_string());
            let _ = tx.send(result);
        });
    }

    fn poll_devices(&mut self) {
        let Some(rx) = self.device_rx.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(rows)) => {
                self.devices = rows;
                self.device_error = None;
                self.scanning = false;
                self.device_rx = None;
            }
            Ok(Err(error)) => {
                self.device_error = Some(error);
                self.scanning = false;
                self.device_rx = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.scanning = false;
                self.device_rx = None;
            }
        }
    }

    fn query_autostart(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.autostart_rx = Some(rx);
        std::thread::spawn(move || {
            let enabled = Command::new("schtasks")
                .args(["/query", "/tn", RUNTIME_TASK])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|status| status.success())
                .unwrap_or(false);
            let _ = tx.send(enabled);
        });
    }

    fn toggle_autostart(&mut self) {
        self.autostart = !self.autostart;
        let enable = self.autostart;
        if let Ok(exe) = std::env::current_exe() {
            std::thread::spawn(move || {
                if enable {
                    let run = format!("\"{}\" runtime --repeat 100000000 --real", exe.display());
                    let _ = Command::new("schtasks")
                        .args([
                            "/create",
                            "/tn",
                            RUNTIME_TASK,
                            "/tr",
                            &run,
                            "/sc",
                            "onlogon",
                            "/f",
                        ])
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                } else {
                    let _ = Command::new("schtasks")
                        .args(["/delete", "/tn", RUNTIME_TASK, "/f"])
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                }
            });
        }
        self.toast(if enable {
            "已开启登录自启"
        } else {
            "已关闭登录自启"
        });
    }

    fn toggle_runtime(&mut self) {
        if self.runtime.running() {
            self.runtime.stop();
            self.toast("已停止推流");
            return;
        }
        match self.runtime.start(
            &self.scene,
            self.fps,
            self.config_path.as_ref(),
            self.plugin_dir.as_ref(),
        ) {
            Ok(()) => self.toast("运行时启动中"),
            Err(error) => self.toast(error),
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        self.poll_devices();
        if let Some(rx) = self.autostart_rx.as_ref() {
            if let Ok(value) = rx.try_recv() {
                self.autostart = value;
                self.autostart_rx = None;
            }
        }
        self.runtime.poll();
        if let Some((_, until)) = self.toast.as_ref() {
            if now >= *until {
                self.toast = None;
            }
        }
        if now.duration_since(self.last_sample) >= Duration::from_millis(250) {
            self.last_sample = now;
            self.sample = if let Some(provider) = self.provider.as_mut() {
                provider.sample()
            } else {
                DemoProvider::new().sample_at(self.started.elapsed().as_secs_f32())
            };
        }
        if now.duration_since(self.last_preview) >= Duration::from_millis(PREVIEW_MS) {
            self.last_preview = now;
            self.refresh_preview();
        }
        if self.page == Page::Scenes {
            self.ensure_thumbs();
        }
        // Ease every animated hover toward its target; this is what keeps the
        // 33 ms timer alive only while something is actually moving.
        let mut moving = false;
        let keys: Vec<Hit> = self.hover.keys().copied().collect();
        for hit in keys {
            let target = f32::from(self.hover_target == Some(hit));
            let current = self.hover.entry(hit).or_insert(0.0);
            let delta = target - *current;
            if delta.abs() > 0.004 {
                *current += delta * 0.35;
                moving = true;
            } else {
                *current = target;
            }
        }
        if let Some(hit) = self.hover_target {
            if let std::collections::hash_map::Entry::Vacant(entry) = self.hover.entry(hit) {
                entry.insert(0.4);
                moving = true;
            }
        }
        self.animating = moving;
    }
}

/// Additional per-frame flag kept outside the large struct to keep `tick` and
/// the paint path honest about when the 33 ms timer has work to do.
impl State {
    fn wants_repaint(&self, last: Instant) -> bool {
        self.runtime.running()
            || self.animating
            || last.elapsed() >= Duration::from_millis(PREVIEW_MS)
    }
}

fn bgra_image(canvas: &Canvas) -> Option<Image> {
    let mut bgra = Vec::with_capacity(canvas.pixels().len() * 4);
    for pixel in canvas.pixels() {
        bgra.extend_from_slice(&[pixel.b, pixel.g, pixel.r, 255]);
    }
    Image::from_bgra(canvas.width(), canvas.height(), bgra)
}

struct BackBuffer {
    dc: Hdc,
    bitmap: Hbitmap,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl BackBuffer {
    fn ensure(&mut self, width: i32, height: i32) -> bool {
        if width == self.width && height == self.height && !self.dc.is_null() {
            return true;
        }
        self.release();
        if width <= 0 || height <= 0 {
            return false;
        }
        // SAFETY: all handles are created here and freed in `release`.
        unsafe {
            self.dc = CreateCompatibleDC(std::ptr::null_mut());
            if self.dc.is_null() {
                return false;
            }
            let info = BitmapInfo::bgra(width, height);
            let mut bits: *mut c_void = std::ptr::null_mut();
            self.bitmap = CreateDIBSection(
                self.dc,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if self.bitmap.is_null() || bits.is_null() {
                self.release();
                return false;
            }
            SelectObject(self.dc, self.bitmap);
            self.bits = bits as *mut u8;
            self.width = width;
            self.height = height;
        }
        true
    }

    fn release(&mut self) {
        // SAFETY: handles are owned and released once; null is a no-op.
        unsafe {
            if !self.bitmap.is_null() {
                SelectObject(self.dc, std::ptr::null_mut());
                DeleteObject(self.bitmap);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
        }
        self.dc = std::ptr::null_mut();
        self.bitmap = std::ptr::null_mut();
        self.bits = std::ptr::null_mut();
        self.width = 0;
        self.height = 0;
    }

    fn rgba_pixels(&self) -> Vec<gm_render::Rgba> {
        let len = (self.width * self.height).max(0) as usize;
        let mut out = Vec::with_capacity(len);
        if self.bits.is_null() {
            return out;
        }
        // SAFETY: the DIB owns width * height * 4 bytes; the buffer is BGRA.
        let bytes = unsafe { std::slice::from_raw_parts(self.bits, len * 4) };
        for px in bytes.chunks_exact(4) {
            out.push(gm_render::Rgba::new(px[2], px[1], px[0], 255));
        }
        out
    }
}

impl Drop for BackBuffer {
    fn drop(&mut self) {
        self.release();
    }
}

pub struct App {
    renderer: Renderer,
    state: State,
    buffer: BackBuffer,
    background: Option<(u32, u32, Image)>,
    hwnd: Hwnd,
    scale: f32,
    last_paint: Instant,
}

impl App {
    fn new(init: &Init, hwnd: Hwnd, scale: f32) -> Result<Self, String> {
        Ok(Self {
            renderer: Renderer::new()?,
            state: State::new(init, !hwnd.is_null()),
            buffer: BackBuffer {
                dc: std::ptr::null_mut(),
                bitmap: std::ptr::null_mut(),
                bits: std::ptr::null_mut(),
                width: 0,
                height: 0,
            },
            background: None,
            hwnd,
            scale,
            last_paint: Instant::now(),
        })
    }

    fn draw(&mut self, hdc: Hdc, scale: f32) {
        self.ensure_background(scale);
        self.renderer.begin(hdc, scale);
        let width = self.state.width;
        let height = self.state.height;
        if let Some((_, _, image)) = self.background.as_ref() {
            self.renderer
                .image(image, ffi::RectF::new(0.0, 0.0, width, height));
        }
        self.state.begin_frame();
        pages::titlebar(&mut self.renderer, &mut self.state, width);
        pages::sidebar(&mut self.renderer, &mut self.state, height);
        let area = ffi::RectF::new(
            SIDEBAR_WIDTH,
            TITLEBAR_HEIGHT,
            width - SIDEBAR_WIDTH,
            height - TITLEBAR_HEIGHT,
        );
        match self.state.page {
            Page::Overview => pages::overview(&mut self.renderer, &mut self.state, area),
            Page::Scenes => pages::scenes(&mut self.renderer, &mut self.state, area),
            Page::Devices => pages::devices(&mut self.renderer, &mut self.state, area),
            Page::Settings => pages::settings(&mut self.renderer, &mut self.state, area),
        }
        pages::toast(&mut self.renderer, &self.state, width, height);
        self.renderer.end();
    }

    /// The backdrop (gradient + ambient glows) never changes, so it is computed
    /// once per window size on the CPU and blitted afterwards. Doing the radial
    /// falloff per pixel avoids both GDI+ gradient quirks and a per-frame cost.
    fn ensure_background(&mut self, scale: f32) {
        let pw = (self.state.width * scale).round() as u32;
        let ph = (self.state.height * scale).round() as u32;
        if pw == 0 || ph == 0 {
            return;
        }
        if let Some((w, h, _)) = self.background.as_ref() {
            if *w == pw && *h == ph {
                return;
            }
        }
        let bgra = pages::background_pixels(pw, ph);
        if let Some(image) = Image::from_bgra(pw, ph, bgra) {
            self.background = Some((pw, ph, image));
        }
    }

    fn paint(&mut self, hwnd: Hwnd) {
        let mut ps = PaintStruct::default();
        // SAFETY: `hwnd` is our window; `ps` is a valid out-struct for the pair.
        let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
        let mut rect = Rect::default();
        // SAFETY: valid window handle and out-pointer.
        unsafe { GetClientRect(hwnd, &mut rect) };
        let (width, height) = (rect.width(), rect.height());
        if width > 0 && height > 0 {
            // SAFETY: `hwnd` is live, and the DPI query takes no ownership.
            self.scale = unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0;
            self.state.width = width as f32 / self.scale;
            self.state.height = height as f32 / self.scale;
            if self.buffer.ensure(width, height) {
                self.draw(self.buffer.dc, self.scale);
                // SAFETY: both DCs are live and the rectangle is inside them.
                unsafe {
                    BitBlt(hdc, 0, 0, width, height, self.buffer.dc, 0, 0, SRCCOPY);
                }
                self.last_paint = Instant::now();
            }
        }
        // SAFETY: BeginPaint/EndPaint are paired.
        unsafe { EndPaint(hwnd, &ps) };
    }

    fn hit_test(&self, hwnd: Hwnd, screen: (f32, f32)) -> isize {
        let mut window = Rect::default();
        // SAFETY: valid window handle and out-pointer.
        unsafe { GetWindowRect(hwnd, &mut window) };
        let zoomed = unsafe { IsZoomed(hwnd) } != 0;
        let dpi = (self.scale * 96.0).round() as u32;
        let border_x = unsafe {
            GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi)
                + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
        } as f32
            * self.scale;
        let border_y = unsafe {
            GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi)
                + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
        } as f32
            * self.scale;

        if !zoomed {
            let left = screen.0 - window.left as f32;
            let top = screen.1 - window.top as f32;
            let right = window.right as f32 - screen.0;
            let bottom = window.bottom as f32 - screen.1;
            let corner = border_x.max(border_y) * 1.8;
            if left < corner && top < corner {
                return HTTOPLEFT;
            }
            if right < corner && top < corner {
                return HTTOPRIGHT;
            }
            if left < corner && bottom < corner {
                return HTBOTTOMLEFT;
            }
            if right < corner && bottom < corner {
                return HTBOTTOMRIGHT;
            }
            if left < border_x {
                return HTLEFT;
            }
            if right < border_x {
                return HTRIGHT;
            }
            if top < border_y {
                return HTTOP;
            }
            if bottom < border_y {
                return HTBOTTOM;
            }
        }

        let x = (screen.0 - window.left as f32) / self.scale;
        let y = (screen.1 - window.top as f32) / self.scale;
        let buttons_left = self.state.width - 138.0;
        if y < TITLEBAR_HEIGHT && x < buttons_left {
            return HTCAPTION;
        }
        HTCLIENT
    }

    fn on_move(&mut self, x: f32, y: f32) {
        self.state.mouse = (x / self.scale, y / self.scale);
        self.state.hover_target = self.state.hit_at(self.state.mouse.0, self.state.mouse.1);
        self.state.cursor_hand = self.state.hover_target.is_some();
        self.last_paint = Instant::now() - Duration::from_secs(1);
        // SAFETY: our window is live; invalidating the whole client is valid.
        unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
    }

    fn on_down(&mut self) {
        self.state.pressed = self.state.hit_at(self.state.mouse.0, self.state.mouse.1);
    }

    fn on_up(&mut self) {
        let hit = self.state.hit_at(self.state.mouse.0, self.state.mouse.1);
        if hit == self.state.pressed {
            if let Some(hit) = hit {
                self.activate(hit);
            }
        }
        self.state.pressed = None;
    }

    fn activate(&mut self, hit: Hit) {
        match hit {
            Hit::Nav(page) => {
                if page == self.state.page {
                    return;
                }
                self.state.page = page;
                if page == Page::Scenes {
                    self.state.ensure_thumbs();
                }
            }
            Hit::Scene(index) => self.state.set_scene(index),
            Hit::Theme(index) => {
                let name = if index == 0 { "dark" } else { "midnight" };
                self.state.set_theme(name);
            }
            Hit::Runtime => self.state.toggle_runtime(),
            Hit::Refresh => {
                self.state.scan_devices();
                self.state.toast("正在重新扫描 USB");
            }
            Hit::Autostart => self.state.toggle_autostart(),
            Hit::OpenConfig => {
                if let Some(path) = self.state.config_path.clone() {
                    let select = format!("/select,{}", path.display());
                    let _ = Command::new("explorer").arg(select).spawn();
                } else {
                    self.state.toast("还没有配置文件，运行一次时会自动生成");
                }
            }
            Hit::Minimize => {
                // SAFETY: our window is live.
                unsafe { ShowWindow(self.hwnd, SW_MINIMIZE) };
            }
            Hit::Maximize => {
                // SAFETY: our window is live.
                let zoomed = unsafe { IsZoomed(self.hwnd) } != 0;
                unsafe {
                    ShowWindow(self.hwnd, if zoomed { SW_RESTORE } else { SW_MAXIMIZE });
                }
            }
            Hit::Close => {
                // SAFETY: our window is live; WM_CLOSE is handled below.
                unsafe { PostMessageW(self.hwnd, WM_CLOSE, 0, 0) };
            }
        }
    }

    fn tick(&mut self) {
        self.state.tick();
        if self.state.wants_repaint(self.last_paint) {
            // SAFETY: our window is live.
            unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
        }
    }
}

// ------------------------------------------------------------------ window

struct NccCalcSizeParams {
    rgrc: [Rect; 3],
    #[allow(dead_code)]
    lppos: *mut c_void,
}

thread_local! {
    static APP: std::cell::RefCell<Option<App>> = const { std::cell::RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| {
        let mut borrow = cell.borrow_mut();
        borrow.as_mut().map(f)
    })
}

fn point_of(lparam: isize) -> (f32, f32) {
    let x = (lparam as i32 & 0xFFFF) as i16 as f32;
    let y = ((lparam >> 16) as i32 & 0xFFFF) as i16 as f32;
    (x, y)
}

unsafe extern "system" fn wnd_proc(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize {
    match msg {
        WM_NCCALCSIZE => {
            if wparam != 0 {
                let zoomed = IsZoomed(hwnd) != 0;
                if zoomed {
                    let dpi = GetDpiForWindow(hwnd);
                    let mx = GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi)
                        + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                    let my = GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi)
                        + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                    let params = lparam as *mut NccCalcSizeParams;
                    if !params.is_null() {
                        (*params).rgrc[0].left += mx;
                        (*params).rgrc[0].top += my;
                        (*params).rgrc[0].right -= mx;
                        (*params).rgrc[0].bottom -= my;
                    }
                }
            }
            0
        }
        WM_NCACTIVATE => 1,
        WM_ERASEBKGND => 1,
        WM_GETMINMAXINFO => {
            let info = lparam as *mut MinMaxInfo;
            if !info.is_null() {
                let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut monitor_info = MonitorInfo {
                    size: std::mem::size_of::<MonitorInfo>() as u32,
                    ..MonitorInfo::default()
                };
                if GetMonitorInfoW(monitor, &mut monitor_info) != 0 {
                    let work = monitor_info.work;
                    (*info).max_size = Point {
                        x: work.width(),
                        y: work.height(),
                    };
                    (*info).max_position = Point {
                        x: work.left,
                        y: work.top,
                    };
                }
                let scale = GetDpiForWindow(hwnd) as f32 / 96.0;
                (*info).min_track = Point {
                    x: (MIN_WIDTH * scale) as i32,
                    y: (MIN_HEIGHT * scale) as i32,
                };
            }
            0
        }
        WM_NCHITTEST => {
            let (sx, sy) = point_of(lparam);
            with_app(|app| app.hit_test(hwnd, (sx, sy))).unwrap_or(HTCLIENT)
        }
        WM_PAINT => {
            with_app(|app| app.paint(hwnd));
            0
        }
        WM_SIZE => {
            with_app(|app| {
                let mut rect = Rect::default();
                GetClientRect(hwnd, &mut rect);
                app.state.width = rect.width() as f32 / app.scale;
                app.state.height = rect.height() as f32 / app.scale;
                InvalidateRect(hwnd, std::ptr::null(), 0);
            });
            0
        }
        WM_DPICHANGED => {
            let dpi = (wparam & 0xFFFF) as f32;
            with_app(|app| {
                app.scale = dpi / 96.0;
                let rect = lparam as *const Rect;
                if !rect.is_null() {
                    SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        (*rect).left,
                        (*rect).top,
                        (*rect).right - (*rect).left,
                        (*rect).bottom - (*rect).top,
                        0x0040 | 0x0010 | 0x0004, // FRAMECHANGED|NOACTIVATE|NOZORDER
                    );
                }
                InvalidateRect(hwnd, std::ptr::null(), 0);
            });
            0
        }
        WM_TIMER => {
            with_app(|app| app.tick());
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = point_of(lparam);
            with_app(|app| {
                let mut track = TrackMouseEvent {
                    size: std::mem::size_of::<TrackMouseEvent>() as u32,
                    flags: TME_LEAVE,
                    track: hwnd,
                    hover_ms: 0,
                };
                TrackMouseEvent(&mut track);
                app.on_move(x, y);
            });
            0
        }
        WM_MOUSELEAVE => {
            with_app(|app| {
                app.state.hover_target = None;
                app.state.cursor_hand = false;
                InvalidateRect(hwnd, std::ptr::null(), 0);
            });
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = point_of(lparam);
            with_app(|app| {
                app.on_move(x, y);
                app.on_down();
            });
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = point_of(lparam);
            with_app(|app| {
                app.on_move(x, y);
                app.on_up();
            });
            0
        }
        WM_SETCURSOR => {
            let target = lparam & 0xFFFF;
            let hand = with_app(|app| app.state.cursor_hand).unwrap_or(false);
            if target == HTCLIENT && hand {
                let cursor = LoadCursorW(std::ptr::null_mut(), make_int_resource(IDC_HAND));
                SetCursor(cursor);
                return 1;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYDOWN => {
            with_app(|app| match wparam {
                0x31..=0x39 => {
                    app.state.set_scene(wparam - 0x31);
                }
                0x74 => {
                    // F5
                    app.state.scan_devices();
                }
                0x20 => app.state.toggle_runtime(),
                0x09 => {
                    // Tab cycles pages.
                    let next = (app.state.page.index() + 1) % 4;
                    app.state.page = match next {
                        0 => Page::Overview,
                        1 => Page::Scenes,
                        2 => Page::Devices,
                        _ => Page::Settings,
                    };
                }
                _ => {}
            });
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, 1);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run(init: Init) -> Result<(), String> {
    if let Some(path) = init.screenshot.clone() {
        return screenshot(&init, &path);
    }

    // SAFETY: called once, before any window exists.
    unsafe {
        SetProcessDpiAwarenessContext(-4); // PER_MONITOR_AWARE_V2
    }

    // SAFETY: all handles are checked; strings are NUL-terminated and live
    // until the end of the function.
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class_name = wide("GMasterWorkbench");
        let class = WndClassExW {
            cb_size: std::mem::size_of::<WndClassExW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            wnd_proc: Some(wnd_proc),
            cls_extra: 0,
            wnd_extra: 0,
            instance,
            icon: std::ptr::null_mut(),
            cursor: LoadCursorW(std::ptr::null_mut(), make_int_resource(IDC_ARROW)),
            background: std::ptr::null_mut(),
            menu_name: std::ptr::null(),
            class_name: class_name.as_ptr(),
            icon_small: std::ptr::null_mut(),
        };
        if RegisterClassExW(&class) == 0 {
            return Err("RegisterClassExW 失败".into());
        }

        let scale = GetDpiForSystem() as f32 / 96.0;
        // Fit the design on smaller displays instead of hanging off the screen.
        let screen_w = GetSystemMetrics(0);
        let screen_h = GetSystemMetrics(1);
        let width = (DESIGN_WIDTH * scale)
            .min((screen_w - 80) as f32)
            .max(MIN_WIDTH * scale * 0.8) as i32;
        let height = (DESIGN_HEIGHT * scale)
            .min((screen_h - 80) as f32)
            .max(MIN_HEIGHT * scale * 0.8) as i32;
        let pos_x = ((screen_w - width) / 2).max(0);
        let pos_y = ((screen_h - height) / 2).max(0);
        let title = wide("G-Master Workbench");
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU,
            pos_x,
            pos_y,
            width,
            height,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null_mut(),
        );
        if hwnd.is_null() {
            return Err("CreateWindowExW 失败".into());
        }

        // Rounded corners + dark frame on Windows 11; harmless no-ops on 10.
        let round = DWMWCP_ROUND;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &round as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let dark: u32 = 1;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );

        let app = App::new(&init, hwnd, scale)?;
        APP.with(|cell| *cell.borrow_mut() = Some(app));

        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        SetForegroundWindow(hwnd);
        SetTimer(hwnd, 1, FRAME_MS, std::ptr::null_mut());

        let mut msg = Msg {
            hwnd: std::ptr::null_mut(),
            message: 0,
            w_param: 0,
            l_param: 0,
            time: 0,
            pt: Point::default(),
            private: 0,
        };
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        APP.with(|cell| *cell.borrow_mut() = None);
        Ok(())
    }
}

/// Paint the very same frame into an offscreen DIB and write a PNG. Used for
/// review and for the screenshots that go into issues and docs.
fn screenshot(init: &Init, path: &std::path::Path) -> Result<(), String> {
    let mut app = App::new(init, std::ptr::null_mut(), 1.0)?;
    app.state.width = DESIGN_WIDTH;
    app.state.height = DESIGN_HEIGHT;
    app.state.page = init
        .page
        .as_deref()
        .and_then(Page::from_id)
        .unwrap_or(app.state.page);
    if app.state.page == Page::Scenes {
        app.state.ensure_thumbs();
    }
    let width = DESIGN_WIDTH as i32;
    let height = DESIGN_HEIGHT as i32;
    if !app.buffer.ensure(width, height) {
        return Err("创建离屏缓冲失败".into());
    }
    app.draw(app.buffer.dc, 1.0);

    let pixels = app.buffer.rgba_pixels();
    let canvas = Canvas::from_rgba(width as u32, height as u32, pixels)
        .ok_or_else(|| "离屏像素数量不符".to_string())?;
    let png = canvas.encode_png().map_err(|error| error.to_string())?;
    std::fs::write(path, png).map_err(|error| format!("写入 {} 失败: {error}", path.display()))?;
    println!("已写入 {} ({}x{})", path.display(), width, height);
    Ok(())
}
