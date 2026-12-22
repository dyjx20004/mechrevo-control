//! 人工单步实机验证脚手架（默认只读 `snapshot`；所有写入动作必须显式传入 `--allow-write --confirm UNLOCK_EC_WRITE`）。
//!
//! 警告：自动化流程严禁调用任何带 `--allow-write` 的子命令；`kb-probe` 仅用于人工盯屏验证单区键盘。

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use hw_core::registers::{
    ADDR_AP_OEM_BYTE4, ADDR_AP_OEM_BYTE6, ADDR_BATTERY_CYCLE_HI, ADDR_BATTERY_CYCLE_LO,
    ADDR_BATTERY_RSOC, ADDR_BATTERY_TEMP, ADDR_BATTERY_TEMP_HI, ADDR_CPU_FAN_RPM_HI,
    ADDR_CPU_FAN_RPM_LO, ADDR_CPU_TEMP_CANDIDATE, ADDR_CUSTOM_MODE_FLAG, ADDR_GPU_FAN_RPM_HI,
    ADDR_GPU_FAN_RPM_LO, ADDR_GPU_TEMP_CANDIDATE, ADDR_MAFAN_CONTROL_BYTE, ADDR_PL1, ADDR_PL2,
    ADDR_PL4, ADDR_PROJECT_ID, ADDR_RGB_B, ADDR_RGB_G, ADDR_RGB_R, ADDR_SINGLEKBL_ENABLE,
    ADDR_TRIGGER_BYTE, BatteryMode, KEYBOARD_BRIGHTNESS_MASK, KEYBOARD_BRIGHTNESS_SHIFT,
    KEYBOARD_POWER_DISABLE_MASK, PerfMode, combine_rpm,
};
use hw_core::telemetry::{decode_battery_mode, decode_mode, now_iso_utc};
use hw_core::{
    AcpiEcBus, EcBus, HardwareController, SafetyGuard, SystemReader, UNLOCK_CONFIRMATION,
    combine_le_u16, decode_sbs_temp_c,
};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let subcmd = args.first().map(String::as_str).unwrap_or("snapshot");
    let allow_write = args.iter().any(|a| a == "--allow-write");
    let confirm = arg_value(&args, "--confirm");
    let audit_path = arg_value(&args, "--audit-path")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("logs").join("hw_verify_audit.jsonl"));

    let sys = Arc::new(SystemReader::new());
    let conflicts = sys.detect_conflicts();
    let bus = Arc::new(AcpiEcBus::open(allow_write));
    if !bus.driver_ok() {
        eprintln!(
            "驱动打开失败: {}",
            bus.open_error().unwrap_or_else(|| "未知错误".to_string())
        );
        std::process::exit(1);
    }

    match subcmd {
        "snapshot" => run_snapshot(&*bus, &conflicts),
        "boost-test" => {
            let ctrl = build_unlocked_controller(bus, sys, audit_path, allow_write, confirm.as_deref());
            run_boost_test(&ctrl.0, &ctrl.1);
        }
        "mode-test" => {
            let mode = match arg_value(&args, "--mode").as_deref() {
                Some("office") => PerfMode::Office,
                Some("gaming") => PerfMode::Gaming,
                Some("turbo") => PerfMode::Turbo,
                other => {
                    eprintln!("必须指定 --mode office|gaming|turbo（当前: {other:?}）");
                    std::process::exit(2);
                }
            };
            let ctrl = build_unlocked_controller(bus, sys, audit_path, allow_write, confirm.as_deref());
            run_mode_test(&ctrl.0, &ctrl.1, mode);
        }
        "battery-test" => {
            let mode = match arg_value(&args, "--mode").as_deref() {
                Some("high") => BatteryMode::High,
                Some("middle") => BatteryMode::Middle,
                Some("low") => BatteryMode::Low,
                other => {
                    eprintln!("必须指定 --mode high|middle|low（当前: {other:?}）");
                    std::process::exit(2);
                }
            };
            let ctrl = build_unlocked_controller(bus, sys, audit_path, allow_write, confirm.as_deref());
            run_battery_test(&ctrl.0, &ctrl.1, mode);
        }
        "kb-probe" => {
            let step = arg_value(&args, "--step").unwrap_or_default();
            let extra = arg_value(&args, "--value");
            run_kb_probe(&*bus, &conflicts, &audit_path, allow_write, confirm.as_deref(), &step, extra.as_deref());
        }
        other => {
            eprintln!(
                "未知子命令: {other}\n用法: hw_verify [snapshot | boost-test | mode-test | battery-test | kb-probe]"
            );
            std::process::exit(2);
        }
    }
}

fn arg_value(args: &[String], key: &str) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == key {
            return args.get(i + 1).cloned();
        }
        if let Some(v) = args[i].strip_prefix(&format!("{key}=")) {
            return Some(v.to_string());
        }
        i += 1;
    }
    None
}

fn run_snapshot(bus: &dyn EcBus, conflicts: &Result<Vec<String>, String>) {
    let r = |addr: u16| bus.read_byte(addr).unwrap_or(0);
    let pid = r(ADDR_PROJECT_ID);
    let raw_751 = r(ADDR_MAFAN_CONTROL_BYTE);
    let raw_726 = r(ADDR_CUSTOM_MODE_FLAG);
    let pl1 = r(ADDR_PL1);
    let pl2 = r(ADDR_PL2);
    let pl4 = r(ADDR_PL4);
    let raw_7c6 = r(ADDR_AP_OEM_BYTE6);
    let raw_7a6 = r(ADDR_AP_OEM_BYTE4);
    let raw_78c = r(ADDR_SINGLEKBL_ENABLE);
    let raw_767 = r(ADDR_TRIGGER_BYTE);
    let rgb = (r(ADDR_RGB_R), r(ADDR_RGB_G), r(ADDR_RGB_B));
    let cpu_rpm = combine_rpm(r(ADDR_CPU_FAN_RPM_HI), r(ADDR_CPU_FAN_RPM_LO));
    let gpu_rpm = combine_rpm(r(ADDR_GPU_FAN_RPM_HI), r(ADDR_GPU_FAN_RPM_LO));
    let bat_rsoc = r(ADDR_BATTERY_RSOC);
    let bat_t_lo = r(ADDR_BATTERY_TEMP);
    let bat_t_hi = r(ADDR_BATTERY_TEMP_HI);
    let bat_temp = decode_sbs_temp_c(bat_t_lo, bat_t_hi);
    let cycles = combine_le_u16(r(ADDR_BATTERY_CYCLE_LO), r(ADDR_BATTERY_CYCLE_HI));
    let cpu_cand = r(ADDR_CPU_TEMP_CANDIDATE);
    let gpu_cand = r(ADDR_GPU_TEMP_CANDIDATE);

    println!("=== GM5HG0A 只读快照 ({}) ===", now_iso_utc());
    println!("ProjectID (0x0740) : 0x{pid:02X} ({pid})");
    println!("OEM 冲突进程       : {:?}", conflicts);
    println!(
        "性能模式           : 0x0751=0x{raw_751:02X} 0x0726=0x{raw_726:02X} => {:?} (fan_boost={})",
        decode_mode(raw_751, raw_726),
        (raw_751 & 0x40) != 0
    );
    println!("功耗墙 (0x0783..85): PL1={pl1}W PL2={pl2}W PL4={pl4}W");
    println!("RamFan1p5 (0x07C6) : 0x{raw_7c6:02X} (Bit2={})", (raw_7c6 & 0x04) != 0);
    println!(
        "电池保护 (0x07A6)  : 0x{raw_7a6:02X} => {:?}",
        decode_battery_mode(raw_7a6)
    );
    println!(
        "键盘背光 (UNVER)   : 0x078C=0x{raw_78c:02X} (Bit4={} Bit1={} level={}) 0x0767=0x{raw_767:02X} RGB=({},{},{})",
        (raw_78c & 0x10) >> 4,
        (raw_78c & 0x02) >> 1,
        (raw_78c & KEYBOARD_BRIGHTNESS_MASK) >> KEYBOARD_BRIGHTNESS_SHIFT,
        rgb.0,
        rgb.1,
        rgb.2
    );
    println!("双风扇 RPM         : CPU={cpu_rpm}  GPU={gpu_rpm} (0x046C/0x046B)");
    println!(
        "电池遥测 (SBS)     : RSOC={bat_rsoc}%  Temp={bat_temp:?}°C (raw=0x{bat_t_hi:02X}{bat_t_lo:02X})  Cycles={cycles}"
    );
    println!("温度候选 (UNVER)   : CPU 0x043E={cpu_cand}°C  GPU 0x044F={gpu_cand}°C");
}

fn build_unlocked_controller(
    bus: Arc<AcpiEcBus>,
    sys: Arc<SystemReader>,
    audit_path: PathBuf,
    allow_write: bool,
    confirm: Option<&str>,
) -> (Arc<AcpiEcBus>, HardwareController) {
    if !allow_write || confirm != Some(UNLOCK_CONFIRMATION) {
        eprintln!("写入子命令必须显式传入 --allow-write --confirm {UNLOCK_CONFIRMATION}");
        std::process::exit(2);
    }
    let conflict_sys = Arc::clone(&sys);
    let guard = Arc::new(SafetyGuard::new(
        bus.clone(),
        true,
        Arc::new(move || conflict_sys.detect_conflicts()),
        audit_path,
    ));
    if let Err(e) = guard.set_read_only(false, confirm) {
        eprintln!("解锁写入锁失败: {e}");
        std::process::exit(1);
    }
    let ctrl = HardwareController::new(bus.clone(), guard);
    (bus, ctrl)
}

fn run_boost_test(bus: &AcpiEcBus, ctrl: &HardwareController) {
    let orig_751 = bus.read_byte(ADDR_MAFAN_CONTROL_BYTE).expect("读取 0x0751 失败");
    let orig_boost = (orig_751 & 0x40) != 0;
    println!("[boost-test] 原始 0x0751=0x{orig_751:02X} (boost={orig_boost}) -> 切换为 {}", !orig_boost);
    let res = ctrl.set_fan_boost(!orig_boost);
    println!("[boost-test] 切换结果: {res:?}");
    thread::sleep(Duration::from_secs(3));
    let cpu_rpm = combine_rpm(
        bus.read_byte(ADDR_CPU_FAN_RPM_HI).unwrap_or(0),
        bus.read_byte(ADDR_CPU_FAN_RPM_LO).unwrap_or(0),
    );
    let gpu_rpm = combine_rpm(
        bus.read_byte(ADDR_GPU_FAN_RPM_HI).unwrap_or(0),
        bus.read_byte(ADDR_GPU_FAN_RPM_LO).unwrap_or(0),
    );
    println!("[boost-test] 3s 后 RPM: CPU={cpu_rpm} GPU={gpu_rpm}");
    let back = ctrl.set_fan_boost(orig_boost);
    println!("[boost-test] 恢复原状: {back:?}");
    ctrl.try_safe_shutdown();
}

fn run_mode_test(bus: &AcpiEcBus, ctrl: &HardwareController, target: PerfMode) {
    let orig_751 = bus.read_byte(ADDR_MAFAN_CONTROL_BYTE).expect("读取 0x0751 失败");
    let orig_726 = bus.read_byte(ADDR_CUSTOM_MODE_FLAG).expect("读取 0x0726 失败");
    let orig_mode = decode_mode(orig_751, orig_726).unwrap_or(PerfMode::Gaming);
    println!("[mode-test] 原始模式={orig_mode:?} (0x0751=0x{orig_751:02X}) -> 切换至 {target:?}");
    let res = ctrl.set_performance_mode(target, None);
    println!("[mode-test] 切换结果: {res:?}");
    thread::sleep(Duration::from_secs(2));
    if orig_mode != PerfMode::Custom {
        let back = ctrl.set_performance_mode(orig_mode, None);
        println!("[mode-test] 恢复原模式: {back:?}");
    }
    ctrl.try_safe_shutdown();
}

fn run_battery_test(bus: &AcpiEcBus, ctrl: &HardwareController, target: BatteryMode) {
    let orig_7a6 = bus.read_byte(ADDR_AP_OEM_BYTE4).expect("读取 0x07A6 失败");
    let orig_mode = decode_battery_mode(orig_7a6).unwrap_or(BatteryMode::High);
    println!("[battery-test] 原始 0x07A6=0x{orig_7a6:02X} ({orig_mode:?}) -> 切换至 {target:?}");
    let res = ctrl.set_battery_mode(target);
    println!("[battery-test] 切换结果: {res:?}");
    let after = bus.read_byte(ADDR_AP_OEM_BYTE4).unwrap_or(0);
    println!("[battery-test] 低 4 位保留核查: 原=0x{:X} 现=0x{:X}", orig_7a6 & 0x0F, after & 0x0F);
    let back = ctrl.set_battery_mode(orig_mode);
    println!("[battery-test] 恢复原档: {back:?}");
    ctrl.try_safe_shutdown();
}

fn run_kb_probe(
    bus: &AcpiEcBus,
    conflicts: &Result<Vec<String>, String>,
    audit_path: &PathBuf,
    allow_write: bool,
    confirm: Option<&str>,
    step: &str,
    extra: Option<&str>,
) {
    if !allow_write || confirm != Some(UNLOCK_CONFIRMATION) {
        eprintln!("kb-probe 必须显式传入 --allow-write --confirm {UNLOCK_CONFIRMATION}");
        std::process::exit(2);
    }
    if !matches!(conflicts, Ok(v) if v.is_empty()) {
        eprintln!("检测到原厂冲突或检测失败，拒绝执行 kb-probe: {conflicts:?}");
        std::process::exit(1);
    }
    let pid = bus.read_byte(ADDR_PROJECT_ID).unwrap_or(0);
    if pid != 0x19 {
        eprintln!("ProjectID=0x{pid:02X} != 0x19，拒绝执行 kb-probe");
        std::process::exit(1);
    }

    eprintln!("⚠ 警告：kb-probe 仅限人工盯屏验证 UNVERIFIED 单区键盘寄存器 0x078C！");
    let before = bus.read_byte(ADDR_SINGLEKBL_ENABLE).expect("读取 0x078C 失败");
    let target = match step {
        "bit1-on" => before | KEYBOARD_POWER_DISABLE_MASK,
        "bit1-off" => before & !KEYBOARD_POWER_DISABLE_MASK,
        "level" => {
            let lvl: u8 = extra.and_then(|s| s.parse().ok()).unwrap_or(99);
            if lvl > 4 {
                eprintln!("level 必须通过 --value 0..=4 指定");
                std::process::exit(2);
            }
            (before & 0x1F) | 0x10 | (lvl << KEYBOARD_BRIGHTNESS_SHIFT)
        }
        "restore" => {
            let raw = extra.unwrap_or("").trim_start_matches("0x").trim_start_matches("0X");
            match u8::from_str_radix(raw, 16) {
                Ok(v) => v,
                Err(_) => {
                    eprintln!("restore 必须通过 --value <hex> 指定，例如 --value 0x62");
                    std::process::exit(2);
                }
            }
        }
        other => {
            eprintln!("未知 kb-probe 步骤: {other}（支持 bit1-on | bit1-off | level | restore）");
            std::process::exit(2);
        }
    };

    println!("[kb-probe] 0x078C: 0x{before:02X} -> 0x{target:02X} (step={step})");
    // 注意：AcpiEcBus 底层仍校验白名单，此处仅用于人工实验，默认白名单拦截生效时会报错提示。
    let write_res = bus.write_byte(ADDR_SINGLEKBL_ENABLE, target);
    let after = bus.read_byte(ADDR_SINGLEKBL_ENABLE).ok();
    println!("[kb-probe] 结果={write_res:?}  回读={after:?}");
    if let Some(parent) = audit_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(audit_path) {
        let line = serde_json::json!({
            "timestamp": now_iso_utc(),
            "action": format!("kb_probe:{step}"),
            "register": "0x078C",
            "before": before,
            "value": target,
            "after": after,
            "status": if write_res.is_ok() { "ok" } else { "denied" },
            "reason": write_res.err().map(|e| e.to_string()),
        });
        let _ = writeln!(f, "{line}");
    }
}
