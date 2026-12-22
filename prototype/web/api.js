/**
 * 阶段 A REST API 客户端（零依赖，严格对齐 phase-b-plan 模块三）。
 */

export class ApiError extends Error {
  constructor(code, message, status = 0) {
    super(message || "请求失败");
    this.name = "ApiError";
    this.code = code || "HTTP_ERROR";
    this.status = Number(status) || 0;
    this.offline = this.code === "OFFLINE" || this.code === "TIMEOUT" || this.status === 0;
  }
}

export function isOfflineError(error) {
  return Boolean(
    error &&
      (error.code === "OFFLINE" ||
        error.code === "TIMEOUT" ||
        error.offline === true ||
        error.status === 0),
  );
}

function resolveApiUrl(path) {
  if (typeof window === "undefined" || typeof path !== "string" || !path.startsWith("/")) {
    return path;
  }
  const base = window.location.pathname
    .replace(/\/web\/index\.html$/, "/")
    .replace(/[^/]*$/, "");
  return `${base}${path.slice(1)}`;
}

export async function request(
  path,
  { method = "GET", body = null, timeoutMs = 5000 } = {},
) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const options = {
      method,
      headers: { Accept: "application/json" },
      signal: controller.signal,
      cache: "no-store",
    };
    if (body !== null && body !== undefined) {
      options.headers["Content-Type"] = "application/json";
      options.body = JSON.stringify(body);
    }
    const response = await fetch(resolveApiUrl(path), options);
    let json;
    try {
      json = await response.json();
    } catch {
      throw new ApiError("HTTP_ERROR", "请求失败", response.status);
    }
    if (!response.ok || !json || json.ok !== true) {
      throw new ApiError(
        json?.error?.code || "HTTP_ERROR",
        json?.error?.message || "请求失败",
        response.status,
      );
    }
    return json.data;
  } catch (error) {
    if (error instanceof ApiError) throw error;
    if (controller.signal.aborted || error?.name === "AbortError") {
      throw new ApiError("TIMEOUT", "请求超时，请检查本地服务", 0);
    }
    throw new ApiError("OFFLINE", "无法连接到本地硬件服务", 0);
  } finally {
    clearTimeout(timer);
  }
}

export function getHealth() {
  return request("/api/health");
}

export function getTelemetry() {
  return request("/api/telemetry");
}

export function getState() {
  return request("/api/state");
}

export function getAudit(limit = 100) {
  return request(`/api/audit?limit=${limit}`);
}

export function setWriteLock(readOnly, confirm = null) {
  return request("/api/safety/write-lock", {
    method: "POST",
    body: { read_only: readOnly, confirm },
  });
}

export function setMode({ mode, pl1 = null, pl2 = null, pl4 = null } = {}) {
  const body = { mode };
  if ([pl1, pl2, pl4].every((value) => value !== null && value !== undefined)) {
    body.pl1 = pl1;
    body.pl2 = pl2;
    body.pl4 = pl4;
  }
  return request("/api/control/mode", { method: "POST", body });
}

export function setFanBoost(enabled) {
  return request("/api/control/fan-boost", {
    method: "POST",
    body: { enabled },
  });
}

export function setFanCurve({ cpu_points, gpu_points, enable = true } = {}) {
  return request("/api/control/fan-curve", {
    method: "POST",
    body: { cpu_points, gpu_points, enable },
  });
}

export function resetFanCurveDefault(mode) {
  return request("/api/control/fan-curve", {
    method: "POST",
    body: { action: "reset_default", mode },
  });
}

export function setBatteryMode(mode) {
  return request("/api/control/battery-mode", {
    method: "POST",
    body: { mode },
  });
}

export function setKeyboardBacklight({ enabled, brightness, rgb } = {}) {
  return request("/api/control/keyboard", {
    method: "POST",
    body: { enabled, brightness, rgb },
  });
}
