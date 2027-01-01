//! Bağımlılık eklemeden basit dosya açma/kaydetme penceresi.
//!
//! Egui `Window` içinde dizin gezinme, CSV filtresi ve üzerine yazma onayı
//! sağlar. Harici bir dosya seçici kütüphanesi kullanmaz; yalnızca `std::fs`
//! ile çalışır ve sistem ayarlarına dokunmaz.

use eframe::egui;
use std::fs;
use std::path::{Path, PathBuf};

use crate::i18n;
use crate::ui::theme;

const MAX_ENTRIES_PER_KIND: usize = 500;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    OpenCsv,
    SaveReport,
}

#[derive(Clone)]
struct Entry {
    name: String,
    path: PathBuf,
    is_dir: bool,
    size: u64,
}

/// Dosya penceresinin sonucu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogResult {
    /// Açma kipinde seçilen dosya.
    PickedFile(PathBuf),
    /// Kaydetme kipinde yazılan dosya.
    SavedFile(PathBuf),
    /// Kullanıcı pencereyi kapattı.
    Cancelled,
}

pub struct FileDialog {
    open: bool,
    mode: Mode,
    dir: PathBuf,
    entries: Vec<Entry>,
    dir_error: String,
    truncated: bool,
    path_input: String,
    filename: String,
    show_all: bool,
    overwrite: bool,
    error: String,
    content: String,
    last_dir: Option<PathBuf>,
}

impl Default for FileDialog {
    fn default() -> Self {
        Self {
            open: false,
            mode: Mode::OpenCsv,
            dir: PathBuf::new(),
            entries: Vec::new(),
            dir_error: String::new(),
            truncated: false,
            path_input: String::new(),
            filename: String::new(),
            show_all: false,
            overwrite: false,
            error: String::new(),
            content: String::new(),
            last_dir: None,
        }
    }
}

impl FileDialog {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// CSV dosyası seçme kipini açar. `start` bir dosya ise üst dizini, dizin
    /// ise kendisi başlangıç olur; yoksa son kullanılan dizin/ev dizini kullanılır.
    pub fn open_csv(&mut self, start: Option<&Path>) {
        self.mode = Mode::OpenCsv;
        self.dir = self.default_start(start);
        self.filename.clear();
        self.content.clear();
        self.show_all = false;
        self.overwrite = false;
        self.error.clear();
        self.open = true;
        self.reload();
    }

    /// Rapor dışa aktarma kipini açar; `content` kaydedilecek metindir.
    pub fn open_save(&mut self, default_name: &str, content: String) {
        self.mode = Mode::SaveReport;
        self.dir = self.default_start(None);
        self.filename = sanitize_filename(default_name);
        self.content = content;
        self.show_all = false;
        self.overwrite = false;
        self.error.clear();
        self.open = true;
        self.reload();
    }

    fn default_start(&self, start: Option<&Path>) -> PathBuf {
        if let Some(p) = start {
            if p.is_dir() {
                return normalize_dir(p.to_path_buf());
            }
            if let Some(parent) = p.parent() {
                if !parent.as_os_str().is_empty() && parent.is_dir() {
                    return normalize_dir(parent.to_path_buf());
                }
            }
        }
        if let Some(last) = &self.last_dir {
            if last.is_dir() {
                return last.clone();
            }
        }
        if let Some(home) = dirs::home_dir() {
            if home.is_dir() {
                return normalize_dir(home);
            }
        }
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"))
    }

    fn navigate(&mut self, dir: PathBuf) {
        if dir.is_dir() {
            self.dir = normalize_dir(dir);
            self.error.clear();
            self.reload();
        } else {
            self.error = format!(
                "{} {}",
                i18n::tr("Dizin bulunamadı:"),
                dir.to_string_lossy()
            );
        }
    }

    /// Açma kipinde dosya adı/yol alanını çözer: dosya seçer, dizine girer
    /// veya hatayı `self.error` alanına yazar.
    fn submit_open_input(&mut self) -> Option<PathBuf> {
        let target = resolve_open_path(
            &self.filename,
            &self.dir,
            self.show_all,
            dirs::home_dir().as_deref(),
        );
        match target {
            OpenTarget::Empty => None,
            OpenTarget::Dir(dir) => {
                self.filename.clear();
                self.navigate(dir);
                None
            }
            OpenTarget::File(path) => {
                self.error.clear();
                if let Some(parent) = path.parent() {
                    if parent.is_dir() {
                        self.last_dir = Some(normalize_dir(parent.to_path_buf()));
                    }
                }
                Some(path)
            }
            OpenTarget::NotCsv(path) => {
                self.error = format!(
                    "{}: {}",
                    i18n::tr(
                        "Bu dosya CSV değil (tüm dosyaları göstermek için kutuyu işaretleyin)."
                    ),
                    path.to_string_lossy()
                );
                None
            }
            OpenTarget::Missing(path) => {
                self.error = format!(
                    "{}: {}",
                    i18n::tr("Dosya bulunamadı"),
                    path.to_string_lossy()
                );
                None
            }
        }
    }

    fn reload(&mut self) {
        self.entries.clear();
        self.dir_error.clear();
        self.truncated = false;
        self.path_input = self.dir.to_string_lossy().to_string();
        if !self.dir.is_dir() {
            self.dir_error = format!(
                "{} {}",
                i18n::tr("Dizin okunamadı:"),
                self.dir.to_string_lossy()
            );
            return;
        }
        self.last_dir = Some(self.dir.clone());
        let rd = match fs::read_dir(&self.dir) {
            Ok(rd) => rd,
            Err(e) => {
                self.dir_error = format!("{}: {e}", i18n::tr("Dizin okunamadı"));
                return;
            }
        };
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') && !self.show_all {
                continue;
            }
            let path = entry.path();
            // Sembolik bağlantıları hedefe göre listele (kullanıcı ev dizinlerinde
            // yaygın); kırık bağlantılar sessizce atlanır.
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                dirs.push(Entry {
                    name,
                    path,
                    is_dir: true,
                    size: 0,
                });
            } else if meta.is_file() {
                if self.mode == Mode::OpenCsv && !self.show_all && !is_csv(&name) {
                    continue;
                }
                files.push(Entry {
                    name,
                    path,
                    is_dir: false,
                    size: meta.len(),
                });
            }
        }
        dirs.sort_by_key(|a| a.name.to_lowercase());
        files.sort_by_key(|a| a.name.to_lowercase());
        if dirs.len() > MAX_ENTRIES_PER_KIND {
            dirs.truncate(MAX_ENTRIES_PER_KIND);
            self.truncated = true;
        }
        if files.len() > MAX_ENTRIES_PER_KIND {
            files.truncate(MAX_ENTRIES_PER_KIND);
            self.truncated = true;
        }
        self.entries.extend(dirs);
        self.entries.extend(files);
    }

    /// Pencere açıksa çizer; sonuç yalnızca kullanıcı bir eylem yaptığında döner.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<DialogResult> {
        if !self.open {
            return None;
        }
        let mut open = self.open;
        let mut result: Option<DialogResult> = None;
        let mut cancel = false;
        let save_mode = self.mode == Mode::SaveReport;
        let title = if save_mode {
            "Raporu dışa aktar"
        } else {
            "MangoHud CSV dosyası seç"
        };

        egui::Window::new(i18n::tr(title))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(640.0)
            .show(ctx, |ui| {
                if save_mode {
                    ui.horizontal(|ui| {
                        ui.label(i18n::tr("Dosya adı:"));
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut self.filename).desired_width(380.0),
                            )
                            .changed()
                        {
                            self.overwrite = false;
                            self.error.clear();
                        }
                    });
                    ui.add_space(4.0);
                } else {
                    let mut submit = false;
                    ui.horizontal(|ui| {
                        ui.label(i18n::tr("Dosya adı veya yolu:"));
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.filename)
                                .desired_width(380.0)
                                .hint_text(i18n::tr("dosya.csv veya /tam/yol.csv")),
                        );
                        if resp.changed() {
                            self.error.clear();
                        }
                        let enter =
                            resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if enter
                            || ui
                                .add_enabled(
                                    !self.filename.trim().is_empty(),
                                    egui::Button::new(i18n::tr("Seç")),
                                )
                                .clicked()
                        {
                            submit = true;
                        }
                    });
                    if submit {
                        if let Some(path) = self.submit_open_input() {
                            result = Some(DialogResult::PickedFile(path));
                        }
                    }
                    ui.add_space(4.0);
                }

                let parent = self.dir.parent().map(Path::to_path_buf);
                let mut nav_target: Option<PathBuf> = None;
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(parent.is_some(), egui::Button::new(i18n::tr("Üst dizin")))
                        .clicked()
                    {
                        nav_target = parent.clone();
                    }
                    if ui.button(i18n::tr("Ev")).clicked() {
                        if let Some(home) = dirs::home_dir() {
                            nav_target = Some(home);
                        }
                    }
                    if ui.button(i18n::tr("Yenile")).clicked() {
                        self.reload();
                    }
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.path_input)
                            .desired_width(300.0)
                            .hint_text("/dizin/yolu"),
                    );
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button(i18n::tr("Git")).clicked() || enter {
                        nav_target = Some(PathBuf::from(self.path_input.trim()));
                    }
                });
                if let Some(target) = nav_target.take() {
                    self.navigate(target);
                }

                let filter_label = if save_mode {
                    "Gizli dosyaları göster"
                } else {
                    "Tüm dosyaları göster (CSV dışı dahil)"
                };
                if ui
                    .checkbox(&mut self.show_all, i18n::tr(filter_label))
                    .changed()
                {
                    self.reload();
                }
                if !self.dir_error.is_empty() {
                    theme::err(ui, &self.dir_error);
                }
                if !self.error.is_empty() {
                    theme::err(ui, &self.error);
                }

                ui.separator();
                let entries = self.entries.clone();
                let scroll = egui::ScrollArea::vertical()
                    .max_height(270.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        if entries.is_empty() && self.dir_error.is_empty() {
                            theme::muted(ui, &i18n::tr("Bu dizinde öğe yok."));
                        }
                        for e in &entries {
                            let label = if e.is_dir {
                                format!("{}/", e.name)
                            } else {
                                format!("{}  ({})", e.name, format_size(e.size))
                            };
                            if ui.selectable_label(false, label).clicked() {
                                if e.is_dir {
                                    nav_target = Some(e.path.clone());
                                } else if save_mode {
                                    self.filename = e.name.clone();
                                    self.overwrite = false;
                                    self.error.clear();
                                } else {
                                    result = Some(DialogResult::PickedFile(e.path.clone()));
                                }
                            }
                        }
                    });
                let _ = scroll;
                if self.truncated {
                    theme::muted(
                        ui,
                        &i18n::tr("Liste çok uzun; yalnızca ilk 500 dizin/dosya gösteriliyor."),
                    );
                }
                if let Some(target) = nav_target {
                    self.navigate(target);
                }

                ui.separator();
                if save_mode {
                    let name = self.filename.trim().to_string();
                    let valid_name = is_valid_filename(&name);
                    let target = if valid_name {
                        Some(self.dir.join(&name))
                    } else {
                        None
                    };
                    let exists = target.as_ref().is_some_and(|p| path_exists(p));
                    if let Some(t) = &target {
                        theme::muted(
                            ui,
                            &format!("{}: {}", i18n::tr("Hedef"), t.to_string_lossy()),
                        );
                    } else if !name.is_empty() {
                        theme::err(ui, &i18n::tr("Geçersiz dosya adı (yol ayırıcı içeremez)."));
                    }
                    if exists {
                        theme::warn(
                            ui,
                            &i18n::tr("Bu dosya zaten var; üzerine yazmak için onaylayın."),
                        );
                        ui.checkbox(&mut self.overwrite, i18n::tr("Üzerine yaz"));
                    }
                    ui.horizontal(|ui| {
                        let can_save = target.is_some() && (!exists || self.overwrite);
                        if ui
                            .add_enabled(can_save, egui::Button::new(i18n::tr("Kaydet")))
                            .clicked()
                        {
                            if let Some(path) = &target {
                                match write_export_file(path, &self.content, self.overwrite) {
                                    Ok(()) => {
                                        result = Some(DialogResult::SavedFile(path.clone()));
                                    }
                                    Err(e) => self.error = format!("✗ {e}"),
                                }
                            }
                        }
                        if ui.button(i18n::tr("İptal")).clicked() {
                            cancel = true;
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        theme::muted(
                            ui,
                            &i18n::tr("Bir dosyaya tıklayın veya yukarıya ad/yol yazın."),
                        );
                        if ui.button(i18n::tr("İptal")).clicked() {
                            cancel = true;
                        }
                    });
                }
            });

        if let Some(res) = result {
            self.open = false;
            self.content.clear();
            return Some(res);
        }
        if cancel || !open {
            self.open = false;
            self.content.clear();
            return Some(DialogResult::Cancelled);
        }
        None
    }
}

fn normalize_dir(dir: PathBuf) -> PathBuf {
    fs::canonicalize(&dir).unwrap_or(dir)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum OpenTarget {
    Empty,
    Dir(PathBuf),
    File(PathBuf),
    NotCsv(PathBuf),
    Missing(PathBuf),
}

fn expand_tilde(raw: &str, home: Option<&Path>) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        return home
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("~"));
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        if let Some(home) = home {
            return home.join(rest);
        }
    }
    PathBuf::from(trimmed)
}

/// Açma kipinde yazılan ad/yolu çözer. Göreli yollar geçerli dizine göre
/// yorumlanır; `~/` ev dizinine genişletilir; dizin yazılırsa gezinilir.
fn resolve_open_path(raw: &str, dir: &Path, show_all: bool, home: Option<&Path>) -> OpenTarget {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return OpenTarget::Empty;
    }
    let expanded = expand_tilde(trimmed, home);
    let candidate = if expanded.is_absolute() {
        expanded
    } else {
        dir.join(expanded)
    };
    match fs::metadata(&candidate) {
        Ok(meta) if meta.is_dir() => OpenTarget::Dir(normalize_dir(candidate)),
        Ok(meta) if meta.is_file() => {
            let path = fs::canonicalize(&candidate).unwrap_or(candidate);
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            if !show_all && !is_csv(name) {
                OpenTarget::NotCsv(path)
            } else {
                OpenTarget::File(path)
            }
        }
        _ => OpenTarget::Missing(candidate),
    }
}

fn is_csv(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("csv"))
}

fn is_valid_filename(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
}

fn sanitize_filename(name: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("rapor.txt")
        .trim();
    if is_valid_filename(base) {
        base.to_string()
    } else {
        "rapor.txt".to_string()
    }
}

fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn path_exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// `content` metnini `path` dosyasına atomik olarak yazar. Var olan dosyanın
/// üzerine ancak `overwrite` true ise yazılır. Metin sonu satır sonuyla biter.
pub fn write_export_file(path: &Path, content: &str, overwrite: bool) -> Result<(), String> {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return Err(i18n::tr("Geçersiz hedef dosya adı."));
    };
    if !is_valid_filename(name) {
        return Err(i18n::tr("Geçersiz hedef dosya adı."));
    }
    if path_exists(path) {
        if !overwrite {
            return Err(i18n::tr(
                "Hedef dosya zaten var; üzerine yazmak için onaylayın.",
            ));
        }
        if fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) {
            return Err(i18n::tr("Hedef bir dizin; dosya adı seçin."));
        }
    }
    let parent = path
        .parent()
        .filter(|p| p.is_dir())
        .ok_or_else(|| i18n::tr("Hedef dizin bulunamadı."))?;
    let tmp = parent.join(format!(
        ".{name}.abrek-tmp-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let mut data = content.to_string();
    if !data.ends_with('\n') {
        data.push('\n');
    }
    if let Err(e) = fs::write(&tmp, data) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("{}: {e}", i18n::tr("Dosya yazılamadı")));
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("{}: {e}", i18n::tr("Dosya kaydedilemedi")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "abrek-file-dialog-{}-{}-{}",
            std::process::id(),
            label,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn write_export_file_is_atomic_and_protects_overwrite() {
        let dir = temp_dir("write");
        let target = dir.join("rapor.txt");
        write_export_file(&target, "merhaba", false).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "merhaba\n");
        let err = write_export_file(&target, "yeni", false).unwrap_err();
        assert!(err.contains("zaten var"), "hata: {err}");
        write_export_file(&target, "yeni", true).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "yeni\n");
        assert!(write_export_file(&dir.join("alt/yok.txt"), "x", false).is_err());
        assert!(write_export_file(&dir, "x", true).is_err());
        std::os::unix::fs::symlink(dir.join("yok.txt"), dir.join("kirik.txt")).unwrap();
        assert!(write_export_file(&dir.join("kirik.txt"), "x", false).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn csv_open_lists_dirs_first_and_filters_files() {
        let dir = temp_dir("list");
        fs::create_dir(dir.join("alt")).unwrap();
        fs::write(dir.join("a.csv"), "x").unwrap();
        fs::write(dir.join("b.txt"), "x").unwrap();
        fs::write(dir.join(".gizli.csv"), "x").unwrap();
        std::os::unix::fs::symlink(dir.join("a.csv"), dir.join("bag.csv")).unwrap();
        std::os::unix::fs::symlink(dir.join("yok.csv"), dir.join("kirik.csv")).unwrap();
        let mut dlg = FileDialog::default();
        dlg.open_csv(Some(&dir));
        assert!(dlg.is_open());
        let names: Vec<&str> = dlg.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["alt", "a.csv", "bag.csv"]);
        assert!(dlg.entries[0].is_dir);
        dlg.show_all = true;
        dlg.reload();
        let names: Vec<&str> = dlg.entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"b.txt"));
        assert!(names.contains(&".gizli.csv"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_mode_sanitizes_filename_and_validates() {
        let mut dlg = FileDialog::default();
        dlg.open_save("../kaçış/rapor.json", "{}".to_string());
        assert_eq!(dlg.filename, "rapor.json");
        assert_eq!(sanitize_filename(".."), "rapor.txt");
        assert!(is_valid_filename("rapor-1.txt"));
        assert!(!is_valid_filename("a/b"));
        assert!(write_export_file(Path::new("/"), "x", true).is_err());
    }

    #[test]
    fn open_input_resolves_names_paths_and_tilde() {
        let dir = temp_dir("open-input");
        let sub = dir.join("alt");
        let home = dir.join("ev");
        fs::create_dir_all(&sub).unwrap();
        fs::create_dir_all(&home).unwrap();
        let csv = sub.join("log.csv");
        fs::write(&csv, "fps\n1\n").unwrap();
        let txt = dir.join("not.txt");
        fs::write(&txt, "x").unwrap();
        let canonical_csv = fs::canonicalize(&csv).unwrap();
        let canonical_sub = fs::canonicalize(&sub).unwrap();

        assert_eq!(
            resolve_open_path("  ", &dir, false, Some(&home)),
            OpenTarget::Empty
        );
        let canonical_txt = fs::canonicalize(&txt).unwrap();
        assert_eq!(
            resolve_open_path("not.txt", &dir, false, Some(&home)),
            OpenTarget::NotCsv(canonical_txt.clone())
        );
        assert_eq!(
            resolve_open_path("not.txt", &dir, true, Some(&home)),
            OpenTarget::File(canonical_txt)
        );
        assert_eq!(
            resolve_open_path("alt/log.csv", &dir, false, Some(&home)),
            OpenTarget::File(canonical_csv.clone())
        );
        assert_eq!(
            resolve_open_path(&csv.to_string_lossy(), &dir, false, Some(&home)),
            OpenTarget::File(canonical_csv.clone())
        );
        assert_eq!(
            resolve_open_path("alt", &dir, false, Some(&home)),
            OpenTarget::Dir(canonical_sub.clone())
        );
        assert_eq!(
            resolve_open_path("yok.csv", &dir, false, Some(&home)),
            OpenTarget::Missing(dir.join("yok.csv"))
        );
        fs::write(home.join("ev.csv"), "x").unwrap();
        assert_eq!(
            resolve_open_path("~/ev.csv", &dir, false, Some(&home)),
            OpenTarget::File(fs::canonicalize(home.join("ev.csv")).unwrap())
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_input_selects_and_navigates_without_touching_ui() {
        let dir = temp_dir("open-submit");
        let sub = dir.join("alt");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("log.csv"), "x").unwrap();
        let mut dlg = FileDialog::default();
        dlg.open_csv(Some(&dir));
        assert_eq!(dlg.filename, "");
        // Dizin yazılınca gezinir.
        dlg.filename = "alt".to_string();
        assert_eq!(dlg.submit_open_input(), None);
        assert_eq!(dlg.dir, fs::canonicalize(&sub).unwrap());
        assert_eq!(dlg.filename, "");
        assert!(dlg.error.is_empty());
        // Dosya adı yazılınca seçilir.
        dlg.filename = "log.csv".to_string();
        let picked = dlg.submit_open_input().expect("dosya seçilmeli");
        assert_eq!(picked, fs::canonicalize(sub.join("log.csv")).unwrap());
        // Eksik dosya hata verir, seçmez.
        dlg.filename = "yok.csv".to_string();
        assert_eq!(dlg.submit_open_input(), None);
        assert!(dlg.error.contains("bulunamadı"), "hata: {}", dlg.error);
        // CSV dışı dosya show_all kapalıyken reddedilir.
        fs::write(sub.join("not.txt"), "x").unwrap();
        dlg.filename = "not.txt".to_string();
        assert_eq!(dlg.submit_open_input(), None);
        assert!(dlg.error.contains("CSV"), "hata: {}", dlg.error);
        dlg.show_all = true;
        assert_eq!(
            dlg.submit_open_input(),
            Some(fs::canonicalize(sub.join("not.txt")).unwrap())
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
