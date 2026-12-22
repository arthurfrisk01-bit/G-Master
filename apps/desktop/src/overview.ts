import { streamLabel } from "./api";
import type { AppState } from "./main";
import type { PageContext } from "./pages";
import { demoLoad, isMock, type Metrics } from "./api";
import "./overview.css";

const samples: { time: number; metrics: Metrics }[] = [];
let temperature = false;

function instrument(i: number, label: string) {
  const memory = i === 2;
  const ticks = Array.from({length:49}, (_, j) => {
    const angle = j * 5.5 - 132;
    const major = j % 8 === 0;
    return `<g transform="rotate(${angle})">
      <path d="M0 -53v${major ? 9 : 4}" stroke-width="${major ? 2 : 1}" stroke="${!memory && j >= 36 ? '#ed6449' : 'currentColor'}"/>
      ${major && !memory ? `<text y="3" transform="translate(0 -36) rotate(${-angle})">${j*2.5}</text>` : ""}
    </g>`;
  }).join("");
  return `<section class="ov-meter">
    <div class="ov-water" aria-hidden="true">${[0,1].map(() => '<svg viewBox="0 0 400 32" preserveAspectRatio="none"><path d="M0 16Q50 -9 100 16T200 16T300 16T400 16V32H0Z"/></svg>').join("")}</div>
    <div class="ov-number"><h2>${label}</h2><strong id="ov-value-${i}">—</strong><small>%</small></div>
    <div class="ov-dial">
      <svg viewBox="-60 -60 120 120" aria-hidden="true">
        ${ticks}
        ${memory ? '<circle class="ov-ring" r="41" pathLength="360" transform="rotate(138)"/><text y="-14">GiB</text>' :
        '<g class="ov-hand"><path d="M-2 10L-.7 -49H.7L2 10Z" fill="#f65332"/></g><circle r="6" fill="currentColor"/><circle r="2.7" fill="#b8bac3"/>'}
      </svg>
      <b id="ov-info-${i}">—</b>
    </div>
  </section>`;
}

export function renderOverview(root: HTMLElement, ctx: PageContext): void {
  root.innerHTML = `<div id="overview-v3">
    <header><h1>系统状态</h1><span id="ov-source"></span></header>
    <div class="ov-cards">
      ${["CPU", "GPU", "内存"].map((label,i) => instrument(i,label)).join("")}
    </div>
    <div class="ov-panels">
      <section>
        <h2>性能趋势<div class="ov-tabs"><button>占用率</button><button>温度</button></div></h2>
        <div class="ov-legend"><b>CPU</b><b>GPU</b><b id="ov-memory">内存</b><span>最近 60 秒</span></div>
        <div id="ov-plot"></div>
      </section>
      <section>
        <h2>设备状态<button data-devices="all">查看全部 →</button></h2>
        <div class="ov-row">已匹配驱动<strong id="ov-ready"></strong></div>
        <button class="ov-row" data-devices="missing">缺少驱动<strong id="ov-missing"></strong></button>
        <div class="ov-row">全局推流<strong id="ov-stream"></strong><button id="ov-toggle"></button></div>
        <div id="ov-errors"></div>
      </section>
    </div>
  </div>`;
  root.querySelectorAll<HTMLButtonElement>(".ov-tabs button").forEach((button, i) => {
    button.onclick = () => {
      temperature = i === 1;
      updateOverview(ctx.state);
    };
  });
  const toggle = root.querySelector<HTMLButtonElement>("#ov-toggle")!;
  toggle.onclick = async () => {
    toggle.disabled = true;
    try {
      if (ctx.state.runtime.desired) await ctx.stopRuntime();
      else await ctx.startRuntime();
    } finally {
      toggle.disabled = false;
      if (toggle.isConnected) updateOverview(ctx.state);
    }
  };
  updateOverview(ctx.state);
}

function plot(now: number): string {
  const max = temperature ? 120 : 100;
  const paths = (["cpu", "gpu", "mem"] as const).map(key => {
    if (temperature && key === "mem") return "";
    let previous = -Infinity;
    let d = "";
    for (const { time, metrics } of samples) {
      const v = key === "mem" ? metrics.memUsed / metrics.memTotal * 100 : temperature ? metrics[key === "cpu" ? "cpuTemp" : "gpuTemp"] : metrics[key];
      if (!Number.isFinite(v) || v < 0 || (temperature && !v)) {
        previous = -Infinity;
        continue;
      }
      const x = 600 - (now - time) / 100;
      d += `${time - previous > 2500 ? "M" : "L"}${x.toFixed(1)},${Math.max(0, max - v).toFixed(1)}`;
      previous = time;
    }
    return d.includes("L") ? `<path class="ov-${key}" d="${d}" vector-effect="non-scaling-stroke"/>` : "";
  }).join("");
  return `<div class="ov-axis">${[4,3,2,1,0].map(n => `<span>${n * max / 4}${temperature ? "°C" : "%"}</span>`).join("")}</div>
    <div class="ov-grid">${paths ? `<svg viewBox="0 0 600 ${max}" preserveAspectRatio="none" aria-hidden="true">${paths}</svg>` : "暂无趋势数据"}</div>
    <div class="ov-time"><span>−60 s</span><span>−45 s</span><span>−30 s</span><span>−15 s</span><span>现在</span></div>`;
}

export function updateOverview(s: AppState): void {
  const m = s.metrics;
  const now = Date.now();
  if (m && isMock() && !samples.length) {
    for (let i = 50; i > 0; --i) samples.push({time: now - i*1200, metrics: {...m, ...demoLoad(1-i)}});
  }
  if (m && samples[samples.length - 1]?.metrics !== m) samples.push({ time: now, metrics: m });
  while (samples.length && now - samples[0].time > 60000) samples.shift();
  const root = document.getElementById("overview-v3");
  if (!root) return;
  const el = (id: string) => root.querySelector<HTMLElement>("#ov-" + id)!;
  const devices = s.boot.devices;
  const total = devices.length;
  const ready = devices.filter(d => d.driver).length;
  const usage = [m?.cpu, m?.gpu, m?.memTotal ? m.memUsed/m.memTotal*100 : undefined];
  usage.forEach((v,i) => {
    const pct = v != null && Number.isFinite(v) && v >= 0 ? Math.min(v,100) : null;
    const number = el("value-" + i);
    number.textContent = pct == null ? "—" : String(Math.round(pct));
    const meter = number.closest<HTMLElement>(".ov-meter")!;
    meter.style.setProperty("--level", (pct ?? 0) + "%");
    const info = el("info-" + i);
    if (i === 2) {
      info.textContent = m?.memTotal ? m.memUsed.toFixed(1) + " / " + m.memTotal.toFixed(0) : "—";
      meter.style.setProperty("--arc", String((pct ?? 0)*2.64));
    } else {
      const t = i ? m?.gpuTemp : m?.cpuTemp;
      const valid = t != null && Number.isFinite(t) && t > 0;
      info.textContent = valid ? Math.round(t) + "°C" : "—";
      meter.style.setProperty("--angle", (valid ? Math.min(t,120)*2.2-132 : -132) + "deg");
      meter.classList.toggle("no-temp", !valid);
    }
  });
  el("memory").hidden = temperature;
  el("source").textContent = m?.demo || s.boot.demoMetrics ? "DEMO" : "";
  el("ready").textContent = ready + " 台";
  el("missing").textContent = (total - ready) + " 台　›";
  el("missing").style.color = ready < total ? "var(--warn)" : "";
  el("stream").textContent = streamLabel(s.runtime);
  el("toggle").textContent = s.runtime.desired ? "停止推流" : "启动推流";
  el("errors").textContent = [s.boot.pluginErrors.length ? `${s.boot.pluginErrors.length} 个插件加载失败` : "", s.runtime.lastError ? "推流异常" : ""].filter(Boolean).join(" · ");
  root.querySelectorAll(".ov-tabs button").forEach((btn, i) => btn.setAttribute("aria-pressed", String(temperature === (i === 1))));
  el("plot").innerHTML = plot(now);
}

