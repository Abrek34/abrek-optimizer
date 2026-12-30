"""v0.5.0 özellikleri: privhelper, helper istemcisi, snapshot, gamewrap, fps, doctor, update, CLI."""
from __future__ import annotations

import json
import os
import subprocess
import sys
import time
import urllib.error
from pathlib import Path

import pytest

from abrekoptimizer import privhelper as ph
from abrekoptimizer.core import doctor, fpslog, gamewrap, privops, profiles, snapshot, update
from abrekoptimizer.core import gameopt as go
from abrekoptimizer.core.games import library
from abrekoptimizer.core.games.models import GameProfile

# ---------------------------------------------------------------------------
# privhelper: doğrulama ve protokol
# ---------------------------------------------------------------------------

def test_privhelper_validate_known_ops_and_defaults():
    assert ph.validate_op({"op": "scx_stop"}) == {"op": "scx_stop"}
    assert ph.validate_op({"op": "sysctl_revert"}) == {"op": "sysctl_revert"}
    assert ph.validate_op({"op": "service", "unit": "scx_loader.service", "action": "enable"}) == {
        "op": "service", "unit": "scx_loader.service", "action": "enable", "now": True,
    }
    assert ph.validate_op({"op": "sysctl", "values": {"vm.swappiness": "180"}}) == {
        "op": "sysctl", "values": {"vm.swappiness": "180"}, "persist": False,
    }
    assert ph.validate_op({"op": "x3d", "mode": "cache"})["path"] is None
    good_path = "/sys/bus/platform/drivers/amd_x3d_vcache/device/amd_x3d_mode"
    assert ph.validate_op({"op": "x3d", "mode": "frequency", "path": good_path})["path"] == good_path
    assert ph.validate_op({"op": "journal_vacuum"})["days"] == 7
    assert ph.validate_op({"op": "clean_dir", "paths": ["/var/cache/pacman/pkg", "/var/cache/pacman/pkg"]}) == {
        "op": "clean_dir", "paths": ["/var/cache/pacman/pkg"],
    }
    assert ph.validate_op({"op": "sysctl_restore_files", "conf": None}) == {
        "op": "sysctl_restore_files", "conf": None, "bak": None,
    }


@pytest.mark.parametrize(
    "op",
    [
        None, [], {}, {"op": "unknown"},
        {"op": "governor", "value": "performance; reboot"},
        {"op": "governor", "value": ""},
        {"op": "epp", "value": "performance id"},
        {"op": "sysctl", "values": {}},
        {"op": "sysctl", "values": {"kernel.modprobe": "/tmp/evil"}},
        {"op": "sysctl", "values": {"vm.swappiness": "10; reboot"}},
        {"op": "sysctl", "values": {"vm.swappiness": "10"}, "persist": "yes"},
        {"op": "sysctl", "values": {"vm.swappiness": 10}},
        {"op": "thp", "mode": "always; id"},
        {"op": "thp", "mode": "invalid"},
        {"op": "amd_gpu_level", "level": "high; reboot"},
        {"op": "x3d", "mode": "cache", "path": "/tmp/evil"},
        {"op": "x3d", "mode": "other"},
        {"op": "scx_set", "name": "scx_bpfland; id", "mode": "gaming"},
        {"op": "scx_set", "name": "scx_bpfland", "mode": "powersave"},
        {"op": "service", "unit": "evil.service", "action": "enable"},
        {"op": "service", "unit": "scx_loader.service", "action": "restart"},
        {"op": "janitor", "action": "enable"},
        {"op": "pipewire_rt", "user": "root; id"},
        {"op": "pipewire_rt", "user": "-bad"},
        {"op": "pkg_install", "packages": []},
        {"op": "pkg_install", "packages": ["-rf"]},
        {"op": "pkg_install", "packages": ["vim; id"]},
        {"op": "pkg_remove", "packages": ["x"], "purge": "yes"},
        {"op": "journal_vacuum", "days": 0},
        {"op": "journal_vacuum", "days": 366},
        {"op": "journal_vacuum", "days": True},
        {"op": "clean_dir", "paths": ["/etc"]},
        {"op": "clean_dir", "paths": []},
        {"op": "sysctl_restore_files", "conf": "kernel.modprobe = /tmp/evil\n"},
        {"op": "sysctl_restore_files", "conf": "vm.swappiness = 10\nbad line\n"},
        {"op": "sysctl_restore_files", "bak": 123},
    ],
)
def test_privhelper_validate_rejects_bad_ops(op):
    with pytest.raises(ValueError):
        ph.validate_op(op)


def test_privhelper_validate_request_and_fail_closed():
    called: list[str] = []
    orig = ph.HANDLERS["scx_stop"]
    ph.HANDLERS["scx_stop"] = lambda op: called.append("x") or "ok"
    try:
        # İkinci işlem geçersiz: hiçbir işleyici çağrılmamalı (tüm istek önce doğrulanır).
        res, code = ph.execute_request({
            "version": 1,
            "ops": [{"op": "scx_stop"}, {"op": "bilinmeyen"}],
        }, emit=lambda _s: None)
        assert code == 2 and not called
        assert res["ok"] is False and res["results"] == []
        assert "Geçersiz işlem #2" in res["error"]

        for bad in (
            None, [], {"version": 999, "ops": [{"op": "scx_stop"}]},
            {"version": 1, "ops": []},
            {"version": 1, "ops": [{"op": "scx_stop"}] * (ph.MAX_OPS + 1)},
            {"version": 1, "ops": [{"op": "scx_stop"}], "stop_on_error": "yes"},
        ):
            res, code = ph.execute_request(bad, emit=lambda _s: None)
            assert code == 2 and res["ok"] is False and not called
    finally:
        ph.HANDLERS["scx_stop"] = orig


def test_privhelper_stop_on_error_and_results():
    calls = {"n": 0}

    def fake_handler(op):
        calls["n"] += 1
        if calls["n"] == 2:
            raise ph.OpError("ikinci adım patladı")
        return "tamam"

    orig = ph.HANDLERS["scx_stop"]
    ph.HANDLERS["scx_stop"] = fake_handler
    try:
        lines: list[str] = []
        res, code = ph.execute_request(
            {"version": 1, "ops": [{"op": "scx_stop"}] * 3, "stop_on_error": True},
            emit=lines.append,
        )
        assert code == 1 and res["ok"] is False
        assert [r["ok"] for r in res["results"]] == [True, False, False]
        assert res["results"][1]["message"] == "ikinci adım patladı"
        assert res["results"][2]["skipped"] is True
        assert calls["n"] == 2

        calls["n"] = 0
        res, code = ph.execute_request(
            {"version": 1, "ops": [{"op": "scx_stop"}] * 3, "stop_on_error": False},
            emit=lambda _s: None,
        )
        assert code == 1 and calls["n"] == 3
        assert not any(r.get("skipped") for r in res["results"])
    finally:
        ph.HANDLERS["scx_stop"] = orig


def test_privhelper_script_runs_nonroot_and_emits_marker():
    if os.geteuid() == 0:
        pytest.skip("root ortamda root-dışı kontrolü anlamsız")
    helper = Path(__file__).resolve().parent.parent / "abrekoptimizer" / "privhelper.py"
    req = json.dumps({"version": 1, "ops": [{"op": "scx_stop"}]})
    proc = subprocess.run(
        [sys.executable, str(helper)],
        input=req, capture_output=True, text=True, timeout=15, check=False,
    )
    assert proc.returncode == 2
    marker_lines = [ln for ln in proc.stdout.splitlines() if ln.startswith(ph.MARKER)]
    assert marker_lines
    data = json.loads(marker_lines[-1][len(ph.MARKER):])
    assert data["ok"] is False and "root" in data["error"].lower()


def test_privhelper_sysctl_persist_and_restore(tmp_path, monkeypatch):
    conf = tmp_path / "conf"
    bak = tmp_path / "bak"
    monkeypatch.setattr(ph, "SYSCTL_CONF", str(conf))
    monkeypatch.setattr(ph, "SYSCTL_BAK", str(bak))
    runtime: dict[str, str] = {"vm.swappiness": "60"}
    set_calls: list[tuple[str, str]] = []

    def fake_get(key):
        return runtime.get(key, "")

    def fake_set(key, val):
        set_calls.append((key, val))
        runtime[key] = val

    monkeypatch.setattr(ph, "_sysctl_get", fake_get)
    monkeypatch.setattr(ph, "_sysctl_set", fake_set)
    monkeypatch.setattr(ph, "_sysctl_bin", lambda: "/usr/sbin/sysctl")

    op = ph.validate_op({"op": "sysctl", "values": {"vm.swappiness": "180"}, "persist": True})
    msg = ph._op_sysctl(op)
    assert "180" in msg
    assert "vm.swappiness = 60" in bak.read_text()
    assert "vm.swappiness = 180" in conf.read_text()
    assert set_calls == [("vm.swappiness", "180")]

    # İkinci güncellemede yedekteki orijinal değer korunur, conf satırı çoğalmaz.
    runtime["vm.swappiness"] = "180"
    ph._op_sysctl(ph.validate_op({"op": "sysctl", "values": {"vm.swappiness": "100"}, "persist": True}))
    assert bak.read_text().count("vm.swappiness") == 1
    assert conf.read_text().count("vm.swappiness =") == 1
    assert "vm.swappiness = 100" in conf.read_text()

    # Revert: yedekteki izinli anahtar uygulanır; kötü/izin dışı satır yok sayılır.
    with bak.open("a", encoding="utf-8") as f:
        f.write("kernel.modprobe = /tmp/evil\n")
    set_calls.clear()
    ph._op_sysctl_revert({})
    assert set_calls == [("vm.swappiness", "60")]
    assert not conf.exists() and not bak.exists()


def test_privhelper_sysctl_restore_files(tmp_path, monkeypatch):
    conf = tmp_path / "conf"
    bak = tmp_path / "bak"
    monkeypatch.setattr(ph, "SYSCTL_CONF", str(conf))
    monkeypatch.setattr(ph, "SYSCTL_BAK", str(bak))
    monkeypatch.setattr(ph, "_sysctl_bin", lambda: "/usr/sbin/sysctl")
    runs: list[list[str]] = []

    def fake_run(argv, *, check=True, timeout=300):
        runs.append(list(argv))
        return subprocess.CompletedProcess(argv, 0, stdout="", stderr="")

    monkeypatch.setattr(ph, "_run", fake_run)
    op = ph.validate_op({
        "op": "sysctl_restore_files",
        "conf": "# yorum\nvm.swappiness = 180\n",
        "bak": "vm.swappiness = 60\n",
    })
    ph._op_sysctl_restore_files(op)
    assert conf.read_text() == "# yorum\nvm.swappiness = 180\n"
    assert bak.read_text() == "vm.swappiness = 60\n"
    assert runs == [["/usr/sbin/sysctl", "--system"]]

    # Her iki dosya da yoksa silinir; sysctl --system çağrılmaz.
    conf.write_text("x")
    bak.write_text("y")
    runs.clear()
    op = ph.validate_op({"op": "sysctl_restore_files", "conf": None, "bak": None})
    ph._op_sysctl_restore_files(op)
    assert not conf.exists() and not bak.exists()
    assert runs == []


def test_privhelper_pipewire_user_guard_and_shell_free_invocation(tmp_path, monkeypatch):
    monkeypatch.setenv("PKEXEC_UID", str(os.getuid()))
    if os.getuid() != 0:
        with pytest.raises(ph.OpError):
            ph._op_pipewire_rt({"user": "root"})
    import pwd

    me = pwd.getpwuid(os.getuid()).pw_name
    calls: list[list[str]] = []
    written: list[tuple[str, str]] = []
    monkeypatch.setattr(ph, "PIPEWIRE_RT_CONF", str(tmp_path / "pipewire.conf"))
    monkeypatch.setattr(ph, "_write_file", lambda p, c, mode=0o644: written.append((p, c)))
    monkeypatch.setattr(ph, "_bin", lambda name: "/usr/bin/gpasswd" if name == "gpasswd" else None)
    monkeypatch.setattr(ph, "_run", lambda argv, **kw: calls.append(list(argv)) or subprocess.CompletedProcess(argv, 0, "", ""))
    msg = ph._op_pipewire_rt({"user": me})
    assert "rtprio" in written[0][1]
    assert calls == [["/usr/bin/gpasswd", "-a", me, "audio"]]
    assert "audio" in msg


def test_privhelper_pkg_and_clean_ops_use_argv(tmp_path, monkeypatch):
    runs: list[list[str]] = []

    def fake_run(argv, **kw):
        runs.append(list(argv))
        return subprocess.CompletedProcess(argv, 0, stdout="", stderr="")

    monkeypatch.setattr(ph, "_run", fake_run)
    monkeypatch.setattr(ph, "_detect_pm", lambda: ("pacman", "/usr/bin/pacman"))
    ph._op_pkg_remove({"packages": ["vim", "nano"], "purge": True, "cascade": True})
    assert runs[-1] == ["/usr/bin/pacman", "-Rnsc", "--noconfirm", "vim", "nano"]
    monkeypatch.setattr(ph, "_detect_pm", lambda: ("apt", "/usr/bin/apt-get"))
    ph._op_pkg_remove({"packages": ["vim"], "purge": True, "cascade": True})
    assert runs[-2:] == [
        ["/usr/bin/apt-get", "purge", "-y", "vim"],
        ["/usr/bin/apt-get", "autoremove", "-y", "--purge"],
    ]

    monkeypatch.setattr(ph, "_require_bin", lambda name: f"/usr/bin/{name}")
    runs.clear()
    ph._op_clean_tmp({})
    argv = runs[-1]
    assert argv[0] == "/usr/bin/find" and "/tmp" in argv and "-delete" in argv
    assert "--" not in argv

    target = tmp_path / "cache"
    target.mkdir()
    (target / "a.bin").write_bytes(b"x" * 10)
    sub = target / "sub"
    sub.mkdir()
    (sub / "b").write_bytes(b"y")
    outside = tmp_path / "outside.txt"
    outside.write_text("keep")
    (target / "link").symlink_to(outside)
    msg = ph._op_clean_dir({"paths": [str(target)]})
    assert "3" in msg
    assert target.exists() and list(target.iterdir()) == []
    assert outside.exists() and outside.read_text() == "keep"


def test_privhelper_scx_set_writes_toml_shell_free(monkeypatch, tmp_path):
    written: list[tuple[str, str]] = []
    runs: list[list[str]] = []
    monkeypatch.setattr(ph, "SCX_TOML", str(tmp_path / "scx.toml"))
    monkeypatch.setattr(ph, "_require_bin", lambda name: f"/usr/bin/{name}")
    monkeypatch.setattr(ph, "_write_file", lambda p, c, mode=0o644: written.append((p, c)))
    monkeypatch.setattr(ph, "_read_file", lambda p: "scx_bpfland")
    monkeypatch.setattr(ph, "time", type("T", (), {"sleep": staticmethod(lambda _s: None)}))
    monkeypatch.setattr(
        ph, "_run",
        lambda argv, **kw: runs.append(list(argv)) or subprocess.CompletedProcess(argv, 0, stdout="active", stderr=""),
    )
    ph._op_scx_set({"name": "scx_bpfland", "mode": "gaming"})
    assert 'default_sched = "scx_bpfland"' in written[0][1]
    assert runs[:2] == [
        ["/usr/bin/systemctl", "enable", "--now", "scx_loader.service"],
        ["/usr/bin/systemctl", "restart", "scx_loader.service"],
    ]


# ---------------------------------------------------------------------------
# privops istemcisi
# ---------------------------------------------------------------------------

def _make_exe(path: Path, text: str = "#!/bin/sh\n") -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")
    path.chmod(0o755)
    return path


def test_privops_command_carries_ops_and_equals_argv():
    cmd = privops.Command(["sudo", "true"], ops=[{"op": "scx_stop"}])
    assert cmd == ["sudo", "true"]
    assert cmd.ops == [{"op": "scx_stop"}]
    assert privops.command_ops(cmd) == [{"op": "scx_stop"}]
    assert privops.command_ops(["true"]) == []
    assert privops.Command(["x"]).has_ops is False


def test_privops_find_helper_override_and_trust(tmp_path, monkeypatch):
    helper = _make_exe(tmp_path / "privhelper.py")
    monkeypatch.setenv("ABREK_PRIVHELPER", str(helper))
    assert privops.find_helper() == helper
    monkeypatch.setenv("ABREK_PRIVHELPER", str(tmp_path / "yok.py"))
    assert privops.find_helper() is None
    monkeypatch.delenv("ABREK_PRIVHELPER")
    # Kullanıcıya ait geçici dosya güvenilir root yardımcısı sayılmaz.
    assert privops._is_trusted_helper(helper) is False
    link = tmp_path / "link.py"
    link.symlink_to(helper)
    assert privops._is_trusted_helper(link) is False
    monkeypatch.setattr(privops, "HELPER_CANDIDATES", (str(helper),))
    assert privops.find_helper() is None
    # Aday yoksa hiçbiri dönmez; root'a ait olmayan dizinler reddedilir.
    assert privops._is_trusted_helper(tmp_path / "yok.py") is False


def test_privops_run_ops_sync_protocol(tmp_path, monkeypatch):
    helper = _make_exe(tmp_path / "privhelper.py")
    monkeypatch.setenv("ABREK_PRIVHELPER", str(helper))
    monkeypatch.setattr(privops, "pkexec_path", lambda: "/usr/bin/pkexec")
    captured: dict = {}

    def fake_run(argv, **kwargs):
        captured["argv"] = argv
        captured["request"] = json.loads(kwargs["input"])
        assert kwargs["timeout"] == 30 and kwargs["check"] is False
        marker = privops.HELPER_MARKER + json.dumps({
            "ok": True, "results": [{"index": 0, "op": "scx_stop", "ok": True, "message": "tamam"}],
        }, separators=(",", ":"))
        return subprocess.CompletedProcess(argv, 0, stdout="log\n" + marker + "\n", stderr="uyarı")

    monkeypatch.setattr(privops.subprocess, "run", fake_run)
    res = privops.run_ops_sync([{"op": "scx_stop"}], timeout=30)
    assert res.ok and res.code == 0 and res.failed_at is None
    assert captured["argv"] == ["/usr/bin/pkexec", str(helper)]
    assert captured["request"]["version"] == privops.HELPER_VERSION
    assert captured["request"]["stop_on_error"] is True
    assert res.results[0]["op"] == "scx_stop"

    # Yardımcı hata döndürdüğünde sonuç ve hata mesajı aktarılır.
    def fake_fail(argv, **kwargs):
        marker = privops.HELPER_MARKER + json.dumps({
            "ok": False, "results": [{"index": 0, "ok": False, "message": "reddedildi"}],
        })
        return subprocess.CompletedProcess(argv, 1, stdout=marker + "\n", stderr="")

    monkeypatch.setattr(privops.subprocess, "run", fake_fail)
    res = privops.run_ops_sync([{"op": "scx_stop"}])
    assert not res.ok and res.failed_at == 0

    # Kimlik doğrulama hataları
    monkeypatch.setattr(
        privops.subprocess, "run",
        lambda argv, **kw: subprocess.CompletedProcess(argv, 126, stdout="", stderr="iptal"),
    )
    res = privops.run_ops_sync([{"op": "scx_stop"}])
    assert not res.ok and res.code == 126 and "Kimlik doğrulama" in res.error
    monkeypatch.setattr(
        privops.subprocess, "run",
        lambda argv, **kw: subprocess.CompletedProcess(argv, 127, stdout="", stderr="yok"),
    )
    assert "Yetkilendirme reddedildi" in privops.run_ops_sync([{"op": "scx_stop"}]).error

    monkeypatch.setattr(
        privops.subprocess, "run",
        lambda argv, **kw: (_ for _ in ()).throw(subprocess.TimeoutExpired(argv, 1)),
    )
    assert privops.run_ops_sync([{"op": "scx_stop"}]).code == 124
    monkeypatch.setattr(
        privops.subprocess, "run",
        lambda argv, **kw: (_ for _ in ()).throw(OSError("boom")),
    )
    assert privops.run_ops_sync([{"op": "scx_stop"}]).code == 127


def test_privops_run_ops_sync_missing_helper_or_pkexec(monkeypatch):
    monkeypatch.delenv("ABREK_PRIVHELPER", raising=False)
    monkeypatch.setattr(privops, "find_helper", lambda: None)
    res = privops.run_ops_sync([{"op": "scx_stop"}])
    assert not res.ok and res.code == 127 and "privhelper" in res.error
    monkeypatch.setattr(privops, "find_helper", lambda: Path("/usr/local/lib/abrek-optimizer/privhelper.py"))
    monkeypatch.setattr(privops, "pkexec_path", lambda: None)
    res = privops.run_ops_sync([{"op": "scx_stop"}])
    assert not res.ok and res.code == 127 and "pkexec" in res.error
    assert privops.run_ops_sync([]).ok is True


def test_privops_parse_result_and_error_helpers():
    assert privops.parse_result("foo") is None
    assert privops.parse_result(privops.HELPER_MARKER + "{bozuk") is None
    assert privops.parse_result(privops.HELPER_MARKER + "[]") is None
    assert privops.parse_result(
        "a\n" + privops.HELPER_MARKER + '{"ok":true,"results":[]}' + "\nb"
    ) == {"ok": True, "results": []}
    assert privops.auth_error_message(126).startswith("Kimlik")
    assert "127" not in privops.auth_error_message(127)
    assert "9" in privops.auth_error_message(9)
    assert privops.build_request([{"op": "scx_stop"}]) == (
        '{"version":1,"ops":[{"op":"scx_stop"}],"stop_on_error":true}'
    )


# ---------------------------------------------------------------------------
# Snapshot
# ---------------------------------------------------------------------------

def _state_status(**kw) -> go.Status:
    base = dict(
        kernel="6.12-test", cpu_governor="powersave", epp="balance_power",
        power_profile="balanced", swappiness=60, vm_max_map_count=65530,
        tcp_cc="cubic", tcp_qdisc="fq_codel", scx_running="scx_lavd",
        amd_gpu_level="auto", amd_x3d_mode="cache",
        amd_x3d_path="/sys/bus/platform/drivers/amd_x3d_vcache/x/amd_x3d_mode",
        zram_active=False,
    )
    base.update(kw)
    return go.Status(**base)


@pytest.fixture
def snap_env(tmp_path, monkeypatch):
    monkeypatch.setattr(snapshot, "SNAPSHOT_DIR", tmp_path / "snapshots")
    monkeypatch.setattr(snapshot, "LAST_OPERATION_FILE", tmp_path / "last_operation.json")
    monkeypatch.setattr(snapshot, "_read_kwin_value", lambda key: "")
    monkeypatch.setattr(go, "read_status", lambda: _state_status())
    return tmp_path


def test_snapshot_capture_auto_prune_and_last_operation(snap_env):
    snap = snapshot.capture_auto("test")
    assert snap.name.startswith("auto_")
    assert snap.notes == "Otomatik snapshot: test"
    assert snap.amd_gpu_level == "auto" and snap.x3d_mode == "cache"
    assert snapshot.load(snap.name).cpu_governor == "powersave"

    # Eski otomatikler budanır (en yeni korunur), manuel snapshot'lara dokunulmaz.
    for i in range(5):
        s = snapshot.SystemSnapshot(name=f"auto_20200101_00000{i}")
        snapshot.save(s)
        p = snapshot.SNAPSHOT_DIR / f"{s.name}.json"
        os.utime(p, (1_600_000_000 + i, 1_600_000_000 + i))
    manual = snapshot.SystemSnapshot(name="manuel")
    snapshot.save(manual)
    removed = snapshot.prune_auto(keep=2)
    assert len(removed) == 4
    remaining = [s.name for s in snapshot.list_snapshots()]
    assert "manuel" in remaining
    assert sum(1 for n in remaining if n.startswith("auto_")) == 2
    assert snap.name in remaining

    snapshot.set_last_operation(snap.name, "deneme")
    op = snapshot.get_last_operation()
    assert op and op["snapshot"] == snap.name and op["description"] == "deneme"
    snapshot.delete(snap.name)
    assert snapshot.get_last_operation() is None
    snapshot.set_last_operation("olmayan", "x")
    assert snapshot.get_last_operation() is None
    snapshot.clear_last_operation()


def test_snapshot_restore_commands_and_filtering():
    snap = snapshot.SystemSnapshot(
        name="s",
        cpu_governor="performance", epp="performance", power_profile="performance",
        swappiness=180, thp="madvise", vm_max_map_count=1048576,
        tcp_cc="cubic", tcp_qdisc="fq_codel", scx_running="bpfland_1.1.4_x86_64_unknown_linux_gnu",
        amd_gpu_level="high",
        x3d_mode="cache", x3d_path="/sys/bus/platform/drivers/amd_x3d_vcache/x/amd_x3d_mode",
        kwin_allow_tearing="true", kwin_latency_policy="ExtremelyLow",
        abrek_sysctl_conf="vm.swappiness = 180\n", abrek_sysctl_bak="vm.swappiness = 60\n",
    )
    all_cmds = snapshot.restore_commands(snap)
    all_ops = [op for c in all_cmds for op in privops.command_ops(c)]
    op_names = [op["op"] for op in all_ops]
    for expected in (
        "governor", "epp", "sysctl", "thp", "amd_gpu_level", "x3d",
        "scx_set", "sysctl_restore_files",
    ):
        assert expected in op_names
    # sysctl_conf her zaman en sonda bir geri yükleme/temizleme işlemi üretir
    assert op_names[-1] == "sysctl_restore_files"
    scx_op = next(op for op in all_ops if op["op"] == "scx_set")
    assert scx_op["name"] == "scx_bpfland"
    x3d_op = next(op for op in all_ops if op["op"] == "x3d")
    assert x3d_op["mode"] == "cache" and x3d_op["path"].startswith("/sys/bus/platform")
    gpu_op = next(op for op in all_ops if op["op"] == "amd_gpu_level")
    assert gpu_op["level"] == "high"
    # PPD/KWin gibi kullanıcı komutları da listede olmalı
    assert any("powerprofilesctl" in " ".join(c) for c in all_cmds)
    assert any("kwriteconfig" in " ".join(c) for c in all_cmds)
    # max_map_count varsayılan değilse her durumda geri yüklenir
    assert any(op["op"] == "sysctl" and "vm.max_map_count" in op.get("values", {}) for op in all_ops)

    only = snapshot.restore_commands(snap, include={"max_map_count", "amd_gpu", "x3d", "scx", "sysctl_conf"})
    flat = [op["op"] for c in only for op in privops.command_ops(c)]
    assert flat == ["sysctl", "amd_gpu_level", "x3d", "scx_set", "sysctl_restore_files"]
    # Filtre dışı kategoriler yok
    assert not any("powerprofilesctl" in " ".join(c) for c in only)
    assert not any("kwriteconfig" in " ".join(c) for c in only)
    # scx boşsa durdurma komutu üretilir
    stopped = snapshot.SystemSnapshot(name="s2", abrek_sysctl_conf="", abrek_sysctl_bak="")
    cmds = snapshot.restore_commands(stopped, include={"scx", "sysctl_conf"})
    assert [op["op"] for c in cmds for op in privops.command_ops(c)] == ["scx_stop", "sysctl_restore_files"]
    restore_op = privops.command_ops(cmds[-1])[0]
    assert restore_op["conf"] is None and restore_op["bak"] is None
    assert "rm -f /etc/sysctl.d/99-abrekoptimizer.conf" in cmds[-1][2]

    labels = [label for label, _ in snapshot.restore_steps(snap, include={"swappiness", "max_map_count", "sysctl_conf"})]
    assert labels == ["Swappiness", "vm.max_map_count", "Abrek sysctl dosyaları"]


def test_snapshot_diff_and_format():
    before = snapshot.SystemSnapshot(
        name="a", swappiness=60, vm_max_map_count=65530, scx_running="scx_lavd",
        amd_gpu_level="auto", x3d_mode="frequency", tcp_cc="cubic", tcp_qdisc="fq_codel",
        zram_active=False,
    )
    after = snapshot.SystemSnapshot(
        name="b", swappiness=180, vm_max_map_count=1048576,
        scx_running="bpfland_1.1.4_x86_64_unknown_linux_gnu",
        amd_gpu_level="high", x3d_mode="cache", tcp_cc="bbr", tcp_qdisc="fq",
        zram_active=True,
    )
    items = snapshot.diff_snapshots(before, after)
    keys = {it.key for it in items}
    assert {
        "swappiness", "vm_max_map_count", "scx_running", "amd_gpu_level",
        "x3d_mode", "tcp_cc", "tcp_qdisc", "zram_active",
    } <= keys
    scx = next(it for it in items if it.key == "scx_running")
    assert scx.before == "lavd" and scx.after == "bpfland"
    assert snapshot.diff_snapshots(before, before) == []
    assert "Swappiness: 60 → 180" in snapshot.format_diff(items)
    st = _state_status(cpu_governor="performance")
    assert snapshot.snapshot_from_status(st).cpu_governor == "performance"
    assert snapshot.diff_from_status(before, st)
    text = snapshot.format_snapshot(after)
    assert "Swappiness: 180" in text and "AMD 3D V-Cache: cache" in text


# ---------------------------------------------------------------------------
# Game wrapper
# ---------------------------------------------------------------------------

def _game_for_wrap() -> GameProfile:
    return GameProfile(
        id="testgame", name="Test Game", steam_appid=424242, mode="native",
        accent="#ffffff", summary="test", tweak_ids=("max_map_count", "swappiness"),
    )


def _wrap_status() -> go.Status:
    return go.Status(
        vm_max_map_count=65530, swappiness=60, zram_active=False,
        cpu_governor="performance",
    )


class _FakeProc:
    def __init__(self, rc=0):
        self.rc = rc

    def wait(self, timeout=None):
        return self.rc

    def send_signal(self, sig):
        pass

    def terminate(self):
        pass


def test_gamewrap_build_commands_profile_and_tweaks(monkeypatch):
    game = _game_for_wrap()
    monkeypatch.setattr(gamewrap.prof, "load_all", lambda: {
        "Test Game": profiles.Profile(name="Test Game", governor="performance", bbr=True),
    })
    cmds, cats = gamewrap.build_apply_commands(game, 424242, _wrap_status())
    assert cmds
    assert {"governor", "tcp", "sysctl_conf", "max_map_count", "swappiness"} <= cats
    # Profil tweak'leri (bbr/swappiness/max_map) değil, yalnızca oturum-güvenli tweak'ler uygulanır;
    # burada tümü oturum-güvenli listede.
    all_ops = [op for c in cmds for op in privops.command_ops(c)]
    assert {op["op"] for op in all_ops} == {"governor", "sysctl"}
    ops, user_cmds, restoration = gamewrap._split_commands(cmds)
    assert len(ops) >= 2 and user_cmds == []
    assert "sysctl_conf" in restoration

    # Eşleşmeyen profil yok sayılır
    monkeypatch.setattr(gamewrap.prof, "load_all", lambda: {"Başka Oyun": profiles.Profile(name="Başka Oyun", governor="powersave")})
    cmds2, cats2 = gamewrap.build_apply_commands(_game_for_wrap(), 999999, _wrap_status())
    ops2 = [op for c in cmds2 for op in privops.command_ops(c)]
    assert not any(op["op"] == "governor" for op in ops2)
    assert "max_map_count" in cats2


def test_gamewrap_success_applies_and_restores(monkeypatch, tmp_path):
    game = _game_for_wrap()
    monkeypatch.setattr(library, "by_appid", lambda appid: game if appid == 424242 else None)
    monkeypatch.setattr(gamewrap.prof, "load_all", lambda: {})
    snap_obj = snapshot.SystemSnapshot(name="auto_wrap")
    captured: dict = {}
    calls: list[list[dict]] = []
    deleted: list[str] = []

    monkeypatch.setattr(gamewrap.snap, "capture_auto", lambda desc: captured.setdefault("desc", desc) and snap_obj or snap_obj)
    monkeypatch.setattr(gamewrap.snap, "delete", lambda name: deleted.append(name))

    def fake_restore(s, include=None):
        captured["include"] = set(include or ())
        return [privops.Command(["true"], ops=[{"op": "sysctl_restore_files", "conf": None, "bak": None}])]

    monkeypatch.setattr(gamewrap.snap, "restore_commands", fake_restore)

    def fake_run_ops(ops, timeout=900, **kw):
        calls.append(ops)
        return privops.ExecResult(ok=True, code=0, results=[{"ok": True, "index": i} for i in range(len(ops))])

    monkeypatch.setattr(gamewrap, "run_ops_sync", fake_run_ops)
    popens: list[list[str]] = []

    def fake_popen(argv):
        popens.append(list(argv))
        return _FakeProc(7)

    monkeypatch.setattr(gamewrap.subprocess, "Popen", fake_popen)
    monkeypatch.setattr(gamewrap, "_forward_signals", lambda proc: None)
    logs: list[str] = []
    rc = gamewrap.run_game_wrapper(424242, ["fakegame", "--x"], log=logs.append, status=_wrap_status())
    assert rc == 7
    assert popens == [["fakegame", "--x"]]
    assert len(calls) == 2  # uygulama + geri yükleme
    assert any(op["op"] == "sysctl" for op in calls[0])
    assert [op["op"] for op in calls[1]] == ["sysctl_restore_files"]
    assert {"max_map_count", "swappiness", "sysctl_conf"} <= captured["include"]
    assert deleted == ["auto_wrap"]
    assert "oturum ayarları geri yükleniyor" in "\n".join(logs)


def test_gamewrap_partial_failure_restores_and_keeps_snapshot_if_restore_fails(monkeypatch):
    game = _game_for_wrap()
    monkeypatch.setattr(library, "by_appid", lambda appid: game)
    monkeypatch.setattr(gamewrap.prof, "load_all", lambda: {})
    snap_obj = snapshot.SystemSnapshot(name="auto_wrap")
    deleted: list[str] = []
    restore_called: list[set] = []
    monkeypatch.setattr(gamewrap.snap, "capture_auto", lambda desc: snap_obj)
    monkeypatch.setattr(gamewrap.snap, "delete", lambda name: deleted.append(name))
    monkeypatch.setattr(
        gamewrap.snap, "restore_commands",
        lambda s, include=None: restore_called.append(set(include or ())) or [
            privops.Command(["true"], ops=[{"op": "sysctl_restore_files", "conf": None, "bak": None}])
        ],
    )
    results = iter([
        privops.ExecResult(ok=False, code=1, results=[
            {"ok": True, "index": 0}, {"ok": False, "index": 1, "message": "izin yok"},
        ]),
        privops.ExecResult(ok=False, code=1, results=[{"ok": False, "index": 0, "message": "geri alınamadı"}]),
    ])
    monkeypatch.setattr(gamewrap, "run_ops_sync", lambda ops, **kw: next(results))
    monkeypatch.setattr(gamewrap.subprocess, "Popen", lambda argv: _FakeProc(0))
    monkeypatch.setattr(gamewrap, "_forward_signals", lambda proc: None)
    logs: list[str] = []
    rc = gamewrap.run_game_wrapper(424242, ["fakegame"], log=logs.append, status=_wrap_status())
    assert rc == 0
    assert len(restore_called) == 1  # kısmi başarıda dokunulan kategoriler geri yüklenir
    assert deleted == []  # geri yükleme başarısız: snapshot korunur
    assert any("snapshot korundu" in line for line in logs)


def test_gamewrap_no_changes_or_snapshot_failure_behavior(monkeypatch):
    game = _game_for_wrap()
    monkeypatch.setattr(library, "by_appid", lambda appid: game)
    monkeypatch.setattr(gamewrap.prof, "load_all", lambda: {})
    snap_obj = snapshot.SystemSnapshot(name="auto_wrap")
    deleted: list[str] = []
    monkeypatch.setattr(gamewrap.snap, "capture_auto", lambda desc: snap_obj)
    monkeypatch.setattr(gamewrap.snap, "delete", lambda name: deleted.append(name))
    popens: list[list[str]] = []
    monkeypatch.setattr(gamewrap.subprocess, "Popen", lambda argv: popens.append(list(argv)) or _FakeProc(0))
    monkeypatch.setattr(gamewrap, "_forward_signals", lambda proc: None)

    # Hiçbir işlem başarılı değilse geri yükleme yapılmaz, boş snapshot silinir.
    monkeypatch.setattr(
        gamewrap, "run_ops_sync",
        lambda ops, **kw: privops.ExecResult(ok=False, code=1, results=[{"ok": False}]),
    )
    restore_calls: list = []
    monkeypatch.setattr(gamewrap.snap, "restore_commands", lambda *a, **k: restore_calls.append(1) or [])
    rc = gamewrap.run_game_wrapper(424242, ["fakegame"], log=lambda _m: None, status=_wrap_status())
    assert rc == 0 and deleted == ["auto_wrap"] and restore_calls == []

    # Snapshot alınamazsa ayarlar uygulanmaz, oyun yine başlar.
    deleted.clear()
    popens.clear()
    applied: list = []
    monkeypatch.setattr(gamewrap.snap, "capture_auto", lambda desc: (_ for _ in ()).throw(OSError("disk dolu")))
    monkeypatch.setattr(gamewrap, "run_ops_sync", lambda ops, **kw: applied.append(1))
    logs: list[str] = []
    rc = gamewrap.run_game_wrapper(424242, ["fakegame"], log=logs.append, status=_wrap_status())
    assert rc == 0 and popens == [["fakegame"]] and applied == []
    assert any("snapshot alınamadı" in line for line in logs)
    assert deleted == []

    # Oyun komutu yoksa kullanım hatası, hiçbir şey çalışmaz.
    assert gamewrap.run_game_wrapper(424242, [], log=lambda _m: None) == 2


# ---------------------------------------------------------------------------
# MangoHud / FPS log analizi
# ---------------------------------------------------------------------------

def test_fpslog_parse_header_delimiters_and_1pct_low():
    text = (
        "\ufeff# MangoHud log\n"
        "fps,frametime,cpu_load,gpu_load,elapsed\n"
        "120,8.0,20,50,0.0\n"
        "100,9.5,25,55,0.5\n"
        "80,11.0,30,60,1.0\n"
        "60,15.0,35,65,1.5\n"
        "bozuk,veri,1,2,3\n"
    )
    st = fpslog.parse_text(text, source="log.csv")
    assert st.samples == 4 and st.source == "log.csv"
    assert st.avg_fps == pytest.approx(90.0)
    assert st.min_fps == 60 and st.max_fps == 120
    assert st.min_fps and st.max_fps
    # 1% low: n=4 → k=1, en yavaş frametime 15ms → 66.67 fps
    assert st.low_1_fps == pytest.approx(1000 / 15.0)
    assert st.avg_frametime_ms == pytest.approx((8 + 9.5 + 11 + 15) / 4)
    assert st.gpu_load == pytest.approx(57.5) and st.cpu_load == pytest.approx(27.5)
    # Frametime varsa süre frametime toplamından hesaplanır
    assert st.duration_s == pytest.approx((8 + 9.5 + 11 + 15) / 1000.0)

    # Noktalı virgül + ondalık virgül + elapsed yok, frametime yok
    semi = "fps;cpu_load;gpu_load\n120,5;10,5;40,0\n100,5;20,5;60,0\n"
    st2 = fpslog.parse_text(semi)
    assert st2.samples == 2 and st2.avg_fps == pytest.approx(110.5)
    # k=1, en düşük fps 100.5
    assert st2.low_1_fps == pytest.approx(100.5)
    assert st2.cpu_load == pytest.approx(15.5)
    assert st2.duration_s == 0.0

    elapsed_log = "fps,elapsed\n60,1.0\n60,2.5\n60,4.0\n"
    st3 = fpslog.parse_text(elapsed_log)
    assert st3.duration_s == pytest.approx(3.0)

    # Başlıksız / boş / örneksiz loglar hata verir
    for bad in ("", "   ", "a,b,c\n1,2,3\n", "fps,frametime\nabc,def\n"):
        with pytest.raises(fpslog.FpsLogError):
            fpslog.parse_text(bad)


def test_fpslog_parse_file_compare_and_format(tmp_path, monkeypatch):
    before = tmp_path / "before.csv"
    after = tmp_path / "after.csv"
    before.write_text("fps,frametime\n60,16.6\n60,16.6\n60,16.6\n", encoding="utf-8")
    after.write_text("fps,frametime\n75,13.3\n75,13.3\n75,13.3\n", encoding="utf-8")
    b = fpslog.parse_file(before)
    a = fpslog.parse_file(after)
    assert b.samples == 3 and b.mtime > 0
    cmp = fpslog.compare(b, a)
    assert cmp.avg_delta == pytest.approx(15.0) and cmp.avg_pct == pytest.approx(25.0)
    assert cmp.verdict == "belirgin kazanç"
    assert "Ortalama FPS: 60.0 → 75.0" in fpslog.format_comparison(cmp)
    assert "1% low" in fpslog.format_stats(a)

    worse = fpslog.compare(a, b)
    assert worse.verdict == "gerileme"
    empty = fpslog.FpsStats()
    with pytest.raises(fpslog.FpsLogError):
        fpslog.compare(empty, a)
    with pytest.raises(fpslog.FpsLogError):
        fpslog.parse_file(tmp_path / "yok.csv")

    monkeypatch.setenv("MANGOHUD_LOG_DIR", str(tmp_path))
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path))
    (tmp_path / "MangoHud").mkdir()
    log_file = tmp_path / "MangoHud" / "game.csv"
    log_file.write_text("fps,frametime,gpu_load\n60,16.6,40\n")
    not_log = tmp_path / "notes.txt"
    not_log.write_text("fps\n")
    assert fpslog.is_mangohud_log(log_file)
    assert not fpslog.is_mangohud_log(not_log)
    found = fpslog.find_logs()
    assert log_file in found
    assert fpslog.format_log_time(0) == "—"
    assert fpslog.format_log_time(time.time()).startswith("20")


# ---------------------------------------------------------------------------
# Doctor
# ---------------------------------------------------------------------------

def _healthy_status() -> go.Status:
    return go.Status(
        kernel="6.12-cachyos", cpu_governor="performance", epp="performance",
        power_profile="performance", tcp_cc="bbr", tcp_qdisc="fq",
        swappiness=180, zram_active=True, zram_size=8 * 1024 * 1024,
        vm_max_map_count=1048576, thp="madvise",
        scx_running="bpfland_1.1.4_x86_64_unknown_linux_gnu",
        has_scx_loader=True, scx_loader_service="active",
        ananicy_service="inactive", has_gamemode=True, has_mangohud=True,
        has_gamescope=True, pipewire_rt=True,
        gpu_vendor="AMD", gpu_name="RX 7800 XT", amd_gpu_level="high",
        amd_x3d_mode="cache", amd_x3d_path="/sys/bus/platform/drivers/amd_x3d_vcache/x/amd_x3d_mode",
        desktop_env="KDE", compositor="wayland", kwin_allow_tearing=True,
        kwin_latency_policy="ExtremelyLow",
    )


def test_doctor_healthy_and_error_exit_codes(monkeypatch):
    monkeypatch.setattr(doctor, "find_helper", lambda: Path("/usr/local/lib/abrek-optimizer/privhelper.py"))
    monkeypatch.setattr(doctor, "pkexec_path", lambda: "/usr/bin/pkexec")
    monkeypatch.setattr(doctor, "LEGACY_SUDOERS", "/nonexistent/legacy-sudoers")
    monkeypatch.setattr(doctor.shutil, "which", lambda name: "/usr/bin/abrek-optimizer")
    report = doctor.run_doctor(_healthy_status(), include_sysctl_file=False)
    assert report.healthy and report.error_count == 0
    assert doctor.doctor_exit_code(report) == 0
    ids = {c.id: c for c in report.checks}
    assert ids["privhelper"].status == "ok"
    assert ids["legacy_sudoers"].status == "ok"
    assert ids["amd_gpu_level"].status == "ok"
    assert ids["amd_x3d"].status == "ok"
    assert ids["scx"].status == "ok"
    assert ids["bbr"].status == "ok"
    assert ids["swappiness"].status == "ok"
    data = report.to_dict()
    assert data["summary"]["error"] == 0 and len(data["checks"]) == len(report.checks)
    assert json.loads(report.to_json())["healthy"] is True
    assert doctor.check_summary_counts(report)["ok"] == report.ok_count
    assert "[OK]" in report.format_text() and "Abrek Optimizer Doctor" in report.format_text()

    # Privhelper kurulu ama pkexec yok → hata, çıkış kodu 1
    monkeypatch.setattr(doctor, "pkexec_path", lambda: None)
    bad = doctor.run_doctor(_healthy_status(), include_sysctl_file=False)
    assert bad.error_count == 1 and not bad.healthy
    assert doctor.doctor_exit_code(bad) == 1
    assert next(c for c in bad.checks if c.id == "privhelper").status == "error"

    # Yardımcı yok → yalnızca uyarı (çıkış kodu 0)
    monkeypatch.setattr(doctor, "find_helper", lambda: None)
    warn = doctor.run_doctor(_healthy_status(), include_sysctl_file=False)
    assert warn.error_count == 0 and warn.warn_count >= 1
    assert doctor.doctor_exit_code(warn) == 0


def test_doctor_warnings_and_sysctl_file(tmp_path, monkeypatch):
    st = go.Status(
        kernel="6.12", cpu_governor="powersave", epp="balance_power",
        power_profile="balanced", tcp_cc="cubic", tcp_qdisc="fq_codel",
        swappiness=60, zram_active=True, vm_max_map_count=65530, thp="always",
        scx_running="rusty_1.0.0_x86_64", has_scx_loader=True, scx_loader_service="active",
        ananicy_service="active", has_gamemode=True,
        gpu_vendor="AMD", amd_gpu_level="", pipewire_rt=False,
        has_mangohud=False, has_gamescope=False, mitigations_off=True,
    )
    monkeypatch.setattr(doctor, "find_helper", lambda: None)
    monkeypatch.setattr(doctor, "pkexec_path", lambda: None)
    monkeypatch.setattr(doctor, "LEGACY_SUDOERS", "/nonexistent/legacy-sudoers")
    monkeypatch.setattr(doctor.shutil, "which", lambda name: None)
    conf = tmp_path / "99-abrek.conf"
    monkeypatch.setattr(doctor, "ABREK_SYSCTL_CONF", str(conf))
    monkeypatch.setattr(doctor, "ABREK_SYSCTL_BAK", str(tmp_path / "99-abrek.bak"))

    report = doctor.run_doctor(st)
    by_id = {c.id: c for c in report.checks}
    assert by_id["sysctl_conf"].status == "info"
    assert by_id["governor"].status == "warn"
    assert by_id["epp"].status == "warn" and by_id["ppd"].status == "warn"
    assert by_id["bbr"].status == "info"
    assert by_id["swappiness"].status == "warn"
    assert by_id["thp"].status == "warn"
    assert by_id["scx"].status == "warn"
    assert by_id["ananicy"].status == "warn"
    assert by_id["amd_gpu_level"].status == "info"  # okunamayan seviye için eylem önerilmez
    assert by_id["pipewire"].status == "info"
    assert by_id["mitigations"].status == "info"
    st.amd_gpu_level = "auto"
    readable = {c.id: c for c in doctor.run_doctor(st, include_sysctl_file=False).checks}
    assert readable["amd_gpu_level"].status == "warn"

    conf.write_text("# yorum\nvm.swappiness = 180\n", encoding="utf-8")
    ok = doctor.run_doctor(st, include_sysctl_file=False)
    # include_sysctl_file=False bu kontrolü hiç eklemez
    assert "sysctl_conf" not in {c.id for c in ok.checks}
    conf.write_text("vm.swappiness = 180\nbozuk satır\n", encoding="utf-8")
    bad_report = doctor.DoctorReport(kernel="k")
    doctor._check_sysctl_conf(bad_report)
    assert bad_report.checks[0].status == "warn" and "geçersiz" in bad_report.checks[0].detail
    conf.write_text("vm.swappiness = 180\n", encoding="utf-8")
    (tmp_path / "99-abrek.bak").write_text("vm.swappiness = 60\n", encoding="utf-8")
    good = doctor.DoctorReport(kernel="k")
    doctor._check_sysctl_conf(good)
    assert good.checks[0].status == "ok" and "yedek" in good.checks[0].detail

    # Eski sudoers dosyası varsa uyarı
    legacy = tmp_path / "legacy-sudoers"
    legacy.write_text("x")
    monkeypatch.setattr(doctor, "LEGACY_SUDOERS", str(legacy))
    rep = doctor.run_doctor(st, include_sysctl_file=False)
    leg = next(c for c in rep.checks if c.id == "legacy_sudoers")
    assert leg.status == "warn" and "90-abrek-optimizer" in leg.hint


# ---------------------------------------------------------------------------
# Güncelleme denetimi
# ---------------------------------------------------------------------------

def _set_update_cfg(tmp_path, monkeypatch):
    from abrekoptimizer import i18n

    monkeypatch.setattr(i18n, "CONFIG_DIR", tmp_path / "config")


def test_update_opt_in_throttle_and_version_compare(tmp_path, monkeypatch):
    _set_update_cfg(tmp_path, monkeypatch)
    assert update.update_check_enabled() is False
    assert update.should_auto_check(now=1000.0) is False
    assert update.cached_update_info() is None

    update.set_update_check_enabled(True)
    assert update.update_check_enabled() is True
    assert update.should_auto_check(now=1000.0) is True

    info = update.UpdateInfo(version="0.6.0", tag="v0.6.0", name="Test", notes="notlar")
    update.record_update_result(checked_at=1000.0, info=info)
    assert update.cached_update_info() == info
    assert update.should_auto_check(now=1000.0 + update.CHECK_INTERVAL_S - 1) is False
    assert update.should_auto_check(now=1000.0 + update.CHECK_INTERVAL_S) is True
    update.record_update_result(checked_at=2000.0, info=None)
    assert update.cached_update_info() is None
    assert update.load_settings().get("update_check_enabled") is True

    update.set_update_check_enabled(False)
    assert update.should_auto_check(now=10**9) is False

    assert update.parse_version("v0.5.0") == (0, 5, 0)
    assert update.parse_version("0.5.0-beta.1") == (0, 5, 0)
    assert update.parse_version("bozuk") == (0,)
    assert update.is_newer("v0.10.0", "0.9.0") is True
    assert update.is_newer("0.5.0", "0.5.0") is False
    assert update.is_newer("0.4.9", "0.5.0") is False


def test_update_fetch_and_check_for_update(tmp_path, monkeypatch):
    _set_update_cfg(tmp_path, monkeypatch)
    payload = {
        "tag_name": "v0.9.0", "name": "Sürüm 0.9", "html_url": "https://example.invalid/rel",
        "body": "yenilikler", "published_at": "2026-01-01T00:00:00Z",
    }

    class FakeResponse:
        def __init__(self, data: bytes):
            self.data = data

        def __enter__(self):
            return self

        def __exit__(self, *a):
            return False

        def read(self, n=-1):
            return self.data

    seen: list = []

    def fake_urlopen(req, timeout=6.0):
        seen.append((req.full_url, req.headers.get("User-agent"), timeout))
        return FakeResponse(json.dumps(payload).encode())

    monkeypatch.setattr(update.urllib.request, "urlopen", fake_urlopen)
    newer, latest = update.check_for_update("0.5.0", timeout=3.0)
    assert newer is not None and newer.version == "0.9.0" and latest.tag == "v0.9.0"
    assert newer.url == "https://example.invalid/rel" and newer.notes == "yenilikler"
    assert seen[0][0] == update.RELEASES_API and seen[0][2] == 3.0
    assert update.cached_update_info().tag == "v0.9.0"

    # Güncel sürüm: newer None, en son bilgisi döner
    newer, latest = update.check_for_update("0.9.0", record=False)
    assert newer is None and latest.version == "0.9.0"

    # Hatalı yanıtlar
    def raise_http(req, timeout=6.0):
        raise urllib.error.HTTPError(update.RELEASES_API, 404, "yok", {}, None)

    monkeypatch.setattr(update.urllib.request, "urlopen", raise_http)
    with pytest.raises(update.UpdateCheckError):
        update.fetch_latest_release()

    def raise_url(req, timeout=6.0):
        raise urllib.error.URLError("ağ yok")

    monkeypatch.setattr(update.urllib.request, "urlopen", raise_url)
    with pytest.raises(update.UpdateCheckError):
        update.fetch_latest_release()

    monkeypatch.setattr(
        update.urllib.request, "urlopen", lambda req, timeout=6.0: FakeResponse(b"{bozuk")
    )
    with pytest.raises(update.UpdateCheckError):
        update.fetch_latest_release()
    monkeypatch.setattr(
        update.urllib.request, "urlopen", lambda req, timeout=6.0: FakeResponse(b"[]")
    )
    with pytest.raises(update.UpdateCheckError):
        update.fetch_latest_release()
    monkeypatch.setattr(
        update.urllib.request, "urlopen", lambda req, timeout=6.0: FakeResponse(b'{"tag_name": ""}')
    )
    with pytest.raises(update.UpdateCheckError):
        update.fetch_latest_release()


# ---------------------------------------------------------------------------
# CLI (__main__)
# ---------------------------------------------------------------------------

def test_cli_version_help_and_doctor_exit_codes(monkeypatch, capsys):
    from abrekoptimizer import __main__ as cli

    assert cli.main(["--version"]) == 0
    assert "Abrek Optimizer" in capsys.readouterr().out
    assert cli.main(["--help"]) == 0
    help_out = capsys.readouterr().out
    assert "--doctor" in help_out and "--game" in help_out and "--check-update" in help_out

    healthy = doctor.DoctorReport(kernel="6.12", checks=[
        doctor.DoctorCheck("a", "A", "ok", "iyi"),
        doctor.DoctorCheck("b", "B", "warn", "uyarı"),
    ])
    monkeypatch.setattr(doctor, "run_doctor", lambda: healthy)
    assert cli.main(["--doctor"]) == 0
    assert "[OK]" in capsys.readouterr().out
    assert cli.main(["--doctor", "--json"]) == 0
    parsed = json.loads(capsys.readouterr().out)
    assert parsed["healthy"] is True and parsed["summary"]["warn"] == 1

    broken = doctor.DoctorReport(kernel="6.12", checks=[
        doctor.DoctorCheck("x", "X", "error", "bozuk"),
    ])
    monkeypatch.setattr(doctor, "run_doctor", lambda: broken)
    assert cli.main(["--doctor", "--json"]) == 1
    assert json.loads(capsys.readouterr().out)["summary"]["error"] == 1


def test_cli_check_update_and_game_args(monkeypatch, capsys):
    from abrekoptimizer import __main__ as cli

    newer = update.UpdateInfo(version="0.6.0", tag="v0.6.0", name="Yeni", url="https://example.invalid")
    monkeypatch.setattr(update, "check_for_update", lambda: (newer, newer))
    assert cli.main(["--check-update"]) == 0
    out = capsys.readouterr().out
    assert "Yeni sürüm mevcut: v0.6.0" in out

    latest = update.UpdateInfo(version="0.5.0", tag="v0.5.0")
    monkeypatch.setattr(update, "check_for_update", lambda: (None, latest))
    assert cli.main(["--check-update"]) == 0
    assert "Güncel sürümü kullanıyorsunuz" in capsys.readouterr().out

    def fail():
        raise update.UpdateCheckError("ağ yok")

    monkeypatch.setattr(update, "check_for_update", fail)
    assert cli.main(["--check-update"]) == 1
    assert "Güncelleme denetlenemedi" in capsys.readouterr().out

    # --game doğrulamaları
    assert cli.main(["--game"]) == 2
    assert cli.main(["--game", "abc", "cmd"]) == 2
    assert cli.main(["--game", "0", "cmd"]) == 2
    assert cli.main(["--game", "-5", "cmd"]) == 2
    assert cli.main(["--game", "730"]) == 2
    assert capsys.readouterr().err

    called: dict = {}
    monkeypatch.setattr(gamewrap, "run_game_wrapper", lambda appid, argv: called.update(appid=appid, argv=argv) or 42)
    assert cli.main(["--game", "730", "game", "--flag"]) == 42
    assert called == {"appid": 730, "argv": ["game", "--flag"]}


def test_zram_command_uses_correct_distro_package_names(monkeypatch):
    from abrekoptimizer.core.gameopt import commands as gc

    cases = {
        "pacman": "zram-generator",
        "dnf": "zram-generator",
        "apt-get": "systemd-zram-generator",
        "zypper": "systemd-zram-generator",
    }
    for tool, expected in cases.items():
        monkeypatch.setattr(gc, "has", lambda name, _tool=tool: name == _tool)
        cmd = go.cmd_setup_zram()
        assert cmd.ops == [{"op": "zram_setup"}]
        assert expected in cmd[-1]


def test_gpu_detection_prefers_primary_vga_over_secondary_amd(monkeypatch):
    from abrekoptimizer.core.gameopt import detect as gpu_detect

    hybrid = (
        '00:02.0 "VGA compatible controller" "Intel Corporation" '
        '"Kaby Lake-S GT2 [HD Graphics 630]" -r04 -p00 "Hewlett-Packard Company" "Device 82f2"\n'
        '01:00.0 "Display controller" "Advanced Micro Devices, Inc. [AMD/ATI]" '
        '"Jet PRO [Radeon R5 M230 / R7 M260DX / Radeon 520/610 Mobile]" '
        '-rc3 -p00 "Hewlett-Packard Company" "Device 8495"\n'
    )
    monkeypatch.setattr(gpu_detect, "_run", lambda cmd: hybrid)
    assert gpu_detect._detect_gpu_uncached() == ("Intel", "Kaby Lake-S GT2 [HD Graphics 630]")

    # Sıra ters gelse bile VGA sınıfı önceliklidir.
    monkeypatch.setattr(gpu_detect, "_run", lambda cmd: "\n".join(reversed(hybrid.splitlines())))
    assert gpu_detect._detect_gpu_uncached()[0] == "Intel"

    # Yalnızca AMD ayrık GPU varsa doğru marka ve model adı döner.
    amd_only = hybrid.splitlines()[1]
    monkeypatch.setattr(gpu_detect, "_run", lambda cmd: amd_only)
    assert gpu_detect._detect_gpu_uncached() == (
        "AMD", "Jet PRO [Radeon R5 M230 / R7 M260DX / Radeon 520/610 Mobile]"
    )


def test_pkexec_path_ignores_untrusted_path_entries(monkeypatch, tmp_path):
    real = next((p for p in ("/usr/bin/pkexec", "/bin/pkexec", "/usr/local/bin/pkexec") if Path(p).exists()), None)
    if real is None:
        pytest.skip("sistemde pkexec yok")
    fake = tmp_path / "pkexec"
    fake.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
    fake.chmod(0o755)
    monkeypatch.setenv("PATH", f"{tmp_path}:{os.environ.get('PATH', '')}")
    found = privops.pkexec_path()
    assert found in ("/usr/bin/pkexec", "/bin/pkexec", "/usr/local/bin/pkexec")
    assert str(tmp_path) not in (found or "")
