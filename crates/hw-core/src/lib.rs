//! MECHREVO Yilong15Pro (GM5HG0A) 硬件核心控制库（零 UI 依赖）。
//!
//! 所有 EC 写入必须经由 [`SafetyGuard`] 与 [`HardwareController`] 执行，
//! 严禁在未获护栏授权的情况下直接调用底层总线写入。

pub mod controller;
pub mod ec_bus;
pub mod error;
pub mod guard;
pub mod hotkey;
pub mod nvml;
pub mod registers;
pub mod sys;
pub mod telemetry;

pub use controller::{
    BatteryModeResult, FanBoostResult, FanCurveResult, HardwareController, KeyboardResult,
    ModeResult, ResetCurveResult,
};
pub use ec_bus::{AcpiEcBus, EcBus, MockEcBus};
pub use error::{CoreResult, EcBusError, ErrorCode, GuardError};
pub use guard::{
    AuditEntry, AuditStatus, SafetyGuard, UNLOCK_CONFIRMATION, validate_fan_curve,
    validate_power_limits,
};
pub use hotkey::{HotkeyEvent, HotkeyListener, HotkeyStatus, decode_scancode};
pub use nvml::{GpuTelemetrySource, NvmlReader, NvmlReport};
pub use registers::{
    BatteryMode, DualFanTable, EcWriteStep, FanCurve, FanPoint, PerfMode, PowerLimits, PresetMode,
    ProtocolStatus, RgbColor, combine_le_u16, decode_sbs_temp_c,
};
pub use sys::{
    BatteryDeepInfo, BatteryStatus, DiskTelemetry, MemoryInfo, OEM_CONFLICT_PROCESS_NAMES,
    PowerStatus, SystemHardwareInfo, SystemReader,
};
pub use telemetry::{
    DeviceState, HealthSnapshot, KeyboardState, ProtocolVerification, TelemetryService,
    TelemetrySnapshot,
};
