pub mod check;
pub mod dsl;
pub mod eval;
pub mod export;
pub mod json;
pub mod material;
pub mod math;
#[cfg(not(target_arch = "wasm32"))]
pub mod mcp;
#[cfg(not(target_arch = "wasm32"))]
pub mod path_guard;
pub mod png;
pub mod presets;
pub mod render;
#[cfg(target_arch = "wasm32")]
pub mod wasm_api;

pub const VERSION: &str = "0.1.0";
