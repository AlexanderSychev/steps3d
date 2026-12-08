//! Работа с буферами кадра OpenGL

mod frame_buffer;
mod render_buffer;

pub use frame_buffer::*;
pub use render_buffer::*;

use super::context::OpenGlContext;
use super::handles::{FrameBufferId, OpenGlContextId};
use super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::texture::FrameBufferTexture;
use super::typings::impl_gl_enum_traits;
use glam::BVec4;
use palette::LinSrgba;
use simple_error::{SimpleResult, simple_error};
use std::num::NonZeroU32;
use strum::{FromRepr, VariantArray};

/// Типы буферов кадра
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr, VariantArray)]
#[repr(u32)]
pub enum FrameBufferType {
    ColorBuffer = gl::COLOR_BUFFER_BIT,
    DepthBuffer = gl::DEPTH_BUFFER_BIT,
    StencilBuffer = gl::STENCIL_BUFFER_BIT,
}
impl_gl_enum_traits!(FrameBufferType);

/// "Чистильщик" буферов кадра
pub struct FrameBufferCleaner {
    /// Идентификатор контекста OpenGL
    context_id: OpenGlContextId,
}
impl FrameBufferCleaner {
    /// Создать для текущего контекста
    pub(in crate::opengl) fn from_current_context(context_id: OpenGlContextId) -> Self {
        Self { context_id }
    }

    /// Очистить экранные буферы
    pub fn clean(
        &self,
        context: &OpenGlContext,
        maybe_types: Option<&[FrameBufferType]>,
    ) -> SimpleResult<()> {
        context.ensure_same(self.context_id)?;
        context.ensure_current()?;

        // По-умолчанию, очищаем все буферы
        let types = maybe_types.unwrap_or(FrameBufferType::VARIANTS);

        // Вычисляем маску
        let mut mask = 0;
        for buffer in types {
            mask |= *buffer as u32;
        }

        // Очищаем
        unsafe {
            gl::Clear(mask);
        }

        Ok(())
    }
}

/// Сгенерировать управляющий объект буфера
macro_rules! frame_buffer_object {
    (
        $type_name:ident,
        $mask_type:ty,
        $clear_type:ty,
        $default_mask:expr,
        $default_clear:expr,
        |$mask_arg:ident| $apply_mask:expr,
        |$clear_arg:ident| $apply_clear:expr
    ) => {
        pub struct $type_name {
            /// Маска
            mask_value: $mask_type,
            /// Очищающее значение
            clear_value: $clear_type,
        }
        impl $type_name {
            /// Создать для текущего контекста
            pub(in crate::opengl) fn from_current_context() -> Self {
                Self {
                    mask_value: $default_mask,
                    clear_value: $default_clear,
                }
            }

            /// Получить значение маски
            pub fn get_mask_value(&self) -> $mask_type {
                self.mask_value
            }

            /// Задать значение маски
            pub fn set_mask_value(&mut self, $mask_arg: $mask_type) {
                if self.mask_value != $mask_arg {
                    unsafe {
                        $apply_mask;
                    }
                    self.mask_value = $mask_arg;
                }
            }

            /// Получить очищающее значение
            pub fn get_clear_value(&self) -> $clear_type {
                self.clear_value
            }

            /// Задать очищающее значение
            pub fn set_clear_value(&mut self, $clear_arg: $clear_type) {
                if self.clear_value != $clear_arg {
                    unsafe {
                        $apply_clear;
                    }
                    self.clear_value = $clear_arg;
                }
            }
        }
    };
}

frame_buffer_object!(
    ColorFrameBuffer,
    BVec4,
    LinSrgba,
    BVec4::new(true, true, true, true), // В OpenGL маска цвета изначально включена для всех каналов (GL_TRUE)
    LinSrgba::new(0.0, 0.0, 0.0, 0.0), // Цвет очистки по умолчанию — полностью черный и прозрачный (0.0, 0.0, 0.0, 0.0)
    |mask_value| gl::ColorMask(
        mask_value.x as u8,
        mask_value.y as u8,
        mask_value.z as u8,
        mask_value.w as u8,
    ),
    |clear_value| gl::ClearColor(
        clear_value.red,
        clear_value.green,
        clear_value.blue,
        clear_value.alpha,
    )
);

frame_buffer_object!(
    DepthFrameBuffer,
    bool,
    f64,
    true, // Запись в буфер глубины изначально включена
    1.0,  // Изначально буфер очищается в самую дальнюю плоскость (1.0)
    |mask_value| gl::DepthMask(mask_value as u8),
    |clear_value| gl::ClearDepth(clear_value)
);

frame_buffer_object!(
    StencilFrameBuffer,
    u32,
    i32,
    u32::MAX, // Маска трафарета по умолчанию — все единицы (0xFFFFFFFF)
    0,        // Буфер трафарета изначально очищается в 0
    |mask_value| gl::StencilMask(mask_value),
    |clear_value| gl::ClearStencil(clear_value)
);
