//! 强类型错误定义，与阶段 A 协议错误码及 HTTP 状态码 1:1 映射。

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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

impl ErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidArgument => "INVALID_ARGUMENT",
            Self::InvalidMode => "INVALID_MODE",
            Self::InvalidPowerLimits => "INVALID_POWER_LIMITS",
            Self::InvalidFanCurve => "INVALID_FAN_CURVE",
            Self::ConfirmationRequired => "CONFIRMATION_REQUIRED",
            Self::BusReadOnly => "BUS_READ_ONLY",
            Self::ReadOnlyLocked => "READ_ONLY_LOCKED",
            Self::UnverifiedProtocol => "UNVERIFIED_PROTOCOL",
            Self::RegisterNotAllowed => "REGISTER_NOT_ALLOWED",
            Self::WrongModel => "WRONG_MODEL",
            Self::OemConflict => "OEM_CONFLICT",
            Self::ConflictCheckFailed => "CONFLICT_CHECK_FAILED",
            Self::ReadbackMismatch => "READBACK_MISMATCH",
            Self::FanTableTimeout => "FAN_TABLE_TIMEOUT",
            Self::DriverError => "DRIVER_ERROR",
            Self::EcWriteFailed => "EC_WRITE_FAILED",
            Self::HotkeyUnavailable => "HOTKEY_UNAVAILABLE",
        }
    }
}

#[derive(Debug, Error)]
pub enum EcBusError {
    #[error("驱动未打开或 DeviceIoControl 失败: {message}")]
    Access {
        message: String,
        winerror: Option<u32>,
    },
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
    pub status_hint: u16,
    pub action: Option<String>,
    #[source]
    pub source: Option<Box<dyn std::error::Error + Send + Sync>>,
}

impl GuardError {
    pub fn new(code: ErrorCode, message: impl Into<String>, status_hint: u16) -> Self {
        Self {
            code,
            message: message.into(),
            status_hint,
            action: None,
            source: None,
        }
    }

    pub fn with_action(mut self, action: impl Into<String>) -> Self {
        self.action = Some(action.into());
        self
    }

    pub fn with_source(
        mut self,
        source: impl std::error::Error + Send + Sync + 'static,
    ) -> Self {
        self.source = Some(Box::new(source));
        self
    }
}

impl From<EcBusError> for GuardError {
    fn from(err: EcBusError) -> Self {
        let msg = err.to_string();
        match err {
            EcBusError::WriteDisabled => {
                GuardError::new(ErrorCode::BusReadOnly, msg, 403).with_source(err)
            }
            EcBusError::RegisterNotAllowed { .. } => {
                GuardError::new(ErrorCode::RegisterNotAllowed, msg, 403).with_source(err)
            }
            EcBusError::Access { .. } => {
                GuardError::new(ErrorCode::DriverError, msg, 503).with_source(err)
            }
            EcBusError::InvalidInput(_) => {
                GuardError::new(ErrorCode::InvalidArgument, msg, 400).with_source(err)
            }
        }
    }
}

pub type CoreResult<T> = Result<T, GuardError>;
