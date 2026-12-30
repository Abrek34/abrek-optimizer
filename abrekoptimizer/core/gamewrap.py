"""Steam oyun sarmalayıcısı: ``abrek-optimizer --game <appid> %command%``.

Oyun başlamadan önce:
  1. Mevcut durumun otomatik snapshot'ı alınır (yerel, root gerekmez).
  2. Oyunun katalog tanımına göre oturum-güvenli tweak'ler ve (varsa) oyunla
     aynı adı taşıyan kayıtlı profil uygulanır. Ayrıcalıklı işlemler tek bir
     pkexec/privhelper çağrısında toplanır.
  3. Oyun çalıştırılır ve çıkış kodu beklenir.
  4. Çıkışta yalnızca dokunulan kategoriler snapshot'tan geri yüklenir.

Ayarların uygulanamaması veya geri yüklenememesi oyunu başlatmayı engellemez;
uyarı stderr'e ve uygulama loguna yazılır.
"""
from __future__ import annotations

import contextlib
import json
import signal
import subprocess
import sys
from collections.abc import Callable
from typing import Any

from abrekoptimizer.core import applog
from abrekoptimizer.core import gameopt as go
from abrekoptimizer.core import profiles as prof
from abrekoptimizer.core import snapshot as snap
from abrekoptimizer.core.games import library, tweaks
from abrekoptimizer.core.games.models import GameProfile
from abrekoptimizer.core.privops import command_ops, run_ops_sync

LogFn = Callable[[str], None]

# Oyun başlarken uygulanabilen ve oturum sonunda geri alınabilen tweak'ler.
# (tools/paket kurulumları, kalıcı servis kapatma veya yeniden oturum gerektiren
# tweak'ler burada yer almaz.)
SESSION_TWEAK_RESTORE: dict[str, set[str]] = {
    "max_map_count": {"max_map_count", "sysctl_conf"},
    "cpu_performance": {"governor"},
    "epp_performance": {"epp"},
    "bbr": {"tcp", "sysctl_conf"},
    "swappiness": {"swappiness", "sysctl_conf"},
    "thp_madvise": {"thp"},
    "scx_bpfland": {"scx"},
    "nvidia_max_perf": set(),  # oturumluk; yeniden başlatmada kendiliğinden sıfırlanır
    "amd_gpu_perf": {"amd_gpu"},
    "kwin_tearing": {"kwin"},
}


def _profile_if_matches(game: GameProfile | None, appid: int) -> prof.Profile | None:
    """Oyun adı/id/appid ile aynı adı taşıyan kayıtlı profili bulur."""
    keys = {str(appid).casefold()}
    if game is not None:
        keys.update({game.name.casefold(), game.id.casefold()})
    for name, p in prof.load_all().items():
        if name.casefold() in keys:
            return p
    return None


def _profile_categories(p: prof.Profile) -> set[str]:
    cats: set[str] = set()
    if p.governor:
        cats.add("governor")
    if p.epp:
        cats.add("epp")
    if p.power_profile:
        cats.add("power_profile")
    if p.swappiness is not None:
        cats.update({"swappiness", "sysctl_conf"})
    if p.thp:
        cats.add("thp")
    if p.amd_gpu_level:
        cats.add("amd_gpu")
    if p.x3d_mode:
        cats.add("x3d")
    if p.bbr:
        cats.update({"tcp", "sysctl_conf"})
    return cats


def _split_commands(commands: list[Any]) -> tuple[list[dict[str, Any]], list[list[str]], set[str]]:
    """Komutları (ayrıcalıklı ops, kullanıcı komutları, dokunulan kategoriler) olarak ayırır."""
    ops: list[dict[str, Any]] = []
    user_cmds: list[list[str]] = []
    seen_ops: set[str] = set()
    seen_user: set[tuple[str, ...]] = set()
    sysctl_persist = False
    for cmd in commands:
        cmd_ops = command_ops(cmd)
        if cmd_ops:
            for op in cmd_ops:
                key = json.dumps(op, sort_keys=True, ensure_ascii=False)
                if key in seen_ops:
                    continue
                seen_ops.add(key)
                ops.append(op)
                if op.get("op") == "sysctl" and op.get("persist"):
                    sysctl_persist = True
        else:
            t = tuple(str(c) for c in cmd)
            if not t or t in seen_user:
                continue
            seen_user.add(t)
            user_cmds.append(list(t))
    restore_cats: set[str] = set()
    for op in ops:
        name = op.get("op", "")
        if name == "governor":
            restore_cats.add("governor")
        elif name == "epp":
            restore_cats.add("epp")
        elif name == "thp":
            restore_cats.add("thp")
        elif name == "amd_gpu_level":
            restore_cats.add("amd_gpu")
        elif name == "x3d":
            restore_cats.add("x3d")
        elif name == "sysctl":
            if "vm.swappiness" in (op.get("values") or {}):
                restore_cats.add("swappiness")
            if "vm.max_map_count" in (op.get("values") or {}):
                restore_cats.add("max_map_count")
            if "net.ipv4.tcp_congestion_control" in (op.get("values") or {}):
                restore_cats.add("tcp")
        elif name in ("scx_set", "scx_stop"):
            restore_cats.add("scx")
        elif name == "service" and op.get("unit") == "scx_loader.service":
            # scx_loader servis değişikliği scx kategorisiyle geri alınır
            restore_cats.add("scx")
    if sysctl_persist:
        restore_cats.add("sysctl_conf")
    # KWin kullanıcı komutları
    for cmd in user_cmds:
        flat = " ".join(cmd)
        if "kwriteconfig" in flat or "qdbus" in flat:
            restore_cats.add("kwin")
        elif "powerprofilesctl" in flat:
            restore_cats.add("power_profile")
    return ops, user_cmds, restore_cats


def build_apply_commands(game: GameProfile | None, appid: int, st: go.Status) -> tuple[list[Any], set[str]]:
    """Oyun için uygulanacak komutları ve geri yüklenecek kategorileri döndürür."""
    cmds: list[Any] = []
    cats: set[str] = set()
    profile = _profile_if_matches(game, appid)
    if profile is not None:
        cmds.extend(c for _label, c in profile.commands_labeled())
        cats |= _profile_categories(profile)
    if game is not None:
        for tw in tweaks.tweaks_for_game(game, st):
            if tw.id not in SESSION_TWEAK_RESTORE:
                continue
            state = tw.state(st)
            if state not in (tweaks.STATE_NEEDED, tweaks.STATE_MANUAL):
                continue
            with contextlib.suppress(ValueError):
                tw_cmds = tw.commands(st)
                cmds.extend(tw_cmds)
                cats |= SESSION_TWEAK_RESTORE.get(tw.id, set())
    # Dedupe while preserving order
    unique: list[Any] = []
    seen: set[tuple[str, ...]] = set()
    for c in cmds:
        key = tuple(str(x) for x in c)
        if key in seen:
            continue
        seen.add(key)
        unique.append(c)
    ops, user_cmds, op_cats = _split_commands(unique)
    cats |= op_cats
    return unique, cats


def _apply_ops(ops: list[dict[str, Any]], label: str, log: LogFn) -> tuple[bool, bool]:
    """(tümü başarılı, en az bir işlem uygulandı) döner."""
    if not ops:
        return True, False
    res = run_ops_sync(ops, timeout=900)
    changed = res.ok or any(bool(r.get("ok")) for r in res.results if isinstance(r, dict))
    if not res.ok:
        detail = res.error or ""
        if not detail:
            failed = [r for r in res.results if not r.get("ok")]
            detail = str(failed[0].get("message", "")) if failed else f"kod {res.code}"
        log(f"uyarı: {label} uygulanamadı: {detail}")
        return False, changed
    return True, True


def _run_user_cmds(cmds: list[list[str]], label: str, log: LogFn) -> tuple[bool, bool]:
    """(tümü başarılı, en az bir komut başarıyla çalıştı) döner."""
    all_ok = True
    changed = False
    for cmd in cmds:
        try:
            r = subprocess.run(cmd, capture_output=True, text=True, timeout=60, check=False)
        except (OSError, subprocess.SubprocessError) as e:
            log(f"uyarı: {label} komutu çalıştırılamadı ({' '.join(cmd[:3])}): {e}")
            all_ok = False
            continue
        if r.returncode != 0:
            tail = ((r.stderr or "") + (r.stdout or "")).strip().splitlines()
            msg = tail[-1] if tail else f"kod {r.returncode}"
            log(f"uyarı: {label} komutu başarısız ({' '.join(cmd[:3])}): {msg}")
            all_ok = False
        else:
            changed = True
    return all_ok, changed


def _forward_signals(proc: subprocess.Popen[Any]) -> None:
    def _handler(signum, _frame):
        with contextlib.suppress(OSError):
            proc.send_signal(signum)

    for sig in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
        with contextlib.suppress(OSError, ValueError):
            signal.signal(sig, _handler)


def run_game_wrapper(
    appid: int,
    game_argv: list[str],
    *,
    log: LogFn | None = None,
    status: go.Status | None = None,
) -> int:
    """Wrapper akışı; oyunun çıkış kodunu döndürür."""
    def _default_log(msg: str) -> None:
        print(f"[abrek-optimizer] {msg}", file=sys.stderr, flush=True)
        with contextlib.suppress(Exception):
            applog.get("wrapper").info(msg)

    log = log or _default_log
    if not game_argv:
        log("hata: oyun komutu belirtilmedi (kullanım: abrek-optimizer --game <appid> %command%)")
        return 2
    appid = int(appid)
    game = library.by_appid(appid)
    if game is None:
        log(f"bilgi: Steam AppID {appid} katalogda yok; kayıtlı profil taranıyor.")

    try:
        st = status if status is not None else go.read_status()
    except Exception as e:  # noqa: BLE001
        log(f"uyarı: sistem durumu okunamadı: {e}")
        st = go.Status()

    cmds: list[Any] = []
    restore_cats: set[str] = set()
    ops: list[dict[str, Any]] = []
    user_cmds: list[list[str]] = []
    try:
        cmds, restore_cats = build_apply_commands(game, appid, st)
        ops, user_cmds, _ = _split_commands(cmds)
    except Exception as e:  # noqa: BLE001
        log(f"uyarı: oyun ayarları hazırlanamadı: {e}")
        cmds, restore_cats, ops, user_cmds = [], set(), [], []

    snapshot: snap.SystemSnapshot | None = None
    if cmds and restore_cats:
        try:
            snapshot = snap.capture_auto(
                f"Oyun sarmalayıcısı: {game.name if game else appid}"
            )
        except Exception as e:  # noqa: BLE001
            # Geri yükleme noktası olmadan oturum ayarı uygulama; oyunu yine başlat.
            log(f"uyarı: otomatik snapshot alınamadı: {e}; oyun ayarları uygulanmadan başlatılıyor")
            cmds, ops, user_cmds = [], [], []

    applied_changed = False
    if cmds:
        name = game.name if game else f"AppID {appid}"
        log(f"{name} için {len(ops)} ayrıcalıklı işlem, {len(user_cmds)} kullanıcı komutu uygulanıyor...")
        ok_user, changed_user = _run_user_cmds(user_cmds, "oyun ayarı", log)
        ok_ops, changed_ops = _apply_ops(ops, "oyun ayarı", log)
        applied_changed = changed_user or changed_ops
        if not (ok_user and ok_ops):
            log("uyarı: bazı oyun ayarları uygulanamadı; uygulananlar çıkışta geri alınacak")

    rc = 127
    proc: subprocess.Popen[Any] | None = None
    try:
        proc = subprocess.Popen(game_argv)
        _forward_signals(proc)
        rc = proc.wait()
    except FileNotFoundError:
        log(f"hata: oyun komutu bulunamadı: {game_argv[0]}")
        rc = 127
    except KeyboardInterrupt:
        if proc is not None:
            with contextlib.suppress(Exception):
                proc.terminate()
            with contextlib.suppress(Exception):
                rc = proc.wait(timeout=10)
        else:
            rc = 130
    except Exception as e:  # noqa: BLE001
        log(f"hata: oyun başlatılamadı: {e}")
        rc = 1

    if snapshot is not None:
        if applied_changed and restore_cats:
            try:
                restore_cmds = snap.restore_commands(snapshot, include=restore_cats)
                r_ops, r_user, _ = _split_commands(restore_cmds)
                log("oturum ayarları geri yükleniyor...")
                ok_user, _ = _run_user_cmds(r_user, "geri yükleme", log)
                ok_ops, _ = _apply_ops(r_ops, "geri yükleme", log)
                if ok_user and ok_ops:
                    snap.delete(snapshot.name)
                else:
                    log(f"uyarı: oturum ayarları tam geri yüklenemedi (snapshot korundu: {snapshot.name})")
            except Exception as e:  # noqa: BLE001
                log(f"uyarı: oturum ayarları geri yüklenemedi (snapshot korundu: {snapshot.name}): {e}")
        else:
            # Hiçbir değişiklik uygulanmadı veya geri alınacak kategori yok: boş snapshot bırakma.
            snap.delete(snapshot.name)
    return rc
