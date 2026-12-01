//! Смешивание цветов

use super::typings::impl_gl_enum_traits;
use strum::FromRepr;

/// Источник или приёмник цвета при смешивании
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr)]
#[repr(u32)]
pub enum BlendFactor {
    Zero = gl::ZERO,
    One = gl::ONE,
    SrcColor = gl::SRC_COLOR,
    OneMinusSrcColor = gl::ONE_MINUS_SRC_COLOR,
    SrcAlpha = gl::SRC_ALPHA,
    OneMinusSrcAlpha = gl::ONE_MINUS_SRC_ALPHA,
    DstColor = gl::DST_COLOR,
    OneMinusDstColor = gl::ONE_MINUS_DST_COLOR,
    DstAlpha = gl::DST_ALPHA,
    OneMinusDstAlpha = gl::ONE_MINUS_DST_ALPHA,
    ConstantColor = gl::CONSTANT_COLOR,
    OneMinusConstantColor = gl::ONE_MINUS_CONSTANT_COLOR,
    ConstantAlpha = gl::CONSTANT_ALPHA,
    OneMinusConstantAlpha = gl::ONE_MINUS_CONSTANT_ALPHA,
    SrcAlphaSaturate = gl::SRC_ALPHA_SATURATE,
}
impl_gl_enum_traits!(BlendFactor);

/// Менеджер смешивания цветов
#[derive(Debug)]
pub struct BlendColorsManager {
    /// Исходный цвет (цвет фрагмента)
    source: BlendFactor,
    /// Цвет приемника (цвет буфера)
    destination: BlendFactor,
}
impl BlendColorsManager {
    pub(in crate::opengl) fn from_current_context() -> Self {
        // Начальные значения согласно спецификации OpenGL
        Self {
            source: BlendFactor::One,
            destination: BlendFactor::Zero,
        }
    }

    /// Получить исходный цвет (цвет фрагмента)
    pub fn get_source(&self) -> BlendFactor {
        self.source
    }

    /// Изменить исходный цвет (цвет фрагмента)
    pub fn set_source(&mut self, source: BlendFactor) {
        if self.source != source {
            unsafe {
                gl::BlendFunc(source as u32, self.destination as u32);
            }
            self.source = source;
        }
    }

    /// Получить цвет приемника (цвет буфера)
    pub fn get_destination(&self) -> BlendFactor {
        self.destination
    }

    /// Изменить цвет приемника (цвет буфера)
    pub fn set_destination(&mut self, destination: BlendFactor) {
        if self.destination != destination {
            unsafe {
                gl::BlendFunc(self.source as u32, destination as u32);
            }
            self.destination = destination;
        }
    }

    /// Задать оба цвета
    pub fn set_factors(&mut self, source: BlendFactor, destination: BlendFactor) {
        if self.source != source || self.destination != destination {
            unsafe {
                gl::BlendFunc(source as u32, destination as u32);
            }
            self.source = source;
            self.destination = destination;
        }
    }

    /// Готовый пресет по-умолчанию
    pub fn default_preset(&mut self) {
        self.set_factors(BlendFactor::One, BlendFactor::Zero);
    }

    /// Готовый пресет для классической альфа-прозрачности
    pub fn alpha_blending_preset(&mut self) {
        self.set_factors(BlendFactor::SrcAlpha, BlendFactor::OneMinusSrcAlpha);
    }

    ///  Готовый пресет для аддитивного смешивания (эффекты огня, света, частиц)
    pub fn additive_preset(&mut self) {
        self.set_factors(BlendFactor::SrcAlpha, BlendFactor::One);
    }
}
