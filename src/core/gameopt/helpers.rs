use std::fs;
use std::process::Command;

pub fn safe_word(v: &str, allow_re: &str) -> Result<String, String> {
    let re = regex::Regex::new(&format!("^(?:{})$", allow_re)).map_err(|e| e.to_string())?;
    let v2 = v.replace('-', "_");
    if re.is_match(&v2) {
        Ok(v.to_string())
    } else {
        Err(format!("unsafe value: '{}'", v))
    }
}

pub fn run(cmd: &[&str]) -> String {
    if cmd.is_empty() {
        return String::new();
    }
    let mut c = Command::new(cmd[0]);
    if cmd.len() > 1 {
        c.args(&cmd[1..]);
    }
    c.env("LC_ALL", "C").env("LANG", "C").env("LANGUAGE", "C");
    match c.output() {
        Ok(o) => {
            let mut s = String::from_utf8_lossy(&o.stdout).to_string();
            if !o.status.success() {
                let err = String::from_utf8_lossy(&o.stderr).to_string();
                if !err.is_empty() {
                    s.push('\n');
                    s.push_str(&err);
                }
            }
            s
        }
        Err(_) => String::new(),
    }
}

pub fn read(path: &str) -> String {
    fs::read_to_string(path)
        .unwrap_or_default()
        .trim()
        .to_string()
}

pub fn has(bin: &str) -> bool {
    which::which(bin).is_ok()
}

pub fn pkg_installed(name: &str) -> bool {
    if has("pacman") {
        return Command::new("pacman")
            .args(["-Q", name])
            .env("LC_ALL", "C")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
    }
    if has("dpkg-query") {
        return Command::new("dpkg-query")
            .args(["-W", "-f=${Status}", name])
            .env("LC_ALL", "C")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).starts_with("install ok installed"))
            .unwrap_or(false);
    }
    if has("rpm") {
        return Command::new("rpm")
            .args(["-q", name])
            .env("LC_ALL", "C")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
    }
    false
}

pub fn ppd_available_profiles() -> Vec<String> {
    let out = run(&["powerprofilesctl", "list"]);
    let mut profs = Vec::new();
    for line in out.lines() {
        let s = line.trim();
        if s.is_empty() {
            continue;
        }
        let starts_ok = s.starts_with('*')
            || s.starts_with(':')
            || s.chars().next().map(|c| c.is_alphabetic()).unwrap_or(false);
        let cleaned = s.trim_start_matches("* ").trim_start_matches(": ");
        let name = cleaned.split(':').next().unwrap_or("").trim();
        if ["performance", "balanced", "power-saver"].contains(&name)
            && starts_ok
            && !profs.iter().any(|p| p == name)
        {
            profs.push(name.to_string());
        }
    }
    profs
}

pub fn scx_basename(running: &str) -> String {
    let mut name = running.trim().to_lowercase();
    if let Some(stripped) = name.strip_prefix("scx_") {
        name = stripped.to_string();
    }
    name.split('_')
        .next()
        .unwrap_or("")
        .split(' ')
        .next()
        .unwrap_or("")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_word_matches_python_semantics() {
        assert_eq!(
            safe_word("performance", r"[A-Za-z0-9_-]+").unwrap(),
            "performance"
        );
        assert_eq!(
            safe_word("power-saver", r"[A-Za-z0-9_-]+").unwrap(),
            "power-saver"
        );
        assert_eq!(
            safe_word("scx_loader.service", r"[A-Za-z0-9_.:@-]+").unwrap(),
            "scx_loader.service"
        );
        assert!(safe_word("a b", r"[A-Za-z0-9_-]+").is_err());
        assert!(safe_word("$(whoami)", r"[A-Za-z0-9_-]+").is_err());
        assert!(safe_word("", r"[A-Za-z0-9_-]+").is_err());
        assert!(safe_word("a\nb", r"[A-Za-z0-9_-]+").is_err());
        let err = safe_word("x; rm -rf /", r"[A-Za-z0-9_-]+").unwrap_err();
        assert!(err.contains("unsafe value"));
    }

    #[test]
    fn scx_basename_strips_prefix_version_and_space() {
        assert_eq!(scx_basename("scx_bpfland"), "bpfland");
        assert_eq!(
            scx_basename("bpfland_1.1.4_x86_64_unknown_linux_gnu"),
            "bpfland"
        );
        assert_eq!(scx_basename("scx_lavd 1.0"), "lavd");
        assert_eq!(scx_basename(""), "");
        assert_eq!(scx_basename("SCX_Rusty"), "rusty");
    }
}
