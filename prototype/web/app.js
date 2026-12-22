import * as api from "./api.js";
import { isOfflineError } from "./api.js";
import {
  cloneCurve,
  renderFanCurveEditor,
  validateFanCurveClient,
} from "./fan_curve.js";

const VIEW_META = {
  overview: { title: "总览仪表盘", subtitle: "实时遥测与快捷控制" },
  performance: { title: "性能与功耗", subtitle: "EC 性能模式 · PL1 / PL2 / PL4 功耗墙" },
  fan: { title: "风扇曲线", subtitle: "RamFan1p5 · 16 档双曲线编辑与安全护栏" },
  battery: { title: "电池与键盘", subtitle: "电池健康保护与单区键盘状态" },
  diagnostics: { title: "状态与审计", subtitle: "硬件健康、协议核验与操作审计" },
};

const MODES = [
  { id: "office", name: "静音办公", en: "OFFICE", icon: "feather", desc: "日常轻负载，安静节能", register: "0x0751=0xA0" },
  { id: "gaming", name: "游戏均衡", en: "GAMING", icon: "gamepad", desc: "游戏场景的性能与噪音平衡", register: "0x0751=0x00" },
  { id: "turbo", name: "狂暴性能", en: "TURBO", icon: "flame", desc: "释放更高持续功耗", register: "0x0751=0x10" },
  { id: "custom", name: "自定义", en: "CUSTOM", icon: "sliders", desc: "手动设定 PL1 / PL2 / PL4", register: "0x0751=0x00 + 0x0726.7" },
];

const MODE_ICONS = {
  office: '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20.24 12.24a6 6 0 0 0-8.49-8.49L5 10.5V19h8.5z"/><path d="M16 8 2 22"/><path d="M17.5 15H9"/></svg>',
  gaming: '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="2" y="6" width="20" height="12" rx="5"/><path d="M6 12h4M8 10v4"/><circle cx="15.5" cy="11" r="0.8" fill="currentColor"/><circle cx="17.5" cy="13" r="0.8" fill="currentColor"/></svg>',
  turbo: '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 2.5c1.2 2.8 4.5 5 4.5 9.2A4.5 4.5 0 0 1 12 16.2a4.5 4.5 0 0 1-4.5-4.5c0-1.9.9-3.6 2-5-.1 1.6.7 2.8 2 3.1-.3-2.5.1-4.9.5-7.3Z"/><path d="M12 21.5a6.5 6.5 0 0 0 6.5-6.5c0-1.2-.3-2.3-.8-3.2"/><path d="M5.5 15a6.5 6.5 0 0 0 6.5 6.5"/></svg>',
  custom: '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3"/><path d="M2 14h4M10 8h4M18 16h4"/></svg>',
};

const MODE_LABELS = {
  office: "静音办公",
  gaming: "游戏均衡",
  turbo: "狂暴性能",
  custom: "自定义",
  unknown: "未知模式",
};

const OFFICIAL_PL_REFERENCE = {
  office: { pl1: 35, pl2: 35, pl4: 70 },
  gaming: { pl1: 65, pl2: 65, pl4: 100 },
  turbo: { pl1: 90, pl2: 90, pl4: 100 },
};

const BATTERY_MODES = [
  { id: "high", label: "High", name: "充满优先", desc: "充满优先：适合需要最大离线续航的场景。", code: "Bit4=0 · Bit5=0", short: "High 充满" },
  { id: "middle", label: "Middle", name: "均衡保护", desc: "均衡保护：日常插电折中选择，兼顾容量与寿命。", code: "Bit4=1 · Bit5=0", short: "Middle 均衡" },
  { id: "low", label: "Low", name: "长期养护", desc: "长期养护：降低满电压力，适合长期插电使用。", code: "Bit4=0 · Bit5=1", short: "Low 养护" },
];

const KEYBOARD_SWATCHES = ["#38bdf8", "#10b981", "#f59e0b", "#ef4444", "#a78bfa", "#f472b6", "#fafafa"];

const AUDIT_FILTERS = [
  { id: "all", label: "全部" },
  { id: "ok", label: "ok" },
  { id: "denied", label: "denied" },
  { id: "error", label: "error" },
];

const PROTOCOL_ROWS = [
  { key: "temperature_registers", label: "温度 EC 候选寄存器 0x043E / 0x044F", note: "GCUService 未引用，仅作为只读候选值展示，不作为受信温度源" },
  { key: "keyboard_0x078C", label: "单区键盘 0x078C 编码", note: "实机 0x62 与原厂 SingleZone setter 输出不一致，写入保持拦截" },
  { key: "myfancci_0x07AB", label: "旧版 0x07AB 模式索引", note: "仅旧版 Intel/QC 路径使用，本机 RamFan1p5 路径不写" },
  { key: "ramfan1p5_0x07C6_bit2", label: "RamFan1p5 开关 0x07C6 Bit2", note: "掩码 0x04，读改写保留 Whisper Mode 低两位" },
  { key: "fan_curve_duty_scale_2", label: "风扇曲线占空比 ×2 (0..200)", note: "原厂 SetEcFanTable / GetEcFanTable 静态实证" },
  { key: "gpu_fan_high_0x046C_low_0x046B", label: "GPU 副风扇非连续字节序", note: "高字节 0x046C，低字节 0x046B" },
  { key: "fan_table_hysteresis_physical_direction", label: "曲线迟滞物理比较方向", note: "仅由官方表静态推断，采用保守结构护栏" },
];

const ACTION_LABELS = {
  ec_write: "EC 写入",
  set_performance_mode: "切换性能模式",
  set_fan_boost: "强力冷却",
  set_fan_curve: "写入风扇曲线",
  reset_fan_curve_default: "恢复默认风扇表",
  set_battery_mode: "电池保护",
  set_keyboard_backlight: "键盘背光",
  write_lock: "写入锁",
};

function fallbackCurve() {
  const active = [
    { id: 0, up_t: 0, down_t: 48, duty: 0 },
    { id: 1, up_t: 50, down_t: 62, duty: 50 },
    { id: 2, up_t: 80, down_t: 255, duty: 80 },
  ];
  return [
    ...active,
    ...Array.from({ length: 13 }, (_, i) => ({ id: i + 3, up_t: 255, down_t: 255, duty: 80 })),
  ];
}

function readStorage(key) {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

function writeStorage(key, value) {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    /* 隐私模式或 file:// 下禁用持久化即可 */
  }
}

const params = new URLSearchParams(window.location.search);

const store = {
  tab: "overview",
  theme: readStorage("mr_theme") === "light" ? "light" : "dark",
  loading: true,
  offline: false,
  lastUpdatedAt: null,
  health: null,
  telemetry: null,
  state: null,
  audit: [],
  auditFilter: "all",
  history: {
    cpuUsage: [],
    gpuTemp: [],
    gpuPower: [],
    cpuFan: [],
    gpuFan: [],
  },
  draftPl: null,
  plDirty: false,
  draftFan: {
    side: "cpu",
    refMode: "gaming",
    cpu: null,
    gpu: null,
    enable: true,
    dirty: false,
    enableTouched: false,
    editor: null,
    dragging: false,
  },
  busy: new Set(),
  demo: {
    enabled: params.get("demo") === "1",
    forceLoading: false,
    forceOffline: false,
    forceConflict: false,
    forceNvmlSleep: false,
    forceEmptyAudit: false,
  },
  api,
  offlineAt: 0,
  nextReconnectAt: 0,
  offlineLevel: 0,
  polling: false,
  stateRefreshing: false,
  lastTelemetryStamp: null,
  lastError: null,
  maxHistory: 60,
  confirmAction: null,
  confirmBusy: false,
  dialogBusy: false,
  pollingCount: 0,
  pollTimer: null,
};

function $(id) {
  return document.getElementById(id);
}

function qsa(selector, root = document) {
  return Array.from(root.querySelectorAll(selector));
}

function icon(name, className = "") {
  return `<svg class="icon ${className}" aria-hidden="true"><use href="#i-${name}"></use></svg>`;
}

function escapeHtml(value) {
  return String(value ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

function clamp(value, min, max) {
  return Math.max(min, Math.min(max, value));
}

function isFiniteNumber(value) {
  return typeof value === "number" && Number.isFinite(value);
}

function fmt(value, digits = 0, fallback = "—") {
  if (!isFiniteNumber(value)) return fallback;
  return digits > 0 ? value.toFixed(digits) : String(Math.round(value));
}

function hexByte(value, width = 2) {
  if (!Number.isInteger(value)) return "—";
  return value.toString(16).toUpperCase().padStart(width, "0");
}

function rgbToHex(rgb) {
  return `#${rgb.map((value) => clamp(Math.round(value), 0, 255).toString(16).padStart(2, "0")).join("")}`;
}

function hexToRgb(hex) {
  const match = /^#?([0-9a-f]{6})$/i.exec(String(hex || ""));
  if (!match) return null;
  const value = parseInt(match[1], 16);
  return [(value >> 16) & 255, (value >> 8) & 255, value & 255];
}

function formatClock(timestamp) {
  if (!timestamp) return "—";
  try {
    return new Intl.DateTimeFormat("zh-CN", {
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
      hour12: false,
    }).format(new Date(timestamp));
  } catch {
    return "—";
  }
}

function formatAuditTime(timestamp) {
  const date = new Date(timestamp);
  if (Number.isNaN(date.getTime())) return escapeHtml(timestamp || "—");
  const pad = (value) => String(value).padStart(2, "0");
  return `${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

function isBusy(key) {
  return store.busy.has(key);
}

function setBusy(key, value) {
  if (value) store.busy.add(key);
  else store.busy.delete(key);
}

function effectiveOffline() {
  return store.offline || (store.demo.enabled && store.demo.forceOffline);
}

function effectiveLoading() {
  return (store.loading && !store.telemetry) || (store.demo.enabled && store.demo.forceLoading);
}

function effectiveHealth() {
  if (!store.health) return null;
  if (store.demo.enabled && store.demo.forceConflict) {
    return {
      ...store.health,
      conflicts: ["GCUService.exe", "GamingCenter3_Cross.exe"],
    };
  }
  return store.health;
}

function effectiveTelemetry() {
  if (!store.telemetry) return null;
  if (store.demo.enabled && store.demo.forceNvmlSleep) {
    const candidate = store.telemetry.ec_temperature_candidates?.gpu_0x044F ?? null;
    return {
      ...store.telemetry,
      gpu_available: false,
      gpu_temp_verified: false,
      gpu_temp: candidate,
      gpu_temp_source: "ec_candidate:0x044F",
      gpu_error: "NVML 暂不可用（模拟：独显 D3Cold 休眠）",
      gpu_power_w: null,
      gpu_usage: null,
      gpu_memory_utilization_pct: null,
      gpu_memory_used_mb: null,
      gpu_memory_total_mb: null,
      gpu_core_clock_mhz: null,
      nvml: { available: false, error: "NVML 暂不可用（模拟：独显 D3Cold 休眠）" },
    };
  }
  return store.telemetry;
}

function effectiveAudit() {
  if (store.demo.enabled && store.demo.forceEmptyAudit) return [];
  return Array.isArray(store.audit) ? store.audit : [];
}

function isWriteUnlocked() {
  const health = effectiveHealth();
  return Boolean(health && health.write_capable === true && health.read_only === false);
}

function writeBlockReason() {
  if (effectiveOffline()) return "实时连接中断：等待恢复后再操作";
  const health = effectiveHealth();
  if (!health) return "尚未获取安全状态";
  if (store.demo.enabled && store.demo.forceConflict) return "原厂进程冲突模拟中：请先退出原厂控制台或复位模拟";
  if (health.write_capable === false) return "硬只读观测模式：如需写入请带 --allow-write 启动";
  if (health.read_only !== false) return "只读锁定：点击右上角锁徽章解锁 EC 写入";
  return "";
}

function canWriteNow() {
  return !writeBlockReason();
}

function pushHistory(key, value) {
  if (!isFiniteNumber(value)) return;
  const list = store.history[key];
  list.push(value);
  if (list.length > store.maxHistory) list.shift();
}

function pushTelemetry(telemetry) {
  if (!telemetry) return;
  const stamp = telemetry.timestamp || String(Date.now());
  if (stamp === store.lastTelemetryStamp) return;
  store.lastTelemetryStamp = stamp;
  pushHistory("cpuUsage", telemetry.cpu_usage);
  pushHistory(
    "gpuTemp",
    telemetry.gpu_temp_verified
      ? telemetry.gpu_temp
      : telemetry.ec_temperature_candidates?.gpu_0x044F,
  );
  pushHistory("cpuFan", telemetry.cpu_fan_rpm);
  pushHistory("gpuFan", telemetry.gpu_fan_rpm);
  pushHistory("gpuPower", telemetry.gpu_power_w);
}

function applyTheme(theme, persist = true) {
  const value = theme === "light" ? "light" : "dark";
  store.theme = value;
  document.documentElement.dataset.theme = value;
  const root = $("appRoot");
  if (root) root.dataset.theme = value;
  const text = $("themeToggleText");
  const use = $("themeToggle")?.querySelector("use");
  if (text) text.textContent = value === "dark" ? "切换浅色" : "切换深色";
  if (use) use.setAttribute("href", value === "dark" ? "#i-sun" : "#i-moon");
  if (persist) writeStorage("mr_theme", value);
}

function showToast({
  type = "info",
  title = "",
  message = "",
  duration = 4000,
}) {
  const container = $("toast-root");
  if (!container) return;
  const iconName = { success: "i-check", error: "i-alert", warning: "i-alert", info: "i-info" }[type] || "i-info";
  const toast = document.createElement("div");
  toast.className = `toast is-${type}`;
  toast.setAttribute("role", type === "error" ? "alert" : "status");
  toast.innerHTML = `
    <div class="toast-icon"><svg class="icon icon-sm"><use href="#${iconName}"></use></svg></div>
    <div class="toast-content">
      ${title ? `<div class="toast-title">${escapeHtml(title)}</div>` : ""}
      ${message ? `<div class="toast-msg">${escapeHtml(message)}</div>` : ""}
    </div>
    <button type="button" class="toast-close" aria-label="关闭提示">${icon("x", "icon-sm")}</button>
  `;
  const close = () => {
    if (!toast.isConnected || toast.classList.contains("is-leaving")) return;
    toast.classList.add("is-leaving");
    setTimeout(() => toast.remove(), 190);
  };
  toast.querySelector(".toast-close")?.addEventListener("click", close);
  container.appendChild(toast);
  while (container.children.length > 4) {
    container.firstElementChild?.remove();
  }
  if (duration > 0) setTimeout(close, duration);
}

function toastSuccess(title, message = "") {
  showToast({ type: "success", title, message });
}
function toastError(title, message = "") {
  showToast({ type: "error", title, message, duration: 4000 });
}
function toastWarning(title, message = "") {
  showToast({ type: "warning", title, message, duration: 4000 });
}
function toastInfo(title, message = "") {
  showToast({ type: "info", title, message });
}

function apiErrorMessage(error) {
  if (!error) return "操作失败，请稍后重试";
  return error.message || "操作失败，请稍后重试";
}

function handleActionError(error, title = "操作失败") {
  const code = error?.code;
  if (code === "READ_ONLY_LOCKED" || code === "BUS_READ_ONLY") {
    openWriteLockDialog();
    toastWarning(title, apiErrorMessage(error));
    return;
  }
  if (code === "UNVERIFIED_PROTOCOL") {
    toastWarning(title, apiErrorMessage(error));
    return;
  }
  if (code === "OEM_CONFLICT") {
    toastError(title, apiErrorMessage(error));
    pollTick();
    return;
  }
  if (isOfflineError(error)) {
    toastWarning(title, "与本地服务的连接已中断，已保留末次快照并等待自动重连");
    return;
  }
  toastError(title, apiErrorMessage(error));
}

function renderSparkline(values, { id, color = "var(--accent)" }) {
  const points = (Array.isArray(values) ? values : []).filter(isFiniteNumber).slice(-60);
  if (points.length < 2) {
    return '<div class="sparkline-empty">等待更多采样…</div>';
  }
  const width = 180;
  const height = 40;
  const padX = 3;
  const padY = 4;
  let min = Math.min(...points);
  let max = Math.max(...points);
  if (max - min < 1) {
    min -= 1;
    max += 1;
  }
  const coords = points.map((value, index) => {
    const x = padX + (index / Math.max(1, points.length - 1)) * (width - padX * 2);
    const y = padY + (1 - (value - min) / (max - min)) * (height - padY * 2);
    return [Number(x.toFixed(2)), Number(y.toFixed(2))];
  });
  const line = coords.map(([x, y], index) => `${index === 0 ? "M" : "L"}${x} ${y}`).join(" ");
  const area = `${line} L${coords[coords.length - 1][0]} ${height} L${coords[0][0]} ${height} Z`;
  return `
    <svg class="sparkline" viewBox="0 0 ${width} ${height}" preserveAspectRatio="none" role="img" aria-label="最近 ${points.length} 个采样点趋势">
      <defs>
        <linearGradient id="${id}" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stop-color="${color}" stop-opacity="0.28"></stop>
          <stop offset="1" stop-color="${color}" stop-opacity="0"></stop>
        </linearGradient>
      </defs>
      <path d="${area}" fill="url(#${id})"></path>
      <path d="${line}" fill="none" stroke="${color}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" vector-effect="non-scaling-stroke"></path>
    </svg>
  `;
}

function renderSkeleton(view) {
  const card = `
    <div class="skeleton-card">
      <div class="skeleton skeleton-block skeleton-line is-short"></div>
      <div class="skeleton skeleton-block skeleton-big"></div>
      <div class="skeleton skeleton-block skeleton-line is-wide"></div>
      <div class="skeleton skeleton-block skeleton-chart"></div>
    </div>`;
  let body = "";
  if (view === "overview") {
    body = `
      <div class="skeleton-grid">${card.repeat(4)}</div>
      <div class="skeleton-wide-card">
        <div class="skeleton skeleton-block skeleton-line is-short"></div>
        <div class="skeleton skeleton-block skeleton-line is-wide"></div>
        <div class="skeleton skeleton-block skeleton-chart"></div>
      </div>`;
  } else if (view === "performance") {
    body = `<div class="skeleton-grid">${card.repeat(4)}</div>
      <div class="skeleton-wide-card"><div class="skeleton skeleton-block skeleton-line is-short"></div><div class="skeleton skeleton-block skeleton-chart"></div></div>`;
  } else if (view === "fan") {
    body = `<div class="skeleton-wide-card" style="min-height:390px"><div class="skeleton skeleton-block skeleton-line is-short"></div><div class="skeleton skeleton-block skeleton-chart" style="height:270px"></div></div>
      <div class="skeleton-wide-card"><div class="skeleton skeleton-block skeleton-line is-wide"></div><div class="skeleton skeleton-block skeleton-chart"></div></div>`;
  } else if (view === "diagnostics") {
    body = `<div class="skeleton-wide-card"><div class="skeleton skeleton-block skeleton-line is-short"></div><div class="skeleton skeleton-block skeleton-chart"></div></div>
      <div class="skeleton-wide-card"><div class="skeleton skeleton-block skeleton-line is-wide"></div><div class="skeleton skeleton-block skeleton-chart" style="height:180px"></div></div>`;
  } else {
    body = `<div class="skeleton-grid" style="grid-template-columns:repeat(2,minmax(0,1fr))">${card.repeat(2)}</div>`;
  }
  return `
    <section class="view-section" aria-busy="true" aria-label="正在加载">
      <div class="section-head">
        <div class="section-heading">
          <div class="skeleton skeleton-block skeleton-line is-short" style="width:90px;margin-bottom:10px"></div>
          <div class="skeleton skeleton-block skeleton-line is-wide" style="height:22px;width:220px"></div>
          <div class="skeleton skeleton-block skeleton-line is-wide" style="margin-top:10px;width:360px"></div>
        </div>
      </div>
      ${body}
    </section>`;
}

function renderOfflineEmpty() {
  return `
    <section class="view-section">
      <div class="offline-state">
        <div class="offline-icon">${icon("wifi-off", "icon-lg")}</div>
        <div class="offline-title">无法连接本地硬件服务</div>
        <p class="offline-desc">请确认 <code>python -m prototype.server</code> 仍在运行。页面会保留自动重连，也可以立即手动重试。</p>
        <button type="button" class="btn btn-primary" data-action="retry-now">${icon("refresh")} 立即重试</button>
      </div>
    </section>`;
}

function renderGlobalBanner() {
  const container = $("globalBanner");
  if (!container) return;
  if (effectiveLoading()) {
    container.innerHTML = "";
    return;
  }
  const health = effectiveHealth();
  if (effectiveOffline()) {
    const demoText = store.demo.enabled && store.demo.forceOffline ? "演示模式断连 · 点击重试或复位模拟器恢复" : "自动重连倒计时：<span data-reconnect-countdown>计算中…</span>";
    container.innerHTML = `
      <div class="banner banner-danger" role="status">
        <div class="banner-icon">${icon("wifi-off")}</div>
        <div class="banner-content">
          <div class="banner-title">实时连接已断开 · 正在显示末次有效快照</div>
          <div class="banner-desc">${demoText}。恢复前不会发出任何控制写入请求${store.offlineAt ? `，断连始于 ${formatClock(store.offlineAt)}` : ""}。</div>
        </div>
        <div class="banner-actions">
          <button type="button" class="btn btn-secondary btn-sm" data-action="retry-now">${icon("refresh", "icon-sm")} 立即重试</button>
        </div>
      </div>`;
    updateCountdownDOM();
    return;
  }
  const conflicts = Array.isArray(health?.conflicts) ? health.conflicts : [];
  if (conflicts.length > 0) {
    container.innerHTML = `
      <div class="banner banner-warning" role="status">
        <div class="banner-icon">${icon("alert")}</div>
        <div class="banner-content">
          <div class="banner-title">检测到原厂控制进程占用 EC 通道</div>
          <div class="banner-desc">请先退出机械革命电竞控制台及原厂后台服务，再执行受控写入，避免抢占 EC 导致状态异常。</div>
          <div class="banner-chips">${conflicts.map((name) => `<span class="chip chip-danger chip-mono">${escapeHtml(name)}</span>`).join("")}</div>
        </div>
        <div class="banner-actions">
          <button type="button" class="btn btn-secondary btn-sm" data-nav="diagnostics">${icon("shield", "icon-sm")} 查看诊断</button>
        </div>
      </div>`;
    return;
  }
  if (!health || health.driver_ok === false || health.project_id !== 0x19) {
    const detail = !health
      ? "尚未取得完整健康状态"
      : health.driver_ok === false
        ? `EC 驱动不可用${health.error ? `：${health.error}` : ""}`
        : `ProjectID 为 ${health.project_id === null ? "未知" : `0x${hexByte(Number(health.project_id))}`}，期望 0x19 (GM5HG0A)`;
    container.innerHTML = `
      <div class="banner banner-danger" role="alert">
        <div class="banner-icon">${icon("alert")}</div>
        <div class="banner-content">
          <div class="banner-title">驱动或机型校验异常 · 所有写入保持拦截</div>
          <div class="banner-desc">${escapeHtml(detail)}。请确认服务运行在目标机型上，且 ACPIDriver 服务正常。</div>
        </div>
        <div class="banner-actions">
          <button type="button" class="btn btn-secondary btn-sm" data-action="retry-now">${icon("refresh", "icon-sm")} 重试</button>
          <button type="button" class="btn btn-ghost btn-sm" data-nav="diagnostics">诊断</button>
        </div>
      </div>`;
    return;
  }
  if (health.write_capable === false) {
    container.innerHTML = `
      <div class="banner banner-info" role="status">
        <div class="banner-icon">${icon("lock")}</div>
        <div class="banner-content">
          <div class="banner-title">硬只读观测模式（如需写入请带 <code>--allow-write</code> 启动）</div>
          <div class="banner-desc">当前进程 <code>write_capable=false</code>，会话无法解锁写入；所有控制保持禁用。若确需写入，请暂停原厂控制台后使用 <code>python -m prototype.server --allow-write</code> 重启服务。</div>
        </div>
        <div class="banner-actions">
          <button type="button" class="btn btn-secondary btn-sm" data-action="open-lock-dialog">${icon("info", "icon-sm")} 查看说明</button>
        </div>
      </div>`;
    return;
  }
  if (health.read_only === true) {
    container.innerHTML = `
      <div class="banner banner-info" role="status">
        <div class="banner-icon">${icon("lock")}</div>
        <div class="banner-content">
          <div class="banner-title">会话级只读保护已启用</div>
          <div class="banner-desc">底层总线具备写能力，但会话锁仍处于只读状态。解锁需显式确认口令，所有写入仍受白名单与安全护栏约束。</div>
        </div>
        <div class="banner-actions">
          <button type="button" class="btn btn-secondary btn-sm" data-action="open-lock-dialog">${icon("unlock", "icon-sm")} 管理写入锁</button>
        </div>
      </div>`;
    return;
  }
  container.innerHTML = "";
}

function updateCountdownDOM() {
  qsa("[data-reconnect-countdown]").forEach((el) => {
    if (store.demo.enabled && store.demo.forceOffline) {
      el.textContent = "演示模式 · 可手动恢复";
      return;
    }
    const remaining = Math.max(0, Math.ceil(((store.nextReconnectAt || Date.now()) - Date.now()) / 1000));
    el.textContent = remaining > 0 ? `${remaining} 秒后自动重连` : "正在重连…";
  });
}

function renderShell() {
  const meta = VIEW_META[store.tab] || VIEW_META.overview;
  const title = $("pageTitle");
  const subtitle = $("pageSubtitle");
  if (title) title.textContent = meta.title;
  if (subtitle) subtitle.textContent = meta.subtitle;
  qsa("[data-nav]").forEach((button) => {
    if (button.closest(".sidebar")) {
      button.classList.toggle("is-active", button.dataset.nav === store.tab);
    }
  });
  const themeUse = $("themeToggle")?.querySelector("use");
  const themeText = $("themeToggleText");
  if (themeUse) themeUse.setAttribute("href", store.theme === "dark" ? "#i-sun" : "#i-moon");
  if (themeText) themeText.textContent = store.theme === "dark" ? "切换浅色" : "切换深色";

  const health = effectiveHealth();
  const offline = effectiveOffline();
  const loading = effectiveLoading();
  const sidebarDot = $("sidebarDot");
  if (sidebarDot) {
    sidebarDot.className = `status-dot ${offline ? "is-danger" : loading ? "is-pending" : health?.driver_ok ? "is-ok" : "is-warn"}`;
  }
  const projectEl = $("sidebarProject");
  if (projectEl) projectEl.textContent = health?.project_id != null ? `0x${hexByte(Number(health.project_id))}` : "—";
  const modeEl = $("sidebarMode");
  if (modeEl) modeEl.textContent = store.state?.mode ? MODE_LABELS[store.state.mode] || "未知模式" : "等待状态";
  const busEl = $("sidebarBus");
  if (busEl) busEl.textContent = health?.mode ? `${health.mode}${offline ? " · 离线" : ""}` : "—";

  const liveDot = $("liveDot");
  const lastUpdated = $("lastUpdated");
  if (liveDot) {
    liveDot.className = `live-dot ${loading ? "is-loading" : offline ? "is-offline" : "is-live"}`;
  }
  if (lastUpdated) {
    if (loading && !store.telemetry) lastUpdated.textContent = "正在连接…";
    else if (offline) lastUpdated.textContent = `离线 · ${store.lastUpdatedAt ? `末次 ${formatClock(store.lastUpdatedAt)}` : "等待重连"}`;
    else lastUpdated.textContent = store.lastUpdatedAt ? `实时 · ${formatClock(store.lastUpdatedAt)}` : "等待采样";
  }

  const lockBadge = $("lockBadge");
  if (lockBadge) {
    const use = lockBadge.querySelector("use");
    let cls = "lock-badge";
    let text = "只读保护";
    let title = "管理写入锁";
    if (health) {
      if (health.write_capable === false) {
        cls += " is-hard";
        text = "硬只读";
        title = "进程级硬只读（write_capable=false），需以 --allow-write 重启服务";
        use?.setAttribute("href", "#i-lock");
      } else if (health.read_only) {
        cls += " is-soft";
        text = "只读保护";
        title = "会话级只读锁（read_only=true），点击管理写入锁";
        use?.setAttribute("href", "#i-lock");
      } else {
        cls += " is-unlocked";
        text = "写入已解锁";
        title = "会话写入锁已解除，点击管理";
        use?.setAttribute("href", "#i-unlock");
      }
    }
    lockBadge.className = cls;
    lockBadge.title = title;
    const badgeText = $("lockBadgeText");
    if (badgeText) badgeText.textContent = text;
  }

  const quickBoost = $("quickBoostButton");
  const boostOn = Boolean(store.state?.fan_boost);
  const boostBusy = isBusy("fan-boost");
  if (quickBoost) {
    const blockReason = writeBlockReason();
    quickBoost.classList.toggle("is-active", boostOn);
    quickBoost.classList.toggle("is-busy", boostBusy);
    quickBoost.disabled = boostBusy || Boolean(blockReason);
    quickBoost.title = boostBusy ? "操作进行中…" : blockReason || (boostOn ? "关闭一键强冷" : "开启一键强冷");
    quickBoost.setAttribute("aria-pressed", String(boostOn));
    const use = quickBoost.querySelector("use");
    if (use) use.setAttribute("href", boostBusy ? "#i-refresh" : "#i-snowflake");
    const text = $("quickBoostText");
    if (text) text.textContent = boostBusy ? "切换中…" : boostOn ? "强冷已开" : "强力冷却";
  }
}

function renderDemo() {
  const root = $("demoRoot");
  if (!root) return;
  if (!store.demo.enabled) {
    root.hidden = true;
    root.innerHTML = "";
    return;
  }
  root.hidden = false;
  const items = [
    ["forceLoading", "模拟首次加载"],
    ["forceOffline", "模拟服务离线"],
    ["forceConflict", "模拟原厂进程冲突"],
    ["forceNvmlSleep", "模拟 NVML 独显休眠"],
    ["forceEmptyAudit", "模拟空审计日志"],
  ];
  const existingDrawer = root.querySelector("details.demo-drawer");
  const isOpen = existingDrawer instanceof HTMLDetailsElement ? existingDrawer.open : false;
  root.innerHTML = `
    <details class="demo-drawer"${isOpen ? " open" : ""}>
      <summary class="demo-head">
        <span class="demo-title">${icon("bug", "icon-sm")} 状态模拟器</span>
        <span class="demo-sub">?demo=1</span>
      </summary>
      <div class="demo-body" role="group" aria-label="演示状态复选框">
        ${items
          .map(
            ([key, label]) => `
              <label class="demo-check">
                <input type="checkbox" data-demo-toggle="${key}" ${store.demo[key] ? "checked" : ""}>
                <span>${label}</span>
              </label>`,
          )
          .join("")}
      </div>
      <button type="button" class="demo-reset" data-demo-reset>全部复位</button>
      <div class="demo-foot">仅修改前端模拟状态，不会改变后端设备或写入 EC。</div>
    </details>`;
}

function renderOverview() {
  const t = effectiveTelemetry();
  const s = store.state;
  const health = effectiveHealth();
  const cpuUsage = t?.cpu_usage;
  const cpuTemp = t?.cpu_temp;
  const cores = t?.cpu_logical_cores;
  const gpuAvailable = Boolean(t?.gpu_available);
  const gpuTemp = t?.gpu_temp;
  const gpuName = t?.gpu_name || "NVIDIA GPU";
  const gpuUsed = t?.gpu_memory_used_mb;
  const gpuTotal = t?.gpu_memory_total_mb;
  const gpuPct = gpuTotal > 0 && gpuUsed != null ? (gpuUsed / gpuTotal) * 100 : null;
  const cpuRpm = t?.cpu_fan_rpm;
  const gpuRpm = t?.gpu_fan_rpm;
  const battery = t?.battery_percent;
  const batterySource = t?.battery_source || "—";
  const acOnline = t?.ac_online;
  const memPct = t?.memory_percent;
  const memUsedGb = t?.memory_used_mb != null ? t.memory_used_mb / 1024 : null;
  const memTotalGb = t?.memory_total_mb != null ? t.memory_total_mb / 1024 : null;
  const mode = s?.mode || "unknown";
  const fanBoost = Boolean(s?.fan_boost);
  const ramfan = Boolean(s?.ramfan1p5?.enabled);
  const currentModeLabel = MODE_LABELS[mode] || "未知模式";

  const gpuBody = gpuAvailable
    ? `
      <div class="kpi-value-row">
        <span class="kpi-value num">${fmt(gpuTemp, 0)}</span><span class="kpi-unit">°C</span>
        <span class="badge badge-success">${icon("check", "icon-sm")} NVML 在线</span>
      </div>
      <div class="kpi-sub" title="${escapeHtml(gpuName)}">${escapeHtml(gpuName)}</div>
      <div class="kpi-stats">
        <div class="stat-row"><span class="stat-label">实时功耗</span><span class="stat-value num">${fmt(t?.gpu_power_w, 2)} W</span></div>
        <div class="stat-row"><span class="stat-label">核心频率</span><span class="stat-value num">${fmt(t?.gpu_core_clock_mhz, 0)} MHz</span></div>
        <div class="stat-row"><span class="stat-label">GPU 利用率</span><span class="stat-value num">${fmt(t?.gpu_usage, 0)}%</span></div>
        <div class="stat-row"><span class="stat-label">显存利用率</span><span class="stat-value num">${fmt(t?.gpu_memory_utilization_pct, 0)}%</span></div>
      </div>
      <div style="margin-top:10px">
        <div class="progress"><div class="progress-bar is-success" style="width:${clamp(gpuPct ?? 0, 0, 100).toFixed(1)}%"></div></div>
        <div class="progress-meta"><span>显存占用</span><span class="num">${fmt(gpuUsed, 0)} / ${fmt(gpuTotal, 0)} MB</span></div>
      </div>`
    : `
      <div class="kpi-value-row">
        <span class="kpi-value num">${isFiniteNumber(gpuTemp) ? fmt(gpuTemp, 0) : "—"}</span><span class="kpi-unit">°C</span>
        <span class="badge badge-unverified">UNVERIFIED</span>
      </div>
      <div class="kpi-sub">NVML 休眠 / 不可用 · 已仅降级 GPU 卡片</div>
      <div class="degraded-box">
        ${icon("alert", "icon-sm")}
        <div><strong>独显已休眠或 NVML 暂不可用</strong>：${escapeHtml(t?.gpu_error || "NVML 暂无响应，可能处于 D3Cold 休眠，页面会自动重试唤醒后的读取。")} 上方温度为未验证的 EC 候选值。</div>
      </div>
      <div class="kpi-stats">
        <div class="stat-row"><span class="stat-label">实时功耗</span><span class="stat-value num">—</span></div>
        <div class="stat-row"><span class="stat-label">核心频率</span><span class="stat-value num">—</span></div>
        <div class="stat-row"><span class="stat-label">GPU 利用率</span><span class="stat-value num">—</span></div>
        <div class="stat-row"><span class="stat-label">显存占用</span><span class="stat-value num">—</span></div>
      </div>`;

  const boostButton = (compact = false) => {
    const busy = isBusy("fan-boost");
    const blockReason = writeBlockReason();
    const disabled = busy || Boolean(blockReason);
    const title = busy ? "操作进行中…" : blockReason || (fanBoost ? "关闭一键强冷" : "开启一键强冷");
    return `
      <button type="button" class="boost-button ${fanBoost ? "is-active" : ""} ${busy ? "is-busy" : ""}" data-action="toggle-fan-boost" aria-pressed="${fanBoost}" title="${escapeHtml(title)}" ${disabled ? "disabled" : ""}>
        ${busy ? '<span class="spinner"></span>' : icon("snowflake")}
        ${fanBoost ? "强力冷却已开启" : "一键强力冷却"}
      </button>`;
  };

  const writeReason = writeBlockReason();
  return `
    <section class="view-section" aria-label="总览仪表盘">
      <div class="kpi-grid">
        <article class="kpi-card">
          <div class="kpi-top">
            <div class="kpi-label">${icon("cpu", "icon-sm")} CPU 处理器</div>
            <div class="kpi-icon">${icon("cpu")}</div>
          </div>
          <div class="kpi-value-row">
            <span class="kpi-value num">${fmt(cpuUsage, 1)}</span><span class="kpi-unit">% 利用率</span>
          </div>
          <div class="kpi-sub">${fmt(cores, 0)} 逻辑核心 · Ryzen 7 8845H</div>
          <div class="kpi-stats">
            <div class="stat-row">
              <span class="stat-label">温度候选</span>
              <span class="stat-value num unverified-temp" title="${escapeHtml(t?.ec_temperature_candidates?.note || "EC 0x043E 仅作候选只读观测；GCUService 未引用，协议 UNVERIFIED")}">${fmt(cpuTemp, 0)}°C <span class="badge badge-unverified">UNVERIFIED</span></span>
            </div>
            <div class="stat-row"><span class="stat-label">系统平台</span><span class="stat-value">GM5HG0A</span></div>
          </div>
          <div class="kpi-spark">${renderSparkline(store.history.cpuUsage, { id: "sparkCpu", color: "var(--accent)" })}</div>
        </article>

        <article class="kpi-card">
          <div class="kpi-top">
            <div class="kpi-label">${icon("gpu", "icon-sm")} GPU 独显</div>
            <div class="kpi-icon is-violet">${icon("gpu")}</div>
          </div>
          ${gpuBody}
          <div class="kpi-spark">${renderSparkline(store.history.gpuTemp, { id: "sparkGpu", color: "var(--violet)" })}</div>
        </article>

        <article class="kpi-card">
          <div class="kpi-top">
            <div class="kpi-label">${icon("fan", "icon-sm")} 双风扇转速</div>
            <div class="kpi-icon is-success">${icon("fan")}</div>
          </div>
          <div class="kpi-value-row">
            <span class="kpi-value num">${fmt(cpuRpm, 0)}</span><span class="kpi-unit">RPM · CPU 主风扇</span>
          </div>
          <div class="kpi-sub">GPU 副风扇 <span class="num">${fmt(gpuRpm, 0)} RPM</span></div>
          <div class="kpi-stats">
            <div class="stat-row"><span class="stat-label">强力冷却</span><span class="stat-value"><span class="badge ${fanBoost ? "badge-danger" : "badge-neutral"}">${fanBoost ? "已开启" : "未开启"}</span></span></div>
            <div class="stat-row"><span class="stat-label">RamFan1p5</span><span class="stat-value"><span class="badge ${ramfan ? "badge-info" : "badge-neutral"}">${ramfan ? "自定义已启用" : "默认策略"}</span></span></div>
          </div>
          <div class="kpi-spark">${renderSparkline(store.history.cpuFan, { id: "sparkFan", color: "var(--success)" })}</div>
        </article>

        <article class="kpi-card">
          <div class="kpi-top">
            <div class="kpi-label">${icon("battery", "icon-sm")} 电源与内存</div>
            <div class="kpi-icon is-warning">${icon("memory")}</div>
          </div>
          <div class="kpi-value-row">
            <span class="kpi-value num">${fmt(battery, 0)}</span><span class="kpi-unit">% 电池电量</span>
            <span class="badge ${acOnline === true ? "badge-success" : acOnline === false ? "badge-warning" : "badge-neutral"}">${acOnline === true ? "AC 在线" : acOnline === false ? "电池供电" : "供电未知"}</span>
          </div>
          <div class="kpi-sub">${t?.battery_charging ? "正在充电" : acOnline === true ? "已连接电源 · 未充电" : "电池状态"} · 来源 ${escapeHtml(batterySource)}</div>
          <div style="margin-top:12px">
            <div class="progress"><div class="progress-bar ${memPct >= 85 ? "is-warning" : "is-success"}" style="width:${clamp(memPct ?? 0, 0, 100).toFixed(1)}%"></div></div>
            <div class="progress-meta"><span>系统内存</span><span class="num">${fmt(memUsedGb, 1)} / ${fmt(memTotalGb, 1)} GB · ${fmt(memPct, 1)}%</span></div>
          </div>
          <div class="kpi-spark">${renderSparkline(store.history.gpuPower, { id: "sparkPower", color: "var(--warning)" })}</div>
        </article>
      </div>

      <div class="card quick-controls">
        <div class="quick-control-group">
          <span class="quick-label">性能模式</span>
          <div class="segmented" role="group" aria-label="快捷性能模式">
            ${MODES.map((modeItem) => {
              const busy = isBusy(`mode:${modeItem.id}`);
              const disabled = busy || Boolean(writeReason);
              const title = busy ? "操作进行中…" : writeReason || `切换到${modeItem.name}`;
              return `<button type="button" class="segmented-btn ${mode === modeItem.id ? "is-active" : ""} ${busy ? "is-busy" : ""}" data-action="set-mode" data-mode="${modeItem.id}" aria-pressed="${mode === modeItem.id}" title="${escapeHtml(title)}" ${disabled ? "disabled" : ""}>${busy ? '<span class="spinner"></span>' : icon(modeItem.icon, "icon-sm")} ${modeItem.name}</button>`;
            }).join("")}
          </div>
        </div>
        <div class="quick-divider"></div>
        <div class="quick-control-group">
          <span class="quick-label">散热</span>
          ${boostButton()}
        </div>
        <div class="quick-spacer"></div>
        <span class="hint" style="display:inline-flex;align-items:center;gap:6px" title="${escapeHtml(writeReason || "写入已解锁")}">
          ${isWriteUnlocked() ? `${icon("unlock", "icon-sm")} 写入已解锁 · 操作仍受四重门禁保护` : `${icon("lock", "icon-sm")} ${escapeHtml(writeReason || "只读保护中")}`}
        </span>
      </div>
    </section>`;
}

function getOfficialReference(mode) {
  const live = store.state?.official_power_limit_reference?.[mode];
  if (live && ["pl1", "pl2", "pl4"].every((key) => Number.isInteger(live[key]))) {
    return { pl1: live.pl1, pl2: live.pl2, pl4: live.pl4 };
  }
  return { ...OFFICIAL_PL_REFERENCE[mode] };
}

function getModeReference(mode) {
  if (mode === "custom") return getDraftPl();
  const live = store.state?.default_power_limits?.[mode];
  if (live && [live.pl1, live.pl2, live.pl4].every((v) => Number.isInteger(v) && v >= 15)) {
    return { pl1: live.pl1, pl2: live.pl2, pl4: live.pl4 };
  }
  return getOfficialReference(mode);
}

function getDraftPl() {
  if (!store.draftPl || typeof store.draftPl !== "object") {
    store.draftPl = { pl1: 65, pl2: 65, pl4: 100 };
  }
  return store.draftPl;
}

function validatePlDraft(draft) {
  const errors = {};
  const { pl1, pl2, pl4 } = draft;
  if (!Number.isInteger(pl1) || pl1 < 15 || pl1 > 90) errors.pl1 = "PL1 必须是 15–90 W 的整数";
  if (!Number.isInteger(pl2) || pl2 < 15 || pl2 > 90) errors.pl2 = "PL2 必须是 15–90 W 的整数";
  if (!Number.isInteger(pl4) || pl4 < 15 || pl4 > 100) errors.pl4 = "PL4 必须是 15–100 W 的整数";
  if (!errors.pl1 && !errors.pl2 && pl1 > pl2) errors.pl2 = "PL2 必须大于或等于 PL1";
  if (!errors.pl2 && !errors.pl4 && pl2 > pl4) errors.pl4 = "PL4 必须大于或等于 PL2";
  const list = Object.values(errors);
  return { ok: list.length === 0, errors, message: list[0] || "" };
}

function plValidationHtml(validation) {
  if (validation.ok) {
    return `${icon("check")}<span><strong>功耗墙配置通过本地校验</strong> · 15 ≤ PL1 ≤ PL2 ≤ PL4 ≤ 100 W，且 PL1/PL2 ≤ 90 W。最终由服务端护栏再次校验。</span>`;
  }
  return `${icon("alert")}<span><strong>功耗墙配置需要修正</strong>：${escapeHtml(validation.message)}</span>`;
}

function updatePLValidationDOM() {
  if (store.tab !== "performance") return;
  const validation = validatePlDraft(getDraftPl());
  const keys = ["pl1", "pl2", "pl4"];
  keys.forEach((key) => {
    const input = document.querySelector(`[data-pl-input="${key}"]`);
    const errorEl = document.querySelector(`[data-pl-error="${key}"]`);
    const message = validation.errors[key] || "";
    if (input) {
      input.classList.toggle("is-invalid", Boolean(message));
      input.setAttribute("aria-invalid", message ? "true" : "false");
    }
    if (errorEl) {
      errorEl.hidden = !message;
      errorEl.innerHTML = message ? `${icon("alert", "icon-sm")} ${escapeHtml(message)}` : "";
    }
  });
  const validationEl = $("plValidation");
  if (validationEl) {
    validationEl.className = `form-alert ${validation.ok ? "is-ok" : "is-error"}`;
    validationEl.innerHTML = plValidationHtml(validation);
  }
  const applyBtn = $("applyCustomPlBtn");
  if (applyBtn) {
    const blocked = writeBlockReason();
    applyBtn.disabled = !validation.ok || isBusy("mode:custom") || Boolean(blocked);
    applyBtn.title = isBusy("mode:custom") ? "操作进行中…" : blocked || "应用 Custom PL1 / PL2 / PL4";
  }
}

function syncParam(key) {
  const range = document.querySelector(`[data-pl-range="${key}"]`);
  const number = document.querySelector(`[data-pl-input="${key}"]`);
  const value = getDraftPl()[key];
  if (range) {
    const limits = { pl1: [15, 90], pl2: [15, 90], pl4: [15, 100] }[key];
    range.value = String(clamp(Number.isFinite(value) ? value : limits[0], limits[0], limits[1]));
  }
  if (number) {
    number.value = Number.isFinite(value) ? String(value) : "";
  }
}

function syncPLDomFromDraft() {
  ["pl1", "pl2", "pl4"].forEach(syncParam);
  updatePLValidationDOM();
}

function renderPerformance() {
  const s = store.state;
  const currentMode = s?.mode || "unknown";
  const draft = getDraftPl();
  const validation = validatePlDraft(draft);
  const draftRef = getOfficialReference(currentMode === "office" || currentMode === "gaming" || currentMode === "turbo" ? currentMode : "turbo");
  const blockReason = writeBlockReason();

  const modeCards = MODES.map((item) => {
    const limits = getModeReference(item.id);
    const active = currentMode === item.id;
    const busy = isBusy(`mode:${item.id}`);
    const locked = item.id !== "custom" && Boolean(blockReason);
    const disabled = busy || locked;
    const title = busy ? "操作进行中…" : locked ? blockReason : item.id === "custom" ? "配置并应用 Custom 功耗墙" : `切换到${item.name}`;
    const sub = item.id === "custom" && store.plDirty ? "草稿未应用" : item.desc;
    return `
      <button type="button" class="mode-card ${active ? "is-active" : ""} ${busy ? "is-busy" : ""}" data-action="mode-card" data-mode="${item.id}" aria-pressed="${active}" title="${escapeHtml(title)}" ${disabled ? "disabled" : ""}>
        <div class="mode-card-head">
          <div class="mode-card-icon">${busy ? '<span class="spinner"></span>' : MODE_ICONS[item.id] || icon(item.icon)}</div>
          <div><div class="mode-name">${item.name}</div><div class="mode-en">${item.en}</div></div>
        </div>
        <div class="hint">${sub}${active ? " · 当前生效" : ""}</div>
        <div class="mode-limits">
          <div class="mode-limit"><div class="mode-limit-label">PL1</div><div class="mode-limit-value num">${fmt(limits.pl1, 0)}<span class="mode-limit-unit">W</span></div></div>
          <div class="mode-limit"><div class="mode-limit-label">PL2</div><div class="mode-limit-value num">${fmt(limits.pl2, 0)}<span class="mode-limit-unit">W</span></div></div>
          <div class="mode-limit"><div class="mode-limit-label">PL4</div><div class="mode-limit-value num">${fmt(limits.pl4, 0)}<span class="mode-limit-unit">W</span></div></div>
        </div>
        <div class="mode-card-foot"><span class="mode-register">${item.register}</span><span>${active ? '<span class="badge badge-info">当前生效</span>' : "点击切换 →"}</span></div>
      </button>`;
  }).join("");

  const plRow = (key, label, sub, min, max) => {
    const value = draft[key];
    const error = validation.errors[key] || "";
    const valueAttr = Number.isFinite(value) ? String(value) : "";
    const rangeValue = Number.isFinite(value) ? clamp(value, min, max) : min;
    return `
      <div class="pl-row">
        <div class="pl-row-head"><label class="pl-label" for="${key}-number">${label}<small>${sub}</small></label></div>
        <div class="pl-range-wrap">
          <input class="range" type="range" min="${min}" max="${max}" step="1" value="${rangeValue}" data-pl-range="${key}" aria-label="${label} 滑块">
          <div class="pl-number-wrap">
            <input class="pl-number ${error ? "is-invalid" : ""}" id="${key}-number" type="number" min="${min}" max="${max}" step="1" value="${valueAttr}" data-pl-input="${key}" inputmode="numeric" aria-label="${label} 瓦数" aria-invalid="${error ? "true" : "false"}">
            <span class="pl-unit">W</span>
          </div>
        </div>
        <div class="field-error" data-pl-error="${key}" ${error ? "" : "hidden"}>${error ? `${icon("alert", "icon-sm")} ${escapeHtml(error)}` : ""}</div>
      </div>`;
  };

  return `
    <section class="view-section" aria-label="性能与功耗">
      <div class="section-head">
        <div class="section-heading">
          <div class="eyebrow">${icon("zap", "icon-sm")} PERFORMANCE &amp; POWER</div>
          <h2 class="section-title">性能模式与功耗墙</h2>
          <p class="section-desc">当前生效：<span class="badge badge-info">${currentModeLabel(currentMode)}</span> · 0x0751 回读 <code>0x${hexByte(s?.mode_register_0x0751 ?? 0)}</code> · 0x0726 自定义标志 <code>0x${hexByte(s?.custom_mode_flag_0x0726 ?? 0)}</code></p>
        </div>
        <div class="section-actions">
          <span class="chip chip-mono">${isWriteUnlocked() ? "写路径已解锁" : "只读保护中"}</span>
        </div>
      </div>

      <div class="mode-grid">${modeCards}</div>

      <div class="card custom-panel">
        <div class="card-header">
          <div class="card-title-group">
            <div class="card-icon">${icon("sliders")}</div>
            <div>
              <h3 class="card-title">Custom 功耗墙</h3>
              <p class="card-desc">与原厂 RamFan1p5 路径一致：先由模式卡片切换 Custom，再依次写入 <code>0x0783 → 0x0784 → 0x0785</code>。当前 EC 回读：<span class="num">${fmt(s?.power_limits?.pl1, 0)} / ${fmt(s?.power_limits?.pl2, 0)} / ${fmt(s?.power_limits?.pl4, 0)} W</span></p>
            </div>
          </div>
          <span class="badge ${store.plDirty ? "badge-warning" : "badge-neutral"}">${store.plDirty ? "草稿未应用" : "与 EC 同步"}</span>
        </div>
        <div class="card-body">
          <div class="pl-form">
            ${plRow("pl1", "PL1", "持续功耗 · 15–90 W", 15, 90)}
            ${plRow("pl2", "PL2", "短时功耗 · 15–90 W", 15, 90)}
            ${plRow("pl4", "PL4", "峰值功耗 · 15–100 W", 15, 100)}
          </div>
          <div id="plValidation" class="form-alert ${validation.ok ? "is-ok" : "is-error"}">${plValidationHtml(validation)}</div>
          <div class="formula-strip">
            ${icon("shield", "icon-sm")}
            <span>安全约束：<span class="mono">15 ≤ PL1 ≤ PL2 ≤ PL4 ≤ 100</span>，且 <span class="mono">PL1 ≤ 90</span>、<span class="mono">PL2 ≤ 90</span>（W）。写入前还会重新校验机型、原厂冲突与白名单。</span>
          </div>
          <div class="form-actions">
            <button type="button" class="btn btn-primary ${isBusy("mode:custom") ? "is-busy" : ""}" id="applyCustomPlBtn" data-action="apply-custom-pl" title="${escapeHtml(isBusy("mode:custom") ? "操作进行中…" : blockReason || "应用 Custom PL1 / PL2 / PL4")}" ${!validation.ok || isBusy("mode:custom") || blockReason ? "disabled" : ""}>
              ${isBusy("mode:custom") ? '<span class="spinner"></span>正在应用…' : `${icon("save")} 应用自定义功耗墙`}
            </button>
            <button type="button" class="btn btn-secondary" data-action="restore-pl-reference">${icon("rotate")} 重置为当前模式默认参考（${draftRef.pl1}/${draftRef.pl2}/${draftRef.pl4} W）</button>
            <span class="hint">官方参考值随当前预设 / Turbo 参考；应用后会自动回读校验。</span>
          </div>
        </div>
      </div>
    </section>`;
}

function currentModeLabel(mode) {
  return MODE_LABELS[mode] || "未知模式";
}

function ensureFanDraft() {
  const source = store.state?.fan_table;
  if (!Array.isArray(store.draftFan.cpu) || store.draftFan.cpu.length !== 16) {
    store.draftFan.cpu = cloneCurve(source?.cpu?.length === 16 ? source.cpu : fallbackCurve());
  }
  if (!Array.isArray(store.draftFan.gpu) || store.draftFan.gpu.length !== 16) {
    store.draftFan.gpu = cloneCurve(source?.gpu?.length === 16 ? source.gpu : fallbackCurve());
  }
  return store.draftFan;
}

function activeCount(points) {
  const index = (Array.isArray(points) ? points : []).findIndex((row) => Number(row?.up_t) === 255);
  return index === -1 ? (Array.isArray(points) ? points.length : 0) : index;
}

function activeTempForSide(side) {
  const t = effectiveTelemetry();
  if (!t) return null;
  if (side === "cpu") return isFiniteNumber(t.cpu_temp) ? t.cpu_temp : null;
  if (isFiniteNumber(t.gpu_temp) && t.gpu_temp_verified) return t.gpu_temp;
  if (isFiniteNumber(t.ec_temperature_candidates?.gpu_0x044F)) {
    return t.ec_temperature_candidates.gpu_0x044F;
  }
  return isFiniteNumber(t.gpu_temp) ? t.gpu_temp : null;
}

function referenceCurve(side, mode = store.draftFan.refMode) {
  const table = store.state?.default_fan_tables?.[mode];
  if (table && Array.isArray(table[side]) && table[side].length === 16) {
    return cloneCurve(table[side]);
  }
  return cloneCurve(fallbackCurve());
}

function syncFanTail(side) {
  const curves = ensureFanDraft();
  const curve = curves[side];
  if (!Array.isArray(curve) || curve.length !== 16) return;
  const count = activeCount(curve);
  if (count < 1 || count >= 16) return;
  const lastDuty = Number(curve[count - 1].duty);
  if (!Number.isFinite(lastDuty)) return;
  for (let i = count; i < 16; i += 1) {
    curve[i].duty = lastDuty;
    curve[i].up_t = 255;
    curve[i].down_t = 255;
  }
}

function fanDirtyBadgeHtml() {
  const dirty = store.draftFan.dirty || store.draftFan.enableTouched;
  return `<span id="fanDirtyBadge" class="badge ${dirty ? "badge-warning" : "badge-neutral"}">${dirty ? "草稿未写入" : "与当前 EC 同步"}</span>`;
}

function fanValidationHtml() {
  const curves = ensureFanDraft();
  const cpuV = validateFanCurveClient(curves.cpu, "CPU");
  const gpuV = validateFanCurveClient(curves.gpu, "GPU");
  const errors = [...cpuV.errors, ...gpuV.errors];
  if (!errors.length) {
    return `
      <div class="curve-validation is-ok" id="curveValidationSummary">
        ${icon("check")}
        <div class="curve-validation-content">
          <strong>CPU 与 GPU 曲线通过本地安全护栏校验</strong>
          <div>满足 16 档结构、尾部 255、单调性与 ≥85°C / ≥75% 高温保底。最终以服务端护栏校验为准。</div>
        </div>
      </div>`;
  }
  return `
    <div class="curve-validation is-error" id="curveValidationSummary">
      ${icon("alert")}
      <div class="curve-validation-content">
        <strong>发现 ${errors.length} 项需要修正（写入已阻止）</strong>
        <ul class="error-list">
          ${errors.slice(0, 8).map((error) => `<li class="error-item">${escapeHtml(error.message)}</li>`).join("")}
          ${errors.length > 8 ? `<li class="error-item">还有 ${errors.length - 8} 项未显示…</li>` : ""}
        </ul>
      </div>
    </div>`;
}

function renderFanTableRows() {
  const curves = ensureFanDraft();
  const side = store.draftFan.side;
  const curve = curves[side];
  const label = side.toUpperCase();
  const validation = validateFanCurveClient(curve, label);
  const errorsByIndex = new Map();
  for (const error of validation.errors) {
    if (error.index === null) continue;
    if (!errorsByIndex.has(error.index)) errorsByIndex.set(error.index, []);
    errorsByIndex.get(error.index).push(error);
  }
  const count = activeCount(curve);
  return curve
    .map((row, index) => {
      const isTail = index >= count;
      const rowErrors = errorsByIndex.get(index) || [];
      const errFields = new Set(
        rowErrors
          .map((error) =>
            error.message.includes("up_t")
              ? "up_t"
              : error.message.includes("down_t")
                ? "down_t"
                : error.message.includes("duty")
                  ? "duty"
                  : null,
          )
          .filter(Boolean),
      );
      const classes = [isTail ? "is-tail" : "", rowErrors.length ? "is-error" : ""].filter(Boolean).join(" ");
      const disabled = isTail ? "disabled" : "";
      const status = rowErrors.length
        ? `<span class="row-tag text-danger" title="${escapeHtml(rowErrors.map((e) => e.message).join("；"))}">${icon("alert", "icon-sm")} 需修正</span>`
        : isTail
          ? '<span class="row-tag is-tail">未使用尾部 · 255</span>'
          : `<span class="row-tag">${icon("check", "icon-sm")} 有效档位</span>`;
      return `
        <tr class="${classes}">
          <td class="num"><span class="chip chip-mono">#${String(index).padStart(2, "0")}</span></td>
          <td class="num"><input class="num-input ${errFields.has("up_t") ? "is-invalid" : ""}" type="number" inputmode="numeric" min="0" max="255" step="1" value="${row.up_t}" data-curve-field="up_t" data-index="${index}" ${disabled} aria-label="${label} 第 ${index} 档 UpT"></td>
          <td class="num"><input class="num-input ${errFields.has("down_t") ? "is-invalid" : ""}" type="number" inputmode="numeric" min="0" max="255" step="1" value="${row.down_t}" data-curve-field="down_t" data-index="${index}" ${disabled} aria-label="${label} 第 ${index} 档 DownT"></td>
          <td class="num"><input class="num-input ${errFields.has("duty") ? "is-invalid" : ""}" type="number" inputmode="numeric" min="0" max="100" step="1" value="${row.duty}" data-curve-field="duty" data-index="${index}" ${disabled} aria-label="${label} 第 ${index} 档 Duty"></td>
          <td class="num">${Number.isFinite(Number(row.duty)) ? `<span class="mono">${Number(row.duty) * 2}</span>` : "—"}</td>
          <td>${status}</td>
        </tr>`;
    })
    .join("");
}

function renderFanCurve() {
  const curves = ensureFanDraft();
  const side = store.draftFan.side;
  const sideLabel = side === "cpu" ? "CPU 主风扇" : "GPU 副风扇";
  const refs = ["office", "gaming", "turbo"];
  const defaultTables = store.state?.default_fan_tables || {};
  const tableName = defaultTables[store.draftFan.refMode]?.name || `DefaultFanTable_${store.draftFan.refMode}`;
  const busyWrite = isBusy("fan-write");
  const busyReset = isBusy("fan-reset");
  const validation = validateFanCurveClient(curves[side], side.toUpperCase());
  const busyAny = busyWrite || busyReset;
  const blockReason = writeBlockReason();
  const curvesValid =
    validateFanCurveClient(curves.cpu, "CPU").valid &&
    validateFanCurveClient(curves.gpu, "GPU").valid;
  const writeDisabled = busyAny || Boolean(blockReason) || !curvesValid;
  const writeTitle = busyAny
    ? "操作进行中…"
    : blockReason || (!curvesValid ? "CPU/GPU 曲线存在校验错误，请先修正" : "写入自定义曲线到 EC");
  const resetTitle = busyAny ? "操作进行中…" : blockReason || "恢复官方默认风扇表";
  const refButtons = refs
    .map(
      (mode) => `<button type="button" class="ref-btn ${store.draftFan.refMode === mode ? "is-active" : ""}" data-ref-mode="${mode}" aria-pressed="${store.draftFan.refMode === mode}">${mode[0].toUpperCase()}${mode.slice(1)}</button>`,
    )
    .join("");

  return `
    <section class="view-section" aria-label="风扇曲线">
      <div class="section-head">
        <div class="section-heading">
          <div class="eyebrow">${icon("fan", "icon-sm")} RAMFAN1P5 · 16 STEP CURVE</div>
          <h2 class="section-title">风扇曲线编辑与高温护栏</h2>
          <p class="section-desc">拖拽 SVG 有效控制点或直接编辑 16 档表。坐标范围 30–100°C / 0–100%，写入 EC 时占空比自动转换为 <code>Duty × 2 (0..200)</code>；<code>≥85°C 且 &lt;75%</code> 为红色安全禁区。</p>
        </div>
        <div class="section-actions">
          <span class="chip ${store.state?.ramfan1p5?.supported === false ? "chip-warning" : "chip-info"}">${icon("shield", "icon-sm")} RamFan1p5 ${store.state?.ramfan1p5?.supported === false ? "未声明支持" : "受支持"}</span>
        </div>
      </div>

      <div class="fan-toolbar">
        <div class="fan-toolbar-left">
          <label class="switch-label" title="写入曲线时是否置位 0x07C6 Bit2">
            <input type="checkbox" class="switch-input" id="fanEnableToggle" data-fan-enable ${store.draftFan.enable ? "checked" : ""} ${busyAny ? "disabled" : ""}>
            <span class="switch-track"><span class="switch-thumb"></span></span>
            <span>RamFan1p5 总开关 <span class="hint">（0x07C6 Bit2）</span></span>
          </label>
          ${fanDirtyBadgeHtml()}
        </div>
        <div class="fan-toolbar-right">
          <span class="hint">顶部为曲线草稿编辑区；底部动作栏负责写入 EC 与恢复官方默认表。</span>
        </div>
      </div>

      <div class="card">
        <div class="card-body">
          <div class="curve-topbar">
            <div class="tabs" role="tablist" aria-label="风扇曲线对象">
              <button type="button" class="tab-btn ${side === "cpu" ? "is-active" : ""}" data-fan-side="cpu" role="tab" aria-selected="${side === "cpu"}"><span class="tab-dot"></span> CPU 主风扇</button>
              <button type="button" class="tab-btn ${side === "gpu" ? "is-active" : ""}" data-fan-side="gpu" role="tab" aria-selected="${side === "gpu"}"><span class="tab-dot"></span> GPU 副风扇</button>
            </div>
            <div class="ref-switch" role="group" aria-label="官方参考曲线">
              <span class="ref-label">参考虚线</span>
              ${refButtons}
            </div>
          </div>
          <div class="curve-legend">
            <span class="legend-item"><span class="legend-line" style="border-top-color:${side === "cpu" ? "var(--accent)" : "var(--violet)"}"></span>当前编辑 · ${sideLabel}</span>
            <span class="legend-item"><span class="legend-line is-other"></span>另一侧曲线（暗显）</span>
            <span class="legend-item"><span class="legend-line is-dashed"></span>官方参考 · ${escapeHtml(tableName)}</span>
            <span class="legend-item"><span class="legend-line is-danger"></span>高温安全禁区 ≥85°C &amp; &lt;75%</span>
          </div>
          <div class="fan-canvas-wrap">
            <div id="fanCurveCanvas" class="curve-canvas-host"></div>
          </div>
          <div class="curve-tip">
            <span><strong>操作提示</strong>：拖拽圆形控制点调整 UpT / Duty（吸附整数；X 保持非递减），起点固定在 30°C 展示；未使用尾部 255 不在画布显示。</span>
            <span class="num">${side === "cpu" ? "CPU" : "GPU"} 当前档位校验：${validation.valid ? "通过" : `${validation.errors.length} 项错误`}</span>
          </div>
          ${fanValidationHtml()}
        </div>
      </div>

      <div class="card">
        <div class="card-header">
          <div class="card-title-group">
            <div class="card-icon">${icon("chart")}</div>
            <div>
              <h3 class="card-title">16 档精确数值表 · <span id="fanTableSideLabel">${sideLabel}</span></h3>
              <p class="card-desc">有效档可编辑 UpT / DownT / Duty；尾部槽位固定 <code>255 / 255</code> 并自动延续最高档 Duty。EC 原始值列为只读换算 <code>Duty × 2</code>。</p>
            </div>
          </div>
          <span class="badge badge-neutral">16 SLOTS</span>
        </div>
        <div class="card-body">
          <div class="table-toolbar">
            <div class="table-toolbar-left">
              <span class="hint">表格与画布实时双向绑定 · 输入非法值会就近标记并阻止写入</span>
            </div>
          </div>
          <div class="table-scroll">
            <table class="data-table fan-table">
              <thead>
                <tr>
                  <th class="num" style="width:74px">档位 ID</th>
                  <th class="num">升温点 UpT(°C)</th>
                  <th class="num">降温点 DownT(°C)</th>
                  <th class="num">占空比 Duty(%)</th>
                  <th class="num">EC 原始值 (×2)</th>
                  <th>状态</th>
                </tr>
              </thead>
              <tbody id="fanTableBody">${renderFanTableRows()}</tbody>
            </table>
          </div>
          <div class="table-note">写入顺序：按原厂 <code>SetEcFanTable</code> 规则先清 <code>0x07C6 Bit2</code> → 写 CPU/GPU 移位的 UpT、DownT 与 <code>Duty×2</code> 共 94 字节 → 依据 <code>EC[0x0F00]/EC[0x0F01]</code> 恢复 Bit2 并按护栏回读校验。恢复默认表会使用魔法序列 <code>0x0F5F=mode → 0x0F5D=0xFD → 0x0F5E=0xC9</code>。</div>
        </div>
        <div class="card-footer fan-actions">
          <div class="action-group">
            <span class="action-label">恢复官方默认表</span>
            ${refs
              .map(
                (mode) => `<button type="button" class="btn btn-secondary btn-sm" data-action="reset-fan-default" data-mode="${mode}" title="${escapeHtml(resetTitle)}" ${writeDisabled ? "disabled" : ""}>${mode[0].toUpperCase()}${mode.slice(1)}</button>`,
              )
              .join("")}
          </div>
          <div class="action-group">
            <button type="button" class="btn btn-secondary" data-action="load-curve-draft" ${busyAny ? "disabled" : ""}>${icon("rotate")} 放弃草稿并重新读取 EC</button>
            <button type="button" class="btn btn-primary ${busyWrite ? "is-busy" : ""}" data-action="write-fan-curve" title="${escapeHtml(writeTitle)}" ${writeDisabled ? "disabled" : ""}>
              ${busyWrite ? '<span class="spinner"></span>正在写入…' : `${icon("save")} 写入 EC 曲线`}
            </button>
          </div>
        </div>
      </div>
    </section>`;
}

function initFanEditor() {
  if (store.draftFan.editor) {
    store.draftFan.editor.destroy();
    store.draftFan.editor = null;
  }
  const container = $("fanCurveCanvas");
  if (!container) return;
  const curves = ensureFanDraft();
  const readOnly = isBusy("fan-write") || isBusy("fan-reset");
  store.draftFan.editor = renderFanCurveEditor(container, {
    points: curves[store.draftFan.side],
    referencePoints: referenceCurve(store.draftFan.side, store.draftFan.refMode),
    activeTempC: activeTempForSide(store.draftFan.side),
    readOnly,
    onChange: handleCurveEditorChange,
  });
}

function updateFanValidationDOM() {
  const summary = $("curveValidationSummary");
  if (summary) {
    const wrapper = document.createElement("div");
    wrapper.innerHTML = fanValidationHtml().trim();
    summary.replaceWith(wrapper.firstElementChild);
  }
}

function updateFanMetaDOM() {
  const badge = $("fanDirtyBadge");
  if (badge) {
    const wrapper = document.createElement("div");
    wrapper.innerHTML = fanDirtyBadgeHtml().trim();
    badge.replaceWith(wrapper.firstElementChild);
  }
}

function refreshFanTableAndValidation() {
  const tbody = $("fanTableBody");
  if (tbody) tbody.innerHTML = renderFanTableRows();
  const sideLabel = $("fanTableSideLabel");
  if (sideLabel) sideLabel.textContent = store.draftFan.side === "cpu" ? "CPU 主风扇" : "GPU 副风扇";
  updateFanValidationDOM();
  updateFanMetaDOM();
  updateFanActionState();
}

function updateFanActionState() {
  const button = document.querySelector('[data-action="write-fan-curve"]');
  if (!button) return;
  const curves = ensureFanDraft();
  const valid =
    validateFanCurveClient(curves.cpu, "CPU").valid &&
    validateFanCurveClient(curves.gpu, "GPU").valid;
  const busy = isBusy("fan-write") || isBusy("fan-reset");
  const block = writeBlockReason();
  button.disabled = busy || Boolean(block) || !valid;
  button.title = busy
    ? "操作进行中…"
    : block || (!valid ? "CPU/GPU 曲线存在校验错误，请先修正" : "写入自定义曲线到 EC");
}

function handleCurveEditorChange(updatedPoints) {
  const side = store.draftFan.side;
  store.draftFan[side] = cloneCurve(updatedPoints);
  syncFanTail(side);
  store.draftFan.dirty = true;
  refreshFanTableAndValidation();
}

function updateFanEditorData() {
  const curves = ensureFanDraft();
  if (store.draftFan.editor) {
    store.draftFan.editor.update({
      points: curves[store.draftFan.side],
      referencePoints: referenceCurve(store.draftFan.side, store.draftFan.refMode),
      activeTempC: activeTempForSide(store.draftFan.side),
      readOnly: isBusy("fan-write") || isBusy("fan-reset"),
    });
  }
  refreshFanTableAndValidation();
}

function renderBatteryKeyboard() {
  const s = store.state;
  const t = effectiveTelemetry();
  const batteryMode = s?.battery_mode || "unknown";
  const rawBattery = s?.battery_register_0x07A6;
  const keyboard = s?.keyboard || {};
  const rawKeyboard = keyboard.raw_0x078C;
  const keyboardRaw = Number.isInteger(rawKeyboard) ? rawKeyboard : 0x62;
  const kbBrightness = (keyboardRaw & 0xe0) >> 5;
  const kbDisabled = Boolean(keyboardRaw & 0x02);
  const kbValidFlag = Boolean(keyboardRaw & 0x10);
  const batteryPercent = t?.battery_percent;
  const acOnline = t?.ac_online;
  const batterySource = t?.battery_source || "—";
  const rawHex = keyboard.raw_hex || `0x${hexByte(keyboardRaw)}`;
  const kbEnabled = keyboard.enabled !== undefined ? Boolean(keyboard.enabled) : !kbDisabled;
  const kbBrightnessRaw = Number.isInteger(keyboard.brightness) ? keyboard.brightness : kbBrightness;
  const rgbLevels = keyboard.rgb_levels && typeof keyboard.rgb_levels === "object"
    ? keyboard.rgb_levels
    : { r: 0, g: 0, b: 0 };
  const kbRgb = ["r", "g", "b"].map((channel) =>
    Math.round(clamp(Number(rgbLevels[channel] ?? 0) / 50, 0, 1) * 255),
  );
  const kbPreviewHex = rgbToHex(kbRgb);
  const kbPreviewBrightness = clamp(kbBrightnessRaw, 0, 4);
  const previewLevel = kbEnabled ? [0.14, 0.3, 0.48, 0.68, 0.92][kbPreviewBrightness] : 0.04;
  const blockReason = writeBlockReason();

  const batteryOptions = BATTERY_MODES.map((item) => {
    const active = batteryMode === item.id;
    const busy = isBusy(`battery:${item.id}`);
    const disabled = busy || Boolean(blockReason);
    const title = busy ? "操作进行中…" : blockReason || `切换到${item.short}`;
    return `
      <button type="button" class="choice-card ${active ? "is-active" : ""} ${busy ? "is-busy" : ""}" data-action="battery-mode" data-mode="${item.id}" aria-pressed="${active}" title="${escapeHtml(title)}" ${disabled ? "disabled" : ""}>
        <div class="choice-top"><span class="choice-title">${item.label}</span>${busy ? '<span class="spinner"></span>' : active ? '<span class="choice-active-badge">当前生效</span>' : '<span class="choice-radio"></span>'}</div>
        <div class="choice-desc">${item.desc}</div>
        <div class="choice-code"><span>${item.code}</span></div>
      </button>`;
  }).join("");

  const swatches = KEYBOARD_SWATCHES.map((color) => {
    const active = kbPreviewHex.toLowerCase() === color.toLowerCase();
    return `<button type="button" class="swatch ${active ? "is-active" : ""}" style="background:${color}" data-key-swatch="${color}" aria-label="只读预览颜色 ${color}" title="${color}" disabled></button>`;
  }).join("");

  return `
    <section class="view-section" aria-label="电池与键盘">
      <div class="two-col">
        <div class="card">
          <div class="card-header">
            <div class="card-title-group">
              <div class="card-icon is-success">${icon("battery-charging")}</div>
              <div>
                <h3 class="card-title">电池健康充电保护</h3>
                <p class="card-desc">通过 <code>0x07A6</code> Bit4 / Bit5 切换三档保护，读改写保留其他位（例如动态加速位）。</p>
              </div>
            </div>
            <span class="badge ${batteryMode === "unknown" ? "badge-neutral" : "badge-success"}">${batteryMode === "unknown" ? "状态未知" : batteryMode.toUpperCase()}</span>
          </div>
          <div class="card-body">
            <div class="battery-hero">
              <div class="battery-big">
                <span class="battery-big-value num" data-live="battery-percent">${fmt(batteryPercent, 0)}</span><span class="battery-big-unit">% 电量</span>
              </div>
              <div class="battery-meta">
                <span class="badge ${acOnline === true ? "badge-success" : "badge-neutral"}">${acOnline === true ? `${icon("plug", "icon-sm")} AC 在线` : acOnline === false ? "电池供电" : "供电未知"}</span>
                <span class="badge ${t?.battery_charging ? "badge-info" : "badge-neutral"}">${t?.battery_charging ? "正在充电" : "未在充电"}</span>
                <span class="chip">来源 ${escapeHtml(batterySource)}</span>
              </div>
            </div>
            <div class="battery-options">${batteryOptions}</div>
            <div class="register-strip">
              <span>当前寄存器 <strong>0x07A6</strong></span>
              <span>回读 <strong>0x${Number.isInteger(rawBattery) ? hexByte(rawBattery) : "—"}</strong></span>
              <span>Bit4=<strong>${Number.isInteger(rawBattery) ? (rawBattery >> 4) & 1 : "—"}</strong> · Bit5=<strong>${Number.isInteger(rawBattery) ? (rawBattery >> 5) & 1 : "—"}</strong></span>
            </div>
            <div class="hint" style="margin-top:10px">High: Bit4=0, Bit5=0 · Middle: Bit4=1, Bit5=0 · Low: Bit4=0, Bit5=1。切换操作仍受只读锁、原厂冲突与机型校验保护。</div>
          </div>
        </div>

        <div class="card keyboard-lock">
          <div class="card-header">
            <div class="card-title-group">
              <div class="card-icon is-danger">${icon("keyboard")}</div>
              <div>
                <h3 class="card-title">单区 RGB 键盘背光</h3>
                <p class="card-desc">SingleZone · KeyboardType=1 · 当前实机只读观测解析。</p>
              </div>
            </div>
            <span class="badge badge-unverified">${icon("lock", "icon-sm")} UNVERIFIED</span>
          </div>
          <div class="card-body">
            <div class="lock-banner">
              <div class="lock-banner-icon">${icon("lock")}</div>
              <div>
                <div class="lock-banner-title">协议保护锁定 · 写入已拦截（403 UNVERIFIED_PROTOCOL）</div>
                <div class="lock-banner-desc">实机只读 <code>0x078C = ${escapeHtml(rawHex)}</code>（Bit4=${kbValidFlag ? 1 : 0}、Bits7:5=${kbBrightness}、Bit1=${kbDisabled ? 1 : 0}），与原厂 SingleZone setter 总会置 Bit4=1 的静态输出不一致。在人工单步真机验证前，<code>0x078C</code>、<code>0x0767</code>、<code>0x0769..0x076B</code> 保持写入白名单外拦截。</div>
              </div>
            </div>
            <div class="keyboard-decode-grid">
              <div class="decode-item"><div class="decode-label">raw_hex · 0x078C</div><div class="decode-value">${escapeHtml(rawHex)} · 0b${keyboardRaw.toString(2).padStart(8, "0")}</div></div>
              <div class="decode-item"><div class="decode-label">enabled · 点亮状态</div><div class="decode-value">${kbEnabled ? "true · 已点亮" : "false · 已熄灭"} (Bit1=${kbDisabled ? 1 : 0})</div></div>
              <div class="decode-item"><div class="decode-label">brightness · 亮度</div><div class="decode-value">${kbBrightnessRaw} 级 ${kbBrightnessRaw >= 0 && kbBrightnessRaw <= 4 ? "(0..4 合法)" : "(超出 0..4)"}</div></div>
              <div class="decode-item"><div class="decode-label">rgb_levels · 0..50</div><div class="decode-value">R ${rgbLevels.r ?? "—"} · G ${rgbLevels.g ?? "—"} · B ${rgbLevels.b ?? "—"}</div></div>
            </div>

            <div id="keyboardPreview" class="keyboard-preview is-readonly" style="--preview-color:${kbPreviewHex};--preview-level:${previewLevel}">
              <div class="preview-strip" aria-label="键盘背光只读预览">
                ${Array.from({ length: 14 }, (_, i) => `<span class="preview-key" style="animation-delay:${i * 45}ms"></span>`).join("")}
              </div>
              <div class="color-controls">
                <input id="keyboardColorInput" class="color-input" type="color" value="${kbPreviewHex}" aria-label="键盘 RGB 只读预览颜色" title="协议未验证 · 预览已禁用" disabled>
                <div class="swatch-row" aria-label="预设颜色">${swatches}</div>
                <div class="brightness-group" role="group" aria-label="亮度预览">
                  ${[0, 1, 2, 3, 4].map((level) => `<button type="button" class="brightness-btn ${kbPreviewBrightness === level ? "is-active" : ""}" data-key-brightness="${level}" aria-pressed="${kbPreviewBrightness === level}" disabled>${level}</button>`).join("")}
                </div>
                <label class="switch-label">
                  <input type="checkbox" class="switch-input" id="keyboardPreviewEnabled" ${kbEnabled ? "checked" : ""} disabled>
                  <span class="switch-track"><span class="switch-thumb"></span></span>
                  <span>预览开关</span>
                </label>
              </div>
              <div class="keyboard-note">${icon("info", "icon-sm")} 以上颜色、亮度与开关控件为只读预览态（已禁用），仅展示回读字段，不会调用 <code>/api/control/keyboard</code>，也不会向 EC 写入任何字节。RGB 通道原始寄存器为 <code>0x0769..0x076B</code>（0..50 级），触发寄存器 <code>0x0767 Bit5</code>。</div>
              <button type="button" class="btn btn-danger" disabled>${icon("lock")} 写入已锁定 · UNVERIFIED</button>
            </div>
          </div>
        </div>
      </div>
    </section>`;
}

function updateKeyboardPreviewDOM({ skipColorInput = false } = {}) {
  // 键盘协议未验证：所有预览控件均为禁用只读态，由 renderBatteryKeyboard 直接渲染回读字段。
}

function protocolBadge(status) {
  if (status === "VERIFIED") return '<span class="badge badge-success">VERIFIED</span>';
  if (status === "INFERRED_STATIC_ONLY") return '<span class="badge badge-warning">INFERRED</span>';
  return '<span class="badge badge-unverified">UNVERIFIED</span>';
}

function renderAuditSection() {
  const allEntries = effectiveAudit();
  const filter = store.auditFilter || "all";
  const counts = {
    all: allEntries.length,
    ok: allEntries.filter((e) => e.status === "ok").length,
    denied: allEntries.filter((e) => e.status === "denied").length,
    error: allEntries.filter((e) => e.status === "error").length,
  };
  const filtered = (filter === "all" ? allEntries : allEntries.filter((entry) => entry.status === filter)).slice().reverse();
  const busy = isBusy("audit-refresh");
  const toolbar = `
    <div class="audit-toolbar">
      <div class="audit-toolbar-left">
        <div class="filter-group" role="group" aria-label="审计状态筛选">
          ${AUDIT_FILTERS.map((item) => `<button type="button" class="filter-btn ${filter === item.id ? "is-active" : ""}" data-audit-filter="${item.id}" aria-pressed="${filter === item.id}">${item.label} <span class="num">${counts[item.id]}</span></button>`).join("")}
        </div>
      </div>
      <div class="audit-toolbar-right">
        <span class="hint">最多最近 100 条 · 时间倒序</span>
        <button type="button" class="btn btn-secondary btn-sm ${busy ? "is-busy" : ""}" data-action="refresh-audit" ${busy ? "disabled" : ""}>${busy ? '<span class="spinner"></span>刷新中…' : `${icon("refresh", "icon-sm")} 手动刷新`}</button>
      </div>
    </div>`;
  let content;
  if (allEntries.length === 0) {
    content = `
      <div class="empty-state">
        <div class="empty-icon">${icon("clipboard")}</div>
        <div class="empty-title">暂无审计记录</div>
        <div class="empty-desc">当前还没有写入尝试或锁状态变更。执行受控写入、解锁尝试或只读拦截后，记录会出现在这里。</div>
        <div class="form-actions" style="justify-content:center">
          <button type="button" class="btn btn-secondary btn-sm" data-action="refresh-audit">${icon("refresh", "icon-sm")} 刷新日志</button>
          <button type="button" class="btn btn-ghost btn-sm" data-audit-filter="all">清除筛选</button>
        </div>
      </div>`;
  } else if (filtered.length === 0) {
    content = `
      <div class="empty-state">
        <div class="empty-icon">${icon("clipboard")}</div>
        <div class="empty-title">当前筛选下没有匹配记录</div>
        <div class="empty-desc">“${escapeHtml(AUDIT_FILTERS.find((item) => item.id === filter)?.label || filter)}”筛选没有结果，基础记录共 ${allEntries.length} 条。</div>
        <button type="button" class="btn btn-secondary btn-sm" data-audit-filter="all">清除筛选</button>
      </div>`;
  } else {
    content = `
      <div class="table-scroll">
        <table class="data-table audit-table">
          <thead>
            <tr>
              <th>时间</th>
              <th>动作</th>
              <th>寄存器</th>
              <th class="num">写前 → 写后</th>
              <th>状态</th>
              <th>说明 / 错误码</th>
            </tr>
          </thead>
          <tbody>
            ${filtered
              .map((entry) => {
                const status = entry.status || "error";
                const statusBadge =
                  status === "ok"
                    ? '<span class="badge badge-success">成功</span>'
                    : status === "denied"
                      ? '<span class="badge badge-danger">已拦截</span>'
                      : '<span class="badge badge-warning">异常</span>';
                const register = entry.register || "—";
                const hasRegister = Boolean(entry.register);
                const before = Number.isInteger(entry.before) ? (hasRegister ? `0x${hexByte(entry.before)}` : String(entry.before)) : "—";
                const after = Number.isInteger(entry.after) ? (hasRegister ? `0x${hexByte(entry.after)}` : String(entry.after)) : "—";
                const reason = entry.reason || (status === "ok" ? "通过护栏并完成回读校验" : "—");
                return `
                  <tr>
                    <td class="audit-time num" title="${escapeHtml(entry.timestamp || "")}">${formatAuditTime(entry.timestamp)}</td>
                    <td>${escapeHtml(ACTION_LABELS[entry.action] || entry.action || "—")}</td>
                    <td class="mono">${escapeHtml(register)}</td>
                    <td class="num mono">${before} → ${after}</td>
                    <td>${statusBadge}</td>
                    <td><div class="audit-reason">${entry.code ? `<span class="chip chip-mono" style="margin-right:5px">${escapeHtml(entry.code)}</span>` : ""}${escapeHtml(reason)}</div></td>
                  </tr>`;
              })
              .join("")}
          </tbody>
        </table>
      </div>`;
  }
  return `
    <div class="card">
      <div class="card-header">
        <div class="card-title-group">
          <div class="card-icon">${icon("clipboard")}</div>
          <div>
            <h3 class="card-title">操作审计日志</h3>
            <p class="card-desc">JSONL 审计可视化 · 包含成功写入、被拦截尝试与非预期异常，不展示原始堆栈。</p>
          </div>
        </div>
        <span class="badge ${counts.denied > 0 ? "badge-warning" : "badge-neutral"}">${counts.all} 条记录</span>
      </div>
      <div class="card-body">
        ${toolbar}
        ${content}
      </div>
    </div>`;
}

function renderDiagnostics() {
  const health = effectiveHealth();
  const telemetry = effectiveTelemetry();
  const s = store.state;
  const writeCapable = health?.write_capable === true;
  const readOnly = health?.read_only !== false;
  const conflicts = Array.isArray(health?.conflicts) ? health.conflicts : [];
  const proto = s?.protocol_verification || {};
  const nvmlText = telemetry?.gpu_available ? "在线" : "休眠 / 不可用";
  const protoRows = Object.keys(proto).length
    ? Object.entries(proto).map(([key, status]) => {
        const meta = PROTOCOL_ROWS.find((row) => row.key === key);
        return { key, label: meta?.label || key, note: meta?.note || "由 /api/state protocol_verification 返回", status };
      })
    : PROTOCOL_ROWS.map((row) => ({
        ...row,
        status:
          row.key === "temperature_registers" || row.key === "keyboard_0x078C" || row.key === "myfancci_0x07AB"
            ? "UNVERIFIED"
            : "VERIFIED",
      }));

  const matrix = [
    {
      label: "ProjectID · 机型识别",
      desc: "GM5HG0A 期望值 0x19",
      value: health?.project_id != null ? `0x${hexByte(Number(health.project_id))} (${health.project_id})` : "—",
      badge: health?.project_id === 0x19 ? '<span class="badge badge-success">匹配</span>' : '<span class="badge badge-danger">异常</span>',
    },
    {
      label: "EC 总线模式 · bus_mode",
      desc: "health.mode：live=真机 ACPIDriver · mock=离线夹具",
      value: `<span class="mono">${escapeHtml(health?.mode || "—")}</span>`,
      badge: `<span class="badge ${health?.mode === "live" ? "badge-info" : "badge-neutral"}">${icon("plug", "icon-sm")} ${health?.mode || "—"}</span>`,
    },
    {
      label: "进程写能力 write_capable",
      desc: "需 --allow-write 启动才为 true",
      value: writeCapable ? "可写" : "硬只读",
      badge: writeCapable ? '<span class="badge badge-success">可写能力已启用</span>' : '<span class="badge badge-warning">进程级硬只读</span>',
    },
    {
      label: "会话锁 read_only",
      desc: "独立于进程级写能力的会话开关",
      value: readOnly ? "只读锁定" : "写入已解锁",
      badge: readOnly ? '<span class="badge badge-warning">只读保护</span>' : '<span class="badge badge-danger">已解锁</span>',
    },
    {
      label: "ACPIDriver 通道",
      desc: "IOCTL 0x9C40A488 / 0x9C40A48C",
      value: health?.driver_ok ? "打开正常" : "不可用",
      badge: health?.driver_ok ? '<span class="badge badge-success">driver_ok</span>' : '<span class="badge badge-danger">故障</span>',
    },
    {
      label: "NVML 独显遥测 · nvml_ok",
      desc: escapeHtml(telemetry?.gpu_name || telemetry?.gpu_error || "等待 NVML"),
      value: health?.nvml_ok === false || !telemetry?.gpu_available ? "休眠 / 不可用" : nvmlText,
      badge: health?.nvml_ok !== false && telemetry?.gpu_available ? `<span class="badge badge-success">${icon("gpu", "icon-sm")} 在线</span>` : '<span class="badge badge-warning">Partial 降级</span>',
    },
    {
      label: "原厂冲突进程扫描",
      desc: "GCUService / GamingCenter3_Cross / GCUBridge",
      wide: true,
      value: conflicts.length ? conflicts.map((name) => `<span class="chip chip-danger chip-mono">${escapeHtml(name)}</span>`).join("") : "未检测到原厂进程",
      badge: conflicts.length ? '<span class="badge badge-danger">存在冲突</span>' : '<span class="badge badge-success">无冲突</span>',
    },
  ];

  const lockPanel =
    !writeCapable
      ? {
          cls: "is-hard",
          icon: "lock",
          title: "进程级硬只读（write_capable=false）",
          desc: "当前服务未以 --allow-write 启动，底层总线不具备写能力。API 解锁会被 403 BUS_READ_ONLY 拒绝，不会发出无效解锁请求。",
          command: "python -m prototype.server --allow-write",
        }
      : readOnly
        ? {
            cls: "is-soft",
            icon: "lock",
            title: "会话级只读锁（read_only=true）",
            desc: "底层总线具备写能力，但会话锁仍启用。解锁需显式确认口令 UNLOCK_EC_WRITE；解锁不会绕过四重门禁与曲线护栏。",
            command: null,
          }
        : {
            cls: "is-unlocked",
            icon: "unlock",
            title: "写入已解锁 · 请谨慎操作",
            desc: "会话写入门已打开。每次写入仍会校验白名单、ProjectID=0x19、无原厂进程冲突与参数安全边界。",
            command: null,
          };

  return `
    <section class="view-section" aria-label="状态与审计">
      <div class="diagnostic-grid">
        <div class="card">
          <div class="card-header">
            <div class="card-title-group">
              <div class="card-icon is-success">${icon("shield")}</div>
              <div>
                <h3 class="card-title">硬件与安全状态矩阵</h3>
                <p class="card-desc">汇聚 /api/health、/api/telemetry 与 /api/state 的实时安全上下文。</p>
              </div>
            </div>
            <span class="badge ${health?.status === "ok" ? "badge-success" : "badge-warning"}">${health?.status === "ok" ? "系统正常" : "降级 / 未知"}</span>
          </div>
          <div class="card-body">
            <div class="matrix-grid">
              ${matrix
                .map(
                  (item) => `
                    <div class="matrix-item ${item.wide ? "is-wide" : ""}">
                      <div><div class="matrix-label">${item.label}</div><div class="matrix-desc">${item.desc}</div></div>
                      <div class="matrix-value"><span>${item.value}</span>${item.badge}</div>
                    </div>`,
                )
                .join("")}
            </div>
          </div>
        </div>

        <div class="card">
          <div class="card-header">
            <div class="card-title-group">
              <div class="card-icon ${writeCapable && !readOnly ? "is-danger" : "is-warning"}">${icon(lockPanel.icon)}</div>
              <div>
                <h3 class="card-title">写入锁管理</h3>
                <p class="card-desc">硬只读与软只读是两层独立保护。</p>
              </div>
            </div>
          </div>
          <div class="card-body">
            <div class="lock-panel ${lockPanel.cls}">
              <div class="lock-panel-head">
                <div class="lock-panel-icon">${icon(lockPanel.icon)}</div>
                <div class="lock-panel-title">${lockPanel.title}</div>
              </div>
              <div class="lock-panel-desc">${lockPanel.desc}</div>
              ${lockPanel.command ? `<div class="command-box">${escapeHtml(lockPanel.command)}</div>` : ""}
              <div class="form-actions">
                ${
                  !writeCapable
                    ? `<button type="button" class="btn btn-secondary" disabled title="硬只读：如需写入请带 --allow-write 启动服务">${icon("lock", "icon-sm")} 解锁不可用（硬只读）</button>`
                    : readOnly
                      ? `<button type="button" class="btn btn-primary" data-action="open-lock-dialog">${icon("unlock", "icon-sm")} 解锁写入（需口令）</button>`
                      : `<button type="button" class="btn btn-danger ${isBusy("lock") ? "is-busy" : ""}" data-action="lock-now" ${isBusy("lock") ? "disabled" : ""}>${isBusy("lock") ? '<span class="spinner"></span>正在加锁…' : `${icon("lock", "icon-sm")} 重新启用只读锁`}</button>`
                }
              </div>
            </div>
          </div>
        </div>
      </div>

      <div class="card">
        <div class="card-header">
          <div class="card-title-group">
            <div class="card-icon">${icon("check")}</div>
            <div>
              <h3 class="card-title">协议核验矩阵</h3>
              <p class="card-desc">A0 静态反编译与实机只读观测结论；UNVERIFIED 项保持写入拦截，不猜测盲写。</p>
            </div>
          </div>
          <span class="badge badge-neutral">PROTOCOL MATRIX</span>
        </div>
        <div class="card-body">
          <div class="table-scroll">
            <table class="data-table protocol-table">
              <thead><tr><th>协议 / 寄存器</th><th style="width:150px">状态</th><th>说明</th></tr></thead>
              <tbody>
                ${protoRows.map((row) => {
                  return `<tr><td>${row.label}</td><td>${protocolBadge(row.status)}</td><td class="protocol-note">${row.note}</td></tr>`;
                }).join("")}
              </tbody>
            </table>
          </div>
        </div>
      </div>

      ${renderAuditSection()}
    </section>`;
}

function renderView() {
  const root = $("viewRoot");
  if (!root) return;
  if (store.draftFan.editor) {
    store.draftFan.editor.destroy();
    store.draftFan.editor = null;
  }
  if (effectiveLoading()) {
    root.innerHTML = renderSkeleton(store.tab);
    return;
  }
  if (effectiveOffline() && !store.telemetry && !store.state) {
    root.innerHTML = renderOfflineEmpty();
    return;
  }
  if (store.tab === "overview") root.innerHTML = renderOverview();
  else if (store.tab === "performance") {
    root.innerHTML = renderPerformance();
    updatePLValidationDOM();
  } else if (store.tab === "fan") {
    root.innerHTML = renderFanCurve();
    initFanEditor();
  } else if (store.tab === "battery") {
    root.innerHTML = renderBatteryKeyboard();
    updateKeyboardPreviewDOM();
  } else root.innerHTML = renderDiagnostics();
}

function renderAll() {
  renderShell();
  renderGlobalBanner();
  renderView();
  renderDemo();
}

function navigate(view) {
  if (!VIEW_META[view]) return;
  const changed = store.tab !== view;
  store.tab = view;
  closeSidebar();
  renderShell();
  renderGlobalBanner();
  renderView();
  if (changed) window.scrollTo({ top: 0, behavior: "auto" });
  if (view === "diagnostics" || view === "fan" || view === "performance" || view === "battery") {
    refreshState({ silent: true });
  }
  if (view === "diagnostics") refreshAudit({ silent: true });
}

function openSidebar() {
  $("appRoot")?.classList.add("sidebar-open");
}

function closeSidebar() {
  $("appRoot")?.classList.remove("sidebar-open");
}

function syncDraftsFromServer({ force = false } = {}) {
  const s = store.state;
  if (!s) return;
  if ((force || !store.plDirty) && s.power_limits) {
    const pl1 = Number(s.power_limits.pl1);
    const pl2 = Number(s.power_limits.pl2);
    const pl4 = Number(s.power_limits.pl4);
    store.draftPl = { pl1, pl2, pl4 };
  }
  if (
    (force ||
      (!store.draftFan.dirty &&
        !store.draftFan.dragging &&
        !store.draftFan.editor?.isDragging?.())) &&
    s.fan_table
  ) {
    store.draftFan.cpu = cloneCurve(s.fan_table.cpu);
    store.draftFan.gpu = cloneCurve(s.fan_table.gpu);
  }
  if (force || !store.draftFan.enableTouched) {
    store.draftFan.enable = Boolean(s.ramfan1p5?.enabled);
  }
}

function afterStateRefresh() {
  if (store.tab === "fan") {
    if (store.draftFan.editor?.isDragging?.()) return;
    updateFanEditorData();
    return;
  }
  if (store.plDirty || store.draftFan.dirty || store.draftFan.dragging) return;
  const active = document.activeElement;
  if (active && active.closest?.("#viewRoot input, #viewRoot select, #viewRoot textarea")) return;
  if (store.tab !== "overview" && store.tab !== "fan") {
    renderView();
  }
}

async function refreshState({ silent = true } = {}) {
  if (store.stateRefreshing) return false;
  store.stateRefreshing = true;
  try {
    const nextState = await store.api.getState({ retries: 0, timeout: 4500 });
    store.state = nextState;
    syncDraftsFromServer();
    store.lastUpdatedAt = Date.now();
    afterStateRefresh();
    renderShell();
    renderGlobalBanner();
    return true;
  } catch (error) {
    if (!silent) {
      if (isOfflineError(error)) toastWarning("刷新状态失败", "实时连接中断，保留末次状态快照");
      else handleActionError(error, "刷新状态失败");
    }
    return false;
  } finally {
    store.stateRefreshing = false;
  }
}

async function refreshAudit({ silent = false } = {}) {
  if (isBusy("audit-refresh")) return;
  setBusy("audit-refresh", true);
  if (store.tab === "diagnostics") renderView();
  try {
    const entries = await store.api.getAudit(100, { retries: 0, timeout: 3000 });
    store.audit = Array.isArray(entries) ? entries : [];
    if (!silent) toastSuccess("审计日志已刷新", `已载入最近 ${store.audit.length} 条记录`);
  } catch (error) {
    if (!silent) handleActionError(error, "刷新审计日志失败");
  } finally {
    setBusy("audit-refresh", false);
    if (store.tab === "diagnostics") renderView();
    renderShell();
  }
}

async function fetchAllData() {
  const results = await Promise.allSettled([
    store.api.getHealth({ retries: 0 }),
    store.api.getTelemetry({ retries: 0 }),
    store.api.getState({ retries: 0 }),
    store.api.getAudit(100, { retries: 0 }),
  ]);
  const [healthRes, teleRes, stateRes, auditRes] = results;
  if (healthRes.status === "fulfilled") store.health = healthRes.value;
  if (teleRes.status === "fulfilled") {
    store.telemetry = teleRes.value;
    pushTelemetry(teleRes.value);
  }
  if (stateRes.status === "fulfilled") store.state = stateRes.value;
  if (auditRes.status === "fulfilled") store.audit = Array.isArray(auditRes.value) ? auditRes.value : [];
  const liveFailedOffline =
    healthRes.status === "rejected" &&
    teleRes.status === "rejected" &&
    isOfflineError(healthRes.reason) &&
    isOfflineError(teleRes.reason);
  if (liveFailedOffline) {
    store.offline = true;
    store.offlineLevel = 0;
    store.offlineAt = Date.now();
    store.nextReconnectAt = Date.now() + 2000;
  } else if (healthRes.status === "fulfilled" || teleRes.status === "fulfilled") {
    store.offline = false;
    store.offlineLevel = 0;
    store.offlineAt = 0;
    store.nextReconnectAt = 0;
    store.lastError = null;
    store.lastUpdatedAt = Date.now();
  } else {
    const firstError = results.find((r) => r.status === "rejected")?.reason;
    store.lastError = firstError || null;
  }
  store.loading = false;
  syncDraftsFromServer({ force: !store.plDirty && !store.draftFan.dirty && !store.draftFan.enableTouched });
  renderAll();
}

async function refreshDataAfterAction() {
  const results = await Promise.allSettled([
    store.api.getHealth({ retries: 0 }),
    store.api.getTelemetry({ retries: 0 }),
    store.api.getState({ retries: 0 }),
    store.api.getAudit(100, { retries: 0 }),
  ]);
  const [healthRes, teleRes, stateRes, auditRes] = results;
  if (healthRes.status === "fulfilled") store.health = healthRes.value;
  if (teleRes.status === "fulfilled") {
    store.telemetry = teleRes.value;
    pushTelemetry(teleRes.value);
    store.lastUpdatedAt = Date.now();
    store.offline = false;
    store.offlineLevel = 0;
    store.offlineAt = 0;
    store.nextReconnectAt = 0;
  }
  if (stateRes.status === "fulfilled") store.state = stateRes.value;
  if (auditRes.status === "fulfilled") store.audit = Array.isArray(auditRes.value) ? auditRes.value : [];
  if (healthRes.status === "fulfilled" && teleRes.status === "fulfilled") {
    store.offline = false;
    store.offlineLevel = 0;
    store.offlineAt = 0;
    store.nextReconnectAt = 0;
  }
  syncDraftsFromServer();
  renderAll();
}

function getPollDelay() {
  if (store.offline) {
    return [2000, 4000, 8000][Math.min(store.offlineLevel || 0, 2)];
  }
  return document.visibilityState === "hidden" ? 5000 : 1500;
}

function schedulePoll() {
  if (store.pollTimer) clearTimeout(store.pollTimer);
  store.pollTimer = setTimeout(pollTick, getPollDelay());
}

async function pollTick() {
  if (store.polling) {
    schedulePoll();
    return;
  }
  store.polling = true;
  const hadOffline = store.offline;
  try {
    const [health, telemetry] = await Promise.all([
      store.api.getHealth({ retries: 0 }),
      store.api.getTelemetry({ retries: 0 }),
    ]);
    store.health = health;
    store.telemetry = telemetry;
    store.offline = false;
    store.offlineLevel = 0;
    store.offlineAt = 0;
    store.nextReconnectAt = 0;
    store.lastError = null;
    store.lastUpdatedAt = Date.now();
    pushTelemetry(telemetry);
    if (hadOffline) {
      toastSuccess("连接已恢复", "实时遥测已重新同步，继续显示最新硬件状态");
      refreshState({ silent: true });
    }
    store.pollingCount += 1;
    if (store.pollingCount % 4 === 0) {
      refreshState({ silent: true });
      if (store.tab === "diagnostics") refreshAudit({ silent: true });
    }
  } catch (error) {
    if (isOfflineError(error)) {
      if (hadOffline) {
        store.offlineLevel = Math.min(2, (store.offlineLevel || 0) + 1);
      } else {
        store.offlineLevel = 0;
      }
      store.offline = true;
      if (!store.offlineAt) store.offlineAt = Date.now();
      store.nextReconnectAt = Date.now() + getPollDelay();
      if (!hadOffline) {
        toastWarning("实时连接中断", "已保留末次快照，页面会自动重连");
      }
    } else {
      store.lastError = error;
    }
  } finally {
    store.polling = false;
    renderShell();
    renderGlobalBanner();
    if (!effectiveLoading() && store.tab === "overview") renderView();
    schedulePoll();
  }
}

async function retryNow() {
  if (store.demo.enabled && store.demo.forceOffline) {
    store.demo.forceOffline = false;
    renderDemo();
  }
  store.offlineLevel = 0;
  store.nextReconnectAt = 0;
  if (store.polling) return;
  await pollTick();
  if (!effectiveOffline()) {
    toastInfo("已重新连接", "实时遥测已更新");
  } else {
    toastWarning("仍无法连接", "本地服务尚未恢复响应，将继续自动重试");
  }
}

function requireWritable() {
  if (effectiveOffline()) {
    toastWarning("当前连接中断", "恢复与本地服务的连接后再执行写入操作");
    return false;
  }
  const health = effectiveHealth();
  if (!health) {
    toastWarning("尚未获取安全状态", "请等待健康检查完成后再操作");
    return false;
  }
  if (store.demo.enabled && store.demo.forceConflict) {
    toastWarning("原厂进程冲突模拟中", "请先在演示模拟器复位冲突状态后再操作");
    return false;
  }
  if (health.write_capable === false) {
    openWriteLockDialog();
    return false;
  }
  if (health.read_only !== false) {
    openWriteLockDialog();
    return false;
  }
  return true;
}

function setButtonBusy(button, busy, label = "处理中…") {
  if (!button) return () => {};
  const original = button.innerHTML;
  button.disabled = busy;
  button.classList.toggle("is-busy", busy);
  if (busy) button.innerHTML = `<span class="spinner"></span>${escapeHtml(label)}`;
  return () => {
    button.disabled = false;
    button.classList.remove("is-busy");
    button.innerHTML = original;
  };
}

async function applyPresetMode(mode) {
  if (mode === "custom") {
    if (store.tab !== "performance") navigate("performance");
    setTimeout(() => {
      const firstPl = document.querySelector('[data-pl-input="pl1"]');
      firstPl?.focus({ preventScroll: false });
      document.querySelector(".custom-panel")?.scrollIntoView({ behavior: "smooth", block: "start" });
    }, 60);
    if (store.state?.mode !== "custom") toastInfo("配置 Custom 功耗墙", "设置 PL1 / PL2 / PL4 后点击“应用配置”切换至自定义模式");
    return;
  }
  if (isBusy(`mode:${mode}`)) return;
  if (store.state?.mode === mode) {
    toastInfo("已是当前模式", `${MODE_LABELS[mode]} 正在生效`);
    return;
  }
  if (!requireWritable()) return;
  setBusy(`mode:${mode}`, true);
  renderShell();
  if (store.tab === "overview" || store.tab === "performance") renderView();
  try {
    const result = await store.api.setMode({ mode });
    await refreshDataAfterAction();
    toastSuccess("性能模式已切换", `${MODE_LABELS[mode]} 已生效 · 0x0751 回读 0x${hexByte(result?.register_0x0751 ?? 0)}`);
  } catch (error) {
    handleActionError(error, "切换性能模式失败");
  } finally {
    setBusy(`mode:${mode}`, false);
    renderShell();
    renderGlobalBanner();
    renderView();
  }
}

async function applyCustomPL() {
  if (isBusy("mode:custom")) return;
  const validation = validatePlDraft(getDraftPl());
  if (!validation.ok) {
    updatePLValidationDOM();
    toastWarning("功耗墙配置无效", validation.message);
    return;
  }
  if (!requireWritable()) return;
  setBusy("mode:custom", true);
  renderShell();
  renderView();
  try {
    const { pl1, pl2, pl4 } = getDraftPl();
    const result = await store.api.setMode({ mode: "custom", pl1, pl2, pl4 });
    store.plDirty = false;
    await refreshDataAfterAction();
    toastSuccess("Custom 功耗墙已应用", `PL1/PL2/PL4 = ${pl1}/${pl2}/${pl4} W · 模式回读 ${result?.mode || "custom"}`);
  } catch (error) {
    handleActionError(error, "应用 Custom 功耗墙失败");
  } finally {
    setBusy("mode:custom", false);
    renderShell();
    renderGlobalBanner();
    renderView();
  }
}

function restorePlReference() {
  const current = store.state?.mode;
  const mode = current === "office" || current === "gaming" || current === "turbo" ? current : "turbo";
  store.draftPl = getOfficialReference(mode);
  store.plDirty = true;
  syncPLDomFromDraft();
  const badge = document.querySelector("#viewRoot .custom-panel .badge");
  if (badge) {
    badge.className = "badge badge-warning";
    badge.textContent = "草稿未应用";
  }
  toastInfo("已恢复官方参考值", `${MODE_LABELS[mode]} 参考 ${store.draftPl.pl1}/${store.draftPl.pl2}/${store.draftPl.pl4} W，尚未写入 EC`);
}

async function toggleFanBoost() {
  if (isBusy("fan-boost")) return;
  if (!requireWritable()) return;
  const target = !Boolean(store.state?.fan_boost);
  setBusy("fan-boost", true);
  renderShell();
  if (store.tab === "overview" || store.tab === "performance") renderView();
  try {
    const result = await store.api.setFanBoost(target);
    await refreshDataAfterAction();
    toastSuccess(target ? "强力冷却已开启" : "强力冷却已关闭", `0x0751 回读 0x${hexByte(result?.register_0x0751 ?? 0)}`);
  } catch (error) {
    handleActionError(error, "切换强力冷却失败");
  } finally {
    setBusy("fan-boost", false);
    renderShell();
    renderGlobalBanner();
    renderView();
  }
}

async function applyBatteryMode(mode) {
  if (!BATTERY_MODES.some((item) => item.id === mode)) return;
  if (isBusy(`battery:${mode}`)) return;
  if (store.state?.battery_mode === mode) {
    toastInfo("已是当前保护档位", `${BATTERY_MODES.find((item) => item.id === mode)?.short} 正在生效`);
    return;
  }
  if (!requireWritable()) return;
  setBusy(`battery:${mode}`, true);
  renderShell();
  if (store.tab === "battery") renderView();
  try {
    const result = await store.api.setBatteryMode(mode);
    await refreshDataAfterAction();
    toastSuccess("电池保护档位已切换", `${BATTERY_MODES.find((item) => item.id === mode)?.short} · 0x07A6 回读 0x${hexByte(result?.register_0x07A6 ?? 0)}`);
  } catch (error) {
    handleActionError(error, "切换电池保护档位失败");
  } finally {
    setBusy(`battery:${mode}`, false);
    renderShell();
    renderGlobalBanner();
    renderView();
  }
}

async function loadCurveDraft() {
  store.draftFan.dirty = false;
  store.draftFan.enableTouched = false;
  const loaded = await refreshState({ silent: true });
  if (!loaded || !store.state?.fan_table) {
    toastWarning("尚无 EC 曲线快照", "等待状态读取完成后再试");
    return;
  }
  store.draftFan.cpu = cloneCurve(store.state.fan_table.cpu);
  store.draftFan.gpu = cloneCurve(store.state.fan_table.gpu);
  store.draftFan.enable = Boolean(store.state.ramfan1p5?.enabled);
  store.draftFan.dirty = false;
  store.draftFan.enableTouched = false;
  if (store.tab === "fan") updateFanEditorData();
  else renderView();
  toastInfo("已放弃草稿并重新读取 EC", "草稿已与设备回读同步");
}

async function writeFanCurve() {
  if (isBusy("fan-write") || isBusy("fan-reset")) return;
  const curves = ensureFanDraft();
  const cpuV = validateFanCurveClient(curves.cpu, "CPU");
  const gpuV = validateFanCurveClient(curves.gpu, "GPU");
  if (!cpuV.valid || !gpuV.valid) {
    const first = [...cpuV.errors, ...gpuV.errors][0];
    updateFanValidationDOM();
    toastWarning("曲线未通过安全护栏", first?.message || "请修正红色错误项后再写入");
    return;
  }
  if (!requireWritable()) return;
  setBusy("fan-write", true);
  renderShell();
  renderView();
  try {
    const result = await store.api.setFanCurve({
      cpu_points: curves.cpu,
      gpu_points: curves.gpu,
      enable: store.draftFan.enable,
    });
    store.draftFan.dirty = false;
    store.draftFan.enableTouched = false;
    await refreshDataAfterAction();
    toastSuccess("自定义风扇曲线已写入", `94 字节表写入完成 · RamFan1p5 ${result?.enabled ? "已启用" : "未启用"} · 已回读校验`);
  } catch (error) {
    handleActionError(error, "写入风扇曲线失败");
  } finally {
    setBusy("fan-write", false);
    renderShell();
    renderGlobalBanner();
    renderView();
  }
}

function requestResetFanCurve(mode) {
  const label = mode[0].toUpperCase() + mode.slice(1);
  if (!["office", "gaming", "turbo"].includes(mode)) return;
  if (isBusy("fan-reset")) return;
  if (!requireWritable()) return;
  openConfirmDialog({
    title: `恢复 ${label} 官方默认风扇表？`,
    desc: "该操作会向 EC 发送默认表刷新魔法序列，覆盖当前自定义曲线。",
    body: `<div class="dialog-note dialog-warning">${icon("alert", "icon-sm")} 将依次写入 <code>0x0F5F=${mode === "turbo" ? 1 : mode === "gaming" ? 2 : 3}</code>、<code>0x0F5D=0xFD</code>、<code>0x0F5E=0xC9</code>，轮询成功后回读整表。</div>`,
    confirmLabel: `恢复 ${label} 默认表`,
    danger: true,
    onConfirm: async () => {
      setBusy("fan-reset", true);
      renderShell();
      if (store.tab === "fan") renderView();
      try {
        await store.api.resetFanCurveDefault(mode);
        store.draftFan.dirty = false;
        store.draftFan.enableTouched = false;
        await refreshDataAfterAction();
        toastSuccess("官方默认风扇表已恢复", `${label} 默认表已刷新并回读校验`);
      } catch (error) {
        handleActionError(error, "恢复默认风扇表失败");
      } finally {
        setBusy("fan-reset", false);
        renderShell();
        renderGlobalBanner();
        renderView();
      }
    },
  });
}

function handleCurveFieldChange(event) {
  const target = event.target;
  if (!(target instanceof HTMLElement)) return;
  const field = target.dataset.curveField;
  const index = Number(target.dataset.index);
  if (!field || !Number.isInteger(index)) return;
  const curves = ensureFanDraft();
  const side = store.draftFan.side;
  const curve = curves[side];
  if (!curve || !curve[index]) return;
  const raw = target.value.trim();
  const value = raw === "" ? NaN : Number(raw);
  if (!Number.isInteger(value)) {
    toastWarning("输入值无效", "UpT / DownT / Duty 必须为整数");
    target.value = String(curve[index][field]);
    return;
  }
  curve[index][field] = value;
  // 改最高有效档 Duty 时，把未用尾部 Duty 同步为同一值，保持官方 JSON 形态。
  syncFanTail(side);
  store.draftFan.dirty = true;
  updateFanEditorData();
}

function handleFanEnableChange(event) {
  const target = event.target;
  if (!(target instanceof HTMLInputElement)) return;
  store.draftFan.enable = target.checked;
  store.draftFan.enableTouched = true;
  store.draftFan.dirty = true;
  updateFanMetaDOM();
}

function handleFanSideClick(side) {
  if (side !== "cpu" && side !== "gpu") return;
  if (store.draftFan.editor) {
    store.draftFan.editor.destroy();
    store.draftFan.editor = null;
  }
  store.draftFan.side = side;
  renderView();
}

function handleRefModeClick(mode) {
  if (!["office", "gaming", "turbo"].includes(mode)) return;
  store.draftFan.refMode = mode;
  renderView();
}

async function lockNow() {
  if (isBusy("lock")) return;
  setBusy("lock", true);
  renderShell();
  if (store.tab === "diagnostics") renderView();
  try {
    await store.api.setWriteLock(true);
    await refreshDataAfterAction();
    toastSuccess("写入锁已重新启用", "所有受控写入恢复只读拦截");
  } catch (error) {
    handleActionError(error, "重新加锁失败");
  } finally {
    setBusy("lock", false);
    renderShell();
    renderGlobalBanner();
    renderView();
  }
}

function openWriteLockDialog() {
  const dialog = $("writeLockDialog");
  const body = $("writeLockBody");
  const title = $("writeLockTitle");
  const desc = $("writeLockDesc");
  const primary = $("writeLockPrimary");
  const cancel = $("writeLockCancel");
  const iconHost = $("writeLockIcon");
  if (!dialog || !body || !title || !desc || !primary || !cancel) return;
  const health = effectiveHealth();
  if (!health) {
    toastWarning("尚未获取安全状态", "请等待健康检查完成后再管理写入锁");
    return;
  }
  if (dialog.open) dialog.close();
  cancel.hidden = false;
  primary.className = "btn btn-primary";
  primary.disabled = false;
  if (iconHost) {
    iconHost.className = "dialog-icon";
    iconHost.innerHTML = icon("lock");
  }
  if (health.write_capable === false) {
    dialog.dataset.mode = "close";
    title.textContent = "服务以硬只读启动";
    desc.textContent = "当前进程的底层 EC 总线不可写（write_capable=false），API 无法在本会话中解锁。";
    body.innerHTML = `
      <div class="dialog-note dialog-warning">${icon("alert", "icon-sm")} <span><strong>硬只读保护生效中</strong>：前端不会发送无效解锁请求，所有控制操作保持拦截。</span></div>
      <div>
        <div class="dialog-label">需要解锁写入时，请使用以下命令重新启动服务：</div>
        <div class="dialog-command">python -m prototype.server --allow-write</div>
      </div>
      <div class="dialog-note">以 <code>--allow-write</code> 重启后仍受 <code>read_only</code> 会话锁保护；解锁还需输入确认口令 <code>UNLOCK_EC_WRITE</code>，且每次写入仍校验白名单、ProjectID、原厂冲突与参数安全护栏。</div>`;
    primary.textContent = "知道了";
    cancel.hidden = true;
  } else if (health.read_only !== false) {
    dialog.dataset.mode = "unlock";
    if (iconHost) {
      iconHost.className = "dialog-icon is-warning";
      iconHost.innerHTML = icon("unlock");
    }
    title.textContent = "解锁 EC 写入";
    desc.textContent = "解锁后本会话允许受护栏保护的写入操作，建议完成配置后及时重新加锁。";
    body.innerHTML = `
      <div class="dialog-note dialog-warning">${icon("alert", "icon-sm")} <span><strong>高风险操作</strong>：解锁不会绕过白名单、<code>ProjectID=0x19</code>、原厂进程冲突检查以及功耗/曲线安全护栏。</span></div>
      <div>
        <label class="dialog-label" for="unlockConfirmInput">输入确认口令 <code>UNLOCK_EC_WRITE</code></label>
        <input id="unlockConfirmInput" class="dialog-input" type="text" autocomplete="off" autocapitalize="off" spellcheck="false" placeholder="UNLOCK_EC_WRITE" aria-describedby="unlockError">
        <div id="unlockError" class="dialog-error" role="alert" hidden></div>
      </div>`;
    primary.textContent = "确认解锁";
    cancel.textContent = "取消";
  } else {
    dialog.dataset.mode = "lock";
    if (iconHost) {
      iconHost.className = "dialog-icon is-danger";
      iconHost.innerHTML = icon("unlock");
    }
    title.textContent = "写入锁已解除";
    desc.textContent = "当前会话允许受护栏保护的 EC 写入；建议完成操作后重新加锁。";
    body.innerHTML = `<div class="dialog-note dialog-warning">${icon("alert", "icon-sm")} <span>当前会话 <code>read_only=false</code>。写入仍受机型、原厂冲突、寄存器白名单与安全边界保护。</span></div>`;
    primary.textContent = "重新加锁";
    cancel.textContent = "关闭";
  }
  dialog.showModal();
  const input = $("unlockConfirmInput");
  if (input) setTimeout(() => input.focus(), 30);
}

async function handleWriteLockPrimary() {
  if (store.dialogBusy) return;
  const dialog = $("writeLockDialog");
  const primary = $("writeLockPrimary");
  if (!dialog) return;
  const mode = dialog.dataset.mode;
  if (mode === "close") {
    dialog.close();
    return;
  }
  if (mode === "lock") {
    store.dialogBusy = true;
    const restore = setButtonBusy(primary, true, "正在加锁…");
    try {
      await store.api.setWriteLock(true);
      dialog.close();
      await refreshDataAfterAction();
      toastSuccess("写入锁已重新启用", "所有受控写入恢复只读拦截");
    } catch (error) {
      handleActionError(error, "重新加锁失败");
    } finally {
      store.dialogBusy = false;
      restore();
    }
    return;
  }
  if (mode === "unlock") {
    const input = $("unlockConfirmInput");
    const errorEl = $("unlockError");
    const value = input ? input.value.trim() : "";
    if (value !== "UNLOCK_EC_WRITE") {
      if (input) {
        input.classList.add("is-invalid");
        input.setAttribute("aria-invalid", "true");
        input.focus();
      }
      if (errorEl) {
        errorEl.hidden = false;
        errorEl.innerHTML = `${icon("alert", "icon-sm")} 确认口令不匹配，请输入 UNLOCK_EC_WRITE`;
      }
      return;
    }
    store.dialogBusy = true;
    const restore = setButtonBusy(primary, true, "正在解锁…");
    try {
      await store.api.setWriteLock(false, value);
      dialog.close();
      await refreshDataAfterAction();
      toastSuccess("写入已解锁", "已通过确认口令，所有写入仍受安全护栏保护");
    } catch (error) {
      if (error?.code === "BUS_READ_ONLY") {
        dialog.close();
        await fetchAllData();
        openWriteLockDialog();
        toastWarning("硬只读禁止解锁", apiErrorMessage(error));
      } else if (errorEl) {
        errorEl.hidden = false;
        errorEl.innerHTML = `${icon("alert", "icon-sm")} ${escapeHtml(apiErrorMessage(error))}`;
        if (input) input.classList.add("is-invalid");
      } else {
        handleActionError(error, "解锁写入失败");
      }
    } finally {
      store.dialogBusy = false;
      restore();
    }
  }
}

function closeConfirmDialog() {
  const dialog = $("confirmDialog");
  if (dialog?.open) dialog.close();
  store.confirmAction = null;
  store.confirmBusy = false;
}

function openConfirmDialog({
  title,
  desc = "",
  body = "",
  confirmLabel = "确认",
  danger = true,
  onConfirm,
}) {
  const dialog = $("confirmDialog");
  if (!dialog) return;
  const titleEl = $("confirmTitle");
  const descEl = $("confirmDesc");
  const bodyEl = $("confirmBody");
  const ok = $("confirmOk");
  const iconHost = $("confirmIcon");
  if (titleEl) titleEl.textContent = title;
  if (descEl) descEl.textContent = desc;
  if (bodyEl) bodyEl.innerHTML = body;
  if (iconHost) {
    iconHost.className = `dialog-icon ${danger ? "is-danger" : "is-warning"}`;
    iconHost.innerHTML = icon(danger ? "alert" : "info");
  }
  if (ok) {
    ok.className = `btn ${danger ? "btn-danger" : "btn-primary"}`;
    ok.textContent = confirmLabel;
    ok.disabled = false;
  }
  store.confirmAction = onConfirm;
  store.confirmBusy = false;
  if (dialog.open) dialog.close();
  dialog.showModal();
  setTimeout(() => ok?.focus(), 30);
}

async function handleConfirmOk() {
  if (store.confirmBusy || typeof store.confirmAction !== "function") return;
  const ok = $("confirmOk");
  const action = store.confirmAction;
  store.confirmBusy = true;
  const restore = setButtonBusy(ok, true, "处理中…");
  try {
    await action();
  } catch (error) {
    handleActionError(error, "操作失败");
  } finally {
    store.confirmBusy = false;
    restore();
    closeConfirmDialog();
  }
}

function handleDemoToggle(key, checked) {
  if (!store.demo || !(key in store.demo) || key === "enabled") return;
  store.demo[key] = Boolean(checked);
  if (key === "forceOffline") store.nextReconnectAt = Date.now() + 2000;
  renderAll();
}

function handleDemoReset() {
  store.demo.forceLoading = false;
  store.demo.forceOffline = false;
  store.demo.forceConflict = false;
  store.demo.forceNvmlSleep = false;
  store.demo.forceEmptyAudit = false;
  store.nextReconnectAt = 0;
  renderAll();
}

async function dispatchAction(action, el, event) {
  switch (action) {
    case "toggle-theme":
      applyTheme(store.theme === "dark" ? "light" : "dark");
      renderDemo();
      return;
    case "toggle-sidebar":
      if ($("appRoot")?.classList.contains("sidebar-open")) closeSidebar();
      else openSidebar();
      return;
    case "close-sidebar":
      closeSidebar();
      return;
    case "open-lock-dialog":
      openWriteLockDialog();
      return;
    case "lock-now":
      await lockNow();
      return;
    case "toggle-fan-boost":
      await toggleFanBoost();
      return;
    case "set-mode":
      await applyPresetMode(el.dataset.mode || "");
      return;
    case "mode-card":
      await applyPresetMode(el.dataset.mode || "");
      return;
    case "apply-custom-pl":
      await applyCustomPL();
      return;
    case "restore-pl-reference":
      restorePlReference();
      return;
    case "load-curve-draft":
      await loadCurveDraft();
      return;
    case "write-fan-curve":
      await writeFanCurve();
      return;
    case "reset-fan-default":
      requestResetFanCurve(el.dataset.mode || "");
      return;
    case "battery-mode":
      await applyBatteryMode(el.dataset.mode || "");
      return;
    case "refresh-audit":
      await refreshAudit({ silent: false });
      return;
    case "retry-now":
      await retryNow();
      return;
    default:
      return;
  }
}

function bindEvents() {
  document.addEventListener("click", (event) => {
    const target = event.target;
    if (!(target instanceof Element)) return;
    const navButton = target.closest("[data-nav]");
    if (navButton) {
      navigate(navButton.dataset.nav || "overview");
      return;
    }
    const actionEl = target.closest("[data-action]");
    if (actionEl) {
      if (actionEl.disabled) return;
      const action = actionEl.dataset.action || "";
      Promise.resolve(dispatchAction(action, actionEl, event)).catch((error) => {
        handleActionError(error, "操作失败");
      });
      return;
    }
    const fanSide = target.closest("[data-fan-side]");
    if (fanSide) {
      handleFanSideClick(fanSide.dataset.fanSide || "cpu");
      return;
    }
    const refMode = target.closest("[data-ref-mode]");
    if (refMode) {
      handleRefModeClick(refMode.dataset.refMode || "gaming");
      return;
    }
    const auditFilter = target.closest("[data-audit-filter]");
    if (auditFilter) {
      store.auditFilter = auditFilter.dataset.auditFilter || "all";
      if (store.tab === "diagnostics") renderView();
      return;
    }
    if (target.closest("[data-demo-reset]")) {
      handleDemoReset();
      return;
    }
    const dialogClose = target.closest("[data-dialog-close]");
    if (dialogClose) {
      const id = dialogClose.dataset.dialogClose;
      if (id === "writeLockDialog") {
        $("writeLockDialog")?.close();
      } else if (id === "confirmDialog") {
        closeConfirmDialog();
      }
    }
  });

  document.addEventListener("input", (event) => {
    const target = event.target;
    if (!(target instanceof HTMLElement)) return;
    const plKey = target.dataset.plInput || target.dataset.plRange;
    if (plKey && ["pl1", "pl2", "pl4"].includes(plKey)) {
      const draft = getDraftPl();
      const raw = target.value.trim();
      const value = raw === "" ? NaN : Number(raw);
      draft[plKey] = value;
      store.plDirty = true;
      const peerSelector = target.dataset.plRange ? `[data-pl-input="${plKey}"]` : `[data-pl-range="${plKey}"]`;
      const peer = document.querySelector(peerSelector);
      if (peer) {
        if (target.dataset.plRange) peer.value = raw;
        else {
          const [min, max] = plKey === "pl4" ? [15, 100] : [15, 90];
          peer.value = String(clamp(Number.isFinite(value) ? value : min, min, max));
        }
      }
      updatePLValidationDOM();
      const badge = document.querySelector("#viewRoot .custom-panel .card-header .badge");
      if (badge) {
        badge.className = "badge badge-warning";
        badge.textContent = "草稿未应用";
      }
      return;
    }
    if (target.id === "unlockConfirmInput") {
      target.classList.remove("is-invalid");
      target.setAttribute("aria-invalid", "false");
      const errorEl = $("unlockError");
      if (errorEl) errorEl.hidden = true;
      return;
    }
  });

  document.addEventListener("change", (event) => {
    const target = event.target;
    if (!(target instanceof HTMLElement)) return;
    if (target.matches("[data-curve-field]")) {
      handleCurveFieldChange(event);
      return;
    }
    if (target.matches("[data-fan-enable]")) {
      handleFanEnableChange(event);
      return;
    }
    if (target.matches("[data-demo-toggle]") && target instanceof HTMLInputElement) {
      handleDemoToggle(target.dataset.demoToggle || "", target.checked);
      return;
    }
  });

  document.addEventListener("keydown", (event) => {
    const target = event.target;
    if (event.key === "Enter" && target?.id === "unlockConfirmInput") {
      event.preventDefault();
      handleWriteLockPrimary();
    }
  });

  const writeDialog = $("writeLockDialog");
  writeDialog?.addEventListener("click", (event) => {
    if (event.target === writeDialog) writeDialog.close();
  });
  $("writeLockPrimary")?.addEventListener("click", () => handleWriteLockPrimary());
  $("writeLockCancel")?.addEventListener("click", () => writeDialog?.close());
  $("writeLockDialog")?.querySelector(".dialog-close")?.addEventListener("click", () => writeDialog?.close());

  const confirmDialog = $("confirmDialog");
  confirmDialog?.addEventListener("click", (event) => {
    if (event.target === confirmDialog) closeConfirmDialog();
  });
  $("confirmCancel")?.addEventListener("click", closeConfirmDialog);
  $("confirmClose")?.addEventListener("click", closeConfirmDialog);
  $("confirmOk")?.addEventListener("click", () => handleConfirmOk());

  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden") {
      schedulePoll();
    } else if (!store.polling) {
      if (store.pollTimer) clearTimeout(store.pollTimer);
      pollTick();
    }
  });
}

function startCountdownTimer() {
  setInterval(updateCountdownDOM, 250);
}

async function init() {
  applyTheme(store.theme, false);
  bindEvents();
  renderAll();
  store.loading = true;
  await fetchAllData();
  schedulePoll();
  startCountdownTimer();
}

init();
