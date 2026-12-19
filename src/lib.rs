//! **Geno-1** (`app-web`) — a generative ambient audiovisual instrument built with
//! Rust, WebAssembly, WebGPU (`wgpu`), and Web Audio.
//!
//! Host-testable domain modules ([`core`], [`events`], [`input`], [`mastering`]) compile
//! on native targets for unit testing and offline mastering verification; browser-facing
//! subsystems (`audio`, `render`, `frame`, `scheduler`, `wasm_app`) are gated to `wasm32`.

pub mod core;
pub mod events;
pub mod input;
pub mod mastering;

#[cfg(target_arch = "wasm32")]
mod audio;
#[cfg(target_arch = "wasm32")]
mod camera;
#[cfg(target_arch = "wasm32")]
mod constants;
#[cfg(target_arch = "wasm32")]
mod dom;
#[cfg(target_arch = "wasm32")]
mod frame;
#[cfg(target_arch = "wasm32")]
mod overlay;
#[cfg(target_arch = "wasm32")]
mod render;
#[cfg(target_arch = "wasm32")]
mod scheduler;
#[cfg(target_arch = "wasm32")]
mod wasm_app;

#[cfg(target_arch = "wasm32")]
pub use wasm_app::start;
