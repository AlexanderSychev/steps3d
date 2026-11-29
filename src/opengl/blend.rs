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

/// Настройки смешивания цветов
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq)]
pub struct BlendColorsSettings {
    /// Исходный цвет (цвет фрагмента)
    pub source: BlendFactor,
    /// Цвет приемника (цвет буфера)
    pub destination: BlendFactor,
}
impl Default for BlendColorsSettings {
    fn default() -> Self {
        Self {
            source: BlendFactor::One,
            destination: BlendFactor::Zero,
        }
    }
}
impl BlendColorsSettings {
    /// Создать состояние со значениями OpenGL по умолчанию
    pub const fn new() -> Self {
        Self {
            source: BlendFactor::One,
            destination: BlendFactor::Zero,
        }
    }

    /// Готовый пресет для классической альфа-прозрачности
    pub const fn alpha_blending() -> Self {
        Self {
            source: BlendFactor::SrcAlpha,
            destination: BlendFactor::OneMinusSrcAlpha,
        }
    }

    /// Готовый пресет для аддитивного смешивания (эффекты огня, света, частиц)
    pub const fn additive() -> Self {
        Self {
            source: BlendFactor::SrcAlpha,
            destination: BlendFactor::One,
        }
    }

    /// Установить исходный цвет
    pub const fn with_source(mut self, source: BlendFactor) -> Self {
        self.source = source;
        self
    }

    /// Установить цвет приемника
    pub const fn with_destination(mut self, destination: BlendFactor) -> Self {
        self.destination = destination;
        self
    }

    /// Применить данную конфигурацию к текущему контексту OpenGL
    pub fn apply(&self) {
        unsafe {
            gl::BlendFunc(self.source as u32, self.destination as u32);
        }
    }
}
