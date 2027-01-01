//! Steam başlatma seçenekleri oluşturucu ve doğrulayıcı.
//!
//! Steam sözdizimi:
//!
//! ```text
//! [ORTAM=DEGER ...] [sarmalayıcılar ...] %command% [oyun argümanları ...]
//! ```
//!
//! * `%command%` yalnızca bir kez kullanılır ve oyun komutunun yerine geçer.
//! * Ortam değişkenleri sarmalayıcılardan önce, oyun argümanları `%command%`
//!   sonrasında yazılır.
//! * `gamescope` kullanıldığında kendi argümanları ve `--` ayırıcısı
//!   `%command%` öncesine girer; MangoHud bu durumda `--mangoapp` ile
//!   gamescope'un içine verilir.

use super::models::LaunchConfig;

/// Harf büyük/küçük duyarsız: NVIDIA'nın `__GL_13ebad` gibi değişkenleri küçük harf içerir.
pub const ENV_KEY_RE: &str = r"^[A-Za-z_][A-Za-z0-9_]*$";

/// Kanonik sarmalayıcı sırası (dıştan içe doğru).
pub const WRAPPER_ORDER: &[&str] = &[
    "prime-run",
    "game-performance",
    "gamemoderun",
    "mangohud",
    "gamescope",
];

pub fn is_known_wrapper(name: &str) -> bool {
    WRAPPER_ORDER.contains(&name)
}

const FORBIDDEN: &[char] = &['\n', '\r', '\0'];
const SAFE_VALUE_RE: &str = r"^[A-Za-z0-9_@%+=:,./-]+$";
const SHELL_OPS: &[&str] = &["|", "&&", "||", ";", "$(", "`", ">", "<"];

fn env_key_re() -> regex::Regex {
    regex::Regex::new(ENV_KEY_RE).expect("geçerli ortam anahtarı regex'i")
}

/// Steam launch options içinde boşluk/özel karakter içeren değeri tırnaklar.
pub fn quote_value(value: &str) -> String {
    if value.is_empty() {
        return "\"\"".to_string();
    }
    let safe = regex::Regex::new(SAFE_VALUE_RE).expect("geçerli güvenli değer regex'i");
    if safe.is_match(value) {
        return value.to_string();
    }
    // Çift tırnak içinde de anlam taşıyan $, `, \, " kaçırılır; ; | & vb. tırnak içinde korunur.
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('$', "\\$")
        .replace('`', "\\`");
    format!("\"{}\"", escaped)
}

fn check_env(key: &str, value: &str) -> Result<(), String> {
    if !env_key_re().is_match(key) {
        return Err(format!("geçersiz ortam değişkeni adı: '{}'", key));
    }
    if value.chars().any(|c| FORBIDDEN.contains(&c)) {
        return Err(format!("geçersiz ortam değişkeni değeri: '{}'", value));
    }
    Ok(())
}

/// LaunchConfig'i Steam launch options metnine çevirir.
///
/// `cfg.abrek_wrap` açıksa sarmalayıcıların en dışına `abrek-optimizer --game
/// <appid>` eklenir (oyun açılırken profil/tweak uygulanır, çıkışta geri alınır).
pub fn build_launch_options(cfg: &LaunchConfig, appid: Option<i64>) -> Result<String, String> {
    let mut wrapper_parts: Vec<String> = Vec::new();
    if cfg.abrek_wrap {
        let id = match appid {
            Some(a) if a > 0 => a,
            _ => return Err("Abrek sarmalayıcısı için pozitif Steam AppID gerekli".to_string()),
        };
        wrapper_parts.extend([
            "abrek-optimizer".to_string(),
            "--game".to_string(),
            id.to_string(),
        ]);
    }

    let mut env_parts: Vec<String> = Vec::new();
    for (key, value) in &cfg.env {
        check_env(key, value)?;
        env_parts.push(format!("{}={}", key, quote_value(value)));
    }

    let mut wrappers: Vec<String> = cfg.wrappers.clone();
    let unknown: Vec<&str> = wrappers
        .iter()
        .map(|s| s.as_str())
        .filter(|w| !is_known_wrapper(w))
        .collect();
    if !unknown.is_empty() {
        let mut sorted = unknown;
        sorted.sort_unstable();
        sorted.dedup();
        return Err(format!("bilinmeyen sarmalayıcı: {}", sorted.join(", ")));
    }

    let has = |set: &Vec<String>, name: &str| set.iter().any(|w| w == name);
    for w in WRAPPER_ORDER {
        if !has(&wrappers, w) {
            continue;
        }
        if *w == "gamescope" {
            wrapper_parts.push("gamescope".to_string());
            for arg in &cfg.gamescope_args {
                if arg.chars().any(|c| FORBIDDEN.contains(&c)) {
                    return Err("gamescope argümanı satır sonu içeremez".to_string());
                }
                if !arg.is_empty() {
                    wrapper_parts.push(quote_value(arg));
                }
            }
            if has(&wrappers, "mangohud") {
                wrapper_parts.push("--mangoapp".to_string());
                wrappers.retain(|x| x != "mangohud");
            }
            wrapper_parts.push("--".to_string());
        } else if *w == "mangohud" && has(&wrappers, "gamescope") {
            // gamescope'a --mangoapp olarak eklendi
            continue;
        } else {
            wrapper_parts.push((*w).to_string());
        }
    }

    let mut arg_parts: Vec<String> = Vec::new();
    for arg in &cfg.game_args {
        if arg.chars().any(|c| FORBIDDEN.contains(&c)) {
            return Err("oyun argümanı satır sonu içeremez".to_string());
        }
        if arg.is_empty() {
            continue;
        }
        arg_parts.push(quote_value(arg));
    }

    let mut parts: Vec<String> = Vec::new();
    parts.extend(env_parts);
    parts.extend(wrapper_parts);
    parts.push("%command%".to_string());
    parts.extend(arg_parts);
    Ok(parts.join(" "))
}

/// POSIX `shlex.split` benzeri basit belirteçleme (yalnızca doğrulama için).
fn shlex_split(input: &str) -> Result<Vec<String>, ()> {
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\n' | '\r' => {
                if in_token {
                    tokens.push(std::mem::take(&mut current));
                    in_token = false;
                }
            }
            '\'' => {
                in_token = true;
                let mut closed = false;
                for ch in chars.by_ref() {
                    if ch == '\'' {
                        closed = true;
                        break;
                    }
                    current.push(ch);
                }
                if !closed {
                    return Err(());
                }
            }
            '"' => {
                in_token = true;
                let mut closed = false;
                while let Some(ch) = chars.next() {
                    match ch {
                        '"' => {
                            closed = true;
                            break;
                        }
                        '\\' => match chars.next() {
                            Some(esc @ ('"' | '\\' | '$' | '`')) => current.push(esc),
                            Some(other) => {
                                current.push('\\');
                                current.push(other);
                            }
                            None => return Err(()),
                        },
                        other => current.push(other),
                    }
                }
                if !closed {
                    return Err(());
                }
            }
            '\\' => {
                in_token = true;
                match chars.next() {
                    Some(esc) => current.push(esc),
                    None => return Err(()),
                }
            }
            other => {
                in_token = true;
                current.push(other);
            }
        }
    }
    if in_token {
        tokens.push(current);
    }
    Ok(tokens)
}

/// Kullanıcı tarafından yazılmış/yapıştırılmış launch options'ı denetler.
///
/// Boş liste = geçerli. Hata mesajları Türkçe kaynak metinlerdir (i18n çevirir).
pub fn validate_launch(text: &str) -> Vec<String> {
    let mut issues: Vec<String> = Vec::new();
    let s = text.trim();
    if s.is_empty() {
        return vec!["Başlatma seçenekleri boş.".to_string()];
    }
    if s.chars().any(|c| FORBIDDEN.contains(&c)) {
        issues.push("Satır sonu karakteri içeremez.".to_string());
    }

    let count = s.matches("%command%").count();
    if count == 0 {
        issues.push("%command% eksik — Steam oyunu başlatamaz.".to_string());
        return issues;
    }
    if count > 1 {
        issues.push("%command% yalnızca bir kez kullanılmalı.".to_string());
    }

    let tokens = match shlex_split(s) {
        Ok(t) => t,
        Err(_) => {
            issues.push("Tırnaklar dengesiz veya kaçış hatalı.".to_string());
            return issues;
        }
    };

    // Kabuk boru hattı içeren gelişmiş reçetelerde (echo "%command%" | sed ... | sh)
    // önek tek tek ortam/sarmalayıcı olarak çözümlenemez; yalnızca temel denetimler geçerli.
    if SHELL_OPS.iter().any(|op| s.contains(op)) {
        return issues;
    }

    // %command% işaretine kadarki belirteçler ortam değişkeni veya bilinen sarmalayıcı olmalı.
    let mut prefix_tokens: Vec<&str> = Vec::new();
    for tok in &tokens {
        if tok.contains("%command%") {
            break;
        }
        prefix_tokens.push(tok.as_str());
    }

    let mut i = 0usize;
    while i < prefix_tokens.len() {
        let tok = prefix_tokens[i];
        if let Some((key, _)) = tok.split_once('=') {
            if env_key_re().is_match(key) {
                i += 1;
                continue;
            }
        }
        if tok == "abrek-optimizer" {
            let valid = i + 2 < prefix_tokens.len()
                && prefix_tokens[i + 1] == "--game"
                && !prefix_tokens[i + 2].is_empty()
                && prefix_tokens[i + 2].chars().all(|c| c.is_ascii_digit())
                && prefix_tokens[i + 2]
                    .parse::<i64>()
                    .map(|v| v > 0)
                    .unwrap_or(false);
            if !valid {
                issues.push(
                    "abrek-optimizer sarmalayıcısı 'abrek-optimizer --game <appid>' biçiminde olmalı."
                        .to_string(),
                );
                break;
            }
            i += 3;
            continue;
        }
        if is_known_wrapper(tok) {
            if tok == "gamescope" {
                // '--' ayırıcısına kadar gamescope argümanları serbesttir
                while i < prefix_tokens.len() && prefix_tokens[i] != "--" {
                    i += 1;
                }
                if i < prefix_tokens.len() {
                    i += 1; // '--' sonrası %command% gelmeli
                }
                continue;
            }
            i += 1;
            continue;
        }
        issues.push(format!(
            "%command% öncesinde tanınmayan öğe: '{}' — ortam değişkeni (KEY=VALUE) veya bilinen sarmalayıcı olmalı ({}).",
            tok,
            WRAPPER_ORDER.join(", ")
        ));
        break;
    }
    issues
}

/// Sarmalayıcıları kanonik sıraya dizer (bilinmeyenleri atar).
pub fn normalize_wrappers<I, S>(wrappers: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let chosen: Vec<String> = wrappers
        .into_iter()
        .map(|s| s.as_ref().to_string())
        .collect();
    WRAPPER_ORDER
        .iter()
        .filter(|w| chosen.iter().any(|c| c == *w))
        .map(|w| (*w).to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> LaunchConfig {
        LaunchConfig::default()
    }

    #[test]
    fn builder_order_quoting_and_gamescope() {
        let c = LaunchConfig {
            env: vec![
                ("LD_PRELOAD".into(), "".into()),
                ("SDL_VIDEODRIVER".into(), "wayland".into()),
            ],
            wrappers: vec!["mangohud".into(), "gamescope".into(), "gamemoderun".into()],
            game_args: vec!["+fps_max".into(), "0".into(), "-name".into(), "a b".into()],
            gamescope_args: vec![
                "-f".into(),
                "-W".into(),
                "2560".into(),
                "-H".into(),
                "1440".into(),
            ],
            abrek_wrap: false,
        };
        let text = build_launch_options(&c, None).unwrap();
        assert_eq!(
            text,
            "LD_PRELOAD=\"\" SDL_VIDEODRIVER=wayland gamemoderun gamescope -f -W 2560 -H 1440 --mangoapp -- %command% +fps_max 0 -name \"a b\""
        );
        assert!(validate_launch(&text).is_empty());
    }

    #[test]
    fn builder_without_gamescope_keeps_mangohud() {
        let c = LaunchConfig {
            wrappers: vec!["mangohud".into(), "gamemoderun".into()],
            game_args: vec!["-novid".into()],
            ..LaunchConfig::default()
        };
        assert_eq!(
            build_launch_options(&c, None).unwrap(),
            "gamemoderun mangohud %command% -novid"
        );
    }

    #[test]
    fn builder_abrek_wrap_and_escaping() {
        let c = LaunchConfig {
            env: vec![("KEY".into(), "a $b `c` \"d\" \\e".into())],
            wrappers: vec!["prime-run".into()],
            abrek_wrap: true,
            ..LaunchConfig::default()
        };
        let text = build_launch_options(&c, Some(730)).unwrap();
        assert_eq!(
            text,
            "KEY=\"a \\$b \\`c\\` \\\"d\\\" \\\\e\" abrek-optimizer --game 730 prime-run %command%"
        );
        assert!(validate_launch(&text).is_empty());
        assert!(build_launch_options(&c, None).is_err());
        assert!(build_launch_options(&c, Some(0)).is_err());
    }

    #[test]
    fn builder_rejects_invalid_input() {
        let with = |f: fn(&mut LaunchConfig)| {
            let mut c = cfg();
            f(&mut c);
            build_launch_options(&c, Some(730))
        };
        assert!(with(|c| c.wrappers = vec!["bilinmeyen".into()]).is_err());
        assert!(with(|c| c.env = vec![("1BAD".into(), "x".into())]).is_err());
        assert!(with(|c| c.game_args = vec!["a\nb".into()]).is_err());
        assert!(with(|c| {
            c.wrappers = vec!["gamescope".into()];
            c.gamescope_args = vec!["-f\n".into()];
        })
        .is_err());
        assert!(with(|c| c.env = vec![("KEY".into(), "a\nb".into())]).is_err());
    }

    #[test]
    fn validate_launch_issues() {
        assert!(!validate_launch("").is_empty());
        assert!(validate_launch("gamemoderun %command%").is_empty());
        assert!(!validate_launch("gamemoderun").is_empty());
        assert!(!validate_launch("%command% %command%").is_empty());
        assert!(!validate_launch("bilinmeyen-arac %command%").is_empty());
        assert!(validate_launch("KEY=1 gamemoderun %command%").is_empty());
        assert!(validate_launch("KEY=\"a b\" %command%").is_empty());
        assert!(!validate_launch("echo \"%command%\"").is_empty());
        let pipe = "PROTON_ENABLE_WAYLAND=1 gamemoderun echo \"%command%\" | sed 's/start_protected_game.exe/eldenring.exe/' | sh";
        assert!(validate_launch(pipe).is_empty());
        assert!(!validate_launch("abrek-optimizer --game 0 %command%").is_empty());
        assert!(validate_launch("abrek-optimizer --game 730 %command%").is_empty());
        assert!(validate_launch("gamescope -f -- %command%").is_empty());
    }

    #[test]
    fn normalize_wrappers_orders_and_drops_unknown() {
        let out = normalize_wrappers(["gamescope", "prime-run", "yok", "mangohud"]);
        assert_eq!(out, vec!["prime-run", "mangohud", "gamescope"]);
    }
}
