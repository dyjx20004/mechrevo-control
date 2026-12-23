//! 阶段 A (Python) vs 阶段 C (Rust hw-core) 黄金差分测试与安全护栏回归测试。
//! 严禁在自动化测试中向真实 `\\.\ACPIDriver` 发出写 IOCTL。

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use hw_core::controller::HardwareController;
use hw_core::ec_bus::{EcBus, MockEcBus};
use hw_core::error::ErrorCode;
use hw_core::guard::{
    AuditStatus, SafetyGuard, UNLOCK_CONFIRMATION, validate_fan_curve, validate_power_limits,
};
use hw_core::hotkey::{HotkeyEvent, decode_scancode};
use hw_core::nvml::{GpuTelemetrySource, NvmlReport};
use hw_core::registers::{
    ADDR_AP_OEM_BYTE4, ADDR_AP_OEM_BYTE6, ADDR_CUSTOM_MODE_FLAG, ADDR_MAFAN_CONTROL_BYTE,
    ADDR_MYFANCCI_MODE_INDEX, ADDR_PL1, ADDR_PL2, ADDR_PL4, ADDR_PROJECT_ID, ADDR_RGB_R,
    ADDR_SINGLEKBL_ENABLE, ADDR_TRIGGER_BYTE,
    BatteryMode, DualFanTable, FanPoint, PerfMode, PowerLimits, PresetMode, RgbColor,
    build_singlezone_enable, combine_rpm, decode_fan_curve_from_ec, default_fan_table,
    duty_percent_to_raw, duty_raw_to_percent, fan_curve_to_ec_plan, is_unverified_write_register,
    is_writable_register, rgb_to_singlezone_levels,
};
use hw_core::sys::{ProcessLister, SystemReader};
use hw_core::telemetry::{TelemetryService, decode_battery_mode, decode_mode};
use serde_json::Value;

fn temp_audit_path(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("mechrevo-control-hw-core-tests");
    let _ = std::fs::create_dir_all(&dir);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    dir.join(format!("audit-{tag}-{nanos}.jsonl"))
}

fn fixture_json() -> Value {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = manifest_dir
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("fixtures")
        .join("protocol_parity.json");
    let text = std::fs::read_to_string(&path).expect("读取 fixtures/protocol_parity.json 失败");
    serde_json::from_str(&text).expect("解析 protocol_parity.json 失败")
}

#[test]
fn parity_matches_python_phase_a_fixture() {
    let fx = fixture_json();

    // 1. combine_rpm
    for case in fx["combine_rpm_cases"].as_array().unwrap() {
        let hi = case["hi"].as_u64().unwrap() as u8;
        let lo = case["lo"].as_u64().unwrap() as u8;
        let expected = case["expected"].as_u64().unwrap() as u16;
        assert_eq!(combine_rpm(hi, lo), expected);
    }

    // 2. duty * 2 往返
    for case in fx["duty_cases"].as_array().unwrap() {
        let pct = case["pct"].as_u64().unwrap() as u8;
        let raw = case["raw"].as_u64().unwrap() as u8;
        let back = case["back"].as_u64().unwrap() as u8;
        assert_eq!(duty_percent_to_raw(pct).unwrap(), raw);
        assert_eq!(duty_raw_to_percent(raw), back);
    }

    // 3. mode 解码
    for case in fx["mode_decode_cases"].as_array().unwrap() {
        let r51 = case["r0751"].as_u64().unwrap() as u8;
        let r26 = case["r0726"].as_u64().unwrap() as u8;
        let expected = case["mode"].as_str().unwrap();
        let actual = decode_mode(r51, r26).map(|m| m.as_str()).unwrap_or("unknown");
        assert_eq!(actual, expected, "r51=0x{r51:02X}, r26=0x{r26:02X}");
    }

    // 4. battery 解码
    for case in fx["battery_decode_cases"].as_array().unwrap() {
        let raw = case["raw"].as_u64().unwrap() as u8;
        let expected = case["mode"].as_str().unwrap();
        let actual = decode_battery_mode(raw).map(|m| m.as_str()).unwrap_or("unknown");
        assert_eq!(actual, expected);
    }

    // 5. SingleZone 编码
    for case in fx["singlezone_enable_cases"].as_array().unwrap() {
        let raw = case["raw"].as_u64().unwrap() as u8;
        let en = case["enabled"].as_bool().unwrap();
        let br = case["brightness"].as_u64().unwrap() as u8;
        let expected = case["expected"].as_u64().unwrap() as u8;
        assert_eq!(build_singlezone_enable(raw, en, br).unwrap(), expected);
    }

    // 6. RGB 等级换算
    for case in fx["rgb_level_cases"].as_array().unwrap() {
        let rgb = case["rgb"].as_array().unwrap();
        let exp = case["expected"].as_array().unwrap();
        let actual = rgb_to_singlezone_levels(RgbColor {
            r: rgb[0].as_u64().unwrap() as u8,
            g: rgb[1].as_u64().unwrap() as u8,
            b: rgb[2].as_u64().unwrap() as u8,
        });
        assert_eq!(
            [actual.0, actual.1, actual.2],
            [
                exp[0].as_u64().unwrap() as u8,
                exp[1].as_u64().unwrap() as u8,
                exp[2].as_u64().unwrap() as u8,
            ]
        );
    }

    // 7. 官方 3 张 16 档表 -> 94 字节 EC 写入计划 + 逆解码往返
    for (name, preset) in [
        ("office", PresetMode::Office),
        ("gaming", PresetMode::Gaming),
        ("turbo", PresetMode::Turbo),
    ] {
        let tbl = default_fan_table(preset);
        let plan = fan_curve_to_ec_plan(&tbl).unwrap();
        let expected_plan = fx["default_fan_tables"][name]["ec_plan"].as_array().unwrap();
        assert_eq!(plan.len(), 94);
        assert_eq!(plan.len(), expected_plan.len());
        for (step, exp) in plan.iter().zip(expected_plan.iter()) {
            assert_eq!(step.addr, exp[0].as_u64().unwrap() as u16, "mode={name}");
            assert_eq!(step.value, exp[1].as_u64().unwrap() as u8, "mode={name}");
        }
        let regs: BTreeMap<u16, u8> = plan.iter().map(|s| (s.addr, s.value)).collect();
        let roundtrip = decode_fan_curve_from_ec(&regs);
        let expected_rt: DualFanTable =
            serde_json::from_value(fx["default_fan_tables"][name]["roundtrip"].clone()).unwrap();
        assert_eq!(roundtrip, expected_rt);
    }
}

#[test]
fn whitelist_and_unverified_are_disjoint() {
    for addr in 0u16..=0xFFFF {
        if is_unverified_write_register(addr) {
            assert!(
                !is_writable_register(addr),
                "0x{addr:04X} 不得同时在白名单和 UNVERIFIED 中"
            );
        }
    }
    assert!(is_unverified_write_register(ADDR_MYFANCCI_MODE_INDEX));
    assert!(is_writable_register(ADDR_SINGLEKBL_ENABLE));
    assert!(!is_unverified_write_register(ADDR_SINGLEKBL_ENABLE));
    assert!(is_unverified_write_register(ADDR_TRIGGER_BYTE));
    assert!(is_unverified_write_register(ADDR_RGB_R));
}

#[test]
fn four_gate_order_and_hard_readonly_bus() {
    // 硬只读总线拒绝解锁
    let ro_bus = Arc::new(MockEcBus::with_options(false, true, Duration::ZERO));
    let guard_ro = SafetyGuard::new(
        ro_bus.clone(),
        true,
        Arc::new(|| Ok(Vec::new())),
        temp_audit_path("hard-ro"),
    );
    let err = guard_ro
        .set_read_only(false, Some(UNLOCK_CONFIRMATION))
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::BusReadOnly);
    assert!(guard_ro.is_read_only());

    // 可写 Mock 总线验证四重门禁顺序
    let bus = Arc::new(MockEcBus::new());
    let guard = SafetyGuard::new(
        bus.clone(),
        true,
        Arc::new(|| Ok(vec!["GCUService.exe".to_string()])),
        temp_audit_path("gates"),
    );
    // 门禁 1：只读优先于未验证
    assert_eq!(
        guard
            .write_byte(ADDR_TRIGGER_BYTE, 0x20, "t", true)
            .unwrap_err()
            .code,
        ErrorCode::ReadOnlyLocked
    );
    // 错口令被拒
    assert_eq!(
        guard.set_read_only(false, Some("WRONG")).unwrap_err().code,
        ErrorCode::ConfirmationRequired
    );
    assert!(!guard.set_read_only(false, Some(UNLOCK_CONFIRMATION)).unwrap());
    // 门禁 2：未验证拦截（RGB / 触发位）
    assert_eq!(
        guard
            .write_byte(ADDR_TRIGGER_BYTE, 0x20, "t", true)
            .unwrap_err()
            .code,
        ErrorCode::UnverifiedProtocol
    );
    assert_eq!(
        guard
            .write_byte(ADDR_RGB_R, 50, "t", true)
            .unwrap_err()
            .code,
        ErrorCode::UnverifiedProtocol
    );
    // 门禁 2b：非白名单拦截
    assert_eq!(
        guard.write_byte(0x0999, 0x01, "t", true).unwrap_err().code,
        ErrorCode::RegisterNotAllowed
    );
    // 门禁 3：错误机型
    bus.set_register(ADDR_PROJECT_ID, 0x99);
    assert_eq!(
        guard
            .write_byte(ADDR_MAFAN_CONTROL_BYTE, 0x10, "t", true)
            .unwrap_err()
            .code,
        ErrorCode::WrongModel
    );
    // 门禁 4：OEM 冲突
    bus.set_register(ADDR_PROJECT_ID, 0x19);
    assert_eq!(
        guard
            .write_byte(ADDR_MAFAN_CONTROL_BYTE, 0x10, "t", true)
            .unwrap_err()
            .code,
        ErrorCode::OemConflict
    );
    assert!(bus.write_log().is_empty());

    // 冲突检测异常必须 fail-closed
    let fail_guard = SafetyGuard::new(
        bus.clone(),
        false,
        Arc::new(|| Err("snapshot error".to_string())),
        temp_audit_path("fail-closed"),
    );
    assert_eq!(
        fail_guard
            .write_byte(ADDR_MAFAN_CONTROL_BYTE, 0x10, "t", true)
            .unwrap_err()
            .code,
        ErrorCode::ConflictCheckFailed
    );
}

#[test]
fn power_limit_and_fan_curve_validation() {
    assert!(validate_power_limits(15, 15, 15).is_ok());
    assert!(validate_power_limits(90, 90, 100).is_ok());
    assert_eq!(
        validate_power_limits(14, 35, 70).unwrap_err().code,
        ErrorCode::InvalidPowerLimits
    );
    assert_eq!(
        validate_power_limits(70, 65, 100).unwrap_err().code,
        ErrorCode::InvalidPowerLimits
    );
    assert_eq!(
        validate_power_limits(91, 91, 100).unwrap_err().code,
        ErrorCode::InvalidPowerLimits
    );

    let gaming = default_fan_table(PresetMode::Gaming);
    assert!(validate_fan_curve(&gaming.cpu, "CPU").is_ok());
    assert!(validate_fan_curve(&gaming.gpu, "GPU").is_ok());
    let turbo = default_fan_table(PresetMode::Turbo);
    assert!(validate_fan_curve(&turbo.cpu, "CPU").is_ok());

    // 触碰 85°C / 最高档 <75% 红线必被拒
    let mut bad = gaming.cpu;
    bad[9].duty = 70;
    for slot in &mut bad[10..] {
        slot.duty = 70;
    }
    assert_eq!(
        validate_fan_curve(&bad, "CPU").unwrap_err().code,
        ErrorCode::InvalidFanCurve
    );
}

#[test]
fn controller_transactions_and_audit() {
    let bus = Arc::new(MockEcBus::new());
    let audit_path = temp_audit_path("controller");
    let guard = Arc::new(SafetyGuard::new(
        bus.clone(),
        false,
        Arc::new(|| Ok(Vec::new())),
        audit_path,
    ));
    let ctrl = HardwareController::with_poll_interval(bus.clone(), guard.clone(), Duration::ZERO);

    // 1. Custom 模式完整顺序：0x0751 -> 0x0726 -> 0x0783 -> 0x0784 -> 0x0785
    let res = ctrl
        .set_performance_mode(
            PerfMode::Custom,
            Some(PowerLimits {
                pl1: 55,
                pl2: 75,
                pl4: 95,
            }),
        )
        .unwrap();
    assert_eq!(res.mode, Some(PerfMode::Custom));
    assert_eq!(
        bus.write_log(),
        vec![
            (ADDR_MAFAN_CONTROL_BYTE, 0x00),
            (ADDR_CUSTOM_MODE_FLAG, 0x80),
            (ADDR_PL1, 55),
            (ADDR_PL2, 75),
            (ADDR_PL4, 95),
        ]
    );

    // 2. 强冷保留模式位
    bus.clear_write_log();
    let boost = ctrl.set_fan_boost(true).unwrap();
    assert!(boost.enabled);
    assert_eq!(boost.register_0x0751, 0x40);

    // 3. 电池保护读改写保留其他位
    bus.set_register(ADDR_AP_OEM_BYTE4, 0x03);
    let bat = ctrl.set_battery_mode(BatteryMode::Low).unwrap();
    assert_eq!(bat.register_0x07a6, 0x23);

    // 4. 风扇曲线写表保留 Whisper 低两位
    bus.set_register(ADDR_AP_OEM_BYTE6, 0x02);
    let gaming = default_fan_table(PresetMode::Gaming);
    let curve_res = ctrl.set_fan_curve(&gaming.cpu, &gaming.gpu, true).unwrap();
    assert!(curve_res.enabled);
    assert_eq!(curve_res.ramfan1p5_raw_0x07c6, 0x06);
    assert_eq!(curve_res.written_registers, 94);

    // 5. 默认表刷新与超时
    let reset = ctrl.reset_fan_curve_default(PresetMode::Turbo).unwrap();
    assert!(reset.reset);
    assert_eq!(reset.fan_table, default_fan_table(PresetMode::Turbo));

    bus.set_fail_reset_timeout(true);
    assert_eq!(
        ctrl.reset_fan_curve_default(PresetMode::Office)
            .unwrap_err()
            .code,
        ErrorCode::FanTableTimeout
    );

    // 6. 键盘背光被 UNVERIFIED 拦截
    assert_eq!(
        ctrl.set_keyboard_backlight(true, 3, RgbColor { r: 255, g: 120, b: 60 })
            .unwrap_err()
            .code,
        ErrorCode::UnverifiedProtocol
    );

    // 7. 审计记录可正常回读
    let logs = guard.read_audit(200).unwrap();
    assert!(logs.iter().any(|e| e.status == AuditStatus::Ok));
    assert!(logs.iter().any(|e| e.status == AuditStatus::Denied));

    // 8. 退出保护重锁只读
    ctrl.try_safe_shutdown();
    assert!(guard.is_read_only());
}

struct FlakyNvml(AtomicUsize);

impl GpuTelemetrySource for FlakyNvml {
    fn available(&self) -> bool {
        self.0.load(Ordering::Relaxed) >= 2
    }

    fn device_name(&self) -> Option<String> {
        Some("Fake RTX 4060".to_string())
    }

    fn read(&self) -> NvmlReport {
        let n = self.0.fetch_add(1, Ordering::Relaxed);
        if n < 2 {
            NvmlReport::unavailable(self.device_name(), "D3Cold 休眠中")
        } else {
            NvmlReport {
                available: true,
                error: None,
                name: self.device_name(),
                temperature_c: Some(54),
                power_w: Some(18.5),
                power_mw: Some(18500),
                utilization_gpu_pct: Some(42),
                utilization_memory_pct: Some(12),
                memory_used_mb: Some(2500.0),
                memory_total_mb: Some(8188.0),
                memory_free_mb: Some(5688.0),
                core_clock_mhz: Some(2100),
            }
        }
    }
}

struct FakeLister(Vec<String>);
impl ProcessLister for FakeLister {
    fn list_process_names(&self) -> Result<Vec<String>, String> {
        Ok(self.0.clone())
    }
}

#[test]
fn telemetry_gpu_noncontiguous_rpm_and_nvml_recovery() {
    let bus = Arc::new(MockEcBus::new());
    let nvml = Arc::new(FlakyNvml(AtomicUsize::new(0)));
    let sys = Arc::new(SystemReader::with_process_lister(Arc::new(FakeLister(
        vec!["explorer.exe".to_string(), "gcuservice.exe".to_string()],
    ))));
    assert_eq!(sys.detect_conflicts().unwrap(), vec!["GCUService.exe"]);

    let svc = TelemetryService::new(bus.clone(), Some(nvml), sys);
    let snap1 = svc.get_telemetry().unwrap();
    assert_eq!(snap1.cpu_fan_rpm, 2298);
    assert_eq!(snap1.gpu_fan_rpm, 2369); // 0x046C(0x09) << 8 | 0x046B(0x41)
    assert!(!snap1.gpu_available);
    assert_eq!(snap1.gpu_temp, 52); // 回退候选值

    let _snap2 = svc.get_telemetry().unwrap();
    let snap3 = svc.get_telemetry().unwrap();
    assert!(snap3.gpu_available);
    assert_eq!(snap3.gpu_temp, 54);
    assert!(snap3.gpu_temp_verified);
}

#[test]
fn hotkey_scancodes_and_ec_pacing() {
    assert_eq!(decode_scancode(0xB0), HotkeyEvent::FanModeSwitch);
    assert_eq!(decode_scancode(0xA7), HotkeyEvent::FanBoostUpdate);
    assert_eq!(decode_scancode(0x3B), HotkeyEvent::KeyboardLedLevel(0));
    assert_eq!(decode_scancode(0x3F), HotkeyEvent::KeyboardLedLevel(4));
    assert_eq!(decode_scancode(0x40), HotkeyEvent::WinKeyLock(true));
    assert_eq!(decode_scancode(0x41), HotkeyEvent::WinKeyLock(false));
    assert_eq!(decode_scancode(0xB8), HotkeyEvent::FnLockChange);
    assert_eq!(decode_scancode(0x99), HotkeyEvent::Unknown(0x99));

    // 验证 >=10ms 节流
    let paced_bus = MockEcBus::with_options(true, false, Duration::from_millis(10));
    let start = Instant::now();
    let _ = paced_bus.read_byte(ADDR_PROJECT_ID).unwrap();
    let _ = paced_bus.read_byte(ADDR_PROJECT_ID).unwrap();
    assert!(start.elapsed() >= Duration::from_millis(18));
}

#[test]
fn readback_mismatch_is_caught_and_audited() {
    let bus = Arc::new(MockEcBus::new());
    bus.set_override_readback(Some((ADDR_MAFAN_CONTROL_BYTE, 0xFF)));
    let guard = SafetyGuard::new(
        bus,
        false,
        Arc::new(|| Ok(Vec::new())),
        temp_audit_path("mismatch"),
    );
    let err = guard
        .write_byte(ADDR_MAFAN_CONTROL_BYTE, 0x10, "test_mismatch", true)
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::ReadbackMismatch);
    let entries = guard.read_audit(10).unwrap();
    assert_eq!(entries.last().unwrap().status, AuditStatus::Error);
}

#[test]
fn fan_point_sanity_unused_tail_check() {
    let mut curve = [FanPoint {
        id: 0,
        up_t: 0,
        down_t: 48,
        duty: 0,
    }; 16];
    for (i, p) in curve.iter_mut().enumerate() {
        p.id = i as u8;
        if i > 0 {
            p.up_t = 40 + (i as u8) * 3;
            p.down_t = p.up_t + 3;
            p.duty = 40 + (i as u8) * 3;
        }
    }
    // 缺少 255 尾部必报错
    assert_eq!(
        validate_fan_curve(&curve, "CPU").unwrap_err().code,
        ErrorCode::InvalidFanCurve
    );
}

#[test]
fn sbs_battery_temp_and_cycle_count_decoding() {
    assert_eq!(hw_core::decode_sbs_temp_c(0xCC, 0x0B), Some(28.9));
    assert_eq!(hw_core::decode_sbs_temp_c(0xD6, 0x0B), Some(29.9));
    assert_eq!(hw_core::decode_sbs_temp_c(0x00, 0x00), None);
    assert_eq!(hw_core::decode_sbs_temp_c(0xFF, 0xFF), None);

    let bus = Arc::new(MockEcBus::new());
    let sys = Arc::new(SystemReader::with_process_lister(Arc::new(FakeLister(
        Vec::new(),
    ))));
    let svc = TelemetryService::new(bus, None, sys);
    let snap = svc.get_telemetry().unwrap();
    assert_eq!(snap.battery_ec_temp_c, Some(28.9));
    assert_eq!(snap.battery_cycle_count, Some(14));
}

#[test]
fn keyboard_0x078c_switch_and_bit4_autoclear() {
    let bus = Arc::new(MockEcBus::with_options(true, true, Duration::ZERO));
    bus.set_register(ADDR_SINGLEKBL_ENABLE, 0x60);
    let guard = Arc::new(SafetyGuard::new(
        bus.clone(),
        false,
        Arc::new(|| Ok(Vec::new())),
        temp_audit_path("kb-078c"),
    ));
    let ctrl = HardwareController::new(bus.clone(), guard);

    // 1. 仅改开关（档位保持 3）：纯写 0x62（保留 Bits3:2 / Bit0 且不置 Bit4）
    let res_off = ctrl.set_keyboard_basic(false, 3).unwrap();
    assert_eq!(res_off.register_0x078c, 0x62);
    assert_eq!(bus.write_log().last().copied(), Some((ADDR_SINGLEKBL_ENABLE, 0x62)));

    // 2. 切换亮度至 1 档：写入 0x30（Bit4=1），Mock EC 消费后回读自动变 0x20 仍校验通过
    let res_b1 = ctrl.set_keyboard_basic(true, 1).unwrap();
    assert_eq!(bus.write_log().last().copied(), Some((ADDR_SINGLEKBL_ENABLE, 0x30)));
    assert_eq!(res_b1.register_0x078c, 0x20);
    assert_eq!(res_b1.brightness, 1);
    assert!(res_b1.enabled);

    // 3. 保留低位（Bits3:2 / Bit0）回归测试
    bus.set_register(ADDR_SINGLEKBL_ENABLE, 0x65);
    let res_low_off = ctrl.set_keyboard_basic(false, 3).unwrap();
    assert_eq!(res_low_off.register_0x078c, 0x67);
    let res_low_b4 = ctrl.set_keyboard_basic(true, 4).unwrap();
    assert_eq!(bus.write_log().last().copied(), Some((ADDR_SINGLEKBL_ENABLE, 0x95)));
    assert_eq!(res_low_b4.register_0x078c, 0x85);

    // 4. 带 RGB 的完整写入仍被未验证护栏拦截
    let prev_len = bus.write_log().len();
    assert_eq!(
        ctrl.set_keyboard_backlight(true, 2, RgbColor { r: 255, g: 0, b: 0 })
            .unwrap_err()
            .code,
        ErrorCode::UnverifiedProtocol
    );
    assert_eq!(bus.write_log().len(), prev_len);
}
