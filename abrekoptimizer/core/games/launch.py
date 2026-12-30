"""Steam başlatma seçenekleri oluşturucu ve doğrulayıcı.

Steam sözdizimi::

    [ORTAM=DEGER ...] [sarmalayıcılar ...] %command% [oyun argümanları ...]

* ``%command%`` yalnızca bir kez kullanılır ve oyun komutunun yerine geçer.
* Ortam değişkenleri sarmalayıcılardan önce, oyun argümanları ``%command%``
  sonrasında yazılır.
* ``gamescope`` kullanıldığında kendi argümanları ve ``--`` ayırıcısı
  ``%command%`` öncesine girer; MangoHud bu durumda ``--mangoapp`` ile
  gamescope'un içine verilir.
"""
from __future__ import annotations

import re
import shlex
from collections.abc import Iterable

from .models import LaunchConfig

# Harf büyük/küçük duyarsız: NVIDIA'nın __GL_13ebad gibi değişkenleri küçük harf içerir.
ENV_KEY_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")

# Kanonik sarmalayıcı sırası (dıştan içe doğru)
WRAPPER_ORDER: tuple[str, ...] = (
    "prime-run",
    "game-performance",
    "gamemoderun",
    "mangohud",
    "gamescope",
)
KNOWN_WRAPPERS = frozenset(WRAPPER_ORDER)
_FORBIDDEN = ("\n", "\r", "\x00")


_SAFE_VALUE_RE = re.compile(r"^[A-Za-z0-9_@%+=:,./-]+$")


def _quote_value(value: str) -> str:
    """Steam launch options içinde boşluk/özel karakter içeren değeri tırnaklar."""
    if value == "":
        return '""'
    if _SAFE_VALUE_RE.fullmatch(value):
        return value
    # Çift tırnak içinde de anlam taşıyan $, `, \, " kaçırılır; ; | & vb. tırnak içinde korunur.
    escaped = (
        value.replace("\\", "\\\\")
        .replace('"', '\\"')
        .replace("$", "\\$")
        .replace("`", "\\`")
    )
    return f'"{escaped}"'


def _check_env(key: str, value: str) -> None:
    if not ENV_KEY_RE.fullmatch(key):
        raise ValueError(f"geçersiz ortam değişkeni adı: {key!r}")
    if any(ch in value for ch in _FORBIDDEN):
        raise ValueError(f"geçersiz ortam değişkeni değeri: {value!r}")


def build_launch_options(cfg: LaunchConfig, *, appid: int | None = None) -> str:
    """LaunchConfig'i Steam launch options metnine çevirir.

    ``cfg.abrek_wrap`` açıksa sarmalayıcıların en dışına ``abrek-optimizer --game
    <appid>`` eklenir (oyun açılırken profil/tweak uygulanır, çıkışta geri alınır).
    """
    wrapper_parts: list[str] = []
    if cfg.abrek_wrap:
        if appid is None or int(appid) <= 0:
            raise ValueError("Abrek sarmalayıcısı için pozitif Steam AppID gerekli")
        wrapper_parts.extend(["abrek-optimizer", "--game", str(int(appid))])
    env_parts: list[str] = []
    for key, value in cfg.env:
        _check_env(key, value)
        env_parts.append(f"{key}={_quote_value(value)}")

    wrappers = set(cfg.wrappers)
    unknown = wrappers - KNOWN_WRAPPERS
    if unknown:
        raise ValueError(f"bilinmeyen sarmalayıcı: {', '.join(sorted(unknown))}")

    for w in WRAPPER_ORDER:
        if w not in wrappers:
            continue
        if w == "gamescope":
            wrapper_parts.append("gamescope")
            for arg in cfg.gamescope_args:
                if any(ch in arg for ch in _FORBIDDEN):
                    raise ValueError("gamescope argümanı satır sonu içeremez")
                if arg:
                    wrapper_parts.append(_quote_value(arg))
            if "mangohud" in wrappers:
                wrapper_parts.append("--mangoapp")
                wrappers.discard("mangohud")
            wrapper_parts.append("--")
        elif w == "mangohud" and "gamescope" in wrappers:
            # gamescope'a --mangoapp olarak eklendi
            continue
        else:
            wrapper_parts.append(w)

    arg_parts: list[str] = []
    for arg in cfg.game_args:
        if any(ch in arg for ch in _FORBIDDEN):
            raise ValueError("oyun argümanı satır sonu içeremez")
        if arg == "":
            continue
        arg_parts.append(_quote_value(arg))

    parts = [*env_parts, *wrapper_parts, "%command%", *arg_parts]
    return " ".join(parts)


# Gelişmiş kabuk boru hatları (ör. Elden Ring çevrimdışı reçetesi) bu karakterleri kullanır.
_SHELL_OPS = ("|", "&&", "||", ";", "$(", "`", ">", "<")


def validate_launch(text: str) -> list[str]:
    """Kullanıcı tarafından yazılmış/yapıştırılmış launch options'ı denetler.

    Boş liste = geçerli. Hata mesajları Türkçe kaynak metinlerdir (i18n çevirir).
    """
    issues: list[str] = []
    s = (text or "").strip()
    if not s:
        return ["Başlatma seçenekleri boş."]
    if any(ch in s for ch in _FORBIDDEN):
        issues.append("Satır sonu karakteri içeremez.")

    count = s.count("%command%")
    if count == 0:
        issues.append("%command% eksik — Steam oyunu başlatamaz.")
        return issues
    if count > 1:
        issues.append("%command% yalnızca bir kez kullanılmalı.")

    try:
        tokens = shlex.split(s)
    except ValueError:
        issues.append("Tırnaklar dengesiz veya kaçış hatalı.")
        return issues

    # Kabuk boru hattı içeren gelişmiş reçetelerde (echo "%command%" | sed ... | sh)
    # önek tek tek ortam/sarmalayıcı olarak çözümlenemez; yalnızca temel denetimler geçerli.
    if any(op in s for op in _SHELL_OPS):
        return issues

    # %command% işaretine kadarki belirteçler ortam değişkeni veya bilinen sarmalayıcı olmalı.
    prefix_tokens: list[str] = []
    for tok in tokens:
        if "%command%" in tok:
            break
        prefix_tokens.append(tok)

    i = 0
    while i < len(prefix_tokens):
        tok = prefix_tokens[i]
        if "=" in tok and ENV_KEY_RE.fullmatch(tok.split("=", 1)[0]):
            i += 1
            continue
        if tok == "abrek-optimizer":
            if (
                i + 2 >= len(prefix_tokens)
                or prefix_tokens[i + 1] != "--game"
                or not prefix_tokens[i + 2].isdigit()
                or int(prefix_tokens[i + 2]) <= 0
            ):
                issues.append("abrek-optimizer sarmalayıcısı 'abrek-optimizer --game <appid>' biçiminde olmalı.")
                break
            i += 3
            continue
        if tok in KNOWN_WRAPPERS:
            if tok == "gamescope":
                # '--' ayırıcısına kadar gamescope argümanları serbesttir
                while i < len(prefix_tokens) and prefix_tokens[i] != "--":
                    i += 1
                if i < len(prefix_tokens):
                    i += 1  # '--' sonrası %command% gelmeli
                continue
            i += 1
            continue
        issues.append(
            "%command% öncesinde tanınmayan öğe: "
            f"{tok!r} — ortam değişkeni (KEY=VALUE) veya bilinen sarmalayıcı olmalı "
            f"({', '.join(WRAPPER_ORDER)})."
        )
        break
    return issues


def normalize_wrappers(wrappers: Iterable[str]) -> tuple[str, ...]:
    """Sarmalayıcıları kanonik sıraya dizer (bilinmeyenleri atar)."""
    chosen = set(wrappers)
    return tuple(w for w in WRAPPER_ORDER if w in chosen)
