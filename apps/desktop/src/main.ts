import { streamLabel } from "./api";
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
  renderSettings,
  type PageContext,
} from "./pages";

import { renderOverview, updateOverview } from "./overview";
import { renderHardware, needsPreview, previewSettings, showDevices, syncHardware } from "./hardware";

export type Page = "overview" | "devices" | "community" | "settings";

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
};

export function toast(message: string, kind: "info" | "error" = "info"): void {
  const node = document.createElement("div");
  node.className = `toast ${kind === "error" ? "error" : ""}`;
  node.textContent = message;
  toastRoot.appendChild(node);
  window.setTimeout(() => node.remove(), 3600);
}

function setPage(page: Page, filter?: string): void {
  if (!state.boot) return;
  if (page === "devices") showDevices(filter);
  ++previewTimer;
  scrollPositions[state.page] = view.scrollTop;
  state.page = page;
  for (const button of nav.querySelectorAll<HTMLButtonElement>(".nav-item")) {
    button.classList.toggle("active", button.dataset.page === page);
  }
  render();
  view.scrollTop = filter ? 0 : scrollPositions[page] ?? 0;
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
    case "devices":
      renderHardware(root, context);
      break;
    case "community":
      renderCommunity(root, context);
      break;
    case "settings":
      renderSettings(root, context);
      applyAppearance(document.documentElement.dataset.appearance === "dark");
      break;
  }
}

// ------------------------------------------------------------------ actions
// IPC replaces the entire settings object. Merge each edit only after the
// previous write has returned its validated settings.
let pendingSave = Promise.resolve();
function saveSettings(partial: Partial<Settings>, quiet = false): Promise<void> {
  pendingSave = pendingSave.then(() => persistSettings(partial, quiet));
  return pendingSave;
}

async function persistSettings(partial: Partial<Settings>, quiet: boolean): Promise<void> {
  const next = { ...state.settings, ...partial };
  try {
    state.settings = await api.saveSettings(next);
    state.boot.settings = state.settings;
    syncRuntimeChrome();
    if (!quiet) toast("设置已保存");
    ++previewTimer;
    void refreshPreview();
  } catch (error) {
    toast(String(error), "error");
  }
}

async function startRuntime(): Promise<void> {
  const { scene, quality } = state.settings;
  const fps = Math.min(60, Math.max(1, state.settings.fps));
  try {
    state.runtime = await api.runtimeStart(scene, fps, quality);
    syncRuntimeChrome();
    toast(streamLabel(state.runtime));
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
    updateOverview(state);
  } catch {
    /* transient; next poll retries */
  }
}

let previewTimer = 0;
async function refreshPreview(): Promise<void> {
  if (state.previewBusy || state.page !== "devices" || !needsPreview() || document.hidden) return;
  const settings = previewSettings(context);
  const width = settings.width || 480;
  const height = settings.height || 480;
  const scene = document.querySelector<HTMLSelectElement>("#hw-scene");
  const theme = document.querySelector<HTMLSelectElement>("#hw-theme");
  if (!scene || !theme) return;
  const selectedScene = scene.value;
  const selectedTheme = theme.value;
  const token = ++previewTimer;
  state.previewBusy = true;
  try {
    const quality = document.querySelector<HTMLInputElement>("#hw-quality")?.valueAsNumber ?? state.settings.quality;
    const preview = await api.preview(selectedScene, selectedTheme, width, height, quality);
    if (token !== previewTimer || !scene.isConnected || scene.value !== selectedScene || theme.value !== selectedTheme) return;
    state.previewUrl = preview.dataUrl;
    paintPreview(preview.dataUrl, preview.renderMs);
  } catch (error) {
    if (token === previewTimer) toast(String(error), "error");
  } finally {
    state.previewBusy = false;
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
  const running = Boolean(state.runtime?.running && state.runtime.frames);
  const pill = document.getElementById("titlebar-status")!;
  const text = document.getElementById("titlebar-status-text")!;
  pill.classList.toggle("live", running);
  text.textContent = streamLabel(state.runtime);
  if (state.page === "devices") syncHardware(context);
}

const appearanceKey = "gm.ui.appearance";
function applyAppearance(dark: boolean): void {
  document.documentElement.dataset.appearance = dark ? "dark" : "light";
  document.getElementById("appearance")!.setAttribute("aria-pressed", String(dark));
  document.getElementById("setting-dark")?.classList.toggle("on", dark);
}

function toggleAppearance(): void {
  const dark = document.documentElement.dataset.appearance !== "dark";
  applyAppearance(dark);
  localStorage.setItem(appearanceKey, dark ? "dark" : "light");
}

// events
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
      { "1": "overview", "2": "devices", "3": "community", "4": "settings" } as Record<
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
  document.getElementById("titlebar")!.addEventListener("dblclick", (e) => {
    if (!(e.target as Element).closest("button")) winControl("maximize");
  });
  nav.addEventListener("click", (event) => {
    const button = (event.target as HTMLElement).closest<HTMLButtonElement>(".nav-item");
    if (button?.dataset.page) setPage(button.dataset.page as Page);
  });
  applyAppearance(localStorage.getItem(appearanceKey) === "dark");
  document.getElementById("appearance")!.addEventListener("click", toggleAppearance);
  view.addEventListener("click", (event) => {
    const target = event.target as Element;
    if (target.closest("#setting-dark")) toggleAppearance();
    const button = target.closest<HTMLElement>("[data-devices]");
    if (button) setPage("devices", button.dataset.devices);
  });
}

async function pollRuntime(): Promise<void> {
  try {
    const status = await api.runtimeStatus();
    const previousError = state.runtime?.lastError ?? null;
    const changed = status.desired !== state.runtime?.desired || status.running !== state.runtime?.running || status.frames !== state.runtime?.frames;
    state.runtime = status;
    if (status.lastError && status.lastError !== previousError) {
      toast(status.lastError, "error");
    }
    if (changed) syncRuntimeChrome();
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
    view.innerHTML = `<div class="empty"><strong>无法连接宿主</strong></div>`;
    view.firstElementChild?.append(String(error));
    return;
  }
  state.settings = state.boot.settings;
  state.runtime = state.boot.runtime;
  state.previewUrl = null;


  syncRuntimeChrome();
  setPage("overview");

  // Keep WebView polling separate from the background stream.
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
    void refreshPreview();
  }, 1000);
  void refreshMetrics();
}

void main();
