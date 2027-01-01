//! MangoHud CSV log analizi ve önce/sonra FPS karşılaştırması.
//!
//! MangoHud'un `--log` / `log_interval` çıktısı tipik olarak şu sütunları içerir:
//!
//! ```text
//! fps,frametime,cpu_load,gpu_load,gpu_core_clock,gpu_mem_clock,gpu_vram_used,gpu_power,ram_used,elapsed
//! ```
//!
//! Sütun sırası ve ek sütunlar sürüme göre değişebilir; başlık satırındaki
//! `fps` sütunu (ve varsa `frametime`) esas alınır. Ayırıcı virgül, noktalı
//! virgül veya sekme olabilir.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::core::paths;

/// MangoHud log dosyası okunamadı / biçim tanınmadı.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FpsLogError(pub String);

impl std::fmt::Display for FpsLogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for FpsLogError {}

fn err<T>(msg: impl Into<String>) -> Result<T, FpsLogError> {
    Err(FpsLogError(msg.into()))
}

/// Tek bir MangoHud logundan çıkarılan özet istatistikler.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FpsStats {
    pub source: String,
    pub samples: usize,
    pub duration_s: f64,
    pub avg_fps: f64,
    pub min_fps: f64,
    pub max_fps: f64,
    pub low_1_fps: f64,
    pub avg_frametime_ms: f64,
    pub gpu_load: Option<f64>,
    pub cpu_load: Option<f64>,
    pub mtime: f64,
}

impl FpsStats {
    pub fn has_data(&self) -> bool {
        self.samples > 0
    }
}

/// İki log arasındaki karşılaştırma.
#[derive(Debug, Clone)]
pub struct FpsComparison {
    pub before: FpsStats,
    pub after: FpsStats,
}

fn pct(before: f64, after: f64) -> f64 {
    if before <= 0.0 {
        0.0
    } else {
        (after - before) / before * 100.0
    }
}

impl FpsComparison {
    pub fn avg_delta(&self) -> f64 {
        self.after.avg_fps - self.before.avg_fps
    }
    pub fn avg_pct(&self) -> f64 {
        pct(self.before.avg_fps, self.after.avg_fps)
    }
    pub fn low_delta(&self) -> f64 {
        self.after.low_1_fps - self.before.low_1_fps
    }
    pub fn low_pct(&self) -> f64 {
        pct(self.before.low_1_fps, self.after.low_1_fps)
    }
    pub fn min_delta(&self) -> f64 {
        self.after.min_fps - self.before.min_fps
    }
    pub fn min_pct(&self) -> f64 {
        pct(self.before.min_fps, self.after.min_fps)
    }

    /// Kısa, sezgisel Türkçe sonuç değerlendirmesi.
    ///
    /// Bu etiket tek bir önce/sonra çiftine ve sabit eşiklere dayanır; istatistiksel
    /// kanıt değildir. Ayrıntılı kıyaslama için `oyunmodu kiyasla` kullanılmalıdır.
    pub fn verdict(&self) -> &'static str {
        let avg = self.avg_pct();
        let low = self.low_pct();
        if avg >= 3.0 && low >= 3.0 {
            "sezgisel: olası kazanç (tek çift; doğrulanmadı)"
        } else if avg >= 1.0 || low >= 3.0 {
            "sezgisel: küçük olası kazanç (doğrulanmadı)"
        } else if avg <= -3.0 || low <= -3.0 {
            "sezgisel: olası gerileme (doğrulanmadı)"
        } else {
            "sezgisel: fark ayırt edilemiyor (gürültü olabilir)"
        }
    }
}

// ---------------------------------------------------------------------------
// Ayrıştırma
// ---------------------------------------------------------------------------

fn parse_float(text: &str, decimal_comma: bool) -> Option<f64> {
    let mut s = text.trim().trim_matches('"').to_string();
    if s.is_empty() {
        return None;
    }
    if decimal_comma && s.contains(',') && !s.contains('.') {
        s = s.replace(',', ".");
    }
    let val: f64 = s.trim().parse().ok()?;
    if val.is_finite() {
        Some(val)
    } else {
        None
    }
}

fn detect_delimiter(header: &str) -> char {
    if header.contains(';') && header.matches(';').count() >= header.matches(',').count() {
        return ';';
    }
    if header.contains('\t') && header.matches('\t').count() > header.matches(',').count() {
        return '\t';
    }
    ','
}

/// Tek satırlık CSV alanlarını (tırnaklı alanlar ve `""` kaçışı dahil) ayırır.
fn parse_csv_line(line: &str, delim: char) -> Vec<String> {
    let mut cells: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    current.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                current.push(c);
            }
        } else if c == '"' && current.trim().is_empty() {
            // Alan başındaki tırnak: tırnaklı alan başlat
            current.clear();
            in_quotes = true;
        } else if c == delim {
            cells.push(std::mem::take(&mut current));
        } else {
            current.push(c);
        }
    }
    cells.push(current);
    cells
}

fn find_header(rows: &[&str]) -> Result<(usize, Vec<String>, char), FpsLogError> {
    for (idx, line) in rows.iter().take(20).enumerate() {
        if !line.to_lowercase().contains("fps") {
            continue;
        }
        let delim = detect_delimiter(line);
        let cells: Vec<String> = parse_csv_line(line, delim)
            .iter()
            .map(|c| c.trim().trim_matches('"').to_lowercase())
            .collect();
        if cells.iter().any(|c| c == "fps") {
            return Ok((idx, cells, delim));
        }
    }
    err("MangoHud CSV başlık satırı bulunamadı (fps sütunu yok).")
}

/// MangoHud CSV içeriğini ayrıştırıp özet istatistik döndürür.
pub fn parse_text(text: &str, source: &str) -> Result<FpsStats, FpsLogError> {
    if text.trim().is_empty() {
        return err("Log içeriği boş.");
    }
    // BOM ve CRLF temizliği
    let cleaned = text
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let lines: Vec<&str> = cleaned
        .split('\n')
        .filter(|ln| !ln.trim().is_empty())
        .collect();
    if lines.is_empty() {
        return err("Log içeriği boş.");
    }
    let (header_idx, header, delim) = find_header(&lines)?;
    let col_index = |name: &str| header.iter().position(|h| h == name);
    let fps_i = col_index("fps").ok_or_else(|| {
        FpsLogError("MangoHud CSV başlık satırı bulunamadı (fps sütunu yok).".to_string())
    })?;
    let ft_i = col_index("frametime");
    let elapsed_i = col_index("elapsed");
    let gpu_i = col_index("gpu_load");
    let cpu_i = col_index("cpu_load");
    let decimal_comma = delim != ',';

    let mut fps_vals: Vec<f64> = Vec::new();
    let mut ft_vals: Vec<f64> = Vec::new();
    let mut gpu_vals: Vec<f64> = Vec::new();
    let mut cpu_vals: Vec<f64> = Vec::new();
    let mut elapsed_vals: Vec<f64> = Vec::new();

    for line in &lines[header_idx + 1..] {
        let row = parse_csv_line(line, delim);
        if row.is_empty() || row.len() <= fps_i {
            continue;
        }
        let Some(fps) = parse_float(&row[fps_i], decimal_comma) else {
            continue;
        };
        if fps <= 0.0 {
            continue;
        }
        fps_vals.push(fps);
        if let Some(i) = ft_i {
            if i < row.len() {
                if let Some(ft) = parse_float(&row[i], decimal_comma) {
                    if ft > 0.0 {
                        ft_vals.push(ft);
                    }
                }
            }
        }
        if let Some(i) = gpu_i {
            if i < row.len() {
                if let Some(v) = parse_float(&row[i], decimal_comma) {
                    if v >= 0.0 {
                        gpu_vals.push(v);
                    }
                }
            }
        }
        if let Some(i) = cpu_i {
            if i < row.len() {
                if let Some(v) = parse_float(&row[i], decimal_comma) {
                    if v >= 0.0 {
                        cpu_vals.push(v);
                    }
                }
            }
        }
        if let Some(i) = elapsed_i {
            if i < row.len() {
                if let Some(v) = parse_float(&row[i], decimal_comma) {
                    elapsed_vals.push(v);
                }
            }
        }
    }

    if fps_vals.is_empty() {
        return err("Logda geçerli fps örneği bulunamadı.");
    }

    let n = fps_vals.len();
    let avg_fps = fps_vals.iter().sum::<f64>() / n as f64;
    let min_fps = fps_vals.iter().copied().fold(f64::INFINITY, f64::min);
    let max_fps = fps_vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);

    // 1% low: frametime varsa en yavaş %1 karelerin ortalama süresinden hesapla;
    // yoksa en düşük %1 fps örneğinin ortalaması.
    let k = n.div_ceil(100).max(1); // ceil(n * 0.01)
    let (low_1, avg_ft_all, duration);
    if !ft_vals.is_empty() && ft_vals.len() == n {
        let mut sorted_ft = ft_vals.clone();
        sorted_ft.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
        let slowest = &sorted_ft[..k.min(sorted_ft.len())];
        let avg_ft = slowest.iter().sum::<f64>() / slowest.len() as f64;
        low_1 = if avg_ft > 0.0 {
            1000.0 / avg_ft
        } else {
            min_fps
        };
        avg_ft_all = ft_vals.iter().sum::<f64>() / n as f64;
        duration = ft_vals.iter().sum::<f64>() / 1000.0;
    } else {
        let mut sorted_fps = fps_vals.clone();
        sorted_fps.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let lowest = &sorted_fps[..k.min(sorted_fps.len())];
        low_1 = lowest.iter().sum::<f64>() / lowest.len() as f64;
        avg_ft_all = if avg_fps > 0.0 { 1000.0 / avg_fps } else { 0.0 };
        if elapsed_vals.len() >= 2 && elapsed_vals[elapsed_vals.len() - 1] >= elapsed_vals[0] {
            duration = elapsed_vals[elapsed_vals.len() - 1] - elapsed_vals[0];
        } else {
            duration = 0.0;
        }
    }

    let mut st = FpsStats {
        source: source.to_string(),
        samples: n,
        duration_s: duration,
        avg_fps,
        min_fps,
        max_fps,
        low_1_fps: low_1,
        avg_frametime_ms: avg_ft_all,
        gpu_load: None,
        cpu_load: None,
        mtime: 0.0,
    };
    if !gpu_vals.is_empty() {
        st.gpu_load = Some(gpu_vals.iter().sum::<f64>() / gpu_vals.len() as f64);
    }
    if !cpu_vals.is_empty() {
        st.cpu_load = Some(cpu_vals.iter().sum::<f64>() / cpu_vals.len() as f64);
    }
    Ok(st)
}

/// MangoHud CSV dosyasını ayrıştırır.
pub fn parse_file(path: &Path) -> Result<FpsStats, FpsLogError> {
    let bytes = fs::read(path).map_err(|e| FpsLogError(format!("Log dosyası okunamadı: {}", e)))?;
    let mtime = fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    let text = String::from_utf8_lossy(&bytes);
    let mut stats = parse_text(&text, &path.to_string_lossy())?;
    stats.mtime = mtime;
    Ok(stats)
}

/// İki log istatistiğini karşılaştırır.
pub fn compare(before: &FpsStats, after: &FpsStats) -> Result<FpsComparison, FpsLogError> {
    if !before.has_data() || !after.has_data() {
        return err("Karşılaştırma için iki geçerli log gerekli.");
    }
    Ok(FpsComparison {
        before: before.clone(),
        after: after.clone(),
    })
}

// ---------------------------------------------------------------------------
// Biçimlendirme
// ---------------------------------------------------------------------------

pub fn format_stats(st: &FpsStats) -> String {
    format!(
        "Ortalama: {:.1} FPS | 1% low: {:.1} FPS | Min: {:.1} | Maks: {:.1} | Örnek: {} | Süre: {:.1} sn",
        st.avg_fps, st.low_1_fps, st.min_fps, st.max_fps, st.samples, st.duration_s
    )
}

pub fn format_comparison(cmp: &FpsComparison) -> String {
    let lines = [
        format!(
            "Ortalama FPS: {:.1} → {:.1} ({:+.1}, {:+.1}%)",
            cmp.before.avg_fps,
            cmp.after.avg_fps,
            cmp.avg_delta(),
            cmp.avg_pct()
        ),
        format!(
            "1% low FPS:   {:.1} → {:.1} ({:+.1}, {:+.1}%)",
            cmp.before.low_1_fps,
            cmp.after.low_1_fps,
            cmp.low_delta(),
            cmp.low_pct()
        ),
        format!(
            "Min FPS:      {:.1} → {:.1} ({:+.1}, {:+.1}%)",
            cmp.before.min_fps,
            cmp.after.min_fps,
            cmp.min_delta(),
            cmp.min_pct()
        ),
        format!("Sonuç: {}", cmp.verdict()),
        "Not: Bu tek çiftlik sezgisel karşılaştırmadır; istatistiksel kanıt için `oyunmodu kiyasla` kullanın.".to_string(),
    ];
    lines.join("\n")
}

// ---------------------------------------------------------------------------
// Log dizinleri ve dosya bulma
// ---------------------------------------------------------------------------

fn expand_tilde(raw: &str) -> PathBuf {
    if raw == "~" {
        return paths::home_dir();
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        return paths::home_dir().join(rest);
    }
    PathBuf::from(raw)
}

/// MangoHud loglarının aranacağı olağan dizinler (yalnızca var olanlar).
pub fn log_directories() -> Vec<PathBuf> {
    let home = paths::home_dir();
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(env_dir) = std::env::var("MANGOHUD_LOG_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            dirs.push(expand_tilde(trimmed));
        }
    }
    dirs.push(paths::config_home().join("MangoHud"));
    dirs.push(paths::data_home().join("MangoHud"));
    dirs.push(home.join("MangoHud"));
    dirs.push(home.join("Downloads"));

    let mut out = Vec::new();
    let mut seen: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    for d in dirs {
        let Ok(resolved) = fs::canonicalize(&d) else {
            continue;
        };
        if !d.is_dir() || !seen.insert(resolved) {
            continue;
        }
        out.push(d);
    }
    out
}

fn safe_mtime(p: &Path) -> f64 {
    fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Olağan dizinlerdeki MangoHud CSV loglarını (en yeni önce, en fazla 200) döndürür.
pub fn find_logs() -> Vec<PathBuf> {
    let mut found: std::collections::HashMap<PathBuf, PathBuf> = std::collections::HashMap::new();
    for d in log_directories() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().and_then(|s| s.to_str()) != Some("csv") {
                continue;
            }
            if !p.is_file() {
                continue;
            }
            if let Ok(key) = fs::canonicalize(&p) {
                found.entry(key).or_insert(p);
            }
        }
    }
    let mut logs: Vec<PathBuf> = found.into_values().collect();
    logs.sort_by(|a, b| {
        safe_mtime(b)
            .partial_cmp(&safe_mtime(a))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    logs.truncate(200);
    logs
}

/// Geriye uyumluluk takma adı.
pub fn scan_mangohud_logs() -> Vec<PathBuf> {
    find_logs()
}

/// Dosya MangoHud CSV logu gibi görünüyor mu (hızlı başlık kontrolü)?
pub fn is_mangohud_log(path: &Path) -> bool {
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    let mut reader = BufReader::new(file);
    let mut buf: Vec<u8> = Vec::new();
    if reader.read_until(b'\n', &mut buf).is_err() {
        return false;
    }
    let head = String::from_utf8_lossy(&buf).to_lowercase();
    head.contains("fps")
        && (head.contains("frametime") || head.contains("gpu_load") || head.contains("cpu_load"))
}

pub fn format_log_time(mtime: f64) -> String {
    if mtime <= 0.0 || !mtime.is_finite() {
        return "—".to_string();
    }
    let secs = mtime.trunc() as i64;
    let nanos = ((mtime - mtime.trunc()) * 1_000_000_000.0).round() as u32;
    chrono::DateTime::<chrono::Local>::from(
        UNIX_EPOCH
            + std::time::Duration::from_secs(secs.max(0) as u64)
            + std::time::Duration::from_nanos(nanos as u64),
    )
    .format("%Y-%m-%d %H:%M")
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{EnvGuard, TEST_ENV_LOCK};

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "abrek-fps-test-{}-{}-{}",
            label,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parse_header_delimiters_and_1pct_low() {
        let text = "\u{feff}# MangoHud log\nfps,frametime,cpu_load,gpu_load,elapsed\n120,8.0,20,50,0.0\n100,9.5,25,55,0.5\n80,11.0,30,60,1.0\n60,15.0,35,65,1.5\nbozuk,veri,1,2,3\n";
        let st = parse_text(text, "log.csv").unwrap();
        assert_eq!(st.samples, 4);
        assert_eq!(st.source, "log.csv");
        assert!((st.avg_fps - 90.0).abs() < 1e-9);
        assert_eq!(st.min_fps, 60.0);
        assert_eq!(st.max_fps, 120.0);
        // 1% low: n=4 → k=1, en yavaş frametime 15ms → 66.67 fps
        assert!((st.low_1_fps - 1000.0 / 15.0).abs() < 1e-9);
        assert!((st.avg_frametime_ms - (8.0 + 9.5 + 11.0 + 15.0) / 4.0).abs() < 1e-9);
        assert!((st.gpu_load.unwrap() - 57.5).abs() < 1e-9);
        assert!((st.cpu_load.unwrap() - 27.5).abs() < 1e-9);
        assert!((st.duration_s - (8.0 + 9.5 + 11.0 + 15.0) / 1000.0).abs() < 1e-9);

        // Noktalı virgül + ondalık virgül + elapsed yok, frametime yok
        let semi = "fps;cpu_load;gpu_load\n120,5;10,5;40,0\n100,5;20,5;60,0\n";
        let st2 = parse_text(semi, "").unwrap();
        assert_eq!(st2.samples, 2);
        assert!((st2.avg_fps - 110.5).abs() < 1e-9);
        assert!((st2.low_1_fps - 100.5).abs() < 1e-9);
        assert!((st2.cpu_load.unwrap() - 15.5).abs() < 1e-9);
        assert_eq!(st2.duration_s, 0.0);

        let elapsed_log = "fps,elapsed\n60,1.0\n60,2.5\n60,4.0\n";
        let st3 = parse_text(elapsed_log, "").unwrap();
        assert!((st3.duration_s - 3.0).abs() < 1e-9);

        // Başlıksız / boş / örneksiz loglar hata verir
        for bad in ["", "   ", "a,b,c\n1,2,3\n", "fps,frametime\nabc,def\n"] {
            assert!(parse_text(bad, "").is_err(), "hata bekleniyordu: {:?}", bad);
        }
        assert_eq!(parse_text("", "").unwrap_err().0, "Log içeriği boş.");
        assert!(parse_text("a,b,c\n1,2,3\n", "")
            .unwrap_err()
            .0
            .contains("başlık satırı bulunamadı"));
        assert!(parse_text("fps,frametime\nabc,def\n", "")
            .unwrap_err()
            .0
            .contains("geçerli fps örneği bulunamadı"));
    }

    #[test]
    fn parse_quoted_fields_and_extra_columns() {
        let text = "\"fps\",\"frametime\",\"gpu_load\"\n\"120.5\",\"8.3\",\"40.0\"\n\"100.5\",\"9.9\",\"60.0\"\n";
        let st = parse_text(text, "").unwrap();
        assert_eq!(st.samples, 2);
        assert!((st.avg_fps - 110.5).abs() < 1e-9);
        assert!((st.gpu_load.unwrap() - 50.0).abs() < 1e-9);
    }

    #[test]
    fn parse_file_compare_and_format() {
        let tmp = temp_dir("parse");
        let before = tmp.join("before.csv");
        let after = tmp.join("after.csv");
        fs::write(&before, "fps,frametime\n60,16.6\n60,16.6\n60,16.6\n").unwrap();
        fs::write(&after, "fps,frametime\n75,13.3\n75,13.3\n75,13.3\n").unwrap();
        let b = parse_file(&before).unwrap();
        let a = parse_file(&after).unwrap();
        assert_eq!(b.samples, 3);
        assert!(b.mtime > 0.0);
        let cmp = compare(&b, &a).unwrap();
        assert!((cmp.avg_delta() - 15.0).abs() < 1e-6);
        assert!((cmp.avg_pct() - 25.0).abs() < 1e-6);
        assert!(cmp.verdict().contains("doğrulanmadı"));
        assert!(format_comparison(&cmp).contains("Ortalama FPS: 60.0 → 75.0"));
        assert!(format_comparison(&cmp).contains("oyunmodu kiyasla"));
        assert!(format_stats(&a).contains("1% low"));
        let worse = compare(&a, &b).unwrap();
        assert!(worse.verdict().contains("gerileme"));
        let empty = FpsStats::default();
        assert!(compare(&empty, &a).is_err());
        assert!(parse_file(&tmp.join("yok.csv")).is_err());

        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _guard = EnvGuard::set(&[
            ("MANGOHUD_LOG_DIR", tmp.to_string_lossy().to_string()),
            ("XDG_CONFIG_HOME", tmp.to_string_lossy().to_string()),
            (
                "XDG_DATA_HOME",
                tmp.join("data").to_string_lossy().to_string(),
            ),
            ("HOME", tmp.join("home").to_string_lossy().to_string()),
        ]);
        fs::create_dir_all(tmp.join("MangoHud")).unwrap();
        let log_file = tmp.join("MangoHud").join("game.csv");
        fs::write(&log_file, "fps,frametime,gpu_load\n60,16.6,40\n").unwrap();
        let not_log = tmp.join("notes.txt");
        fs::write(&not_log, "fps\n").unwrap();
        assert!(is_mangohud_log(&log_file));
        assert!(!is_mangohud_log(&not_log));
        let found = find_logs();
        assert!(found.contains(&log_file));
        assert_eq!(format_log_time(0.0), "—");
        assert!(format_log_time(chrono::Utc::now().timestamp() as f64).starts_with("20"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn verdict_thresholds() {
        let mk = |avg: f64, low: f64| FpsStats {
            samples: 10,
            avg_fps: avg,
            low_1_fps: low,
            min_fps: low,
            ..Default::default()
        };
        let cmp = |b: f64, a: f64, lb: f64, la: f64| {
            compare(&mk(b, lb), &mk(a, la))
                .unwrap()
                .verdict()
                .to_string()
        };
        assert!(cmp(60.0, 62.0, 30.0, 31.0).contains("olası kazanç"));
        assert!(cmp(60.0, 61.0, 30.0, 30.2).contains("küçük olası kazanç"));
        assert!(cmp(60.0, 60.0, 30.0, 31.0).contains("küçük olası kazanç"));
        assert!(cmp(60.0, 57.0, 30.0, 30.0).contains("gerileme"));
        assert!(cmp(60.0, 60.0, 30.0, 29.0).contains("gerileme"));
        assert!(cmp(60.0, 60.5, 30.0, 30.1).contains("fark ayırt edilemiyor"));
    }
}
