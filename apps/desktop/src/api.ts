// Typed bridge to the Rust shell.
//
// In a real window `window.__TAURI__.core.invoke` is present. In a plain
// browser (design review via `pnpm dev`) we fall back to a small mock so the
// layout can be inspected without a Windows box; the mock never claims hardware
// — devices stay empty and every metric card shows the demo badge.

export interface Settings {
  scene: string;
  theme: string;
  fps: number;
  quality: number;
  width: number;
  height: number;
}

export interface Device {
  key: string;
  settings: Settings | null;
  name: string;
  vid: string;
  pid: string;
  manufacturer: string | null;
  product: string | null;
  serial: string | null;
  bus: string;
  ports: string;
  speed: string;
  driver: string | null;
  confidence: string | null;
  reason: string | null;
}

export interface RuntimeStatus {
  deviceStats?: Record<string, { running: boolean; frames: number; fps: number }>;
  desired: boolean;
  running: boolean;
  pid: number | null;
  uptimeSecs: number;
  fps: number;
  frames: number;
  scene: string;
  lastError: string | null;
  hostUptimeSecs: number;
}

export interface Bootstrap {
  version: string;
  configPath: string | null;
  pluginDirs: string[];
  marketUrl: string | null;
  marketPlatform: string | null;
  scenes: string[];
  themes: string[];
  settings: Settings;
  devices: Device[];
  drivers: string[];
  pluginErrors: string[];
  demoMetrics: boolean;
  autostart: boolean;
  runtime: RuntimeStatus;
  logs: string[];
  os: string;
  arch: string;
}

export interface Preview {
  dataUrl: string;
  width: number;
  height: number;
  renderMs: number;
}

export interface Metrics {
  demo: boolean;
  cpu: number;
  cpuTemp: number;
  gpu: number;
  gpuTemp: number;
  memUsed: number;
  memTotal: number;
  fanRpm: number;
  netDown: number;
  netUp: number;
  uptimeSecs: number;
  cpuHistory: number[];
  gpuHistory: number[];
  netHistory: number[];
}

export type ResourceKind = "theme" | "scene" | "driver";

export interface ResourceRef {
  id: string;
  version: string;
  kind: ResourceKind;
}

export interface ResourceItem extends ResourceRef {
  name: string;
  publisher: string;
  description: string;
  apiVersion: number;
  platforms: string[];
  previewKey?: string;
  packageSize: number;
  sha256: string;
  sourceUrl?: string;
  license?: string;
  changelog?: string;
  publishedAt: string;
  compatible: boolean;
  reason?: string;
}

export interface ResourcePage {
  items: ResourceItem[];
  nextCursor?: string;
}

export type JobStatus = "downloading" | "verifying" | "ready" | "installing" | "installed" | "failed";

export interface DownloadJob {
  id: string;
  resource: ResourceRef;
  name: string;
  status: JobStatus;
  downloaded: number;
  total: number;
  error?: string;
}

export interface InstalledResource extends ResourceRef {
  name: string;
  dir: string;
}

export interface InstallResult {
  installed: InstalledResource;
  restartRequired: boolean;
}

type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;

declare global {
  interface Window {
    __TAURI__?: { core: { invoke: Invoke } };
  }
}

const isTauri = typeof window !== "undefined" && Boolean(window.__TAURI__);

export function isMock(): boolean {
  return !isTauri;
}

export const api = {
  bootstrap: () => call<Bootstrap>("bootstrap"),
  refreshDevices: () => call<Device[]>("refresh_devices"),
  preview: (scene: string, theme: string, width: number, height: number, quality: number) =>
    call<Preview>("preview", { scene, theme, width, height, quality }),
  metrics: () => call<Metrics>("metrics"),
  saveSettings: (settings: Settings, deviceKey?: string) => call<Settings>("save_settings", { settings, deviceKey }),
  runtimeStart: (scene: string, fps: number, quality: number) =>
    call<RuntimeStatus>("runtime_start", { scene, fps, quality }),
  runtimeStop: () => call<RuntimeStatus>("runtime_stop"),
  runtimeStatus: () => call<RuntimeStatus>("runtime_status"),
  runtimeLogs: () => call<string[]>("runtime_logs"),
  setAutostart: (enabled: boolean) => call<boolean>("set_autostart", { enabled }),
  openPath: (kind: "config" | "plugins") => call<void>("open_path", { kind }),
  communityList: (kind?: ResourceKind, query?: string, cursor?: string) =>
    call<ResourcePage>("community_list", { kind, query, cursor }),
  communityDetail: (kind: ResourceKind, id: string, version: string) =>
    call<ResourceItem>("community_detail", { kind, id, version }),
  communityPreview: (key: string) => call<string>("community_preview", { key }),
  communityDownload: (kind: ResourceKind, id: string, version: string) =>
    call<DownloadJob>("community_download", { kind, id, version }),
  communityJob: (jobId: string) => call<DownloadJob>("community_job", { jobId }),
  communityInstall: (jobId: string, confirmed: boolean) =>
    call<InstallResult>("community_install", { jobId, confirmed }),
  communityInstalled: () => call<InstalledResource[]>("community_installed"),
  quit: () => call<void>("quit"),
};

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauri) return mock(command, args) as Promise<T>;
  return window.__TAURI__!.core.invoke<T>(command, args);
}

export function winControl(action: "minimize" | "maximize" | "close" | "drag"): void {
  if (!isTauri) return;
  const invoke = window.__TAURI__!.core.invoke;
  void invoke(`win_${action === "maximize" ? "toggle_maximize" : action === "drag" ? "start_drag" : action}`);
}

// ---------------------------------------------------------------------------
// Mock: deterministic, dependency-free, clearly labelled as demo data.
// ---------------------------------------------------------------------------
const mockState = {
  settings: {
    scene: "dashboard",
    theme: "dark",
    fps: 24,
    quality: 82,
    width: 480,
    height: 480,
  } as Settings,
  running: false,
  startedAt: 0,
  frames: 0,
  autostart: false,
  logs: ["[mock] 浏览器预览模式：数据均为演示值"],
};

let tick = 0;
const history = (base: number, spread: number, len = 48, phase = 0) =>
  Array.from({ length: len }, (_, i) => {
    const value = base + Math.sin((i + phase) / 4.2) * spread + Math.sin((i + phase) / 1.7) * spread * 0.35;
    return Math.max(0, Math.min(100, value));
  });

const demoProfiles = new Map<string, Settings>();
function demoDevices(): Device[] {
  return ["主机副屏", "水冷屏", "桌面监控屏", "USB 面板"].map((name, i) => ({
    key: name, settings: demoProfiles.get(name) ?? null,
    name, vid: "DE00", pid: "000" + i, manufacturer: null, product: name, serial: null,
    bus: "1", ports: String(i + 1), speed: "High", driver: i < 3 ? "demo.display" : null,
    confidence: null, reason: null,
  }));
}

export function demoLoad(t: number) {
  return {
    cpu: 42 + 12*Math.sin(t/4) + 7*Math.cos(t/1.6) + 3*Math.sin(t*2),
    gpu: 65 + 13*Math.sin(t/6) + 5*Math.sin(t/1.9),
    cpuTemp: 53 + 6*Math.sin(t/5) + 2*Math.cos(t/2),
    gpuTemp: 69 + 5*Math.sin(t/6) + 2*Math.cos(t/3),
    memUsed: 16 + 1.4*Math.sin(t/11) + .3*Math.cos(t/2), memTotal: 32,
  };
}

async function mock(command: string, args?: Record<string, unknown>): Promise<unknown> {
  await new Promise((resolve) => setTimeout(resolve, 8));
  switch (command) {
    case "bootstrap":
      return {
        version: "1.0.1",
        configPath: "C:\\Users\\you\\AppData\\Roaming\\g-master\\config.toml",
        pluginDirs: ["C:\\Users\\you\\AppData\\Roaming\\g-master\\plugins"],
        marketUrl: "https://g-master.teacross.cc/v1/market（演示目录）",
        marketPlatform: "windows-x64",
        scenes: ["dashboard", "minimal", "clock", "compact", "dual", "pixel"],
        themes: ["dark", "midnight"],
        settings: mockState.settings,
        devices: demoDevices(),
        drivers: [],
        pluginErrors: [],
        demoMetrics: true,
        autostart: mockState.autostart,
        runtime: status(),
        logs: mockState.logs,
        os: "windows",
        arch: "x86_64",
      } satisfies Bootstrap;
    case "preview": {
      const scene = String(args?.scene ?? "dashboard");
      const theme = String(args?.theme ?? "dark");
      return { dataUrl: demoFrame(scene, theme), width: 480, height: 480, renderMs: 4.2 } satisfies Preview;
    }
    case "refresh_devices": return demoDevices();
    case "metrics": {
      tick += 1;
      return {
        demo: true,
        ...demoLoad(tick),
        fanRpm: 1089,
        netDown: 24.5 + Math.sin(tick / 3) * 9,
        netUp: 7.7,
        uptimeSecs: 90061,
        cpuHistory: history(24, 9, 48, tick),
        gpuHistory: history(12, 5, 48, tick + 4),
        netHistory: history(30, 14, 48, tick + 9),
      } satisfies Metrics;
    }
    case "runtime_status":
      return status();
    case "runtime_start":
      mockState.running = true;
      mockState.startedAt = Date.now();
      mockState.frames = 0;
      mockState.logs.push("[mock] 推流已启动（演示）");
      return status();
    case "runtime_stop":
      mockState.running = false;
      mockState.logs.push("[mock] 推流已停止");
      return status();
    case "runtime_logs":
      return mockState.logs;
    case "save_settings":
      if (typeof args?.deviceKey === "string") {
        demoProfiles.set(args.deviceKey, { ...(args.settings as Settings) });
        return demoProfiles.get(args.deviceKey);
      }
      mockState.settings = { ...(args?.settings as Settings) };
      return mockState.settings;
    case "set_autostart":
      mockState.autostart = Boolean(args?.enabled);
      return mockState.autostart;
    case "community_list": {
      const kind = args?.kind as ResourceKind | undefined;
      const query = String(args?.query ?? "").trim().toLowerCase();
      let items = mockCommunity.filter(
        (item) =>
          (!kind || item.kind === kind) &&
          (!query ||
            item.name.toLowerCase().includes(query) ||
            item.id.toLowerCase().includes(query) ||
            item.description.toLowerCase().includes(query))
      );
      return { items } satisfies ResourcePage;
    }
    case "community_detail": {
      const found = mockCommunity.find(
        (item) => item.kind === args?.kind && item.id === args?.id && item.version === args?.version
      );
      if (!found) throw "演示目录中没有该资源";
      return found;
    }
    case "community_preview":
      throw "浏览器预览模式：演示目录不提供远程预览图";
    case "community_download":
      throw "浏览器预览模式不支持真实下载与安装（演示目录）";
    case "community_installed":
      return [] satisfies InstalledResource[];
    default:
      return null;
  }
}

const mockCommunity: ResourceItem[] = [
  {
    id: "demo.synthwave",
    version: "1.0.0",
    kind: "theme",
    name: "Synthwave（演示）",
    publisher: "G-Master 演示目录",
    description: "浏览器预览模式下的演示条目，不代表真实社区资源。",
    apiVersion: 1,
    platforms: ["any"],
    packageSize: 4821,
    sha256: "0".repeat(64),
    publishedAt: "2026-12-21T00:00:00Z",
    compatible: true,
  },
  {
    id: "demo.station",
    version: "1.0.0",
    kind: "scene",
    name: "Station（演示）",
    publisher: "G-Master 演示目录",
    description: "浏览器预览模式下的演示场景，不提供下载。",
    apiVersion: 1,
    platforms: ["any"],
    packageSize: 3910,
    sha256: "0".repeat(64),
    publishedAt: "2026-12-21T00:00:00Z",
    compatible: true,
  },
  {
    id: "demo.panel",
    version: "1.0.0",
    kind: "driver",
    name: "Panel Driver（演示）",
    publisher: "G-Master 演示目录",
    description: "驱动会以当前用户身份运行第三方程序；演示条目不会真的下载。",
    apiVersion: 1,
    platforms: ["windows-x64", "linux-x64"],
    packageSize: 12034,
    sha256: "0".repeat(64),
    publishedAt: "2026-12-21T00:00:00Z",
    compatible: true,
  },
];

function status(): RuntimeStatus {
  const elapsed = mockState.running ? (Date.now() - mockState.startedAt) / 1000 : 0;
  if (mockState.running) mockState.frames = Math.floor(elapsed * 22.9);
  return {
    desired: mockState.running,
    running: mockState.running,
    pid: mockState.running ? 4242 : null,
    uptimeSecs: Math.floor(elapsed),
    fps: mockState.running ? 22.9 : 0,
    frames: mockState.frames,
    scene: mockState.settings.scene,
    lastError: null,
    hostUptimeSecs: Math.floor(elapsed),
  };
}

/** A believable stand-in for a real panel frame, drawn locally. */
function demoFrame(scene: string, theme: string): string {
  const size = 480;
  const canvas = document.createElement("canvas");
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext("2d")!;
  const bg = theme === "midnight" ? ["#0d0820", "#180f33"] : ["#0a0e13", "#0e141b"];
  const accents: Record<string, string> = {
    dashboard: theme === "midnight" ? "#b39bff" : "#2ee6c5",
    minimal: "#8ee6c5",
    clock: "#f5b544",
    compact: "#7cc4ff",
    dual: "#f08fb0",
    pixel: "#b39bff",
  };
  const accent = accents[scene] ?? "#2ee6c5";
  const gradient = ctx.createLinearGradient(0, 0, 0, size);
  gradient.addColorStop(0, bg[0]);
  gradient.addColorStop(1, bg[1]);
  ctx.fillStyle = gradient;
  ctx.fillRect(0, 0, size, size);

  ctx.fillStyle = "rgba(255,255,255,0.06)";
  ctx.fillRect(28, 24, 2, 18);
  ctx.font = "600 15px 'Segoe UI', sans-serif";
  ctx.fillStyle = "#e8ecf4";
  ctx.fillText("G-MASTER", 40, 39);
  ctx.font = "500 10px 'Segoe UI', sans-serif";
  ctx.fillStyle = "rgba(255,255,255,0.4)";
  ctx.fillText(scene.toUpperCase(), 40, 54);

  ctx.fillStyle = "rgba(255,255,255,0.05)";
  roundRect(ctx, 28, 76, 424, 300, 14);
  ctx.fill();
  ctx.strokeStyle = "rgba(255,255,255,0.06)";
  ctx.stroke();

  ctx.fillStyle = accent;
  ctx.font = "650 72px 'Segoe UI', sans-serif";
  const value = scene === "clock" ? "21:47" : "22%";
  ctx.fillText(value, 56, 220);
  ctx.font = "500 13px 'Segoe UI', sans-serif";
  ctx.fillStyle = "rgba(255,255,255,0.45)";
  ctx.fillText(scene === "clock" ? "LOCAL TIME" : "CPU LOAD", 58, 246);

  for (let row = 0; row < 3; row += 1) {
    const y = 300 + row * 34;
    ctx.fillStyle = "rgba(255,255,255,0.35)";
    ctx.font = "500 11px 'Segoe UI', sans-serif";
    ctx.fillText(["GPU", "MEMORY", "NETWORK"][row], 56, y);
    ctx.fillStyle = "rgba(255,255,255,0.08)";
    roundRect(ctx, 140, y - 9, 270, 6, 3);
    ctx.fill();
    ctx.fillStyle = accent;
    roundRect(ctx, 140, y - 9, 270 * [0.31, 0.62, 0.48][row], 6, 3);
    ctx.fill();
  }

  ctx.strokeStyle = accent;
  ctx.lineWidth = 1.6;
  ctx.beginPath();
  for (let i = 0; i < 60; i += 1) {
    const x = 28 + (i / 59) * 424;
    const y = 400 + Math.sin(i / 5) * 18 + Math.sin(i / 2.1) * 6;
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  ctx.stroke();
  return canvas.toDataURL("image/png");
}

function roundRect(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  ctx.beginPath();
  ctx.roundRect(x, y, w, h, r);
}

export function streamLabel(status: RuntimeStatus) {
  if (!status.desired) return "已停止";
  if (!status.running) return "等待重连";
  return status.frames ? "推流中" : "正在连接";
}
