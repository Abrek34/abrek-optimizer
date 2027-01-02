pub mod commands;
pub mod detect;
pub mod helpers;
pub mod models;
pub mod recommendations;

pub use commands::*;
#[allow(unused_imports)]
pub use detect::{clear_status_cache, detect_gpu_devices, read_status};
#[allow(unused_imports)]
pub use helpers::{has, pkg_installed, ppd_available_profiles, safe_word, scx_basename};
#[allow(unused_imports)]
pub use models::{GpuDevice, Recommendation, RecommendationScope, Status};
pub use recommendations::{commands_for_scope, recommended_for_competitive_fps};
