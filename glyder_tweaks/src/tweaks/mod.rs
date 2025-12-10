pub mod game_bar;
pub mod memory_tuning;
pub mod prefetch_superfetch;
pub mod spectre_meltdown;

#[cfg(windows)]
pub use game_bar::GameBarTweak;
#[cfg(windows)]
pub use memory_tuning::MemoryTuningTweak;
#[cfg(windows)]
pub use prefetch_superfetch::PrefetchSuperfetchTweak;
#[cfg(windows)]
pub use spectre_meltdown::SpectreMeltdownTweak;
