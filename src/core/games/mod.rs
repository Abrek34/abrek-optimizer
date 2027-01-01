//! Oyun profilleri: küratörlü oyun kütüphanesi, başlatma seçenekleri, tweak'ler ve cache araçları.

pub mod cache;
pub mod launch;
pub mod library;
pub mod models;
pub mod tweaks;

#[allow(unused_imports)]
pub use library::{all_games, by_appid, by_id, fold, games, scan_installed_games, search};
#[allow(unused_imports)]
pub use models::{
    mode_label, tier_label, GameEntry, GameProfile, GraphicsSetting, LaunchConfig, LaunchPreset,
    MODE_LABELS, TIER_LABELS,
};
#[allow(unused_imports)]
pub use tweaks::{
    all_tweaks, apply_plan, get_tweak, summarize, tweaks_for_game, Tweak, STATE_MANUAL, STATE_NA,
    STATE_NEEDED, STATE_OK,
};
