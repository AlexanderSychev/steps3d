//! Чтение и отрисовка из буферов кадра

use super::super::context::OpenGlContext;
use simple_error::{SimpleResult, simple_error};

/// "Источник" пикселей для буфера цветов
/// (см. https://registry.khronos.org/OpenGL-Refpages/gl4/html/glReadBuffer.xhtml)
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq)]
pub enum ReadBufferMode {
    None,
    FrontLeft,
    FrontRight,
    BackLeft,
    BackRight,
    Front,
    Back,
    Left,
    Right,
    ColorAttachment(u32),
}
impl ReadBufferMode {
    /// Преобразовать в значение для OpenGL
    pub fn to_opengl(&self) -> u32 {
        match self {
            Self::None => gl::NONE,
            Self::FrontLeft => gl::FRONT_LEFT,
            Self::FrontRight => gl::FRONT_RIGHT,
            Self::BackLeft => gl::BACK_LEFT,
            Self::BackRight => gl::BACK_RIGHT,
            Self::Front => gl::FRONT,
            Self::Back => gl::BACK,
            Self::Left => gl::LEFT,
            Self::Right => gl::RIGHT,
            Self::ColorAttachment(index) => gl::COLOR_ATTACHMENT0 + index,
        }
    }

    /// Проверить корректность значения для текущего контекста
    pub fn validate(&self, context: &OpenGlContext) -> SimpleResult<()> {
        let max_attachments = context.get_limits().get_max_color_attachments();
        if let Self::ColorAttachment(index) = *self {
            if index >= max_attachments {
                return Err(simple_error!(
                    "Index is too large: {}. Value must be lower than {}.",
                    index,
                    max_attachments
                ));
            }
        }
        Ok(())
    }

    /// Применить к текущему контексту
    pub(super) fn apply(&self, context: &OpenGlContext) -> SimpleResult<()> {
        context.ensure_current()?;

        unsafe { gl::ReadBuffer(self.to_opengl()) }

        Ok(())
    }
}

/// Буфер цветов, в который будут записаны пиксели буфера кадра
/// (см. https://registry.khronos.org/OpenGL-Refpages/gl4/html/glDrawBuffer.xhtml)
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq)]
pub enum DrawBufferMode {
    None,
    FrontLeft,
    FrontRight,
    BackLeft,
    BackRight,
    Front,
    Back,
    Left,
    Right,
    FrontAndBack,
    ColorAttachment(u32),
}
impl DrawBufferMode {
    /// Преобразовать в значение для OpenGL
    pub fn to_opengl(&self) -> u32 {
        match self {
            Self::None => gl::NONE,
            Self::FrontLeft => gl::FRONT_LEFT,
            Self::FrontRight => gl::FRONT_RIGHT,
            Self::BackLeft => gl::BACK_LEFT,
            Self::BackRight => gl::BACK_RIGHT,
            Self::Front => gl::FRONT,
            Self::Back => gl::BACK,
            Self::Left => gl::LEFT,
            Self::Right => gl::RIGHT,
            Self::FrontAndBack => gl::FRONT_AND_BACK,
            Self::ColorAttachment(index) => gl::COLOR_ATTACHMENT0 + index,
        }
    }

    /// Проверить корректность значения для текущего контекста
    pub fn validate(&self, context: &OpenGlContext) -> SimpleResult<()> {
        let max_attachments = context.get_limits().get_max_color_attachments();
        if let Self::ColorAttachment(index) = *self {
            if index >= max_attachments {
                return Err(simple_error!(
                    "Index is too large: {}. Value must be lower than {}.",
                    index,
                    max_attachments
                ));
            }
        }
        Ok(())
    }

    /// Применить к текущему контексту
    pub(super) fn apply(&self, context: &OpenGlContext) -> SimpleResult<()> {
        context.ensure_current()?;

        unsafe { gl::DrawBuffer(self.to_opengl()) }

        Ok(())
    }
}
