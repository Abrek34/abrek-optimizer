//! 1. aşama — Kıyaslama: MangoHud CSV analizi, koşu arşivi ve istatistiksel karşılaştırma.
//!
//! Tasarım kuralları:
//! - Ham MangoHud CSV'si ve koşu meta verisi değiştirilmeden arşivlenir
//!   (`state_dir/oyunmodu/rounds/<tur>/`).
//! - Ortalama FPS ve yüzdelikler kare/zaman ağırlıklı hesaplanır; %1 ve %0,1 low
//!   frametime dağılımının en yavaş kuyruğundan çıkarılır.
//! - Karar sabit eşiklere değil, baseline tekrarlarının değişkenliğinden türetilen
//!   bootstrap %95 güven aralığına ve MDE'ye dayanır. En az 7 koşu/faz ve dönüşümlü
//!   sıra zorunludur.
//! - Nihai kazanç/gerileme iddiası, ayrı bir doğrulama turunda baseline yeniden
//!   ölçülmeden üretilmez.
//! - Hiçbir sistem ayarı değiştirilmez; yalnızca kullanıcı durum dizinine yazılır.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::core::paths;

pub const SCHEMA_VERSION: u32 = 1;
pub const MIN_RUNS_PER_PHASE: usize = 7;
pub const DEFAULT_MIN_EFFECT_PCT: f64 = 1.0;
pub const BOOTSTRAP_ITERATIONS: usize = 10_000;
const MAX_LOG_BYTES: u64 = 256 * 1024 * 1024;
const Z_ALPHA_2: f64 = 1.959_963_984_540_054;
const Z_POWER: f64 = 0.841_621_233_572_914_3;

/// Kıyaslama katmanı hatası.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BenchError(pub String);

impl std::fmt::Display for BenchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for BenchError {}

fn err<T>(msg: impl Into<String>) -> Result<T, BenchError> {
    Err(BenchError(msg.into()))
}

// ---------------------------------------------------------------------------
// SHA-256 (harici bağımlılık olmadan; arşiv bütünlüğü için)
// ---------------------------------------------------------------------------

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// Ham baytların küçük harf onaltılık SHA-256 özetini döndürür.
pub fn sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for offset in (0..msg.len()).step_by(64) {
        let chunk = &msg[offset..offset + 64];
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            let b = &chunk[i * 4..i * 4 + 4];
            *word = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    h.iter().map(|v| format!("{v:08x}")).collect()
}

// ---------------------------------------------------------------------------
// MangoHud CSV ayrıştırma ve tek koşu istatistikleri
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Baseline,
    Candidate,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Baseline => "baseline",
            Phase::Candidate => "candidate",
        }
    }

    pub fn label_tr(self) -> &'static str {
        match self {
            Phase::Baseline => "temel",
            Phase::Candidate => "aday",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().as_str() {
            "baseline" | "temel" | "taban" | "b" => Some(Phase::Baseline),
            "candidate" | "aday" | "c" => Some(Phase::Candidate),
            _ => None,
        }
    }
}

/// Tek MangoHud logundan çıkarılan istatistikler.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LogStats {
    pub source: String,
    pub sha256: String,
    pub header: Vec<String>,
    /// "frame" (log_interval=0) veya "time" (log_interval>0).
    pub weighting: String,
    pub log_interval_ms: f64,
    pub warmup_cut_s: f64,
    pub samples: usize,
    pub warmup_dropped: usize,
    pub skipped_rows: usize,
    pub duration_s: f64,
    pub elapsed_span_s: Option<f64>,
    /// Zaman/kare ağırlıklı ortalama FPS (1000 / ağırlıklı ortalama frametime).
    pub avg_fps: f64,
    pub min_fps: f64,
    pub max_fps: f64,
    pub p50_frametime_ms: f64,
    pub p95_frametime_ms: f64,
    pub p99_frametime_ms: f64,
    pub low_1_fps: f64,
    pub low_01_fps: f64,
    pub avg_frametime_ms: f64,
    pub gpu_load: Option<f64>,
    pub cpu_load: Option<f64>,
    pub frametime_derived: bool,
    pub warnings: Vec<String>,
}

impl LogStats {
    pub fn has_data(&self) -> bool {
        self.samples > 0
    }
}

fn parse_float_auto(text: &str) -> Option<f64> {
    let s = text.trim().trim_matches('"').trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(v) = s.parse::<f64>() {
        if v.is_finite() {
            return Some(v);
        }
    }
    // Virgül ayırıcılı CSV'lerde tırnaklı ondalık virgül: "120,5"
    if s.contains(',') && !s.contains('.') {
        if let Ok(v) = s.replace(',', ".").parse::<f64>() {
            if v.is_finite() {
                return Some(v);
            }
        }
    }
    None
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

fn parse_csv_line(line: &str, delim: char) -> Vec<String> {
    let mut cells = Vec::new();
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

fn find_header(rows: &[&str]) -> Result<(usize, Vec<String>, Vec<String>, char), BenchError> {
    for (idx, line) in rows.iter().take(20).enumerate() {
        if !line.to_lowercase().contains("fps") {
            continue;
        }
        let delim = detect_delimiter(line);
        let original: Vec<String> = parse_csv_line(line, delim)
            .iter()
            .map(|c| c.trim().to_string())
            .collect();
        let lower: Vec<String> = original.iter().map(|c| c.to_lowercase()).collect();
        if lower.iter().any(|c| c == "fps") {
            return Ok((idx, original, lower, delim));
        }
    }
    err("MangoHud CSV başlık satırı bulunamadı (fps sütunu yok).")
}

struct RawSample {
    fps: f64,
    ft_ms: f64,
    elapsed: Option<f64>,
    gpu: Option<f64>,
    cpu: Option<f64>,
}

struct KeptSample {
    fps: f64,
    ft_ms: f64,
    elapsed: Option<f64>,
    gpu: Option<f64>,
    cpu: Option<f64>,
    weight_ms: f64,
}

/// Ham MangoHud CSV baytlarını ayrıştırıp istatistikleri döndürür.
///
/// `log_interval_ms == 0` kare modu (her satır bir kare), `> 0` ise zaman modu
/// (her satır bir zaman aralığı) olarak ağırlıklandırılır.
pub fn parse_log_bytes(
    bytes: &[u8],
    source: &str,
    warmup_cut_s: f64,
    log_interval_ms: f64,
) -> Result<LogStats, BenchError> {
    if !warmup_cut_s.is_finite() || warmup_cut_s < 0.0 {
        return err("Isınma kesimi negatif veya sonlu değil.");
    }
    if !log_interval_ms.is_finite() || log_interval_ms < 0.0 {
        return err("Log aralığı negatif veya sonlu değil.");
    }
    if bytes.is_empty() {
        return err("Log içeriği boş.");
    }
    let text = String::from_utf8_lossy(bytes);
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
    let (header_idx, header, lower, delim) = find_header(&lines)?;
    let col = |name: &str| lower.iter().position(|h| h == name);
    let fps_i = col("fps").ok_or_else(|| {
        BenchError("MangoHud CSV başlık satırı bulunamadı (fps sütunu yok).".into())
    })?;
    let ft_i = col("frametime");
    let elapsed_i = col("elapsed");
    let gpu_i = col("gpu_load");
    let cpu_i = col("cpu_load");

    let mut raw: Vec<RawSample> = Vec::new();
    let mut skipped_rows = 0usize;
    let mut ft_fallbacks = 0usize;

    for line in &lines[header_idx + 1..] {
        let row = parse_csv_line(line, delim);
        let Some(fps_cell) = row.get(fps_i) else {
            skipped_rows += 1;
            continue;
        };
        let Some(fps) = parse_float_auto(fps_cell).filter(|v| *v > 0.0) else {
            skipped_rows += 1;
            continue;
        };
        let ft_opt = ft_i
            .and_then(|i| row.get(i))
            .and_then(|c| parse_float_auto(c))
            .filter(|v| *v > 0.0);
        let ft_ms = match ft_opt {
            Some(v) => v,
            None => {
                ft_fallbacks += 1;
                1000.0 / fps
            }
        };
        let elapsed = elapsed_i
            .and_then(|i| row.get(i))
            .and_then(|c| parse_float_auto(c))
            .filter(|v| *v >= 0.0);
        let gpu = gpu_i
            .and_then(|i| row.get(i))
            .and_then(|c| parse_float_auto(c))
            .filter(|v| *v >= 0.0);
        let cpu = cpu_i
            .and_then(|i| row.get(i))
            .and_then(|c| parse_float_auto(c))
            .filter(|v| *v >= 0.0);
        raw.push(RawSample {
            fps,
            ft_ms,
            elapsed,
            gpu,
            cpu,
        });
    }

    if raw.is_empty() {
        return err("Logda geçerli fps örneği bulunamadı.");
    }
    if warmup_cut_s > 0.0 && elapsed_i.is_none() {
        return err("Isınma kesimi (--isinma) için logda elapsed sütunu gerekli.");
    }

    let time_mode = log_interval_ms > 0.0;
    let mut kept: Vec<KeptSample> = Vec::new();
    let mut warmup_dropped = 0usize;
    let mut missing_elapsed_weight = 0usize;
    let mut bad_dt = 0usize;

    for (idx, s) in raw.iter().enumerate() {
        if warmup_cut_s > 0.0 {
            match s.elapsed {
                Some(e) if e >= warmup_cut_s => {}
                Some(_) => {
                    warmup_dropped += 1;
                    continue;
                }
                None => {
                    warmup_dropped += 1;
                    continue;
                }
            }
        }
        let weight_ms = if time_mode {
            if elapsed_i.is_some() {
                match s.elapsed {
                    Some(e) => {
                        let prev = if idx > 0 { raw[idx - 1].elapsed } else { None };
                        match prev {
                            // elapsed saniye cinsindendir; ağırlıklar milisaniye olmalı.
                            Some(p) if e > p => (e - p) * 1000.0,
                            _ if idx == 0 => log_interval_ms,
                            _ => {
                                bad_dt += 1;
                                log_interval_ms
                            }
                        }
                    }
                    None => {
                        missing_elapsed_weight += 1;
                        log_interval_ms
                    }
                }
            } else {
                missing_elapsed_weight += 1;
                log_interval_ms
            }
        } else {
            1.0
        };
        kept.push(KeptSample {
            fps: s.fps,
            ft_ms: s.ft_ms,
            elapsed: s.elapsed,
            gpu: s.gpu,
            cpu: s.cpu,
            weight_ms,
        });
    }

    if kept.is_empty() {
        return err(format!(
            "Isınma kesiminden ({:.1} sn) sonra geçerli örnek yok.",
            warmup_cut_s
        ));
    }

    let n = kept.len();
    let fts: Vec<f64> = kept.iter().map(|k| k.ft_ms).collect();
    let stat_weights: Vec<f64> = if time_mode {
        kept.iter().map(|k| k.weight_ms).collect()
    } else {
        vec![1.0; n]
    };
    let load_weights: Vec<f64> = if time_mode {
        kept.iter().map(|k| k.weight_ms).collect()
    } else {
        kept.iter().map(|k| k.ft_ms).collect()
    };
    let mean_ft = weighted_mean(&fts, &stat_weights);
    if !mean_ft.is_finite() || mean_ft <= 0.0 {
        return err("Geçerli frametime ortalaması hesaplanamadı.");
    }
    let avg_fps = 1000.0 / mean_ft;
    let min_fps = kept.iter().map(|k| k.fps).fold(f64::INFINITY, f64::min);
    let max_fps = kept.iter().map(|k| k.fps).fold(f64::NEG_INFINITY, f64::max);

    let p50 = weighted_percentile(&fts, &stat_weights, 0.50);
    let p95 = weighted_percentile(&fts, &stat_weights, 0.95);
    let p99 = weighted_percentile(&fts, &stat_weights, 0.99);
    let low_1 = tail_low_fps(&kept, 0.01, time_mode);
    let low_01 = tail_low_fps(&kept, 0.001, time_mode);

    let gpu_load = weighted_optional(&kept, &load_weights, |k| k.gpu);
    let cpu_load = weighted_optional(&kept, &load_weights, |k| k.cpu);

    let elapsed_kept: Vec<f64> = kept.iter().filter_map(|k| k.elapsed).collect();
    let elapsed_span_s = if elapsed_kept.len() == n && n >= 2 {
        let span = elapsed_kept[n - 1] - elapsed_kept[0];
        if span.is_finite() && span > 0.0 {
            Some(span)
        } else {
            None
        }
    } else {
        None
    };
    let (duration_s, duration_from_elapsed) = match elapsed_span_s {
        Some(span) => (span, true),
        None => {
            let d = if time_mode {
                kept.iter().map(|k| k.weight_ms).sum::<f64>() / 1000.0
            } else {
                kept.iter().map(|k| k.ft_ms).sum::<f64>() / 1000.0
            };
            (d, false)
        }
    };

    let mut warnings: Vec<String> = Vec::new();
    let frametime_derived = ft_i.is_none() || ft_fallbacks > 0;
    if ft_i.is_none() {
        warnings.push("frametime sütunu yok; fps değerlerinden türetildi (1000/fps).".into());
    } else if ft_fallbacks > 0 {
        warnings.push(format!(
            "{ft_fallbacks} satırda geçersiz frametime; fps'ten türetildi (1000/fps)."
        ));
    }
    if skipped_rows > 0 {
        warnings.push(format!(
            "{skipped_rows} satır geçersiz fps içerdiği için atlandı."
        ));
    }
    if !duration_from_elapsed {
        if elapsed_i.is_none() {
            warnings
                .push("elapsed sütunu yok; süre frametime/aralık toplamından hesaplandı.".into());
        } else {
            warnings.push(
                "elapsed sütunu eksik veya geçersiz satırlar var; süre frametime/aralık toplamından hesaplandı.".into(),
            );
        }
    }
    if time_mode && elapsed_i.is_none() {
        warnings.push(format!(
            "zaman modunda elapsed yok; ağırlıklar log aralığından ({:.1} ms) alındı.",
            log_interval_ms
        ));
    }
    if missing_elapsed_weight > 0 && elapsed_i.is_some() {
        warnings.push(format!(
            "{missing_elapsed_weight} satırda elapsed eksik; ağırlık log aralığından alındı."
        ));
    }
    if bad_dt > 0 {
        warnings.push(format!(
            "{bad_dt} satırda elapsed artışı geçersiz; ağırlık log aralığından alındı."
        ));
    }

    Ok(LogStats {
        source: source.to_string(),
        sha256: sha256_hex(bytes),
        header,
        weighting: if time_mode { "time" } else { "frame" }.into(),
        log_interval_ms,
        warmup_cut_s,
        samples: n,
        warmup_dropped,
        skipped_rows,
        duration_s,
        elapsed_span_s,
        avg_fps,
        min_fps,
        max_fps,
        p50_frametime_ms: p50,
        p95_frametime_ms: p95,
        p99_frametime_ms: p99,
        low_1_fps: low_1,
        low_01_fps: low_01,
        avg_frametime_ms: mean_ft,
        gpu_load,
        cpu_load,
        frametime_derived,
        warnings,
    })
}

/// MangoHud CSV dosyasını okuyup istatistiklerini döndürür.
pub fn analyze_file(
    path: &Path,
    warmup_cut_s: f64,
    log_interval_ms: f64,
) -> Result<LogStats, BenchError> {
    let bytes =
        fs::read(path).map_err(|e| BenchError(format!("Log dosyası okunamadı ({path:?}): {e}")))?;
    parse_log_bytes(
        &bytes,
        &path.to_string_lossy(),
        warmup_cut_s,
        log_interval_ms,
    )
}

fn weighted_mean(values: &[f64], weights: &[f64]) -> f64 {
    let (sum, weight): (f64, f64) = values
        .iter()
        .zip(weights)
        .filter(|(_, w)| **w > 0.0 && w.is_finite())
        .fold((0.0, 0.0), |(s, wsum), (v, w)| (s + v * w, wsum + w));
    if weight > 0.0 {
        sum / weight
    } else {
        0.0
    }
}

fn weighted_optional(
    kept: &[KeptSample],
    weights: &[f64],
    get: impl Fn(&KeptSample) -> Option<f64>,
) -> Option<f64> {
    let mut sum = 0.0;
    let mut wsum = 0.0;
    for (k, w) in kept.iter().zip(weights) {
        if let Some(v) = get(k) {
            if *w > 0.0 && w.is_finite() {
                sum += v * w;
                wsum += w;
            }
        }
    }
    if wsum > 0.0 {
        Some(sum / wsum)
    } else {
        None
    }
}

fn weighted_percentile(values: &[f64], weights: &[f64], q: f64) -> f64 {
    let mut pairs: Vec<(f64, f64)> = values
        .iter()
        .zip(weights)
        .filter(|(v, w)| v.is_finite() && w.is_finite() && **w > 0.0)
        .map(|(v, w)| (*v, *w))
        .collect();
    if pairs.is_empty() {
        return 0.0;
    }
    pairs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let total: f64 = pairs.iter().map(|(_, w)| *w).sum();
    let target = (q.clamp(0.0, 1.0) * total).max(f64::MIN_POSITIVE);
    let mut acc = 0.0;
    for (v, w) in &pairs {
        acc += *w;
        if acc >= target {
            return *v;
        }
    }
    pairs.last().map(|(v, _)| *v).unwrap_or(0.0)
}

fn tail_low_fps(kept: &[KeptSample], fraction: f64, time_mode: bool) -> f64 {
    if kept.is_empty() {
        return 0.0;
    }
    if !time_mode {
        let mut fts: Vec<f64> = kept.iter().map(|k| k.ft_ms).collect();
        fts.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
        let k = ((fts.len() as f64) * fraction).ceil().max(1.0) as usize;
        let k = k.min(fts.len());
        let mean_ft = fts[..k].iter().sum::<f64>() / k as f64;
        return if mean_ft > 0.0 { 1000.0 / mean_ft } else { 0.0 };
    }
    let mut pairs: Vec<(f64, f64)> = kept
        .iter()
        .map(|k| (k.ft_ms, k.weight_ms))
        .filter(|(f, w)| *f > 0.0 && *w > 0.0 && w.is_finite())
        .collect();
    if pairs.is_empty() {
        return 0.0;
    }
    pairs.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let total: f64 = pairs.iter().map(|(_, w)| *w).sum();
    let mut remaining = (total * fraction).max(f64::MIN_POSITIVE);
    let mut ft_sum = 0.0;
    let mut weight_sum = 0.0;
    for (ft, w) in pairs {
        let take = w.min(remaining);
        ft_sum += ft * take;
        weight_sum += take;
        remaining -= take;
        if remaining <= 0.0 {
            break;
        }
    }
    let mean_ft = if weight_sum > 0.0 {
        ft_sum / weight_sum
    } else {
        0.0
    };
    if mean_ft > 0.0 {
        1000.0 / mean_ft
    } else {
        0.0
    }
}

/// Tek koşu istatistiklerini insan okunur biçimde döndürür.
pub fn format_stats_text(st: &LogStats) -> String {
    let mut out = String::new();
    out.push_str(&format!("Log: {}\n", st.source));
    out.push_str(&format!("SHA-256: {}\n", st.sha256));
    out.push_str(&format!(
        "Ağırlıklandırma: {} (log aralığı {:.1} ms) | Isınma kesimi: {:.1} sn\n",
        if st.weighting == "time" {
            "zaman"
        } else {
            "kare"
        },
        st.log_interval_ms,
        st.warmup_cut_s
    ));
    out.push_str(&format!(
        "Örnek: {} | Isınmada atılan: {} | Geçersiz satır: {} | Süre: {:.2} sn",
        st.samples, st.warmup_dropped, st.skipped_rows, st.duration_s
    ));
    if let Some(span) = st.elapsed_span_s {
        out.push_str(&format!(" (elapsed aralığı: {:.2} sn)", span));
    }
    out.push('\n');
    out.push_str(&format!(
        "Ortalama FPS: {:.2} | 1% low: {:.2} | 0.1% low: {:.2} | Min: {:.2} | Maks: {:.2}\n",
        st.avg_fps, st.low_1_fps, st.low_01_fps, st.min_fps, st.max_fps
    ));
    out.push_str(&format!(
        "Frametime ort/p50/p95/p99: {:.3} / {:.3} / {:.3} / {:.3} ms\n",
        st.avg_frametime_ms, st.p50_frametime_ms, st.p95_frametime_ms, st.p99_frametime_ms
    ));
    if let Some(g) = st.gpu_load {
        out.push_str(&format!("GPU yükü (ağırlıklı ort.): {:.1}%\n", g));
    }
    if let Some(c) = st.cpu_load {
        out.push_str(&format!("CPU yükü (ağırlıklı ort.): {:.1}%\n", c));
    }
    if !st.warnings.is_empty() {
        out.push_str("Uyarılar:\n");
        for w in &st.warnings {
            out.push_str(&format!("  - {w}\n"));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Tur arşivi
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoundMeta {
    pub schema_version: u32,
    pub round_id: String,
    pub created_at: String,
    pub game: String,
    pub appid: Option<u32>,
    pub scene: String,
    pub settings: String,
    pub settings_hash: String,
    pub resolution: Option<String>,
    pub versions: BTreeMap<String, String>,
    pub mangohud_log_interval_ms: f64,
    pub mangohud_log_duration_s: Option<f64>,
    pub warmup_cut_s: f64,
    pub min_effect_pct: f64,
    pub notes: Option<String>,
}

/// Yeni bir kıyaslama turu başlatmak için gerekli alanlar.
#[derive(Debug, Clone)]
pub struct NewRound {
    pub id: String,
    pub game: String,
    pub appid: Option<u32>,
    pub scene: String,
    pub settings: String,
    pub resolution: Option<String>,
    pub extra_versions: Vec<(String, String)>,
    pub log_interval_ms: f64,
    pub log_duration_s: Option<f64>,
    pub warmup_cut_s: f64,
    pub min_effect_pct: f64,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunMeta {
    pub schema_version: u32,
    pub run_id: String,
    pub round_id: String,
    pub phase: Phase,
    pub order_index: u32,
    pub added_at: String,
    pub log_file: String,
    pub log_sha256: String,
    pub log_bytes: u64,
    pub header: Vec<String>,
    pub samples: usize,
    pub warnings: Vec<String>,
}

/// `anahtar=değer` biçimindeki sürüm argümanını ayrıştırır.
pub fn parse_version_arg(raw: &str) -> Result<(String, String), BenchError> {
    let (k, v) = raw
        .split_once('=')
        .ok_or_else(|| BenchError(format!("Sürüm 'anahtar=değer' biçiminde olmalı: {raw}")))?;
    let key = k.trim();
    let val = v.trim();
    if key.is_empty() || val.is_empty() {
        return err(format!("Sürüm anahtarı/değeri boş olamaz: {raw}"));
    }
    if key.len() > 64 || val.len() > 200 {
        return err("Sürüm anahtarı/değeri çok uzun.");
    }
    Ok((key.to_string(), val.to_string()))
}

fn slug_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id != "."
        && id != ".."
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

fn safe_filename(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains('/') && !name.contains('\\')
}

pub fn rounds_root() -> PathBuf {
    paths::state_dir().join("oyunmodu").join("rounds")
}

pub fn round_dir(round_id: &str) -> Result<PathBuf, BenchError> {
    if !slug_ok(round_id) {
        return err(format!(
            "Geçersiz tur adı '{round_id}' (ASCII harf, rakam, -, _, .; en fazla 80 karakter)."
        ));
    }
    Ok(rounds_root().join(round_id))
}

fn read_os_pretty() -> Option<String> {
    let text = fs::read_to_string("/etc/os-release").ok()?;
    let mut name = None;
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            let v = v.trim().trim_matches('"').trim_matches('\'').to_string();
            if v.is_empty() {
                continue;
            }
            if k.trim() == "PRETTY_NAME" {
                return Some(v);
            }
            if k.trim() == "NAME" {
                name = Some(v);
            }
        }
    }
    name
}

fn command_first_line(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    let text = if out.stdout.iter().any(|b| !b.is_ascii_whitespace()) {
        String::from_utf8_lossy(&out.stdout).to_string()
    } else {
        String::from_utf8_lossy(&out.stderr).to_string()
    };
    let line = text
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())?
        .chars()
        .filter(|c| !c.is_control())
        .take(160)
        .collect::<String>();
    if line.is_empty() {
        None
    } else {
        Some(line)
    }
}

fn collect_env_versions() -> BTreeMap<String, String> {
    let mut versions = BTreeMap::new();
    if let Ok(k) = fs::read_to_string("/proc/sys/kernel/osrelease") {
        let k = k.trim();
        if !k.is_empty() {
            versions.insert("kernel".into(), k.to_string());
        }
    }
    if let Some(os) = read_os_pretty() {
        versions.insert("os".into(), os);
    }
    if let Some(v) = command_first_line("mangohud", &["--version"]) {
        versions.insert("mangohud".into(), v);
    }
    versions
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Yeni bir kıyaslama turu oluşturur ve meta verisini arşive yazar.
pub fn start_round(new: &NewRound) -> Result<RoundMeta, BenchError> {
    let round_id = new.id.trim().to_string();
    if !slug_ok(&round_id) {
        return err(format!(
            "Geçersiz tur adı '{}' (ASCII harf, rakam, -, _, .; en fazla 80 karakter).",
            new.id
        ));
    }
    let game = new.game.trim();
    let scene = new.scene.trim();
    let settings = new.settings.trim();
    if game.is_empty() {
        return err("Oyun adı boş olamaz (--oyun).");
    }
    if scene.is_empty() {
        return err("Sahne açıklaması boş olamaz (--sahne).");
    }
    if settings.is_empty() {
        return err("Ayarlar açıklaması boş olamaz (--ayarlar).");
    }
    if !new.log_interval_ms.is_finite() || new.log_interval_ms < 0.0 {
        return err("Log aralığı negatif veya sonlu değil (--log-araligi-ms).");
    }
    if !new.warmup_cut_s.is_finite() || new.warmup_cut_s < 0.0 {
        return err("Isınma kesimi negatif veya sonlu değil (--isinma).");
    }
    if let Some(d) = new.log_duration_s {
        if !d.is_finite() || d <= 0.0 {
            return err("Log süresi pozitif ve sonlu olmalı (--log-suresi-s).");
        }
    }
    if !new.min_effect_pct.is_finite() || new.min_effect_pct <= 0.0 {
        return err("Anlamlılık eşiği pozitif ve sonlu olmalı (--esik).");
    }
    let mut versions = collect_env_versions();
    for (k, v) in &new.extra_versions {
        let (k, v) = parse_version_arg(&format!("{k}={v}"))?;
        versions.insert(k, v);
    }
    let dir = round_dir(&round_id)?;
    if dir.exists() {
        return err(format!(
            "Tur zaten var: '{}' ({:?}). Yeni ad seçin veya önce mevcut raporu inceleyin.",
            round_id, dir
        ));
    }
    let meta = RoundMeta {
        schema_version: SCHEMA_VERSION,
        round_id: round_id.clone(),
        created_at: now_rfc3339(),
        game: game.to_string(),
        appid: new.appid,
        scene: scene.to_string(),
        settings: settings.to_string(),
        settings_hash: sha256_hex(settings.as_bytes()),
        resolution: new
            .resolution
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string()),
        versions,
        mangohud_log_interval_ms: new.log_interval_ms,
        mangohud_log_duration_s: new.log_duration_s,
        warmup_cut_s: new.warmup_cut_s,
        min_effect_pct: new.min_effect_pct,
        notes: new
            .notes
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string()),
    };
    if let Err(e) = fs::create_dir_all(dir.join("runs")) {
        return err(format!("Tur dizini oluşturulamadı: {e}"));
    }
    let json = serde_json::to_string_pretty(&meta)
        .map_err(|e| BenchError(format!("Tur meta verisi serileştirilemedi: {e}")))?;
    if let Err(e) = fs::write(dir.join("round.json"), format!("{json}\n")) {
        let _ = fs::remove_dir_all(&dir);
        return err(format!("Tur meta verisi yazılamadı: {e}"));
    }
    Ok(meta)
}

/// Kayıtlı tur meta verisini okur.
pub fn load_round(round_id: &str) -> Result<RoundMeta, BenchError> {
    let dir = round_dir(round_id)?;
    let path = dir.join("round.json");
    let text = fs::read_to_string(&path)
        .map_err(|e| BenchError(format!("Tur bulunamadı veya okunamadı ({round_id}): {e}")))?;
    let meta: RoundMeta = serde_json::from_str(&text)
        .map_err(|e| BenchError(format!("Tur meta verisi bozuk ({round_id}): {e}")))?;
    if meta.schema_version > SCHEMA_VERSION {
        return err(format!(
            "Tur şeması bu sürümden yeni (v{} > v{}).",
            meta.schema_version, SCHEMA_VERSION
        ));
    }
    if meta.round_id != round_id {
        return err(format!(
            "Tur meta verisindeki ad ('{}') dizin adıyla ('{}') uyuşmuyor.",
            meta.round_id, round_id
        ));
    }
    Ok(meta)
}

/// Turdaki koşu meta verilerini sıra numarasına göre döndürür.
pub fn load_run_metas(round_id: &str) -> Result<Vec<RunMeta>, BenchError> {
    let dir = round_dir(round_id)?.join("runs");
    let rd = match fs::read_dir(&dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return err(format!("Koşu dizini okunamadı: {e}")),
    };
    let mut metas = Vec::new();
    for entry in rd.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let run_name = entry.file_name().to_string_lossy().to_string();
        let meta_path = entry.path().join("meta.json");
        let text = match fs::read_to_string(&meta_path) {
            Ok(t) => t,
            Err(e) => return err(format!("Koşu meta verisi okunamadı ({run_name}): {e}")),
        };
        let meta: RunMeta = serde_json::from_str(&text)
            .map_err(|e| BenchError(format!("Koşu meta verisi bozuk ({run_name}): {e}")))?;
        if meta.run_id != run_name || meta.round_id != round_id {
            return err(format!(
                "Koşu meta verisi dizinle uyuşmuyor ({run_name} / tur {}).",
                meta.round_id
            ));
        }
        if !safe_filename(&meta.log_file) {
            return err(format!("Koşu log dosya adı güvenli değil ({run_name})."));
        }
        metas.push(meta);
    }
    metas.sort_by(|a, b| {
        a.order_index
            .cmp(&b.order_index)
            .then_with(|| a.run_id.cmp(&b.run_id))
    });
    Ok(metas)
}

/// Tura yeni bir MangoHud CSV koşusu ekler (ham log + meta veri arşivlenir).
pub fn add_run(round_id: &str, phase: Phase, log_path: &Path) -> Result<RunMeta, BenchError> {
    let round = load_round(round_id)?;
    let file_meta = fs::metadata(log_path)
        .map_err(|e| BenchError(format!("Log dosyası bulunamadı ({log_path:?}): {e}")))?;
    if file_meta.len() > MAX_LOG_BYTES {
        return err(format!(
            "Log dosyası çok büyük ({} bayt; üst sınır {}).",
            file_meta.len(),
            MAX_LOG_BYTES
        ));
    }
    let bytes =
        fs::read(log_path).map_err(|e| BenchError(format!("Log dosyası okunamadı: {e}")))?;
    let stats = parse_log_bytes(
        &bytes,
        &log_path.to_string_lossy(),
        round.warmup_cut_s,
        round.mangohud_log_interval_ms,
    )?;
    let metas = load_run_metas(round_id)?;
    let order_index = metas.iter().map(|m| m.order_index).max().unwrap_or(0) + 1;
    let run_id = format!("{:04}-{}", order_index, phase.as_str());
    let runs_dir = round_dir(round_id)?.join("runs");
    let run_dir = runs_dir.join(&run_id);
    if run_dir.exists() {
        return err(format!("Koşu zaten var: {run_id}"));
    }
    fs::create_dir_all(&run_dir)
        .map_err(|e| BenchError(format!("Koşu dizini oluşturulamadı: {e}")))?;
    let meta = RunMeta {
        schema_version: SCHEMA_VERSION,
        run_id: run_id.clone(),
        round_id: round_id.to_string(),
        phase,
        order_index,
        added_at: now_rfc3339(),
        log_file: "log.csv".into(),
        log_sha256: stats.sha256.clone(),
        log_bytes: bytes.len() as u64,
        header: stats.header.clone(),
        samples: stats.samples,
        warnings: stats.warnings.clone(),
    };
    let write_all = || -> Result<(), BenchError> {
        fs::write(run_dir.join("log.csv"), &bytes)
            .map_err(|e| BenchError(format!("Log arşivlenemedi: {e}")))?;
        let json = serde_json::to_string_pretty(&meta)
            .map_err(|e| BenchError(format!("Koşu meta verisi serileştirilemedi: {e}")))?;
        fs::write(run_dir.join("meta.json"), format!("{json}\n"))
            .map_err(|e| BenchError(format!("Koşu meta verisi yazılamadı: {e}")))?;
        Ok(())
    };
    if let Err(e) = write_all() {
        let _ = fs::remove_dir_all(&run_dir);
        return Err(e);
    }
    Ok(meta)
}

/// Kayıtlı turları en yeniden eskiye doğru listeler.
pub fn list_rounds() -> Result<Vec<RoundMeta>, BenchError> {
    let root = rounds_root();
    let rd = match fs::read_dir(&root) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return err(format!("Turlar dizini okunamadı: {e}")),
    };
    let mut rounds = Vec::new();
    for entry in rd.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().to_string();
        match load_round(&id) {
            Ok(meta) => rounds.push(meta),
            Err(_) => continue,
        }
    }
    rounds.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| a.round_id.cmp(&b.round_id))
    });
    Ok(rounds)
}

// ---------------------------------------------------------------------------
// İstatistiksel karşılaştırma
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetricDecision {
    Gain,
    Regression,
    Ambiguous,
    InsufficientData,
}

impl MetricDecision {
    pub fn label_tr(self) -> &'static str {
        match self {
            MetricDecision::Gain => "kazanç",
            MetricDecision::Regression => "gerileme",
            MetricDecision::Ambiguous => "belirsiz",
            MetricDecision::InsufficientData => "yetersiz veri",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricComparison {
    pub metric: String,
    pub label: String,
    pub baseline_mean: f64,
    pub candidate_mean: f64,
    pub effect_pct: f64,
    pub ci_low_pct: f64,
    pub ci_high_pct: f64,
    pub baseline_cv_pct: f64,
    pub candidate_cv_pct: f64,
    pub mde_pct: f64,
    pub declared_threshold_pct: f64,
    pub required_effect_pct: f64,
    pub decision: MetricDecision,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoundOutcome {
    Gain,
    Regression,
    Ambiguous,
    InsufficientData,
}

impl RoundOutcome {
    pub fn label_tr(self) -> &'static str {
        match self {
            RoundOutcome::Gain => "kazanç",
            RoundOutcome::Regression => "gerileme",
            RoundOutcome::Ambiguous => "belirsiz",
            RoundOutcome::InsufficientData => "yetersiz veri",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunSummary {
    pub run_id: String,
    pub order_index: u32,
    pub phase: Phase,
    pub avg_fps: f64,
    pub low_1_fps: f64,
    pub low_01_fps: f64,
    pub duration_s: f64,
    pub samples: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExcludedRun {
    pub run_id: String,
    pub phase: Phase,
    pub order_index: u32,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoundAnalysis {
    pub round: RoundMeta,
    pub runs_total: usize,
    pub runs_valid: usize,
    pub baseline_runs: usize,
    pub candidate_runs: usize,
    pub order_ok: bool,
    pub order_note: Option<String>,
    pub runs: Vec<RunSummary>,
    pub excluded: Vec<ExcludedRun>,
    pub metrics: Vec<MetricComparison>,
    pub outcome: RoundOutcome,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinalDecision {
    ConfirmedGain,
    ConfirmedRegression,
    Ambiguous,
    VerificationRequired,
    InsufficientData,
}

impl FinalDecision {
    pub fn label_tr(self) -> &'static str {
        match self {
            FinalDecision::ConfirmedGain => "DOĞRULANDI: kazanç",
            FinalDecision::ConfirmedRegression => "DOĞRULANDI: gerileme",
            FinalDecision::Ambiguous => "belirsiz / doğrulanamadı",
            FinalDecision::VerificationRequired => "ön sonuç — doğrulama gerekli",
            FinalDecision::InsufficientData => "yetersiz veri",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComparisonReport {
    pub primary: RoundAnalysis,
    pub verification: Option<RoundAnalysis>,
    pub final_decision: FinalDecision,
    pub reasons: Vec<String>,
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_index(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

fn sample_sd(values: &[f64]) -> f64 {
    if values.len() < 2 {
        return 0.0;
    }
    let m = mean(values);
    let var = values.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (values.len() - 1) as f64;
    var.sqrt()
}

fn cv_pct(values: &[f64]) -> f64 {
    let m = mean(values);
    if m.abs() < f64::EPSILON {
        0.0
    } else {
        sample_sd(values) / m * 100.0
    }
}

fn percentile_sorted(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let pos = (q.clamp(0.0, 1.0) * (sorted.len() - 1) as f64).clamp(0.0, (sorted.len() - 1) as f64);
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    if lo == hi {
        sorted[lo]
    } else {
        let frac = pos - lo as f64;
        sorted[lo] * (1.0 - frac) + sorted[hi] * frac
    }
}

fn bootstrap_ci_pct(baseline: &[f64], candidate: &[f64]) -> (f64, f64) {
    let mut rng = SplitMix64(0xAB4E_4B0F_5051_4E32);
    let mut effects = Vec::with_capacity(BOOTSTRAP_ITERATIONS);
    for _ in 0..BOOTSTRAP_ITERATIONS {
        let mut bsum = 0.0;
        for _ in 0..baseline.len() {
            bsum += baseline[rng.next_index(baseline.len())];
        }
        let mut csum = 0.0;
        for _ in 0..candidate.len() {
            csum += candidate[rng.next_index(candidate.len())];
        }
        let bmean = bsum / baseline.len() as f64;
        let cmean = csum / candidate.len() as f64;
        if bmean > 0.0 {
            effects.push((cmean / bmean - 1.0) * 100.0);
        }
    }
    if effects.is_empty() {
        return (0.0, 0.0);
    }
    effects.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    (
        percentile_sorted(&effects, 0.025),
        percentile_sorted(&effects, 0.975),
    )
}

fn compare_metric(
    metric: &str,
    label: &str,
    baseline: &[f64],
    candidate: &[f64],
    declared_threshold: f64,
) -> MetricComparison {
    let base_mean = mean(baseline);
    let cand_mean = mean(candidate);
    let effect = if base_mean > 0.0 {
        (cand_mean / base_mean - 1.0) * 100.0
    } else {
        0.0
    };
    let (ci_low, ci_high) = bootstrap_ci_pct(baseline, candidate);
    let base_cv = cv_pct(baseline);
    let cand_cv = cv_pct(candidate);
    let n = baseline.len() as f64;
    let mde = (Z_ALPHA_2 + Z_POWER) * base_cv * (2.0 / n).sqrt();
    let required = declared_threshold.max(mde);
    let decision = if !effect.is_finite() || !ci_low.is_finite() || !ci_high.is_finite() {
        MetricDecision::InsufficientData
    } else if ci_low > 0.0 && effect >= required {
        MetricDecision::Gain
    } else if ci_high < 0.0 && effect <= -required {
        MetricDecision::Regression
    } else {
        MetricDecision::Ambiguous
    };
    MetricComparison {
        metric: metric.to_string(),
        label: label.to_string(),
        baseline_mean: base_mean,
        candidate_mean: cand_mean,
        effect_pct: effect,
        ci_low_pct: ci_low,
        ci_high_pct: ci_high,
        baseline_cv_pct: base_cv,
        candidate_cv_pct: cand_cv,
        mde_pct: mde,
        declared_threshold_pct: declared_threshold,
        required_effect_pct: required,
        decision,
    }
}

fn outcome_from_metrics(metrics: &[MetricComparison]) -> RoundOutcome {
    let avg = metrics.iter().find(|m| m.metric == "avg_fps");
    let low1 = metrics.iter().find(|m| m.metric == "low_1_fps");
    let (Some(avg), Some(low1)) = (avg, low1) else {
        return RoundOutcome::InsufficientData;
    };
    if avg.decision == MetricDecision::InsufficientData
        || low1.decision == MetricDecision::InsufficientData
    {
        return RoundOutcome::InsufficientData;
    }
    if avg.decision == MetricDecision::Regression || low1.decision == MetricDecision::Regression {
        RoundOutcome::Regression
    } else if avg.decision == MetricDecision::Gain && low1.decision == MetricDecision::Gain {
        RoundOutcome::Gain
    } else {
        RoundOutcome::Ambiguous
    }
}

fn compact_phase_sequence(phases: &[Phase]) -> String {
    phases
        .iter()
        .map(|p| match p {
            Phase::Baseline => "B",
            Phase::Candidate => "C",
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// Kayıtlı bir turu yeniden ayrıştırır, doğrular ve istatistiksel olarak analiz eder.
pub fn analyze_round(round_id: &str) -> Result<RoundAnalysis, BenchError> {
    let round = load_round(round_id)?;
    let metas = load_run_metas(round_id)?;
    let runs_root = round_dir(round_id)?.join("runs");
    let mut valid: Vec<(RunMeta, LogStats)> = Vec::new();
    let mut excluded: Vec<ExcludedRun> = Vec::new();

    for meta in &metas {
        let run_dir = runs_root.join(&meta.run_id);
        let log_path = run_dir.join(&meta.log_file);
        let bytes = match fs::read(&log_path) {
            Ok(b) => b,
            Err(e) => {
                excluded.push(ExcludedRun {
                    run_id: meta.run_id.clone(),
                    phase: meta.phase,
                    order_index: meta.order_index,
                    reason: format!("log okunamadı: {e}"),
                });
                continue;
            }
        };
        let sha = sha256_hex(&bytes);
        if sha != meta.log_sha256 {
            excluded.push(ExcludedRun {
                run_id: meta.run_id.clone(),
                phase: meta.phase,
                order_index: meta.order_index,
                reason: "log SHA-256 özeti meta veriyle uyuşmuyor".into(),
            });
            continue;
        }
        match parse_log_bytes(
            &bytes,
            &meta.run_id,
            round.warmup_cut_s,
            round.mangohud_log_interval_ms,
        ) {
            Ok(stats) => valid.push((meta.clone(), stats)),
            Err(e) => excluded.push(ExcludedRun {
                run_id: meta.run_id.clone(),
                phase: meta.phase,
                order_index: meta.order_index,
                reason: format!("log ayrıştırılamadı: {e}"),
            }),
        }
    }
    valid.sort_by(|a, b| {
        a.0.order_index
            .cmp(&b.0.order_index)
            .then_with(|| a.0.run_id.cmp(&b.0.run_id))
    });
    excluded.sort_by_key(|e| e.order_index);

    let baseline_runs = valid
        .iter()
        .filter(|(m, _)| m.phase == Phase::Baseline)
        .count();
    let candidate_runs = valid
        .iter()
        .filter(|(m, _)| m.phase == Phase::Candidate)
        .count();

    let phases: Vec<Phase> = valid.iter().map(|(m, _)| m.phase).collect();
    let mut max_consecutive = 0usize;
    let mut current_run = 0usize;
    let mut prev: Option<&Phase> = None;
    for p in &phases {
        if prev == Some(p) {
            current_run += 1;
        } else {
            current_run = 1;
            prev = Some(p);
        }
        max_consecutive = max_consecutive.max(current_run);
    }
    let duplicate_order = valid
        .windows(2)
        .any(|w| w[0].0.order_index == w[1].0.order_index);
    let order_ok = !duplicate_order && max_consecutive <= 2;
    let order_note = if !order_ok {
        Some(if duplicate_order {
            "Koşu sıra numaraları benzersiz değil.".to_string()
        } else {
            format!(
                "Koşu sırası dönüşümlü değil (en fazla 2 ardışık aynı faz olmalı): {}",
                compact_phase_sequence(&phases)
            )
        })
    } else {
        None
    };

    let runs: Vec<RunSummary> = valid
        .iter()
        .map(|(m, st)| RunSummary {
            run_id: m.run_id.clone(),
            order_index: m.order_index,
            phase: m.phase,
            avg_fps: st.avg_fps,
            low_1_fps: st.low_1_fps,
            low_01_fps: st.low_01_fps,
            duration_s: st.duration_s,
            samples: st.samples,
            warnings: st.warnings.clone(),
        })
        .collect();

    let mut reasons: Vec<String> = Vec::new();
    let mut structural_insufficient = false;
    if baseline_runs < MIN_RUNS_PER_PHASE {
        reasons.push(format!(
            "Yetersiz baseline koşusu: {baseline_runs}/{MIN_RUNS_PER_PHASE}."
        ));
        structural_insufficient = true;
    }
    if candidate_runs < MIN_RUNS_PER_PHASE {
        reasons.push(format!(
            "Yetersiz aday koşusu: {candidate_runs}/{MIN_RUNS_PER_PHASE}."
        ));
        structural_insufficient = true;
    }
    if !order_ok {
        structural_insufficient = true;
        if let Some(note) = &order_note {
            reasons.push(note.clone());
        }
    }
    if !excluded.is_empty() {
        reasons.push(format!(
            "{} koşu geçersiz olduğu için dışlandı (ayrıntılar raporda).",
            excluded.len()
        ));
    }

    let base_avg: Vec<f64> = valid
        .iter()
        .filter(|(m, _)| m.phase == Phase::Baseline)
        .map(|(_, s)| s.avg_fps)
        .collect();
    let cand_avg: Vec<f64> = valid
        .iter()
        .filter(|(m, _)| m.phase == Phase::Candidate)
        .map(|(_, s)| s.avg_fps)
        .collect();
    let base_low1: Vec<f64> = valid
        .iter()
        .filter(|(m, _)| m.phase == Phase::Baseline)
        .map(|(_, s)| s.low_1_fps)
        .collect();
    let cand_low1: Vec<f64> = valid
        .iter()
        .filter(|(m, _)| m.phase == Phase::Candidate)
        .map(|(_, s)| s.low_1_fps)
        .collect();
    let base_low01: Vec<f64> = valid
        .iter()
        .filter(|(m, _)| m.phase == Phase::Baseline)
        .map(|(_, s)| s.low_01_fps)
        .collect();
    let cand_low01: Vec<f64> = valid
        .iter()
        .filter(|(m, _)| m.phase == Phase::Candidate)
        .map(|(_, s)| s.low_01_fps)
        .collect();

    let mut metrics = Vec::new();
    if base_avg.len() >= 2 && cand_avg.len() >= 2 {
        let threshold = round.min_effect_pct;
        metrics.push(compare_metric(
            "avg_fps",
            "Ortalama FPS",
            &base_avg,
            &cand_avg,
            threshold,
        ));
        metrics.push(compare_metric(
            "low_1_fps",
            "1% low FPS",
            &base_low1,
            &cand_low1,
            threshold,
        ));
        metrics.push(compare_metric(
            "low_01_fps",
            "0.1% low FPS (bilgi)",
            &base_low01,
            &cand_low01,
            threshold,
        ));
    } else {
        structural_insufficient = true;
        reasons.push("İstatistik için her fazda en az 2 geçerli koşu gerekli.".into());
    }

    let outcome = if structural_insufficient {
        RoundOutcome::InsufficientData
    } else {
        let o = outcome_from_metrics(&metrics);
        match o {
            RoundOutcome::Gain => reasons.push(
                "Ortalama FPS ve 1% low birlikte güvenilir kazanç gösteriyor.".into(),
            ),
            RoundOutcome::Regression => reasons.push(
                "En az bir birincil metrikte (ortalama FPS veya 1% low) güvenilir gerileme var."
                    .into(),
            ),
            RoundOutcome::Ambiguous => reasons.push(
                "Ortalama FPS ve 1% low birlikte güvenilir kazanç/gerileme göstermiyor; GA sıfırı içeriyor veya etki MDE/eşik altında.".into(),
            ),
            RoundOutcome::InsufficientData => {
                reasons.push("Metrikler için yeterli veri yok.".into())
            }
        }
        o
    };

    Ok(RoundAnalysis {
        round,
        runs_total: metas.len(),
        runs_valid: valid.len(),
        baseline_runs,
        candidate_runs,
        order_ok,
        order_note,
        runs,
        excluded,
        metrics,
        outcome,
        reasons,
    })
}

fn verification_issues(primary: &RoundMeta, verify: &RoundMeta) -> Vec<String> {
    let mut issues = Vec::new();
    if primary.game != verify.game {
        issues.push(format!("oyun ('{}' ≠ '{}')", primary.game, verify.game));
    }
    if primary.appid != verify.appid {
        issues.push("appid".into());
    }
    if primary.scene != verify.scene {
        issues.push("sahne".into());
    }
    if primary.settings_hash != verify.settings_hash {
        issues.push("ayarlar".into());
    }
    if primary.resolution != verify.resolution {
        issues.push("çözünürlük".into());
    }
    if (primary.mangohud_log_interval_ms - verify.mangohud_log_interval_ms).abs() > 1e-9 {
        issues.push("MangoHud log aralığı".into());
    }
    if (primary.warmup_cut_s - verify.warmup_cut_s).abs() > 1e-9 {
        issues.push("ısınma kesimi".into());
    }
    if (primary.min_effect_pct - verify.min_effect_pct).abs() > 1e-9 {
        issues.push("anlamlılık eşiği".into());
    }
    if primary.versions != verify.versions {
        let mut keys: Vec<String> = primary
            .versions
            .keys()
            .chain(verify.versions.keys())
            .filter(|k| primary.versions.get(*k) != verify.versions.get(*k))
            .cloned()
            .collect();
        keys.sort();
        keys.dedup();
        issues.push(format!("sürümler ({})", keys.join(", ")));
    }
    issues
}

/// Birincil turu ve varsa ayrı doğrulama turunu analiz edip nihai kararı üretir.
pub fn build_report(
    primary_id: &str,
    verification_id: Option<&str>,
) -> Result<ComparisonReport, BenchError> {
    if let Some(v) = verification_id {
        if v == primary_id {
            return err("Doğrulama turu birincil turdan farklı olmalı.");
        }
    }
    let primary = analyze_round(primary_id)?;
    let verification = match verification_id {
        Some(id) => Some(analyze_round(id)?),
        None => None,
    };
    let mut reasons: Vec<String> = Vec::new();
    let final_decision = if primary.outcome == RoundOutcome::InsufficientData {
        reasons
            .push("Birincil tur istatistiksel olarak yetersiz; önce eksikleri tamamlayın.".into());
        FinalDecision::InsufficientData
    } else if let Some(verify) = &verification {
        let issues = verification_issues(&primary.round, &verify.round);
        if !issues.is_empty() {
            reasons.push(format!(
                "Doğrulama turu birincil turla uyuşmuyor: {}.",
                issues.join(", ")
            ));
            FinalDecision::Ambiguous
        } else {
            match verify.outcome {
                RoundOutcome::InsufficientData => {
                    reasons.push("Doğrulama turu istatistiksel olarak yetersiz.".into());
                    FinalDecision::InsufficientData
                }
                v_outcome => match (primary.outcome, v_outcome) {
                    (RoundOutcome::Gain, RoundOutcome::Gain) => {
                        reasons.push(
                            "Birincil ve doğrulama turları aynı yönde kazanç gösteriyor.".into(),
                        );
                        FinalDecision::ConfirmedGain
                    }
                    (RoundOutcome::Regression, RoundOutcome::Regression) => {
                        reasons.push(
                            "Birincil ve doğrulama turları aynı yönde gerileme gösteriyor.".into(),
                        );
                        FinalDecision::ConfirmedRegression
                    }
                    (p, v) => {
                        reasons.push(format!(
                            "Birincil tur '{}', doğrulama turu '{}' — iddia doğrulanamadı.",
                            p.label_tr(),
                            v.label_tr()
                        ));
                        FinalDecision::Ambiguous
                    }
                },
            }
        }
    } else {
        match primary.outcome {
            RoundOutcome::Gain | RoundOutcome::Regression => {
                reasons.push(
                    "Nihai iddia için ayrı bir doğrulama turu gerekli; baseline doğrulama turunda yeniden ölçülmeli."
                        .into(),
                );
                FinalDecision::VerificationRequired
            }
            RoundOutcome::Ambiguous => {
                reasons.push("Birincil turda güvenilir etki yok.".into());
                FinalDecision::Ambiguous
            }
            RoundOutcome::InsufficientData => FinalDecision::InsufficientData,
        }
    };
    Ok(ComparisonReport {
        primary,
        verification,
        final_decision,
        reasons,
    })
}

fn format_round_section(title: &str, a: &RoundAnalysis) -> String {
    let mut out = String::new();
    out.push_str(&format!("{title}: {}\n", a.round.round_id));
    out.push_str(&format!(
        "  Oyun: {} | Sahne: {} | Ayarlar: {} (sha256: {})\n",
        a.round.game, a.round.scene, a.round.settings, a.round.settings_hash
    ));
    if let Some(res) = &a.round.resolution {
        out.push_str(&format!("  Çözünürlük: {res}\n"));
    }
    out.push_str(&format!(
        "  Koşular: {} geçerli / {} toplam | baseline {} | candidate {} | sıra: {}\n",
        a.runs_valid,
        a.runs_total,
        a.baseline_runs,
        a.candidate_runs,
        if a.order_ok {
            "dönüşümlü ✓"
        } else {
            "GEÇERSİZ ✗"
        }
    ));
    out.push_str(&format!(
        "  MangoHud: log aralığı {:.1} ms | ısınma kesimi {:.1} sn | eşik {:.2}% | sürümler: {}\n",
        a.round.mangohud_log_interval_ms,
        a.round.warmup_cut_s,
        a.round.min_effect_pct,
        a.round
            .versions
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    if !a.excluded.is_empty() {
        out.push_str("  Dışlanan koşular:\n");
        for e in &a.excluded {
            out.push_str(&format!(
                "    - {} ({}): {}\n",
                e.run_id,
                e.phase.as_str(),
                e.reason
            ));
        }
    }
    if !a.runs.is_empty() {
        out.push_str("  Koşu tablosu:\n");
        out.push_str(
            "    Sıra  Faz        Ort. FPS   1% low   0.1% low   Süre(sn)  Örnek  Uyarı\n",
        );
        for r in &a.runs {
            out.push_str(&format!(
                "    {:>4}  {:<9} {:>9.2} {:>8.2} {:>9.2} {:>9.2} {:>6}  {}\n",
                r.order_index,
                r.phase.as_str(),
                r.avg_fps,
                r.low_1_fps,
                r.low_01_fps,
                r.duration_s,
                r.samples,
                if r.warnings.is_empty() {
                    "-".to_string()
                } else {
                    r.warnings.join("; ")
                }
            ));
        }
    }
    if !a.metrics.is_empty() {
        out.push_str("  Metrik karşılaştırması:\n");
        out.push_str("    Metrik                 Temel      Aday      Fark%   %95 GA               CV%    MDE%   Gerekli%  Karar\n");
        for m in &a.metrics {
            out.push_str(&format!(
                "    {:<22} {:>9.2} {:>9.2} {:>+8.2}  [{:>+7.2}, {:>+7.2}] {:>6.2} {:>6.2} {:>9.2}  {}\n",
                m.label,
                m.baseline_mean,
                m.candidate_mean,
                m.effect_pct,
                m.ci_low_pct,
                m.ci_high_pct,
                m.baseline_cv_pct,
                m.mde_pct,
                m.required_effect_pct,
                m.decision.label_tr()
            ));
        }
        out.push_str(
            "    Not: 0.1% low yalnızca bilgi amaçlıdır; nihai karar ortalama FPS ve 1% low'a dayanır.\n",
        );
    }
    out.push_str(&format!("  Tur sonucu: {}\n", a.outcome.label_tr()));
    for r in &a.reasons {
        out.push_str(&format!("    - {r}\n"));
    }
    out
}

impl ComparisonReport {
    pub fn format_text(&self) -> String {
        let line = "=".repeat(72);
        let mut out = String::new();
        out.push_str(&format!("Oyunmodu 1. Aşama — Kıyaslama Raporu\n{line}\n"));
        out.push_str(&format_round_section("Birincil tur", &self.primary));
        if let Some(v) = &self.verification {
            out.push('\n');
            out.push_str(&format_round_section("Doğrulama turu", v));
        }
        out.push('\n');
        out.push_str(&format!(
            "Nihai sonuç: {}\n",
            self.final_decision.label_tr()
        ));
        for r in &self.reasons {
            out.push_str(&format!("  - {r}\n"));
        }
        out.push_str(
            "\nYöntem: En az 7 koşu/faz, dönüşümlü sıra, kare/zaman ağırlıklı istatistikler, baseline\n\
değişkenliğinden türetilen bootstrap %95 GA ve MDE; nihai iddia ayrı doğrulama turu ister.\n\
0.1% low tek başına karar dayanağı değildir. Hiçbir sistem ayarı değiştirilmedi.\n",
        );
        out
    }

    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }
}

// ---------------------------------------------------------------------------
// Testler
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::{EnvGuard, TEST_ENV_LOCK};

    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "abrek-oyunmodu-bench-{}-{}-{}",
            std::process::id(),
            label,
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn frame_csv(avg_ft_ms: f64, jitter_ms: f64, n: usize) -> String {
        let mut out = String::from("fps,frametime,cpu_load,gpu_load,elapsed\n");
        for i in 0..n {
            let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
            let ft = avg_ft_ms + sign * jitter_ms;
            let elapsed = (i as f64 + 1.0) * avg_ft_ms / 1000.0;
            out.push_str(&format!(
                "{:.4},{:.4},20.0,50.0,{:.6}\n",
                1000.0 / ft,
                ft,
                elapsed
            ));
        }
        out
    }

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"The quick brown fox jumps over the lazy dog"),
            "d7a8fbb307d7809469ca9abcb0082e4f8d5651e46d3cdb762d02d0bf37c9e592"
        );
    }

    #[test]
    fn frame_mode_uses_time_weighted_stats_and_warmup() {
        // 4 satır: 8, 10, 20, 10 ms. Isınma 0.015 sn -> ilk iki satır (elapsed 0.008, 0.018)?
        // elapsed değerleri doğrudan verilir: 0.0, 0.010, 0.020, 0.030.
        let text = "fps,frametime,cpu_load,gpu_load,elapsed\n\
125,8.0,10,40,0.0\n100,10.0,20,50,0.010\n50,20.0,30,60,0.020\n100,10.0,40,70,0.030\n";
        let st = parse_log_bytes(text.as_bytes(), "test.csv", 0.0, 0.0).unwrap();
        assert_eq!(st.samples, 4);
        assert_eq!(st.weighting, "frame");
        // Aritmetik FPS ortalaması 93.75 değil; 1000 / mean(12ms) = 83.33
        assert!((st.avg_frametime_ms - 12.0).abs() < 1e-9);
        assert!((st.avg_fps - 1000.0 / 12.0).abs() < 1e-9);
        assert!((st.low_1_fps - 1000.0 / 20.0).abs() < 1e-9);
        assert!((st.p50_frametime_ms - 10.0).abs() < 1e-9);
        assert!((st.p99_frametime_ms - 20.0).abs() < 1e-9);
        // elapsed aralığı: 0.030 - 0.0
        assert!((st.duration_s - 0.03).abs() < 1e-9);
        assert_eq!(st.elapsed_span_s, Some(0.03));
        assert!(
            (st.cpu_load.unwrap() - (10.0 * 8.0 + 20.0 * 10.0 + 30.0 * 20.0 + 40.0 * 10.0) / 48.0)
                .abs()
                < 1e-9
        );
        assert_eq!(
            st.header,
            vec!["fps", "frametime", "cpu_load", "gpu_load", "elapsed"]
        );

        let warm = parse_log_bytes(text.as_bytes(), "test.csv", 0.015, 0.0).unwrap();
        assert_eq!(warm.samples, 2);
        assert_eq!(warm.warmup_dropped, 2);
        assert!((warm.avg_fps - 1000.0 / 15.0).abs() < 1e-9);
        assert!((warm.duration_s - 0.010).abs() < 1e-9);
    }

    #[test]
    fn time_mode_weights_by_elapsed_and_quoted_decimal_comma() {
        // Virgül ayırıcı + tırnaklı ondalık virgül; iki zaman aralığı:
        // 0-1.0 sn: 10 ms (100 fps), 1.0-2.0 sn: 30 ms (33.3 fps)
        // Zaman ağırlıklı ort. ft = 20 ms -> 50 fps (satır ortalaması 66.7 değil).
        // İlk satır 1 sn, ikinci satır 1 sn, üçüncü satır 2 sn ağırlık alır: [1, 1, 2] sn.
        // Zaman ağırlıklı ort. ft = (10 + 10 + 30*2) / 4 = 20 ms -> 50 fps.
        let text = "\"fps\",\"frametime\",\"elapsed\"\n\"100,0\",\"10,0\",\"0,0\"\n\"100,0\",\"10,0\",\"1,0\"\n\"33,3\",\"30,0\",\"3,0\"\n";
        let st = parse_log_bytes(text.as_bytes(), "t.csv", 0.0, 1000.0).unwrap();
        assert_eq!(st.weighting, "time");
        assert!((st.avg_frametime_ms - 20.0).abs() < 1e-6);
        assert!((st.avg_fps - 50.0).abs() < 1e-6);
        // en yavaş %1 zaman dilimi: 30 ms'lik satırın ağırlığı 2 sn; hedef 0.04 sn -> 30 ms
        assert!((st.low_1_fps - 1000.0 / 30.0).abs() < 1e-6);
        assert!((st.duration_s - 3.0).abs() < 1e-9);
    }

    #[test]
    fn missing_or_bad_frametime_warns_instead_of_silent_fallback() {
        let no_ft = "fps,elapsed\n100,0.0\n50,0.5\n";
        let st = parse_log_bytes(no_ft.as_bytes(), "", 0.0, 0.0).unwrap();
        assert!(st.frametime_derived);
        assert!(st
            .warnings
            .iter()
            .any(|w| w.contains("frametime sütunu yok")));
        assert!((st.avg_frametime_ms - 15.0).abs() < 1e-9);

        let bad_rows = "fps,frametime,elapsed\n100,10.0,0.0\nbozuk,veri,0.1\n80,12.5,0.2\n";
        let st2 = parse_log_bytes(bad_rows.as_bytes(), "", 0.0, 0.0).unwrap();
        assert_eq!(st2.samples, 2);
        assert_eq!(st2.skipped_rows, 1);
        assert!(st2.warnings.iter().any(|w| w.contains("geçersiz fps")));

        let bad_ft = "fps,frametime,elapsed\n100,bozuk,0.0\n50,20.0,0.1\n";
        let st3 = parse_log_bytes(bad_ft.as_bytes(), "", 0.0, 0.0).unwrap();
        assert!(st3.frametime_derived);
        assert!(st3
            .warnings
            .iter()
            .any(|w| w.contains("geçersiz frametime")));
    }

    #[test]
    fn warmup_requires_elapsed_and_invalid_params_error() {
        let no_elapsed = "fps,frametime\n100,10.0\n";
        assert!(parse_log_bytes(no_elapsed.as_bytes(), "", 1.0, 0.0)
            .unwrap_err()
            .0
            .contains("elapsed"));
        assert!(parse_log_bytes(no_elapsed.as_bytes(), "", -1.0, 0.0).is_err());
        assert!(parse_log_bytes(no_elapsed.as_bytes(), "", 0.0, -5.0).is_err());
        assert!(parse_log_bytes(b"", "", 0.0, 0.0).is_err());
    }

    #[test]
    fn zero_difference_noise_is_ambiguous_and_injected_shift_is_detected() {
        let base = [100.0, 100.4, 99.8, 100.1, 99.9, 100.2, 99.7];
        let cand_noise = [100.1, 99.9, 100.2, 99.8, 100.0, 100.1, 99.9];
        let m = compare_metric("avg_fps", "Ortalama FPS", &base, &cand_noise, 1.0);
        assert_eq!(m.decision, MetricDecision::Ambiguous, "{m:?}");
        assert!(m.ci_low_pct < 0.0 && m.ci_high_pct > 0.0);

        let cand_gain: Vec<f64> = base.iter().map(|v| v * 1.08).collect();
        let g = compare_metric("avg_fps", "Ortalama FPS", &base, &cand_gain, 1.0);
        assert_eq!(g.decision, MetricDecision::Gain, "{g:?}");
        assert!(g.ci_low_pct > 0.0);
        assert!(g.effect_pct > g.required_effect_pct);

        let cand_loss: Vec<f64> = base.iter().map(|v| v * 0.92).collect();
        let l = compare_metric("avg_fps", "Ortalama FPS", &base, &cand_loss, 1.0);
        assert_eq!(l.decision, MetricDecision::Regression, "{l:?}");
    }

    #[test]
    fn repeated_zero_effect_noise_is_overwhelmingly_ambiguous() {
        let mut rng = SplitMix64(0x1234_5678_9ABC_DEF0);
        let uniform = |rng: &mut SplitMix64| -> f64 { (rng.next() as f64 / u64::MAX as f64) - 0.5 };
        let mut ambiguous = 0usize;
        let total = 40usize;
        for _ in 0..total {
            let base: Vec<f64> = (0..MIN_RUNS_PER_PHASE)
                .map(|_| 100.0 + uniform(&mut rng) * 0.8)
                .collect();
            let cand: Vec<f64> = (0..MIN_RUNS_PER_PHASE)
                .map(|_| 100.0 + uniform(&mut rng) * 0.8)
                .collect();
            let m = compare_metric("avg_fps", "Ortalama FPS", &base, &cand, 1.0);
            if m.decision == MetricDecision::Ambiguous {
                ambiguous += 1;
            }
        }
        assert!(
            ambiguous * 100 >= total * 95,
            "sıfır farklı {total} veri setinde yalnızca {ambiguous} tanesi belirsiz çıktı"
        );
    }

    #[test]
    fn insufficient_or_out_of_order_runs_are_rejected() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("order");
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", tmp.to_string_lossy().to_string())]);
        let new = NewRound {
            id: "order-test".into(),
            game: "cs2".into(),
            appid: Some(730),
            scene: "test".into(),
            settings: "ayar".into(),
            resolution: Some("1920x1080".into()),
            extra_versions: vec![("surucu".into(), "test".into())],
            log_interval_ms: 0.0,
            log_duration_s: None,
            warmup_cut_s: 0.0,
            min_effect_pct: 1.0,
            notes: None,
        };
        start_round(&new).unwrap();
        let log = tmp.join("a.csv");
        fs::write(&log, frame_csv(10.0, 0.01, 40)).unwrap();
        for _ in 0..3 {
            add_run("order-test", Phase::Baseline, &log).unwrap();
        }
        let a = analyze_round("order-test").unwrap();
        assert!(!a.order_ok);
        assert_eq!(a.outcome, RoundOutcome::InsufficientData);
        assert!(a.reasons.iter().any(|r| r.contains("dönüşümlü")));
        assert!(a.reasons.iter().any(|r| r.contains("Yetersiz")));
        // Aynı tur adı yeniden oluşturulamaz.
        assert!(start_round(&new).is_err());
        let _ = fs::remove_dir_all(&tmp);
    }

    fn make_round(id: &str, settings: &str, base_ft: f64, cand_ft: f64, tmp: &Path) -> RoundMeta {
        let new = NewRound {
            id: id.into(),
            game: "cs2".into(),
            appid: Some(730),
            scene: "awp_map bot".into(),
            settings: settings.into(),
            resolution: Some("1920x1080".into()),
            extra_versions: vec![("surucu".into(), "test-1".into())],
            log_interval_ms: 0.0,
            log_duration_s: None,
            warmup_cut_s: 0.0,
            min_effect_pct: 1.0,
            notes: None,
        };
        let meta = start_round(&new).unwrap();
        for i in 0..(MIN_RUNS_PER_PHASE * 2) {
            let phase = if i % 2 == 0 {
                Phase::Baseline
            } else {
                Phase::Candidate
            };
            let ft = match phase {
                Phase::Baseline => base_ft,
                Phase::Candidate => cand_ft,
            };
            let jitter = match i % 3 {
                0 => 0.02,
                1 => -0.02,
                _ => 0.01,
            };
            let path = tmp.join(format!("{id}-{i}.csv"));
            fs::write(&path, frame_csv(ft + jitter, 0.005, 60)).unwrap();
            add_run(id, phase, &path).unwrap();
        }
        meta
    }

    #[test]
    fn archive_workflow_requires_verification_and_confirms_same_direction() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("workflow");
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", tmp.to_string_lossy().to_string())]);
        make_round("cs2-primary", "ayar-a", 8.0, 7.4, &tmp);
        let a = analyze_round("cs2-primary").unwrap();
        assert_eq!(a.runs_valid, 14, "{:?}", a.reasons);
        assert!(a.order_ok, "{:?}", a.order_note);
        assert_eq!(a.baseline_runs, 7);
        assert_eq!(a.candidate_runs, 7);
        assert_eq!(a.outcome, RoundOutcome::Gain, "{:?}", a.metrics);
        let report = build_report("cs2-primary", None).unwrap();
        assert_eq!(report.final_decision, FinalDecision::VerificationRequired);

        // Ayrı doğrulama turu (aynı meta, yeni baseline + candidate ölçümleri)
        make_round("cs2-verify", "ayar-a", 8.0, 7.42, &tmp);
        let report2 = build_report("cs2-primary", Some("cs2-verify")).unwrap();
        assert_eq!(report2.final_decision, FinalDecision::ConfirmedGain);
        let text = report2.format_text();
        assert!(text.contains("DOĞRULANDI: kazanç"));
        assert!(text.contains("0.1% low"));
        let json = report2.to_json_pretty();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["final_decision"], "confirmed_gain");
        assert_eq!(v["primary"]["metrics"][0]["metric"], "avg_fps");

        // Uyuşmayan ayarlarla doğrulama doğrulanamaz.
        make_round("cs2-other", "ayar-b", 8.0, 7.4, &tmp);
        let report3 = build_report("cs2-primary", Some("cs2-other")).unwrap();
        assert_eq!(report3.final_decision, FinalDecision::Ambiguous);
        assert!(report3.reasons.iter().any(|r| r.contains("uyuşmuyor")));
        // Aynı tur doğrulama olarak verilemez.
        assert!(build_report("cs2-primary", Some("cs2-primary")).is_err());

        let listed = list_rounds().unwrap();
        assert!(listed.iter().any(|r| r.round_id == "cs2-primary"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn tampered_log_is_excluded_and_add_rejects_bad_csv() {
        let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = temp_dir("tamper");
        let _guard = EnvGuard::set(&[("ABREK_STATE_DIR", tmp.to_string_lossy().to_string())]);
        let new = NewRound {
            id: "tamper-test".into(),
            game: "cs2".into(),
            appid: None,
            scene: "s".into(),
            settings: "a".into(),
            resolution: None,
            extra_versions: vec![],
            log_interval_ms: 0.0,
            log_duration_s: None,
            warmup_cut_s: 0.0,
            min_effect_pct: 1.0,
            notes: None,
        };
        start_round(&new).unwrap();
        let bad = tmp.join("bad.csv");
        fs::write(&bad, "a,b\n1,2\n").unwrap();
        assert!(add_run("tamper-test", Phase::Baseline, &bad).is_err());
        assert_eq!(load_run_metas("tamper-test").unwrap().len(), 0);

        let good = tmp.join("good.csv");
        fs::write(&good, frame_csv(8.0, 0.01, 30)).unwrap();
        add_run("tamper-test", Phase::Baseline, &good).unwrap();
        let run_log = round_dir("tamper-test")
            .unwrap()
            .join("runs/0001-baseline/log.csv");
        fs::write(&run_log, frame_csv(7.0, 0.01, 30)).unwrap();
        let a = analyze_round("tamper-test").unwrap();
        assert_eq!(a.excluded.len(), 1);
        assert!(a.excluded[0].reason.contains("SHA-256"));
        assert!(a.reasons.iter().any(|r| r.contains("dışlandı")));
        let _ = fs::remove_dir_all(&tmp);
    }
}
