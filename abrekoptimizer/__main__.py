"""Abrek Optimizer giriş noktası."""
import sys

from PySide6.QtWidgets import QApplication, QMessageBox

from abrekoptimizer import __app_id__, i18n
from abrekoptimizer.core import applog
from abrekoptimizer.core.pkgmanager import PackageManager
from abrekoptimizer.ui import theme
from abrekoptimizer.ui.main_window import MainWindow


def main() -> int:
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


if __name__ == "__main__":
    raise SystemExit(main())
