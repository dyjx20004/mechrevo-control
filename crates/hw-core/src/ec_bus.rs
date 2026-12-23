//! EC 总线访问层：全局互斥锁 + `>=10ms` 节流 + 真实 `\\.\ACPIDriver` 与 `MockEcBus`。

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::error::EcBusError;
use crate::registers::{
    ADDR_AP_OEM_BYTE4, ADDR_AP_OEM_BYTE6, ADDR_BATTERY_CYCLE_HI, ADDR_BATTERY_CYCLE_LO,
    ADDR_BATTERY_RSOC, ADDR_BATTERY_TEMP, ADDR_BATTERY_TEMP_HI, ADDR_CPU_FAN_RPM_HI,
    ADDR_CPU_FAN_RPM_LO, ADDR_CPU_TEMP_CANDIDATE, ADDR_CUSTOM_MODE_FLAG, ADDR_DEFAULT_PL_GAMING,
    ADDR_DEFAULT_PL_OFFICE, ADDR_DEFAULT_PL_TURBO, ADDR_FAN_TABLE_CTRL, ADDR_FAN_TABLE_STATUS1,
    ADDR_FAN_TABLE_STATUS2, ADDR_GPU_FAN_RPM_HI, ADDR_GPU_FAN_RPM_LO, ADDR_GPU_TEMP_CANDIDATE,
    ADDR_MAFAN_CONTROL_BYTE, ADDR_MYFANCCI_MODE_INDEX, ADDR_PL1, ADDR_PL2, ADDR_PL4,
    ADDR_PROJECT_ID, ADDR_RGB_B, ADDR_RGB_G, ADDR_RGB_R, ADDR_SINGLEKBL_ENABLE, ADDR_SUPPORT_BYTE6,
    ADDR_TRIGGER_BYTE, DRIVER_PATH, DualFanTable, EC_MIN_INTERVAL, FAN_TABLE_MAGIC1,
    FAN_TABLE_MAGIC2, FAN_TABLE_SLOTS, FAN_UNUSED_TEMP, IOCTL_EC_READ, IOCTL_EC_WRITE,
    KEYBOARD_VALID_FLAG_MASK, PROJECT_ID_GM5HG0A, PresetMode, RAMFAN1P5_SUPPORT_MASK,
    default_fan_table, duty_percent_to_raw, is_writable_register,
};

/// 进程内所有 EC 总线实例共享同一把全局串行锁与末次 IO 时间戳。
static GLOBAL_EC_LOCK: Mutex<Option<Instant>> = Mutex::new(None);

fn pace_and_run_locked<T>(
    last_io: &mut Option<Instant>,
    min_interval: Duration,
    f: impl FnOnce() -> T,
) -> T {
    if !min_interval.is_zero()
        && let Some(prev) = *last_io
    {
        let elapsed = prev.elapsed();
        if elapsed < min_interval {
            std::thread::sleep(min_interval - elapsed);
        }
    }
    let result = f();
    *last_io = Some(Instant::now());
    if !min_interval.is_zero() {
        std::thread::sleep(min_interval);
    }
    result
}

/// 抽象 EC 总线接口（`AcpiEcBus` 与 `MockEcBus` 共用）。
pub trait EcBus: Send + Sync {
    fn mode_name(&self) -> &'static str;
    fn is_mock(&self) -> bool {
        false
    }
    fn driver_ok(&self) -> bool;
    fn write_capable(&self) -> bool;
    fn open_error(&self) -> Option<String> {
        None
    }
    fn read_byte(&self, addr: u16) -> Result<u8, EcBusError>;
    fn read_block(&self, addrs: &[u16]) -> Result<BTreeMap<u16, u8>, EcBusError>;
    fn write_byte(&self, addr: u16, value: u8) -> Result<u8, EcBusError>;
}

// ---------------------------------------------------------------------------
// 真实 Win32 ACPIDriver 实现
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod win_driver {
    use std::ffi::c_void;

    use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::core::HSTRING;

    use crate::error::EcBusError;

    pub struct OwnedDriverHandle(HANDLE);

    // SAFETY: Win32 设备文件句柄仅在全局互斥锁保护下跨线程串行调用 DeviceIoControl。
    unsafe impl Send for OwnedDriverHandle {}

    impl Drop for OwnedDriverHandle {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: 句柄由 CreateFileW 成功打开且仅在 Drop 时释放一次。
                let _ = unsafe { CloseHandle(self.0) };
                self.0 = INVALID_HANDLE_VALUE;
            }
        }
    }

    pub fn open_driver(path: &str) -> Result<OwnedDriverHandle, (String, Option<u32>)> {
        let wide = HSTRING::from(path);
        // SAFETY: wide 为有效空终止 UTF-16 字符串，所有参数符合 CreateFileW 契约。
        let res = unsafe {
            CreateFileW(
                &wide,
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
        };
        match res {
            Ok(h) if !h.is_invalid() => Ok(OwnedDriverHandle(h)),
            Ok(_) => {
                // SAFETY: GetLastError 无前提条件。
                let code = unsafe { GetLastError().0 };
                Err((format!("无法打开 {path} (winerror={code})"), Some(code)))
            }
            Err(e) => {
                let code = e.code().0 as u32;
                Err((format!("无法打开 {path}: {e}"), Some(code)))
            }
        }
    }

    pub fn ioctl_read(handle: &OwnedDriverHandle, ioctl: u32, addr: u16) -> Result<u8, EcBusError> {
        let in_buf: [i32; 1] = [i32::from(addr)];
        let mut out_buf: [i32; 1] = [0];
        let mut returned: u32 = 0;
        // SAFETY: handle 为已打开驱动句柄；in_buf(4B) 与 out_buf(4B) 生命周期覆盖调用全程。
        let res = unsafe {
            DeviceIoControl(
                handle.0,
                ioctl,
                Some(in_buf.as_ptr().cast::<c_void>()),
                std::mem::size_of_val(&in_buf) as u32,
                Some(out_buf.as_mut_ptr().cast::<c_void>()),
                std::mem::size_of_val(&out_buf) as u32,
                Some(&mut returned),
                None,
            )
        };
        if let Err(e) = res {
            return Err(EcBusError::Access {
                message: format!("EC 读失败 addr=0x{addr:04X}: {e}"),
                winerror: Some(e.code().0 as u32),
            });
        }
        Ok((out_buf[0] & 0xFF) as u8)
    }

    pub fn ioctl_write(
        handle: &OwnedDriverHandle,
        ioctl: u32,
        addr: u16,
        value: u8,
    ) -> Result<u8, EcBusError> {
        let in_buf: [i32; 2] = [i32::from(addr), i32::from(value)];
        let mut out_buf: [i32; 1] = [0];
        let mut returned: u32 = 0;
        // SAFETY: handle 为已打开驱动句柄；in_buf(8B) 与 out_buf(4B) 生命周期覆盖调用全程。
        let res = unsafe {
            DeviceIoControl(
                handle.0,
                ioctl,
                Some(in_buf.as_ptr().cast::<c_void>()),
                std::mem::size_of_val(&in_buf) as u32,
                Some(out_buf.as_mut_ptr().cast::<c_void>()),
                std::mem::size_of_val(&out_buf) as u32,
                Some(&mut returned),
                None,
            )
        };
        if let Err(e) = res {
            return Err(EcBusError::Access {
                message: format!("EC 写失败 addr=0x{addr:04X} value=0x{value:02X}: {e}"),
                winerror: Some(e.code().0 as u32),
            });
        }
        Ok(value)
    }
}

/// 真实 `\\.\ACPIDriver` 总线封装（默认硬只读：`allow_write = false`）。
pub struct AcpiEcBus {
    path: String,
    allow_write: bool,
    min_interval: Duration,
    #[cfg(windows)]
    handle: Mutex<Option<win_driver::OwnedDriverHandle>>,
    open_error: Mutex<Option<String>>,
}

impl AcpiEcBus {
    pub fn open(allow_write: bool) -> Self {
        Self::open_path(DRIVER_PATH, allow_write, EC_MIN_INTERVAL)
    }

    pub fn open_path(path: impl Into<String>, allow_write: bool, min_interval: Duration) -> Self {
        let safe_interval = min_interval.max(EC_MIN_INTERVAL);
        let bus = Self {
            path: path.into(),
            allow_write,
            min_interval: safe_interval,
            #[cfg(windows)]
            handle: Mutex::new(None),
            open_error: Mutex::new(None),
        };
        let _ = bus.try_reopen();
        bus
    }

    pub fn try_reopen(&self) -> bool {
        #[cfg(windows)]
        {
            let mut slot = self.handle.lock();
            if slot.is_some() {
                return true;
            }
            match win_driver::open_driver(&self.path) {
                Ok(h) => {
                    *slot = Some(h);
                    *self.open_error.lock() = None;
                    true
                }
                Err((msg, _)) => {
                    *self.open_error.lock() = Some(msg);
                    false
                }
            }
        }
        #[cfg(not(windows))]
        {
            *self.open_error.lock() = Some("当前非 Windows 平台，无法打开 ACPIDriver".to_string());
            false
        }
    }
}

impl EcBus for AcpiEcBus {
    fn mode_name(&self) -> &'static str {
        "live"
    }

    fn driver_ok(&self) -> bool {
        #[cfg(windows)]
        {
            self.handle.lock().is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    fn write_capable(&self) -> bool {
        self.allow_write
    }

    fn open_error(&self) -> Option<String> {
        self.open_error.lock().clone()
    }

    fn read_byte(&self, addr: u16) -> Result<u8, EcBusError> {
        let mut global = GLOBAL_EC_LOCK.lock();
        pace_and_run_locked(&mut global, self.min_interval, || {
            #[cfg(windows)]
            {
                let guard = self.handle.lock();
                let Some(handle) = guard.as_ref() else {
                    return Err(EcBusError::Access {
                        message: self
                            .open_error
                            .lock()
                            .clone()
                            .unwrap_or_else(|| "ACPIDriver 尚未打开".to_string()),
                        winerror: None,
                    });
                };
                win_driver::ioctl_read(handle, IOCTL_EC_READ, addr)
            }
            #[cfg(not(windows))]
            {
                let _ = addr;
                Err(EcBusError::Access {
                    message: "当前非 Windows 平台".to_string(),
                    winerror: None,
                })
            }
        })
    }

    fn read_block(&self, addrs: &[u16]) -> Result<BTreeMap<u16, u8>, EcBusError> {
        let mut global = GLOBAL_EC_LOCK.lock();
        let mut out = BTreeMap::new();
        for &addr in addrs {
            let val = pace_and_run_locked(&mut global, self.min_interval, || {
                #[cfg(windows)]
                {
                    let guard = self.handle.lock();
                    let Some(handle) = guard.as_ref() else {
                        return Err(EcBusError::Access {
                            message: self
                                .open_error
                                .lock()
                                .clone()
                                .unwrap_or_else(|| "ACPIDriver 尚未打开".to_string()),
                            winerror: None,
                        });
                    };
                    win_driver::ioctl_read(handle, IOCTL_EC_READ, addr)
                }
                #[cfg(not(windows))]
                {
                    let _ = addr;
                    Err(EcBusError::Access {
                        message: "当前非 Windows 平台".to_string(),
                        winerror: None,
                    })
                }
            })?;
            out.insert(addr, val);
        }
        Ok(out)
    }

    fn write_byte(&self, addr: u16, value: u8) -> Result<u8, EcBusError> {
        // 纵深防御：在拿锁及发任何 IOCTL 前先拦截硬只读与非白名单地址。
        if !self.allow_write {
            return Err(EcBusError::WriteDisabled);
        }
        if !is_writable_register(addr) {
            return Err(EcBusError::RegisterNotAllowed { addr });
        }
        let mut global = GLOBAL_EC_LOCK.lock();
        pace_and_run_locked(&mut global, self.min_interval, || {
            #[cfg(windows)]
            {
                let guard = self.handle.lock();
                let Some(handle) = guard.as_ref() else {
                    return Err(EcBusError::Access {
                        message: self
                            .open_error
                            .lock()
                            .clone()
                            .unwrap_or_else(|| "ACPIDriver 尚未打开".to_string()),
                        winerror: None,
                    });
                };
                win_driver::ioctl_write(handle, IOCTL_EC_WRITE, addr, value)
            }
            #[cfg(not(windows))]
            {
                let _ = (addr, value);
                Err(EcBusError::Access {
                    message: "当前非 Windows 平台".to_string(),
                    winerror: None,
                })
            }
        })
    }
}

// ---------------------------------------------------------------------------
// 离线 MockEcBus（与阶段 A 初始镜像逐字节一致）
// ---------------------------------------------------------------------------

struct MockState {
    registers: BTreeMap<u16, u8>,
    write_log: Vec<(u16, u8)>,
    reset_mode: Option<u8>,
    reset_saw_magic1: bool,
    fail_reset_timeout: bool,
    override_readback: Option<(u16, u8)>,
}

pub struct MockEcBus {
    allow_write: bool,
    enforce_whitelist: bool,
    min_interval: Duration,
    state: Mutex<MockState>,
}

impl Default for MockEcBus {
    fn default() -> Self {
        Self::new()
    }
}

impl MockEcBus {
    pub fn new() -> Self {
        Self::with_options(true, false, Duration::ZERO)
    }

    pub fn with_options(allow_write: bool, enforce_whitelist: bool, min_interval: Duration) -> Self {
        let mut registers = Self::default_mirror();
        Self::load_fan_table_into(&mut registers, &default_fan_table(PresetMode::Gaming));
        Self {
            allow_write,
            enforce_whitelist,
            min_interval,
            state: Mutex::new(MockState {
                registers,
                write_log: Vec::new(),
                reset_mode: None,
                reset_saw_magic1: false,
                fail_reset_timeout: false,
                override_readback: None,
            }),
        }
    }

    fn default_mirror() -> BTreeMap<u16, u8> {
        let mut r = BTreeMap::new();
        r.insert(ADDR_PROJECT_ID, PROJECT_ID_GM5HG0A);
        r.insert(ADDR_CPU_TEMP_CANDIDATE, 59);
        r.insert(ADDR_GPU_TEMP_CANDIDATE, 52);
        r.insert(ADDR_CPU_FAN_RPM_HI, 0x08);
        r.insert(ADDR_CPU_FAN_RPM_LO, 0xFA); // 2298 RPM
        r.insert(ADDR_GPU_FAN_RPM_HI, 0x09); // 高字节 0x046C
        r.insert(ADDR_GPU_FAN_RPM_LO, 0x41); // 低字节 0x046B => 2369 RPM
        r.insert(ADDR_BATTERY_RSOC, 80);
        r.insert(ADDR_BATTERY_TEMP, 0xCC);
        r.insert(ADDR_BATTERY_TEMP_HI, 0x0B); // 0x0BCC = 3020 => 28.9°C
        r.insert(ADDR_BATTERY_CYCLE_LO, 0x0E);
        r.insert(ADDR_BATTERY_CYCLE_HI, 0x00); // 14 次循环
        r.insert(ADDR_SUPPORT_BYTE6, RAMFAN1P5_SUPPORT_MASK);
        r.insert(ADDR_MAFAN_CONTROL_BYTE, 0x00); // Gaming
        r.insert(ADDR_CUSTOM_MODE_FLAG, 0x00);
        r.insert(ADDR_MYFANCCI_MODE_INDEX, 0x00);
        r.insert(ADDR_PL1, 65);
        r.insert(ADDR_PL2, 65);
        r.insert(ADDR_PL4, 100);
        r.insert(ADDR_AP_OEM_BYTE6, 0x00);
        r.insert(ADDR_AP_OEM_BYTE4, 0x00);
        r.insert(ADDR_SINGLEKBL_ENABLE, 0x62);
        r.insert(ADDR_RGB_R, 50);
        r.insert(ADDR_RGB_G, 40);
        r.insert(ADDR_RGB_B, 40);
        r.insert(ADDR_TRIGGER_BYTE, 0x00);

        for (addrs, vals) in [
            (ADDR_DEFAULT_PL_GAMING, [65u8, 65, 100, 0]),
            (ADDR_DEFAULT_PL_OFFICE, [35u8, 35, 70, 0]),
            (ADDR_DEFAULT_PL_TURBO, [90u8, 90, 100, 0]),
        ] {
            for (addr, val) in addrs.into_iter().zip(vals) {
                r.insert(addr, val);
            }
        }
        r
    }

    fn load_fan_table_into(regs: &mut BTreeMap<u16, u8>, table: &DualFanTable) {
        for (up_base, down_base, duty_base, curve) in [
            (0x0F00u16, 0x0F10u16, 0x0F20u16, &table.cpu),
            (0x0F30u16, 0x0F40u16, 0x0F50u16, &table.gpu),
        ] {
            for i in 0..FAN_TABLE_SLOTS {
                if i < FAN_TABLE_SLOTS - 1 {
                    regs.insert(up_base + i as u16, curve[i + 1].up_t);
                    regs.insert(down_base + i as u16 + 1, curve[i].down_t);
                } else {
                    regs.insert(up_base + i as u16, FAN_UNUSED_TEMP);
                }
                if let Ok(raw) = duty_percent_to_raw(curve[i].duty) {
                    regs.insert(duty_base + i as u16, raw);
                }
            }
        }
    }

    pub fn set_register(&self, addr: u16, value: u8) {
        self.state.lock().registers.insert(addr, value);
    }

    pub fn write_log(&self) -> Vec<(u16, u8)> {
        self.state.lock().write_log.clone()
    }

    pub fn clear_write_log(&self) {
        self.state.lock().write_log.clear();
    }

    pub fn set_fail_reset_timeout(&self, fail: bool) {
        self.state.lock().fail_reset_timeout = fail;
    }

    pub fn set_override_readback(&self, override_pair: Option<(u16, u8)>) {
        self.state.lock().override_readback = override_pair;
    }
}

impl EcBus for MockEcBus {
    fn mode_name(&self) -> &'static str {
        "mock"
    }

    fn is_mock(&self) -> bool {
        true
    }

    fn driver_ok(&self) -> bool {
        true
    }

    fn write_capable(&self) -> bool {
        self.allow_write
    }

    fn read_byte(&self, addr: u16) -> Result<u8, EcBusError> {
        let mut global = GLOBAL_EC_LOCK.lock();
        Ok(pace_and_run_locked(&mut global, self.min_interval, || {
            let st = self.state.lock();
            if let Some((ov_addr, ov_val)) = st.override_readback
                && ov_addr == addr
            {
                return ov_val;
            }
            *st.registers.get(&addr).unwrap_or(&0)
        }))
    }

    fn read_block(&self, addrs: &[u16]) -> Result<BTreeMap<u16, u8>, EcBusError> {
        let mut global = GLOBAL_EC_LOCK.lock();
        let mut out = BTreeMap::new();
        for &addr in addrs {
            let val = pace_and_run_locked(&mut global, self.min_interval, || {
                let st = self.state.lock();
                *st.registers.get(&addr).unwrap_or(&0)
            });
            out.insert(addr, val);
        }
        Ok(out)
    }

    fn write_byte(&self, addr: u16, value: u8) -> Result<u8, EcBusError> {
        if !self.allow_write {
            return Err(EcBusError::WriteDisabled);
        }
        if self.enforce_whitelist && !is_writable_register(addr) {
            return Err(EcBusError::RegisterNotAllowed { addr });
        }
        let mut global = GLOBAL_EC_LOCK.lock();
        Ok(pace_and_run_locked(&mut global, self.min_interval, || {
            let mut st = self.state.lock();
            st.registers.insert(addr, value);
            st.write_log.push((addr, value));

            // 模拟实机 EC：消费 0x078C 的 Bit4 提交位并自动清零，保留其余位。
            if addr == ADDR_SINGLEKBL_ENABLE && (value & KEYBOARD_VALID_FLAG_MASK) != 0 {
                st.registers.insert(addr, value & !KEYBOARD_VALID_FLAG_MASK);
            }

            if addr == ADDR_FAN_TABLE_CTRL && matches!(value, 1..=3) {
                st.reset_mode = Some(value);
                st.reset_saw_magic1 = false;
            } else if addr == ADDR_FAN_TABLE_STATUS1 && value == FAN_TABLE_MAGIC1 {
                if st.reset_mode.is_some() {
                    st.reset_saw_magic1 = true;
                }
            } else if addr == ADDR_FAN_TABLE_STATUS2
                && value == FAN_TABLE_MAGIC2
                && let Some(code) = st.reset_mode
                && st.reset_saw_magic1
            {
                if !st.fail_reset_timeout
                    && let Some(mode) = PresetMode::from_reset_code(code)
                {
                    let tbl = default_fan_table(mode);
                    Self::load_fan_table_into(&mut st.registers, &tbl);
                }
                st.reset_mode = None;
                st.reset_saw_magic1 = false;
            }
            value
        }))
    }
}
