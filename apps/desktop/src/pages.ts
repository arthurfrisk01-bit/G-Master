// Page renderers. Each one fills a `.page` element and wires its own events.

import {
  api,
  isMock,
  type DownloadJob,
  type InstalledResource,
  type ResourceItem,
  type ResourceKind,
  type Settings,
} from "./api";
import type { AppState } from "./main";

export interface PageContext {
  state: AppState;
  toast: (message: string, kind?: "info" | "error") => void;
  setPage: (page: "overview" | "devices" | "community" | "settings", filter?: string) => void;
  saveSettings: (partial: Partial<Settings>, quiet?: boolean) => Promise<void>;
  startRuntime: () => Promise<void>;
  stopRuntime: () => Promise<void>;
  refreshDevices: () => Promise<void>;
  refreshPreview: () => Promise<void>;
  refreshMetrics: () => Promise<void>;
}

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

function head(title: string, actions = ""): string {
  return `<div class="page-head"><div><h1>${title}</h1></div>${
    actions ? `<div class="page-actions">${actions}</div>` : ""
  }</div>`;
}

export function renderSettings(root: HTMLElement, ctx: PageContext): void {
  const { state } = ctx;
  const s = state.settings;

  root.innerHTML = `
    ${head("全局设置")}
    <div class="grid">
      <section class="card span-7">
        <div class="card-head"><span class="card-title">默认推流设置</span></div>
        <div class="card-sub">仅影响未单独配置的设备。</div>
        <div class="form-row">
          <div class="form-label"><b>JPEG 画质</b><span>越高越清晰，帧率越低</span></div>
          <div class="form-control">
            <input id="setting-quality" type="range" min="10" max="100" value="${s.quality}" />
            <span class="mono" id="quality-value">${s.quality}</span>
          </div>
        </div>
        <div class="form-row">
          
          <div class="form-control"><button class="btn primary" id="setting-save">保存设置</button></div>
        </div>
      </section>

      <section class="card span-5">
        <div class="card-head"><span class="card-title">客户端</span></div>
        <div class="form-row">
          <div class="form-label"><b>深色模式</b></div>
          <button class="toggle" id="setting-dark" aria-label="深色模式"></button>
        </div>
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
        <div class="form-row"><div class="form-label"><b>许可</b></div><div class="form-control mono">GPL-3.0-or-later</div></div>
      </section>
    </div>
  `;

  document.getElementById("setting-quality")!.addEventListener("input", (event) => {
    document.getElementById("quality-value")!.textContent = (event.target as HTMLInputElement).value;
  });

  document.getElementById("setting-save")!.addEventListener("click", () => {
    const quality = Number((document.getElementById("setting-quality") as HTMLInputElement).value);
    void ctx.saveSettings({ quality });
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

// ------------------------------------------------------------------ community
type KindFilter = "all" | ResourceKind;

const community = {
  kind: "all" as KindFilter,
  query: "",
  items: [] as ResourceItem[],
  cursor: undefined as string | undefined,
  loaded: false,
  loading: false,
  error: null as string | null,
  selected: null as ResourceItem | null,
  detail: null as ResourceItem | null,
  detailLoading: false,
  detailError: null as string | null,
  detailToken: 0,
  preview: null as string | null,
  previewKey: null as string | null,
  previewError: null as string | null,
  jobs: new Map<string, DownloadJob>(),
  installed: [] as InstalledResource[],
  installedLoaded: false,
  driverConfirmed: false,
  requestToken: 0,
};

const resourceKey = (item: { kind: string; id: string; version: string }): string =>
  `${item.kind}:${item.id}:${item.version}`;

const KIND_LABELS: Record<ResourceKind, string> = {
  theme: "主题",
  scene: "场景",
  driver: "驱动插件",
};

const kindLabel = (kind: ResourceKind): string => KIND_LABELS[kind] ?? kind;

function sameResource(a: { kind: string; id: string; version: string }, b: { kind: string; id: string; version: string }): boolean {
  return a.kind === b.kind && a.id === b.id && a.version === b.version;
}

function formatBytes(value: number): string {
  if (value < 1024) return `${value} B`;
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KiB`;
  return `${(value / 1024 / 1024).toFixed(2)} MiB`;
}

function installedFor(item: ResourceItem): InstalledResource | undefined {
  return community.installed.find((entry) => entry.kind === item.kind && entry.id === item.id);
}

async function refreshCommunityInstalled(ctx: PageContext): Promise<void> {
  try {
    community.installed = await api.communityInstalled();
  } catch (error) {
    ctx.toast(String(error), "error");
  }
  community.installedLoaded = true;
}

async function refreshHostData(ctx: PageContext): Promise<void> {
  try {
    const boot = await api.bootstrap();
    ctx.state.boot.scenes = boot.scenes;
    ctx.state.boot.themes = boot.themes;
    ctx.state.boot.drivers = boot.drivers;
    ctx.state.boot.pluginErrors = boot.pluginErrors;
    ctx.state.boot.pluginDirs = boot.pluginDirs;
    ctx.state.boot.marketUrl = boot.marketUrl;
    ctx.state.boot.marketPlatform = boot.marketPlatform;
  } catch (error) {
    ctx.toast(String(error), "error");
  }
}

export function renderCommunity(root: HTMLElement, ctx: PageContext): void {
  const { state } = ctx;
  const disabled = state.boot.marketUrl === null;
  const demo = isMock();
  root.innerHTML = `
    <div id="community-page">
      ${head(
        "社区浏览器",
        `<button class="btn ghost" id="community-refresh">${icon("refresh")}刷新</button>`
      )}
      ${
        disabled
          ? `<div class="community-banner warn"><strong>未配置社区源</strong><span>请设置环境变量 <code class="mono">GMASTER_MARKET_URL</code>。</span></div>`
          : `<div class="community-banner ${demo ? "demo" : ""}">
              <span>社区源：<code class="mono">${escapeHtml(state.boot.marketUrl ?? "")}</code>${
                state.boot.marketPlatform ? ` · 当前平台 ${escapeHtml(state.boot.marketPlatform)}` : ""
              }</span>
              ${demo ? `<span class="badge demo">DEMO</span><span>浏览器预览模式：列表为演示目录，不提供真实下载与安装。</span>` : ""}
            </div>`
      }
      <div class="community-toolbar">
        <div class="community-kinds" role="tablist" aria-label="资源类型">
          ${(
            [
              ["all", "全部"],
              ["theme", "主题"],
              ["scene", "场景"],
              ["driver", "驱动"],
            ] as [KindFilter, string][]
          )
            .map(
              ([kind, label]) =>
                `<button class="kind-chip ${community.kind === kind ? "active" : ""}" data-kind="${kind}">${label}</button>`
            )
            .join("")}
        </div>
        <div class="community-search">
          <input id="community-search" type="search" placeholder="搜索名称、id、描述或发布者" value="${escapeHtml(
            community.query
          )}" maxlength="100" ${disabled ? "disabled" : ""} />
        </div>
      </div>
      <div class="community-layout">
        <section class="card community-list-card">
          <div class="card-head">
            <span class="card-title">资源目录</span>
            <span class="badge" id="community-count">${community.items.length}</span>
            <span class="spacer"></span>
            <span class="card-sub">${community.loaded ? "来自社区源" : "尚未加载"}</span>
          </div>
          <div id="community-list" class="community-list"></div>
        </section>
        <section class="card community-detail-card" id="community-detail"></section>
      </div>
    </div>
  `;

  document.getElementById("community-refresh")!.addEventListener("click", () => {
    if (disabled) return;
    community.installedLoaded = false;
    void (async () => {
      await refreshCommunityInstalled(ctx);
      await loadCommunityPage(root, ctx, true);
    })();
  });
  root.querySelectorAll<HTMLButtonElement>("[data-kind]").forEach((button) => {
    button.addEventListener("click", () => {
      community.kind = button.dataset.kind as KindFilter;
      root.querySelectorAll<HTMLButtonElement>("[data-kind]").forEach((chip) => {
        chip.classList.toggle("active", chip.dataset.kind === community.kind);
      });
      if (!disabled) void loadCommunityPage(root, ctx, true);
    });
  });

  let searchTimer = 0;
  const search = document.getElementById("community-search") as HTMLInputElement | null;
  search?.addEventListener("input", () => {
    community.query = search.value;
    if (disabled) return;
    window.clearTimeout(searchTimer);
    searchTimer = window.setTimeout(() => {
      void loadCommunityPage(root, ctx, true);
    }, 260);
  });

  renderCommunityList(root, ctx);
  renderCommunityDetail(root, ctx);
  if (!disabled) void ensureCommunityData(root, ctx);
}

async function ensureCommunityData(root: HTMLElement, ctx: PageContext): Promise<void> {
  if (!community.installedLoaded) await refreshCommunityInstalled(ctx);
  if (!community.loaded) await loadCommunityPage(root, ctx, true);
  else renderCommunityList(root, ctx);
}

async function loadCommunityPage(root: HTMLElement, ctx: PageContext, reset: boolean): Promise<void> {
  if (ctx.state.boot.marketUrl === null) return;
  const token = ++community.requestToken;
  community.loading = true;
  community.error = null;
  if (reset) {
    community.items = [];
    community.cursor = undefined;
    community.loaded = false;
  }
  renderCommunityList(root, ctx);
  try {
    const page = await api.communityList(
      community.kind === "all" ? undefined : community.kind,
      community.query.trim() || undefined,
      reset ? undefined : community.cursor
    );
    if (token !== community.requestToken) return;
    community.items = reset ? page.items : [...community.items, ...page.items];
    community.cursor = page.nextCursor;
    community.loaded = true;
  } catch (error) {
    if (token !== community.requestToken) return;
    community.error = String(error);
  } finally {
    if (token === community.requestToken) {
      community.loading = false;
      renderCommunityList(root, ctx);
    }
  }
}

function renderCommunityList(root: HTMLElement, ctx: PageContext): void {
  const list = root.querySelector<HTMLElement>("#community-list");
  if (!list) return;
  const count = root.querySelector<HTMLElement>("#community-count");
  if (count) count.textContent = String(community.items.length);
  const sub = root.querySelector<HTMLElement>(".community-list-card .card-sub");
  if (sub) sub.textContent = community.loaded ? "来自社区源" : "尚未加载";

  if (community.error) {
    list.innerHTML = `<div class="empty"><strong>无法连接到社区源</strong><span>${escapeHtml(
      community.error
    )}</span><button class="btn ghost small" id="community-retry">重试</button></div>`;
    list.querySelector<HTMLButtonElement>("#community-retry")?.addEventListener("click", () => {
      community.loaded = false;
      void loadCommunityPage(root, ctx, true);
    });
    return;
  }
  if (community.loading && community.items.length === 0) {
    list.innerHTML = `<div class="empty"><div class="spinner"></div><span>正在读取社区目录…</span></div>`;
    return;
  }
  if (community.items.length === 0) {
    list.innerHTML = `<div class="empty"><strong>${
      community.loaded ? "没有匹配的资源" : "尚未加载"
    }</strong><span>${community.loaded ? "换一个类型或关键词再试" : "点击刷新加载社区目录"}</span></div>`;
    return;
  }
  list.innerHTML = community.items
    .map((item) => {
      const installed = installedFor(item);
      const job = community.jobs.get(resourceKey(item));
      const active = community.selected ? sameResource(community.selected, item) : false;
      const status = installed
        ? installed.version === item.version
          ? `<span class="chip ok">已安装</span>`
          : `<span class="chip warn">已装 v${escapeHtml(installed.version)}</span>`
        : job && job.status !== "installed" && job.status !== "failed"
          ? `<span class="chip accent">${job.status === "ready" ? "待安装" : "下载中"}</span>`
          : "";
      return `<button class="community-item ${active ? "active" : ""}" data-resource="${escapeHtml(
        resourceKey(item)
      )}">
        <span class="community-item-kind ${item.kind}">${kindLabel(item.kind)}</span>
        <span class="community-item-main">
          <span class="community-item-name">${escapeHtml(item.name)}</span>
          <span class="community-item-id mono">${escapeHtml(item.id)} · v${escapeHtml(item.version)}</span>
          <span class="community-item-desc">${escapeHtml(item.description)}</span>
        </span>
        <span class="community-item-side">
          ${status}
          ${item.compatible ? "" : `<span class="chip warn">不兼容</span>`}
          <span class="card-sub">${escapeHtml(item.publisher)}</span>
          <span class="card-sub">${formatBytes(item.packageSize)}</span>
        </span>
      </button>`;
    })
    .join("");

  list.querySelectorAll<HTMLButtonElement>("[data-resource]").forEach((button) => {
    button.addEventListener("click", () => {
      const item = community.items.find((entry) => resourceKey(entry) === button.dataset.resource);
      if (item) void selectCommunityItem(item, root, ctx);
    });
  });

  if (community.cursor) {
    const more = document.createElement("button");
    more.className = "btn ghost small community-more";
    more.textContent = community.loading ? "加载中…" : "加载更多";
    more.disabled = community.loading;
    more.addEventListener("click", () => void loadCommunityPage(root, ctx, false));
    list.appendChild(more);
  }
}

async function selectCommunityItem(item: ResourceItem, root: HTMLElement, ctx: PageContext): Promise<void> {
  const token = ++community.detailToken;
  community.selected = item;
  community.detail = item;
  community.detailLoading = true;
  community.detailError = null;
  community.preview = null;
  community.previewKey = null;
  community.previewError = null;
  community.driverConfirmed = false;
  renderCommunityList(root, ctx);
  renderCommunityDetail(root, ctx);
  try {
    const detail = await api.communityDetail(item.kind, item.id, item.version);
    if (token !== community.detailToken) return;
    community.detail = detail;
    community.detailLoading = false;
    if (detail.previewKey) {
      try {
        const url = await api.communityPreview(detail.previewKey);
        if (token === community.detailToken) {
          community.preview = url;
          community.previewKey = detail.previewKey;
        }
      } catch (error) {
        if (token === community.detailToken) community.previewError = String(error);
      }
    }
  } catch (error) {
    if (token !== community.detailToken) return;
    community.detailLoading = false;
    community.detailError = String(error);
  }
  if (token !== community.detailToken) return;
  renderCommunityDetail(root, ctx);
}

function renderCommunityDetail(root: HTMLElement, ctx: PageContext): void {
  const panel = root.querySelector<HTMLElement>("#community-detail");
  if (!panel) return;
  const selected = community.selected;
  if (!selected) {
    panel.innerHTML = `<div class="card-head"><span class="card-title">资源详情</span></div>
      <div class="empty"><strong>选择一个资源</strong><span>查看来源、版本、兼容性、包大小与安装状态</span></div>`;
    return;
  }
  if (community.detailLoading) {
    panel.innerHTML = `<div class="card-head"><span class="card-title">资源详情</span></div>
      <div class="empty"><div class="spinner"></div><span>正在读取详情…</span></div>`;
    return;
  }
  const item = community.detail && sameResource(community.detail, selected) ? community.detail : selected;
  if (community.detailError) {
    panel.innerHTML = `<div class="card-head"><span class="card-title">资源详情</span></div>
      <div class="empty"><strong>详情加载失败</strong><span>${escapeHtml(community.detailError)}</span>
      <button class="btn ghost small" id="community-detail-retry">重试</button></div>`;
    panel.querySelector<HTMLButtonElement>("#community-detail-retry")?.addEventListener("click", () => {
      void selectCommunityItem(selected, root, ctx);
    });
    return;
  }

  const installed = installedFor(item);
  const installedSame = Boolean(installed && installed.version === item.version);
  const job = community.jobs.get(resourceKey(item));
  const preview =
    community.preview && community.previewKey === item.previewKey
      ? `<div class="community-preview"><img src="${community.preview}" alt="${escapeHtml(item.name)} 预览" /></div>`
      : community.previewError
        ? `<div class="community-preview placeholder"><span>预览图不可用：${escapeHtml(community.previewError)}</span></div>`
        : item.previewKey
          ? `<div class="community-preview placeholder"><div class="spinner"></div></div>`
          : `<div class="community-preview placeholder"><span>该资源没有预览图</span></div>`;

  let status = "";
  let actions = "";
  const isDriver = item.kind === "driver";
  const streaming = Boolean(ctx.state.runtime?.desired);
  if (job) {
    if (job.status === "downloading") {
      const percent = job.total > 0 ? Math.min(100, (job.downloaded / job.total) * 100) : 0;
      status = `<div class="community-job"><div class="community-job-head"><span class="chip accent">下载中</span>
        <span class="card-sub mono">${formatBytes(job.downloaded)} / ${formatBytes(job.total)}</span></div>
        <div class="bar"><i style="width:${percent.toFixed(1)}%"></i></div></div>`;
    } else if (job.status === "verifying") {
      status = `<div class="community-job"><span class="chip accent">正在校验 SHA-256 与包大小…</span></div>`;
    } else if (job.status === "ready") {
      status = `<div class="community-job"><span class="chip ok">下载完成，摘要校验通过</span></div>`;
    } else if (job.status === "installing") {
      status = `<div class="community-job"><span class="chip accent">正在校验并安装…</span></div>`;
    } else if (job.status === "failed") {
      status = `<div class="community-job"><span class="chip danger">下载失败</span><span class="card-sub">${escapeHtml(
        job.error ?? "未知错误"
      )}</span></div>`;
    } else if (job.status === "installed") {
      status = `<div class="community-job"><span class="chip ok">安装完成</span></div>`;
    }
  } else if (installedSame) {
    status = `<div class="community-job"><span class="chip ok">已安装 v${escapeHtml(item.version)}</span></div>`;
  } else if (installed) {
    status = `<div class="community-job"><span class="chip warn">本地已安装 v${escapeHtml(
      installed.version
    )}，可安装 v${escapeHtml(item.version)}</span></div>`;
  }

  if (!item.compatible) {
    actions = `<div class="community-warning warn"><strong>当前客户端不兼容</strong><span>${escapeHtml(
      item.reason ?? "平台或 API 版本不匹配"
    )}</span></div>`;
  } else if (isDriver && job?.status === "ready") {
    actions = `
      <label class="community-confirm">
        <input type="checkbox" id="community-driver-confirm" ${community.driverConfirmed ? "checked" : ""} />
        <span>我了解该驱动会以当前用户身份运行第三方程序，并确认安装。</span>
      </label>
      ${
        streaming
          ? `<div class="community-warning warn"><strong>安装时会短暂暂停推流</strong><span>安装结束后将自动恢复推流，无需手动停止。</span></div>`
          : ""
      }
      <button class="btn primary" id="community-install" ${community.driverConfirmed ? "" : "disabled"}>${
        icon("download") + "确认并安装驱动"
      }</button>`;
  } else if (job?.status === "ready") {
    actions = `<button class="btn primary" id="community-install">${icon("download")}校验并安装</button>`;
  } else if (job?.status === "downloading" || job?.status === "verifying" || job?.status === "installing") {
    actions = `<button class="btn primary" disabled>${icon("download")}${
      job.status === "downloading" ? "下载中…" : job.status === "verifying" ? "校验中…" : "安装中…"
    }</button>`;
  } else if (job?.status === "failed") {
    actions = `<button class="btn primary" id="community-download">${icon("download")}重新下载</button>`;
  } else if (installedSame) {
    actions = `<button class="btn ghost" id="community-use">${
      isDriver ? icon("usb") + "查看硬件" : icon("play") + "本地预览"
    }</button>`;
  } else {
    actions = `<button class="btn primary" id="community-download">${icon("download")}下载并校验</button>`;
  }

  panel.innerHTML = `
    <div class="card-head">
      <span class="card-title">资源详情</span>
      <span class="spacer"></span>
      <span class="chip ${item.kind}">${kindLabel(item.kind)}</span>
    </div>
    <div class="community-detail-head">
      <div>
        <div class="community-detail-name">${escapeHtml(item.name)}</div>
        <div class="card-sub mono">${escapeHtml(item.id)} · v${escapeHtml(item.version)} · ${escapeHtml(
          item.publisher
        )}</div>
      </div>
    </div>
    ${preview}
    <p class="community-desc">${escapeHtml(item.description)}</p>
    <dl class="community-meta">
      <div><dt>发布者</dt><dd>${escapeHtml(item.publisher)}</dd></div>
      <div><dt>版本</dt><dd class="mono">${escapeHtml(item.version)}</dd></div>
      <div><dt>平台</dt><dd>${escapeHtml(item.platforms.join("、"))}</dd></div>
      <div><dt>API 版本</dt><dd class="mono">${item.apiVersion}</dd></div>
      <div><dt>包大小</dt><dd>${formatBytes(item.packageSize)}</dd></div>
      <div><dt>发布时间</dt><dd class="mono">${escapeHtml(item.publishedAt || "—")}</dd></div>
      <div><dt>SHA-256</dt><dd class="mono community-sha">${escapeHtml(item.sha256)}</dd></div>
      ${item.sourceUrl ? `<div><dt>来源</dt><dd class="mono community-url">${escapeHtml(item.sourceUrl)}</dd></div>` : ""}
      ${item.license ? `<div><dt>许可</dt><dd>${escapeHtml(item.license)}</dd></div>` : ""}
    </dl>
    ${isDriver ? `<div class="community-warning"><strong>第三方驱动</strong><span>驱动是可执行程序，安装后由宿主以当前用户身份启动；本客户端只校验包结构与摘要，不代表发布者可信。</span></div>` : ""}
    ${status}
    ${actions}
    ${
      job?.status === "downloading" || job?.status === "verifying" || job?.status === "installing"
        ? `<div class="card-sub">下载期间不会改变正在推流的内容。</div>`
        : ""
    }
  `;

  panel.querySelector<HTMLButtonElement>("#community-download")?.addEventListener("click", () => {
    void downloadCommunity(item, root, ctx);
  });
  panel.querySelector<HTMLButtonElement>("#community-install")?.addEventListener("click", () => {
    if (job) void installCommunity(item, job, root, ctx);
  });
  panel.querySelector<HTMLButtonElement>("#community-use")?.addEventListener("click", () => {
    ctx.setPage("devices", item.kind === "driver" ? "all" : "local");
  });
  panel.querySelector<HTMLInputElement>("#community-driver-confirm")?.addEventListener("change", (event) => {
    community.driverConfirmed = (event.target as HTMLInputElement).checked;
    renderCommunityDetail(root, ctx);
  });
}

async function downloadCommunity(item: ResourceItem, root: HTMLElement, ctx: PageContext): Promise<void> {
  try {
    const job = await api.communityDownload(item.kind, item.id, item.version);
    community.jobs.set(resourceKey(item), job);
    renderCommunityList(root, ctx);
    renderCommunityDetail(root, ctx);
  } catch (error) {
    ctx.toast(String(error), "error");
  }
}

async function installCommunity(
  item: ResourceItem,
  job: DownloadJob,
  root: HTMLElement,
  ctx: PageContext
): Promise<void> {
  const confirmed = item.kind === "driver" ? community.driverConfirmed : true;
  try {
    community.jobs.set(resourceKey(item), { ...job, status: "installing" });
    renderCommunityDetail(root, ctx);
    const result = await api.communityInstall(job.id, confirmed);
    community.jobs.set(resourceKey(item), { ...job, status: "installed" });
    await refreshCommunityInstalled(ctx);
    await refreshHostData(ctx);
    if (item.kind === "driver") await ctx.refreshDevices();
    ctx.toast(
      result.restartRequired
        ? "安装完成；重启工作台后生效"
        : item.kind === "driver"
          ? "驱动已安装；已重新检查设备匹配"
          : "安装完成，本地主题/场景目录已刷新"
    );
    renderCommunityList(root, ctx);
    renderCommunityDetail(root, ctx);
  } catch (error) {
    community.jobs.set(resourceKey(item), { ...job, status: "ready" });
    ctx.toast(String(error), "error");
    renderCommunityDetail(root, ctx);
  }
}

/// Polled from the shell's shared interval while the community page is open.
export async function pollCommunity(ctx: PageContext): Promise<void> {
  const page = document.getElementById("community-page");
  if (!page) return;
  for (const [key, job] of community.jobs) {
    if (!["downloading", "verifying", "ready"].includes(job.status)) continue;
    try {
      const fresh = await api.communityJob(job.id);
      // Another poll, a retry or an installation may have replaced this job.
      if (community.jobs.get(key) !== job) continue;
      if (fresh.status === job.status && fresh.downloaded === job.downloaded) continue;
      community.jobs.set(key, fresh);
      if (fresh.status === "failed") ctx.toast(fresh.error ?? "下载失败", "error");
      else if (fresh.status === "ready" && job.status !== "ready") ctx.toast("下载完成，摘要校验通过");
      renderCommunityDetail(page, ctx);
    } catch (error) {
      if (community.jobs.get(key) !== job) continue;
      community.jobs.set(key, { ...job, status: "failed", error: String(error) });
      ctx.toast(String(error), "error");
      renderCommunityDetail(page, ctx);
    }
  }
}

// --------------------------------------------------------------------- icons
function icon(name: string): string {
  const paths: Record<string, string> = {
    refresh: `<path d="M20 11a8 8 0 1 0-2.3 5.7"/><path d="M20 5v6h-6"/>`,
    play: `<path d="M8 5.5v13l11-6.5z"/>`,
    stop: `<rect x="6" y="6" width="12" height="12" rx="2"/>`,
    download: `<path d="M12 4v11M7 10l5 5 5-5"/><path d="M5 20h14"/>`,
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
