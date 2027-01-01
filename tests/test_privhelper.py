#!/usr/bin/env python3
"""`assets/privhelper.py` içindeki `irq_affinity` işlemi için doğrulama testleri.

Testler gerçek `/proc` veya `/sys` dosyalarına yazmaz; işleyici sahte dosya
sistemi (mock) ile sınanır. Rust tarafındaki `session`/`irqroute` birim
testleriyle birlikte fail-closed doğrulama ve geri alma sözleşmesini korur.
"""
from __future__ import annotations

import importlib.util
import unittest
from pathlib import Path
from unittest import mock

ASSET = Path(__file__).resolve().parent.parent / "assets" / "privhelper.py"


def load_helper():
    spec = importlib.util.spec_from_file_location("abrek_privhelper_tested", ASSET)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


ph = load_helper()


class IrqValidatorTests(unittest.TestCase):
    def test_registered_in_validators_and_handlers(self):
        self.assertIn("irq_affinity", ph.VALIDATORS)
        self.assertIn("irq_affinity", ph.HANDLERS)

    def test_valid_cpu_lists_are_canonicalized(self):
        cases = {
            "0-3,8,8": "0-3,8",
            "5": "5",
            "0-11": "0-11",
            "2,1,0": "0-2",
            "0,2-4,6": "0,2-4,6",
            "65535": "65535",
            "0-4095": "0-4095",
        }
        for raw, expected in cases.items():
            with self.subTest(raw=raw):
                op = ph.validate_op({"op": "irq_affinity", "irq": 16, "cpus": raw})
                self.assertEqual(
                    op, {"op": "irq_affinity", "irq": 16, "cpus": expected}
                )
                # Normalize edilmiş çıktı tekrar doğrulandığında değişmez.
                self.assertEqual(ph.validate_op(op), op)

    def test_unknown_fields_are_dropped(self):
        op = ph.validate_op(
            {
                "op": "irq_affinity",
                "irq": 16,
                "cpus": "0-1",
                "path": "/etc/passwd",
                "cpus_override": "0-11",
            }
        )
        self.assertEqual(op, {"op": "irq_affinity", "irq": 16, "cpus": "0-1"})

    def test_boundary_values_are_accepted(self):
        self.assertEqual(
            ph.validate_op({"op": "irq_affinity", "irq": 1, "cpus": "0"})["irq"], 1
        )
        self.assertEqual(
            ph.validate_op({"op": "irq_affinity", "irq": 65535, "cpus": "0"})["irq"],
            65535,
        )

    def test_invalid_requests_are_rejected(self):
        bad_irqs = [0, -1, 65536, 100000, "16", True, 16.0, None]
        for irq in bad_irqs:
            with self.subTest(irq=irq):
                with self.assertRaises(ValueError):
                    ph.validate_op({"op": "irq_affinity", "irq": irq, "cpus": "0"})

        bad_lists = [
            "",
            " ",
            "0-3, 8",
            " 0",
            "0 ",
            "0-3,",
            ",0",
            "3-1",
            "abc",
            "0--1",
            "-1",
            "0-99999",
            "99999",
            "0-4097",
            "0-4095,4096-8191,8192-12287",
            "0," * 64 + "0",
            "0-1\n",
            "0;1",
            ["0"],
            12,
            None,
        ]
        for cpus in bad_lists:
            with self.subTest(cpus=str(cpus)[:30]):
                with self.assertRaises(ValueError):
                    ph.validate_op({"op": "irq_affinity", "irq": 16, "cpus": cpus})

        with self.assertRaises(ValueError):
            ph.validate_op({"op": "irq_affinity", "irq": 16})
        with self.assertRaises(ValueError):
            ph.validate_op({"op": "irq_affinity", "cpus": "0"})
        with self.assertRaises(ValueError):
            ph.validate_op([1, 2])
        with self.assertRaises(ValueError):
            ph.validate_op({"op": "irq_affinity_unknown", "irq": 16, "cpus": "0"})


class FakeProcFs:
    """`_op_irq_affinity` için sahte /proc + /sys dosya sistemi."""

    def __init__(
        self,
        *,
        online: str = "0-3\n",
        affinity: str = "0-7\n",
        exists: bool = True,
        is_link: bool = False,
        write_error: OSError | None = None,
    ):
        self.files = {
            "/sys/devices/system/cpu/online": online,
            "/proc/irq/16/smp_affinity_list": affinity,
        }
        self.exists = exists
        self.is_link = is_link
        self.write_error = write_error
        self.writes: list[tuple[str, str]] = []

    def read(self, path: str) -> str:
        return self.files.get(path, "")

    def write(self, path: str, value: str) -> None:
        if self.write_error is not None:
            raise self.write_error
        self.writes.append((path, value))
        self.files[path] = value

    def isfile(self, path: str) -> bool:
        return self.exists and path == "/proc/irq/16/smp_affinity_list"

    def islink(self, path: str) -> bool:
        return self.is_link and path == "/proc/irq/16/smp_affinity_list"


class IrqHandlerTests(unittest.TestCase):
    def run_handler(self, fs: FakeProcFs, op: dict):
        with (
            mock.patch.object(ph, "_read_file", side_effect=fs.read),
            mock.patch.object(ph, "_write_sysfs", side_effect=fs.write),
            mock.patch.object(ph.os.path, "isfile", side_effect=fs.isfile),
            mock.patch.object(ph.os.path, "islink", side_effect=fs.islink),
        ):
            return ph._op_irq_affinity(op)

    def test_writes_validated_affinity_and_reports_change(self):
        fs = FakeProcFs(online="0-3\n", affinity="0-7\n")
        msg = self.run_handler(fs, {"irq": 16, "cpus": "0-3"})
        self.assertEqual(
            fs.writes, [("/proc/irq/16/smp_affinity_list", "0-3\n")]
        )
        self.assertIn("IRQ 16", msg)
        self.assertIn("0-7 -> 0-3", msg)
        self.assertIn("geçici", msg)

    def test_offline_target_is_rejected_before_any_write(self):
        fs = FakeProcFs(online="0-3\n", affinity="0-7\n")
        with self.assertRaises(ph.OpError) as ctx:
            self.run_handler(fs, {"irq": 16, "cpus": "0-5"})
        self.assertIn("çevrimdışı", str(ctx.exception))
        self.assertIn("4-5", str(ctx.exception))
        self.assertEqual(fs.writes, [])

    def test_missing_or_symlinked_proc_file_is_rejected(self):
        for kwargs in ({"exists": False}, {"is_link": True}):
            with self.subTest(kwargs=kwargs):
                fs = FakeProcFs(**kwargs)
                with self.assertRaises(ph.OpError) as ctx:
                    self.run_handler(fs, {"irq": 16, "cpus": "0"})
                self.assertIn("bulunamadı", str(ctx.exception))
                self.assertEqual(fs.writes, [])

    def test_unreadable_online_cpus_aborts(self):
        fs = FakeProcFs(online="bozuk\n")
        with self.assertRaises(ph.OpError) as ctx:
            self.run_handler(fs, {"irq": 16, "cpus": "0"})
        self.assertIn("Çevrimiçi CPU", str(ctx.exception))
        self.assertEqual(fs.writes, [])

    def test_write_error_is_wrapped_as_op_error(self):
        fs = FakeProcFs(write_error=PermissionError("izin yok"))
        with self.assertRaises(ph.OpError) as ctx:
            self.run_handler(fs, {"irq": 16, "cpus": "0"})
        self.assertIn("yazılamadı", str(ctx.exception))


class ExecuteRequestTests(unittest.TestCase):
    def test_invalid_irq_op_blocks_entire_request_before_handlers(self):
        called = mock.Mock()
        with mock.patch.dict(ph.HANDLERS, {"irq_affinity": called}):
            result, code = ph.execute_request(
                {
                    "version": ph.HELPER_VERSION,
                    "ops": [
                        {"op": "irq_affinity", "irq": 16, "cpus": "0-1"},
                        {"op": "irq_affinity", "irq": 16, "cpus": "3-1"},
                    ],
                    "stop_on_error": True,
                },
                emit=lambda _s: None,
            )
        self.assertEqual(code, 2)
        self.assertFalse(result["ok"])
        self.assertIn("Geçersiz işlem #2", result["error"])
        called.assert_not_called()

    def test_valid_irq_ops_are_passed_normalized_to_handler(self):
        seen: list[dict] = []

        def fake_handler(op: dict) -> str:
            seen.append(op)
            return f"IRQ {op['irq']} -> {op['cpus']}"

        with mock.patch.dict(ph.HANDLERS, {"irq_affinity": fake_handler}):
            result, code = ph.execute_request(
                {
                    "version": ph.HELPER_VERSION,
                    "ops": [
                        {"op": "irq_affinity", "irq": 16, "cpus": "0-3,8,8"},
                        {"op": "irq_affinity", "irq": 18, "cpus": "2-3"},
                    ],
                    "stop_on_error": True,
                },
                emit=lambda _s: None,
            )
        self.assertEqual(code, 0)
        self.assertTrue(result["ok"])
        self.assertEqual(
            seen,
            [
                {"op": "irq_affinity", "irq": 16, "cpus": "0-3,8"},
                {"op": "irq_affinity", "irq": 18, "cpus": "2-3"},
            ],
        )
        self.assertEqual([r["ok"] for r in result["results"]], [True, True])
        self.assertEqual(result["results"][0]["message"], "IRQ 16 -> 0-3,8")

    def test_handler_failure_reports_rollback_relevant_index(self):
        def failing_handler(_op: dict) -> str:
            raise ph.OpError("yazma reddedildi")

        with mock.patch.dict(ph.HANDLERS, {"irq_affinity": failing_handler}):
            result, code = ph.execute_request(
                {
                    "version": ph.HELPER_VERSION,
                    "ops": [{"op": "irq_affinity", "irq": 16, "cpus": "0"}],
                },
                emit=lambda _s: None,
            )
        self.assertEqual(code, 1)
        self.assertFalse(result["ok"])
        self.assertEqual(result["results"][0]["ok"], False)
        self.assertIn("yazma reddedildi", result["results"][0]["message"])


if __name__ == "__main__":
    unittest.main()
