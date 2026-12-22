//! NVML 只读 GPU 遥测封装（支持 D3Cold 瞬时失败后自动恢复）。

use std::time::{Duration, Instant};

use nvml_wrapper::Nvml;
use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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

impl NvmlReport {
    pub fn unavailable(name: Option<String>, error: impl Into<String>) -> Self {
        Self {
            available: false,
            error: Some(error.into()),
            name,
            ..Self::default()
        }
    }
}

pub trait GpuTelemetrySource: Send + Sync {
    fn read(&self) -> NvmlReport;
    fn available(&self) -> bool;
    fn device_name(&self) -> Option<String>;
}

struct NvmlInner {
    nvml: Option<Nvml>,
    device_index: u32,
    device_name: Option<String>,
    last_error: Option<String>,
    last_init_attempt: Option<Instant>,
}

pub struct NvmlReader {
    explicit_index: Option<u32>,
    reinit_cooldown: Duration,
    inner: Mutex<NvmlInner>,
}

impl Default for NvmlReader {
    fn default() -> Self {
        Self::new(None)
    }
}

impl NvmlReader {
    pub fn new(device_index: Option<u32>) -> Self {
        let reader = Self {
            explicit_index: device_index,
            reinit_cooldown: Duration::from_secs(15),
            inner: Mutex::new(NvmlInner {
                nvml: None,
                device_index: 0,
                device_name: None,
                last_error: None,
                last_init_attempt: None,
            }),
        };
        let mut st = reader.inner.lock();
        reader.try_init_locked(&mut st);
        drop(st);
        reader
    }

    fn try_init_locked(&self, st: &mut NvmlInner) {
        st.last_init_attempt = Some(Instant::now());
        let nvml = match Nvml::init() {
            Ok(n) => n,
            Err(e) => {
                st.nvml = None;
                st.last_error = Some(format!("nvmlInit 失败: {e}"));
                return;
            }
        };
        let count = match nvml.device_count() {
            Ok(c) if c > 0 => c,
            Ok(_) => {
                st.nvml = None;
                st.last_error = Some("未发现可用的 NVIDIA GPU 设备".to_string());
                return;
            }
            Err(e) => {
                st.nvml = None;
                st.last_error = Some(format!("nvmlDeviceGetCount 失败: {e}"));
                return;
            }
        };

        let mut candidates: Vec<(u32, String)> = Vec::new();
        for idx in 0..count {
            if let Ok(dev) = nvml.device_by_index(idx) {
                let name = dev
                    .name()
                    .unwrap_or_else(|_| format!("NVIDIA GPU {idx}"));
                candidates.push((idx, name));
            }
        }
        let chosen = if let Some(target) = self.explicit_index {
            candidates.into_iter().find(|(i, _)| *i == target)
        } else {
            candidates
                .iter()
                .find(|(_, n)| n.to_ascii_uppercase().contains("RTX 4060"))
                .or_else(|| {
                    candidates
                        .iter()
                        .find(|(_, n)| n.to_ascii_uppercase().contains("NVIDIA"))
                })
                .or_else(|| candidates.first())
                .cloned()
        };

        match chosen {
            Some((idx, name)) => {
                st.nvml = Some(nvml);
                st.device_index = idx;
                st.device_name = Some(name);
                st.last_error = None;
            }
            None => {
                st.nvml = None;
                st.last_error = Some("未找到匹配的 NVIDIA GPU".to_string());
            }
        }
    }
}

impl GpuTelemetrySource for NvmlReader {
    fn available(&self) -> bool {
        let st = self.inner.lock();
        st.nvml.is_some() && st.last_error.is_none()
    }

    fn device_name(&self) -> Option<String> {
        self.inner.lock().device_name.clone()
    }

    fn read(&self) -> NvmlReport {
        let mut st = self.inner.lock();
        if st.nvml.is_none() {
            let should_retry = st
                .last_init_attempt
                .map(|t| t.elapsed() >= self.reinit_cooldown)
                .unwrap_or(true);
            if should_retry {
                self.try_init_locked(&mut st);
            }
        }

        let Some(nvml) = st.nvml.as_ref() else {
            return NvmlReport::unavailable(
                st.device_name.clone(),
                st.last_error
                    .clone()
                    .unwrap_or_else(|| "NVML 不可用".to_string()),
            );
        };

        let sample = (|| -> Result<NvmlReport, String> {
            let dev = nvml
                .device_by_index(st.device_index)
                .map_err(|e| format!("device_by_index 失败: {e}"))?;
            let temp = dev
                .temperature(TemperatureSensor::Gpu)
                .map_err(|e| format!("temperature 失败: {e}"))?;
            let power_mw = dev
                .power_usage()
                .map_err(|e| format!("power_usage 失败: {e}"))?;
            let util = dev
                .utilization_rates()
                .map_err(|e| format!("utilization_rates 失败: {e}"))?;
            let mem = dev
                .memory_info()
                .map_err(|e| format!("memory_info 失败: {e}"))?;
            let clock = dev
                .clock_info(Clock::Graphics)
                .map_err(|e| format!("clock_info 失败: {e}"))?;

            let mib = 1024.0 * 1024.0;
            Ok(NvmlReport {
                available: true,
                error: None,
                name: st
                    .device_name
                    .clone()
                    .or_else(|| Some("NVIDIA GPU".to_string())),
                temperature_c: Some(temp),
                power_w: Some(((f64::from(power_mw) / 1000.0) * 100.0).round() / 100.0),
                power_mw: Some(power_mw),
                utilization_gpu_pct: Some(util.gpu),
                utilization_memory_pct: Some(util.memory),
                memory_used_mb: Some(((mem.used as f64 / mib) * 10.0).round() / 10.0),
                memory_total_mb: Some(((mem.total as f64 / mib) * 10.0).round() / 10.0),
                memory_free_mb: Some(((mem.free as f64 / mib) * 10.0).round() / 10.0),
                core_clock_mhz: Some(clock),
            })
        })();

        match sample {
            Ok(report) => {
                // 成功读取时清空瞬时错误，从 D3Cold 休眠自动恢复。
                st.last_error = None;
                report
            }
            Err(err) => {
                st.last_error = Some(err.clone());
                NvmlReport::unavailable(st.device_name.clone(), err)
            }
        }
    }
}
