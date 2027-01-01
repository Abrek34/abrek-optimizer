//! PCI aygıtları ve `/proc/interrupts` analizi (salt okunur).
//!
//! Aşama 0'da GPU/USB/ses kesmelerini tanımak ve paylaşılan hatları
//! raporlamak için kullanılır. Kesme taşıma (6. aşama) burada yapılmaz.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "lowercase")]
pub enum IrqKind {
    Gpu,
    Usb,
    Audio,
    Storage,
    Network,
    Timer,
    Other,
}

impl IrqKind {
    pub const ALL: [IrqKind; 7] = [
        IrqKind::Gpu,
        IrqKind::Usb,
        IrqKind::Audio,
        IrqKind::Storage,
        IrqKind::Network,
        IrqKind::Timer,
        IrqKind::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            IrqKind::Gpu => "GPU",
            IrqKind::Usb => "USB",
            IrqKind::Audio => "Ses",
            IrqKind::Storage => "Depolama",
            IrqKind::Network => "Ağ",
            IrqKind::Timer => "Zamanlayıcı/IPI",
            IrqKind::Other => "Diğer",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IrqLine {
    /// Sayısal IRQ numarası; LOC/CAL/NMI gibi sözde kesmelerde `None`.
    pub irq: Option<u32>,
    pub name: String,
    pub labels: String,
    pub counts: Vec<u64>,
    pub total: u64,
    pub kinds: Vec<IrqKind>,
    pub pci: Option<String>,
}

impl IrqLine {
    pub fn primary_kind(&self) -> IrqKind {
        self.kinds.first().copied().unwrap_or(IrqKind::Other)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PciDevice {
    pub address: String,
    pub class_code: String,
    pub class_name: String,
    pub vendor_id: String,
    pub device_id: String,
    pub driver: Option<String>,
    pub irq: Option<u32>,
}

impl PciDevice {
    pub fn is_gpu(&self) -> bool {
        self.class_code
            .trim()
            .to_ascii_lowercase()
            .starts_with("0x03")
    }

    pub fn vendor_label(&self) -> String {
        vendor_name(&self.vendor_id)
    }

    pub fn kind(&self) -> Option<IrqKind> {
        pci_class_kind(&self.class_code)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IrqCategory {
    pub kind: IrqKind,
    pub total: u64,
    pub lines: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct IrqSnapshot {
    pub total_lines: usize,
    pub notable: Vec<IrqLine>,
    pub categories: Vec<IrqCategory>,
}

impl IrqSnapshot {
    pub fn category_total(&self, kind: IrqKind) -> u64 {
        self.categories
            .iter()
            .find(|c| c.kind == kind)
            .map(|c| c.total)
            .unwrap_or(0)
    }

    pub fn gpu_lines(&self) -> impl Iterator<Item = &IrqLine> {
        self.notable
            .iter()
            .filter(|l| l.kinds.contains(&IrqKind::Gpu))
    }
}

/// PCI sınıf kodunu (`0x030000`, `0x0c0330`, ...) kesme kategorisine eşler.
pub fn pci_class_kind(class_code: &str) -> Option<IrqKind> {
    let lower = class_code.trim().to_ascii_lowercase();
    let hex = lower.strip_prefix("0x").unwrap_or(&lower);
    if hex.len() < 4 {
        return None;
    }
    if hex.starts_with("03") {
        Some(IrqKind::Gpu)
    } else if hex.starts_with("0c03") {
        Some(IrqKind::Usb)
    } else if hex.starts_with("04") {
        Some(IrqKind::Audio)
    } else if hex.starts_with("01") {
        Some(IrqKind::Storage)
    } else if hex.starts_with("02") {
        Some(IrqKind::Network)
    } else {
        None
    }
}

pub fn pci_class_name(class_code: &str) -> String {
    let lower = class_code.trim().to_ascii_lowercase();
    let hex = lower.strip_prefix("0x").unwrap_or(&lower);
    let name = if hex.starts_with("03") {
        "GPU / görüntü"
    } else if hex.starts_with("0c03") {
        "USB denetleyicisi"
    } else if hex.starts_with("04") {
        "Multimedya / ses"
    } else if hex.starts_with("01") {
        "Depolama"
    } else if hex.starts_with("02") {
        "Ağ"
    } else if hex.starts_with("06") {
        "PCI köprüsü"
    } else if hex.starts_with("0c") {
        "Seri veri yolu"
    } else if hex.starts_with("08") {
        "Sistem çevre birimi"
    } else if hex.starts_with("0d") {
        "Kablosuz denetleyici"
    } else if hex.starts_with("11") {
        "İşlem hızlandırıcı"
    } else {
        "Diğer"
    };
    name.to_string()
}

pub fn vendor_name(vendor_id: &str) -> String {
    let v = vendor_id.trim().to_ascii_lowercase();
    let v = v.strip_prefix("0x").unwrap_or(&v);
    match v {
        "1002" | "1022" => "AMD".to_string(),
        "10de" => "NVIDIA".to_string(),
        "8086" => "Intel".to_string(),
        "15ad" => "VMware".to_string(),
        "1af4" => "Red Hat (virtio)".to_string(),
        "1b36" => "QEMU".to_string(),
        "1234" => "Bochs".to_string(),
        "1414" => "Microsoft".to_string(),
        "1a03" => "ASPEED".to_string(),
        "1013" => "Cirrus Logic".to_string(),
        _ => format!("Bilinmeyen satıcı ({})", vendor_id.trim()),
    }
}

/// Sanal makine / emülatör GPU'su mu? (Fiziksel ölçüm geçerliliği için.)
pub fn is_virtual_gpu(vendor_id: &str, driver: Option<&str>) -> bool {
    let v = vendor_id.trim().to_ascii_lowercase();
    let v = v.strip_prefix("0x").unwrap_or(&v);
    if matches!(v, "15ad" | "1af4" | "1b36" | "1234" | "1414") {
        return true;
    }
    matches!(
        driver.unwrap_or("").to_ascii_lowercase().as_str(),
        "vmwgfx" | "virtio_gpu" | "qxl" | "bochs" | "vboxvideo"
    )
}

fn read_trim(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn normalize_hex_id(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.starts_with("0x") {
        lower
    } else {
        format!("0x{}", lower)
    }
}

/// `/sys/bus/pci/devices` altındaki aygıtları okur.
pub fn scan_pci(sys_root: &Path) -> Vec<PciDevice> {
    let root = sys_root.join("bus/pci/devices");
    let Ok(rd) = fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    let mut devices = Vec::new();
    for entry in entries {
        let dir = entry.path();
        let Some(class_raw) = read_trim(&dir.join("class")) else {
            continue;
        };
        let class_code = normalize_hex_id(&class_raw);
        let vendor_id = read_trim(&dir.join("vendor"))
            .map(|v| normalize_hex_id(&v))
            .unwrap_or_default();
        let device_id = read_trim(&dir.join("device"))
            .map(|v| normalize_hex_id(&v))
            .unwrap_or_default();
        let driver = fs::read_link(dir.join("driver"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()));
        let irq = read_trim(&dir.join("irq"))
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|v| *v > 0);
        devices.push(PciDevice {
            address: entry.file_name().to_string_lossy().to_string(),
            class_name: pci_class_name(&class_code),
            class_code,
            vendor_id,
            device_id,
            driver,
            irq,
        });
    }
    devices
}

fn is_timer_name(name: &str) -> bool {
    matches!(
        name.to_ascii_uppercase().as_str(),
        "LOC"
            | "CAL"
            | "TLB"
            | "RES"
            | "IWI"
            | "NMI"
            | "PMI"
            | "MCE"
            | "HYP"
            | "ERR"
            | "MIS"
            | "PIN"
            | "SPU"
            | "DFR"
            | "APIC"
            | "XT-PIC"
            | "TRM"
            | "THR"
            | "NPI"
            | "PIW"
            | "VCB"
            | "VIC"
            | "MCP"
    )
}

fn label_tokens(labels: &str) -> Vec<String> {
    labels
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|t| !t.is_empty())
        .map(|t| t.to_ascii_lowercase())
        .collect()
}

fn token_is_gpu(t: &str) -> bool {
    [
        "vmwgfx",
        "i915",
        "amdgpu",
        "nouveau",
        "radeon",
        "nvidia",
        "virtio_gpu",
        "simpledrm",
        "msm",
        "panfrost",
        "aspeed",
    ]
    .iter()
    .any(|p| t.starts_with(p))
        || t == "xe"
        || t.starts_with("xe_")
}

fn token_is_usb(t: &str) -> bool {
    ["xhci", "ehci", "ohci", "uhci", "usb", "dwc3", "typec"]
        .iter()
        .any(|p| t.starts_with(p))
}

fn token_is_audio(t: &str) -> bool {
    t.starts_with("snd_")
        || t == "snd"
        || t.starts_with("hda")
        || t.starts_with("sof_")
        || t.starts_with("audio")
        || t.starts_with("sound")
}

fn token_is_storage(t: &str) -> bool {
    [
        "nvme",
        "ahci",
        "sata",
        "mpt",
        "scsi",
        "sdhci",
        "mmc",
        "virtio_blk",
        "raid",
        "megaraid",
        "xen_blk",
    ]
    .iter()
    .any(|p| t.starts_with(p))
}

fn token_is_network(t: &str) -> bool {
    [
        "eth", "ens", "enp", "eno", "wlan", "wlp", "iwl", "r8169", "e1000", "vmxnet", "igc", "igb",
        "ath", "bnx",
    ]
    .iter()
    .any(|p| t.starts_with(p))
}

/// Bir kesme satırının ait olduğu kategorileri (öncelik sırasıyla) döndürür.
pub fn classify_irq(
    name: &str,
    irq: Option<u32>,
    labels: &str,
    pci_devices: &[PciDevice],
) -> Vec<IrqKind> {
    let mut kinds: BTreeSet<IrqKind> = BTreeSet::new();
    if let Some(irq) = irq {
        for dev in pci_devices.iter().filter(|d| d.irq == Some(irq)) {
            if let Some(kind) = dev.kind() {
                kinds.insert(kind);
            }
        }
    }
    for token in label_tokens(labels) {
        if token_is_gpu(&token) {
            kinds.insert(IrqKind::Gpu);
        }
        if token_is_usb(&token) {
            kinds.insert(IrqKind::Usb);
        }
        if token_is_audio(&token) {
            kinds.insert(IrqKind::Audio);
        }
        if token_is_storage(&token) {
            kinds.insert(IrqKind::Storage);
        }
        if token_is_network(&token) {
            kinds.insert(IrqKind::Network);
        }
    }
    if irq.is_none() {
        if is_timer_name(name) {
            kinds.insert(IrqKind::Timer);
        } else {
            kinds.insert(IrqKind::Other);
        }
    } else if kinds.is_empty() {
        kinds.insert(IrqKind::Other);
    }
    kinds.into_iter().collect()
}

/// `/proc/interrupts` içeriğini ayrıştırır. Satır biçimi:
/// `IRQ: cpu0 cpu1 ... [chip hwirq] eylem-adları`.
pub fn parse_proc_interrupts(text: &str, pci_devices: &[PciDevice]) -> Vec<IrqLine> {
    let mut lines = Vec::new();
    for line in text.lines().skip(1) {
        let Some((head, rest)) = line.split_once(':') else {
            continue;
        };
        let name = head.trim().to_string();
        if name.is_empty() {
            continue;
        }
        let irq = name.parse::<u32>().ok();
        let tokens: Vec<&str> = rest.split_whitespace().collect();
        let mut counts = Vec::new();
        let mut idx = 0usize;
        for (i, tok) in tokens.iter().enumerate() {
            if let Ok(v) = tok.parse::<u64>() {
                counts.push(v);
                idx = i + 1;
            } else {
                break;
            }
        }
        let labels = tokens[idx..].join(" ");
        let total = counts.iter().sum();
        let kinds = classify_irq(&name, irq, &labels, pci_devices);
        let pci = irq.and_then(|n| {
            pci_devices
                .iter()
                .find(|d| d.irq == Some(n))
                .map(|d| d.address.clone())
        });
        lines.push(IrqLine {
            irq,
            name,
            labels,
            counts,
            total,
            kinds,
            pci,
        });
    }
    lines
}

/// Tüm kesmelerin kategori toplamlarını ve öne çıkan satırları üretir.
pub fn summarize(lines: Vec<IrqLine>, max_notable: usize) -> IrqSnapshot {
    let total_lines = lines.len();
    let mut totals: BTreeMap<IrqKind, (u64, usize)> = BTreeMap::new();
    for line in &lines {
        let entry = totals.entry(line.primary_kind()).or_insert((0, 0));
        entry.0 += line.total;
        entry.1 += 1;
    }
    let categories: Vec<IrqCategory> = IrqKind::ALL
        .iter()
        .filter_map(|kind| {
            totals.get(kind).map(|(total, count)| IrqCategory {
                kind: *kind,
                total: *total,
                lines: *count,
            })
        })
        .collect();

    let mut notable = Vec::new();
    let mut others = Vec::new();
    for line in lines {
        if line.irq.is_none() || line.total == 0 {
            continue;
        }
        if line.kinds.iter().any(|k| *k != IrqKind::Other) {
            notable.push(line);
        } else {
            others.push(line);
        }
    }
    let by_total = |a: &IrqLine, b: &IrqLine| b.total.cmp(&a.total).then_with(|| a.irq.cmp(&b.irq));
    notable.sort_by(by_total);
    others.sort_by(by_total);
    others.truncate(8);
    notable.extend(others);
    notable.sort_by(by_total);
    notable.truncate(max_notable.max(1));

    IrqSnapshot {
        total_lines,
        notable,
        categories,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn temp_sys(label: &str) -> std::path::PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "abrek-oyunmodu-irq-{}-{}-{}",
            std::process::id(),
            label,
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fixture_pci() -> Vec<PciDevice> {
        vec![
            PciDevice {
                address: "0000:00:0f.0".into(),
                class_code: "0x030000".into(),
                class_name: "GPU / görüntü".into(),
                vendor_id: "0x15ad".into(),
                device_id: "0x0405".into(),
                driver: Some("vmwgfx".into()),
                irq: Some(16),
            },
            PciDevice {
                address: "0000:03:00.0".into(),
                class_code: "0x0c0330".into(),
                class_name: "USB denetleyicisi".into(),
                vendor_id: "0x8086".into(),
                device_id: "0x1234".into(),
                driver: Some("xhci_hcd".into()),
                irq: Some(57),
            },
        ]
    }

    const SAMPLE: &str = "           CPU0       CPU1\n\
   16:          0     248322  IO-APIC  16-fasteoi   vmwgfx, snd_ens1371\n\
   19:          0     311101  IO-APIC  19-fasteoi   ens33\n\
   56:       3311          0  PCI-MSI-0000:02:04.0  0-edge   ahci[0000:02:04.0]\n\
   57:     147935          0  PCI-MSIX-0000:03:00.0  0-edge   xhci_hcd\n\
  LOC:    9850547    9459551  Local timer interrupts\n";

    #[test]
    fn pci_class_and_vendor_mapping() {
        assert_eq!(pci_class_kind("0x030000"), Some(IrqKind::Gpu));
        assert_eq!(pci_class_kind("0x0c0330"), Some(IrqKind::Usb));
        assert_eq!(pci_class_kind("0x040100"), Some(IrqKind::Audio));
        assert_eq!(pci_class_kind("0x010802"), Some(IrqKind::Storage));
        assert_eq!(pci_class_kind("0x020000"), Some(IrqKind::Network));
        assert_eq!(pci_class_kind("0x060400"), None);
        assert_eq!(vendor_name("0x15ad"), "VMware");
        assert!(is_virtual_gpu("0x15ad", Some("vmwgfx")));
        assert!(is_virtual_gpu("0x1002", Some("virtio_gpu")));
        assert!(!is_virtual_gpu("0x1002", Some("amdgpu")));
    }

    #[test]
    fn parses_shared_gpu_irq_and_avoids_audio_confusion() {
        let pci = fixture_pci();
        let lines = parse_proc_interrupts(SAMPLE, &pci);
        let gpu = lines.iter().find(|l| l.irq == Some(16)).unwrap();
        assert_eq!(gpu.total, 248_322);
        assert_eq!(gpu.counts.len(), 2);
        assert!(gpu.kinds.contains(&IrqKind::Gpu));
        assert!(gpu.kinds.contains(&IrqKind::Audio));
        assert!(
            !gpu.kinds.contains(&IrqKind::Network),
            "ens1371 ağ sanılmamalı"
        );
        assert_eq!(gpu.pci.as_deref(), Some("0000:00:0f.0"));

        let usb = lines.iter().find(|l| l.irq == Some(57)).unwrap();
        assert!(usb.kinds.contains(&IrqKind::Usb));
        let storage = lines.iter().find(|l| l.irq == Some(56)).unwrap();
        assert!(storage.kinds.contains(&IrqKind::Storage));
        let net = lines.iter().find(|l| l.irq == Some(19)).unwrap();
        assert!(net.kinds.contains(&IrqKind::Network));
        let loc = lines.iter().find(|l| l.name == "LOC").unwrap();
        assert!(loc.kinds.contains(&IrqKind::Timer));
        assert!(loc.irq.is_none());
    }

    #[test]
    fn summary_keeps_notable_lines_and_category_totals() {
        let pci = fixture_pci();
        let lines = parse_proc_interrupts(SAMPLE, &pci);
        let snap = summarize(lines, 16);
        assert_eq!(snap.total_lines, 5);
        assert!(snap.category_total(IrqKind::Gpu) >= 248_322);
        assert_eq!(snap.gpu_lines().count(), 1);
        assert!(snap.notable.iter().all(|l| l.irq.is_some()));
        assert_eq!(snap.notable[0].irq, Some(19));
    }

    #[test]
    fn scans_pci_sysfs_and_driver_symlink() {
        let sys = temp_sys("pci");
        let dev = sys.join("bus/pci/devices/0000:00:0f.0");
        fs::create_dir_all(&dev).unwrap();
        fs::write(dev.join("class"), "0x030000\n").unwrap();
        fs::write(dev.join("vendor"), "0x15ad\n").unwrap();
        fs::write(dev.join("device"), "0x0405\n").unwrap();
        fs::write(dev.join("irq"), "16\n").unwrap();
        let drv = sys.join("bus/pci/drivers/vmwgfx");
        fs::create_dir_all(&drv).unwrap();
        std::os::unix::fs::symlink(&drv, dev.join("driver")).unwrap();

        let devs = scan_pci(&sys);
        assert_eq!(devs.len(), 1);
        assert_eq!(devs[0].address, "0000:00:0f.0");
        assert_eq!(devs[0].driver.as_deref(), Some("vmwgfx"));
        assert_eq!(devs[0].irq, Some(16));
        assert!(devs[0].is_gpu());
        assert_eq!(devs[0].vendor_label(), "VMware");
        let _ = fs::remove_dir_all(&sys);
    }
}
