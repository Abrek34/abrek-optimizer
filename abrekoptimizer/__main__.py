"""Abrek Optimizer giriş noktası (GUI + CLI modları)."""
from __future__ import annotations

import sys

from abrekoptimizer import __app_name__, __version__


def _run_gui() -> int:
    from PySide6.QtWidgets import QApplication, QMessageBox

    from abrekoptimizer import __app_id__, i18n
    from abrekoptimizer.core import applog
    from abrekoptimizer.core.pkgmanager import PackageManager
    from abrekoptimizer.ui import theme
    from abrekoptimizer.ui.main_window import MainWindow

    applog.configure()
    i18n.load()
    app = QApplication(sys.argv)
    app.setApplicationName(__app_id__)
    app.setDesktopFileName(__app_id__)
    app.setApplicationDisplayName(i18n.tr("Abrek Optimizer — Sistem ve Oyun Performansı"))
    theme.apply_theme(app)
    app.setWindowIcon(theme.app_icon())
    # QApplication oluşturulduktan SONRA QMessageBox çağrılabilir.
    try:
        pkgmgr = PackageManager.detect()
    except RuntimeError as e:
        QMessageBox.critical(None, "Abrek", str(e))
        return 1
    win = MainWindow(pkgmgr)
    win.show()
    return app.exec()


def _run_cli_doctor(json_mode: bool) -> int:
    from abrekoptimizer.core import doctor

    report = doctor.run_doctor()
    if json_mode:
        print(report.to_json())
    else:
        print(report.format_text())
    return doctor.doctor_exit_code(report)


def _run_cli_check_update() -> int:
    from abrekoptimizer.core import update

    try:
        newer, latest = update.check_for_update()
    except update.UpdateCheckError as e:
        print(f"Güncelleme denetlenemedi: {e}")
        return 1
    if newer is not None:
        print(f"Yeni sürüm mevcut: {newer.tag} (mevcut: v{__version__})")
        if newer.name:
            print(f"Başlık: {newer.name}")
        print(f"İndirme sayfası: {newer.url}")
    else:
        print(f"Güncel sürümü kullanıyorsunuz: v{__version__} (en son: {latest.tag})")
    return 0


def _run_game_wrapper(args: list[str]) -> int:
    idx = args.index("--game")
    rest = args[idx + 1:]
    if not rest:
        print("Kullanım: abrek-optimizer --game <steam_appid> <oyun komutu...>", file=sys.stderr)
        return 2
    try:
        appid = int(rest[0])
    except ValueError:
        print(f"Geçersiz Steam AppID: {rest[0]!r}", file=sys.stderr)
        return 2
    if appid <= 0:
        print(f"Geçersiz Steam AppID: {appid}", file=sys.stderr)
        return 2
    game_argv = rest[1:]
    if not game_argv:
        print("Oyun komutu eksik. Örnek: abrek-optimizer --game 730 %command%", file=sys.stderr)
        return 2
    # Oyun komutundaki argümanlar CLI bayrağı sanılmasın diye burada ayrıştırma biter.
    from abrekoptimizer.core import applog, gamewrap

    applog.configure()
    return gamewrap.run_game_wrapper(appid, game_argv)


def main(argv: list[str] | None = None) -> int:
    args = list(sys.argv[1:] if argv is None else argv)
    if "--game" in args:
        return _run_game_wrapper(args)
    if "--version" in args or "-V" in args:
        print(f"{__app_name__} v{__version__}")
        return 0
    if "--doctor" in args:
        return _run_cli_doctor("--json" in args)
    if "--check-update" in args:
        return _run_cli_check_update()
    if "--help" in args or "-h" in args:
        print(
            f"{__app_name__} v{__version__}\n\n"
            "Kullanım:\n"
            "  abrek-optimizer                         Grafik arayüzü başlat\n"
            "  abrek-optimizer --doctor [--json]       Sistem sağlık denetimi\n"
            "  abrek-optimizer --version               Sürüm bilgisi\n"
            "  abrek-optimizer --check-update          GitHub Releases güncelleme denetimi\n"
            "  abrek-optimizer --game <appid> <komut>  Steam oyun sarmalayıcısı\n"
        )
        return 0
    return _run_gui()


if __name__ == "__main__":
    raise SystemExit(main())
