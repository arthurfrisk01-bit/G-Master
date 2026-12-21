// Shell: window chrome, navigation, shared state and the polling loops.
import {
  api,
  isMock,
  winControl,
  type Bootstrap,
  type Metrics,
  type RuntimeStatus,
  type Settings,
} from "./api";
import {
  pollCommunity,
  renderCommunity,
  renderDevices,
  renderOverview,
  renderScenes,
  renderSettings,
  type PageContext,
} from "./pages";

export type Page = "overview" | "scenes" | "devices" | "community" | "settings";

export interface AppState {
  boot: Bootstrap;
  metrics: Metrics | null;
  runtime: RuntimeStatus;
  settings: Settings;
  page: Page;
  previewUrl: string | null;
  previewBusy: boolean;
}

const state: AppState = {
  boot: null as unknown as Bootstrap,
  metrics: null,
  runtime: null as unknown as RuntimeStatus,
  settings: null as unknown as Settings,
  page: "overview",
  previewUrl: null,
  previewBusy: false,
};

const view = document.getElementById("view")!;
const nav = document.getElementById("nav")!;
const toastRoot = document.getElementById("toast-root")!;
const scrollPositions: Partial<Record<Page, number>> = {};

const context: PageContext = {
  state,
  toast,
  setPage,
  saveSettings,
  startRuntime,
  stopRuntime,
  refreshDevices,
  refreshPreview,
  refreshMetrics,
  setTheme,
  setScene,
};

export function toast(message: string, kind: "info" | "error" = "info"): void {
  const node = document.createElement("div");
  node.className = `toast ${kind === "error" ? "error" : ""}`;
  node.textContent = message;
  toastRoot.appendChild(node);
  window.setTimeout(() => node.remove(), 3600);
}

function setPage(page: Page): void {
  scrollPositions[state.page] = view.scrollTop;
  state.page = page;
  for (const button of nav.querySelectorAll<HTMLButtonElement>(".nav-item")) {
    button.classList.toggle("active", button.dataset.page === page);
  }
  render();
  view.scrollTop = scrollPositions[page] ?? 0;
}

function render(): void {
  view.innerHTML = "";
  const root = document.createElement("div");
  root.className = "page";
  // Attach before rendering: page renderers wire listeners by id, and those
  // elements must already be in the document.
  view.appendChild(root);
  switch (state.page) {
    case "overview":
      renderOverview(root, context);
      break;
    case "scenes":
      renderScenes(root, context);
      break;
    case "devices":
      renderDevices(root, context);
      break;
    case "community":
      renderCommunity(root, context);
      break;
    case "settings":
      renderSettings(root, context);
      break;
  }
}

// ------------------------------------------------------------------ actions
async function saveSettings(partial: Partial<Settings>, quiet = false): Promise<void> {
  const next = { ...state.settings, ...partial };
  try {
    state.settings = await api.saveSettings(next);
    state.boot.settings = state.settings;
    syncRuntimeChrome();
    if (!quiet) toast("设置已保存");
    await refreshPreview();
  } catch (error) {
    toast(String(error), "error");
  }
}

async function setScene(scene: string): Promise<void> {
  state.settings.scene = scene;
  await saveSettings({ scene }, true);
  render();
}

async function setTheme(theme: string): Promise<void> {
  await saveSettings({ theme }, true);
  render();
}

async function startRuntime(): Promise<void> {
  const { scene, quality } = state.settings;
  const fps = Math.min(60, Math.max(1, state.settings.fps));
  try {
    state.runtime = await api.runtimeStart(scene, fps, quality);
    syncRuntimeChrome();
    toast("推流已启动");
  } catch (error) {
    toast(String(error), "error");
  }
}

async function stopRuntime(): Promise<void> {
  try {
    state.runtime = await api.runtimeStop();
    syncRuntimeChrome();
    toast("推流已停止");
  } catch (error) {
    toast(String(error), "error");
  }
}

async function refreshDevices(): Promise<void> {
  try {
    const devices = await api.refreshDevices();
    state.boot.devices = devices;
    if (state.page === "devices" || state.page === "overview") render();
    toast("设备列表已刷新");
  } catch (error) {
    toast(String(error), "error");
  }
}

async function refreshMetrics(): Promise<void> {
  try {
    state.metrics = await api.metrics();
    if (state.page === "overview") updateMetricsDom();
  } catch {
    /* transient; next poll retries */
  }
}

let previewTimer = 0;
async function refreshPreview(): Promise<void> {
  if (state.previewBusy) return;
  const width = state.settings.width || 480;
  const height = state.settings.height || 480;
  const token = ++previewTimer;
  state.previewBusy = true;
  try {
    const preview = await api.preview(state.settings.scene, state.settings.theme, width, height);
    if (token !== previewTimer) return;
    state.previewUrl = preview.dataUrl;
    state.previewBusy = false;
    paintPreview(preview.dataUrl, preview.renderMs);
  } catch (error) {
    state.previewBusy = false;
    toast(String(error), "error");
  }
}

function paintPreview(url: string, renderMs?: number): void {
  const image = document.getElementById("preview-img") as HTMLImageElement | null;
  if (image) {
    image.src = url;
    image.hidden = false;
  }
  const stage = document.querySelector(".preview-stage .placeholder");
  if (stage) stage.remove();
  const badge = document.getElementById("render-ms");
  if (badge && renderMs !== undefined) badge.textContent = `${renderMs.toFixed(1)} ms`;
  const modalImage = document.getElementById("lightbox-img") as HTMLImageElement | null;
  if (modalImage) modalImage.src = url;
}

function syncRuntimeChrome(): void {
  const running = Boolean(state.runtime?.running);
  const pill = document.getElementById("titlebar-status")!;
  const text = document.getElementById("titlebar-status-text")!;
  const sidebar = document.getElementById("sidebar-runtime")!;
  const label = document.getElementById("runtime-label")!;
  const meta = document.getElementById("runtime-meta")!;
  const toggle = document.getElementById("runtime-toggle") as HTMLButtonElement;
  pill.classList.toggle("live", running);
  sidebar.classList.toggle("live", running);
  text.textContent = running ? "推流中" : "待机";
  label.textContent = running ? "运行时 · 推流中" : "运行时待机";
  meta.textContent = running
    ? `${state.runtime.fps.toFixed(1)} fps · ${formatCount(state.runtime.frames)} 帧 · ${formatDuration(state.runtime.uptimeSecs)}`
    : `${state.settings.fps} fps · ${state.settings.width}×${state.settings.height}`;
  toggle.textContent = running ? "停止推流" : "启动推流";
  toggle.classList.toggle("danger", running);
}

function updateMetricsDom(): void {
  const metrics = state.metrics;
  if (!metrics) return;
  setText("metric-cpu", metrics.cpu.toFixed(1));
  setText("metric-gpu", `${metrics.gpu.toFixed(0)}%`);
  setText("metric-mem", `${metrics.memUsed.toFixed(1)} / ${metrics.memTotal.toFixed(0)} GiB`);
  setText("metric-net", `↓${metrics.netDown.toFixed(1)} ↑${metrics.netUp.toFixed(1)}`);
  setText("metric-fan", metrics.fanRpm ? `${metrics.fanRpm} RPM` : "--");
  setBar("bar-fan", metrics.fanRpm ? Math.min(100, metrics.fanRpm / 25) : 0);
  setText("metric-cpu-temp", metrics.cpuTemp > 0 ? `${metrics.cpuTemp.toFixed(0)}°C` : "--");
  setText("metric-gpu-temp", metrics.gpuTemp > 0 ? `${metrics.gpuTemp.toFixed(0)}°C` : "--");
  setBar("bar-mem", metrics.memTotal ? (metrics.memUsed / metrics.memTotal) * 100 : 0);
  setBar("bar-gpu", metrics.gpu);
  drawSpark("spark-cpu", metrics.cpuHistory);
}

function setText(id: string, text: string): void {
  const node = document.getElementById(id);
  if (node) node.textContent = text;
}

function setBar(id: string, percent: number): void {
  const node = document.getElementById(id);
  if (node) node.style.width = `${Math.max(0, Math.min(100, percent))}%`;
}

export function drawSpark(id: string, values: number[], color = "#2ee6c5"): void {
  const canvas = document.getElementById(id) as HTMLCanvasElement | null;
  if (!canvas || values.length < 2) return;
  const ratio = window.devicePixelRatio || 1;
  const width = canvas.clientWidth || 240;
  const height = canvas.clientHeight || 64;
  canvas.width = width * ratio;
  canvas.height = height * ratio;
  const ctx = canvas.getContext("2d")!;
  ctx.scale(ratio, ratio);
  ctx.clearRect(0, 0, width, height);
  const max = Math.max(...values, 1);
  const min = Math.min(...values, 0);
  const span = Math.max(max - min, 1);
  const points = values.map((value, index) => ({
    x: (index / (values.length - 1)) * width,
    y: height - 6 - ((value - min) / span) * (height - 12),
  }));
  const gradient = ctx.createLinearGradient(0, 0, 0, height);
  gradient.addColorStop(0, `${color}44`);
  gradient.addColorStop(1, `${color}00`);
  ctx.beginPath();
  ctx.moveTo(points[0].x, height);
  for (const point of points) ctx.lineTo(point.x, point.y);
  ctx.lineTo(points[points.length - 1].x, height);
  ctx.closePath();
  ctx.fillStyle = gradient;
  ctx.fill();
  ctx.beginPath();
  points.forEach((point, index) => (index === 0 ? ctx.moveTo(point.x, point.y) : ctx.lineTo(point.x, point.y)));
  ctx.strokeStyle = color;
  ctx.lineWidth = 1.6;
  ctx.lineJoin = "round";
  ctx.stroke();
  const last = points[points.length - 1];
  ctx.beginPath();
  ctx.arc(last.x - 1, last.y, 2.4, 0, Math.PI * 2);
  ctx.fillStyle = color;
  ctx.fill();
}

function formatCount(value: number): string {
  return value.toLocaleString("zh-CN");
}

export function formatDuration(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds));
  const minutes = Math.floor(total / 60);
  const rest = total % 60;
  return minutes > 0 ? `${minutes} 分 ${rest} 秒` : `${rest} 秒`;
}

// ------------------------------------------------------------------- events
function wireChrome(): void {
  document.getElementById("resize-grip")!.addEventListener("pointerdown", (event) => {
    if (isMock()) return;
    event.preventDefault();
    const startX = event.clientX;
    const startY = event.clientY;
    const startWidth = window.innerWidth;
    const startHeight = window.innerHeight;
    let frame = 0;
    const move = (next: PointerEvent) => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        void window.__TAURI__!.core.invoke("win_resize", {
          width: startWidth + (next.clientX - startX),
          height: startHeight + (next.clientY - startY),
        });
      });
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  });
  window.addEventListener("keydown", (event) => {
    if (!event.ctrlKey || event.altKey || event.metaKey) return;
    const page = (
      { "1": "overview", "2": "scenes", "3": "devices", "4": "community", "5": "settings" } as Record<
        string,
        Page
      >
    )[event.key];
    if (page) {
      event.preventDefault();
      setPage(page);
    }
  });
  document.getElementById("win-min")!.addEventListener("click", () => winControl("minimize"));
  document.getElementById("win-max")!.addEventListener("click", () => winControl("maximize"));
  document.getElementById("win-close")!.addEventListener("click", () => {
    void api.quit();
  });
  document.getElementById("titlebar")!.addEventListener("dblclick", () => winControl("maximize"));
  nav.addEventListener("click", (event) => {
    const button = (event.target as HTMLElement).closest<HTMLButtonElement>(".nav-item");
    if (button?.dataset.page) setPage(button.dataset.page as Page);
  });
  document.getElementById("runtime-toggle")!.addEventListener("click", () => {
    void (state.runtime?.running ? stopRuntime() : startRuntime());
  });
}

async function pollRuntime(): Promise<void> {
  try {
    const status = await api.runtimeStatus();
    const previousError = state.runtime?.lastError ?? null;
    const changed = status.running !== state.runtime?.running || status.frames !== state.runtime?.frames;
    state.runtime = status;
    if (status.lastError && status.lastError !== previousError) {
      toast(status.lastError, "error");
    }
    if (changed) {
      syncRuntimeChrome();
      if (state.page === "overview") {
        setText("stat-runtime-frames", formatCount(status.frames));
        const badge = document.getElementById("runtime-state-badge");
        if (badge) badge.textContent = status.running ? "运行中" : "待机";
      }
    }
  } catch {
    /* retry next tick */
  }
}

async function pollLogs(): Promise<void> {
  if (state.page !== "settings") return;
  const node = document.getElementById("runtime-logs");
  if (!node) return;
  try {
    const logs = await api.runtimeLogs();
    // The host keeps the last N lines, so once the buffer is full its length
    // stops changing while the content keeps scrolling. Compare the tail as
    // well, otherwise the pane freezes at exactly 300 lines.
    const signature = `${logs.length}:${logs[logs.length - 1] ?? ""}`;
    if (signature === node.dataset.signature) return;
    node.dataset.signature = signature;
    node.innerHTML = logs.length
      ? logs.map((line) => `<div class="${/错误|失败|error|Error|超时/.test(line) ? "err" : ""}">${escapeLog(line)}</div>`).join("")
      : "（暂无日志）";
    node.scrollTop = node.scrollHeight;
  } catch {
    /* transient */
  }
}

function escapeLog(text: string): string {
  return text.replace(/[&<>"']/g, (char) =>
    char === "&" ? "&amp;" : char === "<" ? "&lt;" : char === ">" ? "&gt;" : char === '"' ? "&quot;" : "&#39;"
  );
}

// --------------------------------------------------------------------- boot
async function main(): Promise<void> {
  wireChrome();
  try {
    state.boot = await api.bootstrap();
  } catch (error) {
    view.innerHTML = `<div class="empty"><strong>无法连接宿主</strong>${String(error)}</div>`;
    return;
  }
  state.settings = state.boot.settings;
  state.runtime = state.boot.runtime;
  state.previewUrl = null;

  if (isMock()) {
    const note = document.createElement("div");
    note.className = "toast";
    note.textContent = "浏览器预览模式：界面可用，数据为演示值";
    toastRoot.appendChild(note);
    window.setTimeout(() => note.remove(), 5000);
  }

  syncRuntimeChrome();
  setPage("overview");

  // Polling is cheap now — the shell serves a cached metrics sample — but the
  // preview still renders and PNG-encodes a full frame, so keep it near 1 fps
  // and stop every loop while the window is hidden or minimised.
  window.setInterval(() => {
    if (!document.hidden) void pollRuntime();
  }, 1000);
  window.setInterval(() => {
    if (!document.hidden) void refreshMetrics();
  }, 1200);
  window.setInterval(() => {
    if (!document.hidden) void pollLogs();
  }, 2000);
  window.setInterval(() => {
    if (!document.hidden) void pollCommunity(context);
  }, 700);
  window.setInterval(() => {
    if (state.page === "overview" && !document.hidden) void refreshPreview();
  }, 1000);
  void refreshMetrics();
  void refreshPreview();
}

void main();
