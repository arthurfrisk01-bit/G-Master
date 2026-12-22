import { api, streamLabel } from "./api";
import type { Device } from "./api";
import type { PageContext } from "./pages";
import "./hardware.css";

const filters = { all: "全部", ready: "已识别", missing: "缺少驱动" };
type Filter = keyof typeof filters;
let filter: Filter = "all";
let query = "";
let listTop = 0;
// A selection belongs to one enumeration only. Never rebind by VID/PID.
let detail: Device | "local" | null = null;

export function showDevices(next?: string): void {
  detail = next === "local" ? "local" : null;
  if (next && next !== "local") {
    query = "";
    listTop = 0;
    filter = next === "ready" || next === "missing" ? next : "all";
  }
}

export function needsPreview(): boolean {
  return detail !== null;
}

export function previewSettings(ctx: PageContext) {
  return (detail && detail !== "local" && detail.settings) || ctx.state.settings;
}

const nameOf = (d: Device) => d.product || d.name || "USB 设备";
const numberOf = (d: Device) => [d.vid + ":" + d.pid, d.bus, d.ports].filter(Boolean).join(" · ");
const statusOf = (d: Device) => d.driver ? "ready" : "missing";
const labels = new Map(Object.entries({
  dashboard: "仪表盘", minimal: "极简", clock: "时钟", compact: "紧凑",
  dual: "双栏", pixel: "像素", dark: "深色", midnight: "午夜",
}));

export function renderHardware(root: HTMLElement, ctx: PageContext): void {
  const devices = ctx.state.boot.devices;
  const view = document.getElementById("view")!;
  root.classList.add("hardware");
  if (detail && detail !== "local" && !devices.includes(detail)) detail = null;
  if (detail) {
    renderDetail(root, ctx, detail === "local" ? null : detail);
    return;
  }

  root.innerHTML = `
    <header><h1>硬件配置</h1><div class="hw-filter"></div>
      <input type="search" placeholder="搜索名称或编号" aria-label="搜索名称或编号">
      <button class="btn" id="hw-refresh">刷新</button>
      <button class="btn" id="hw-local">本地预览</button>
    </header>
    <section class="hw-panel">
      <div class="hw-row hw-heading"><span>当前发现</span><span>状态</span><span>编号</span><span></span></div>
      <div id="hw-list"></div>
    </section>`;
  function open(target: Device | "local") {
    listTop = view.scrollTop;
    detail = target;
    renderHardware(root, ctx);
    view.scrollTop = 0;
  }
  const search = root.querySelector("input")!;
  search.value = query;
  search.oninput = () => { query = search.value; draw(); };
  root.querySelector<HTMLButtonElement>("#hw-local")!.onclick = () => open("local");
  root.querySelector<HTMLButtonElement>("#hw-refresh")!.onclick = () => void ctx.refreshDevices();
  const tabs = root.querySelector(".hw-filter")!;
  for (const key of Object.keys(filters) as Filter[]) {
    const count = devices.filter(d => key === "all" || statusOf(d) === key).length;
    const tab = document.createElement("button");
    tab.dataset.filter = key;
    tab.textContent = filters[key] + " " + count;
    tab.onclick = () => { filter = key; draw(); };
    tabs.append(tab);
  }
  const list = root.querySelector("#hw-list")!;
  function draw() {
    tabs.querySelectorAll("button").forEach(b => b.setAttribute("aria-pressed", String(b.dataset.filter === filter)));
    list.replaceChildren();
    const needle = query.trim().toLowerCase();
    for (const d of devices) {
      if (filter !== "all" && filter !== statusOf(d)) continue;
      if (![nameOf(d), d.name, numberOf(d)].join(" ").toLowerCase().includes(needle)) continue;
      const row = document.createElement("button");
      row.className = "hw-row";
      row.innerHTML = '<strong></strong><span></span><code></code><span>详情 ›</span>';
      row.children[0].textContent = nameOf(d);
      row.children[1].textContent = filters[statusOf(d)];
      row.children[1].className = statusOf(d);
      row.children[2].textContent = numberOf(d);
      row.onclick = () => open(d);
      list.append(row);
    }
    if (!list.childElementCount) list.innerHTML = `<p>${devices.length ? "无匹配设备" : "未发现设备"}</p>`;
  }
  draw();
}

function renderDetail(root: HTMLElement, ctx: PageContext, device: Device | null) {
  const { boot } = ctx.state;
  const settings = device?.settings ?? ctx.state.settings;
  root.innerHTML = `
    <header><button class="btn" id="hw-back">‹ 硬件配置</button><h1></h1></header>
    <div class="hw-detail">
      <section class="hw-panel hw-preview preview-stage">
        <div class="hw-caption">实时预览 <span id="render-ms"></span></div>
        <span class="placeholder">正在渲染…</span>
        <img id="preview-img" hidden alt="屏幕预览">
        <div class="hw-caption"><span id="hw-live"></span><span id="hw-count"></span></div>
      </section>
      <div>
        <section class="hw-panel hw-controls" id="hw-device"></section>
        <section class="hw-panel hw-controls">
          <div><h2>屏幕设置</h2><span id="hw-dirty"></span></div>
          <label>本地场景<select id="hw-scene"></select></label>
          <label>屏幕主题<select id="hw-theme"></select></label>
          <label>目标帧率<input type="number" min="1" max="60" required></label>
          <label>JPEG 画质 <output id="hw-value"></output><input id="hw-quality" type="range" min="10" max="100"></label>
          <small>${device ? "仅为当前设备保存，其他设备的配置不变。" : "应用后将更新未单独配置设备的默认设置。"}</small>
          <div class="hw-actions"><button class="btn" id="hw-reset">撤销更改</button><button class="btn primary" id="hw-apply">应用设置</button></div>
          <button class="btn" id="hw-toggle"></button>
        </section>
      </div>
    </div>`;
  root.querySelector("h1")!.textContent = device ? nameOf(device) : "本地预览";
  root.querySelector<HTMLButtonElement>("#hw-back")!.onclick = () => {
    detail = null;
    renderHardware(root, ctx);
    document.getElementById("view")!.scrollTop = listTop;
  };
  const info = root.querySelector<HTMLElement>("#hw-device")!;
  if (device) {
    for (const [label, value] of [["编号", numberOf(device)], ["驱动", device.driver || "缺少驱动"], ["速率", device.speed]]) {
      if (!value) continue;
      const field = document.createElement("div");
      field.append(label, document.createElement("span"));
      field.lastElementChild!.textContent = value;
      info.append(field);
    }
    if (!device.driver) {
      const browse = document.createElement("button");
      browse.className = "btn";
      browse.textContent = "浏览社区驱动";
      browse.onclick = () => ctx.setPage("community");
      info.append(browse);
    }
  } else info.remove();
  function options(id: string, items: string[], current: string) {
    const select = root.querySelector<HTMLSelectElement>(id)!;
    for (const item of new Set([...items, current])) select.add(new Option(labels.get(item) ?? item, item));
    select.onchange = () => {
      update();
      void ctx.refreshPreview();
    };
    return select;
  }
  const scene = options("#hw-scene", boot.scenes, settings.scene);
  const theme = options("#hw-theme", boot.themes, settings.theme);
  const fps = root.querySelector<HTMLInputElement>('input[type="number"]')!;
  const quality = root.querySelector<HTMLInputElement>("#hw-quality")!;
  const apply = root.querySelector<HTMLButtonElement>("#hw-apply")!;
  const reset = root.querySelector<HTMLButtonElement>("#hw-reset")!;
  let saving = false;
  function update() {
    const saved = device?.settings ?? ctx.state.settings;
    const dirty = scene.value !== saved.scene || theme.value !== saved.theme ||
      fps.valueAsNumber !== saved.fps || quality.valueAsNumber !== saved.quality;
    root.querySelector("#hw-value")!.textContent = quality.value + "%";
    root.querySelector("#hw-dirty")!.textContent = saving ? "保存中…" : dirty ? "尚未应用" : device && !device.settings ? "使用默认设置" : "已保存";
    reset.disabled = saving || !dirty;
    const canPin = device && !device.settings && !dirty;
    apply.textContent = canPin ? "独立保存" : "应用设置";
    apply.disabled = saving || (!dirty && !canPin) || !fps.validity.valid;
  }
  function restore() {
    const saved = device?.settings ?? ctx.state.settings;
    scene.value = saved.scene;
    theme.value = saved.theme;
    fps.value = String(saved.fps);
    quality.value = String(saved.quality);
    update();
    void ctx.refreshPreview();
  }
  quality.oninput = fps.oninput = update;
  quality.onchange = () => void ctx.refreshPreview();
  reset.onclick = restore;
  apply.onclick = async () => {
    saving = true;
    update();
    try {
      const edits = { scene: scene.value, theme: theme.value,
        fps: fps.valueAsNumber, quality: quality.valueAsNumber };
      if (device) {
        if (!device.key) throw new Error("未获取到设备标识，请刷新设备列表");
        device.settings = await api.saveSettings({ ...(device.settings ?? ctx.state.settings), ...edits }, device.key);
        const current = ctx.state.boot.devices.find(d => d.key === device.key);
        if (current) current.settings = device.settings;
        ctx.toast("当前设备的设置已保存");
      } else {
        await ctx.saveSettings(edits);
      }
    } catch (error) {
      ctx.toast(String(error), "error");
    } finally {
      saving = false;
      update();
    }
  };
  restore();
  const toggle = root.querySelector<HTMLButtonElement>("#hw-toggle")!;
  toggle.onclick = async () => {
    toggle.disabled = true;
    try {
      if (ctx.state.runtime.desired) await ctx.stopRuntime();
      else await ctx.startRuntime();
    } finally {
      toggle.disabled = false;
      syncHardware(ctx);
    }
  };
  syncHardware(ctx);

}

export function syncHardware(ctx: PageContext): void {
  const toggle = document.getElementById("hw-toggle");
  if (!toggle) return;
  const status = ctx.state.runtime;
  const running = status.desired;
  const device = detail && detail !== "local" ? detail : null;
  const stats = device ? status.deviceStats?.[device.key] : status;
  document.getElementById("hw-live")!.textContent = device && !device.driver
    ? "缺少驱动" : streamLabel({ ...status, running: !!stats?.running, frames: stats?.frames ?? 0 });
  document.getElementById("hw-count")!.textContent = stats?.running
    ? stats.frames + " 帧 · " + stats.fps.toFixed(1) + " FPS" : "";
  toggle.textContent = running ? "停止全局推流" : "启动全局推流";
  toggle.classList.toggle("danger", running);
}
