//! Буфер отрисовки

use super::super::binding::Bindable;
use super::super::context::OpenGlContext;
use super::super::typings::impl_gl_enum_traits;
use simple_error::{SimpleResult, simple_error};
use strum::FromRepr;

/// Тип внутреннего формата буфера отрисовки
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr)]
#[repr(u32)]
pub enum RenderBufferStorageType {
    // --- Нормализованные без знака (UNORM) ---
    /// Красный канал, 8 бит (UNORM)
    Red8Bit = gl::R8,
    /// Красный канал, 16 бит (UNORM)
    Red16Bit = gl::R16,
    /// Красный и зеленый каналы, 8 бит (UNORM)
    RedGreen8Bit = gl::RG8,
    /// Красный и зеленый каналы, 16 бит (UNORM)
    RedGreen16Bit = gl::RG16,
    /// RGBA, 8 бит (UNORM)
    RedGreenBlueAlpha8Bit = gl::RGBA8,
    /// RGBA, 16 бит (UNORM)
    RedGreenBlueAlpha16Bit = gl::RGBA16,

    // --- sRGB ---
    /// sRGB с гамма-коррекцией (8 бит на канал) и линейным альфа-каналом (8 бит)
    SRGB8BitAlpha8Bit = gl::SRGB8_ALPHA8,

    // --- Упакованные (Packed) ---
    /// RGB по 10 бит, альфа-канал 2 бита (UNORM)
    Red10BitGreen10BitBlue10BitAlpha2Bit = gl::RGB10_A2,
    /// RGB по 10 бит, альфа-канал 2 бита (целочисленный без знака)
    Red10BitGreen10BitBlue10BitAlpha2BitUInt = gl::RGB10_A2UI,
    /// HDR без альфа-канала: R и G по 11 бит (float), B — 10 бит (float)
    Red11BitGreen11BitBlue10BitFloat = gl::R11F_G11F_B10F,

    // --- С плавающей точкой (Float) ---
    /// Красный канал, 16 бит (half-float)
    Red16BitFloat = gl::R16F,
    /// Красный канал, 32 бита (float)
    Red32BitFloat = gl::R32F,
    /// Красный и зеленый каналы, 16 бит (half-float)
    RedGreen16BitFloat = gl::RG16F,
    /// Красный и зеленый каналы, 32 бита (float)
    RedGreen32BitFloat = gl::RG32F,
    /// RGBA, 16 бит (half-float)
    RedGreenBlueAlpha16BitFloat = gl::RGBA16F,
    /// RGBA, 32 бита (float)
    RedGreenBlueAlpha32BitFloat = gl::RGBA32F,

    // --- Целочисленные со знаком (Signed Int) ---
    /// Красный канал, 8 бит (целочисленный со знаком)
    Red8BitInt = gl::R8I,
    /// Красный канал, 16 бит (целочисленный со знаком)
    Red16BitInt = gl::R16I,
    /// Красный канал, 32 бита (целочисленный со знаком)
    Red32BitInt = gl::R32I,
    /// Красный и зеленый каналы, 8 бит (целочисленный со знаком)
    RedGreen8BitInt = gl::RG8I,
    /// Красный и зеленый каналы, 16 бит (целочисленный со знаком)
    RedGreen16BitInt = gl::RG16I,
    /// Красный и зеленый каналы, 32 бита (целочисленный со знаком)
    RedGreen32BitInt = gl::RG32I,
    /// RGBA, 8 бит (целочисленный со знаком)
    RedGreenBlueAlpha8BitInt = gl::RGBA8I,
    /// RGBA, 16 бит (целочисленный со знаком)
    RedGreenBlueAlpha16BitInt = gl::RGBA16I,
    /// RGBA, 32 бита (целочисленный со знаком)
    RedGreenBlueAlpha32BitInt = gl::RGBA32I,

    // --- Целочисленные без знака (Unsigned Int) ---
    /// Красный канал, 8 бит (целочисленный без знака)
    Red8BitUInt = gl::R8UI,
    /// Красный канал, 16 бит (целочисленный без знака)
    Red16BitUInt = gl::R16UI,
    /// Красный канал, 32 бита (целочисленный без знака)
    Red32BitUInt = gl::R32UI,
    /// Красный и зеленый каналы, 8 бит (целочисленный без знака)
    RedGreen8BitUInt = gl::RG8UI,
    /// Красный и зеленый каналы, 16 бит (целочисленный без знака)
    RedGreen16BitUInt = gl::RG16UI,
    /// Красный и зеленый каналы, 32 бита (целочисленный без знака)
    RedGreen32BitUInt = gl::RG32UI,
    /// RGBA, 8 бит (целочисленный без знака)
    RedGreenBlueAlpha8BitUInt = gl::RGBA8UI,
    /// RGBA, 16 бит (целочисленный без знака)
    RedGreenBlueAlpha16BitUInt = gl::RGBA16UI,
    /// RGBA, 32 бита (целочисленный без знака)
    RedGreenBlueAlpha32BitUInt = gl::RGBA32UI,

    // --- Глубина и трафарет (Depth & Stencil) ---
    /// Буфер глубины, 16 бит (целочисленный)
    Depth16Bit = gl::DEPTH_COMPONENT16,
    /// Буфер глубины, 24 бита (целочисленный)
    Depth24Bit = gl::DEPTH_COMPONENT24,
    /// Буфер глубины, 32 бита (float)
    Depth32BitFloat = gl::DEPTH_COMPONENT32F,
    /// Буфер трафарета, 8 бит
    Stencil8Bit = gl::STENCIL_INDEX8,
    /// Комбинированный буфер: глубина 24 бита + трафарет 8 бит
    Depth24BitStencil8Bit = gl::DEPTH24_STENCIL8,
    /// Комбинированный буфер: глубина 32 бита (float) + трафарет 8 бит
    Depth32BitFloatStencil8Bit = gl::DEPTH32F_STENCIL8,
}
impl_gl_enum_traits!(RenderBufferStorageType);

/// "Пустой" тип, реализующий привязку буфера отрисовки
pub struct RenderBufferBindable;
impl Bindable for RenderBufferBindable {
    type BindingValue = u32;

    fn get_previous_binding(context: &mut OpenGlContext) -> SimpleResult<Self::BindingValue> {
        context.ensure_current()?;

        let mut result = 0;
        unsafe {
            gl::GetIntegerv(gl::RENDERBUFFER_BINDING, &mut result);
        }
        u32::try_from(result).map_err(|err| simple_error!(err.to_string()))
    }

    fn bind_value(context: &mut OpenGlContext, binding: Self::BindingValue) -> SimpleResult<()> {
        context.ensure_current()?;
        unsafe {
            gl::BindRenderbuffer(gl::RENDERBUFFER, binding);
        }
        Ok(())
    }

    fn get_binding_value(&self, _: &OpenGlContext) -> SimpleResult<Self::BindingValue> {
        Err(simple_error!("Never will be implemented"))
    }
}
