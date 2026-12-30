# AUR paketi (abrek-optimizer)

Bu klasör Arch/CachyOS için AUR `PKGBUILD` ve `.SRCINFO` dosyalarını içerir.

- Uygulama kodu `python -m build --wheel` ile derlenir ve `python-installer` ile pakete yerleştirilir.
- Ayrıcalıklı yardımcı `/usr/lib/abrek-optimizer/privhelper.py` konumuna root sahipli `0755` olarak kurulur;
  uygulama tarafından `pkexec` ile çağrılır.
- Masaüstü girdisi `abrekoptimizer.desktop`, ikon `hicolor/scalable/apps/abrek-optimizer.svg` olarak kurulur.
- Çalışma bağımlılıkları: `python`, `pyside6`, `python-psutil`.
- Oyun araçları ve `polkit` isteğe bağlı bağımlılıklardır (`optdepends`).

## Yerel doğrulama

```bash
cd packaging/aur
makepkg --printsrcinfo > .SRCINFO   # .SRCINFO'yu PKGBUILD ile eşitler
namcap PKGBUILD                     # varsa paket lint
makepkg -si                         # gerçek kurulum (yalnızca Arch/CachyOS üzerinde)
```

Sürüm etiketi yayınlandıktan sonra `sha256sums` alanını `updpkgsums` ile gerçek kaynak arşivi
özetiyle güncelleyin; AUR'a `PKGBUILD` ve `.SRCINFO` dosyalarını yükleyin.
