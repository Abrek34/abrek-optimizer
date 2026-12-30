"""Ayrıcalıklı işlem modeli (Command) ve pkexec yardımcı istemcisi.

UI katmanı root gerektiren komutları doğrudan `sudo` ile çalıştırmaz. Bunun yerine
her komut, yanında yapılandırılmış bir *işlem listesi* (``ops``) taşır. Bu işlemler
``abrekoptimizer/privhelper.py`` (root sahipli, pkexec ile çalışan yardımcı) tarafından
beyaz liste üzerinden, shell kullanmadan uygulanır.

``Command`` bir ``list`` alt sınıfıdır: mevcut komut üreticileri ve testler argv
listesi beklemeye devam edebilir; ayrıca ``.ops`` alanına erişilir.
"""
from __future__ import annotations

import json
import os
import stat
import subprocess
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

HELPER_VERSION = 1
HELPER_MARKER = "__ABREK_RESULT__ "

# Kurulumun yazdığı root sahipli yardımcı konumları (install.sh / AUR PKGBUILD).
HELPER_CANDIDATES: tuple[str, ...] = (
    "/usr/local/lib/abrek-optimizer/privhelper.py",
    "/usr/lib/abrek-optimizer/privhelper.py",
    "/usr/libexec/abrek-optimizer/privhelper.py",
)


class Command(list):
    """argv listesi + isteğe bağlı ayrıcalıklı helper işlemleri."""

    def __init__(self, argv: list[str], ops: list[dict[str, Any]] | None = None):
        super().__init__(argv)
        self.ops: list[dict[str, Any]] = [dict(o) for o in (ops or [])]

    @property
    def has_ops(self) -> bool:
        return bool(self.ops)


def command_ops(cmd: Any) -> list[dict[str, Any]]:
    """Bir komuttan helper işlemlerini çıkarır (yoksa boş liste)."""
    ops = getattr(cmd, "ops", None)
    return [dict(o) for o in ops] if ops else []


def _is_trusted_helper(path: Path) -> bool:
    """Yardımcı root sahipli, düzenli dosya, çalıştırılabilir ve grup/dünya yazılamaz olmalı.

    Sembolik bağlantılar reddedilir; üst klasörler de root sahipli ve grup/dünya
    tarafından yazılamaz olmalıdır (aksi hâlde bağlantı/ikame saldırısı mümkün olur).
    """
    try:
        st = os.lstat(path)
    except OSError:
        return False
    if not stat.S_ISREG(st.st_mode):
        return False
    if st.st_uid != 0:
        return False
    if st.st_mode & 0o022:
        return False
    if not (st.st_mode & 0o111):
        return False
    try:
        parent = path.parent
    except (OSError, ValueError):
        return False
    for d in (parent, *parent.parents):
        try:
            dst = os.lstat(d)
        except OSError:
            return False
        if not stat.S_ISDIR(dst.st_mode):
            return False
        if dst.st_uid != 0 or dst.st_mode & 0o022:
            return False
    return True


def find_helper() -> Path | None:
    """Kurulu ve güvenilir ayrıcalıklı yardımcıyı bulur.

    ``ABREK_PRIVHELPER`` ortam değişkeni geliştirme/test amaçlı özel bir yol
    belirtmek için kullanılabilir; bu durumda sahiplik denetimi atlanır.
    """
    override = os.environ.get("ABREK_PRIVHELPER", "").strip()
    if override:
        p = Path(override)
        try:
            st = p.stat()
        except OSError:
            return None
        if stat.S_ISREG(st.st_mode) and st.st_mode & 0o111:
            return p
        return None
    for cand in HELPER_CANDIDATES:
        p = Path(cand)
        if _is_trusted_helper(p):
            return p
    return None


def pkexec_path() -> str | None:
    """pkexec ikili yolunu yalnızca güvenli, root sahipli standart konumlarda arar.

    ``PATH`` üzerinden arama yapılmaz; aksi hâlde kullanıcı PATH'ine konan sahte bir
    pkexec, kimlik doğrulama istemini taklit edebilirdi.
    """
    for cand in ("/usr/bin/pkexec", "/bin/pkexec", "/usr/local/bin/pkexec"):
        try:
            st = os.stat(cand)
        except OSError:
            continue
        if not stat.S_ISREG(st.st_mode) or st.st_uid != 0 or (st.st_mode & 0o022):
            continue
        if (st.st_mode & 0o111) and os.access(cand, os.X_OK):
            return cand
    return None


def build_request(ops: list[dict[str, Any]], *, stop_on_error: bool = True) -> str:
    """Helper'a stdin ile gönderilecek JSON isteğini üretir."""
    return json.dumps(
        {
            "version": HELPER_VERSION,
            "ops": ops,
            "stop_on_error": bool(stop_on_error),
        },
        ensure_ascii=False,
        separators=(",", ":"),
    )


def parse_result(output: str) -> dict[str, Any] | None:
    """Helper çıktısındaki son ``__ABREK_RESULT__`` JSON satırını ayrıştırır."""
    for line in reversed((output or "").splitlines()):
        if line.startswith(HELPER_MARKER):
            raw = line[len(HELPER_MARKER):].strip()
            try:
                data = json.loads(raw)
            except ValueError:
                return None
            return data if isinstance(data, dict) else None
    return None


@dataclass
class ExecResult:
    """Senkron helper çalıştırmasının sonucu."""

    ok: bool = False
    code: int = 1
    results: list[dict[str, Any]] = field(default_factory=list)
    output: str = ""
    error: str = ""

    @property
    def failed_at(self) -> int | None:
        """Başarısız ilk işlem indeksi (0 tabanlı); yoksa None."""
        for r in self.results:
            if not r.get("ok"):
                return int(r.get("index", 0))
        return None


def auth_error_message(code: int) -> str:
    """pkexec dönüş kodunu kullanıcıya gösterilecek mesaja çevirir."""
    if code == 126:
        return "Kimlik doğrulama iptal edildi."
    if code == 127:
        return "Yetkilendirme reddedildi veya yardımcı çalıştırılamadı."
    return f"Yardımcı beklenmeyen bir kodla çıktı: {code}"


def run_ops_sync(
    ops: list[dict[str, Any]], *, timeout: int = 1800, stop_on_error: bool = True,
) -> ExecResult:
    """İşlemleri pkexec + yardımcı ile senkron çalıştırır (CLI / oyun sarmalayıcı)."""
    if not ops:
        return ExecResult(ok=True, code=0)
    helper = find_helper()
    if helper is None:
        return ExecResult(
            code=127,
            error=(
                "Ayrıcalıklı yardımcı (privhelper) kurulu değil. "
                "Kurmak için: ./install.sh --system-only"
            ),
        )
    pkexec = pkexec_path()
    if not pkexec:
        return ExecResult(code=127, error="pkexec bulunamadı (polkit kurulu değil).")
    try:
        proc = subprocess.run(
            [pkexec, str(helper)],
            input=build_request(ops, stop_on_error=stop_on_error),
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )
    except subprocess.TimeoutExpired:
        return ExecResult(code=124, error="İşlem zaman aşımına uğradı.")
    except OSError as e:
        return ExecResult(code=127, error=f"Yardımcı başlatılamadı: {e}")
    output = (proc.stdout or "") + (proc.stderr or "")
    parsed = parse_result(output)
    results: list[dict[str, Any]] = []
    error = ""
    ok = proc.returncode == 0
    if parsed:
        results = list(parsed.get("results") or [])
        error = str(parsed.get("error") or "")
        ok = bool(parsed.get("ok")) and proc.returncode == 0
    if proc.returncode in (126, 127) and not parsed:
        error = auth_error_message(proc.returncode)
    elif not parsed and not error:
        error = error or f"Yardımcıdan geçerli sonuç alınamadı (kod {proc.returncode})."
    return ExecResult(ok=ok, code=proc.returncode, results=results, output=output, error=error)
