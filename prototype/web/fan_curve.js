/**
 * 交互式 SVG 风扇曲线编辑器（零依赖，严格对齐 phase-b-plan 模块四）。
 * 导出：
 * - validateFanCurveClient(points, label = "CPU")
 * - renderFanCurveEditor(container, { points, referencePoints, activeTempC, readOnly, onChange })
 */

export const TEMP_MIN = 30;
export const TEMP_MAX = 100;
export const VIEW_W = 640;
export const VIEW_H = 300;
export const PAD = Object.freeze({ top: 20, right: 24, bottom: 38, left: 48 });
export const DANGER_TEMP = 85;
export const MIN_SAFE_DUTY = 75;
export const SLOT_COUNT = 16;

const clamp = (value, min, max) => Math.max(min, Math.min(max, value));

export function tempToX(temp) {
  const t = clamp(Number(temp), TEMP_MIN, TEMP_MAX);
  return PAD.left + ((t - TEMP_MIN) / (TEMP_MAX - TEMP_MIN)) * (VIEW_W - PAD.left - PAD.right);
}

export function dutyToY(duty) {
  const d = clamp(Number(duty), 0, 100);
  const bottom = VIEW_H - PAD.bottom;
  return bottom - (d / 100) * (bottom - PAD.top);
}

export function xToTemp(x) {
  const width = VIEW_W - PAD.left - PAD.right;
  return TEMP_MIN + ((Number(x) - PAD.left) / width) * (TEMP_MAX - TEMP_MIN);
}

export function yToDuty(y) {
  const bottom = VIEW_H - PAD.bottom;
  const height = bottom - PAD.top;
  return ((bottom - Number(y)) / height) * 100;
}

export function cloneCurve(points) {
  return (Array.isArray(points) ? points : []).map((row) => ({
    ...(row && typeof row === "object" ? row : {}),
    up_t: Number(row?.up_t),
    down_t: Number(row?.down_t),
    duty: Number(row?.duty),
  }));
}

function isInt(value) {
  return typeof value === "number" && Number.isFinite(value) && Number.isInteger(value);
}

function validateDetailed(points, label = "CPU") {
  const errors = [];
  const add = (code, message, index = null, field = null) => {
    errors.push({ code, index, field, message });
  };
  if (!Array.isArray(points)) {
    add("INVALID_FAN_CURVE", `${label} 曲线必须是 16 项数组`);
    return errors;
  }
  if (points.length !== SLOT_COUNT) {
    add("INVALID_FAN_CURVE", `${label} 曲线必须恰好 16 档，实际 ${points.length} 档`);
    return errors;
  }
  const ups = [];
  const downs = [];
  const duties = [];
  let hasBasicError = false;
  for (let i = 0; i < SLOT_COUNT; i += 1) {
    const row = points[i];
    if (!row || typeof row !== "object") {
      add("INVALID_FAN_CURVE", `${label} 第 ${i} 档必须是对象`, i);
      hasBasicError = true;
      ups.push(0);
      downs.push(0);
      duties.push(0);
      continue;
    }
    const up = row.up_t;
    const down = row.down_t;
    const duty = row.duty;
    let bad = false;
    if (!isInt(up) || up < 0 || up > 255) {
      add("INVALID_FAN_CURVE", `${label} 第 ${i} 档 up_t 必须是 0..255 的整数`, i, "up_t");
      bad = true;
    }
    if (!isInt(down) || down < 0 || down > 255) {
      add("INVALID_FAN_CURVE", `${label} 第 ${i} 档 down_t 必须是 0..255 的整数`, i, "down_t");
      bad = true;
    }
    if (!isInt(duty) || duty < 0 || duty > 100) {
      add("INVALID_FAN_CURVE", `${label} 第 ${i} 档 duty 必须是 0..100 的整数`, i, "duty");
      bad = true;
    }
    ups.push(Number.isFinite(Number(up)) ? Number(up) : 0);
    downs.push(Number.isFinite(Number(down)) ? Number(down) : 0);
    duties.push(Number.isFinite(Number(duty)) ? Number(duty) : 0);
    if (bad) hasBasicError = true;
  }
  if (hasBasicError) return errors;

  if (ups[0] !== 0) {
    add("INVALID_FAN_CURVE", `${label} 第 0 档 up_t 必须为 0`, 0, "up_t");
  }
  const active = ups.findIndex((value) => value === 255);
  if (active === -1) {
    add("INVALID_FAN_CURVE", `${label} 曲线尾部必须使用 255 标记未用槽位`, 15, "up_t");
    return errors;
  }
  if (active < 1) {
    add("INVALID_FAN_CURVE", `${label} 至少需要一个有效档位`, 0, "up_t");
    return errors;
  }
  const lastActive = active - 1;
  for (let i = active; i < SLOT_COUNT; i += 1) {
    if (ups[i] !== 255 || downs[i] !== 255) {
      add(
        "INVALID_FAN_CURVE",
        `${label} 第 ${i} 档起为未用尾部，up_t/down_t 必须全部为 255`,
        i,
        ups[i] !== 255 ? "up_t" : "down_t",
      );
    }
  }
  if (downs[lastActive] !== 255) {
    add(
      "INVALID_FAN_CURVE",
      `${label} 最高有效档（第 ${lastActive} 档）down_t 必须为 255`,
      lastActive,
      "down_t",
    );
  }
  for (let i = 1; i < SLOT_COUNT; i += 1) {
    if (duties[i] < duties[i - 1]) {
      add(
        "INVALID_FAN_CURVE",
        `${label} 第 ${i} 档 duty 必须随档位单调非递减`,
        i,
        "duty",
      );
    }
  }
  for (let i = 1; i < active; i += 1) {
    if (ups[i] < ups[i - 1]) {
      add(
        "INVALID_FAN_CURVE",
        `${label} 第 ${i} 档 up_t 必须单调非递减`,
        i,
        "up_t",
      );
    }
    if (downs[i] < downs[i - 1]) {
      add(
        "INVALID_FAN_CURVE",
        `${label} 第 ${i} 档 down_t 必须单调非递减`,
        i,
        "down_t",
      );
    }
  }
  for (let i = 0; i < active; i += 1) {
    if (duties[i] > 0 && downs[i] < ups[i]) {
      add(
        "INVALID_FAN_CURVE",
        `${label} 第 ${i} 档迟滞关系不合法：duty>0 时要求 down_t >= up_t`,
        i,
        "down_t",
      );
    }
    if ((ups[i] >= DANGER_TEMP || i === lastActive) && duties[i] < MIN_SAFE_DUTY) {
      add(
        "HIGH_TEMP_FLOOR",
        `${label} 第 ${i} 档触碰高温安全禁区：达到 ≥85°C 的档位及最高有效温档 duty 必须 ≥75%`,
        i,
        "duty",
      );
    }
  }
  return errors;
}

export function validateFanCurveClient(points, label = "CPU") {
  const detailed = validateDetailed(points, label);
  return {
    valid: detailed.length === 0,
    errors: detailed.map(({ index, message }) => ({ index, message })),
  };
}

function pointsAttr(list) {
  return list.map((p) => `${p.x.toFixed(2)},${p.y.toFixed(2)}`).join(" ");
}

function curvePoints(points) {
  if (!Array.isArray(points)) return [];
  return points
    .map((row, index) => ({ row, index }))
    .filter(({ row }) => Number.isFinite(Number(row?.up_t)) && Number(row.up_t) < 255)
    .map(({ row, index }) => ({
      index,
      x: tempToX(Number(row.up_t)),
      y: dutyToY(Number(row.duty)),
    }));
}

/**
 * 在 container 中渲染交互式 SVG 曲线编辑器。
 * @returns {{ update: Function, destroy: Function, getPoints: Function }}
 */
export function renderFanCurveEditor(container, options = {}) {
  if (typeof container === "string") container = document.querySelector(container);
  if (!container) throw new Error("renderFanCurveEditor 需要有效的 container 元素");
  if (typeof container.__fanCurveCleanup === "function") {
    try {
      container.__fanCurveCleanup();
    } catch {
      /* noop */
    }
  }

  let svg;
  if (String(container.tagName || "").toLowerCase() === "svg") {
    svg = container;
  } else {
    container.innerHTML = "";
    svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    container.appendChild(svg);
  }
  svg.setAttribute("viewBox", `0 0 ${VIEW_W} ${VIEW_H}`);
  svg.setAttribute("class", "curve-svg");
  svg.setAttribute("role", "img");
  svg.setAttribute("aria-label", "16 档风扇曲线编辑器");

  const normalizeActiveTemp = (value) =>
    value !== null && value !== undefined && value !== "" && Number.isFinite(Number(value))
      ? Number(value)
      : null;

  let points = cloneCurve(options.points || []);
  let referencePoints = cloneCurve(options.referencePoints || []);
  let activeTempC = normalizeActiveTemp(options.activeTempC);
  let readOnly = Boolean(options.readOnly);
  let onChange = typeof options.onChange === "function" ? options.onChange : null;
  let dragIndex = null;
  let movedDuringDrag = false;

  const clientToSvg = (event) => {
    const rect = svg.getBoundingClientRect?.();
    const clientX = Number(event.clientX);
    const clientY = Number(event.clientY);
    if (rect && rect.width > 0 && rect.height > 0 && Number.isFinite(clientX) && Number.isFinite(clientY)) {
      return {
        x: ((clientX - rect.left) / rect.width) * VIEW_W,
        y: ((clientY - rect.top) / rect.height) * VIEW_H,
      };
    }
    return {
      x: Number.isFinite(clientX) ? clientX : 0,
      y: Number.isFinite(clientY) ? clientY : 0,
    };
  };

  const draw = () => {
    const active = points.findIndex((row) => Number(row.up_t) === 255);
    const activeIndex = active === -1 ? points.length : active;
    const lastActive = activeIndex - 1;
    const detailedErrors = validateDetailed(points, "CPU");
    const errorIndices = new Set(
      detailedErrors.map((error) => error.index).filter((index) => index !== null),
    );

    const grid = [];
    for (let temp = TEMP_MIN; temp <= TEMP_MAX; temp += 10) {
      const x = tempToX(temp).toFixed(2);
      grid.push(
        `<line x1="${x}" y1="${PAD.top}" x2="${x}" y2="${VIEW_H - PAD.bottom}" stroke="var(--border)" stroke-opacity=".7" stroke-width="1"/>`,
        `<text x="${x}" y="${VIEW_H - PAD.bottom + 17}" text-anchor="middle" fill="var(--fg-subtle)" font-size="10">${temp}°</text>`,
      );
    }
    for (let duty = 0; duty <= 100; duty += 20) {
      const y = dutyToY(duty).toFixed(2);
      grid.push(
        `<line x1="${PAD.left}" y1="${y}" x2="${VIEW_W - PAD.right}" y2="${y}" stroke="var(--border)" stroke-opacity=".7" stroke-width="1"/>`,
        `<text x="${PAD.left - 8}" y="${(Number(y) + 3).toFixed(2)}" text-anchor="end" fill="var(--fg-subtle)" font-size="10">${duty}%</text>`,
      );
    }

    const dangerX = tempToX(DANGER_TEMP);
    const dangerTop = dutyToY(MIN_SAFE_DUTY);
    const dangerBottom = dutyToY(0);
    const dangerW = tempToX(100) - dangerX;
    const dangerH = dangerBottom - dangerTop;

    const refs = curvePoints(referencePoints);
    const current = curvePoints(points);
    const currentStr = pointsAttr(current);
    const currentArea = current.length
      ? `${currentStr} ${current[current.length - 1].x.toFixed(2)},${(VIEW_H - PAD.bottom).toFixed(2)} ${current[0].x.toFixed(2)},${(VIEW_H - PAD.bottom).toFixed(2)}`
      : "";

    const nodeMarkup = current
      .map(({ index, x, y }) => {
        const invalid = errorIndices.has(index);
        const stroke = invalid ? "#ef4444" : "#38bdf8";
        const fill = invalid ? "rgba(239, 68, 68, 0.22)" : "var(--card)";
        return `
          <g>
            <circle class="fc-node-hit" data-index="${index}" cx="${x.toFixed(2)}" cy="${y.toFixed(2)}" r="13" fill="transparent" style="cursor:${readOnly ? "default" : "grab"}"/>
            <circle class="fc-node${invalid ? " is-invalid" : ""}" data-index="${index}" cx="${x.toFixed(2)}" cy="${y.toFixed(2)}" r="5.5" fill="${fill}" stroke="${stroke}" stroke-width="2.2" pointer-events="none"/>
          </g>`;
      })
      .join("");

    const tempLine =
      activeTempC !== null
        ? (() => {
            const x = tempToX(activeTempC).toFixed(2);
            return `
              <line x1="${x}" y1="${PAD.top}" x2="${x}" y2="${VIEW_H - PAD.bottom}" stroke="#38bdf8" stroke-width="1" stroke-dasharray="2 4" stroke-opacity=".6"/>
              <text x="${(Number(x) + 4).toFixed(2)}" y="${PAD.top + 11}" fill="#38bdf8" font-size="9.5">${Math.round(activeTempC)}°C 实测</text>`;
          })()
        : "";

    svg.innerHTML = `
      <g class="fc-grid">
        <rect x="${PAD.left}" y="${PAD.top}" width="${VIEW_W - PAD.left - PAD.right}" height="${VIEW_H - PAD.top - PAD.bottom}" fill="transparent" stroke="var(--border)" stroke-width="1" rx="4"/>
        ${grid.join("")}
      </g>
      <g class="fc-danger-zone">
        <rect x="${dangerX.toFixed(2)}" y="${dangerTop.toFixed(2)}" width="${dangerW.toFixed(2)}" height="${dangerH.toFixed(2)}" fill="rgba(239, 68, 68, 0.14)" stroke="#ef4444" stroke-width="1" stroke-dasharray="4 4" rx="2"/>
        <text x="${(dangerX + 6).toFixed(2)}" y="${(dangerTop + 14).toFixed(2)}" fill="#ef4444" font-size="9.5">≥85°C 占空比须 ≥75%</text>
      </g>
      <polyline class="fc-reference" points="${refs.length ? pointsAttr(refs) : ""}" fill="none" stroke="currentColor" stroke-opacity=".45" stroke-width="1.4" stroke-dasharray="5 4" pointer-events="none"/>
      ${tempLine}
      <g class="fc-current">
        ${currentArea ? `<polygon points="${currentArea}" fill="rgba(56, 189, 248, 0.10)" stroke="none"/>` : ""}
        ${currentStr ? `<polyline points="${currentStr}" fill="none" stroke="#38bdf8" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>` : ""}
      </g>
      <g class="fc-nodes">
        ${nodeMarkup}
      </g>
      <text x="${(PAD.left + VIEW_W - PAD.right) / 2}" y="${VIEW_H - 6}" text-anchor="middle" fill="var(--fg-subtle)" font-size="10">温度 TEMP (°C) →</text>
      <text x="12" y="${(PAD.top + VIEW_H - PAD.bottom) / 2}" text-anchor="middle" fill="var(--fg-subtle)" font-size="10" transform="rotate(-90 12 ${(PAD.top + VIEW_H - PAD.bottom) / 2})">占空比 DUTY (%)</text>
    `;
  };

  const emit = () => {
    draw();
    if (onChange) onChange(cloneCurve(points));
  };

  const onPointerDown = (event) => {
    if (readOnly || dragIndex !== null) return;
    if (typeof event.button === "number" && event.button !== 0) return;
    const target = event.target?.closest?.("[data-index]");
    if (!target) return;
    const index = Number(target.getAttribute("data-index"));
    const active = points.findIndex((row) => Number(row.up_t) === 255);
    const activeIndex = active === -1 ? points.length : active;
    if (!Number.isInteger(index) || index < 0 || index >= activeIndex) return;
    dragIndex = index;
    movedDuringDrag = false;
    try {
      svg.setPointerCapture(event.pointerId);
    } catch {
      /* 测试或无 PointerEvent 实现的环境忽略 */
    }
    event.preventDefault?.();
  };

  const onPointerMove = (event) => {
    if (readOnly || dragIndex === null) return;
    const i = dragIndex;
    const row = points[i];
    if (!row) return;
    const active = points.findIndex((item) => Number(item.up_t) === 255);
    const activeIndex = active === -1 ? points.length : active;
    const lastActive = activeIndex - 1;
    const pos = clientToSvg(event);
    const dutyRaw = Math.round(yToDuty(pos.y));
    if (i === 0) {
      row.up_t = 0;
      const next = i + 1 < activeIndex ? points[i + 1] : null;
      const maxDuty = next ? Number(next.duty) : 100;
      row.duty = clamp(dutyRaw, 0, maxDuty);
    } else {
      const prev = points[i - 1];
      const next = i + 1 < activeIndex ? points[i + 1] : null;
      const minUp = Math.max(30, Number(prev.up_t));
      const maxUp = next ? Number(next.up_t) : 99;
      row.up_t = clamp(Math.round(xToTemp(pos.x)), minUp, maxUp);
      const minDuty = Number(prev.duty) || 0;
      const maxDuty = next ? Number(next.duty) : 100;
      row.duty = clamp(dutyRaw, minDuty, maxDuty);
    }
    if (i < lastActive && Number(row.duty) > 0 && Number(row.down_t) < Number(row.up_t)) {
      row.down_t = Number(row.up_t);
    }
    movedDuringDrag = true;
    event.preventDefault?.();
    emit();
  };

  const finishDrag = (event) => {
    if (dragIndex === null) return;
    if (event?.pointerId !== undefined) {
      try {
        svg.releasePointerCapture(event.pointerId);
      } catch {
        /* noop */
      }
    }
    dragIndex = null;
    if (movedDuringDrag) {
      movedDuringDrag = false;
      emit();
    }
  };

  svg.addEventListener("pointerdown", onPointerDown);
  svg.addEventListener("pointermove", onPointerMove);
  svg.addEventListener("pointerup", finishDrag);
  svg.addEventListener("pointercancel", finishDrag);

  const handle = {
    update(next = {}) {
      if (Array.isArray(next.points)) points = cloneCurve(next.points);
      if (Array.isArray(next.referencePoints)) referencePoints = cloneCurve(next.referencePoints);
      if ("activeTempC" in next) {
        activeTempC = normalizeActiveTemp(next.activeTempC);
      }
      if ("readOnly" in next) readOnly = Boolean(next.readOnly);
      if ("onChange" in next) onChange = typeof next.onChange === "function" ? next.onChange : null;
      dragIndex = null;
      draw();
    },
    destroy() {
      svg.removeEventListener("pointerdown", onPointerDown);
      svg.removeEventListener("pointermove", onPointerMove);
      svg.removeEventListener("pointerup", finishDrag);
      svg.removeEventListener("pointercancel", finishDrag);
      dragIndex = null;
      if (container.__fanCurveCleanup === cleanup) delete container.__fanCurveCleanup;
    },
    getPoints() {
      return cloneCurve(points);
    },
    isDragging() {
      return dragIndex !== null;
    },
  };
  const cleanup = () => handle.destroy();
  container.__fanCurveCleanup = cleanup;
  draw();
  return handle;
}
