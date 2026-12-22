from __future__ import annotations

import ctypes
import struct
import tempfile
import threading
import time
import unittest
from pathlib import Path

from prototype.hw import ec_bus
from prototype.hw.controller import HardwareController
from prototype.hw.ec_bus import (
    AcpiEcBus,
    EcRegisterNotAllowed,
    EcWriteDisabledError,
    MockEcBus,
)
from prototype.hw.guard import GuardError, SafetyGuard
from prototype.hw.nvml_reader import NvmlReader
from prototype.hw.registers import (
    ADDR_AP_OEM_BYTE4,
    ADDR_AP_OEM_BYTE6,
    ADDR_CPU_FAN_RPM_HI,
    ADDR_CPU_FAN_RPM_LO,
    ADDR_CPU_FAN_DOWN_BASE,
    ADDR_CUSTOM_MODE_FLAG,
    ADDR_FAN_TABLE_CTRL,
    ADDR_FAN_TABLE_STATUS1,
    ADDR_FAN_TABLE_STATUS2,
    ADDR_GPU_FAN_RPM_HI,
    ADDR_GPU_FAN_RPM_LO,
    ADDR_MAFAN_CONTROL_BYTE,
    ADDR_PL1,
    ADDR_PL2,
    ADDR_PL4,
    ADDR_SINGLEKBL_ENABLE,
    ADDR_TRIGGER_BYTE,
    DEFAULT_FAN_TABLES,
    KEYBOARD_PROTOCOL_STATUS,
    clone_default_fan_table,
    combine_rpm,
    duty_percent_to_raw,
    duty_raw_to_percent,
    fan_curve_to_ec_plan,
)
from prototype.hw.sys_reader import SystemReader
from prototype.hw.telemetry import TelemetryService
from prototype.tests.helpers import (
    FakeClock,
    FakeKernel32,
    FakeNvmlReader,
    FakeSystemReader,
    make_mock_bus,
)


class _ProtocolBase(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.audit_path = Path(self._tmp.name) / "logs" / "audit.jsonl"
        self.bus, self.clock = make_mock_bus()
        self.guard = SafetyGuard(
            self.bus,
            read_only=False,
            conflict_detector=lambda: [],
            audit_path=self.audit_path,
            time_fn=self.clock.time,
        )
        self.controller = HardwareController(
            self.bus,
            self.guard,
            sleep_fn=self.clock.sleep,
            poll_interval=0.0,
        )
        self.sys = FakeSystemReader()
        self.nvml = FakeNvmlReader()
        self.telemetry = TelemetryService(self.bus, self.nvml, self.sys)

    @staticmethod
    def gaming_curves():
        table = clone_default_fan_table("gaming")
        return table["cpu"], table["gpu"]


class TestEcProtocol(_ProtocolBase):
    def test_fan_rpm_cpu_and_noncontiguous_gpu_byte_order(self) -> None:
        tel = self.telemetry.get_telemetry()
        self.assertEqual(tel["cpu_fan_rpm"], 0x08FA)
        self.assertEqual(tel["gpu_fan_rpm"], 0x0941)
        # 故意让非连续高低字节的值不同，防止错误地相邻拼接。
        self.bus.set_register(ADDR_CPU_FAN_RPM_HI, 0x12)
        self.bus.set_register(ADDR_CPU_FAN_RPM_LO, 0x34)
        self.bus.set_register(ADDR_GPU_FAN_RPM_HI, 0x56)  # 0x046C
        self.bus.set_register(ADDR_GPU_FAN_RPM_LO, 0x78)  # 0x046B
        tel2 = self.telemetry.get_telemetry()
        self.assertEqual(tel2["cpu_fan_rpm"], 0x1234)
        self.assertEqual(tel2["gpu_fan_rpm"], 0x5678)
        self.assertEqual(combine_rpm(0x09, 0x41), 2369)
        with self.assertRaises(ValueError):
            combine_rpm(256, 0)

    def test_duty_percent_raw_scaling_0_to_200(self) -> None:
        self.assertEqual(duty_percent_to_raw(0), 0)
        self.assertEqual(duty_percent_to_raw(50), 100)
        self.assertEqual(duty_percent_to_raw(100), 200)
        self.assertEqual(duty_raw_to_percent(0), 0)
        self.assertEqual(duty_raw_to_percent(200), 100)
        for bad in (-1, 101, True, 1.5):
            with self.assertRaises(ValueError):
                duty_percent_to_raw(bad)  # type: ignore[arg-type]

    def test_mock_bus_global_lock_and_10ms_interval(self) -> None:
        ec_bus._reset_bus_timing_for_tests()
        clk = FakeClock()
        bus1 = MockEcBus(clock=clk.time, sleeper=clk.sleep, min_interval=0.010)
        bus2 = MockEcBus(clock=clk.time, sleeper=clk.sleep, min_interval=0.010)
        bus1.read_byte(0x0740)
        bus2.read_byte(0x0740)
        self.assertEqual(len(clk.sleep_calls), 2)
        self.assertTrue(all(abs(value - 0.010) < 1e-12 for value in clk.sleep_calls))
        with self.assertRaises(ValueError):
            MockEcBus(clock=clk.time, sleeper=clk.sleep, min_interval=0.009)

        # 多线程跨两个实例并发访问：记录实际进入 _read_locked 的逻辑时间戳，
        # 必须被全局互斥锁严格串行且相邻起点间隔 >= 10ms。
        starts: list[float] = []
        starts_lock = threading.Lock()

        class RecordingBus(MockEcBus):
            def _read_locked(self, addr: int) -> int:
                with starts_lock:
                    starts.append(clk2.time())
                return super()._read_locked(addr)

        ec_bus._reset_bus_timing_for_tests()
        clk2 = FakeClock()
        rb1 = RecordingBus(clock=clk2.time, sleeper=clk2.sleep)
        rb2 = RecordingBus(clock=clk2.time, sleeper=clk2.sleep)

        def worker(bus: MockEcBus, count: int) -> None:
            for _ in range(count):
                bus.read_byte(0x0740)

        threads = [
            threading.Thread(target=worker, args=(rb1, 8)),
            threading.Thread(target=worker, args=(rb2, 8)),
            threading.Thread(target=worker, args=(rb1, 8)),
            threading.Thread(target=worker, args=(rb2, 8)),
        ]
        for t in threads:
            t.start()
        for t in threads:
            t.join(timeout=10)
            self.assertFalse(t.is_alive())
        ordered = sorted(starts)
        self.assertEqual(len(ordered), 32)
        for prev, cur in zip(ordered, ordered[1:]):
            self.assertGreaterEqual(cur - prev, 0.010 - 1e-9)

    def test_acpibus_readonly_never_issues_write_ioctl(self) -> None:
        clk = FakeClock()
        ec_bus._reset_bus_timing_for_tests()
        fake = FakeKernel32(mirror={0x0740: 0x19})
        bus = AcpiEcBus(
            allow_write=False,
            kernel32=fake,
            clock=clk.time,
            sleeper=clk.sleep,
        )
        self.assertTrue(bus.driver_ok)
        self.assertFalse(bus.write_capable)
        self.assertEqual(bus.read_byte(0x0740), 0x19)
        self.assertEqual(len(fake.ioctl_calls), 1)
        self.assertEqual(fake.ioctl_calls[0][0], 0x9C40A488)
        self.assertEqual(struct.unpack("<i", fake.ioctl_calls[0][1])[0], 0x0740)
        # 驱动要求 RW 句柄权限；软件只读护栏保证写调用在 ioctl 前抛错。
        self.assertEqual(
            fake.create_calls[0]["access"],
            AcpiEcBus.GENERIC_READ | AcpiEcBus.GENERIC_WRITE,
        )
        with self.assertRaises(EcWriteDisabledError):
            bus.write_byte(ADDR_MAFAN_CONTROL_BYTE, 0x10)
        self.assertEqual(len(fake.ioctl_calls), 1)
        self.assertEqual(fake.mirror[0x0740], 0x19)
        bus.close()
        self.assertEqual(len(fake.closed_handles), 1)

    def test_acpibus_write_requires_allow_write_and_whitelist(self) -> None:
        clk = FakeClock()
        ec_bus._reset_bus_timing_for_tests()
        fake = FakeKernel32(mirror={0x0751: 0x00})
        bus = AcpiEcBus(
            allow_write=True,
            kernel32=fake,
            clock=clk.time,
            sleeper=clk.sleep,
        )
        self.assertEqual(
            fake.create_calls[0]["access"],
            AcpiEcBus.GENERIC_READ | AcpiEcBus.GENERIC_WRITE,
        )
        for forbidden in (0x07AB, 0x078C, 0x1234, 0x043E):
            with self.assertRaises(EcRegisterNotAllowed):
                bus.write_byte(forbidden, 1)
        self.assertEqual(fake.ioctl_calls, [])
        self.assertEqual(bus.write_byte(0x0751, 0x50), 0x50)
        self.assertEqual(len(fake.ioctl_calls), 1)
        code, raw = fake.ioctl_calls[0]
        self.assertEqual(code, 0x9C40A48C)
        self.assertEqual(struct.unpack("<ii", raw), (0x0751, 0x50))
        self.assertEqual(bus.read_byte(0x0751), 0x50)
        bus.close()

    def test_mock_enforce_whitelist_option(self) -> None:
        bus, _ = make_mock_bus(enforce_whitelist=True)
        with self.assertRaises(EcRegisterNotAllowed):
            bus.write_byte(0x07AB, 1)
        self.assertEqual(bus.write_byte(0x0751, 0x10), 0x10)

    def test_fan_curve_write_layout_duty_scale_and_enable_bit(self) -> None:
        cpu, gpu = self.gaming_curves()
        self.bus.set_register(ADDR_CPU_FAN_DOWN_BASE, 0xAB)  # 原厂不写 Down[0]
        result = self.controller.set_fan_curve(cpu, gpu, enable=True)
        self.assertTrue(result["enabled"])
        self.assertEqual(result["written_registers"], 94)
        self.assertEqual(self.bus.registers[ADDR_AP_OEM_BYTE6] & 0x04, 0x04)
        # UpT 错位映射：EC_UP[i]=JSON[i+1].UpT，顶部写 0xFF。
        self.assertEqual(self.bus.registers[0x0F00], cpu[1]["up_t"])
        self.assertEqual(self.bus.registers[0x0F0E], cpu[15]["up_t"])
        self.assertEqual(self.bus.registers[0x0F0F], 255)
        # DownT 错位映射：EC_DOWN[i+1]=JSON[i].DownT，Down[0] 不被改写。
        self.assertEqual(self.bus.registers[0x0F10], 0xAB)
        self.assertEqual(self.bus.registers[0x0F11], cpu[0]["down_t"])
        self.assertEqual(self.bus.registers[0x0F1F], cpu[14]["down_t"])
        # Duty 写入 percent * 2。
        for i in range(16):
            self.assertEqual(
                self.bus.registers[0x0F20 + i], cpu[i]["duty"] * 2
            )
            self.assertEqual(
                self.bus.registers[0x0F50 + i], gpu[i]["duty"] * 2
            )
        self.assertEqual(self.bus.registers[0x0F50], 0)
        self.assertEqual(self.bus.registers[0x0F50 + 9], 190)
        # 写序列：先清 Bit2 → 94 字节表 → 按原厂判据恢复 Bit2。
        log = self.bus.write_log
        self.assertEqual(len(log), 96)
        self.assertEqual(log[0], (ADDR_AP_OEM_BYTE6, 0x00))
        self.assertEqual(log[-1], (ADDR_AP_OEM_BYTE6, 0x04))
        plan = fan_curve_to_ec_plan(cpu, gpu)
        self.assertEqual(log[1:-1], plan)
        self.assertEqual(len(plan), 94)
        self.assertEqual(result["fan_table"]["gpu"][9]["duty"], 95)
        self.assertEqual(result["fan_table"]["cpu"][0]["up_t"], 0)
        self.assertEqual(result["fan_table"]["cpu"][1]["up_t"], cpu[1]["up_t"])

    def test_fan_curve_disable_preserves_whisper_bits(self) -> None:
        cpu, gpu = self.gaming_curves()
        self.bus.set_register(ADDR_AP_OEM_BYTE6, 0x03)
        result = self.controller.set_fan_curve(cpu, gpu, enable=False)
        self.assertFalse(result["enabled"])
        self.assertEqual(self.bus.registers[ADDR_AP_OEM_BYTE6], 0x03)
        self.assertEqual(self.bus.write_log[0], (ADDR_AP_OEM_BYTE6, 0x03))
        self.assertEqual(self.bus.write_log[-1], (ADDR_AP_OEM_BYTE6, 0x03))

    def test_reset_default_fan_curve_magic_sequence_all_modes(self) -> None:
        expected_codes = {"gaming": 2, "office": 3, "turbo": 1}
        for idx, (mode, code) in enumerate(expected_codes.items()):
            with self.subTest(mode=mode):
                self.bus.write_log.clear()
                result = self.controller.reset_fan_curve_default(mode)
                magic = [
                    item
                    for item in self.bus.write_log
                    if item[0]
                    in (
                        ADDR_FAN_TABLE_CTRL,
                        ADDR_FAN_TABLE_STATUS1,
                        ADDR_FAN_TABLE_STATUS2,
                    )
                ]
                self.assertEqual(
                    magic,
                    [
                        (ADDR_FAN_TABLE_CTRL, code),
                        (ADDR_FAN_TABLE_STATUS1, 0xFD),
                        (ADDR_FAN_TABLE_STATUS2, 0xC9),
                    ],
                )
                self.assertTrue(result["reset"])
                self.assertEqual(result["mode"], mode)
                default = clone_default_fan_table(mode)
                self.assertEqual(result["fan_table"]["cpu"], default["cpu"])
                self.assertEqual(result["fan_table"]["gpu"], default["gpu"])
                self.assertEqual(
                    self.bus.registers[ADDR_FAN_TABLE_CTRL],
                    default["gpu"][15]["duty"] * 2,
                )

    def test_performance_mode_custom_order_rmw_and_readback(self) -> None:
        self.bus.set_register(ADDR_MAFAN_CONTROL_BYTE, 0x40)  # Gaming + FanBoost
        self.bus.set_register(ADDR_CUSTOM_MODE_FLAG, 0x01)
        result = self.controller.set_performance_mode("custom", 45, 60, 90)
        self.assertEqual(
            self.bus.write_log[:5],
            [
                (ADDR_MAFAN_CONTROL_BYTE, 0x40),
                (ADDR_CUSTOM_MODE_FLAG, 0x81),
                (ADDR_PL1, 45),
                (ADDR_PL2, 60),
                (ADDR_PL4, 90),
            ],
        )
        self.assertEqual(result["mode"], "custom")
        self.assertTrue(result["fan_boost"])
        self.assertEqual(result["power_limits"]["pl1"], 45)
        self.assertEqual(result["power_limits"]["pl2"], 60)
        self.assertEqual(result["power_limits"]["pl4"], 90)
        self.assertTrue(result["power_limits_written"])

        self.bus.write_log.clear()
        preset = self.controller.set_performance_mode("turbo", 80, 80, 100)
        self.assertEqual(
            self.bus.write_log[:5],
            [
                (ADDR_MAFAN_CONTROL_BYTE, 0x50),
                (ADDR_CUSTOM_MODE_FLAG, 0x01),
                (ADDR_PL1, 80),
                (ADDR_PL2, 80),
                (ADDR_PL4, 100),
            ],
        )
        self.assertEqual(preset["mode"], "turbo")
        self.assertEqual(preset["register_0x0751"], 0x50)

        self.bus.write_log.clear()
        gaming = self.controller.set_performance_mode("gaming")
        self.assertEqual(
            self.bus.write_log,
            [(ADDR_MAFAN_CONTROL_BYTE, 0x40), (ADDR_CUSTOM_MODE_FLAG, 0x01)],
        )
        self.assertEqual(gaming["mode"], "gaming")
        self.assertEqual(gaming["power_limits"]["pl1"], 80)

    def test_custom_mode_requires_all_three_pl_values(self) -> None:
        for args in (
            ("custom",),
            ("custom", 45, None, 90),
            ("office", 35, 35, None),
        ):
            with self.subTest(args=args):
                with self.assertRaises(GuardError) as ctx:
                    self.controller.set_performance_mode(*args)
                self.assertEqual(ctx.exception.code, "INVALID_POWER_LIMITS")
        self.assertEqual(self.bus.write_log, [])

    def test_fan_boost_preserves_other_mode_bits(self) -> None:
        self.bus.set_register(ADDR_MAFAN_CONTROL_BYTE, 0xA0)  # Office
        on = self.controller.set_fan_boost(True)
        self.assertEqual(self.bus.registers[ADDR_MAFAN_CONTROL_BYTE], 0xE0)
        self.assertTrue(on["enabled"])
        self.assertEqual(on["mode"], "office")
        off = self.controller.set_fan_boost(False)
        self.assertEqual(self.bus.registers[ADDR_MAFAN_CONTROL_BYTE], 0xA0)
        self.assertFalse(off["enabled"])
        with self.assertRaises(GuardError) as ctx:
            self.controller.set_fan_boost(1)  # type: ignore[arg-type]
        self.assertEqual(ctx.exception.code, "INVALID_ARGUMENT")

    def test_battery_mode_bit4_bit5_rmw(self) -> None:
        self.bus.set_register(ADDR_AP_OEM_BYTE4, 0x02)  # 保留其他位
        expected = [
            ("high", 0x02),
            ("middle", 0x12),
            ("low", 0x22),
            ("high", 0x02),
        ]
        for mode, raw in expected:
            result = self.controller.set_battery_mode(mode)
            self.assertEqual(result["register_0x07A6"], raw)
            self.assertEqual(self.telemetry.get_state()["battery_mode"], mode)
        with self.assertRaises(GuardError) as ctx:
            self.controller.set_battery_mode("turbo")
        self.assertEqual(ctx.exception.code, "INVALID_ARGUMENT")

    def test_keyboard_static_encoding_matches_binary_but_write_is_blocked(self) -> None:
        from prototype.hw.registers import build_singlezone_enable, rgb_to_singlezone_levels

        # 实机 0x62 = 0110_0010：bit1=1(off)、bits7:5=3、bit4=0。
        self.assertEqual(build_singlezone_enable(0x62, True, 3), 0x70)
        self.assertEqual(build_singlezone_enable(0x62, False, 3), 0x72)
        for level, high5 in ((0, 0x10), (1, 0x30), (2, 0x50), (3, 0x70), (4, 0x90)):
            self.assertEqual(
                build_singlezone_enable(0x00, True, level), high5
            )
            self.assertEqual(
                build_singlezone_enable(0x02, False, level), high5 | 0x02
            )
        # 保留低 5 位其它位（Bit0/Bits3:2）只改 Bit4、Bits7:5、Bit1。
        self.assertEqual(build_singlezone_enable(0x0D, True, 4), 0x9D)
        self.assertEqual(build_singlezone_enable(0x0D, False, 0), 0x1F)
        self.assertEqual(rgb_to_singlezone_levels([255, 0, 0]), (50, 1, 1))
        self.assertEqual(
            rgb_to_singlezone_levels({"r": 153, "g": 153, "b": 153}), (30, 25, 25)
        )
        with self.assertRaises(ValueError):
            build_singlezone_enable(0, True, 5)
        with self.assertRaises(ValueError):
            rgb_to_singlezone_levels([256, 0, 0])

        self.assertEqual(self.bus.registers[ADDR_SINGLEKBL_ENABLE], 0x62)
        with self.assertRaises(GuardError) as ctx:
            self.controller.set_keyboard_backlight(True, 3, [255, 0, 0])
        self.assertEqual(ctx.exception.code, "UNVERIFIED_PROTOCOL")
        self.assertEqual(ctx.exception.status_code, 403)
        self.assertEqual(self.bus.write_log, [])
        self.assertEqual(self.bus.registers[ADDR_SINGLEKBL_ENABLE], 0x62)
        self.assertEqual(self.bus.registers[ADDR_TRIGGER_BYTE], 0)
        entries = self.guard.read_audit(10)
        self.assertEqual(entries[-1]["status"], "denied")
        self.assertEqual(entries[-1]["code"], "UNVERIFIED_PROTOCOL")
        self.assertEqual(entries[-1]["register"], "0x078C")
        self.assertEqual(entries[-1]["value"], 0x70)

    def test_telemetry_and_state_snapshot(self) -> None:
        tel = self.telemetry.get_telemetry()
        self.assertEqual(tel["cpu_temp"], 59)
        self.assertFalse(tel["cpu_temp_verified"])
        self.assertEqual(tel["cpu_temp_protocol_status"], "UNVERIFIED")
        self.assertEqual(tel["gpu_temp"], 52)
        self.assertTrue(tel["gpu_temp_verified"])
        self.assertEqual(tel["gpu_power_w"], 18.5)
        self.assertEqual(tel["gpu_name"], "NVIDIA GeForce RTX 4060 Laptop GPU")
        self.assertEqual(tel["battery_percent"], 80)
        self.assertEqual(tel["memory_total_mb"], 16384.0)
        self.assertEqual(tel["cpu_usage"], 23.5)
        self.assertEqual(
            tel["ec_temperature_candidates"],
            {
                "cpu_0x043E": 59,
                "gpu_0x044F": 52,
                "verified": False,
                "status": "UNVERIFIED",
                "note": "A0 未在 GCUService 中实证 EC 温度寄存器；仅作只读候选值展示",
            },
        )
        state = self.telemetry.get_state()
        self.assertEqual(state["mode"], "gaming")
        self.assertFalse(state["fan_boost"])
        self.assertEqual(state["power_limits"]["pl1"], 65)
        self.assertEqual(state["power_limits"]["pl4"], 100)
        self.assertEqual(state["default_power_limits"]["office"]["pl4"], 70)
        self.assertEqual(state["default_power_limits"]["turbo"]["pl1"], 90)
        self.assertEqual(state["keyboard"]["protocol_status"], KEYBOARD_PROTOCOL_STATUS)
        self.assertEqual(state["keyboard"]["raw_0x078C"], 0x62)
        self.assertFalse(state["keyboard"]["brightness_in_range_0_4"] is False)
        self.assertEqual(state["keyboard"]["brightness"], 3)
        self.assertEqual(state["default_fan_tables"]["gaming"]["name"], "DefaultFanTable_Gaming")
        self.assertEqual(len(state["fan_table"]["cpu"]), 16)
        self.assertEqual(len(state["fan_table"]["gpu"]), 16)
        self.assertEqual(state["fan_table"]["cpu"][9]["duty"], 95)
        self.assertEqual(state["protocol_verification"]["keyboard_0x078C"], "UNVERIFIED")
        self.assertEqual(state["protocol_verification"]["temperature_registers"], "UNVERIFIED")

        # NVML 不可用时不抛异常，GPU 温度回退到未验证 EC 候选值并显式标 false。
        unavailable = TelemetryService(
            self.bus, FakeNvmlReader(available=False, error="driver sleeping"), self.sys
        )
        tel2 = unavailable.get_telemetry()
        self.assertFalse(tel2["gpu_available"])
        self.assertFalse(tel2["gpu_temp_verified"])
        self.assertEqual(tel2["gpu_temp"], 52)
        self.assertEqual(tel2["gpu_temp_source"], "ec_candidate:0x044F")
        self.assertIn("driver sleeping", tel2["gpu_error"])

    def test_nvml_reader_graceful_failure_and_fake_success(self) -> None:
        reader = NvmlReader(path=str(Path(self._tmp.name) / "missing-nvml.dll"))
        self.assertFalse(reader.available)
        report = reader.read()
        self.assertFalse(report["available"])
        self.assertTrue(report["error"])

        class FakeNvmlLib:
            def nvmlInit_v2(self):
                return 0

            def nvmlShutdown(self):
                return 0

            def nvmlDeviceGetCount_v2(self, ptr):
                ptr._obj.value = 1
                return 0

            def nvmlDeviceGetHandleByIndex_v2(self, idx, ptr):
                ptr._obj.value = 0x1234
                return 0

            def nvmlDeviceGetName(self, handle, buf, size):
                buf.value = b"NVIDIA GeForce RTX 4060 Laptop GPU"
                return 0

            def nvmlDeviceGetTemperature(self, handle, sensor, ptr):
                ptr._obj.value = 57
                return 0

            def nvmlDeviceGetPowerUsage(self, handle, ptr):
                ptr._obj.value = 18500
                return 0

            def nvmlDeviceGetUtilizationRates(self, handle, ptr):
                ptr._obj.gpu = 25
                ptr._obj.memory = 4
                return 0

            def nvmlDeviceGetMemoryInfo(self, handle, ptr):
                ptr._obj.total = 8 * 1024**3
                ptr._obj.used = 512 * 1024**2
                ptr._obj.free = ptr._obj.total - ptr._obj.used
                return 0

            def nvmlDeviceGetClockInfo(self, handle, kind, ptr):
                ptr._obj.value = 1200
                return 0

            def nvmlErrorString(self, code):
                return b"fake nvml error"

        ok_reader = NvmlReader(library=FakeNvmlLib())
        self.assertTrue(ok_reader.available)
        data = ok_reader.read()
        self.assertEqual(data["name"], "NVIDIA GeForce RTX 4060 Laptop GPU")
        self.assertEqual(data["temperature_c"], 57)
        self.assertEqual(data["power_w"], 18.5)
        self.assertEqual(data["utilization_gpu_pct"], 25)
        self.assertEqual(data["memory_total_mb"], 8192.0)
        self.assertEqual(data["memory_used_mb"], 512.0)
        self.assertEqual(data["core_clock_mhz"], 1200)
        ok_reader.close()

    def test_nvml_reader_recovers_after_transient_failures(self) -> None:
        class FlakyNvmlLib:
            def __init__(self, temperature_failures: int):
                self.temperature_failures = temperature_failures
                self.temperature_calls = 0

            def nvmlInit_v2(self):
                return 0

            def nvmlShutdown(self):
                return 0

            def nvmlDeviceGetCount_v2(self, ptr):
                ptr._obj.value = 1
                return 0

            def nvmlDeviceGetHandleByIndex_v2(self, idx, ptr):
                ptr._obj.value = 0x1234
                return 0

            def nvmlDeviceGetName(self, handle, buf, size):
                buf.value = b"NVIDIA GeForce RTX 4060 Laptop GPU"
                return 0

            def nvmlDeviceGetTemperature(self, handle, sensor, ptr):
                self.temperature_calls += 1
                if self.temperature_calls <= self.temperature_failures:
                    return 78  # NVML_ERROR_GPU_IS_LOST / D3Cold 瞬时失败
                ptr._obj.value = 57
                return 0

            def nvmlDeviceGetPowerUsage(self, handle, ptr):
                ptr._obj.value = 18500
                return 0

            def nvmlDeviceGetUtilizationRates(self, handle, ptr):
                ptr._obj.gpu = 25
                ptr._obj.memory = 4
                return 0

            def nvmlDeviceGetMemoryInfo(self, handle, ptr):
                ptr._obj.total = 8 * 1024**3
                ptr._obj.used = 512 * 1024**2
                ptr._obj.free = ptr._obj.total - ptr._obj.used
                return 0

            def nvmlDeviceGetClockInfo(self, handle, kind, ptr):
                ptr._obj.value = 1200
                return 0

            def nvmlErrorString(self, code):
                return b"GPU is lost (simulated D3Cold)"

        lib = FlakyNvmlLib(temperature_failures=2)
        reader = NvmlReader(library=lib)
        self.assertTrue(reader.available)

        first = reader.read()
        self.assertFalse(first["available"])
        self.assertIn("GPU is lost", first["error"])
        self.assertFalse(reader.available)
        self.assertIsNotNone(reader.error)
        self.assertEqual(lib.temperature_calls, 1)

        second = reader.read()
        self.assertFalse(second["available"])
        self.assertFalse(reader.available)
        self.assertEqual(lib.temperature_calls, 2)

        third = reader.read()
        self.assertTrue(third["available"])
        self.assertIsNone(third["error"])
        self.assertEqual(third["temperature_c"], 57)
        self.assertTrue(reader.available)
        self.assertIsNone(reader.error)
        self.assertEqual(lib.temperature_calls, 3)

        fourth = reader.read()
        self.assertTrue(fourth["available"])
        self.assertEqual(lib.temperature_calls, 4)
        reader.close()
        self.assertFalse(reader.available)

    def test_sys_reader_conflict_detection_is_case_insensitive_and_filtered(self) -> None:
        reader = SystemReader(
            process_lister=lambda: [
                "gcuservice.exe",
                "GameCenter3_Cross.exe",
                "notepad.exe",
                "GCUBridge.EXE",
                "GAMINGCENTER3_CROSS.EXE",
            ]
        )
        self.assertEqual(
            reader.detect_conflicts(),
            ["GCUService.exe", "GamingCenter3_Cross.exe", "GCUBridge.exe"],
        )
        self.assertEqual(SystemReader(process_lister=lambda: ["explorer.exe"]).detect_conflicts(), [])


if __name__ == "__main__":
    unittest.main()
