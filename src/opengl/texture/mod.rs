//! Текстурирование.
//!
//! Привязки текстур, которыми владеет [`OpenGlContext`](super::context::OpenGlContext), должны
//! изменяться через `TextureManager`, чтобы его кэш совпадал с состоянием OpenGL. Не вызывайте
//! `glBindTexture` напрямую; зарегистрированные текстуры удаляйте через контекст.

mod cubemap;
mod guards;
mod parameter;
mod pixel_storage;
mod pixel_type;
mod regular;
mod target;
mod texture_format;
mod texture_manager;

pub use cubemap::*;
pub use guards::*;
pub use parameter::*;
pub use pixel_storage::*;
pub use pixel_type::*;
pub use regular::*;
pub use target::*;
pub use texture_format::*;
pub use texture_manager::*;
