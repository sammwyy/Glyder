pub mod bg_cache_trimming;
pub mod bg_process_priority;
pub mod mmcss_thread_priority;
pub mod process_priority;
pub mod uwp_killer;

pub use bg_cache_trimming::BgCacheTrimmingModule;
pub use bg_process_priority::BgProcessPriorityModule;
pub use mmcss_thread_priority::MmcssThreadPriorityModule;
pub use process_priority::ProcessPriorityModule;
pub use uwp_killer::UwpKillerModule;
