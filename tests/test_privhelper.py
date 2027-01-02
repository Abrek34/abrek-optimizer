#!/usr/bin/env python3
"""`assets/privhelper.py` içindeki `irq_affinity` işlemi için doğrulama testleri.

Testler gerçek `/proc` veya `/sys` dosyalarına yazmaz; işleyici sahte dosya
sistemi (mock) ile sınanır. Rust tarafındaki `session`/`irqroute` birim
testleriyle birlikte fail-closed doğrulama ve geri alma sözleşmesini korur.
"""
from __future__ import annotations

import importlib.util
import json
import os
import subprocess
import sys
import tempfile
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


class ManagedConfigTests(unittest.TestCase):
    """Yönetilen yapılandırma dosyaları atomik yazılmalı ve önceki hâl korunmalı."""

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory(prefix="abrek-ph-")
        self.root = Path(self._tmp.name)
        self.etc = self.root / "etc"
        self.backups = self.root / "backups"
        self.etc.mkdir()
        self.backups.mkdir()
        self.scx = self.etc / "scx_loader.toml"
        self.zram = self.etc / "systemd" / "zram-generator.conf"
        self.pipewire = self.etc / "security" / "limits.d" / "95-pipewire-rt.conf"
        self.patches = [
            mock.patch.object(ph, "SCX_TOML", str(self.scx)),
            mock.patch.object(ph, "ZRAM_CONF", str(self.zram)),
            mock.patch.object(ph, "PIPEWIRE_RT_CONF", str(self.pipewire)),
            mock.patch.object(ph, "CONFIG_BACKUP_DIR", str(self.backups)),
        ]
        for p in self.patches:
            p.start()
        self.addCleanup(self._cleanup)

    def _cleanup(self):
        for p in reversed(self.patches):
            p.stop()
        self._tmp.cleanup()

    def test_validator_requires_whitelisted_file_and_content(self):
        self.assertEqual(
            ph.validate_op(
                {"op": "config_restore", "file": "scx_loader", "exists": True, "content": "a\n"}
            ),
            {"op": "config_restore", "file": "scx_loader", "exists": True, "content": "a\n"},
        )
        self.assertEqual(
            ph.validate_op(
                {"op": "config_restore", "file": "zram_generator", "exists": False, "content": None}
            )["exists"],
            False,
        )
        with self.assertRaises(ValueError):
            ph.validate_op({"op": "config_restore", "file": "passwd", "exists": True, "content": "x"})
        with self.assertRaises(ValueError):
            ph.validate_op({"op": "config_restore", "file": "scx_loader", "exists": "yes", "content": "x"})
        with self.assertRaises(ValueError):
            ph.validate_op({"op": "config_restore", "file": "scx_loader", "exists": True})
        with self.assertRaises(ValueError):
            ph.validate_op({"op": "config_restore", "file": "scx_loader", "exists": False, "content": "x"})
        with self.assertRaises(ValueError):
            ph.validate_op(
                {"op": "config_restore", "file": "scx_loader", "exists": True, "content": "x" * (ph.MAX_CONFIG_BYTES + 1)}
            )
        self.assertEqual(ph.validate_op({"op": "scx_restart"}), {"op": "scx_restart"})

    def test_existing_config_is_backed_up_exactly_and_restored_exactly(self):
        old = "# kullanıcı özel ayarı\ndefault_sched = \"scx_rusty\"\n\n[scheds.scx_rusty]\npower_mode = []\n"
        self.scx.write_text(old, encoding="utf-8")
        before_stat = os.stat(self.scx)
        path, backup = ph._write_managed_config("scx_loader", "default_sched = \"scx_bpfland\"\n")
        self.assertEqual(path, str(self.scx))
        self.assertIsNotNone(backup)
        self.assertEqual(self.scx.read_text(encoding="utf-8"), "default_sched = \"scx_bpfland\"\n")
        self.assertEqual(os.stat(self.scx).st_mode & 0o777, 0o644)
        backup_doc = json.loads(Path(backup).read_text(encoding="utf-8"))
        self.assertEqual(backup_doc["exists"], True)
        self.assertEqual(backup_doc["content"], old)
        self.assertEqual(backup_doc["path"], str(self.scx))
        # Geçici dosya kalmamalı.
        self.assertEqual([p.name for p in self.etc.glob(".abrek-*")], [])

        msg = ph._op_config_restore({"file": "scx_loader", "exists": True, "content": old})
        self.assertIn("geri yüklendi", msg)
        self.assertEqual(self.scx.read_text(encoding="utf-8"), old)
        self.assertFalse(Path(backup).exists())
        # İçerik aynıysa yeniden yazılmaz ve yedek bozulmaz.
        os.chmod(self.scx, before_stat.st_mode & 0o777)

    def test_absent_config_is_backed_up_and_removed_on_restore(self):
        old_msg = ph._op_config_restore({"file": "zram_generator", "exists": False, "content": None})
        self.assertIn("zaten yoktu", old_msg)
        path, backup = ph._write_managed_config("zram_generator", ph.ZRAM_CONTENT)
        self.assertEqual(path, str(self.zram))
        self.assertEqual(self.zram.read_text(encoding="utf-8"), ph.ZRAM_CONTENT)
        backup_doc = json.loads(Path(backup).read_text(encoding="utf-8"))
        self.assertEqual(backup_doc["exists"], False)
        self.assertEqual(backup_doc["content"], "")
        msg = ph._op_config_restore({"file": "zram_generator", "exists": False, "content": None})
        self.assertIn("kaldırıldı", msg)
        self.assertFalse(self.zram.exists())
        self.assertFalse(Path(backup).exists())

    def test_symlink_config_target_is_never_replaced_or_followed(self):
        outside = self.root / "outside.conf"
        outside.write_text("dokunulmaz\n", encoding="utf-8")
        os.symlink(outside, self.scx)
        with self.assertRaises(ph.OpError):
            ph._write_managed_config("scx_loader", "yeni\n")
        self.assertEqual(outside.read_text(encoding="utf-8"), "dokunulmaz\n")
        self.assertTrue(self.scx.is_symlink())
        with self.assertRaises(ph.OpError):
            ph._op_config_restore({"file": "scx_loader", "exists": True, "content": "yeni\n"})
        self.assertEqual(outside.read_text(encoding="utf-8"), "dokunulmaz\n")

    def test_failed_atomic_replace_keeps_old_file_and_leaves_no_temp(self):
        self.scx.write_text("eski\n", encoding="utf-8")
        with mock.patch.object(ph.os, "replace", side_effect=OSError("disk dolu")):
            with self.assertRaises(OSError):
                ph._write_file(str(self.scx), "yeni\n")
        self.assertEqual(self.scx.read_text(encoding="utf-8"), "eski\n")
        self.assertEqual([p.name for p in self.etc.glob(".abrek-*")], [])

    def test_failed_managed_write_keeps_old_file_and_clears_backup(self):
        self.scx.write_text("eski\n", encoding="utf-8")
        real_write = ph._write_file

        def failing_write(path, content, mode=0o644):
            if Path(path) == self.scx:
                raise OSError("disk dolu")
            return real_write(path, content, mode)

        with mock.patch.object(ph, "_write_file", side_effect=failing_write):
            with self.assertRaises(ph.OpError) as ctx:
                ph._write_managed_config("scx_loader", "yeni\n")
        self.assertIn("yazılamadı", str(ctx.exception))
        self.assertEqual(self.scx.read_text(encoding="utf-8"), "eski\n")
        self.assertFalse((self.backups / "scx_loader.json").exists())
        self.assertEqual([p.name for p in self.etc.glob(".abrek-*")], [])

    def _fake_run(self, argv, *, check=True, timeout=300):
        return subprocess.CompletedProcess(argv, 0, stdout="", stderr="")

    def _sched_ext_fixture(self, ops: str = "scx_bpfland\n"):
        root = self.root / "sched_ext"
        (root / "root").mkdir(parents=True, exist_ok=True)
        (root / "root" / "ops").write_text(ops, encoding="utf-8")
        return root

    def _ok_run(self, argv, *, check=True, timeout=300):
        return subprocess.CompletedProcess(argv, 0, stdout="", stderr="")

    def test_scx_set_preserves_existing_loader_config(self):
        old = "default_sched = \"scx_lavd\"\n"
        self.scx.write_text(old, encoding="utf-8")
        sched_ext = self._sched_ext_fixture()

        def fake_run(argv, *, check=True, timeout=300):
            stdout = ""
            if "is-active" in argv:
                stdout = "active\n"
            elif "is-enabled" in argv:
                stdout = "enabled\n"
            return subprocess.CompletedProcess(argv, 0, stdout=stdout, stderr="")

        def fake_read(path):
            if path.endswith(os.path.join("root", "ops")):
                return "scx_bpfland\n"
            return ""

        with (
            mock.patch.object(ph, "SCHED_EXT_DIR", str(sched_ext)),
            mock.patch.object(ph, "_require_bin", return_value="/bin/systemctl"),
            mock.patch.object(ph, "_bin", side_effect=lambda n: f"/usr/bin/{n}"),
            mock.patch.object(ph, "_run", side_effect=fake_run),
            mock.patch.object(ph, "_read_file", side_effect=fake_read),
            mock.patch.object(ph.time, "sleep"),
        ):
            msg = ph._op_scx_set({"name": "scx_bpfland", "mode": "gaming"})
        self.assertIn("scx ayarlandı", msg)
        self.assertIn("yedeklendi", msg)
        new = self.scx.read_text(encoding="utf-8")
        self.assertIn('default_sched = "scx_bpfland"', new)
        backup = self.backups / "scx_loader.json"
        doc = json.loads(backup.read_text(encoding="utf-8"))
        self.assertEqual(doc["content"], old)
        ph._op_config_restore({"file": "scx_loader", "exists": True, "content": doc["content"]})
        self.assertEqual(self.scx.read_text(encoding="utf-8"), old)

    def test_scx_set_preflight_rejects_missing_sched_ext_or_binary(self):
        old = "default_sched = \"scx_lavd\"\n"
        self.scx.write_text(old, encoding="utf-8")
        sched_ext = self._sched_ext_fixture()

        with (
            mock.patch.object(ph, "SCHED_EXT_DIR", str(self.root / "yok")),
            mock.patch.object(ph, "_require_bin", return_value="/bin/systemctl"),
            mock.patch.object(ph, "_bin", return_value=None),
            mock.patch.object(ph, "_run") as run,
        ):
            with self.assertRaises(ph.OpError) as ctx:
                ph._op_scx_set({"name": "scx_bpfland", "mode": "gaming"})
        self.assertIn("sched_ext", str(ctx.exception))
        self.assertEqual(self.scx.read_text(encoding="utf-8"), old)
        self.assertEqual(list(self.backups.iterdir()), [])
        run.assert_not_called()

        with (
            mock.patch.object(ph, "SCHED_EXT_DIR", str(sched_ext)),
            mock.patch.object(ph, "_require_bin", return_value="/bin/systemctl"),
            mock.patch.object(ph, "_bin", return_value=None),
            mock.patch.object(ph, "_run") as run,
        ):
            with self.assertRaises(ph.OpError) as ctx:
                ph._op_scx_set({"name": "scx_bpfland", "mode": "gaming"})
        self.assertIn("kurulu değil", str(ctx.exception))
        self.assertEqual(self.scx.read_text(encoding="utf-8"), old)
        self.assertEqual(list(self.backups.iterdir()), [])
        run.assert_not_called()

    def test_scx_set_failure_restores_previous_config_and_service_state(self):
        old = "default_sched = \"scx_lavd\"\n"
        self.scx.write_text(old, encoding="utf-8")
        sched_ext = self._sched_ext_fixture()
        calls = []
        fail = {"restart": True}

        def fake_run(argv, *, check=True, timeout=300):
            calls.append(list(argv))
            if argv[1:2] == ["is-active"]:
                return subprocess.CompletedProcess(argv, 0, stdout="inactive\n", stderr="")
            if argv[1:2] == ["is-enabled"]:
                return subprocess.CompletedProcess(argv, 0, stdout="disabled\n", stderr="")
            if "restart" in argv and fail["restart"]:
                fail["restart"] = False
                if check:
                    raise ph.OpError("restart başarısız")
                return subprocess.CompletedProcess(argv, 1, stdout="", stderr="restart başarısız")
            return subprocess.CompletedProcess(argv, 0, stdout="", stderr="")

        with (
            mock.patch.object(ph, "SCHED_EXT_DIR", str(sched_ext)),
            mock.patch.object(ph, "_require_bin", return_value="/bin/systemctl"),
            mock.patch.object(ph, "_bin", side_effect=lambda n: f"/usr/bin/{n}"),
            mock.patch.object(ph, "_run", side_effect=fake_run),
            mock.patch.object(ph, "_read_file", return_value=""),
            mock.patch.object(ph.time, "sleep"),
        ):
            with self.assertRaises(ph.OpError) as ctx:
                ph._op_scx_set({"name": "scx_bpfland", "mode": "gaming"})
        msg = str(ctx.exception)
        self.assertIn("scx ayarlanamadı", msg)
        self.assertIn("restart başarısız", msg)
        self.assertIn("önceki yapılandırma ve servis durumu geri yüklendi", msg)
        self.assertEqual(self.scx.read_text(encoding="utf-8"), old)
        self.assertFalse((self.backups / "scx_loader.json").exists())
        self.assertIn(["/bin/systemctl", "disable", "scx_loader.service"], calls)
        self.assertIn(["/bin/systemctl", "stop", "scx_loader.service"], calls)
        self.assertEqual([p.name for p in self.etc.glob(".abrek-*")], [])

    def test_scx_set_rolls_back_when_scheduler_not_loaded(self):
        old = "default_sched = \"scx_lavd\"\n"
        self.scx.write_text(old, encoding="utf-8")
        sched_ext = self._sched_ext_fixture(ops="")
        calls = []

        def fake_run(argv, *, check=True, timeout=300):
            calls.append(list(argv))
            if argv[1:2] == ["is-active"]:
                return subprocess.CompletedProcess(argv, 0, stdout="active\n", stderr="")
            if argv[1:2] == ["is-enabled"]:
                return subprocess.CompletedProcess(argv, 0, stdout="enabled\n", stderr="")
            return subprocess.CompletedProcess(argv, 0, stdout="", stderr="")

        with (
            mock.patch.object(ph, "SCHED_EXT_DIR", str(sched_ext)),
            mock.patch.object(ph, "_require_bin", return_value="/bin/systemctl"),
            mock.patch.object(ph, "_bin", side_effect=lambda n: f"/usr/bin/{n}"),
            mock.patch.object(ph, "_run", side_effect=fake_run),
            mock.patch.object(ph, "_read_file", return_value=""),
            mock.patch.object(ph.time, "sleep"),
        ):
            with self.assertRaises(ph.OpError) as ctx:
                ph._op_scx_set({"name": "scx_bpfland", "mode": "gaming"})
        msg = str(ctx.exception)
        self.assertIn("yüklenmedi", msg)
        self.assertIn("önceki yapılandırma ve servis durumu geri yüklendi", msg)
        self.assertEqual(self.scx.read_text(encoding="utf-8"), old)
        self.assertFalse((self.backups / "scx_loader.json").exists())
        # Önceki durum: aktif + etkin -> enable ve restart ile geri getirilir.
        self.assertEqual(calls[-2], ["/bin/systemctl", "enable", "scx_loader.service"])
        self.assertEqual(calls[-1], ["/bin/systemctl", "restart", "scx_loader.service"])

    def test_scx_restart_and_stop_preserve_enabled_flag(self):
        self.assertEqual(
            ph.validate_op({"op": "scx_restart", "enabled": False}),
            {"op": "scx_restart", "enabled": False},
        )
        self.assertEqual(
            ph.validate_op({"op": "scx_stop", "enabled": True}),
            {"op": "scx_stop", "enabled": True},
        )
        self.assertEqual(ph.validate_op({"op": "scx_restart"}), {"op": "scx_restart"})
        with self.assertRaises(ValueError):
            ph.validate_op({"op": "scx_restart", "enabled": "hayır"})
        with self.assertRaises(ValueError):
            ph.validate_op({"op": "scx_stop", "enabled": 1})

        calls = []

        def fake_run(argv, *, check=True, timeout=300):
            calls.append(list(argv))
            if argv[1:2] == ["is-active"]:
                return subprocess.CompletedProcess(argv, 0, stdout="active\n", stderr="")
            return subprocess.CompletedProcess(argv, 0, stdout="", stderr="")

        with (
            mock.patch.object(ph, "_require_bin", return_value="/bin/systemctl"),
            mock.patch.object(ph, "_bin", side_effect=lambda n: "/bin/systemctl" if n == "systemctl" else None),
            mock.patch.object(ph, "_run", side_effect=fake_run),
            mock.patch.object(ph, "_read_file", return_value="scx_bpfland\n"),
            mock.patch.object(ph.time, "sleep"),
        ):
            ph._op_scx_restart({"op": "scx_restart", "enabled": False})
            self.assertIn(["/bin/systemctl", "restart", "scx_loader.service"], calls)
            self.assertNotIn(
                ["/bin/systemctl", "enable", "--now", "scx_loader.service"], calls
            )
            calls.clear()
            ph._op_scx_restart({"op": "scx_restart"})
            self.assertIn(
                ["/bin/systemctl", "enable", "--now", "scx_loader.service"], calls
            )
            calls.clear()
            ph._op_scx_stop({"op": "scx_stop", "enabled": True})
            self.assertIn(["/bin/systemctl", "stop", "scx_loader.service"], calls)
            self.assertIn(["/bin/systemctl", "enable", "scx_loader.service"], calls)
            self.assertNotIn(
                ["/bin/systemctl", "disable", "--now", "scx_loader.service"], calls
            )
            calls.clear()
            ph._op_scx_stop({"op": "scx_stop"})
            self.assertIn(
                ["/bin/systemctl", "disable", "--now", "scx_loader.service"], calls
            )

    def test_zram_setup_preserves_existing_generator_config(self):
        old = "[zram0]\nzram-size = ram / 4\n"
        self.zram.parent.mkdir(parents=True, exist_ok=True)
        self.zram.write_text(old, encoding="utf-8")
        with (
            mock.patch.object(ph, "_detect_pm", return_value=("pacman", "/bin/true")),
            mock.patch.object(ph, "_require_bin", return_value="/bin/true"),
            mock.patch.object(ph, "_bin", return_value=None),
            mock.patch.object(ph, "_run", side_effect=self._fake_run),
        ):
            msg = ph._op_zram_setup({})
        self.assertIn("zram kuruldu", msg)
        self.assertIn("yedeklendi", msg)
        self.assertEqual(self.zram.read_text(encoding="utf-8"), ph.ZRAM_CONTENT)
        doc = json.loads((self.backups / "zram_generator.json").read_text(encoding="utf-8"))
        self.assertEqual(doc["content"], old)
        ph._op_config_restore({"file": "zram_generator", "exists": True, "content": doc["content"]})
        self.assertEqual(self.zram.read_text(encoding="utf-8"), old)

    def test_zram_setup_failure_restores_previous_generator_config(self):
        old = "[zram0]\nzram-size = ram / 4\n"
        self.zram.parent.mkdir(parents=True, exist_ok=True)
        self.zram.write_text(old, encoding="utf-8")
        calls = []

        def fake_run(argv, *, check=True, timeout=300):
            calls.append(list(argv))
            if "start" in argv:
                if check:
                    raise ph.OpError("zram birimi başlatılamadı")
                return subprocess.CompletedProcess(
                    argv, 1, stdout="", stderr="zram birimi başlatılamadı"
                )
            return subprocess.CompletedProcess(argv, 0, stdout="", stderr="")

        with (
            mock.patch.object(ph, "_detect_pm", return_value=("pacman", "/bin/true")),
            mock.patch.object(ph, "_require_bin", return_value="/bin/systemctl"),
            mock.patch.object(ph, "_bin", return_value=None),
            mock.patch.object(ph, "_run", side_effect=fake_run),
        ):
            with self.assertRaises(ph.OpError) as ctx:
                ph._op_zram_setup({})
        msg = str(ctx.exception)
        self.assertIn("zram etkinleştirilemedi", msg)
        self.assertIn("önceki yapılandırma geri yüklendi", msg)
        self.assertEqual(self.zram.read_text(encoding="utf-8"), old)
        self.assertFalse((self.backups / "zram_generator.json").exists())
        self.assertEqual(
            calls.count(["/bin/systemctl", "daemon-reload"]),
            2,
        )

    def test_pipewire_rt_preserves_existing_limits_config(self):
        old = "# özel limit\n@audio - rtprio 80\n"
        self.pipewire.parent.mkdir(parents=True, exist_ok=True)
        self.pipewire.write_text(old, encoding="utf-8")
        user = ph.pwd.getpwuid(os.getuid()).pw_name
        with (
            mock.patch.dict(os.environ, {}, clear=False),
            mock.patch.object(ph, "_bin", return_value=None),
            mock.patch.object(ph, "_run", side_effect=self._fake_run),
        ):
            os.environ.pop("PKEXEC_UID", None)
            msg = ph._op_pipewire_rt({"user": user})
        self.assertIn("yedeklendi", msg)
        self.assertEqual(self.pipewire.read_text(encoding="utf-8"), ph.PIPEWIRE_RT_CONTENT)
        doc = json.loads((self.backups / "pipewire_rt.json").read_text(encoding="utf-8"))
        self.assertEqual(doc["content"], old)


class SysctlTests(unittest.TestCase):
    """sysctl kalıcı yazma/geri yükleme okuma hatasını yokluk saymaz ve atomiktir."""

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory(prefix="abrek-sysctl-")
        self.root = Path(self._tmp.name)
        self.conf = self.root / "sysctl.d" / "99-abrekoptimizer.conf"
        self.bak = self.root / "sysctl.d" / "99-abrekoptimizer.bak"
        self.patches = [
            mock.patch.object(ph, "SYSCTL_CONF", str(self.conf)),
            mock.patch.object(ph, "SYSCTL_BAK", str(self.bak)),
        ]
        for p in self.patches:
            p.start()
        self.addCleanup(self._cleanup)

    def _cleanup(self):
        for p in reversed(self.patches):
            p.stop()
        self._tmp.cleanup()

    def test_persist_rejects_symlink_config_without_touching_target(self):
        self.conf.parent.mkdir(parents=True, exist_ok=True)
        outside = self.root / "outside.conf"
        outside.write_text("dokunulmaz\n", encoding="utf-8")
        os.symlink(outside, self.conf)
        with (
            mock.patch.object(ph, "_sysctl_get", return_value="60"),
            mock.patch.object(ph, "_sysctl_set") as sysctl_set,
        ):
            with self.assertRaises(ph.OpError) as ctx:
                ph._op_sysctl(
                    {
                        "op": "sysctl",
                        "values": {"vm.swappiness": "180"},
                        "persist": True,
                    }
                )
        self.assertIn("Simgesel bağlantı", str(ctx.exception))
        sysctl_set.assert_not_called()
        self.assertEqual(outside.read_text(encoding="utf-8"), "dokunulmaz\n")
        self.assertFalse(self.bak.exists())

    def test_persist_write_failure_restores_previous_files(self):
        self.conf.parent.mkdir(parents=True, exist_ok=True)
        old_conf = "vm.swappiness = 60\n"
        self.conf.write_text(old_conf, encoding="utf-8")
        real_write = ph._write_file
        fail = {"conf": True}

        def failing_write(path, content, mode=0o644):
            if Path(path) == self.conf and fail["conf"]:
                fail["conf"] = False
                raise OSError("disk dolu")
            return real_write(path, content, mode)

        with (
            mock.patch.object(ph, "_sysctl_get", return_value="60"),
            mock.patch.object(ph, "_sysctl_set") as sysctl_set,
            mock.patch.object(ph, "_write_file", side_effect=failing_write),
        ):
            with self.assertRaises(ph.OpError) as ctx:
                ph._op_sysctl(
                    {
                        "op": "sysctl",
                        "values": {"vm.swappiness": "180"},
                        "persist": True,
                    }
                )
        msg = str(ctx.exception)
        self.assertIn("yapılandırması yazılamadı", msg)
        self.assertIn("önceki dosyalar korundu", msg)
        sysctl_set.assert_not_called()
        self.assertEqual(self.conf.read_text(encoding="utf-8"), old_conf)
        # Yazma sırasında oluşturulan .bak geri alınmalı.
        self.assertFalse(self.bak.exists())
        self.assertEqual([p.name for p in self.conf.parent.glob(".abrek-*")], [])

    def test_runtime_failure_rolls_back_runtime_and_config_files(self):
        calls = []

        def fake_set(key, val):
            calls.append((key, val))
            if val == "180":
                raise ph.OpError("sysctl yazma reddedildi")

        with (
            mock.patch.object(ph, "_sysctl_get", return_value="60"),
            mock.patch.object(ph, "_sysctl_set", side_effect=fake_set),
        ):
            with self.assertRaises(ph.OpError) as ctx:
                ph._op_sysctl(
                    {
                        "op": "sysctl",
                        "values": {"vm.swappiness": "180"},
                        "persist": True,
                    }
                )
        msg = str(ctx.exception)
        self.assertIn("sysctl uygulanamadı", msg)
        self.assertEqual(
            calls,
            [("vm.swappiness", "180"), ("vm.swappiness", "60")],
        )
        self.assertFalse(self.conf.exists())
        self.assertFalse(self.bak.exists())

    def test_restore_files_write_failure_restores_previous_files(self):
        self.conf.parent.mkdir(parents=True, exist_ok=True)
        old_conf = "vm.swappiness = 60\n"
        old_bak = "vm.swappiness = 30\n"
        self.conf.write_text(old_conf, encoding="utf-8")
        self.bak.write_text(old_bak, encoding="utf-8")
        real_write = ph._write_file
        fail = {"bak": True}

        def failing_write(path, content, mode=0o644):
            if Path(path) == self.bak and fail["bak"]:
                fail["bak"] = False
                raise OSError("disk dolu")
            return real_write(path, content, mode)

        with (
            mock.patch.object(ph, "_write_file", side_effect=failing_write),
            mock.patch.object(ph, "_run") as run,
        ):
            with self.assertRaises(ph.OpError) as ctx:
                ph._op_sysctl_restore_files(
                    {
                        "op": "sysctl_restore_files",
                        "conf": "vm.swappiness = 180\n",
                        "bak": "vm.swappiness = 60\n",
                    }
                )
        msg = str(ctx.exception)
        self.assertIn("geri yüklenemedi", msg)
        self.assertIn("önceki dosyalar geri yüklendi", msg)
        run.assert_not_called()
        self.assertEqual(self.conf.read_text(encoding="utf-8"), old_conf)
        self.assertEqual(self.bak.read_text(encoding="utf-8"), old_bak)
        self.assertEqual([p.name for p in self.conf.parent.glob(".abrek-*")], [])

    def test_restore_files_rejects_symlink_without_touching_target(self):
        self.conf.parent.mkdir(parents=True, exist_ok=True)
        outside = self.root / "outside.bak"
        outside.write_text("dokunulmaz\n", encoding="utf-8")
        os.symlink(outside, self.bak)
        with (
            mock.patch.object(ph, "_write_file") as write_file,
            mock.patch.object(ph, "_run") as run,
        ):
            with self.assertRaises(ph.OpError) as ctx:
                ph._op_sysctl_restore_files(
                    {
                        "op": "sysctl_restore_files",
                        "conf": None,
                        "bak": "vm.swappiness = 60\n",
                    }
                )
        self.assertIn("Simgesel bağlantı", str(ctx.exception))
        write_file.assert_not_called()
        run.assert_not_called()
        self.assertEqual(outside.read_text(encoding="utf-8"), "dokunulmaz\n")
        self.assertFalse(self.conf.exists())


class CleanTmpTests(unittest.TestCase):
    def test_nonzero_find_reports_partial_failure(self):
        fail = subprocess.CompletedProcess(["find"], 1, stdout="", stderr="izin reddedildi")
        with (
            mock.patch.object(ph, "_require_bin", return_value="/usr/bin/find"),
            mock.patch.object(ph, "_run", return_value=fail),
        ):
            with self.assertRaises(ph.OpError) as ctx:
                ph._op_clean_tmp({})
        msg = str(ctx.exception)
        self.assertIn("kod 1", msg)
        self.assertIn("kısmi", msg)
        self.assertIn("izin reddedildi", msg)

    def test_success_reports_cleaned(self):
        ok = subprocess.CompletedProcess(["find"], 0, stdout="", stderr="")
        with (
            mock.patch.object(ph, "_require_bin", return_value="/usr/bin/find"),
            mock.patch.object(ph, "_run", return_value=ok) as run,
        ):
            msg = ph._op_clean_tmp({})
        self.assertIn("temizlendi", msg)
        argv = run.call_args.args[0]
        self.assertIn("/tmp", argv)
        self.assertIn("-delete", argv)


if __name__ == "__main__":
    unittest.main()
