pub mod governor;
pub mod mips;
mod renderer;
mod scene;
mod text;

#[cfg(feature = "kit")]
pub mod aa;
#[cfg(feature = "kit")]
pub mod frames;
#[cfg(feature = "kit")]
pub mod image_out;
#[cfg(feature = "kit")]
pub mod showcase;

#[cfg(feature = "dolby_vision")]
pub mod dovi;
#[cfg(feature = "hdr")]
pub mod tonemap;

pub use glass_bench_core::geom::{Color, Rect};
pub use renderer::{FrameStats, Gpu, Quality, Renderer, SCENE_FORMAT, VideoLayer};
pub use scene::{Painter, TextAlign, TextStyle, TextureId, cover_uv};
pub use text::{FontSet, TextEngine, TextMetrics};
