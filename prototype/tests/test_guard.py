from __future__ import annotations

import copy
import json
import tempfile
import unittest
from pathlib import Path

from prototype.hw import ec_bus
from prototype.hw.ec_bus import AcpiEcBus, MockEcBus
from prototype.hw.guard import (
    GuardError,
    SafetyGuard,
    UNLOCK_CONFIRMATION,
    validate_fan_curve,
    validate_power_limits,
)
from prototype.hw.registers import (
    ADDR_MAFAN_CONTROL_BYTE,
    ADDR_PL1,
    ADDR_PROJECT_ID,
    DEFAULT_FAN_TABLES,
    clone_default_fan_table,
)
from prototype.tests.helpers import FakeClock, FakeKernel32, make_mock_bus


class TestSafetyGuard(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.audit_path = Path(self._tmp.name) / "logs" / "audit.jsonl"
        self.bus, self.clock = make_mock_bus()
        self.conflicts: list[str] = []
        self.guard = SafetyGuard(
            self.bus,
            read_only=False,
            conflict_detector=lambda: list(self.conflicts),
            audit_path=self.audit_path,
            time_fn=self.clock.time,
        )

    def test_read_only_lock_blocks_before_bus_write_and_audits(self) -> None:
        guard = SafetyGuard(
            self.bus,
            read_only=True,
            conflict_detector=lambda: [],
            audit_path=self.audit_path,
        )
        with self.assertRaises(GuardError) as ctx:
            guard.write_byte(ADDR_MAFAN_CONTROL_BYTE, 0xE0)
        self.assertEqual(ctx.exception.code, "READ_ONLY_LOCKED")
        self.assertEqual(ctx.exception.status_code, 403)
        self.assertEqual(self.bus.write_log, [])
        self.assertEqual(self.bus.registers[ADDR_MAFAN_CONTROL_BYTE], 0x00)
        entries = guard.read_audit(10)
        self.assertEqual(len(entries), 1)
        self.assertEqual(entries[0]["status"], "denied")
        self.assertEqual(entries[0]["code"], "READ_ONLY_LOCKED")
        self.assertEqual(entries[0]["register"], "0x0751")
        self.assertEqual(entries[0]["value"], 0xE0)

    def test_whitelist_and_unverified_register_blocks(self) -> None:
        for addr, expected in (
            (0x1234, "REGISTER_NOT_ALLOWED"),
            (0x0740, "REGISTER_NOT_ALLOWED"),
            (0x07AB, "UNVERIFIED_PROTOCOL"),
            (0x078C, "UNVERIFIED_PROTOCOL"),
            (0x0767, "UNVERIFIED_PROTOCOL"),
            (0x0769, "UNVERIFIED_PROTOCOL"),
            (0x076A, "UNVERIFIED_PROTOCOL"),
            (0x076B, "UNVERIFIED_PROTOCOL"),
            (0x043E, "UNVERIFIED_PROTOCOL"),
            (0x044F, "UNVERIFIED_PROTOCOL"),
        ):
            with self.subTest(addr=hex(addr)):
                with self.assertRaises(GuardError) as ctx:
                    self.guard.write_byte(addr, 0x01)
                self.assertEqual(ctx.exception.code, expected)
                self.assertEqual(ctx.exception.status_code, 403)
        self.assertEqual(self.bus.write_log, [])
        self.assertEqual(len(self.guard.read_audit(50)), 10)
        self.assertTrue(all(e["status"] == "denied" for e in self.guard.read_audit(50)))

    def test_wrong_project_id_blocks_before_write(self) -> None:
        self.bus.set_register(ADDR_PROJECT_ID, 0x18)
        with self.assertRaises(GuardError) as ctx:
            self.guard.write_byte(ADDR_MAFAN_CONTROL_BYTE, 0x10)
        self.assertEqual(ctx.exception.code, "WRONG_MODEL")
        self.assertEqual(ctx.exception.status_code, 409)
        self.assertEqual(self.bus.write_log, [])
        self.assertEqual(self.guard.read_audit(5)[-1]["code"], "WRONG_MODEL")

    def test_oem_conflict_blocks_before_write(self) -> None:
        self.conflicts[:] = ["GCUService.exe", "GamingCenter3_Cross.exe"]
        with self.assertRaises(GuardError) as ctx:
            self.guard.write_byte(ADDR_MAFAN_CONTROL_BYTE, 0x10)
        self.assertEqual(ctx.exception.code, "OEM_CONFLICT")
        self.assertEqual(ctx.exception.status_code, 409)
        self.assertIn("GCUService.exe", ctx.exception.message)
        self.assertEqual(self.bus.write_log, [])
        self.assertEqual(self.guard.read_audit(5)[-1]["status"], "denied")

    def test_conflict_detector_failure_fails_closed(self) -> None:
        def broken():
            raise RuntimeError("snapshot failed")

        guard = SafetyGuard(
            self.bus,
            read_only=False,
            conflict_detector=broken,
            audit_path=self.audit_path,
        )
        with self.assertRaises(GuardError) as ctx:
            guard.write_byte(ADDR_MAFAN_CONTROL_BYTE, 0x10)
        self.assertEqual(ctx.exception.code, "CONFLICT_CHECK_FAILED")
        self.assertEqual(ctx.exception.status_code, 503)
        self.assertEqual(self.bus.write_log, [])

    def test_successful_write_readback_and_jsonl_audit_fields(self) -> None:
        result = self.guard.write_byte(ADDR_MAFAN_CONTROL_BYTE, 0xE0)
        self.assertEqual(result, 0xE0)
        self.assertEqual(self.bus.write_log, [(ADDR_MAFAN_CONTROL_BYTE, 0xE0)])
        raw_lines = self.audit_path.read_text(encoding="utf-8").splitlines()
        self.assertEqual(len(raw_lines), 1)
        entry = json.loads(raw_lines[0])
        self.assertEqual(entry["action"], "ec_write")
        self.assertEqual(entry["register"], "0x0751")
        self.assertEqual(entry["addr"], ADDR_MAFAN_CONTROL_BYTE)
        self.assertEqual(entry["value"], 0xE0)
        self.assertEqual(entry["before"], 0x00)
        self.assertEqual(entry["after"], 0xE0)
        self.assertEqual(entry["status"], "ok")
        self.assertIsNone(entry["reason"])
        self.assertIsNone(entry["code"])
        self.assertTrue(entry["timestamp"].endswith("Z"))

    def test_readback_mismatch_raises_and_audits_error(self) -> None:
        ec_bus._reset_bus_timing_for_tests()
        clk = FakeClock()

        class CorruptingBus(MockEcBus):
            def _write_locked(self, addr: int, value: int) -> int:
                self.registers[addr] = value ^ 0x01
                self.write_log.append((addr, value))
                return value

        bus = CorruptingBus(clock=clk.time, sleeper=clk.sleep)
        guard = SafetyGuard(
            bus,
            read_only=False,
            conflict_detector=lambda: [],
            audit_path=self.audit_path,
        )
        with self.assertRaises(GuardError) as ctx:
            guard.write_byte(0x0751, 0x50)
        self.assertEqual(ctx.exception.code, "READBACK_MISMATCH")
        self.assertEqual(ctx.exception.status_code, 500)
        self.assertEqual(bus.registers[0x0751], 0x51)
        entry = guard.read_audit(1)[-1]
        self.assertEqual(entry["status"], "error")
        self.assertEqual(entry["code"], "READBACK_MISMATCH")
        self.assertEqual(entry["before"], 0x00)
        self.assertEqual(entry["after"], 0x51)

    def test_power_limit_validation_boundaries(self) -> None:
        for valid in ((15, 15, 15), (35, 35, 70), (65, 65, 100), (90, 90, 100)):
            self.assertEqual(validate_power_limits(*valid), valid)
        invalid_cases = (
            (14, 20, 50),
            (20, 20, 101),
            (91, 91, 100),
            (80, 91, 100),
            (90, 95, 100),
            (50, 40, 60),
            (50, 60, 55),
            (True, 50, 60),
            (15.0, 20, 30),
            (None, 20, 30),
        )
        for case in invalid_cases:
            with self.subTest(case=case):
                with self.assertRaises(GuardError) as ctx:
                    validate_power_limits(*case)  # type: ignore[arg-type]
                self.assertEqual(ctx.exception.code, "INVALID_POWER_LIMITS")
                self.assertEqual(ctx.exception.status_code, 400)

    def test_fan_curve_validation_official_gaming_and_turbo_pass(self) -> None:
        for mode in ("gaming", "turbo"):
            for side in ("cpu", "gpu"):
                with self.subTest(mode=mode, side=side):
                    curve = clone_default_fan_table(mode)[side]
                    normalized = validate_fan_curve(curve, side.upper())
                    self.assertEqual(normalized, curve)
        # 官方 Office 曲线最高档仅 55%，不满足自定义曲线高温保底，必须被拒绝。
        office_cpu = clone_default_fan_table("office")["cpu"]
        with self.assertRaises(GuardError) as ctx:
            validate_fan_curve(office_cpu, "CPU")
        self.assertEqual(ctx.exception.code, "INVALID_FAN_CURVE")

    def test_fan_curve_rejections(self) -> None:
        base = clone_default_fan_table("gaming")["cpu"]

        def mutated(fn):
            rows = copy.deepcopy(base)
            fn(rows)
            return rows

        cases = {
            "wrong_length": base[:15],
            "first_up_not_zero": mutated(lambda r: r[0].update(up_t=1)),
            "up_decrease": mutated(lambda r: r[4].update(up_t=r[3]["up_t"] - 1)),
            "duty_decrease": mutated(lambda r: r[5].update(duty=r[4]["duty"] - 1)),
            "down_decrease": mutated(lambda r: r[4].update(down_t=r[3]["down_t"] - 1)),
            "duty_over_100": mutated(lambda r: r[9].update(duty=101)),
            "up_over_255": mutated(lambda r: r[1].update(up_t=256)),
            "tail_up_not_255": mutated(lambda r: r[15].update(up_t=254)),
            "tail_down_not_255": mutated(lambda r: r[15].update(down_t=254)),
            "last_down_not_255": mutated(lambda r: r[9].update(down_t=200)),
            "hysteresis_down_below_up": mutated(
                lambda r: r[3].update(up_t=60, down_t=59)
            ),
            "missing_field": mutated(lambda r: r[2].pop("duty")),
            "non_int_field": mutated(lambda r: r[2].update(duty=30.0)),
        }
        for name, curve in cases.items():
            with self.subTest(case=name):
                with self.assertRaises(GuardError) as ctx:
                    validate_fan_curve(curve, "CPU")
                self.assertEqual(ctx.exception.code, "INVALID_FAN_CURVE")
                self.assertEqual(ctx.exception.status_code, 400)

    def test_high_temperature_floor_rules(self) -> None:
        # 1) 非最高档触及 >=85°C，占空比 70% 必须被拒。
        rows = [
            {"up_t": 0, "down_t": 48, "duty": 0},
            {"up_t": 40, "down_t": 50, "duty": 40},
            {"up_t": 60, "down_t": 65, "duty": 60},
            {"up_t": 85, "down_t": 255, "duty": 70},
            {"up_t": 90, "down_t": 255, "duty": 80},
        ] + [{"up_t": 255, "down_t": 255, "duty": 80} for _ in range(11)]
        with self.assertRaises(GuardError) as ctx:
            validate_fan_curve(rows, "CPU")
        self.assertEqual(ctx.exception.code, "INVALID_FAN_CURVE")

        # 2) 最高有效档即使 up_t=80(<85)，也必须 >=75%，防止 85°C 落入该档时过热。
        rows2 = [
            {"up_t": 0, "down_t": 48, "duty": 0},
            {"up_t": 50, "down_t": 60, "duty": 50},
            {"up_t": 80, "down_t": 255, "duty": 70},
        ] + [{"up_t": 255, "down_t": 255, "duty": 70} for _ in range(13)]
        with self.assertRaises(GuardError):
            validate_fan_curve(rows2, "CPU")

        # 3) 同类曲线把最高档升到 75% 即可通过。
        rows3 = copy.deepcopy(rows2)
        rows3[2]["duty"] = 75
        for row in rows3[3:]:
            row["duty"] = 75
        validated = validate_fan_curve(rows3, "CPU")
        self.assertEqual(validated[2]["duty"], 75)

    def test_camelcase_fields_are_accepted_and_normalized(self) -> None:
        raw = [
            {"ID": i, "UpT": p["up_t"], "DownT": p["down_t"], "Duty": p["duty"]}
            for i, p in enumerate(clone_default_fan_table("turbo")["gpu"])
        ]
        normalized = validate_fan_curve(raw, "GPU")
        self.assertEqual(normalized[0]["up_t"], 0)
        self.assertEqual(normalized[10]["duty"], 100)
        self.assertEqual(len(normalized), 16)
        self.assertNotIn("UpT", normalized[0])

    def test_write_lock_confirmation_and_lock_events(self) -> None:
        with self.assertRaises(GuardError) as ctx:
            self.guard.set_read_only(False, confirm="wrong")
        self.assertEqual(ctx.exception.code, "CONFIRMATION_REQUIRED")
        self.assertFalse(self.guard.read_only)
        self.guard.set_read_only(True)
        self.assertTrue(self.guard.read_only)
        with self.assertRaises(GuardError) as ctx2:
            self.guard.set_read_only(False)
        self.assertEqual(ctx2.exception.code, "CONFIRMATION_REQUIRED")
        self.assertTrue(self.guard.read_only)
        unlocked = self.guard.set_read_only(False, confirm=UNLOCK_CONFIRMATION)
        self.assertFalse(unlocked)
        self.assertFalse(self.guard.read_only)
        with self.assertRaises(GuardError) as ctx3:
            self.guard.set_read_only("false")  # type: ignore[arg-type]
        self.assertEqual(ctx3.exception.code, "INVALID_ARGUMENT")
        entries = self.guard.read_audit(20)
        self.assertEqual(
            [e["status"] for e in entries],
            ["denied", "ok", "denied", "ok"],
        )
        self.assertTrue(all(e["action"] == "write_lock" for e in entries))

    def test_unlock_rejected_when_bus_is_hard_readonly(self) -> None:
        ec_bus._reset_bus_timing_for_tests()
        clk = FakeClock()
        fake = FakeKernel32(mirror={0x0740: 0x19})
        bus = AcpiEcBus(
            allow_write=False,
            kernel32=fake,
            clock=clk.time,
            sleeper=clk.sleep,
        )
        guard = SafetyGuard(
            bus,
            read_only=True,
            conflict_detector=lambda: [],
            audit_path=self.audit_path,
            time_fn=clk.time,
        )
        with self.assertRaises(GuardError) as ctx:
            guard.set_read_only(False, confirm=UNLOCK_CONFIRMATION)
        self.assertEqual(ctx.exception.code, "BUS_READ_ONLY")
        self.assertEqual(ctx.exception.status_code, 403)
        self.assertIn("--allow-write", ctx.exception.message)
        self.assertTrue(guard.read_only)
        self.assertFalse(bus.write_capable)
        self.assertEqual(fake.ioctl_calls, [])
        entry = guard.read_audit(1)[-1]
        self.assertEqual(entry["action"], "write_lock")
        self.assertEqual(entry["status"], "denied")
        self.assertEqual(entry["code"], "BUS_READ_ONLY")
        self.assertEqual(entry["before"], 1)
        self.assertEqual(entry["after"], 1)
        self.assertIsNone(entry["register"])

        # 再次使用正确口令仍保持拒绝，不能进入已解锁状态。
        with self.assertRaises(GuardError) as ctx2:
            guard.set_read_only(False, confirm=UNLOCK_CONFIRMATION)
        self.assertEqual(ctx2.exception.code, "BUS_READ_ONLY")
        self.assertTrue(guard.read_only)
        self.assertEqual(fake.ioctl_calls, [])
        bus.close()

    def test_audit_limit_validation(self) -> None:
        for bad in (0, -1, 501, True, "5"):
            with self.subTest(bad=bad):
                with self.assertRaises(GuardError) as ctx:
                    self.guard.read_audit(bad)  # type: ignore[arg-type]
                self.assertEqual(ctx.exception.code, "INVALID_ARGUMENT")

    def test_battery_mode_validator(self) -> None:
        for valid in ("high", "middle", "low"):
            self.assertEqual(self.guard.validate_battery_mode(valid), valid)
        for bad in ("full", None, 1):
            with self.assertRaises(GuardError):
                self.guard.validate_battery_mode(bad)


if __name__ == "__main__":
    unittest.main()
