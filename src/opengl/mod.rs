//! Различная "обвязка" для OpenGL

pub mod blend;
mod frame_buffer;
mod buffer_object;
mod capability;
mod context;
pub mod errors;
mod faces;
mod limits;
pub mod log;
mod primitive_mode;
mod provoking_vertex;
mod shader;
mod stencil_and_depth;
pub mod texture;
mod typings;
mod version;
mod viewport;

pub use frame_buffer::*;
pub use buffer_object::*;
pub use capability::*;
pub use context::*;
pub use faces::*;
pub use primitive_mode::*;
pub use provoking_vertex::*;
pub use shader::*;
pub use stencil_and_depth::*;
pub use version::*;
pub use viewport::*;
