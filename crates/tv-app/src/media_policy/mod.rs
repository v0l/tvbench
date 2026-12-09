#[cfg(feature = "desktop")]
pub use lumina_video_core::{audio_policy, subtitles};

#[cfg(not(feature = "desktop"))]
pub mod audio_policy;
#[cfg(not(feature = "desktop"))]
pub mod subtitles;
