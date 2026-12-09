"use strict";

const $ = (id) => document.getElementById(id);
const state = { lastFrame: -1, scene: null, theme: null, connected: null };

async function api(path, options) {
  const response = await fetch(path, options);
  let body = null;
  try {
    body = await response.json();
  } catch (error) {
    body = null;
  }
  if (!response.ok) {
    throw new Error((body && body.error) || `HTTP ${response.status}`);
  }
  return body;
}

function setText(id, text) {
  const element = $(id);
  if (element) {
    element.textContent = text;
  }
}

function fixed(value, digits) {
  return Number.isFinite(value) ? value.toFixed(digits) : "--";
}

function formatUptime(totalSeconds) {
  const seconds = Math.max(0, Math.floor(totalSeconds));
  const hours = String(Math.floor(seconds / 3600)).padStart(2, "0");
  const minutes = String(Math.floor((seconds % 3600) / 60)).padStart(2, "0");
  const rest = String(seconds % 60).padStart(2, "0");
  return `${hours}:${minutes}:${rest}`;
}

function showWarnings(warnings) {
  const element = $("warnings");
  if (Array.isArray(warnings) && warnings.length > 0) {
    element.textContent = warnings.join("；");
    element.classList.remove("hidden");
  } else {
    element.classList.add("hidden");
  }
}

function drawSpark(id, values, min, max, color) {
  const canvas = $(id);
  if (!canvas) {
    return;
  }
  const ratio = window.devicePixelRatio || 1;
  const width = canvas.clientWidth || 240;
  const height = 44;
  if (canvas.width !== Math.round(width * ratio)) {
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
  }
  const ctx = canvas.getContext("2d");
  ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
  ctx.clearRect(0, 0, width, height);

  ctx.strokeStyle = "rgba(147, 160, 180, 0.12)";
  ctx.lineWidth = 1;
  for (let line = 1; line < 3; line += 1) {
    const y = (height * line) / 3;
    ctx.beginPath();
    ctx.moveTo(0, y);
    ctx.lineTo(width, y);
    ctx.stroke();
  }

  if (!Array.isArray(values) || values.length < 2) {
    return;
  }
  const range = Math.max(1e-6, max - min);
  const points = values.map((value, index) => ({
    x: (index / (values.length - 1)) * width,
    y: height - ((Math.min(max, Math.max(min, value)) - min) / range) * height,
  }));

  ctx.beginPath();
  points.forEach((point, index) => {
    if (index === 0) {
      ctx.moveTo(point.x, point.y);
    } else {
      ctx.lineTo(point.x, point.y);
    }
  });
  ctx.strokeStyle = color;
  ctx.lineWidth = 2;
  ctx.lineJoin = "round";
  ctx.stroke();

  ctx.lineTo(width, height);
  ctx.lineTo(0, height);
  ctx.closePath();
  ctx.fillStyle = `${color}22`;
  ctx.fill();
}

function applyStatus(status) {
  state.connected = true;
  state.scene = status.scene;
  state.theme = status.theme;

  $("status-dot").className = "dot live";
  setText("status-text", "预览运行中");
  setText("source-text", status.source);
  setText("scene-label", status.scene);
  setText("size-label", `${status.size}×${status.size}`);
  setText("fps-label", `${status.fps} fps`);

  const metrics = status.metrics;
  setText("cpu-value", fixed(metrics.cpu_percent, 0));
  setText("temp-value", fixed(metrics.cpu_temp_c, 1));
  setText("mem-value", fixed(metrics.mem_used_gib, 1));
  setText("mem-total", `/ ${fixed(metrics.mem_total_gib, 0)} GiB`);
  setText("gpu-value", fixed(metrics.gpu_percent, 0));
  setText("gpu-temp", metrics.gpu_temp_c > 0 ? `${fixed(metrics.gpu_temp_c, 1)} °C` : "不可用");
  setText("fan-value", metrics.fan_rpm > 0 ? String(metrics.fan_rpm) : "—");
  setText(
    "net-value",
    `↓ ${fixed(metrics.net_down_mbps, 1)}  ↑ ${fixed(metrics.net_up_mbps, 1)} Mbps`,
  );

  setText("fact-source", status.source);
  setText("fact-config", status.config_path || "未确定");
  setText("fact-frames", String(status.frames));
  setText("fact-uptime", formatUptime(status.uptime_secs));

  const tempPercent = Math.min(100, Math.max(0, metrics.cpu_temp_c));
  const memPercent =
    metrics.mem_total_gib > 0
      ? Math.min(100, (metrics.mem_used_gib / metrics.mem_total_gib) * 100)
      : 0;
  const fanPercent = Math.min(100, (metrics.fan_rpm / 2400) * 100);
  $("temp-meter").style.width = `${tempPercent}%`;
  $("mem-meter").style.width = `${memPercent}%`;
  $("fan-meter").style.width = `${fanPercent}%`;

  drawSpark("cpu-spark", metrics.cpu_history, 0, 100, "#3ddbd0");
  drawSpark("gpu-spark", metrics.gpu_history, 0, 100, "#b388ff");
  const netMax = Math.max(10, ...(metrics.net_history || [0]));
  drawSpark("net-spark", metrics.net_history, 0, netMax, "#7aa2ff");

  if (status.frames !== state.lastFrame) {
    state.lastFrame = status.frames;
    const image = $("preview");
    image.src = `/preview.png?frame=${status.frames}`;
    image.onload = () => $("preview-placeholder").classList.add("hidden");
    image.onerror = () => $("preview-placeholder").classList.remove("hidden");
  }

  document.querySelectorAll("[data-scene]").forEach((button) => {
    button.classList.toggle("active", button.dataset.scene === status.scene);
  });
  document.querySelectorAll("[data-theme]").forEach((button) => {
    button.classList.toggle("active", button.dataset.theme === status.theme);
  });
  showWarnings(status.warnings);
  if (status.last_error) {
    showWarnings([status.last_error]);
  }
}

function showDisconnected() {
  if (state.connected === false) {
    return;
  }
  state.connected = false;
  $("status-dot").className = "dot down";
  setText("status-text", "控制台已断开");
}

async function refresh() {
  try {
    const status = await api("/api/status");
    applyStatus(status);
  } catch (error) {
    showDisconnected();
  }
}

async function loadScenes() {
  const data = await api("/api/scenes");
  const host = $("scenes");
  data.scenes.forEach((name) => {
    const button = document.createElement("button");
    button.type = "button";
    button.dataset.scene = name;
    button.textContent = name;
    button.addEventListener("click", () => switchScene(name));
    host.appendChild(button);
  });
}

async function switchScene(name) {
  try {
    await api(`/api/scene?name=${encodeURIComponent(name)}`, { method: "POST" });
    await refresh();
  } catch (error) {
    showWarnings([error.message]);
  }
}

async function switchTheme(name) {
  try {
    await api(`/api/theme?name=${encodeURIComponent(name)}`, { method: "POST" });
    await refresh();
  } catch (error) {
    showWarnings([error.message]);
  }
}

async function loadThemes() {
  const data = await api("/api/themes");
  const host = $("themes");
  data.themes.forEach((name) => {
    const button = document.createElement("button");
    button.type = "button";
    button.dataset.theme = name;
    button.textContent = name === "dark" ? "Dark" : name === "midnight" ? "Midnight" : name;
    button.addEventListener("click", () => switchTheme(name));
    host.appendChild(button);
  });
}

Promise.all([loadScenes(), loadThemes()])
  .then(refresh)
  .catch((error) => {
    showDisconnected();
    showWarnings([error.message]);
  });

setInterval(refresh, 1000);
