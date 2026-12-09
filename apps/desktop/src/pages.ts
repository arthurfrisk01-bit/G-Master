// Page renderers. Each one fills a `.page` element and wires its own events.

import { api, type Device, type Settings } from "./api";
import type { AppState } from "./main";

export interface PageContext {
  state: AppState;
  toast: (message: string, kind?: "info" | "error") => void;
  setPage: (page: "overview" | "scenes" | "devices" | "settings") => void;
  saveSettings: (partial: Partial<Settings>, quiet?: boolean) => Promise<void>;
  startRuntime: () => Promise<void>;
  stopRuntime: () => Promise<void>;
  refreshDevices: () => Promise<void>;
  refreshPreview: () => Promise<void>;
  refreshMetrics: () => Promise<void>;
  setTheme: (theme: string) => Promise<void>;
  setScene: (scene: string) => Promise<void>;
}

const SCENE_LABELS: Record<string, string> = {
  dashboard: "仪表盘",
  minimal: "极简",
  clock: "时钟",
  compact: "紧凑",
  dual: "双栏",
  pixel: "像素",
};

const SCENE_NOTES: Record<string, string> = {
  dashboard: "CPU / 内存 / 网络全景，适合主屏",
  minimal: "只保留一个数字，远看也清楚",
  clock: "时间、日期与运行时长",
  compact: "小尺寸下的紧凑布局",
  dual: "左右分栏，适合宽屏面板",
  pixel: "像素风大字号，复古显示",
};

const THEME_LABELS: Record<string, string> = { dark: "深色", midnight: "午夜" };
const THEME_SWATCH: Record<string, string> = { dark: "#2ee6c5", midnight: "#b39bff" };

const sceneLabel = (id: string) => SCENE_LABELS[id] ?? id;
const themeLabel = (id: string) => THEME_LABELS[id] ?? id;

function escapeHtml(text: string): string {
  return text.replace(/[&<>"']/g, (char) => {
    switch (char) {
      case "&":
        return "&amp;";
      case "<":
        return "&lt;";
      case ">":
        return "&gt;";
      case '"':
        return "&quot;";
      default:
        return "&#39;";
    }
  });
}

function head(title: string, subtitle: string, actions = ""): string {
  return `<div class="page-head"><div><h1>${title}</h1><p>${subtitle}</p></div>${
    actions ? `<div class="page-actions">${actions}</div>` : ""
  }</div>`;
}

function formatUptime(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  if (hours > 0) return `${hours} 小时 ${minutes} 分`;
  return `${minutes} 分 ${total % 60} 秒`;
}

// ------------------------------------------------------------------ overview
export function renderOverview(root: HTMLElement, ctx: PageContext): void {
  const { state } = ctx;
  const running = Boolean(state.runtime?.running);
  const scene = state.settings.scene;
  const theme = state.settings.theme;
  const devices = state.boot.devices;
  const claimed = devices.filter((device) => device.driver).length;

  root.innerHTML = `
    ${head(
      "概览",
      "面板预览、系统指标与运行时状态，一屏掌握",
      `<button class="btn ghost" id="action-refresh">${icon("refresh")}刷新</button>
       <button class="btn primary" id="action-runtime">${running ? icon("stop") + "停止推流" : icon("play") + "启动推流"}</button>`
    )}
    <div class="grid">
      <section class="card preview-card span-7">
        <div class="card-head">
          <span class="card-title">面板预览</span>
          <span class="badge">${state.settings.width} × ${state.settings.height}</span>
          <span class="spacer"></span>
          <span class="chip" id="render-ms">—</span>
        </div>
        <div class="preview-stage" id="preview-stage">
          ${
            state.previewUrl
              ? `<img id="preview-img" alt="面板预览" src="${state.previewUrl}" />`
              : `<img id="preview-img" alt="面板预览" hidden /><div class="placeholder"><div class="spinner"></div></div>`
          }
        </div>
        <div class="preview-foot">
          <div>
            <div class="preview-name">${sceneLabel(scene)}</div>
            <div class="preview-desc">${SCENE_NOTES[scene] ?? scene} · ${themeLabel(theme)}主题</div>
          </div>
          <span class="spacer" style="flex:1"></span>
          <span class="chip accent">${state.settings.fps} fps</span>
          <span class="chip violet">${escapeHtml(state.settings.theme)}</span>
        </div>
      </section>

      <section class="card span-5">
        <div class="card-head">
          <span class="card-title">实时指标</span>
          ${state.metrics?.demo ? `<span class="badge demo">DEMO</span>` : ""}
          <span class="spacer"></span>
          <span class="card-sub">每秒刷新</span>
        </div>
        <div class="metric-hero">
          <div>
            <div class="metric-big"><span id="metric-cpu">${state.metrics ? state.metrics.cpu.toFixed(1) : "--"}</span><small>%</small></div>
            <div class="card-sub" style="margin-top:6px">CPU 占用 <span id="metric-cpu-temp">${
              state.metrics && state.metrics.cpuTemp > 0 ? `${state.metrics.cpuTemp.toFixed(0)}°C` : "--"
            }</span></div>
          </div>
          <canvas class="spark" id="spark-cpu"></canvas>
        </div>
        <div class="metric-rows">
          <div class="metric-row">
            ${icon("gpu")}<span class="label">GPU</span>
            <div class="bar"><i id="bar-gpu" style="width:${state.metrics?.gpu ?? 0}%"></i></div>
            <span class="value" id="metric-gpu">${state.metrics ? `${state.metrics.gpu.toFixed(0)}%` : "--"}</span>
            <span class="value" id="metric-gpu-temp">${
              state.metrics && state.metrics.gpuTemp > 0 ? `${state.metrics.gpuTemp.toFixed(0)}°C` : "--"
            }</span>
          </div>
          <div class="metric-row">
            ${icon("memory")}<span class="label">内存</span>
            <div class="bar"><i id="bar-mem" style="width:${
              state.metrics?.memTotal ? (state.metrics.memUsed / state.metrics.memTotal) * 100 : 0
            }%"></i></div>
            <span class="value" id="metric-mem">${
              state.metrics ? `${state.metrics.memUsed.toFixed(1)} / ${state.metrics.memTotal.toFixed(0)} GiB` : "--"
            }</span>
          </div>
          <div class="metric-row">
            ${icon("fan")}<span class="label">风扇</span>
            <div class="bar"><i id="bar-fan" style="width:${
              state.metrics && state.metrics.fanRpm ? Math.min(100, state.metrics.fanRpm / 25) : 0
            }%"></i></div>
            <span class="value" id="metric-fan">${state.metrics && state.metrics.fanRpm ? `${state.metrics.fanRpm} RPM` : "--"}</span>
          </div>
          <div class="metric-row">
            ${icon("network")}<span class="label">网络</span>
            <div class="bar"><i style="width:42%"></i></div>
            <span class="value" id="metric-net">${
              state.metrics ? `↓${state.metrics.netDown.toFixed(1)} ↑${state.metrics.netUp.toFixed(1)}` : "--"
            }</span>
          </div>
        </div>
        <div class="stat-foot" style="margin-top:14px">
          <span>运行时长 ${state.metrics ? formatUptime(state.metrics.uptimeSecs) : "--"}</span>
          <span>${state.boot.demoMetrics ? "演示数据" : "系统 API"}</span>
        </div>
      </section>

      <section class="card stat-card span-4">
        <div class="stat-head"><span class="stat-icon accent">${icon("plug")}</span>驱动插件</div>
        <div class="stat-value">${state.boot.drivers.length}<small>个已注册</small></div>
        <div class="stat-foot"><span>${state.boot.drivers.length ? escapeHtml(state.boot.drivers.join(" · ")) : "未安装驱动"}</span></div>
      </section>

      <section class="card stat-card span-4">
        <div class="stat-head"><span class="stat-icon violet">${icon("usb")}</span>USB 设备</div>
        <div class="stat-value">${devices.length}<small>台已枚举</small></div>
        <div class="stat-foot"><span>${claimed} 台被驱动认领</span><span>${devices.length ? "点击设备页查看" : "未发现设备"}</span></div>
      </section>

      <section class="card stat-card span-4">
        <div class="stat-head"><span class="stat-icon">${icon("activity")}</span>运行时</div>
        <div class="stat-value" id="stat-runtime-frames">${running ? state.runtime.frames.toLocaleString("zh-CN") : "待机"}</div>
        <div class="stat-foot"><span>${running ? `${state.runtime.fps.toFixed(1)} fps` : "未推流"}</span><span>${running ? formatUptime(state.runtime.uptimeSecs) : `${state.settings.fps} fps 目标`}</span></div>
      </section>
    </div>
  `;

  document.getElementById("action-refresh")!.addEventListener("click", () => void ctx.refreshDevices());
  document.getElementById("action-runtime")!.addEventListener("click", () => {
    void (running ? ctx.stopRuntime() : ctx.startRuntime()).then(() => renderOverview(root, ctx));
  });
  document.getElementById("preview-img")?.addEventListener("click", () => openLightbox(state));
  root.querySelector(".preview-foot .btn")?.addEventListener("click", () => ctx.setPage("scenes"));

  if (state.metrics) {
    const { drawSpark } = sparkModule();
    drawSpark("spark-cpu", state.metrics.cpuHistory);
  }
}

function openLightbox(state: AppState): void {
  if (!state.previewUrl) return;
  const overlay = document.createElement("div");
  overlay.style.cssText =
    "position:fixed;inset:0;z-index:80;display:grid;place-items:center;background:rgba(4,6,9,.82);backdrop-filter:blur(6px);cursor:zoom-out";
  overlay.innerHTML = `<img id="lightbox-img" src="${state.previewUrl}" style="max-width:82vw;max-height:82vh;border-radius:14px;box-shadow:0 30px 80px rgba(0,0,0,.6)" />`;
  overlay.addEventListener("click", () => overlay.remove());
  document.body.appendChild(overlay);
}

// Sparkline lives in main.ts; imported lazily to avoid a circular value import.
let cachedSpark: ((id: string, values: number[]) => void) | null = null;
function sparkModule(): { drawSpark: (id: string, values: number[]) => void } {
  if (!cachedSpark) {
    cachedSpark = (id, values) => {
      const canvas = document.getElementById(id) as HTMLCanvasElement | null;
      if (!canvas || values.length < 2) return;
      const ratio = window.devicePixelRatio || 1;
      const width = canvas.clientWidth || 240;
      const height = canvas.clientHeight || 64;
      canvas.width = width * ratio;
      canvas.height = height * ratio;
      const context = canvas.getContext("2d")!;
      context.scale(ratio, ratio);
      context.clearRect(0, 0, width, height);
      const max = Math.max(...values, 1);
      const min = Math.min(...values, 0);
      const span = Math.max(max - min, 1);
      const color = "#2ee6c5";
      const points = values.map((value, index) => ({
        x: (index / (values.length - 1)) * width,
        y: height - 6 - ((value - min) / span) * (height - 12),
      }));
      const gradient = context.createLinearGradient(0, 0, 0, height);
      gradient.addColorStop(0, `${color}55`);
      gradient.addColorStop(1, `${color}00`);
      context.beginPath();
      context.moveTo(points[0].x, height);
      for (const point of points) context.lineTo(point.x, point.y);
      context.lineTo(points[points.length - 1].x, height);
      context.closePath();
      context.fillStyle = gradient;
      context.fill();
      context.beginPath();
      points.forEach((point, index) => (index === 0 ? context.moveTo(point.x, point.y) : context.lineTo(point.x, point.y)));
      context.strokeStyle = color;
      context.lineWidth = 1.6;
      context.stroke();
      const last = points[points.length - 1];
      context.beginPath();
      context.arc(last.x - 1, last.y, 2.4, 0, Math.PI * 2);
      context.fillStyle = color;
      context.fill();
    };
  }
  return { drawSpark: cachedSpark };
}

// -------------------------------------------------------------------- scenes
export function renderScenes(root: HTMLElement, ctx: PageContext): void {
  const { state } = ctx;
  const themes = state.boot.themes;

  root.innerHTML = `
    ${head("场景", "选择面板上显示的内容，切换即时生效", `<button class="btn primary" id="scene-push">${icon("play")}用此场景推流</button>`)}
    <div class="theme-row">
      ${themes
        .map(
          (theme) => `
        <button class="theme-chip ${theme === state.settings.theme ? "active" : ""}" data-theme="${escapeHtml(theme)}">
          <span class="swatch" style="background:${THEME_SWATCH[theme] ?? "#9d8cff"}"></span>${themeLabel(theme)}
        </button>`
        )
        .join("")}
      <span class="spacer" style="flex:1"></span>
      <span class="chip">${state.settings.width} × ${state.settings.height}</span>
      <span class="chip accent">${state.settings.fps} fps</span>
    </div>
    <div class="scene-grid">
      ${state.boot.scenes
        .map(
          (scene) => `
        <button class="scene-card ${scene === state.settings.scene ? "active" : ""}" data-scene="${escapeHtml(scene)}">
          <div class="scene-thumb" data-thumb="${escapeHtml(scene)}"><div class="spinner"></div></div>
          <div class="scene-meta">
            <span class="scene-name">${sceneLabel(scene)}</span>
            <span class="scene-tag">${escapeHtml(scene)}</span>
          </div>
        </button>`
        )
        .join("")}
    </div>
  `;

  root.querySelectorAll<HTMLButtonElement>(".theme-chip").forEach((chip) => {
    chip.addEventListener("click", () => void ctx.setTheme(chip.dataset.theme!));
  });
  root.querySelectorAll<HTMLButtonElement>(".scene-card").forEach((card) => {
    card.addEventListener("click", () => void ctx.setScene(card.dataset.scene!));
  });
  document.getElementById("scene-push")!.addEventListener("click", () => void ctx.startRuntime().then(() => ctx.setPage("overview")));

  // Thumbnails: rendered by the same engine as the panel, one at a time.
  void (async () => {
    for (const scene of state.boot.scenes) {
      try {
        const preview = await api.preview(scene, state.settings.theme, 256, 256);
        const holder = root.querySelector<HTMLElement>(`[data-thumb="${CSS.escape(scene)}"]`);
        if (!holder) continue;
        holder.innerHTML = `<img src="${preview.dataUrl}" alt="${escapeHtml(scene)}" />`;
      } catch {
        /* leave placeholder */
      }
    }
  })();
}

// ------------------------------------------------------------------- devices
export function renderDevices(root: HTMLElement, ctx: PageContext): void {
  const { state } = ctx;
  const devices = state.boot.devices;

  root.innerHTML = `
    ${head(
      "设备",
      "已枚举的 USB 设备与认领它们的驱动插件；驱动全部来自 plugins/ 下的 sidecar",
      `<button class="btn ghost" id="device-refresh">${icon("refresh")}重新扫描</button>`
    )}
    <div class="grid">
      <section class="card span-12">
        <div class="card-head">
          <span class="card-title">USB 设备</span>
          <span class="badge">${devices.length}</span>
          <span class="spacer"></span>
          <span class="card-sub">${state.boot.os === "windows" ? "WinUSB" : "nusb"}</span>
        </div>
        ${
          devices.length
            ? `<table class="table">
                <thead><tr><th>设备</th><th>VID / PID</th><th>驱动</th><th>置信度</th><th>总线</th><th>速率</th></tr></thead>
                <tbody>${devices.map(deviceRow).join("")}</tbody>
              </table>`
            : `<div class="empty"><strong>没有发现 USB 设备</strong>插上显示面板后点「重新扫描」；驱动插件需声明对应的 VID / PID</div>`
        }
      </section>

      <section class="card span-6">
        <div class="card-head"><span class="card-title">驱动插件</span><span class="badge">${state.boot.drivers.length}</span></div>
        ${
          state.boot.drivers.length
            ? `<div class="driver-list">${state.boot.drivers.map((driver) => `<span class="chip accent">${escapeHtml(driver)}</span>`).join("")}</div>`
            : `<div class="empty"><strong>未注册任何驱动</strong>用 <code class="mono">cooler plugin list</code> 检查插件目录</div>`
        }
        <div style="margin-top:16px" class="card-sub">插件目录</div>
        ${state.boot.pluginDirs
          .map(
            (dir) => `<div class="path-box" style="margin-top:8px"><span>${escapeHtml(dir)}</span><span class="spacer"></span>
              <button class="btn ghost small" data-open="plugins">打开</button></div>`
          )
          .join("")}
      </section>

      <section class="card span-6">
        <div class="card-head"><span class="card-title">诊断</span></div>
        ${
          state.boot.pluginErrors.length
            ? `<div class="logs">${state.boot.pluginErrors
                .map((error) => `<div class="err">${escapeHtml(error)}</div>`)
                .join("")}</div>`
            : `<div class="empty"><strong>没有插件错误</strong>清单解析、路径检查与 sidecar 构建全部通过</div>`
        }
      </section>
    </div>
  `;

  document.getElementById("device-refresh")!.addEventListener("click", () => void ctx.refreshDevices());
  root.querySelectorAll<HTMLButtonElement>("[data-open]").forEach((button) => {
    button.addEventListener("click", () => {
      void api.openPath(button.dataset.open as "plugins" | "config").catch((error) => ctx.toast(String(error), "error"));
    });
  });
}

function deviceRow(device: Device): string {
  const name = device.product || device.name || "未命名设备";
  const vendor = device.manufacturer ? `${device.manufacturer} · ` : "";
  return `<tr>
    <td><div class="device-name">${escapeHtml(name)}</div><div class="device-sub">${escapeHtml(vendor)}${escapeHtml(device.ports || "—")}</div></td>
    <td class="mono">${device.vid} / ${device.pid}</td>
    <td>${device.driver ? `<span class="chip accent">${escapeHtml(device.driver)}</span>` : `<span class="chip">无</span>`}</td>
    <td class="mono">${device.confidence ?? "—"}</td>
    <td class="mono">${escapeHtml(device.bus || "—")}</td>
    <td class="mono">${escapeHtml(device.speed || "—")}</td>
  </tr>`;
}

// ------------------------------------------------------------------ settings
export function renderSettings(root: HTMLElement, ctx: PageContext): void {
  const { state } = ctx;
  const s = state.settings;

  root.innerHTML = `
    ${head("设置", "这些选项写入配置文件，推流与预览共用同一份设置")}
    <div class="grid">
      <section class="card span-7">
        <div class="card-head"><span class="card-title">外观与推流</span><span class="spacer"></span><span class="card-sub">config.toml</span></div>
        <div class="form-row">
          <div class="form-label"><b>场景</b><span>面板上显示的内容</span></div>
          <div class="form-control">
            <select id="setting-scene">
              ${state.boot.scenes.map((scene) => `<option value="${escapeHtml(scene)}" ${scene === s.scene ? "selected" : ""}>${sceneLabel(scene)}（${escapeHtml(scene)}）</option>`).join("")}
            </select>
          </div>
        </div>
        <div class="form-row">
          <div class="form-label"><b>主题</b><span>场景配色</span></div>
          <div class="form-control">
            <select id="setting-theme">
              ${state.boot.themes.map((theme) => `<option value="${escapeHtml(theme)}" ${theme === s.theme ? "selected" : ""}>${themeLabel(theme)}（${escapeHtml(theme)}）</option>`).join("")}
            </select>
          </div>
        </div>
        <div class="form-row">
          <div class="form-label"><b>目标帧率</b><span>真机上限由面板能力决定</span></div>
          <div class="form-control"><input id="setting-fps" type="number" min="1" max="60" value="${s.fps}" /></div>
        </div>
        <div class="form-row">
          <div class="form-label"><b>JPEG 画质</b><span>越高越清晰，帧率越低</span></div>
          <div class="form-control">
            <input id="setting-quality" type="range" min="10" max="100" value="${s.quality}" />
            <span class="mono" id="quality-value">${s.quality}</span>
          </div>
        </div>
        <div class="form-row">
          <div class="form-label"><b>面板分辨率</b><span>必须与面板实际物理分辨率一致</span></div>
          <div class="form-control">
            <input id="setting-width" type="number" min="16" max="4096" value="${s.width}" style="min-width:96px" />
            <span class="card-sub">×</span>
            <input id="setting-height" type="number" min="16" max="4096" value="${s.height}" style="min-width:96px" />
          </div>
        </div>
        <div class="form-row">
          <div class="form-label"><b>保存</b><span>写入配置文件并热更新预览</span></div>
          <div class="form-control"><button class="btn primary" id="setting-save">保存设置</button></div>
        </div>
      </section>

      <section class="card span-5">
        <div class="card-head"><span class="card-title">系统</span></div>
        <div class="form-row">
          <div class="form-label"><b>登录自启</b><span>开机后静默启动并恢复推流</span></div>
          <div class="form-control"><button class="toggle ${state.boot.autostart ? "on" : ""}" id="setting-autostart" aria-label="登录自启"></button></div>
        </div>
        <div class="form-row" style="display:block">
          <div class="form-label" style="width:auto"><b>配置目录</b></div>
          <div class="path-box" style="margin-top:10px"><span>${escapeHtml(state.boot.configPath ?? "（默认位置）")}</span></div>
          <button class="btn ghost small" style="margin-top:10px" data-open="config">打开目录</button>
        </div>
        <div class="form-row" style="display:block">
          <div class="form-label" style="width:auto"><b>插件目录</b></div>
          ${state.boot.pluginDirs
            .map((dir) => `<div class="path-box" style="margin-top:10px"><span>${escapeHtml(dir)}</span></div>`)
            .join("")}
          <button class="btn ghost small" style="margin-top:10px" data-open="plugins">打开目录</button>
        </div>
      </section>

      <section class="card span-7">
        <div class="card-head">
          <span class="card-title">运行时日志</span>
          <span class="spacer"></span>
          <button class="btn ghost small" id="logs-refresh">刷新</button>
        </div>
        <div class="logs" id="runtime-logs" data-count="${state.boot.logs.length}">${state.boot.logs.length ? state.boot.logs.map((line) => `<div class="${/错误|失败|error|Error|超时/.test(line) ? "err" : ""}">${escapeHtml(line)}</div>`).join("") : "（暂无日志）"}</div>
      </section>

      <section class="card span-5">
        <div class="card-head"><span class="card-title">关于</span></div>
        <div class="form-row"><div class="form-label"><b>版本</b></div><div class="form-control mono">${state.boot.version}</div></div>
        <div class="form-row"><div class="form-label"><b>平台</b></div><div class="form-control mono">${state.boot.os} / ${state.boot.arch}</div></div>
        <div class="form-row"><div class="form-label"><b>指标来源</b></div><div class="form-control mono">${state.boot.demoMetrics ? "演示数据（无系统传感器）" : "系统 API"}</div></div>
        <div class="form-row"><div class="form-label"><b>许可</b></div><div class="form-control mono">MIT / Apache-2.0</div></div>
      </section>
    </div>
  `;

  document.getElementById("setting-quality")!.addEventListener("input", (event) => {
    document.getElementById("quality-value")!.textContent = (event.target as HTMLInputElement).value;
  });

  document.getElementById("setting-save")!.addEventListener("click", () => {
    const quality = Number((document.getElementById("setting-quality") as HTMLInputElement).value);
    void ctx.saveSettings({
      scene: (document.getElementById("setting-scene") as HTMLSelectElement).value,
      theme: (document.getElementById("setting-theme") as HTMLSelectElement).value,
      fps: Number((document.getElementById("setting-fps") as HTMLInputElement).value),
      quality,
      width: Number((document.getElementById("setting-width") as HTMLInputElement).value),
      height: Number((document.getElementById("setting-height") as HTMLInputElement).value),
    });
  });

  document.getElementById("setting-autostart")!.addEventListener("click", (event) => {
    const button = event.currentTarget as HTMLButtonElement;
    const enabled = !button.classList.contains("on");
    api
      .setAutostart(enabled)
      .then((value) => {
        button.classList.toggle("on", value);
        state.boot.autostart = value;
        ctx.toast(value ? "已开启登录自启" : "已关闭登录自启");
      })
      .catch((error) => ctx.toast(String(error), "error"));
  });

  root.querySelectorAll<HTMLButtonElement>("[data-open]").forEach((button) => {
    button.addEventListener("click", () => {
      void api.openPath(button.dataset.open as "plugins" | "config").catch((error) => ctx.toast(String(error), "error"));
    });
  });

  document.getElementById("logs-refresh")!.addEventListener("click", () => {
    void api
      .runtimeLogs()
      .then((logs) => {
        const node = document.getElementById("runtime-logs")!;
        node.innerHTML = logs.length
          ? logs.map((line) => `<div>${escapeHtml(line)}</div>`).join("")
          : "（暂无日志）";
        node.scrollTop = node.scrollHeight;
      })
      .catch((error) => ctx.toast(String(error), "error"));
  });
}

// --------------------------------------------------------------------- icons
function icon(name: string): string {
  const paths: Record<string, string> = {
    refresh: `<path d="M20 11a8 8 0 1 0-2.3 5.7"/><path d="M20 5v6h-6"/>`,
    play: `<path d="M8 5.5v13l11-6.5z"/>`,
    stop: `<rect x="6" y="6" width="12" height="12" rx="2"/>`,
    gpu: `<rect x="3" y="5" width="18" height="12" rx="2"/><path d="M7 21h10"/>`,
    memory: `<rect x="3" y="7" width="18" height="9" rx="2"/><path d="M7 16v3M12 16v3M17 16v3"/>`,
    network: `<path d="M12 20V8M7 13l5-5 5 5"/><path d="M4 20h16"/>`,
    plug: `<path d="M9 3v5M15 3v5M6 8h12v3a6 6 0 0 1-12 0z"/><path d="M12 17v4"/>`,
    usb: `<path d="M12 3v12"/><circle cx="12" cy="18" r="3"/><path d="m8 8 4-5 4 5"/>`,
    activity: `<path d="M3 12h4l3-7 4 14 3-7h4"/>`,
    fan: `<circle cx="12" cy="12" r="2"/><path d="M12 10c0-3 1-5 3-5 1.5 0 2.5 1.2 2.5 2.5 0 2-1.5 3.5-5.5 3.5zM10.6 13.2c-2.6 1.5-5 1.4-5.6-.1-.5-1.4.3-2.8 1.5-3.3 1.7-.8 3.7-.1 5.3 2.7M13.4 13.5c2.2 2 3.2 4.1 2.2 5.4-.9 1.1-2.5 1.2-3.6.5-1.5-1-2-3-1.4-6"/`,
  };
  return `<svg viewBox="0 0 24 24">${paths[name] ?? ""}</svg>`;
}
