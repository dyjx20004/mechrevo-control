//! 四重写入门禁、功耗墙/风扇曲线安全校验、只读锁与 JSONL 审计日志。

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::ec_bus::EcBus;
use crate::error::{CoreResult, ErrorCode, GuardError};
use crate::registers::{
    ADDR_PROJECT_ID, FAN_HIGH_TEMP_C, FAN_HIGH_TEMP_MIN_DUTY, FAN_TABLE_SLOTS, FAN_UNUSED_TEMP,
    FanCurve, FanPoint, PL1_MAX_W, PL2_MAX_W, PL4_MAX_W, PL_MIN_W, PROJECT_ID_GM5HG0A,
    PowerLimits, is_unverified_write_register, is_writable_register,
};
use crate::telemetry::now_iso_utc;

pub const UNLOCK_CONFIRMATION: &str = "UNLOCK_EC_WRITE";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuditStatus {
    Ok,
    Denied,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub timestamp: String,
    pub action: String,
    pub register: Option<String>,
    pub addr: Option<u16>,
    pub value: Option<u8>,
    pub before: Option<u8>,
    pub after: Option<u8>,
    pub status: AuditStatus,
    pub reason: Option<String>,
    pub code: Option<String>,
}

/// 校验功耗墙：15 <= pl1 <= pl2 <= pl4 <= 100 且 pl1/pl2 <= 90 (W)。
pub fn validate_power_limits(pl1: u8, pl2: u8, pl4: u8) -> CoreResult<PowerLimits> {
    if pl1 < PL_MIN_W
        || pl1 > pl2
        || pl2 > pl4
        || pl4 > PL4_MAX_W
        || pl1 > PL1_MAX_W
        || pl2 > PL2_MAX_W
    {
        return Err(GuardError::new(
            ErrorCode::InvalidPowerLimits,
            "功耗墙必须满足 15 <= pl1 <= pl2 <= pl4 <= 100，且 pl1 <= 90、pl2 <= 90（W）",
            400,
        ));
    }
    Ok(PowerLimits { pl1, pl2, pl4 })
}

/// 校验 16 档 RamFan1p5 曲线（与阶段 A `guard.py` 完全一致）。
pub fn validate_fan_curve(points: &[FanPoint], label: &str) -> CoreResult<FanCurve> {
    if points.len() != FAN_TABLE_SLOTS {
        return Err(GuardError::new(
            ErrorCode::InvalidFanCurve,
            format!("{label} 曲线必须恰好 {FAN_TABLE_SLOTS} 档，实际 {}", points.len()),
            400,
        ));
    }
    for (i, p) in points.iter().enumerate() {
        if p.duty > 100 {
            return Err(GuardError::new(
                ErrorCode::InvalidFanCurve,
                format!("{label} 第 {i} 档 duty 必须在 0..=100"),
                400,
            ));
        }
    }
    if points[0].up_t != 0 {
        return Err(GuardError::new(
            ErrorCode::InvalidFanCurve,
            format!("{label} 第 0 档 up_t 必须为 0"),
            400,
        ));
    }

    let Some(first_unused) = points.iter().position(|p| p.up_t == FAN_UNUSED_TEMP) else {
        return Err(GuardError::new(
            ErrorCode::InvalidFanCurve,
            format!("{label} 曲线尾部必须使用 255 标记未用槽位"),
            400,
        ));
    };
    if first_unused < 1 {
        return Err(GuardError::new(
            ErrorCode::InvalidFanCurve,
            format!("{label} 至少需要一个有效档位"),
            400,
        ));
    }

    for i in first_unused..FAN_TABLE_SLOTS {
        if points[i].up_t != FAN_UNUSED_TEMP || points[i].down_t != FAN_UNUSED_TEMP {
            return Err(GuardError::new(
                ErrorCode::InvalidFanCurve,
                format!("{label} 第 {i} 档起为未用尾部，up_t/down_t 必须全部为 255"),
                400,
            ));
        }
        if points[i].duty < points[i - 1].duty {
            return Err(GuardError::new(
                ErrorCode::InvalidFanCurve,
                format!("{label} 曲线 duty 必须随档位单调非递减（第 {i} 档违规）"),
                400,
            ));
        }
    }

    let last_active = first_unused - 1;
    if points[last_active].down_t != FAN_UNUSED_TEMP {
        return Err(GuardError::new(
            ErrorCode::InvalidFanCurve,
            format!("{label} 最高有效档 down_t 必须为 255"),
            400,
        ));
    }

    for i in 1..first_unused {
        if points[i].up_t < points[i - 1].up_t {
            return Err(GuardError::new(
                ErrorCode::InvalidFanCurve,
                format!("{label} 曲线 up_t 必须单调非递减（第 {i} 档违规）"),
                400,
            ));
        }
        if points[i].down_t < points[i - 1].down_t {
            return Err(GuardError::new(
                ErrorCode::InvalidFanCurve,
                format!("{label} 曲线 down_t 必须单调非递减（第 {i} 档违规）"),
                400,
            ));
        }
        if points[i].duty < points[i - 1].duty {
            return Err(GuardError::new(
                ErrorCode::InvalidFanCurve,
                format!("{label} 曲线 duty 必须单调非递减（第 {i} 档违规）"),
                400,
            ));
        }
    }

    for (i, p) in points.iter().enumerate().take(first_unused) {
        if p.duty > 0 && p.down_t < p.up_t {
            return Err(GuardError::new(
                ErrorCode::InvalidFanCurve,
                format!("{label} 第 {i} 档迟滞关系不合法：duty>0 时要求 down_t >= up_t"),
                400,
            ));
        }
        if (p.up_t >= FAN_HIGH_TEMP_C || i == last_active) && p.duty < FAN_HIGH_TEMP_MIN_DUTY {
            return Err(GuardError::new(
                ErrorCode::InvalidFanCurve,
                format!(
                    "{label} 第 {i} 档触碰高温保底红线：达到 {FAN_HIGH_TEMP_C}°C 档位及最高有效温档占空比必须 >= {FAN_HIGH_TEMP_MIN_DUTY}%"
                ),
                400,
            ));
        }
    }

    Ok(std::array::from_fn(|i| FanPoint {
        id: i as u8,
        up_t: points[i].up_t,
        down_t: points[i].down_t,
        duty: points[i].duty,
    }))
}

pub type ConflictDetector = Arc<dyn Fn() -> Result<Vec<String>, String> + Send + Sync>;

pub struct SafetyGuard {
    bus: Arc<dyn EcBus>,
    read_only: Mutex<bool>,
    conflict_detector: ConflictDetector,
    audit_path: PathBuf,
    audit_lock: Mutex<()>,
}

impl SafetyGuard {
    pub fn new(
        bus: Arc<dyn EcBus>,
        read_only: bool,
        conflict_detector: ConflictDetector,
        audit_path: PathBuf,
    ) -> Self {
        if let Some(parent) = audit_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        // 即使调用方传入 read_only=false，只要底层总线不可写仍强制保持只读。
        let effective_ro = read_only || !bus.write_capable();
        Self {
            bus,
            read_only: Mutex::new(effective_ro),
            conflict_detector,
            audit_path,
            audit_lock: Mutex::new(()),
        }
    }

    pub fn audit_path(&self) -> &Path {
        &self.audit_path
    }

    pub fn is_read_only(&self) -> bool {
        *self.read_only.lock()
    }

    pub fn detect_conflicts_best_effort(&self) -> Vec<String> {
        (self.conflict_detector)().unwrap_or_default()
    }

    pub fn safe_read(&self, addr: u16) -> Option<u8> {
        self.bus.read_byte(addr).ok()
    }

    fn append_audit(&self, entry: &AuditEntry) {
        let _guard = self.audit_lock.lock();
        if let Some(parent) = self.audit_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.audit_path)
            && let Ok(line) = serde_json::to_string(entry)
        {
            let _ = writeln!(file, "{line}");
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn record_audit(
        &self,
        action: &str,
        status: AuditStatus,
        register: Option<u16>,
        value: Option<u8>,
        before: Option<u8>,
        after: Option<u8>,
        reason: Option<String>,
        code: Option<ErrorCode>,
    ) {
        let entry = AuditEntry {
            timestamp: now_iso_utc(),
            action: action.to_string(),
            register: register.map(|a| format!("0x{a:04X}")),
            addr: register,
            value,
            before,
            after,
            status,
            reason,
            code: code.map(|c| c.as_str().to_string()),
        };
        self.append_audit(&entry);
    }

    pub fn set_read_only(&self, value: bool, confirm: Option<&str>) -> CoreResult<bool> {
        let mut ro = self.read_only.lock();
        let old = *ro;
        if value {
            *ro = true;
            self.record_audit(
                "write_lock",
                AuditStatus::Ok,
                None,
                None,
                Some(u8::from(old)),
                Some(1),
                Some("只读锁已启用".to_string()),
                None,
            );
            return Ok(true);
        }
        if confirm != Some(UNLOCK_CONFIRMATION) {
            let reason = format!("解锁确认口令必须为 {UNLOCK_CONFIRMATION}");
            self.record_audit(
                "write_lock",
                AuditStatus::Denied,
                None,
                None,
                Some(u8::from(old)),
                Some(u8::from(old)),
                Some(reason.clone()),
                Some(ErrorCode::ConfirmationRequired),
            );
            return Err(GuardError::new(ErrorCode::ConfirmationRequired, reason, 400));
        }
        if !self.bus.write_capable() {
            let reason = "底层 EC 总线为硬只读；需以 --allow-write 重启程序后才可解锁".to_string();
            *ro = true;
            self.record_audit(
                "write_lock",
                AuditStatus::Denied,
                None,
                None,
                Some(u8::from(old)),
                Some(1),
                Some(reason.clone()),
                Some(ErrorCode::BusReadOnly),
            );
            return Err(GuardError::new(ErrorCode::BusReadOnly, reason, 403));
        }
        *ro = false;
        self.record_audit(
            "write_lock",
            AuditStatus::Ok,
            None,
            None,
            Some(u8::from(old)),
            Some(0),
            Some("显式确认解锁 EC 写入".to_string()),
            None,
        );
        Ok(false)
    }

    /// 四重门禁顺序不可变更：只读锁 -> 未验证/白名单 -> ProjectID -> OEM 冲突（fail-closed）。
    pub fn check_write_allowed(&self, addr: u16, action: &str) -> CoreResult<()> {
        if *self.read_only.lock() {
            return Err(GuardError::new(
                ErrorCode::ReadOnlyLocked,
                "EC 写入处于只读锁保护中；请先显式解锁写入锁",
                403,
            )
            .with_action(action));
        }
        if is_unverified_write_register(addr) {
            return Err(GuardError::new(
                ErrorCode::UnverifiedProtocol,
                format!("寄存器 0x{addr:04X} 的写入协议尚未 100% 实证，保持拦截"),
                403,
            )
            .with_action(action));
        }
        if !is_writable_register(addr) {
            return Err(GuardError::new(
                ErrorCode::RegisterNotAllowed,
                format!("寄存器 0x{addr:04X} 不在允许写入白名单"),
                403,
            )
            .with_action(action));
        }
        let pid = self.bus.read_byte(ADDR_PROJECT_ID).map_err(|e| {
            GuardError::new(
                ErrorCode::DriverError,
                format!("无法读取 ProjectID: {e}"),
                503,
            )
            .with_action(action)
        })?;
        if pid != PROJECT_ID_GM5HG0A {
            return Err(GuardError::new(
                ErrorCode::WrongModel,
                format!("ProjectID=0x{pid:02X}，仅允许 GM5HG0A (0x19)"),
                409,
            )
            .with_action(action));
        }
        let conflicts = (self.conflict_detector)().map_err(|e| {
            GuardError::new(
                ErrorCode::ConflictCheckFailed,
                format!("原厂进程冲突检测失败: {e}"),
                503,
            )
            .with_action(action)
        })?;
        if !conflicts.is_empty() {
            return Err(GuardError::new(
                ErrorCode::OemConflict,
                format!(
                    "检测到原厂控制进程正在运行，禁止抢写 EC: {}",
                    conflicts.join(", ")
                ),
                409,
            )
            .with_action(action));
        }
        Ok(())
    }

    pub fn write_byte(
        &self,
        addr: u16,
        value: u8,
        action: &str,
        verify: bool,
    ) -> CoreResult<u8> {
        if let Err(err) = self.check_write_allowed(addr, action) {
            let before = if is_writable_register(addr) || is_unverified_write_register(addr) {
                self.safe_read(addr)
            } else {
                None
            };
            self.record_audit(
                action,
                AuditStatus::Denied,
                Some(addr),
                Some(value),
                before,
                None,
                Some(err.message.clone()),
                Some(err.code),
            );
            return Err(err);
        }

        let before = self.safe_read(addr);
        match self.bus.write_byte(addr, value) {
            Ok(_) => {
                let after = self.safe_read(addr);
                if verify && after != Some(value) {
                    let after_text = after
                        .map(|v| format!("0x{v:02X}"))
                        .unwrap_or_else(|| "失败".to_string());
                    let reason = format!("回读不一致: 写入 0x{value:02X}，回读 {after_text}");
                    self.record_audit(
                        action,
                        AuditStatus::Error,
                        Some(addr),
                        Some(value),
                        before,
                        after,
                        Some(reason.clone()),
                        Some(ErrorCode::ReadbackMismatch),
                    );
                    return Err(GuardError::new(ErrorCode::ReadbackMismatch, reason, 500)
                        .with_action(action));
                }
                self.record_audit(
                    action,
                    AuditStatus::Ok,
                    Some(addr),
                    Some(value),
                    before,
                    after,
                    None,
                    None,
                );
                Ok(after.unwrap_or(value))
            }
            Err(bus_err) => {
                let after = self.safe_read(addr);
                let guard_err: GuardError = bus_err.into();
                self.record_audit(
                    action,
                    AuditStatus::Error,
                    Some(addr),
                    Some(value),
                    before,
                    after,
                    Some(guard_err.message.clone()),
                    Some(guard_err.code),
                );
                Err(guard_err.with_action(action))
            }
        }
    }

    pub fn read_audit(&self, limit: usize) -> CoreResult<Vec<AuditEntry>> {
        if !(1..=500).contains(&limit) {
            return Err(GuardError::new(
                ErrorCode::InvalidArgument,
                "limit 必须是 1..=500 的整数",
                400,
            ));
        }
        let Ok(content) = fs::read_to_string(&self.audit_path) else {
            return Ok(Vec::new());
        };
        let lines: Vec<&str> = content.lines().collect();
        let start = lines.len().saturating_sub(limit);
        let mut out = Vec::new();
        for line in &lines[start..] {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(entry) = serde_json::from_str::<AuditEntry>(trimmed) {
                out.push(entry);
            }
        }
        Ok(out)
    }
}
