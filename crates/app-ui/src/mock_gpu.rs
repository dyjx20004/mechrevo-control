//! `--mock` 模式下使用的 RTX 4060 Laptop 8GB 模拟遥测源。

use std::sync::atomic::{AtomicU64, Ordering};

use hw_core::{GpuTelemetrySource, NvmlReport};

pub struct MockGpuSource {
    tick: AtomicU64,
}

impl MockGpuSource {
    pub fn new() -> Self {
        Self {
            tick: AtomicU64::new(0),
        }
    }
}

impl GpuTelemetrySource for MockGpuSource {
    fn read(&self) -> NvmlReport {
        let t = self.tick.fetch_add(1, Ordering::Relaxed) as f64;
        let wave = (t * 0.35).sin();
        let temp = (46.0 + wave * 3.0).round() as u32;
        let power_w = ((18.5 + wave * 4.2) * 100.0).round() / 100.0;
        let util = (16.0 + wave * 8.0).clamp(0.0, 100.0).round() as u32;
        let mem_used = ((1420.0 + wave * 80.0) * 10.0).round() / 10.0;
        let mem_total = 8188.0;
        let mem_free = ((mem_total - mem_used) * 10.0).round() / 10.0;

        NvmlReport {
            available: true,
            error: None,
            name: Some("NVIDIA GeForce RTX 4060 Laptop GPU (Mock)".to_string()),
            temperature_c: Some(temp),
            power_w: Some(power_w),
            power_mw: Some((power_w * 1000.0).round() as u32),
            utilization_gpu_pct: Some(util),
            utilization_memory_pct: Some((util / 2).max(4)),
            memory_used_mb: Some(mem_used),
            memory_total_mb: Some(mem_total),
            memory_free_mb: Some(mem_free),
            core_clock_mhz: Some((1560.0 + wave * 120.0).round() as u32),
        }
    }

    fn available(&self) -> bool {
        true
    }

    fn device_name(&self) -> Option<String> {
        Some("NVIDIA GeForce RTX 4060 Laptop GPU (Mock)".to_string())
    }
}
