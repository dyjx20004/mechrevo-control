# 阶段 C 详细实现规格书：Rust + GPUI 原生桌面控制台（`mechrevo-control`）

> 本文档为**代码级精确实现蓝图**，遵循 `rust-migration`（行为等价、边界收口、差分校验、安全回滚）与 `rust-pro`（类型安全、`thiserror` 显式错误、最小 `unsafe`、RAII、无锁竞争）规范。
> 执行者严格按每节给出的 Cargo 结构、文件边界、公开签名、错误映射、并发模型与验收命令落地，无需自行发散设计。

---

## 0. 迁移基线与兼容契约

| 维度 | 基线 / 约定 |
| :--- | :--- |
| 硬件协议源 | [gm5hg0a-hardware-protocol.md](file:///d:/ai-work/mechrevo-control/docs/gm5hg0a-hardware-protocol.md)（A0 静态核实结论，`GCUService.exe` v5.17.51.27） |
| 行为等价参考 | 阶段 A 提交 `304b979` 下 `prototype/hw/` 全部 7 个模块（44 项 Mock 单测通过，实机零写入） |
| 视觉 / 交互参考 | [phase-b-plan.md](file:///d:/ai-work/mechrevo-control/docs/phase-b-plan.md)（以及阶段 B 定稿后生成的 `DESIGN.md`） |
| Rust 工具链 | `edition = "2024"`，`rust-version = "1.100"`，本机实测 `rustc/cargo 1.100.1` |
| 发布策略 | 保留 [.cargo/config.toml](file:///d:/ai-work/mechrevo-control/.cargo/config.toml) 的 `-C target-feature=+crt-static`；release `lto = "thin"`, `codegen-units = 1`, `opt-level = 3`, `strip = "debuginfo"` |
| 安全红线 | **默认硬只读启动**（仅 CLI `--allow-write` 打开可写总线，且运行时仍受软件只读锁 + 确认口令 `UNLOCK_EC_WRITE` 保护）；严禁自动化测试接触真实 `\\.\ACPIDriver` 写 IOCTL |
| 共存与回滚 | 阶段 C 验收完成前保留 `prototype/` 不删；Rust 版与 Python 原型**不同时解锁写入**（共享同一套 OEM 冲突检测与审计 JSONL 格式） |

### 阶段 A → 阶段 C 必须 100% 保持一致的关键不变量

1. **GPU 副风扇字节序非连续降序**：高字节 `0x046C`、低字节 `0x046B`。
2. **EC 全局串行化与节流**：进程内所有 `AcpiEcBus` / `MockEcBus` 共用同一把全局互斥锁，任意两次底层访问间隔 `>= 10ms`。
3. **写前四重门禁顺序**：`read_only` 只读锁 → `UNVERIFIED` / `WRITABLE_REGISTERS` 白名单 → `ProjectID == 0x19` → 原厂冲突进程检测（`GCUService.exe`, `GamingCenter3_Cross.exe`, `GCUBridge.exe`）。
4. **性能模式实际路径**：写 `0x0751`（Office `0xA0` / Gaming `0x00` / Turbo `0x10` / Custom `0x00`，保留强冷 Bit6 `0x40`）→ 读改写 `0x0726` Bit7 → 若传入 PL 则按 `0x0783 → 0x0784 → 0x0785` 顺序写（`15 <= pl1 <= pl2 <= pl4 <= 100`，`pl1/pl2 <= 90`）；**绝不写 `0x07AB`**。
5. **RamFan1p5 曲线移位与安全红线**：
   - `EC_UP[i] = table[i+1].up_t`（`i=0..14`），`EC_UP[15] = 0xFF`；
   - `EC_DOWN[i+1] = table[i].down_t`（`i=0..14`），`EC_DOWN[0]` 不写；
   - `EC_DUTY[i] = table[i].duty * 2`（`0..=200`），回读整除 `/ 2`；
   - 写表前清 `0x07C6` Bit2（保留 Whisper 低两位 `0x03`），写完按 `EC[0x0F00] != 0 || EC[0x0F01] != 0` 决定是否置 Bit2；
   - 凡 `up_t >= 85` 或最高有效档必须 `duty >= 75`；
   - 刷新默认表：`0x0F5F = mode_code (turbo=1, gaming=2, office=3)` → `0x0F5D = 0xFD` → `0x0F5E = 0xC9`（`verify = false`），轮询 `status1 != 0xFD && status2 != 0xC9` 最多 `10 × 500ms`。
6. **未验证写入拦截**：`0x07AB`, `0x078C`, `0x0767`, `0x0769..=0x076B`, `0x043E`, `0x044F` 永久归入 `UNVERIFIED_WRITE_REGISTERS`，`Guard::write_byte` 必返回 `GuardError::UnverifiedProtocol`。
7. **审计日志格式兼容**：沿用 UTF-8 JSONL（每行 `{timestamp, action, register, addr, value, before, after, status, reason, code}`），默认落盘于可执行文件旁或工作区 `logs/audit.jsonl`（可通过 `--audit-path` 覆盖）。
8. **硬只读总线解锁语义**：当 `bus.write_capable() == false` 时，`Guard::set_read_only(false, Some("UNLOCK_EC_WRITE"))` 必须保持 `read_only = true`、写 `denied` 审计并返回 `GuardError::BusReadOnly`。
9. **NVML 瞬时失败自恢复**：D3Cold 休眠导致单次读取失败时不清空句柄/不永久短路，后续轮询自动重试并清错恢复。

---

## 1. Cargo Workspace 拆分方案

### 1.1 目标目录结构

```text
mechrevo-control/
├── .cargo/config.toml              # 保持 +crt-static 不变
├── Cargo.toml                      # 升级为 virtual/root workspace
├── Cargo.lock                      # 统一锁定依赖
├── fixtures/
│   └── protocol_parity.json        # 阶段 A 导出的差分校验黄金夹具（可选共享测试）
├── crates/
│   ├── hw-core/                    # 零 UI 依赖硬件核心库（纯业务逻辑 + Win32/WMI/NVML）
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── error.rs
│   │       ├── registers.rs
│   │       ├── ec_bus.rs
│   │       ├── nvml.rs
│   │       ├── sys.rs
│   │       ├── telemetry.rs
│   │       ├── guard.rs
│   │       ├── controller.rs
│   │       └── hotkey.rs
│   └── app-ui/                     # GPUI 0.3.0 + gpui-component 1.1.0 桌面应用
│       ├── Cargo.toml
│       ├── assets/                 # 图标（tray/window icon，SVG/ICO，适配暗黑模式）
│       └── src/
│           ├── main.rs
│           ├── app.rs
│           ├── theme.rs
│           ├── state.rs
│           ├── worker.rs
│           ├── tray.rs
│           ├── components/
│           │   ├── mod.rs
│           │   ├── banner.rs
│           │   ├── sparkline.rs
│           │   ├── fan_curve_canvas.rs
│           │   ├── kpi_card.rs
│           │   ├── write_lock_dialog.rs
│           │   └── toast.rs
│           └── views/
│               ├── mod.rs
│               ├── overview.rs
│               ├── performance.rs
│               ├── fan_curve.rs
│               ├── battery_keyboard.rs
│               └── diagnostics.rs
├── docs/
└── prototype/                      # 阶段 C 验收前保留，用于回归对比与紧急回滚
```

### 1.2 根 `Cargo.toml`（实施阶段 C 时修改）

```toml
[workspace]
resolver = "3"
members = ["crates/hw-core", "crates/app-ui"]
default-members = ["crates/app-ui"]

[workspace.package]
version = "0.1.0"
edition = "2024"
rust-version = "1.100"
publish = false

[workspace.dependencies]
# 共享依赖版本（严格沿用当前 Cargo.toml 锁定版本）
gpui = "0.3.0"
gpui_platform = "0.3.0"
gpui-component = "1.1.0"
gpui-kit-assets = "1.1.0"
nvml-wrapper = "0.13.0"
sysinfo = "0.40.5"
wmi = "0.18.4"
tray-icon = "0.28.0"
anyhow = "1"
thiserror = "2"
parking_lot = "0.12"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
log = "0.4"
env_logger = "0.11"
windows = "0.62"

[profile.dev]
debug = "line-tables-only"

[profile.dev.package."*"]
opt-level = 2
debug = false

[profile.release]
lto = "thin"
codegen-units = 1
opt-level = 3
strip = "debuginfo"
```

### 1.3 子 crate 依赖边界

- **`crates/hw-core/Cargo.toml`**（严禁依赖 `gpui` / `tray-icon`）：
  - `nvml-wrapper`, `sysinfo`, `wmi`, `thiserror`, `parking_lot`, `serde`, `serde_json`, `log`；
  - `chrono`（若不想新增第三方时间依赖，可直接用 `std::time::SystemTime` 格式化 UTC ISO-8601 字符串，保持零额外依赖）；
  - `[target.'cfg(windows)'.dependencies.windows]` features：
    - 既有：`Win32_Foundation`, `Win32_Security`, `Win32_Storage_FileSystem`, `Win32_System_IO`, `Win32_System_Power`, `Win32_System_Registry`, `Win32_System_SystemInformation`
    - **建议补充**（用于 `Toolhelp32` 进程快照与 `GetSystemTimes` / COM）：
      - `Win32_System_Diagnostics_ToolHelp`
      - `Win32_System_Threading`
      - `Win32_System_Com`
  - **可选 feature**：`default = ["live-windows"]`、`mock-only = []`（便于无驱动/CI 环境做纯逻辑测试，实际测试中 `MockEcBus` 始终可用）。
- **`crates/app-ui/Cargo.toml`**：
  - `hw-core = { path = "../hw-core" }`
  - `gpui`, `gpui_platform`, `gpui-component`, `gpui-kit-assets`, `tray-icon`, `anyhow`, `parking_lot`, `serde`, `serde_json`, `log`, `env_logger`
  - `[target.'cfg(windows)'.dependencies.windows]` features：`Win32_Foundation`, `Win32_UI_WindowsAndMessaging`, `Win32_System_Console`
  - `[[bin]] name = "mechrevo-control"`, `path = "src/main.rs"`。

---

## 2. `crates/hw-core` 逐文件精确设计

### 2.1 `src/lib.rs`
- 声明全部模块：`pub mod controller; pub mod ec_bus; pub mod error; pub mod guard; pub mod hotkey; pub mod nvml; pub mod registers; pub mod sys; pub mod telemetry;`
- 顶部 re-export 最常用类型（`CoreError`, `CoreResult`, `EcBus`, `AcpiEcBus`, `MockEcBus`, `SafetyGuard`, `HardwareController`, `TelemetryService`, `TelemetrySnapshot`, `DeviceState`, `AuditEntry`, `HotkeyEvent`）。
- 文档级安全说明：禁止在未获 `Guard` 授权的情况下直接调用 `EcBus::write_byte`。

### 2.2 `src/error.rs`（`thiserror` 强类型错误，与阶段 A 错误码 1:1 映射）

```rust
use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    InvalidArgument,
    InvalidMode,
    InvalidPowerLimits,
    InvalidFanCurve,
    ConfirmationRequired,
    BusReadOnly,
    ReadOnlyLocked,
    UnverifiedProtocol,
    RegisterNotAllowed,
    WrongModel,
    OemConflict,
    ConflictCheckFailed,
    ReadbackMismatch,
    FanTableTimeout,
    DriverError,
    EcWriteFailed,
    HotkeyUnavailable,
}

#[derive(Debug, Error)]
pub enum EcBusError {
    #[error("驱动未打开或 DeviceIoControl 失败: {message}")]
    Access { message: String, winerror: Option<u32> },
    #[error("真实 EC 总线只读（allow_write=false），已在 ioctl 前拦截写入")]
    WriteDisabled,
    #[error("地址 0x{addr:04X} 不在已验证写入白名单，拒绝写入")]
    RegisterNotAllowed { addr: u16 },
    #[error("参数非法: {0}")]
    InvalidInput(String),
}

#[derive(Debug, Error)]
#[error("{message}")]
pub struct GuardError {
    pub code: ErrorCode,
    pub message: String,
    pub status_hint: u16, // 对齐阶段 A HTTP 状态码（400/403/409/500/503/504）
    pub action: Option<String>,
    #[source]
    pub source: Option<Box<dyn std::error::Error + Send + Sync>>,
}

impl GuardError {
    pub fn new(code: ErrorCode, message: impl Into<String>, status_hint: u16) -> Self { ... }
    pub fn with_action(mut self, action: impl Into<String>) -> Self { ... }
}

pub type CoreResult<T> = Result<T, GuardError>;
```

- 提供 `ErrorCode::as_str(&self) -> &'static str`（返回 `"READ_ONLY_LOCKED"` 等全大写字符串，直接写入 JSONL 审计 `code` 字段）。
- 提供 `impl From<EcBusError> for GuardError`（`WriteDisabled` → `BusReadOnly(403)`、`RegisterNotAllowed` → `RegisterNotAllowed(403)`、`Access` → `DriverError(503)`、`InvalidInput` → `InvalidArgument(400)`）。

### 2.3 `src/registers.rs`（纯常量、结构体与无副作用编解码函数）

- **设备与节流常量**：
  - `pub const DRIVER_PATH: &str = r"\\.\ACPIDriver";`
  - `pub const IOCTL_EC_READ: u32 = 0x9C40_A488;`
  - `pub const IOCTL_EC_WRITE: u32 = 0x9C40_A48C;`
  - `pub const EC_MIN_INTERVAL: Duration = Duration::from_millis(10);`
- **全部寄存器常量**：逐项镜像 `prototype/hw/registers.py`（`u16` 地址、`u8` 位掩码与值），包括 `PROJECT_ID_GM5HG0A = 0x19`、`ADDR_GPU_FAN_RPM_HI = 0x046C`、`ADDR_GPU_FAN_RPM_LO = 0x046B`、`ADDR_CUSTOM_MODE_FLAG = 0x0726`、`ADDR_AP_OEM_BYTE6 = 0x07C6`、`RAMFAN1P5_ENABLE_MASK = 0x04`、`ADDR_AP_OEM_BYTE4 = 0x07A6`、`ADDR_SINGLEKBL_ENABLE = 0x078C`、`ADDR_MYFANCCI_MODE_INDEX = 0x07AB` 等。
- **强类型枚举与数据模型**：
  ```rust
  #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
  #[serde(rename_all = "lowercase")]
  pub enum PerfMode { Office, Gaming, Turbo, Custom }

  #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
  #[serde(rename_all = "lowercase")]
  pub enum PresetMode { Office, Gaming, Turbo } // 用于默认风扇表与默认 PL 表

  #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
  #[serde(rename_all = "lowercase")]
  pub enum BatteryMode { High, Middle, Low }

  #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
  pub struct PowerLimits { pub pl1: u8, pub pl2: u8, pub pl4: u8 }

  #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
  pub struct FanPoint { pub id: u8, pub up_t: u8, pub down_t: u8, pub duty: u8 }

  pub type FanCurve = [FanPoint; 16];

  #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
  pub struct DualFanTable { pub cpu: FanCurve, pub gpu: FanCurve }

  #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
  pub struct RgbColor { pub r: u8, pub g: u8, pub b: u8 }

  #[derive(Debug, Clone, Copy, PartialEq, Eq)]
  pub struct EcWriteStep { pub addr: u16, pub value: u8 }

  #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
  #[serde(rename_all = "SCREAMING_SNAKE_CASE")]
  pub enum ProtocolStatus { Verified, Unverified, InferredStaticOnly }
  ```
- **白名单判定函数（`const fn`，零堆分配）**：
  - `pub const fn is_fan_table_register(addr: u16) -> bool { addr >= 0x0F00 && addr <= 0x0F5F }`
  - `pub const fn is_writable_register(addr: u16) -> bool`（精确覆盖 `0x0751`, `0x0726`, `0x0783..=0x0785`, `0x07C6`, `0x07A6`, `0x0F00..=0x0F5F`）
  - `pub const fn is_unverified_write_register(addr: u16) -> bool`（精确覆盖 `0x07AB`, `0x078C`, `0x0767`, `0x0769..=0x076B`, `0x043E`, `0x044F`）
- **静态默认数据**：
  - `pub const DEFAULT_POWER_LIMITS: [PowerLimits; 3]`（Office `35/35/70`, Gaming `65/65/100`, Turbo `90/90/100`）
  - `pub fn default_fan_table(mode: PresetMode) -> DualFanTable`（逐项复制 `DefaultFanTable_{Office,Gaming,Turbo}.json` 数值，供 UI 参考虚线与 `MockEcBus` 初始镜像使用）
- **纯编解码函数**（签名与错误边界严格对齐 Python）：
  - `pub const fn combine_rpm(high: u8, low: u8) -> u16 { ((high as u16) << 8) | (low as u16) }`
  - `pub fn duty_percent_to_raw(duty: u8) -> Result<u8, EcBusError>`（`duty <= 100` → `duty * 2`）
  - `pub const fn duty_raw_to_percent(raw: u8) -> u8 { raw / 2 }`
  - `pub fn fan_curve_to_ec_plan(table: &DualFanTable) -> Result<Vec<EcWriteStep>, EcBusError>`（生成 94 个字节写入步骤，CPU/GPU 每档交错 Up/Down/Duty，`Down[0]` 不写，`EC_UP[15] = 0xFF`）
  - `pub fn decode_fan_curve_from_ec(regs: &BTreeMap<u16, u8>) -> DualFanTable`（逆移位还原，缺省按 `0` 处理）
  - `pub fn build_singlezone_enable(raw: u8, enabled: bool, brightness: u8) -> Result<u8, EcBusError>`
  - `pub fn rgb_to_singlezone_levels(rgb: RgbColor) -> (u8, u8, u8)`（R/5, G/6, B/6，clamp `1..=50`）
  - `pub const fn mode_to_0751_base(mode: PerfMode) -> u8`、`pub const fn preset_to_reset_code(mode: PresetMode) -> u8`

### 2.4 `src/ec_bus.rs`（全局锁 + `>=10ms` 节流 + RAII `SafeHandle`）

- **全局同步原语（进程内所有总线共享）**：
  ```rust
  use parking_lot::Mutex;
  use std::time::{Duration, Instant};

  static GLOBAL_EC_LOCK: Mutex<Option<Instant>> = Mutex::new(None);
  ```
  - 提供 `fn with_ec_slot<T>(min_interval: Duration, f: impl FnOnce() -> T) -> T`：
    - 拿 `GLOBAL_EC_LOCK`；
    - 若 `let Some(last) = *guard` 且 `elapsed < min_interval`，`std::thread::sleep(min_interval - elapsed)`；
    - 执行 `f()`（用 `scopeguard`/析构或显式尾语句更新 `*guard = Some(Instant::now())` 并 `sleep(min_interval)`，保证即使 `f()` 报错或 panic 也不破坏节流间隔）。
  - 注意：`read_block` 必须持同一把锁逐字节读取，避免其它线程插队破坏风扇曲线/RPM 高低字节原子性。
- **抽象 Trait**：
  ```rust
  pub trait EcBus: Send + Sync {
      fn mode_name(&self) -> &'static str;
      fn is_mock(&self) -> bool { false }
      fn driver_ok(&self) -> bool;
      fn write_capable(&self) -> bool;
      fn open_error(&self) -> Option<&str> { None }
      fn read_byte(&self, addr: u16) -> Result<u8, EcBusError>;
      fn read_block(&self, addrs: &[u16]) -> Result<BTreeMap<u16, u8>, EcBusError>;
      fn write_byte(&self, addr: u16, value: u8) -> Result<u8, EcBusError>;
  }
  ```
- **`AcpiEcBus`（仅 `#[cfg(windows)]` 实现真实 Win32）**：
  - 内部封装 `struct OwnedDriverHandle(HANDLE)`，`impl Drop` 调 `CloseHandle`（`// SAFETY:` 句柄有效且非 `INVALID_HANDLE_VALUE` 时仅关闭一次）。
  - 字段：`handle: Mutex<Option<OwnedDriverHandle>>`, `allow_write: bool`, `min_interval: Duration`, `open_error: Mutex<Option<String>>`。
  - **打开权限**：按实机验证必须用 `GENERIC_READ | GENERIC_WRITE` 打开 `\\.\ACPIDriver`（`FILE_SHARE_READ | FILE_SHARE_WRITE`, `OPEN_EXISTING`）。
  - **`read_byte`**：`#[repr(C)] let in_buf: [i32; 1] = [addr as i32];`、`let mut out_buf: [i32; 1] = [0];` 调 `DeviceIoControl(..., IOCTL_EC_READ, ...)`，返回 `(out_buf[0] & 0xFF) as u8`。
  - **`write_byte` 纵深防御**：
    1. `!self.allow_write` → 在拿锁及任何 IOCTL 之前直接 `Err(EcBusError::WriteDisabled)`；
    2. `!is_writable_register(addr)` → 直接 `Err(EcBusError::RegisterNotAllowed { addr })`；
    3. 拿全局锁后传 `[addr as i32, value as i32]` 调 `IOCTL_EC_WRITE`。
  - **安全注解**：所有 `unsafe` 仅出现在 `open`、`read_ioctl`、`write_ioctl`、`Drop::drop` 这 4 个极小函数内，逐个写明 `// SAFETY:` 缓冲区大小、对齐、生命周期与句柄有效性不变量。
  - **断线重连**：提供 `pub fn try_reopen(&self) -> bool`，仅在 UI 诊断/重连动作时调用。
- **`MockEcBus`（默认可用，无驱环境与全量单测专用）**：
  - 初始镜像与阶段 A `MockEcBus._default_mirror()` 逐字节一致（`ProjectID=0x19`、CPU Fan `0x08FA=2298`、GPU Fan `0x0941=2369`、`0x078C=0x62`、官方 Gaming 曲线铺入 `0x0F00..0x0F5F`）。
  - 记录 `write_log: Vec<(u16, u8)>`，模拟 `0x0F5F -> 0x0F5D(0xFD) -> 0x0F5E(0xC9)` 默认表刷新状态机。
  - 支持 `enforce_whitelist: bool`、`allow_write: bool`、`min_interval: Duration`（单测可传 `Duration::ZERO` 加速，另写独立节流测试校验默认 `>=10ms`），以及 `set_register(addr, val)` 夹具预置。
  - 测试中可注入自定义 `Clock/Sleeper` trait 验证全局锁与跨实例节流。

### 2.5 `src/nvml.rs`（基于 `nvml-wrapper 0.13.0` 的可恢复只读封装）

- 定义统一报告 struct：
  ```rust
  #[derive(Debug, Clone, Default, Serialize)]
  pub struct NvmlReport {
      pub available: bool,
      pub error: Option<String>,
      pub name: Option<String>,
      pub temperature_c: Option<u32>,
      pub power_w: Option<f64>,
      pub power_mw: Option<u32>,
      pub utilization_gpu_pct: Option<u32>,
      pub utilization_memory_pct: Option<u32>,
      pub memory_used_mb: Option<f64>,
      pub memory_total_mb: Option<f64>,
      pub memory_free_mb: Option<f64>,
      pub core_clock_mhz: Option<u32>,
  }
  ```
- 定义 `pub trait GpuTelemetrySource: Send + Sync { fn read(&self) -> NvmlReport; fn device_name(&self) -> Option<String>; }`，便于单测注入假 NVML（含模拟 D3Cold 连续失败后恢复）。
- **`NvmlReader`**：
  - 内部持 `Mutex<NvmlState>`（`nvml: Option<Nvml>`, `device_index: u32`, `name: Option<String>`, `last_error: Option<String>`）；初始化失败不 panic，只记录 `last_error` 并降级。
  - 选择 GPU 优先级：显式 `device_index` → 名称含 `"RTX 4060"` → 名称含 `"NVIDIA"` → 索引 `0`。
  - **关键自恢复**：`read()` 每次均尝试重新获取指标（`temperature(Gpu)`, `power_usage()`, `utilization_rates()`, `memory_info()`, `clock_info(Graphics)`）；若此前 `nvml` 根本未初始化成功，按节流周期（如每 15s）尝试惰性重连一次。成功时 `last_error = None`、`available = true`。
  - 舍入口径与 Python 一致：`power_w = (mw as f64 / 1000.0 * 100.0).round() / 100.0`、`memory_*_mb = (bytes as f64 / 1048576.0 * 10.0).round() / 10.0`。

### 2.6 `src/sys.rs`（Windows 原生系统遥测与冲突进程检测）

- 常量：`pub const OEM_CONFLICT_PROCESS_NAMES: &[&str] = &["GCUService.exe", "GamingCenter3_Cross.exe", "GCUBridge.exe"];`
- Struct：`MemoryInfo`, `PowerStatus`, `BatteryStatus`。
- Trait：`pub trait ProcessLister: Send + Sync { fn list_process_names(&self) -> Result<Vec<String>, String>; }`（单测可注入 mock 进程列表）。
- **`SystemReader`**：
  - `cpu_usage(&self) -> f32`：优先 Win32 `GetSystemTimes` 差分计算（首次调用返回 `0.0`，`total = d_kernel + d_user`，`100 * (1 - d_idle / total)`，与阶段 A 口径完全一致）；非 Windows 或失败可退回 `sysinfo 0.40.5`。
  - `logical_cpus(&self) -> usize`：`std::thread::available_parallelism()`。
  - `memory_info(&self) -> MemoryInfo`：`GlobalMemoryStatusEx`。
  - `power_status(&self) -> PowerStatus` / `battery_status(&self, ec_percent: Option<u8>) -> BatteryStatus`：`GetSystemPowerStatus`（优先采用 `ec:0x04AB` 0..=100 电量，否则回退 Windows 电量）。
  - `detect_conflicts(&self) -> Result<Vec<String>, String>`：`CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)` + `Process32FirstW/NextW`（RAII `OwnedHandle` 关闭快照句柄），大小写无关比对返回命中的标准进程名列表。
  - **额外注意**：`ConflictCheckFailed` 时 `Guard` 必须 fail-closed（拒绝写入），严禁吞掉错误当成“无冲突”。

### 2.7 `src/telemetry.rs`（遥测与完整状态快照）

- 固定读取地址集合：`TELEMETRY_ADDRS`（22 个字节，单次 `read_block` 保证原子性）、`STATE_ADDRS`（去重后含默认 PL 表与 `0x0F00..=0x0F5F` 全部 96 字节）。
- 公开解码函数：
  - `pub fn decode_mode(raw_0751: u8, raw_0726: u8) -> Option<PerfMode>`（先查 `raw_0726 & 0x80` → `Custom`，再剔除 Bit6 强冷后映射 `0xA0`/`0x10`/`0x00`；其余返回 `None` 展示 `"unknown"`）
  - `pub fn decode_battery_mode(raw: u8) -> Option<BatteryMode>`（`raw & 0x30`：`0x00`/`0x10`/`0x20`）
  - `pub fn decode_keyboard(raw: u8) -> KeyboardState`（显式附 `protocol_status: Unverified`, `write_blocked: true`）
- 公开快照 struct（全部 `#[derive(Debug, Clone, Serialize)]`，字段名与阶段 A `/api/telemetry`、`/api/state` 高度对齐，方便差分比对）：
  - `TelemetrySnapshot`：`timestamp`, `bus_mode`, `cpu_temp_candidate`, `cpu_temp_verified: false`, `cpu_usage`, `cpu_logical_cores`, `gpu_temp`, `gpu_temp_verified`, `gpu_temp_source`, `nvml: NvmlReport`, `cpu_fan_rpm`, `gpu_fan_rpm`, `memory: MemoryInfo`, `battery: BatteryStatus`, `battery_ec_temp_c`
  - `DeviceState`：`project_id`, `mode`, `mode_register_0x0751`, `custom_mode_flag_0x0726`, `fan_boost`, `power_limits`, `default_power_limits`, `official_power_limit_reference`, `battery_mode`, `battery_register_0x07A6`, `keyboard`, `ramfan1p5`, `myfancci_mode_index_0x07AB`, `fan_table: DualFanTable`, `default_fan_tables`, `protocol_verification`
- `pub struct TelemetryService`: 持 `Arc<dyn EcBus>`, `Option<Arc<dyn GpuTelemetrySource>>`, `Arc<SystemReader>`；提供 `get_telemetry(&self) -> CoreResult<TelemetrySnapshot>`、`get_state(&self) -> CoreResult<DeviceState>`、`get_health(&self, guard: &SafetyGuard) -> HealthSnapshot`。

### 2.8 `src/guard.rs`（四重门禁 + 曲线/PL 校验 + JSONL 审计）

- 常量：`pub const UNLOCK_CONFIRMATION: &str = "UNLOCK_EC_WRITE";`
- 独立纯校验函数（与阶段 A `guard.py` 与阶段 B `fan_curve.js` 完全同步）：
  - `pub fn validate_power_limits(pl1: u8, pl2: u8, pl4: u8) -> CoreResult<PowerLimits>`（`15 <= pl1 <= pl2 <= pl4 <= 100`，`pl1 <= 90`，`pl2 <= 90`）
  - `pub fn validate_fan_curve(points: &[FanPoint], label: &str) -> CoreResult<FanCurve>`：
    1. 长度必为 16，`duty <= 100`；
    2. `points[0].up_t == 0`；
    3. 必须存在首个 `up_t == 255`（记为 `active >= 1`），后续槽位 `up_t == 255 && down_t == 255`，且全 16 档 `duty` 非递减；
    4. `points[active - 1].down_t == 255`；
    5. 有效档内 `up_t`/`down_t`/`duty` 非递减；`duty > 0` 时要求 `down_t >= up_t`；
    6. 凡 `up_t >= 85` 或 `i == active - 1` 必须 `duty >= 75`。
- **`AuditEntry` struct**：
  `timestamp`, `action`, `register: Option<String>`, `addr: Option<u16>`, `value: Option<u8>`, `before: Option<u8>`, `after: Option<u8>`, `status: AuditStatus (Ok|Denied|Error)`, `reason: Option<String>`, `code: Option<String>`。
- **`SafetyGuard`**：
  - 持 `bus: Arc<dyn EcBus>`, `read_only: Mutex<bool>`, `conflict_detector: Arc<dyn Fn() -> Result<Vec<String>, String> + Send + Sync>`, `audit_path: PathBuf`, `audit_lock: Mutex<()>`.
  - 方法：
    - `pub fn new(...) -> Self`（`read_only` 默认强制 `true`）
    - `pub fn is_read_only(&self) -> bool`
    - `pub fn set_read_only(&self, read_only: bool, confirm: Option<&str>) -> CoreResult<bool>`（严格校验口令 + `bus.write_capable()`）
    - `pub fn check_write_allowed(&self, addr: u16, action: &str) -> CoreResult<()>`（四重门禁顺序不可变）
    - `pub fn write_byte(&self, addr: u16, value: u8, action: &str, verify: bool) -> CoreResult<u8>`（记录 before/after，写失败或回读不一致均落审计并返回强类型 `GuardError`）
    - `pub fn read_audit(&self, limit: usize) -> CoreResult<Vec<AuditEntry>>`（`1..=500`，坏行跳过）
    - `pub fn safe_read(&self, addr: u16) -> Option<u8>`（供审计 before/after 读取）

### 2.9 `src/controller.rs`（事务级硬件控制器）

- 持 `bus: Arc<dyn EcBus>`, `guard: Arc<SafetyGuard>`, `tx_lock: Mutex<()>`, `poll_interval: Duration`（默认 `500ms`，单测可设为 `Duration::ZERO`）。
- 对外控制方法（均在 `tx_lock` 内串行执行，避免 UI 并发点按交错写寄存器）：
  1. `pub fn set_performance_mode(&self, mode: PerfMode, pls: Option<PowerLimits>) -> CoreResult<ModeResult>`（`Custom` 缺 PL 直接报错；顺序 `0x0751 → 0x0726 → PL1/PL2/PL4`；末尾事务级回读校验）
  2. `pub fn set_fan_boost(&self, enabled: bool) -> CoreResult<FanBoostResult>`（读改写 `0x0751` Bit6）
  3. `pub fn set_fan_curve(&self, cpu: &[FanPoint], gpu: &[FanPoint], enable: bool) -> CoreResult<FanCurveResult>`（双表校验 → 清 `0x07C6` Bit2 → 写 94 字节 → 读 `0x0F00/0x0F01` 判定置 Bit2 → 整表回读）
  4. `pub fn reset_fan_curve_default(&self, mode: PresetMode) -> CoreResult<ResetCurveResult>`（三步魔法 `verify=false` → 轮询 `10 × 500ms` → 整表回读；超时报 `FanTableTimeout(504)`）
  5. `pub fn set_battery_mode(&self, mode: BatteryMode) -> CoreResult<BatteryModeResult>`（读改写 `0x07A6` Bit4/Bit5）
  6. `pub fn set_keyboard_backlight(&self, enabled: bool, brightness: u8, rgb: RgbColor) -> CoreResult<KeyboardResult>`（先完成参数校验和 `build_singlezone_enable` 构造，然后经 `guard.write_byte(0x078C, ...)` 被拦截为 `ReadOnlyLocked` 或 `UnverifiedProtocol`）
- **异常退出安全保护（供 `app-ui` 退出钩子调用）**：
  - `pub fn try_safe_shutdown(&self)`：若当前处于已解锁可写态且无 OEM 冲突，仅记录审计并重新加锁 `guard.set_read_only(true, None)`；**不在崩溃/退出路径盲写 EC**，除非后续阶段明确启用“退出自动关闭强冷/切回默认模式”用户偏好。

### 2.10 `src/hotkey.rs`（WMI `AcpiTest_EventULong` 热键订阅）

- 枚举定义：
  ```rust
  #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
  pub enum HotkeyEvent {
      FanModeSwitch,           // 0xB0
      FanBoostUpdate,          // 0xA7
      KeyboardLedLevel(u8),    // 0x3B..=0x3F -> 0..=4
      WinKeyLock(bool),        // 0x40=true, 0x41=false
      FnLockChange,            // 0xB8
      Unknown(u32),
  }
  ```
- 提供 `pub fn decode_scancode(code: u32) -> HotkeyEvent`。
- **线程隔离实现**：
  - COM 与 WMI 事件订阅**必须运行在独立 `std::thread`**（命名为 `"mr-hotkey-wmi"`），绝不能在 GPUI 主线程调用 `COMLibrary::new()`（避免 MTA/STA 模式冲突导致 GPUI 崩溃或拖盘卡死）。
  - 线程内连接 `root\WMI`，通过 `wmi 0.18.4` `filtered_notification` / `notification` 订阅 `AcpiTest_EventULong`；读取 `ULong` 字段后通过 `std::sync::mpsc::Sender<HotkeyEvent>` 发给 `app-ui`。
  - 收到 `AtomicBool` 停止信号时退出循环（订阅带超时或优雅 drop）；若本机 WMI 暂不可用/断开，**优雅降级**（通过回调/事件汇报 `HotkeyUnavailable`，按 `2s → 5s → 15s` 退避重试，绝不阻塞主 UI）。
  - **关键原则**：热键监听器本身**只做事件通知与触发 UI 立即刷新状态**，绝不自动替硬件写入寄存器（避免与 BIOS/EC 自身的热键行为叠加竞态）。

---

## 3. `crates/app-ui` 逐文件精确设计

### 3.1 `src/main.rs`（入口、CLI 参数与单实例保护）

- 启动参数（手工轻量解析，免引入 `clap`）：
  - `--allow-write`：仅在此标志存在时以可写模式初始化 `AcpiEcBus`；否则硬只读。
  - `--mock`：使用 `MockEcBus` 启动（用于无驱动开发与界面验收）。
  - `--audit-path <path>`：覆盖默认审计 JSONL 路径。
  - `--minimized`：开机自启时直接隐藏到托盘。
- 初始化顺序：
  1. `env_logger::init()`；
  2. 可选 Windows 命名互斥体单实例检测（避免开两个控制台抢写 EC）；
  3. 构建 `Arc<dyn EcBus>`、`Arc<SafetyGuard>`、`Arc<HardwareController>`、`Arc<TelemetryService>`；
  4. 安装 panic hook 与控制台关闭信号，确保退出前执行 `try_safe_shutdown()`；
  5. 启动 `gpui_platform` + `gpui_component::init(cx)`，注册主题 `theme.rs`，打开主窗口（默认 `1180×760`，最小 `900×600`，`title: "GM5HG0A Control"`）；
  6. 启动后台 `worker.rs` 遥测线程、`hotkey.rs` 订阅线程与主线程 `tray.rs` 系统托盘。

### 3.2 `src/theme.rs`（与阶段 B `styles.css` / `DESIGN.md` 精确对齐）

| Token | 暗色（默认） | 浅色 |
| :--- | :--- | :--- |
| `bg` | `#09090B` | `#F8F9FA` |
| `surface` | `#0C0C0F` | `#FFFFFF` |
| `card` | `#111114` | `#FFFFFF` |
| `border` | `#27272A` | `#E4E4E7` |
| `fg` | `#FAFAFA` | `#09090B` |
| `fg_muted` | `#A1A1AA` | `#52525B` |
| `accent` | `#38BDF8` | `#0284C7` |
| `success` | `#10B981` | `#059669` |
| `warning` | `#F59E0B` | `#D97706` |
| `danger` | `#EF4444` | `#DC2626` |

- 同步配置 `gpui-component` 的 `ThemeMode::Dark / Light` 与字体（中文回退 `"Microsoft YaHei UI"`，数字等宽 `Cascadia Mono` / `Consolas` + `tabular-nums`）。
- 主题偏好持久化到 `%APPDATA%\mechrevo-control\ui.json`（只存 `theme`, `minimize_to_tray`, `last_tab`）。

### 3.3 `src/state.rs`（UI 状态模型与草稿防覆盖）

- `pub enum NavTab { Overview, Performance, FanCurve, BatteryKeyboard, Diagnostics }`
- `pub struct AppStore`：
  - 连接与基础：`loading: bool`, `offline_error: Option<String>`, `last_updated: Option<Instant>`, `health: Option<HealthSnapshot>`, `telemetry: Option<TelemetrySnapshot>`, `state: Option<DeviceState>`, `audit: Vec<AuditEntry>`, `audit_filter: AuditFilter`；
  - 曲线历史：`history`（`VecDeque` 容量 60：`cpu_usage`, `gpu_temp`, `gpu_power`, `cpu_fan`, `gpu_fan`）；
  - **表单草稿保护**：`draft_pl: Option<PowerLimits>`（仅首次或用户点重置时初始化）、`draft_fan: FanDraftState`（`side`, `ref_mode`, `cpu`, `gpu`, `enable`, `dirty`）；轮询刷新 `state` 时绝不覆盖 `dirty` 草稿；
  - 交互状态：`busy_actions: HashSet<&'static str>`（防双击）、`toasts: Vec<ToastItem>`、`hotkey_status: HotkeyStatus`、`last_hotkey: Option<HotkeyEvent>`。

### 3.4 `src/worker.rs`（后台硬件线程与 GPUI 异步刷新）

- **单后台硬件线程 `"mr-hw-worker"`**，接收命令枚举：
  ```rust
  pub enum WorkerCmd {
      RefreshNow { include_state: bool, include_audit: bool },
      SetPollingInterval(Duration), // 前台 1500ms / 隐藏到托盘 5000ms
      SetWriteLock { read_only: bool, confirm: Option<String> },
      SetMode { mode: PerfMode, pls: Option<PowerLimits> },
      SetFanBoost(bool),
      SetFanCurve { cpu: FanCurve, gpu: FanCurve, enable: bool },
      ResetFanCurve(PresetMode),
      SetBatteryMode(BatteryMode),
      AuditReload(usize),
      Shutdown,
  }
  ```
- 回推事件枚举 `WorkerEvent`（经 `mpsc` 或 `async_channel` 推给 GPUI `cx.spawn` 异步消费并 `cx.notify()`）：
  - `TelemetryUpdated(TelemetrySnapshot)`
  - `StateUpdated(DeviceState)`
  - `HealthUpdated(HealthSnapshot)`
  - `AuditUpdated(Vec<AuditEntry>)`
  - `CommandFinished { action: &'static str, result: CoreResult<CommandOutcome> }`
- **背压与响应性**：
  - 所有 EC 读/写/NVML 轮询都在 `"mr-hw-worker"` 串行完成，**GPUI 主线程永不触碰 EC 锁或 `sleep`**；
  - 若写入命令到达时正在等轮询间隔，用 `recv_timeout` 立即唤醒处理控制命令，保证 UI 操作低延迟；
  - 窗口隐藏到托盘时自动把遥测周期拉长至 `5000ms`（仅保留轻量托盘 tooltip 更新与告警检测）。

### 3.5 `src/tray.rs`（`tray-icon 0.28.0` 系统托盘驻留）

- 图标资源：在 `crates/app-ui/assets/icon.ico`（或运行时从高对比度实底 RGBA 图标生成 `Icon`）加载，适配暗黑/浅色任务栏。
- 右键菜单项：
  - `显示主窗口`
  - 分隔线
  - `性能模式` 子菜单：`安静 (Office)` / `均衡 (Gaming)` / `狂暴 (Turbo)`（只读态灰显禁用）
  - `一键强冷`（复选状态实时同步 `state.fan_boost`）
  - `重新锁定只读`（仅在已解锁态启用）
  - 分隔线
  - `退出程序`（真正终止进程并调用 `Shutdown` + `try_safe_shutdown()`）
- 窗口关闭行为：默认拦截关闭事件 → `hide()` 到托盘并降频轮询（可在诊断/设置中关闭“关闭时最小化到托盘”）。
- 托盘事件接入：在主线程定时器/GPUI tick 中 `TrayIconEvent::receiver().try_recv()` 与 `MenuEvent::receiver().try_recv()` 非阻塞消费（避免阻塞 Win32/GPUI 消息循环）。
- Tooltip 动态更新：`GM5HG0A | CPU 45°C? · GPU 52°C | 2298/2369 RPM`。

### 3.6 视图与组件映射（`views/` & `components/`）

| 模块 | 职责与核心内容 | `gpui-component 1.1.0` / GPUI 映射 |
| :--- | :--- | :--- |
| `app.rs` | 根壳层：`220px` 固定侧栏 + `56px` 顶栏 + 优先级横幅 + 内容区 + 右下角 Toast 堆叠 + 写入锁弹窗 | `h_flex`/`v_flex`, `Sidebar`/`List`, `Button`, `Badge`, `Dialog`/`Modal` |
| `components/banner.rs` | 按优先级显示顶部状态条：驱动异常/非 GM5HG0A > OEM 冲突进程 > 硬只读/软锁提示 | 自定义语义色容器 + `Icon` + 操作 `Button` |
| `components/sparkline.rs` | 60 点轻量折线图（GPU 温度/功耗、CPU 占用、双风扇 RPM） | GPUI `canvas` / `PathBuilder`（零第三方图表重依赖） |
| `components/fan_curve_canvas.rs` | 16 档交互式曲线编辑器：网格、**红色 `≥85°C && <75%` 禁区矩形（`y = duty_to_y(75)` 到底部 `duty_to_y(0)`，注意 SVG/屏幕 Y 轴向下！）**、官方参考虚线、当前温度竖线、鼠标拖拽吸附整数与单调约束 | GPUI `canvas` + `on_mouse_down/move/up` + `paint_path`/`paint_quad` |
| `components/write_lock_dialog.rs` | 原生模态弹窗：硬只读时展示 `--allow-write` 启动命令；可写软锁时提供 `UNLOCK_EC_WRITE` 输入框确认 | `Modal` / `Input` / `Button` |
| `views/overview.rs` | 4 张 KPI 卡（CPU 含 `UNVERIFIED` 温度徽标、GPU 含 D3Cold 休眠降级态、双风扇、电源与内存）+ 快捷模式与强冷条 | `v_flex`/`h_flex` 响应式网格 + `Progress` + `Badge` |
| `views/performance.rs` | 4 档模式卡片 + Custom PL1/PL2/PL4 滑块与数字联动（实时校验 `15 <= pl1 <= pl2 <= pl4 <= 100`） | `Slider` + `NumberInput` + `Button` |
| `views/fan_curve.rs` | CPU/GPU 切换、参考表下拉、`RamFan1p5` 开关、`FanCurveCanvas`、实时错误条、16 档紧凑表格、写入/放弃/恢复默认按钮 | `Tabs` + `Select` + `Checkbox` + `Table` |
| `views/battery_keyboard.rs` | 电池三档单选卡（High/Middle/Low + `0x07A6` 十六进制）；单区键盘只读回显与 `UNVERIFIED` 锁定禁用区 | `Radio`/卡片组 + `Badge` + 禁用预览区 |
| `views/diagnostics.rs` | 健康与协议矩阵（`VERIFIED / UNVERIFIED / INFERRED_STATIC_ONLY`）、写入锁管理、热键监听状态、可筛选审计日志表 | `Table` + `Tabs`/筛选按钮 + `Tag`/`Badge` |

---

## 4. 差分验证与验收测试方案（`rust-migration`）

1. **共享黄金夹具差分测试（零实机写入）**：
   - 后续从 Python `prototype/hw/` 导出 `fixtures/protocol_parity.json`，覆盖：
     - `DEFAULT_FAN_TABLES.{office,gaming,turbo}` 及对应的 94 字节 `fan_curve_to_ec_plan` 输出；
     - `decode_fan_curve_from_ec` 逆解码往返一致；
     - `validate_fan_curve` 合法/非法边界用例（非 16 档、第 0 档非 0、尾部非 255、非单调、`duty>0 && down_t<up_t`、`>=85°C && duty<75`、最高有效档 `<75`）；
     - `combine_rpm`（含 GPU 非连续地址 `0x046C`/`0x046B`）；
     - `decode_mode`（含强冷组合字节 `0xE0/0x50/0x40` 与 `0x0726` Bit7）、`decode_battery_mode`、`decode_keyboard`、`build_singlezone_enable`、`rgb_to_singlezone_levels`；
     - 四重门禁错误码顺序（只读优先于未验证、未验证优先于白名单、白名单优先于 ProjectID、ProjectID 优先于 OEM 冲突）。
2. **`hw-core` 单测清单**：
   - `registers` 编码/移位/白名单互斥断言；
   - `ec_bus` 全局互斥锁与 `>=10ms` 节流计时、`AcpiEcBus(allow_write=false)` ioctl 前拦截编译/行为测试、`MockEcBus` 刷新状态机测试；
   - `guard` 硬只读拒绝解锁（`BusReadOnly`）、错口令（`ConfirmationRequired`）、未验证拦截（`UnverifiedProtocol`）、OEM 冲突与检测失败 fail-closed、回读不一致审计；
   - `controller` 性能模式写入顺序、强冷保留模式位、曲线写表 `0x07C6` 包裹、默认表刷新超时 `FanTableTimeout`；
   - `nvml` D3Cold 连续失败后自恢复；
   - `hotkey` ScanCode 解码表覆盖。
3. **实机只读验收（严禁自动写入）**：
   - 运行 `cargo run --release`（不带 `--allow-write`）：确认默认硬只读、ProjectID=`0x19`、双风扇 RPM 与任务管理器/Python 原型一致、NVML 温度功耗正常、所有写入按钮被正确锁定且尝试解锁提示需 `--allow-write`。
4. **性能与资源验收基准**（对比 Python 原型与原厂 `GCUService`）：
   - 空闲常驻内存（目标 `< 40 MB`，远低于 Electron/浏览器原型）；
   - 前台轮询 CPU 占用（目标 `< 1%`），隐藏托盘降频后 `< 0.3%`；
   - 单次写命令 UI 响应延迟（不卡帧）与发布包单文件体积（`+crt-static` 无 VC++ 依赖即可在干净 Win11 运行）。

---

## 5. 阶段 C 并行开发分工矩阵（零文件冲突）

待阶段 B 完成并固化 `DESIGN.md` 后，按以下无冲突边界由 2~3 名成员并行推进：

| 任务包 | 负责范围（严格文件边界） | 前置依赖 | 建议成员分配 | 验收命令 |
| :--- | :--- | :--- | :--- | :--- |
| **WP-C0：Workspace 骨架与夹具** | 根 `Cargo.toml`、`crates/hw-core/Cargo.toml`、`crates/app-ui/Cargo.toml`、空模块桩、`fixtures/protocol_parity.json` | 阶段 B 定稿 | Master / 任一成员先行提交（10 分钟） | `cargo check --workspace` |
| **WP-C1：`hw-core` 底层与安全** | `crates/hw-core/src/{lib,error,registers,ec_bus,guard,controller}.rs` + 对应单测 | WP-C0 | **DSH**（熟悉阶段 A 全部细节） | `cargo test -p hw-core --lib` |
| **WP-C2：`hw-core` 遥测与热键** | `crates/hw-core/src/{nvml,sys,telemetry,hotkey}.rs` + 对应单测 | WP-C0（引用 `error`/`registers`/`ec_bus` trait） | **Qoder CLI** 或 **Antigravity** | `cargo test -p hw-core` |
| **WP-C3：`app-ui` 外壳、状态与 5 大视图** | `crates/app-ui/src/**`（先基于 `MockEcBus` 联调打磨，再切真实总线） | WP-C0 + `DESIGN.md` | **Antigravity**（主导 GPUI 界面与交互体验） | `cargo check -p app-ui` & `--mock` 预览验收 |
| **WP-C4：联调集成、托盘与静态发布** | 接通真实 `AcpiEcBus`（只读）、WMI 热键联调、托盘退出验证、`release` 静态包与资源测量 | WP-C1 + WP-C2 + WP-C3 | 全员交叉 Review + Master 统一验收 | `cargo test --workspace && cargo build --release` |

> 说明：WP-C1/C2 在 WP-C0 锁定 `error.rs` / `registers.rs` / `ec_bus.rs` 公开 trait 后即可**完全并行**；WP-C3 可先在 `MockEcBus` 模式下与 C1/C2 并行把 GPUI 5 大视图全部打磨完毕，大幅缩短总周期。

---

## 6. 关键风险与缓解措施

| 风险点 | 影响 | 缓解措施 |
| :--- | :--- | :--- |
| `gpui 0.3.0` / `gpui-component 1.1.0` 具体 API 差异（组件导出名/事件签名） | WP-C3 首次编译报错 | WP-C0 阶段先跑通最小 `gpui-component` 窗口骨架并查源码签名，再批量写 5 大视图；禁止盲写不存在的组件方法 |
| `windows 0.62` feature 缺失（如 `Toolhelp32`、`COM`、`GetSystemTimes`） | 编译找不到符号 | 在 WP-C0 一次性补齐 `Win32_System_Diagnostics_ToolHelp`、`Win32_System_Threading`、`Win32_System_Com` 并验证 |
| `wmi 0.18.4` COM 初始化与 GPUI 线程模型冲突 | 启动 panic 或消息泵卡死 | WMI 订阅强隔离到独立 `std::thread`，通过 `mpsc` 向主线程发 `HotkeyEvent`；失败自动优雅降级 |
| `tray-icon 0.28.0` 与 GPUI Win32 消息循环共存 | 托盘点击无响应或退出卡死 | 主线程非阻塞轮询 `TrayIconEvent`/`MenuEvent` receiver；WP-C4 专门实机验证最小化/唤醒/强冷勾选/退出 |
| `+crt-static` 与 `nvml-wrapper` / 系统 DLL 联动 | 链接或缺失 DLL | `nvml-wrapper` 运行时动态加载 `nvml.dll`（与静态 CRT 无冲突），无 NVIDIA 驱动时自动降级 `available=false` |
| `FanCurveCanvas` Y 轴坐标反向导致高温禁区画反 | 安全区被误涂红、危险区未警示 | 明确使用屏幕坐标 `y_top = duty_to_y(75)`、`height = duty_to_y(0) - duty_to_y(75)`，并在单测中对坐标映射函数加断言 |
| `0x0F5D..0x0F5F` 复用与异常退出温控丢失 | 误判状态或曲线残留 | 保持与阶段 A 一致的魔法 `verify=false` + 轮询退出机制；退出钩子仅重锁只读不盲写 EC，且保留一键恢复官方默认表入口 |
| 与原厂 `GCUService.exe` / Python 原型并发抢写 | EC 状态错乱 | 保持四重门禁 OEM 冲突检测（fail-closed）+ Windows 命名互斥体单实例 + 阶段 C 验收前 Python 与 Rust 不同时带 `--allow-write` |
