# 阶段 B 详细实现规格书：零编译 Web 实时控制台原型（HTML + Tailwind + shadcn 风格）

> 本文档为**模块级精确实现蓝图**，执行者严格按每节给出的文件边界、函数签名、字段映射、校验公式与测试用例直接实现，无需自行发散设计。

---

## 1. 模块一：后端静态托管扩展（`prototype/server.py`）

### 1.1 常量与 MIME 白名单
```python
WEB_ROOT = (Path(__file__).resolve().parent / "web").resolve()
STATIC_MIME_TYPES = {
    ".html": "text/html; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".js": "application/javascript; charset=utf-8",
    ".svg": "image/svg+xml",
}
```

### 1.2 路由与安全边界规则
- 保留全部既有 `GET_ROUTES` / `POST_ROUTES` 行为完全不变。
- `do_GET` 在 `/api/*` 分支之外新增：
  1. `path == "/"` → 提供 `WEB_ROOT / "index.html"`；
  2. `path == "/favicon.ico"` → 提供 `WEB_ROOT / "favicon.svg"`（若不存在返回 404）；
  3. `path.startswith("/web/")` → 对 `path[len("/web/"):]` 执行 `urllib.parse.unquote`，拒绝含 `\x00`、反斜杠 `\`、绝对路径前缀或 `..` 的请求；解析 `target = (WEB_ROOT / rel).resolve()`，严格校验：
     - `target.is_relative_to(WEB_ROOT)`（防止目录穿越）；
     - `target.is_file()`；
     - `target.suffix.lower() in STATIC_MIME_TYPES`。
  4. 不合法路径统一返回 `404 NOT_FOUND` JSON（或穿越尝试返回 `403 FORBIDDEN`），绝不泄露本机文件路径。
- 响应头：设置 `Content-Type`、`Content-Length`、`Cache-Control: no-store` 与 `CORS_HEADERS`。
- `do_POST` 访问 `/` 或 `/web/*` 时返回 `405 METHOD_NOT_ALLOWED`（`Allow: GET, OPTIONS`）。

---

## 2. 模块二：视觉样式与主题 Token（`prototype/web/styles.css`）

### 2.1 双主题 CSS 变量（`data-theme="dark"` 默认 / `data-theme="light"`）
- 暗色（`:root, [data-theme="dark"]`）：
  - `color-scheme: dark;`
  - `--bg: #09090b; --surface: #0c0c0f; --card: #111114; --card-hover: #18181b;`
  - `--border: #27272a; --border-strong: #3f3f46;`
  - `--fg: #fafafa; --fg-muted: #a1a1aa; --fg-subtle: #71717a;`
  - `--accent: #38bdf8; --success: #10b981; --warning: #f59e0b; --danger: #ef4444;`
- 浅色（`[data-theme="light"]`）：
  - `color-scheme: light;`
  - `--bg: #f8f9fa; --surface: #ffffff; --card: #ffffff; --card-hover: #f4f4f5;`
  - `--border: #e4e4e7; --border-strong: #d4d4d8;`
  - `--fg: #09090b; --fg-muted: #52525b; --fg-subtle: #71717a;`
  - `--accent: #0284c7; --success: #059669; --warning: #d97706; --danger: #dc2626;`

### 2.2 布局与离线兜底样式（不依赖 Tailwind CDN 也能完整排版）
- `.app-shell`：`display: grid; grid-template-columns: 220px 1fr; grid-template-rows: 56px 1fr; min-height: 100vh;`（`< 960px` 切为单列 + 侧栏抽屉）。
- `.tabular-nums`：`font-variant-numeric: tabular-nums; font-family: ui-monospace, "Cascadia Mono", Consolas, monospace;`
- `.skeleton`：等高灰色脉冲占位块动画（`opacity 0.45 <-> 0.85`）。
- `dialog.modal`：原生 `<dialog>` 居中卡片样式，`::backdrop` 为 `rgba(0, 0, 0, 0.65)` + `backdrop-filter: blur(4px)`。
- `#toast-root`：右下角固定堆叠容器（`position: fixed; right: 20px; bottom: 20px; z-index: 60;`），每条 Toast 含左侧语义色条与 4 秒自动消失。

---

## 3. 模块三：API 客户端（`prototype/web/api.js`）

### 3.1 统一请求封装
- 定义 `export class ApiError extends Error`（属性 `code`, `message`, `status`）。
- `request(path, { method = "GET", body = null, timeoutMs = 5000 } = {})`：
  - 使用 `AbortController` 实现 5s 超时（超时抛 `ApiError("TIMEOUT", "请求超时，请检查本地服务", 0)`）；
  - 网络错误抛 `ApiError("OFFLINE", "无法连接到本地硬件服务", 0)`；
  - 解析 JSON 包络 `{ ok, data, error }`，若 `!res.ok || !json.ok` 抛 `ApiError(json.error?.code || "HTTP_ERROR", json.error?.message || "请求失败", res.status)`；
  - 成功直接返回 `json.data`。

### 3.2 导出方法清单（严格对应阶段 A 契约）
- `getHealth()` → `GET /api/health`
- `getTelemetry()` → `GET /api/telemetry`
- `getState()` → `GET /api/state`
- `getAudit(limit = 100)` → `GET /api/audit?limit=${limit}`
- `setWriteLock(readOnly, confirm = null)` → `POST /api/safety/write-lock` (`{ read_only, confirm }`)
- `setMode({ mode, pl1, pl2, pl4 })` → `POST /api/control/mode`（仅当 `pl1/pl2/pl4` 均非 null 时附带）
- `setFanBoost(enabled)` → `POST /api/control/fan-boost` (`{ enabled }`)
- `setFanCurve({ cpu_points, gpu_points, enable })` → `POST /api/control/fan-curve`
- `resetFanCurveDefault(mode)` → `POST /api/control/fan-curve` (`{ action: "reset_default", mode }`)
- `setBatteryMode(mode)` → `POST /api/control/battery-mode` (`{ mode }`)
- `setKeyboardBacklight({ enabled, brightness, rgb })` → `POST /api/control/keyboard`

---

## 4. 模块四：交互式 SVG 风扇曲线编辑器（`prototype/web/fan_curve.js`）

### 4.1 校验函数 `export function validateFanCurveClient(points, label = "CPU")`
与后端 `prototype/hw/guard.py` 完全对齐，返回 `{ valid: boolean, errors: Array<{ index: number | null, message: string }> }`：
1. 必须恰好 16 项，`up_t` / `down_t` ∈ `[0, 255]`，`duty` ∈ `[0, 100]`，均为整数；
2. `points[0].up_t === 0`；
3. 从首个 `up_t === 255`（记为 `active`）起，后续槽位必须 `up_t === 255 && down_t === 255`，且全 16 档 `duty` 单调非递减；
4. 最高有效档（`lastActive = active - 1`）必须 `down_t === 255`；
5. 有效档内 `up_t`、`down_t`、`duty` 单调非递减；有效档若 `duty > 0` 必须 `down_t >= up_t`；
6. **高温保底红线**：凡 `up_t >= 85` 或 `i === lastActive` 的有效档，必须 `duty >= 75`。

### 4.2 SVG 画布组件 `export function renderFanCurveEditor(container, options)`
- 入参 `options`：`{ points, referencePoints, activeTempC, readOnly, onChange }`。
- 坐标系：`viewBox="0 0 640 300"`，`pad = { top: 20, right: 24, bottom: 38, left: 48 }`；
  - `TEMP_MIN = 30, TEMP_MAX = 100`；`tempToX(t)` 将 `clamp(t, 30, 100)` 线性映射到 `[pad.left, 640 - pad.right]`（`up_t === 0` 显示在 `pad.left`）；
  - `dutyToY(d)` 将 `clamp(d, 0, 100)` 线性映射到 `[300 - pad.bottom, pad.top]`。
- 图层渲染顺序（从底到顶）：
  1. 水平/垂直参考网格线（温度每 10°C、占空比每 20%）+ 坐标轴数字标注；
  2. **高温保底红线禁区**：矩形 `x = tempToX(85)` 至 `tempToX(100)`、`y = dutyToY(75)` 至 `dutyToY(0)`，填充 `rgba(239, 68, 68, 0.14)` + 红色虚线边框 + 文字标注 `≥85°C 占空比须 ≥75%`；
  3. **官方默认参考曲线**：过滤 `referencePoints` 中 `up_t < 255` 的有效点，绘制灰色虚线 `<polyline stroke-dasharray="5 4">`；
  4. **当前实测温度竖线**（若 `activeTempC` 有效）：细虚线标示当前温度位置；
  5. **当前编辑曲线**：折线 + 半透明面积填充；
  6. **可拖拽圆点节点**（仅 `up_t < 255` 的有效档）：
     - 绑定 `pointerdown` → `setPointerCapture` → `pointermove` → `pointerup`；
     - 第 0 档固定 `up_t = 0`（仅可调 `duty`），其余有效档 `i` 的 `up_t` 夹取在 `[Math.max(30, prev.up_t), nextActive ? next.up_t : 99]`，`duty` 夹取在 `[prev.duty, nextActive ? next.duty : 100]`；
     - 若移动导致某有效档 `duty > 0 && down_t < up_t` 且非最高有效档，自动同步拉高该档 `down_t = up_t`（避免拖拽卡死）；
     - 松手或实时变化触发 `onChange(updatedPoints)`，联动更新下方 16 档表格与校验提示；
     - 触碰红线或校验不合法的节点标红高亮。

---

## 5. 模块五：应用主逻辑与五大视图绑定（`prototype/web/app.js` + `prototype/web/index.html`）

### 5.1 全局状态模型 `store`
```js
const store = {
  tab: "overview",               // overview | performance | fan | battery | diagnostics
  theme: "dark",                 // dark | light (持久化 localStorage["mr_theme"])
  loading: true,
  offline: false,
  lastUpdatedAt: null,
  health: null,                  // GET /api/health
  telemetry: null,               // GET /api/telemetry
  state: null,                   // GET /api/state
  audit: [],                     // GET /api/audit?limit=100
  auditFilter: "all",            // all | ok | denied | error
  history: {                     // 最多保留 60 点用于 Sparkline
    cpuUsage: [], gpuTemp: [], gpuPower: [], cpuFan: [], gpuFan: []
  },
  draftPl: null,                 // { pl1, pl2, pl4 }，首次加载用 state.power_limits 初始化，编辑时不被动覆盖
  draftFan: { side: "cpu", refMode: "gaming", cpu: null, gpu: null, enable: true, dirty: false },
  busy: new Set(),               // 正在执行的 action key，防双击
  demo: { enabled: false, forceLoading: false, forceOffline: false, forceConflict: false, forceNvmlSleep: false, forceEmptyAudit: false },
};
```

### 5.2 轮询与防覆盖规则
- 启动时并行拉取 `getHealth()`、`getTelemetry()`、`getState()`、`getAudit(100)`；全部返回后置 `loading = false`。
- 定时轮询：页面可见时 `1500ms` 拉取 `getTelemetry()` + `getHealth()`（每 4 轮顺带刷新 `getState()`）；`document.visibilityState === "hidden"` 降频至 `5000ms`；离线时采用 `2s → 4s → 8s` 退避，并在 `visibilitychange` 恢复可见时立即刷新。
- **表单草稿保护**：轮询刷新 `state` 时，若用户正在编辑 `draftPl` 或 `draftFan.dirty === true`，不覆盖用户草稿，仅更新只读参考显示。

### 5.3 五大视图精确字段映射

1. **总览仪表盘 (`overview`)**：
   - **顶部优先级横幅**（按序显示最高优先级 1~2 条）：
     - `offline` → 红色断连横幅 + 「立即重试」按钮；
     - `health.conflicts.length > 0` → 琥珀色冲突警告横幅（列出冲突进程名）；
     - `!health.driver_ok || health.project_id !== 25` → 红色驱动/机型异常横幅；
     - `!health.write_capable` → 中性提示条“硬只读观测模式（如需写入请带 `--allow-write` 启动）”；`health.write_capable && health.read_only` → 提示条 + 「去解锁」按钮。
   - **4 张 KPI 卡 + 60 点 SVG Sparkline**：
     - **CPU**：`telemetry.cpu_usage`（%）、`telemetry.cpu_logical_cores` 核、候选温度 `telemetry.cpu_temp`°C + `UNVERIFIED` 徽标（title 提示 `ec_temperature_candidates.note`）；
     - **GPU**：`telemetry.gpu_available === true` 时显示 `gpu_name`、`gpu_temp`°C、`gpu_power_w`W、`gpu_core_clock_mhz`MHz、`gpu_usage`%、显存条 `gpu_memory_used_mb / gpu_memory_total_mb`；`false` 时显示降级卡片“独显已休眠或 NVML 暂不可用”（显示 `telemetry.gpu_error`）；
     - **双风扇**：`telemetry.cpu_fan_rpm` RPM / `telemetry.gpu_fan_rpm` RPM + `state.fan_boost` 强冷徽标 + `state.ramfan1p5.enabled` 自定义曲线徽标；
     - **电源与内存**：`telemetry.battery_percent`% + `ac_online` / `battery_charging` 徽标 + 内存条 `memory_used_mb / memory_total_mb`（换算 GB）及 `memory_percent`%。
   - **快捷控制条**：四档性能模式按钮组（`office / gaming / turbo / custom`，点 `custom` 跳转到性能与功耗页填功耗墙）+ 一键强冷切换按钮；只读锁定或繁忙时自动禁用并带明确 tooltip。

2. **性能与功耗 (`performance`)**：
   - 4 张模式卡片展示 `state.default_power_limits.{office,gaming,turbo}`（或 `official_power_limit_reference`）与当前生效模式高亮；
   - Custom 功耗墙滑块 + 数字框双向同步：`pl1`（15–90）、`pl2`（15–90）、`pl4`（15–100），实时内联校验 `15 <= pl1 <= pl2 <= pl4 <= 100`，非法时就近红字提示并禁用提交；
   - 按钮：「应用自定义功耗墙」（调用 `setMode({ mode: "custom", pl1, pl2, pl4 })`）与「重置为当前模式默认参考」。

3. **风扇曲线 (`fan`)**：
   - 顶部工具栏：CPU / GPU 切换标签、参考虚线选择（`office / gaming / turbo`）、`RamFan1p5` 总开关复选框、脏状态标记；
   - 中部调用 `renderFanCurveEditor` 渲染 SVG 交互画布；下方内联展示 `validateFanCurveClient` 校验结果；
   - 下部 16 档紧凑表格（列：`档位 ID`、`升温点 UpT(°C)`、`降温点 DownT(°C)`、`占空比 Duty(%)`、`EC 原始值 (×2)`、`状态`），所有数字右对齐等宽，尾部 `255` 槽位淡化显示；
   - 底部动作栏：「写入 EC 曲线」（调用 `setFanCurve`，先校验 CPU+GPU 双表）、「放弃草稿并重新读取 EC」、「恢复官方默认表（Office / Gaming / Turbo）」下拉或按钮组。

4. **电池与键盘 (`battery`)**：
   - **电池保护卡片**：展示当前 `state.battery_mode`、`battery_register_0x07A6`（十六进制）与 `telemetry.battery_percent`%，3 张单选卡片（`high` 充满 / `middle` 均衡 / `low` 养护），点击调用 `setBatteryMode`；
   - **单区键盘背光卡片**：展示 `state.keyboard` 只读字段（`raw_hex`、`enabled`、`brightness`、`rgb_levels`），下方亮度 0~4 与 RGB 拾色器置为禁用预览态，并配醒目 `UNVERIFIED` 锁定说明条（解释实机 `0x62` 差异，禁止盲写）。

5. **状态与审计 (`diagnostics`)**：
   - **健康与协议矩阵**：展示 `ProjectID`、`bus_mode`、`driver_ok`、`write_capable`、`read_only`、`nvml_ok`、`conflicts`，以及 `state.protocol_verification` 每项的 `VERIFIED / UNVERIFIED / INFERRED_STATIC_ONLY` 状态徽章；
   - **写入锁控制区**：
     - `write_capable === false`：明确展示硬只读徽章与命令行提示 `python -m prototype.server --allow-write`，禁用解锁按钮；
     - `write_capable === true && read_only === true`：点击「解锁 EC 写入」打开原生 `<dialog>` 确认弹窗，用户输入 `UNLOCK_EC_WRITE` 提交调用 `setWriteLock(false, confirm)`；
     - `read_only === false`：点击「立即重新加锁」调用 `setWriteLock(true)`；
   - **审计日志表**：筛选标签（全部 / `ok` / `denied` / `error`）+ 「刷新」按钮；表格列：`时间`、`动作`、`寄存器`、`写前→写后`、`状态`、`说明/错误码`；空列表或筛选为空时展示友好空态与「清除筛选」按钮。

### 5.4 `?demo=1` 状态模拟抽屉
- 仅当 `new URLSearchParams(location.search).get("demo") === "1"` 时在左下角渲染可折叠浮动小面板，提供 5 个复选框：
  `模拟首次加载` / `模拟服务离线` / `模拟原厂进程冲突` / `模拟 NVML 独显休眠` / `模拟空审计日志`，用于阶段 B 验收直接触发每一种边缘状态。

---

## 6. 模块六：静态托管单元测试（`prototype/tests/test_web_static.py`）

使用 `create_server(host="127.0.0.1", port=0, mock=True)` 启内存临时端口，覆盖以下 6 个用例：
1. `test_index_route_serves_html`：`GET /` 返回 `200`、`Content-Type` 含 `text/html`、响应体含 `<html` 与 `app.js`；
2. `test_web_assets_mime_and_content`：依次 `GET /web/styles.css`、`/web/api.js`、`/web/fan_curve.js`、`/web/app.js` 返回 `200` 且 MIME 正确、`Cache-Control: no-store`；
3. `test_path_traversal_blocked`：`GET /web/../server.py`、`/web/%2e%2e/server.py`、`/web/..\\server.py` 均被拒绝（`403` 或 `404`），绝不泄露后端源码；
4. `test_missing_or_disallowed_extension_rejected`：`GET /web/not-exists.js` 返回 `404`；
5. `test_post_on_static_returns_405`：`POST /` 与 `POST /web/app.js` 返回 `405 METHOD_NOT_ALLOWED`；
6. `test_api_routes_unchanged`：`GET /api/health` 仍返回标准 `{ok: true, data: ...}` JSON 且含 `write_capable`。
