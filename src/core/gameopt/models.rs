#[derive(Debug, Clone, Default)]
pub struct GpuDevice {
    pub vendor: String,
    pub model: String,
    pub role: String, // primary | secondary
    pub pci_class: String,
    pub pci_slot: String,
    pub drm_card: String,
    pub control_path: String,
    pub performance_level: String,
}
impl GpuDevice {
    pub fn is_primary(&self) -> bool {
        self.role == "primary"
    }
}

#[derive(Debug, Clone, Default)]
pub struct Status {
    pub kernel: String,
    pub is_cachyos_kernel: bool,
    pub cachyos_kernel_pkg: String,
    pub cpu_vendor: String,
    pub cpu_model: String,
    pub cpu_driver: String,
    pub cpu_governor: String,
    pub epp: String,
    pub power_profile: String,
    pub ppd_profiles: Vec<String>,
    pub scx_running: String,
    pub scx_loader_active: bool,
    pub tcp_cc: String,
    pub tcp_qdisc: String,
    pub swappiness: i32,
    pub vm_max_map_count: i64,
    pub thp: String,
    pub zram_active: bool,
    pub zram_size: u64,
    pub zswap_enabled: bool,
    pub gpu_vendor: String,
    pub gpu_name: String,
    pub gpus: Vec<GpuDevice>,
    pub amd_gpu_level: String,
    pub amd_x3d_mode: String,
    pub amd_x3d_path: String,
    pub mitigations_off: bool,
    pub split_lock_detect: String,
    pub compositor: String,
    pub desktop_env: String,
    pub kwin_triple_buffer: String,
    pub kwin_allow_tearing: bool,
    pub kwin_latency_policy: String,
    pub pipewire_rt: bool,
    pub has_gamemode: bool,
    pub has_gamescope: bool,
    pub has_mangohud: bool,
    pub has_game_performance: bool,
    pub has_scx_loader: bool,
    pub has_cachyos_gaming_meta: bool,
    pub has_cachyos_gaming_apps: bool,
    pub has_proton_cachyos: bool,
    pub has_ananicy_cpp: bool,
    pub has_irqbalance: bool,
    pub has_cpupower: bool,
    pub has_qdbus: bool,
    pub scx_loader_service: String,
    pub ananicy_service: String,
    pub irqbalance_service: String,
    pub ppd_service: String,
    pub notes: Vec<String>,
}
impl Status {
    pub fn is_wayland(&self) -> bool {
        self.compositor == "wayland"
    }
    pub fn is_kde(&self) -> bool {
        let d = self.desktop_env.to_lowercase();
        d.contains("kde") || d.contains("plasma")
    }
}

/// Önerinin yeniden başlatma davranışı.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RecommendationScope {
    /// Yalnızca bu oturumda geçerli; yeniden başlatmada sıfırlanır.
    Session,
    /// Diske/servise yazılır; yeniden başlatmada korunur.
    Persistent,
    /// Komut içermeyen bilgi notu; yeniden başlatmayı etkilemez.
    Info,
}

impl RecommendationScope {
    pub fn is_session(self) -> bool {
        matches!(self, Self::Session)
    }

    pub fn is_persistent(self) -> bool {
        matches!(self, Self::Persistent)
    }

    pub fn is_info(self) -> bool {
        matches!(self, Self::Info)
    }
}

#[derive(Debug, Clone)]
pub struct Recommendation {
    pub title: String,
    pub rationale: String,
    pub commands: Vec<crate::core::privops::PrivCommand>,
    pub severity: String, // info | warn | critical
    pub scope: RecommendationScope,
}
