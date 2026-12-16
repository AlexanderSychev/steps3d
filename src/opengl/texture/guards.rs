//! Структуры-"защитники" для текстур
//!
//! Их задача: "проконтролировать" некоторое состояние OpenGL и, при необходимости,
//! откатить его при выходе из области видимости

use super::super::context::OpenGlContext;
use super::target::{TextureTarget, TextureUnit};
use simple_error::SimpleResult;
use std::num::NonZeroU32;

/// Защитник для выравнивания данных пикселя при распаковке
pub struct PixelUnpackAlignmentGuard<'guard, 'native> {
    /// Связанный контекст OpenGL
    context: &'guard mut OpenGlContext<'native>,
    /// Предыдущее выравнивание данных пикселя
    previous: i32,
    /// Следующее выравнивание данных пикселя
    next: i32,
}
impl<'guard, 'native> PixelUnpackAlignmentGuard<'guard, 'native> {
    pub(in crate::opengl) fn try_new(
        context: &'guard mut OpenGlContext<'native>,
        next: i32,
    ) -> SimpleResult<Self> {
        context.ensure_current()?;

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

        Ok(Self {
            previous,
            next,
            context,
        })
    }

    pub fn get_context(&self) -> &OpenGlContext<'native> {
        self.context
    }

    pub fn get_context_mut(&mut self) -> &mut OpenGlContext<'native> {
        self.context
    }
}
impl Drop for PixelUnpackAlignmentGuard<'_, '_> {
    fn drop(&mut self) {
        if self.context.is_current() {
            // Возвращаем старое выравнивание, если оно отличалось
            if self.previous != self.next {
                unsafe {
                    gl::PixelStorei(gl::UNPACK_ALIGNMENT, self.previous);
                }
            }
        } else {
            log::error!("Pixel unpack alignment out of it's OpenGL context");
        }
    }
}

/// Защитник для привязки текстуры
pub struct TextureBindingGuard<'guard, 'native> {
    /// Связанный контекст OpenGL
    context: &'guard mut OpenGlContext<'native>,
    /// Назначение текстуры
    target: TextureTarget,
    /// Предыдущий идентификатор привязанной текстуры (может быть 0)
    previous_id: Option<NonZeroU32>,
    /// Предыдущий слот текстуры
    previous_active_unit: u32,
    /// Следующий идентификатор привязанной текстуры
    next_id: NonZeroU32,
    /// Следующий слот текстуры
    binding_unit: TextureUnit,
}

impl<'guard, 'native> TextureBindingGuard<'guard, 'native> {
    pub(in crate::opengl) fn try_new(
        context: &'guard mut OpenGlContext<'native>,
        target: TextureTarget,
        next_id: NonZeroU32,
        next_unit: TextureUnit,
    ) -> SimpleResult<Self> {
        context.ensure_current()?;

        let (previous_active_unit, previous_id) =
            context
                .get_texture_manager_mut()
                .bind_texture(next_unit, target, Some(next_id))?;

        Ok(Self {
            target,
            context,
            previous_id: previous_id,
            previous_active_unit,
            next_id,
            binding_unit: next_unit,
        })
    }

    pub fn get_context(&self) -> &OpenGlContext<'native> {
        self.context
    }

    pub fn get_context_mut(&mut self) -> &mut OpenGlContext<'native> {
        self.context
    }
}
impl Drop for TextureBindingGuard<'_, '_> {
    fn drop(&mut self) {
        if !self.context.is_current() {
            log::error!("Texture binding dropped out of its OpenGL context");
            return;
        }

        let manager = self.context.get_texture_manager_mut();
        if self.previous_id != Some(self.next_id) {
            let _ = manager.bind_texture(self.binding_unit, self.target, self.previous_id);
        }
        if let Some(prev_unit) = TextureUnit::from_index(self.previous_active_unit) {
            let _ = manager.set_active_unit(prev_unit);
        }
    }
}
