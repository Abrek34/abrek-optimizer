use super::helpers::{has, safe_word};
use crate::core::privops::PrivCommand;

fn sw(v: &str, allow: &str) -> String {
    safe_word(v, allow).unwrap_or_else(|_| {
        v.chars()
            .filter(|c| c.is_ascii_alphanumeric() || "-_.:".contains(*c))
            .collect()
    })
}

pub fn cmd_set_governor(g: &str) -> PrivCommand {
    let g = sw(g, r"[A-Za-z0-9_-]+");
    PrivCommand::new(
        vec![
            "sudo".into(),
            "cpupower".into(),
            "frequency-set".into(),
            "-g".into(),
            g.clone(),
        ],
        vec![serde_json::json!({"op":"governor","value":g})],
    )
}
pub fn cmd_set_epp(epp: &str) -> PrivCommand {
    let epp = sw(epp, r"[A-Za-z0-9_-]+");
    let script = format!("for f in /sys/devices/system/cpu/cpu*/cpufreq/energy_performance_preference; do echo {e} | sudo tee \"$f\" >/dev/null; done && echo 'EPP -> {e}'", e=epp);
    PrivCommand::new(
        vec!["bash".into(), "-lc".into(), script],
        vec![serde_json::json!({"op":"epp","value":epp})],
    )
}
pub fn cmd_power_profile(profile: &str) -> PrivCommand {
    let profile = sw(profile, r"[A-Za-z0-9_-]+");
    PrivCommand::new(
        vec!["powerprofilesctl".into(), "set".into(), profile],
        vec![],
    )
}
pub fn cmd_sysctl(kv: &[(&str, &str)], persist: bool) -> PrivCommand {
    // Değerleri beyaz listeyle temizle (Python tarafındaki _safe_word karşılığı).
    let kv: Vec<(String, String)> = kv
        .iter()
        .map(|(k, v)| {
            (
                sw(k, r"[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)*"),
                sw(v, r"[A-Za-z0-9_.:+/-]+"),
            )
        })
        .collect();
    let mut ops_vals = serde_json::Map::new();
    for (k, v) in &kv {
        ops_vals.insert(k.clone(), serde_json::json!(v));
    }
    let ops = vec![serde_json::json!({"op":"sysctl","values":ops_vals,"persist":persist})];
    if !persist {
        let runtime = kv
            .iter()
            .map(|(k, v)| format!("sudo sysctl -w {}={}", k, v))
            .collect::<Vec<_>>()
            .join(" && ");
        return PrivCommand::new(vec!["bash".into(), "-lc".into(), runtime], ops);
    }
    let mut body = String::new();
    for (k, v) in &kv {
        body.push_str(&format!(
            "key=\"{k}\"; val=\"{v}\"; if ! grep -q \"^${{key}}[[:space:]]*=\" \"$bk\" 2>/dev/null; then prev=\"$(sysctl -n \"$key\" 2>/dev/null || true)\"; [ -n \"$prev\" ] && printf '%s = %s\\n' \"$key\" \"$prev\" | sudo tee -a \"$bk\" >/dev/null; fi; grep -v \"^${{key}}[[:space:]]*=\" \"$f\" 2>/dev/null | sudo tee \"$f.tmp\" >/dev/null 2>&1 || true; sudo mv \"$f.tmp\" \"$f\" 2>/dev/null || true; printf '%s = %s\\n' \"$key\" \"$val\" | sudo tee -a \"$f\" >/dev/null; sudo sysctl -w \"${{key}}=${{val}}\" >/dev/null\n"
        ));
    }
    let script = format!("set -e\nf=/etc/sysctl.d/99-abrekoptimizer.conf\nbk=/etc/sysctl.d/99-abrekoptimizer.bak\nsudo touch \"$f\" \"$bk\"\n{}echo 'Ayarlar $f dosyasına kaydedildi (eski değerler $bk içinde yedeklendi).'", body);
    PrivCommand::new(vec!["bash".into(), "-lc".into(), script], ops)
}
pub fn cmd_set_swappiness(value: i32, persist: bool) -> PrivCommand {
    cmd_sysctl(&[("vm.swappiness", &value.to_string())], persist)
}
pub fn cmd_enable_bbr(persist: bool) -> PrivCommand {
    cmd_sysctl(
        &[
            ("net.core.default_qdisc", "fq"),
            ("net.ipv4.tcp_congestion_control", "bbr"),
        ],
        persist,
    )
}
pub fn cmd_set_thp(mode: &str) -> PrivCommand {
    let mode = sw(mode, r"[A-Za-z0-9_-]+");
    let script = format!(
        "echo {m} | sudo tee /sys/kernel/mm/transparent_hugepage/enabled >/dev/null",
        m = mode
    );
    PrivCommand::new(
        vec!["bash".into(), "-lc".into(), script],
        vec![serde_json::json!({"op":"thp","mode":mode})],
    )
}
fn qdbus_bin() -> &'static str {
    if has("qdbus6") {
        "qdbus6"
    } else {
        "qdbus"
    }
}
fn kwrite_bin() -> &'static str {
    if has("kwriteconfig6") {
        "kwriteconfig6"
    } else {
        "kwriteconfig5"
    }
}
pub fn cmd_kwin_compositor_suspend() -> PrivCommand {
    let qd = qdbus_bin();
    let script = format!("if [ \"$XDG_SESSION_TYPE\" = wayland ]; then echo 'UYARI: Wayland oturumunda compositor kapatılamaz (zorunlu). AllowTearing veya VRR ile düşük gecikme elde edebilirsiniz.'; else {qd} org.kde.KWin /Compositor org.kde.kwin.Compositing.suspend && echo 'Compositor askıya alındı.'; fi");
    PrivCommand::new(vec!["bash".into(), "-lc".into(), script], vec![])
}
pub fn cmd_kwin_compositor_resume() -> PrivCommand {
    let qd = qdbus_bin();
    PrivCommand::new(vec!["bash".into(),"-lc".into(),format!("{qd} org.kde.KWin /Compositor org.kde.kwin.Compositing.resume && echo 'Compositor geri açıldı.'")], vec![])
}
pub fn cmd_kwin_allow_tearing(enable: bool) -> PrivCommand {
    let val = if enable { "true" } else { "false" };
    let qd = qdbus_bin();
    let kwc = kwrite_bin();
    PrivCommand::new(vec!["bash".into(),"-lc".into(),format!("{kwc} --file kwinrc --group Compositing --key AllowTearing {val} && {qd} org.kde.KWin /KWin reconfigure && echo 'AllowTearing -> {val}'")], vec![])
}
pub fn cmd_kwin_latency_policy(policy: &str) -> PrivCommand {
    let policy = sw(policy, r"[A-Za-z0-9_-]+");
    let qd = qdbus_bin();
    let kwc = kwrite_bin();
    PrivCommand::new(vec!["bash".into(),"-lc".into(),format!("{kwc} --file kwinrc --group Compositing --key LatencyPolicy {p} && {qd} org.kde.KWin /KWin reconfigure && echo 'LatencyPolicy -> {p}'", p=policy)], vec![])
}
pub fn cmd_amd_x3d_mode(mode: &str, sysfs_path: &str) -> PrivCommand {
    let mode = sw(mode, r"[A-Za-z0-9_-]+");
    let op_path = if !sysfs_path.is_empty()
        && regex::Regex::new(
            r"^/sys/(?:bus/platform|bus/wmi)/drivers/amd_x3d_vcache/[A-Za-z0-9_.:-]+/amd_x3d_mode$",
        )
        .unwrap()
        .is_match(sysfs_path)
    {
        Some(sysfs_path.to_string())
    } else {
        None
    };
    let ops = vec![serde_json::json!({"op":"x3d","mode":mode,"path":op_path})];
    if !sysfs_path.is_empty() {
        let script = format!(
            "echo {m} | sudo tee {p} >/dev/null && echo 'AMD x3d -> {m}'",
            m = mode,
            p = shlex_quote(sysfs_path)
        );
        return PrivCommand::new(vec!["bash".into(), "-lc".into(), script], ops);
    }
    let script = format!("found=0; for f in /sys/bus/platform/drivers/amd_x3d_vcache/*/amd_x3d_mode /sys/bus/wmi/drivers/amd_x3d_vcache/*/amd_x3d_mode; do [ -e \"$f\" ] || continue; echo {m} | sudo tee \"$f\" >/dev/null; found=1; done; [ $found = 1 ] && echo 'AMD x3d -> {m}' || echo 'AMD 3D V-Cache sysfs bulunamadı.'", m=mode);
    PrivCommand::new(vec!["bash".into(), "-lc".into(), script], ops)
}
pub fn cmd_nvidia_max_perf() -> PrivCommand {
    PrivCommand::new(vec!["bash".into(),"-lc".into(),"nvidia-settings -a '[gpu:0]/GPUPowerMizerMode=1' -a '[gpu:0]/GpuPowerMizerDefaultMode=1' 2>&1 | tail -3".into()], vec![])
}
pub fn cmd_amd_gpu_perf_level(level: &str) -> PrivCommand {
    let level = sw(level, r"[A-Za-z0-9_-]+");
    let script = format!("for f in /sys/class/drm/card*/device/power_dpm_force_performance_level; do echo {l} | sudo tee \"$f\" >/dev/null 2>&1 || true; done && echo 'AMD GPU -> {l}'", l=level);
    PrivCommand::new(
        vec!["bash".into(), "-lc".into(), script],
        vec![serde_json::json!({"op":"amd_gpu_level","level":level})],
    )
}
pub fn cmd_scx_set_scheduler(name: &str, mode: &str) -> PrivCommand {
    let name = sw(name, r"[A-Za-z0-9_-]+");
    let mode = sw(mode, r"[A-Za-z0-9_-]+");
    let script = format!(
        r#"sudo tee /etc/scx_loader.toml >/dev/null <<'EOF'
default_sched = "{name}"
default_mode = "Gaming"

[scheds.{name}]
auto_mode = []
gaming_mode = ["-m", "performance"]
lowlatency_mode = []
powersave_mode = []
EOF
sudo systemctl enable --now scx_loader.service
sudo systemctl restart scx_loader.service
sleep 1
echo
echo "Aktif scheduler:"
cat /sys/kernel/sched_ext/root/ops 2>/dev/null || echo "(scheduler henüz yüklenmedi)"
systemctl status scx_loader.service --no-pager | head -5
"#
    );
    PrivCommand::new(
        vec!["bash".into(), "-lc".into(), script],
        vec![serde_json::json!({"op":"scx_set","name":name,"mode":mode})],
    )
}
pub fn cmd_scx_restart() -> PrivCommand {
    cmd_scx_restart_with(None)
}

/// scx_loader'ı önceki yapılandırmayla yeniden başlatır. `enabled`:
/// `Some(true)` servisi etkinleştirip başlatır, `Some(false)` etkinleştirmeden
/// başlatır, `None` eski davranıştır (etkinleştir + başlat).
pub fn cmd_scx_restart_with(enabled: Option<bool>) -> PrivCommand {
    let enable = match enabled {
        Some(false) => "sudo systemctl restart scx_loader.service",
        _ => "sudo systemctl enable --now scx_loader.service && sudo systemctl restart scx_loader.service",
    };
    let script = format!(
        "{enable} && sleep 1 && echo 'scx_loader yeniden başlatıldı.' && (cat /sys/kernel/sched_ext/root/ops 2>/dev/null || echo '(scheduler henüz yüklenmedi)')"
    );
    let op = match enabled {
        Some(v) => serde_json::json!({"op":"scx_restart","enabled":v}),
        None => serde_json::json!({"op":"scx_restart"}),
    };
    PrivCommand::new(vec!["bash".into(), "-lc".into(), script], vec![op])
}

pub fn cmd_scx_stop() -> PrivCommand {
    cmd_scx_stop_with(None)
}

/// scx scheduler'ı durdurur. `enabled`: `Some(true)` servis etkin kalır
/// (durdurulur, enable korunur), `Some(false)`/`None` servis kapatılır.
pub fn cmd_scx_stop_with(enabled: Option<bool>) -> PrivCommand {
    let service = match enabled {
        Some(true) => "sudo systemctl stop scx_loader.service 2>/dev/null; sudo systemctl enable scx_loader.service 2>/dev/null",
        _ => "sudo systemctl disable --now scx_loader.service 2>/dev/null",
    };
    let script = format!(
        "{service}; for s in scx_bpfland scx_lavd scx_rusty scx_rustland scx_flash; do sudo pkill -x $s 2>/dev/null; done; echo 'scx kapatıldı.'"
    );
    let op = match enabled {
        Some(v) => serde_json::json!({"op":"scx_stop","enabled":v}),
        None => serde_json::json!({"op":"scx_stop"}),
    };
    PrivCommand::new(vec!["bash".into(), "-lc".into(), script], vec![op])
}
pub fn cmd_enable_service(unit: &str, now: bool) -> PrivCommand {
    let unit = sw(unit, r"[A-Za-z0-9_.:@-]+");
    let mut argv = vec!["sudo".into(), "systemctl".into(), "enable".into()];
    if now {
        argv.push("--now".into());
    }
    argv.push(unit.clone());
    PrivCommand::new(
        argv,
        vec![serde_json::json!({"op":"service","unit":unit,"action":"enable","now":now})],
    )
}
pub fn cmd_disable_service(unit: &str) -> PrivCommand {
    let unit = sw(unit, r"[A-Za-z0-9_.:@-]+");
    PrivCommand::new(
        vec![
            "sudo".into(),
            "systemctl".into(),
            "disable".into(),
            "--now".into(),
            unit.clone(),
        ],
        vec![serde_json::json!({"op":"service","unit":unit,"action":"disable","now":true})],
    )
}
pub fn cmd_pipewire_rt() -> PrivCommand {
    let user = std::env::var("USER").unwrap_or_else(|_| "user".into());
    let user = sw(&user, r"[A-Za-z_][A-Za-z0-9_.-]*");
    let script = format!("sudo tee /etc/security/limits.d/95-pipewire-rt.conf >/dev/null <<'EOF'\n@audio   - rtprio     95\n@audio   - memlock    unlimited\n@audio   - nice       -19\nEOF\nsudo gpasswd -a {u} audio 2>/dev/null || true\nsystemctl --user restart pipewire pipewire-pulse wireplumber 2>/dev/null || true\necho 'PipeWire RT yapılandırıldı. Yeniden oturum açmanız önerilir.'", u=user);
    PrivCommand::new(
        vec!["bash".into(), "-lc".into(), script],
        vec![serde_json::json!({"op":"pipewire_rt","user":user})],
    )
}
pub fn cmd_setup_zram() -> PrivCommand {
    let install = if has("pacman") {
        "sudo pacman -S --needed --noconfirm zram-generator"
    } else if has("apt-get") {
        "sudo apt-get install -y systemd-zram-generator"
    } else if has("dnf") {
        "sudo dnf install -y zram-generator"
    } else if has("zypper") {
        "sudo zypper --non-interactive install systemd-zram-generator"
    } else {
        return PrivCommand::new(
            vec![
                "bash".into(),
                "-lc".into(),
                "echo 'zram-generator için desteklenen paket yöneticisi bulunamadı.'".into(),
            ],
            vec![],
        );
    };
    let script = format!("{install} && \\\nsudo mkdir -p /etc/systemd && \\\nsudo tee /etc/systemd/zram-generator.conf >/dev/null <<'EOF'\n[zram0]\nzram-size = ram / 2\ncompression-algorithm = lz4\nEOF\nsudo systemctl daemon-reload && \\\nsudo systemctl start systemd-zram-setup@zram0.service && \\\necho 'zram kuruldu:' && zramctl");
    PrivCommand::new(
        vec!["bash".into(), "-lc".into(), script],
        vec![serde_json::json!({"op":"zram_setup"})],
    )
}
pub fn cmd_revert_sysctl() -> PrivCommand {
    let script = "f=/etc/sysctl.d/99-abrekoptimizer.conf; bk=/etc/sysctl.d/99-abrekoptimizer.bak\nif [ -s \"$bk\" ]; then\n  while IFS='=' read -r key val; do\n    key=$(echo \"$key\" | xargs); val=$(echo \"$val\" | xargs)\n    [ -n \"$key\" ] && sudo sysctl -w \"${key}=${val}\" >/dev/null 2>&1 || true\n  done < \"$bk\"\n  sudo rm -f \"$bk\"; removed=1\nfi\nif [ -f \"$f\" ]; then sudo rm -f \"$f\"; removed=1; fi\nif [ -n \"${removed:-}\" ]; then\n  echo 'Abrek Optimizer sysctl ayarları geri alındı; orijinal runtime değerleri yeniden uygulandı.'\nelse\n  echo 'Geri alınacak ayar yok.'\nfi";
    PrivCommand::new(
        vec!["bash".into(), "-lc".into(), script.into()],
        vec![serde_json::json!({"op":"sysctl_revert"})],
    )
}
/// Snapshot'taki özgün sistem yapılandırmasını geri yazar (içerik yoksa siler).
pub fn cmd_restore_config(file: &str, content: Option<&str>) -> PrivCommand {
    let file = sw(file, r"[a-z_]+");
    let path = match file.as_str() {
        "scx_loader" => "/etc/scx_loader.toml",
        "zram_generator" => "/etc/systemd/zram-generator.conf",
        "pipewire_rt" => "/etc/security/limits.d/95-pipewire-rt.conf",
        _ => "",
    };
    let script = match (path.is_empty(), content) {
        (true, _) => "true".to_string(),
        (false, Some(c)) => format!(
            "sudo mkdir -p \"$(dirname '{path}')\" && printf '%s' {} | sudo tee '{path}' >/dev/null",
            shlex_quote(c),
            path = path
        ),
        (false, None) => format!("sudo rm -f '{path}'", path = path),
    };
    let op_content = match content {
        Some(c) => serde_json::json!(c),
        None => serde_json::Value::Null,
    };
    PrivCommand::new(
        vec!["bash".into(), "-lc".into(), script],
        vec![serde_json::json!({
            "op": "config_restore",
            "file": file,
            "exists": content.is_some(),
            "content": op_content,
        })],
    )
}
pub fn cmd_show_sysctl_diff() -> PrivCommand {
    let script = "echo '=== /etc/sysctl.d/99-abrekoptimizer.conf ==='; [ -f /etc/sysctl.d/99-abrekoptimizer.conf ] && cat /etc/sysctl.d/99-abrekoptimizer.conf || echo '(yok)'; echo; echo '=== Aktif kritik değerler ==='; for k in vm.swappiness vm.max_map_count net.ipv4.tcp_congestion_control net.core.default_qdisc kernel.sched_autogroup_enabled; do echo \"$k = $(sysctl -n $k 2>/dev/null)\"; done";
    PrivCommand::new(vec!["bash".into(), "-lc".into(), script.into()], vec![])
}
pub fn install_packages_command(pkgs: &[String]) -> PrivCommand {
    let names: Vec<String> = pkgs
        .iter()
        .map(|p| sw(p, r"[A-Za-z0-9][A-Za-z0-9@+._:-]*"))
        .collect();
    let ops = vec![serde_json::json!({"op":"pkg_install","packages":names})];
    if has("pacman") {
        let mut argv = vec![
            "sudo".into(),
            "pacman".into(),
            "-S".into(),
            "--needed".into(),
            "--noconfirm".into(),
        ];
        argv.extend(names);
        return PrivCommand::new(argv, ops);
    }
    if has("apt-get") || has("apt") {
        let mut argv = vec![
            "sudo".into(),
            "apt-get".into(),
            "install".into(),
            "-y".into(),
        ];
        argv.extend(names);
        return PrivCommand::new(argv, ops);
    }
    if has("dnf") {
        let mut argv = vec!["sudo".into(), "dnf".into(), "install".into(), "-y".into()];
        argv.extend(names);
        return PrivCommand::new(argv, ops);
    }
    if has("zypper") {
        let mut argv = vec![
            "sudo".into(),
            "zypper".into(),
            "--non-interactive".into(),
            "install".into(),
        ];
        argv.extend(names);
        return PrivCommand::new(argv, ops);
    }
    PrivCommand::new(
        vec!["echo".into(), "Paket yöneticisi bulunamadı".into()],
        vec![],
    )
}
fn shlex_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::privops::command_ops;

    fn has_forbidden(s: &str) -> bool {
        s.contains(';') || s.contains('`') || s.contains("$(") || s.contains('\n')
    }

    #[test]
    fn injection_attempts_are_neutralized_in_ops_and_argv() {
        let gov = cmd_set_governor("performance; reboot");
        assert!(!has_forbidden(gov.argv.last().unwrap()));
        assert_eq!(gov.ops[0]["value"], *gov.argv.last().unwrap());

        let epp = cmd_set_epp("performance; reboot");
        assert!(!epp.argv[2].contains("performance; reboot"));
        assert!(!has_forbidden(epp.ops[0]["value"].as_str().unwrap()));

        let pp = cmd_power_profile("performance; id");
        assert_eq!(pp.argv.len(), 3);
        assert!(!has_forbidden(&pp.argv[2]));
        assert!(pp.ops.is_empty());

        let thp = cmd_set_thp("always; id");
        assert!(!has_forbidden(thp.ops[0]["mode"].as_str().unwrap()));
        assert!(!thp.argv[2].contains("always; id"));

        let svc = cmd_enable_service("foo.service; reboot", true);
        assert!(!has_forbidden(&svc.argv[4]));
        assert_eq!(svc.ops[0]["unit"], svc.argv[4]);
        let dis = cmd_disable_service("$(id)");
        assert!(!has_forbidden(&dis.argv[4]));
        assert!(!dis.argv[4].contains('$'));

        let scx = cmd_scx_set_scheduler("scx_bpfland; reboot", "gaming");
        assert!(!has_forbidden(scx.ops[0]["name"].as_str().unwrap()));
        assert_eq!(scx.ops[0]["mode"], "gaming");

        let amd = cmd_amd_gpu_perf_level("high`id`");
        assert!(!has_forbidden(amd.ops[0]["level"].as_str().unwrap()));
        assert!(!amd.argv[2].contains("high`id`"));
    }

    #[test]
    fn sysctl_validates_and_builds_runtime_and_persist() {
        let runtime = cmd_sysctl(&[("vm.swappiness", "10")], false);
        assert_eq!(runtime.argv[0], "bash");
        assert_eq!(runtime.argv[2], "sudo sysctl -w vm.swappiness=10");
        assert_eq!(runtime.ops[0]["op"], "sysctl");
        assert_eq!(runtime.ops[0]["values"]["vm.swappiness"], "10");
        assert_eq!(runtime.ops[0]["persist"], false);

        let persist = cmd_sysctl(&[("vm.swappiness", "10")], true);
        let script = &persist.argv[2];
        assert!(script.contains("f=/etc/sysctl.d/99-abrekoptimizer.conf"));
        assert!(script.contains("bk=/etc/sysctl.d/99-abrekoptimizer.bak"));
        assert!(script.contains("key=\"vm.swappiness\"; val=\"10\""));
        assert_eq!(persist.ops[0]["persist"], true);

        let bad_key = cmd_sysctl(&[("vm.swappiness; rm -rf /", "10")], false);
        let key = bad_key.ops[0]["values"]
            .as_object()
            .unwrap()
            .keys()
            .next()
            .unwrap();
        assert!(!key.contains(';') && !key.contains(' ') && !key.contains('/'));

        let bad_val = cmd_sysctl(&[("vm.swappiness", "10; reboot")], false);
        let val = bad_val.ops[0]["values"]["vm.swappiness"].as_str().unwrap();
        assert!(!val.contains(';') && !val.contains(' '));
        assert_eq!(val, "10reboot");
        assert!(!bad_val.argv[2].contains("; reboot"));
    }

    #[test]
    fn swappiness_and_bbr_helper_commands() {
        let sw = cmd_set_swappiness(10, true);
        assert_eq!(sw.ops[0]["values"]["vm.swappiness"], "10");
        let bbr = cmd_enable_bbr(true);
        assert_eq!(bbr.ops[0]["values"]["net.core.default_qdisc"], "fq");
        assert_eq!(
            bbr.ops[0]["values"]["net.ipv4.tcp_congestion_control"],
            "bbr"
        );
    }

    #[test]
    fn x3d_quotes_sysfs_path_and_validates_op_path() {
        let cmd = cmd_amd_x3d_mode("cache", "/sys/path with space/f");
        assert!(
            cmd.argv[2].contains("'/sys/path with space/f'"),
            "{}",
            cmd.argv[2]
        );
        assert!(cmd.ops[0]["path"].is_null());

        let valid = "/sys/bus/platform/drivers/amd_x3d_vcache/x/amd_x3d_mode";
        let cmd = cmd_amd_x3d_mode("cache", valid);
        assert_eq!(cmd.ops[0]["path"], valid);
        assert!(cmd.argv[2].contains(&format!("'{valid}'")));

        let fallback = cmd_amd_x3d_mode("cache", "");
        assert!(fallback.argv[2]
            .contains("for f in /sys/bus/platform/drivers/amd_x3d_vcache/*/amd_x3d_mode"));
    }

    #[test]
    fn service_command_ok_variants() {
        let cmd = cmd_enable_service("power-profiles-daemon.service", true);
        assert_eq!(
            cmd.argv,
            vec![
                "sudo",
                "systemctl",
                "enable",
                "--now",
                "power-profiles-daemon.service"
            ]
        );
        assert_eq!(cmd.ops[0]["action"], "enable");
        assert_eq!(cmd.ops[0]["now"], true);

        let cmd = cmd_enable_service("ananicy-cpp.service", false);
        assert_eq!(
            cmd.argv,
            vec!["sudo", "systemctl", "enable", "ananicy-cpp.service"]
        );
        assert_eq!(cmd.ops[0]["now"], false);

        let cmd = cmd_disable_service("cups.service");
        assert_eq!(
            cmd.argv,
            vec!["sudo", "systemctl", "disable", "--now", "cups.service"]
        );
        assert_eq!(cmd.ops[0]["action"], "disable");
    }

    #[test]
    fn setup_zram_command_shape() {
        if !(has("pacman") || has("apt-get") || has("dnf") || has("zypper")) {
            return;
        }
        let cmd = cmd_setup_zram();
        assert_eq!(cmd.argv[0], "bash");
        let script = cmd.argv.last().unwrap();
        assert!(script.contains("zram-generator"), "{script}");
        assert!(
            script.contains("systemd-zram-setup@zram0.service"),
            "{script}"
        );
        assert_eq!(command_ops(&cmd)[0]["op"], "zram_setup");
    }

    #[test]
    fn install_packages_uses_argv_package_manager() {
        if !(has("pacman") || has("apt-get") || has("apt") || has("dnf") || has("zypper")) {
            return;
        }
        let cmd = install_packages_command(&["mangohud".into(), "gamemode".into()]);
        assert_eq!(cmd.ops[0]["op"], "pkg_install");
        assert_eq!(cmd.ops[0]["packages"][0], "mangohud");
        assert!(cmd.argv.contains(&"mangohud".to_string()));
        assert!(cmd.argv.contains(&"gamemode".to_string()));
    }

    #[test]
    fn revert_and_diff_commands_are_safe() {
        let rev = cmd_revert_sysctl();
        assert_eq!(rev.ops[0]["op"], "sysctl_revert");
        assert!(rev.argv[2].contains("99-abrekoptimizer.conf"));
        let diff = cmd_show_sysctl_diff();
        assert!(diff.ops.is_empty());
        assert!(diff.argv[2].contains("99-abrekoptimizer.conf"));
    }

    #[test]
    fn scx_restore_commands_preserve_enabled_state() {
        let default_restart = cmd_scx_restart();
        assert_eq!(default_restart.ops[0]["op"], "scx_restart");
        assert!(default_restart.ops[0].get("enabled").is_none());
        assert!(default_restart.argv[2].contains("enable --now"));

        let no_enable = cmd_scx_restart_with(Some(false));
        assert_eq!(no_enable.ops[0]["enabled"], false);
        assert!(!no_enable.argv[2].contains("enable --now"));
        assert!(no_enable.argv[2].contains("restart scx_loader.service"));

        let enabled = cmd_scx_restart_with(Some(true));
        assert_eq!(enabled.ops[0]["enabled"], true);
        assert!(enabled.argv[2].contains("enable --now"));

        let default_stop = cmd_scx_stop();
        assert_eq!(default_stop.ops[0]["op"], "scx_stop");
        assert!(default_stop.ops[0].get("enabled").is_none());
        assert!(default_stop.argv[2].contains("disable --now"));

        let keep_enabled = cmd_scx_stop_with(Some(true));
        assert_eq!(keep_enabled.ops[0]["enabled"], true);
        assert!(!keep_enabled.argv[2].contains("disable --now"));
        assert!(keep_enabled.argv[2].contains("systemctl stop scx_loader.service"));
        assert!(keep_enabled.argv[2].contains("systemctl enable scx_loader.service"));

        let disabled = cmd_scx_stop_with(Some(false));
        assert_eq!(disabled.ops[0]["enabled"], false);
        assert!(disabled.argv[2].contains("disable --now"));
    }
}
