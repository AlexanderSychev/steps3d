//! Структуры-"защитники" для текстур
//!
//! Их задача: "проконтролировать" некоторое состояние OpenGL и, при необходимости,
//! откатить его при выходе из области видимости

use super::target::{TextureTarget, TextureUnit};
use std::num::NonZeroU32;
use super::super::context::{OpenGlContext};
use simple_error::SimpleResult;

/// Защитник для выравнивания данных пикселя при распаковке
pub struct PixelUnpackAlignmentGuard {
    /// Предыдущее выравнивание данных пикселя
    previous: i32,
    /// Следующее выравнивание данных пикселя
    next: i32,
}
impl PixelUnpackAlignmentGuard {
    pub fn new(next: i32) -> Self {
        // Получаем текущее выравнивание
        let mut previous = 0;
        unsafe {
            gl::GetIntegerv(gl::UNPACK_ALIGNMENT, &mut previous);
        };

        // Задаем новое выравнивание, если оно отличается от текущего
        if next != previous {
            unsafe {
                gl::PixelStorei(gl::UNPACK_ALIGNMENT, next);
            }
        }

        Self { previous, next }
    }
}
impl Drop for PixelUnpackAlignmentGuard {
    fn drop(&mut self) {
        // Возвращаем старое выравнивание, если оно отличалось
        if self.previous != self.next {
            unsafe {
                gl::PixelStorei(gl::UNPACK_ALIGNMENT, self.previous);
            }
        }
    }
}

/// Защитник для привязки текстуры
pub struct TextureBindingGuard<'guard, 'native> {
    context: &'guard OpenGlContext<'native>,
    /// Назначение текстуры
    target: TextureTarget,
    /// Предыдущий идентификатор привязанной текстуры (может быть 0)
    previous_id: u32,
    /// Предыдущий слот текстуры
    previous_active_unit: u32,
    /// Следующий идентификатор привязанной текстуры
    next_id: u32,
    /// Следующий слот текстуры
    binding_unit: u32,
}

impl<'guard, 'native> TextureBindingGuard<'guard, 'native> {
    pub (in super) fn try_new(
        context: &'guard OpenGlContext<'native>,
        target: TextureTarget,
        next_id: NonZeroU32,
        next_unit: TextureUnit,
    ) -> SimpleResult<Self> {
        context.ensure_current()?;

        let next_id_raw = next_id.get();
        let next_unit_raw = next_unit.as_gl();

        let mut previous_unit: i32 = 0;
        unsafe {
            gl::GetIntegerv(gl::ACTIVE_TEXTURE, &mut previous_unit);
        }
        let previous_unit_raw = previous_unit as u32;
        if previous_unit_raw != next_unit_raw {
            unsafe {
                gl::ActiveTexture(next_unit_raw);
            }
        }

        let mut previous_id: i32 = 0;
        unsafe {
            gl::GetIntegerv(target.to_binding(), &mut previous_id);
        };
        let previous_id_raw = previous_id as u32;
        if previous_id_raw != next_id_raw {
            unsafe {
                gl::BindTexture(target as u32, next_id_raw);
            }
        }

        Ok(Self {
            target,
            context,
            previous_id: previous_id_raw,
            previous_active_unit: previous_unit_raw,
            next_id: next_id_raw,
            binding_unit: next_unit_raw,
        })
    }
}
impl Drop for TextureBindingGuard<'_, '_> {
    fn drop(&mut self) {
        if self.context.is_current() {
            unsafe {
                gl::ActiveTexture(self.binding_unit);
            }
            if self.previous_id != self.next_id {
                unsafe {
                    gl::BindTexture(self.target as u32, self.previous_id);
                }
            }
            if self.previous_active_unit != self.binding_unit {
                unsafe {
                    gl::ActiveTexture(self.previous_active_unit);
                }
            }
        } else {
            log::error!("Texture binding dropped out of it's OpenGL context");
        }
    }
}
