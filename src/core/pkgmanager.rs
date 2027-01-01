use crate::core::privops::PrivCommand;
use regex::Regex;
use std::process::Command;

#[derive(Debug, Clone, Default)]
pub struct Package {
    pub name: String,
    pub version: String,
    pub description: String,
    pub size: String,
}

fn pkg_name_re() -> Regex {
    Regex::new(r"^[A-Za-z0-9][A-Za-z0-9@+._:-]*$").unwrap()
}

pub fn validate_pkg_names(names: &[String]) -> Result<Vec<String>, String> {
    let re = pkg_name_re();
    let mut out = Vec::new();
    for n in names {
        let n = n.trim().to_string();
        if !re.is_match(&n) {
            return Err(format!("geçersiz paket adı: {:?}", n));
        }
        out.push(n);
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PkgKind {
    Pacman,
    Apt,
    Dnf,
    Zypper,
}

#[derive(Debug, Clone)]
pub struct PackageManager {
    pub kind: PkgKind,
}

impl PackageManager {
    pub fn detect() -> Result<Self, String> {
        if which::which("pacman").is_ok() {
            return Ok(Self {
                kind: PkgKind::Pacman,
            });
        }
        if which::which("apt").is_ok() {
            return Ok(Self { kind: PkgKind::Apt });
        }
        if which::which("dnf").is_ok() {
            return Ok(Self { kind: PkgKind::Dnf });
        }
        if which::which("zypper").is_ok() {
            return Ok(Self {
                kind: PkgKind::Zypper,
            });
        }
        Err("Desteklenen bir paket yöneticisi bulunamadı.".into())
    }

    pub fn name(&self) -> &'static str {
        match self.kind {
            PkgKind::Pacman => "pacman",
            PkgKind::Apt => "apt",
            PkgKind::Dnf => "dnf",
            PkgKind::Zypper => "zypper",
        }
    }

    pub fn list_installed(&self) -> Vec<Package> {
        match self.kind {
            PkgKind::Pacman => self.list_pacman(),
            PkgKind::Apt => self.list_apt(),
            PkgKind::Dnf | PkgKind::Zypper => self.list_rpm(),
        }
    }

    fn list_pacman(&self) -> Vec<Package> {
        let out = Command::new("pacman")
            .arg("-Qi")
            .env("LC_ALL", "C")
            .env("LANG", "C")
            .env("LANGUAGE", "C")
            .output();
        let out = match out {
            Ok(o) => String::from_utf8_lossy(&o.stdout).to_string(),
            Err(_) => return Vec::new(),
        };
        let mut pkgs = Vec::new();
        let mut cur_name = String::new();
        let mut cur_ver = String::new();
        let mut cur_desc = String::new();
        let mut cur_size = String::new();
        let mut has = false;
        for line in out.lines() {
            if line.trim().is_empty() {
                if has {
                    pkgs.push(Package {
                        name: cur_name.clone(),
                        version: cur_ver.clone(),
                        description: cur_desc.clone(),
                        size: cur_size.clone(),
                    });
                    cur_name.clear();
                    cur_ver.clear();
                    cur_desc.clear();
                    cur_size.clear();
                    has = false;
                }
                continue;
            }
            if let Some((k, v)) = line.split_once(':') {
                let k = k.trim();
                let v = v.trim().to_string();
                match k {
                    "Name" => {
                        cur_name = v;
                        has = true;
                    }
                    "Version" => cur_ver = v,
                    "Description" => cur_desc = v,
                    "Installed Size" => cur_size = v,
                    _ => {}
                }
            }
        }
        if has {
            pkgs.push(Package {
                name: cur_name,
                version: cur_ver,
                description: cur_desc,
                size: cur_size,
            });
        }
        pkgs
    }

    fn list_apt(&self) -> Vec<Package> {
        let out = Command::new("dpkg-query")
            .args([
                "-W",
                "-f=${Package}\t${Version}\t${Installed-Size}\t${binary:Summary}\n",
            ])
            .output();
        let out = match out {
            Ok(o) => String::from_utf8_lossy(&o.stdout).to_string(),
            Err(_) => return Vec::new(),
        };
        let mut pkgs = Vec::new();
        for line in out.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() >= 4 {
                pkgs.push(Package {
                    name: parts[0].into(),
                    version: parts[1].into(),
                    description: parts[3].into(),
                    size: format!("{} KB", parts[2]),
                });
            }
        }
        pkgs
    }

    fn list_rpm(&self) -> Vec<Package> {
        let out = Command::new("rpm")
            .args([
                "-qa",
                "--qf",
                "%{NAME}\t%{VERSION}-%{RELEASE}\t%{SIZE}\t%{SUMMARY}\n",
            ])
            .output();
        let out = match out {
            Ok(o) => String::from_utf8_lossy(&o.stdout).to_string(),
            Err(_) => return Vec::new(),
        };
        let mut pkgs = Vec::new();
        for line in out.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() >= 4 {
                let kb: u64 = parts[2].parse::<u64>().unwrap_or(0) / 1024;
                pkgs.push(Package {
                    name: parts[0].into(),
                    version: parts[1].into(),
                    description: parts[3].into(),
                    size: format!("{} KB", kb),
                });
            }
        }
        pkgs
    }

    pub fn remove_command(
        &self,
        names: &[String],
        purge: bool,
        cascade: bool,
    ) -> Result<PrivCommand, String> {
        let pkgs = validate_pkg_names(names)?;
        match self.kind {
            PkgKind::Pacman => {
                let mut flags = String::from("R");
                if purge {
                    flags.push_str("ns");
                }
                if cascade {
                    flags.push('c');
                }
                let mut argv = vec![
                    "sudo".into(),
                    "pacman".into(),
                    format!("-{}", flags),
                    "--noconfirm".into(),
                ];
                argv.extend(pkgs.clone());
                Ok(PrivCommand::new(
                    argv,
                    vec![serde_json::json!({
                        "op":"pkg_remove","packages":pkgs,"purge":purge,"cascade":cascade
                    })],
                ))
            }
            PkgKind::Apt => {
                let action = if purge { "purge" } else { "remove" };
                let ops = vec![serde_json::json!({
                    "op":"pkg_remove","packages":pkgs,"purge":purge,"cascade":cascade
                })];
                if cascade {
                    // Paket adları argv olarak kalır; shell yalnızca sabit autoremove zincirini çalıştırır.
                    let mut argv: Vec<String> = vec![
                        "sudo".into(),
                        "sh".into(),
                        "-c".into(),
                        "apt-get \"$@\" && apt-get autoremove --purge -y".into(),
                        "sh".into(),
                        action.into(),
                        "-y".into(),
                    ];
                    argv.extend(pkgs);
                    return Ok(PrivCommand::new(argv, ops));
                }
                let mut argv = vec!["sudo".into(), "apt-get".into(), action.into(), "-y".into()];
                argv.extend(pkgs);
                Ok(PrivCommand::new(argv, ops))
            }
            PkgKind::Dnf => {
                let mut argv = vec!["sudo".into(), "dnf".into(), "remove".into(), "-y".into()];
                argv.extend(pkgs.clone());
                Ok(PrivCommand::new(
                    argv,
                    vec![serde_json::json!({
                        "op":"pkg_remove","packages":pkgs,"purge":purge,"cascade":cascade
                    })],
                ))
            }
            PkgKind::Zypper => {
                let mut argv = vec![
                    "sudo".into(),
                    "zypper".into(),
                    "--non-interactive".into(),
                    "remove".into(),
                    "--clean-deps".into(),
                ];
                argv.extend(pkgs.clone());
                Ok(PrivCommand::new(
                    argv,
                    vec![serde_json::json!({
                        "op":"pkg_remove","packages":pkgs,"purge":purge,"cascade":cascade
                    })],
                ))
            }
        }
    }

    pub fn why_depends_command(&self, name: &str) -> Result<Vec<String>, String> {
        let name = validate_pkg_names(&[name.to_string()])?.remove(0);
        Ok(match self.kind {
            PkgKind::Pacman => vec!["pactree".into(), "-r".into(), name],
            PkgKind::Apt => vec![
                "apt-cache".into(),
                "rdepends".into(),
                "--installed".into(),
                name,
            ],
            PkgKind::Dnf => vec![
                "dnf".into(),
                "repoquery".into(),
                "--installed".into(),
                "--whatrequires".into(),
                name,
            ],
            PkgKind::Zypper => vec![
                "zypper".into(),
                "search".into(),
                "--requires-pkg".into(),
                name,
            ],
        })
    }

    pub fn preview_remove(&self, names: &[String], cascade: bool) -> (bool, Vec<String>, String) {
        if self.kind != PkgKind::Pacman {
            return (false, Vec::new(), "Not supported".into());
        }
        let flags = if cascade { "Rscp" } else { "Rsp" };
        let mut cmd = Command::new("pacman");
        cmd.arg(format!("-{}", flags))
            .arg("--print")
            .arg("--print-format")
            .arg("%n");
        for n in names {
            cmd.arg(n);
        }
        let out = match cmd.output() {
            Ok(o) => o,
            Err(e) => return (false, Vec::new(), e.to_string()),
        };
        let ok = out.status.success();
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        let list = if ok {
            stdout
                .lines()
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect()
        } else {
            Vec::new()
        };
        (
            ok,
            list,
            if ok {
                stdout
            } else {
                format!("{}{}", stderr, stdout)
            },
        )
    }

    pub fn autoremove_command(&self) -> PrivCommand {
        match self.kind {
            PkgKind::Pacman => {
                let out = Command::new("pacman").args(["-Qdtq"]).output();
                let names: Vec<String> = out
                    .ok()
                    .map(|o| {
                        String::from_utf8_lossy(&o.stdout)
                            .split_whitespace()
                            .map(|s| s.to_string())
                            .collect()
                    })
                    .unwrap_or_default();
                if names.is_empty() {
                    return PrivCommand::new(vec!["true".into()], vec![]);
                }
                let mut argv = vec![
                    "sudo".into(),
                    "pacman".into(),
                    "-Rns".into(),
                    "--noconfirm".into(),
                ];
                argv.extend(names);
                PrivCommand::new(argv, vec![serde_json::json!({"op":"pkg_autoremove"})])
            }
            PkgKind::Apt => PrivCommand::new(
                vec![
                    "sudo".into(),
                    "apt-get".into(),
                    "autoremove".into(),
                    "--purge".into(),
                    "-y".into(),
                ],
                vec![serde_json::json!({"op":"pkg_autoremove"})],
            ),
            PkgKind::Dnf => PrivCommand::new(
                vec![
                    "sudo".into(),
                    "dnf".into(),
                    "autoremove".into(),
                    "-y".into(),
                ],
                vec![serde_json::json!({"op":"pkg_autoremove"})],
            ),
            PkgKind::Zypper => PrivCommand::new(
                vec![
                    "sudo".into(),
                    "zypper".into(),
                    "--non-interactive".into(),
                    "remove".into(),
                    "--clean-deps".into(),
                    "--auto-orphans".into(),
                ],
                vec![serde_json::json!({"op":"pkg_autoremove"})],
            ),
        }
    }

    pub fn clean_cache_command(&self) -> PrivCommand {
        match self.kind {
            PkgKind::Pacman => PrivCommand::new(
                vec![
                    "sudo".into(),
                    "pacman".into(),
                    "-Sc".into(),
                    "--noconfirm".into(),
                ],
                vec![serde_json::json!({"op":"pkg_clean_cache"})],
            ),
            PkgKind::Apt => PrivCommand::new(
                vec!["sudo".into(), "apt-get".into(), "clean".into()],
                vec![serde_json::json!({"op":"pkg_clean_cache"})],
            ),
            PkgKind::Dnf => PrivCommand::new(
                vec!["sudo".into(), "dnf".into(), "clean".into(), "all".into()],
                vec![serde_json::json!({"op":"pkg_clean_cache"})],
            ),
            PkgKind::Zypper => PrivCommand::new(
                vec!["sudo".into(), "zypper".into(), "clean".into(), "-a".into()],
                vec![serde_json::json!({"op":"pkg_clean_cache"})],
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_package_names_are_accepted() {
        let out = validate_pkg_names(&[
            "gimp".into(),
            "lib32-foo".into(),
            "python3.12".into(),
            "x@y+z".into(),
        ])
        .unwrap();
        assert_eq!(out, vec!["gimp", "lib32-foo", "python3.12", "x@y+z"]);
    }

    #[test]
    fn shell_metacharacters_are_rejected() {
        for bad in [
            "x; rm -rf /",
            "$(whoami)",
            "a b",
            "`id`",
            "-rf",
            "../../etc/passwd",
            "",
        ] {
            assert!(
                validate_pkg_names(&[bad.to_string()]).is_err(),
                "reddedilmeliydi: {bad:?}"
            );
        }
    }

    #[test]
    fn pacman_remove_command_is_argv_without_shell() {
        let pm = PackageManager {
            kind: PkgKind::Pacman,
        };
        let cmd = pm.remove_command(&["gimp".into()], true, true).unwrap();
        assert_eq!(cmd.argv[0], "sudo");
        assert_eq!(cmd.argv[1], "pacman");
        assert!(!cmd.argv[..2].iter().any(|a| a == "sh"));
        assert!(cmd.argv.contains(&"gimp".to_string()));
        assert!(cmd.argv.contains(&"-Rns".to_string()) || cmd.argv.iter().any(|a| a == "-Rnsc"));
        assert_eq!(cmd.ops.len(), 1);
        assert_eq!(cmd.ops[0]["op"], "pkg_remove");
        assert_eq!(cmd.ops[0]["packages"][0], "gimp");
        assert_eq!(cmd.ops[0]["purge"], true);
        assert_eq!(cmd.ops[0]["cascade"], true);
    }

    #[test]
    fn apt_cascade_keeps_names_as_argv() {
        let pm = PackageManager { kind: PkgKind::Apt };
        let cmd = pm.remove_command(&["gimp".into()], false, true).unwrap();
        assert!(cmd.argv.contains(&"gimp".to_string()));
        let joined = cmd.argv.join(" ");
        assert!(!joined.contains("gimp; "));
        assert!(joined.contains("apt-get autoremove --purge -y"));
        // Paket adları shell betiğine gömülmez, yalnızca argv olarak geçer.
        assert!(!cmd.argv[3].contains("gimp"));
        assert_eq!(cmd.ops[0]["purge"], false);
        assert_eq!(cmd.ops[0]["cascade"], true);

        let plain = pm.remove_command(&["gimp".into()], true, false).unwrap();
        assert_eq!(plain.argv, vec!["sudo", "apt-get", "purge", "-y", "gimp"]);
    }

    #[test]
    fn autoremove_commands_have_no_shell_substitution() {
        for kind in [PkgKind::Pacman, PkgKind::Apt, PkgKind::Dnf, PkgKind::Zypper] {
            let pm = PackageManager { kind };
            let cmd = pm.autoremove_command();
            let joined = cmd.argv.join(" ");
            assert!(!joined.contains("$("), "{kind:?}: {joined}");
        }
        // Pacman dışındakiler her zaman helper op'u taşır.
        let apt = PackageManager { kind: PkgKind::Apt }.autoremove_command();
        assert_eq!(apt.ops[0]["op"], "pkg_autoremove");
    }

    #[test]
    fn clean_cache_commands_carry_helper_ops() {
        for (kind, expect_bin) in [
            (PkgKind::Pacman, "pacman"),
            (PkgKind::Apt, "apt-get"),
            (PkgKind::Dnf, "dnf"),
            (PkgKind::Zypper, "zypper"),
        ] {
            let pm = PackageManager { kind };
            let cmd = pm.clean_cache_command();
            assert_eq!(cmd.argv[0], "sudo");
            assert_eq!(cmd.argv[1], expect_bin);
            assert_eq!(cmd.ops[0]["op"], "pkg_clean_cache");
        }
    }

    #[test]
    fn why_depends_and_preview_validate_names() {
        let pm = PackageManager {
            kind: PkgKind::Pacman,
        };
        let argv = pm.why_depends_command("gimp").unwrap();
        assert_eq!(argv, vec!["pactree", "-r", "gimp"]);
        assert!(pm.why_depends_command("gimp; id").is_err());
        // preview_remove yalnızca pacman'de desteklenir; geçersiz isimde pacman çalıştırılmaz.
        let (ok, _, _) =
            PackageManager { kind: PkgKind::Apt }.preview_remove(&["gimp".into()], false);
        assert!(!ok);
    }
}
