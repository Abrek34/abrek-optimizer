//! Ortak XDG / uygulama dizinleri.
//!
//! Tüm yardımcılar ortam değişkenlerini her çağrıda okur; böylece testler ve
//! `ABREK_STATE_DIR` / `ABREK_CONFIG_DIR` geliştirme geçersiz kılmaları
//! çalışma zamanında etkili olur.

use std::path::PathBuf;

fn env_dir(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

pub fn home_dir() -> PathBuf {
    env_dir("HOME")
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn config_home() -> PathBuf {
    env_dir("XDG_CONFIG_HOME").unwrap_or_else(|| home_dir().join(".config"))
}

pub fn data_home() -> PathBuf {
    env_dir("XDG_DATA_HOME").unwrap_or_else(|| home_dir().join(".local/share"))
}

pub fn state_home() -> PathBuf {
    env_dir("XDG_STATE_HOME").unwrap_or_else(|| home_dir().join(".local/state"))
}

pub fn cache_home() -> PathBuf {
    env_dir("XDG_CACHE_HOME").unwrap_or_else(|| home_dir().join(".cache"))
}

/// Abrek Optimizer durum dizini (`~/.local/state/abrek`).
pub fn state_dir() -> PathBuf {
    if let Some(dir) = env_dir("ABREK_STATE_DIR") {
        return dir;
    }
    state_home().join("abrek")
}

/// Abrek Optimizer yapılandırma dizini (`~/.config/abrek`).
pub fn config_dir() -> PathBuf {
    if let Some(dir) = env_dir("ABREK_CONFIG_DIR") {
        return dir;
    }
    config_home().join("abrek")
}

#[cfg(test)]
pub(crate) static TEST_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
pub(crate) struct EnvGuard {
    saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
}

#[cfg(test)]
impl EnvGuard {
    /// Testlerde ortam değişkenlerini geçici olarak ayarlar; düşünce eski hâline döner.
    /// Çağıran taraf `TEST_ENV_LOCK` kilidini elinde tutmalıdır.
    pub(crate) fn set(vars: &[(&'static str, String)]) -> Self {
        let mut saved = Vec::new();
        for (k, v) in vars {
            saved.push((*k, std::env::var_os(k)));
            std::env::set_var(k, v);
        }
        Self { saved }
    }
}

#[cfg(test)]
impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (k, v) in self.saved.drain(..) {
            match v {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
    }
}
