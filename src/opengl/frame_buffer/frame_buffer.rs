//! Буфер кадра

use super::super::binding::{Bindable, CommonBindingGuard};
use super::super::context::OpenGlContext;
use super::super::handles::{FrameBufferDescriptor, FrameBufferId, OpenGlContextId};
use super::super::queue::{RenderQueueCommandProducer, RenderTaskHandle};
use super::super::texture::{
    BaseTextureMinFilter, BaseTextureParametersWizard, MipmappedTextureTarget,
    MipmappedTextureWrap, MipmappedTextureWrapMode, TextureBindingGuard, TextureBorderColor,
    TextureMagFilter, TextureUnit, TextureWrapAxis,
};
use super::super::typings::impl_gl_enum_traits;
use super::read_draw::{DrawBufferMode, ReadBufferMode};
use super::render_buffer::{
    RenderBufferAttachment, RenderBufferBindable, RenderBufferDepthStorageType,
};
use crate::utils::Rollbacker;
use simple_error::{SimpleResult, simple_error};
use std::num::NonZeroU32;
use strum::FromRepr;

/// Назначение буфера
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr, Default)]
#[repr(u32)]
pub enum FrameBufferTarget {
    /// Буфер кадра для записи
    #[default]
    DrawFramebuffer = gl::DRAW_FRAMEBUFFER,
    /// Буфер кадра для чтения
    ReadFramebuffer = gl::READ_FRAMEBUFFER,
}
impl FrameBufferTarget {
    /// Получить имя параметра для получения текущей привязки
    pub fn to_binding_param(&self) -> u32 {
        match self {
            FrameBufferTarget::DrawFramebuffer => gl::DRAW_FRAMEBUFFER_BINDING,
            FrameBufferTarget::ReadFramebuffer => gl::READ_FRAMEBUFFER_BINDING,
        }
    }
}

/// Формат цветовой текстуры буфера кадра
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr, Default)]
#[repr(u32)]
pub enum FrameBufferColorTextureFormat {
    /// Красный канал в формате нормализованного 8-битного числа
    Red8Bit = gl::R8,
    /// Красный и синий каналы в формате нормализованного 8-битных чисел
    RedGreen8Bit = gl::RG8,
    /// RGB-цвет в формате нормализованного 8-битных чисел
    RedGreenBlue8Bit = gl::RGB8,
    /// 8-битный RGB-цвет с альфа-каналом в формате нормализованного 8-битных чисел
    #[default]
    RedGreenBlueAlpha8Bit = gl::RGBA8,
    /// Красный канал в формате 32-битного числа с плавающей точкой
    RedFloat = gl::R32F,
    /// RGB-цвет в формате 32-битных чисел с плавающей точкой
    RedGreenBlueFloat = gl::RGB32F,
    /// RGB-цвет с альфа-каналом в формате 32-битных чисел с плавающей точкой
    RedGreenBlueAlphaFloat = gl::RGBA32F,
}
impl_gl_enum_traits!(FrameBufferColorTextureFormat);

#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr, Default)]
#[repr(u32)]
pub enum FrameBufferDepthTextureFormat {
    /// 16-битный компонент глубины
    DepthComponent16Bit = gl::DEPTH_COMPONENT16,
    /// 24-битный компонент глубины
    #[default]
    DepthComponent24Bit = gl::DEPTH_COMPONENT24,
    /// 32-битный компонент глубины
    DepthComponent32Bit = gl::DEPTH_COMPONENT32,
    /// Компонент глубины в формате 32-битного числа с плавающей точкой
    DepthComponentFloat = gl::DEPTH_COMPONENT32F,
}

#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr, Default)]
#[repr(u32)]
pub enum FrameBufferStencilTextureFormat {
    /// 1-битный компонент трафарета
    StencilIndex1Bit = gl::STENCIL_INDEX1,
    /// 4-битный компонент трафарета
    StencilIndex4Bit = gl::STENCIL_INDEX4,
    /// 8-битный компонент трафарета
    StencilIndex8Bit = gl::STENCIL_INDEX8,
    /// 16-битный компонент трафарета
    #[default]
    StencilIndex16Bit = gl::STENCIL_INDEX16,
}

#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr, Default)]
#[repr(u32)]
pub enum FrameBufferDepthStencilTextureFormat {
    /// 24-битный компонент глубины и 8-битный компонент трафарета
    #[default]
    Depth24BitStencil8Bit = gl::DEPTH24_STENCIL8,
    /// 32-битный компонент глубины и 8-битный компонент трафарета
    Depth32BitStencil8Bit = gl::DEPTH32F_STENCIL8,
}

impl_gl_enum_traits!(
    FrameBufferTarget,
    FrameBufferDepthTextureFormat,
    FrameBufferStencilTextureFormat,
    FrameBufferDepthStencilTextureFormat,
);

#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq)]
pub enum FrameBufferTextureAttachment {
    Color {
        index: u32,
        format: FrameBufferColorTextureFormat,
    },
    Depth(FrameBufferDepthTextureFormat),
    Stencil(FrameBufferStencilTextureFormat),
    DepthStencil(FrameBufferDepthStencilTextureFormat),
}

/// Параметры `glTexImage2D`, соответствующие формату текстуры framebuffer.
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq)]
struct FrameBufferTextureImageParameters {
    /// Sized internal format (параметр `internalformat`).
    internal_format: i32,
    /// Формат исходных данных (параметр `format`).
    format: u32,
    /// Тип исходных данных (параметр `type`).
    data_type: u32,
}

impl FrameBufferTextureAttachment {
    /// Получить совместимые параметры `glTexImage2D` для выбранного хранилища.
    fn get_opengl_image_parameters(&self) -> SimpleResult<FrameBufferTextureImageParameters> {
        let (internal_format, format, data_type) = match self {
            Self::Color {
                format: storage, ..
            } => {
                let (format, data_type) = match storage {
                    FrameBufferColorTextureFormat::Red8Bit => (gl::RED, gl::UNSIGNED_BYTE),
                    FrameBufferColorTextureFormat::RedGreen8Bit => (gl::RG, gl::UNSIGNED_BYTE),
                    FrameBufferColorTextureFormat::RedGreenBlue8Bit => (gl::RGB, gl::UNSIGNED_BYTE),
                    FrameBufferColorTextureFormat::RedGreenBlueAlpha8Bit => {
                        (gl::RGBA, gl::UNSIGNED_BYTE)
                    }
                    FrameBufferColorTextureFormat::RedFloat => (gl::RED, gl::FLOAT),
                    FrameBufferColorTextureFormat::RedGreenBlueFloat => (gl::RGB, gl::FLOAT),
                    FrameBufferColorTextureFormat::RedGreenBlueAlphaFloat => (gl::RGBA, gl::FLOAT),
                };
                (*storage as u32, format, data_type)
            }
            Self::Depth(storage) => {
                let data_type = match storage {
                    FrameBufferDepthTextureFormat::DepthComponent16Bit => gl::UNSIGNED_SHORT,
                    FrameBufferDepthTextureFormat::DepthComponent24Bit
                    | FrameBufferDepthTextureFormat::DepthComponent32Bit => gl::UNSIGNED_INT,
                    FrameBufferDepthTextureFormat::DepthComponentFloat => gl::FLOAT,
                };
                (*storage as u32, gl::DEPTH_COMPONENT, data_type)
            }
            Self::Stencil(storage) => {
                let data_type = match storage {
                    FrameBufferStencilTextureFormat::StencilIndex1Bit
                    | FrameBufferStencilTextureFormat::StencilIndex4Bit
                    | FrameBufferStencilTextureFormat::StencilIndex8Bit => gl::UNSIGNED_BYTE,
                    FrameBufferStencilTextureFormat::StencilIndex16Bit => gl::UNSIGNED_SHORT,
                };
                (*storage as u32, gl::STENCIL_INDEX, data_type)
            }
            Self::DepthStencil(storage) => {
                let data_type = match storage {
                    FrameBufferDepthStencilTextureFormat::Depth24BitStencil8Bit => {
                        gl::UNSIGNED_INT_24_8
                    }
                    FrameBufferDepthStencilTextureFormat::Depth32BitStencil8Bit => {
                        gl::FLOAT_32_UNSIGNED_INT_24_8_REV
                    }
                };
                (*storage as u32, gl::DEPTH_STENCIL, data_type)
            }
        };

        Ok(FrameBufferTextureImageParameters {
            internal_format: i32::try_from(internal_format)
                .map_err(|err| simple_error!(err.to_string()))?,
            format,
            data_type,
        })
    }

    /// Проверить, что индекс цветовой привязки не превышает лимит GPU
    pub fn validate(&self, context: &OpenGlContext) -> SimpleResult<()> {
        let max_color_attachments = context.get_limits().get_max_color_attachments();
        if let Self::Color { index, .. } = *self {
            if index >= max_color_attachments {
                Err(simple_error!(
                    "Color attachment index is too big: {}. Max allowed index is {}.",
                    index,
                    max_color_attachments - 1
                ))
            } else {
                Ok(())
            }
        } else {
            Ok(())
        }
    }

    /// Получить константу OpenGL для точки привязки
    pub fn get_opengl_attachment(&self) -> u32 {
        match self {
            Self::Color { index, .. } => gl::COLOR_ATTACHMENT0 + *index,
            Self::Depth(_) => gl::DEPTH_ATTACHMENT,
            Self::Stencil(_) => gl::STENCIL_ATTACHMENT,
            Self::DepthStencil(_) => gl::DEPTH_STENCIL_ATTACHMENT,
        }
    }
}
impl Default for FrameBufferTextureAttachment {
    fn default() -> Self {
        Self::Color {
            index: 0,
            format: FrameBufferColorTextureFormat::default(),
        }
    }
}

/// Конфигурация буфера кадра
#[derive(Debug, Clone, Copy)]
pub struct FrameBufferConfig {
    /// Правило присоединения к буферу кадра
    pub frame_attachment: FrameBufferTextureAttachment,
    /// Опциональный буфер отрисовки (для depth-only FBO не нужен -> None)
    pub render_buffer_attachment: Option<RenderBufferAttachment>,
    /// Режим записи в цветовой буфер. Если настройка отсутствует (`None`), автоматически
    /// выбирается единственный цветовой attachment или `GL_NONE`, если их нет.
    pub draw_buffer_mode: Option<DrawBufferMode>,
    /// Режим чтения из цветового буфера. Если настройка отсутствует (`None`), автоматически
    /// выбирается единственный цветовой attachment или `GL_NONE`, если их нет.
    pub read_buffer_mode: Option<ReadBufferMode>,
    /// Оборачивание текстуры (`ClampToBorder` для карты теней; `None` — дефолт OpenGL)
    pub texture_wrap_mode: Option<MipmappedTextureWrapMode>,
    /// Цвет границы при `ClampToBorder` (для карты теней — `LinSrgba::new(1.0, 1.0, 1.0, 1.0)`)
    pub texture_border_color: Option<TextureBorderColor>,
}
impl Default for FrameBufferConfig {
    fn default() -> Self {
        Self {
            frame_attachment: Default::default(),
            render_buffer_attachment: Some(RenderBufferAttachment::Depth(
                RenderBufferDepthStorageType::default(),
            )),
            draw_buffer_mode: None,
            read_buffer_mode: None,
            texture_wrap_mode: None,
            texture_border_color: None,
        }
    }
}
impl FrameBufferConfig {
    /// Пресет для карты теней: только depth-текстура без цветовых вложений.
    pub fn shadows_preset() -> Self {
        use palette::LinSrgba;
        Self {
            frame_attachment: FrameBufferTextureAttachment::Depth(
                FrameBufferDepthTextureFormat::DepthComponent24Bit,
            ),
            render_buffer_attachment: None,
            draw_buffer_mode: None,
            read_buffer_mode: None,
            texture_wrap_mode: Some(MipmappedTextureWrapMode::ClampToBorder),
            texture_border_color: Some(LinSrgba::new(1.0, 1.0, 1.0, 1.0).into()),
        }
    }
}

fn color_attachment_indices(config: FrameBufferConfig) -> Vec<u32> {
    let mut indices = Vec::with_capacity(2);
    if let FrameBufferTextureAttachment::Color { index, .. } = config.frame_attachment {
        indices.push(index);
    }
    if let Some(RenderBufferAttachment::Color { index, .. }) = config.render_buffer_attachment {
        indices.push(index);
    }
    indices
}

fn resolve_color_buffer_index(
    requested_index: Option<Option<u32>>,
    attached_indices: &[u32],
    buffer_name: &str,
) -> SimpleResult<Option<u32>> {
    let index = match requested_index {
        Some(index) => index,
        None => match attached_indices {
            [] => None,
            [index] => Some(*index),
            _ => {
                return Err(simple_error!(
                    "Multiple color attachments are configured; specify the {} mode explicitly",
                    buffer_name
                ));
            }
        },
    };

    if let Some(index) = index {
        if !attached_indices.contains(&index) {
            return Err(simple_error!(
                "The {} mode selects color attachment {}, but it is not attached",
                buffer_name,
                index
            ));
        }
    }

    Ok(index)
}

fn resolve_draw_buffer_mode(
    requested_mode: Option<DrawBufferMode>,
    attached_indices: &[u32],
) -> SimpleResult<DrawBufferMode> {
    let requested_index = match requested_mode {
        None => None,
        Some(DrawBufferMode::None) => Some(None),
        Some(DrawBufferMode::ColorAttachment(index)) => Some(Some(index)),
        Some(_) => {
            return Err(simple_error!(
                "Window-system draw buffer modes cannot be used with a framebuffer object"
            ));
        }
    };

    Ok(
        match resolve_color_buffer_index(requested_index, attached_indices, "draw buffer")? {
            Some(index) => DrawBufferMode::ColorAttachment(index),
            None => DrawBufferMode::None,
        },
    )
}

fn resolve_read_buffer_mode(
    requested_mode: Option<ReadBufferMode>,
    attached_indices: &[u32],
) -> SimpleResult<ReadBufferMode> {
    let requested_index = match requested_mode {
        None => None,
        Some(ReadBufferMode::None) => Some(None),
        Some(ReadBufferMode::ColorAttachment(index)) => Some(Some(index)),
        Some(_) => {
            return Err(simple_error!(
                "Window-system read buffer modes cannot be used with a framebuffer object"
            ));
        }
    };

    Ok(
        match resolve_color_buffer_index(requested_index, attached_indices, "read buffer")? {
            Some(index) => ReadBufferMode::ColorAttachment(index),
            None => ReadBufferMode::None,
        },
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AttachmentPoint {
    Color(u32),
    Depth,
    Stencil,
}

fn texture_attachment_points(
    attachment: FrameBufferTextureAttachment,
) -> [Option<AttachmentPoint>; 2] {
    match attachment {
        FrameBufferTextureAttachment::Color { index, .. } => {
            [Some(AttachmentPoint::Color(index)), None]
        }
        FrameBufferTextureAttachment::Depth(_) => [Some(AttachmentPoint::Depth), None],
        FrameBufferTextureAttachment::Stencil(_) => [Some(AttachmentPoint::Stencil), None],
        FrameBufferTextureAttachment::DepthStencil(_) => {
            [Some(AttachmentPoint::Depth), Some(AttachmentPoint::Stencil)]
        }
    }
}

fn render_buffer_attachment_points(
    attachment: RenderBufferAttachment,
) -> [Option<AttachmentPoint>; 2] {
    match attachment {
        RenderBufferAttachment::Color { index, .. } => [Some(AttachmentPoint::Color(index)), None],
        RenderBufferAttachment::Depth(_) => [Some(AttachmentPoint::Depth), None],
        RenderBufferAttachment::Stencil(_) => [Some(AttachmentPoint::Stencil), None],
        RenderBufferAttachment::DepthStencil(_) => {
            [Some(AttachmentPoint::Depth), Some(AttachmentPoint::Stencil)]
        }
    }
}

fn attachments_overlap(
    frame_attachment: FrameBufferTextureAttachment,
    render_buffer_attachment: RenderBufferAttachment,
) -> bool {
    let texture_points = texture_attachment_points(frame_attachment);
    let render_buffer_points = render_buffer_attachment_points(render_buffer_attachment);

    texture_points.iter().flatten().any(|texture_point| {
        render_buffer_points
            .iter()
            .flatten()
            .any(|render_buffer_point| texture_point == render_buffer_point)
    })
}

/// Буфер кадра
pub struct FrameBuffer {
    /// Идентификатор буфера кадра
    id: FrameBufferId,
    /// Ширина кадра в пикселях
    width: u32,
    /// Высота кадра в пикселях
    height: u32,
    /// Конфигурация буфера
    config: FrameBufferConfig,
    /// Отправитель команд OpenGL
    render_producer: RenderQueueCommandProducer,
}
impl Drop for FrameBuffer {
    fn drop(&mut self) {
        let id = self.id;
        let context_id = self.render_producer.get_context_id();
        let _ = self.render_producer.publish(
            move |context: &mut OpenGlContext<'_>| -> SimpleResult<()> {
                context.ensure_same(context_id)?;
                context.ensure_current()?;

                let maybe_descriptor = context
                    .get_handlers_registry_mut()
                    .get_frame_buffers_mapper_mut()
                    .remove_native_descriptor(id);
                if let Some(descriptor) = maybe_descriptor {
                    context.delete_texture(descriptor.get_texture_id())?;
                    unsafe {
                        if let Some(render_buffer_id) = descriptor.get_render_buffer_id() {
                            gl::DeleteRenderbuffers(1, &render_buffer_id.get());
                        }
                        gl::DeleteFramebuffers(1, &descriptor.get_frame_buffer_id().get());
                    }
                } else {
                    log::error!("Cannot find OpenGL descriptor for frame buffer {}", id);
                }

                Ok(())
            },
        );
    }
}
impl Bindable for FrameBuffer {
    type BindingValue = u32;

    type BindingTarget = FrameBufferTarget;

    fn get_previous_binding(
        context: &mut OpenGlContext<'_>,
        target: Self::BindingTarget,
    ) -> SimpleResult<Self::BindingValue> {
        context.ensure_current()?;

        let mut previous_id = 0;
        unsafe {
            gl::GetIntegerv(target.to_binding_param(), &mut previous_id);
        }
        Ok(previous_id as u32)
    }

    fn bind_value(
        context: &mut OpenGlContext<'_>,
        binding: Self::BindingValue,
        target: Self::BindingTarget,
    ) -> SimpleResult<()> {
        context.ensure_current()?;

        unsafe {
            gl::BindFramebuffer(target as u32, binding);
        }
        Ok(())
    }

    fn get_binding_value(
        &self,
        _: Self::BindingTarget,
        context: &OpenGlContext,
    ) -> SimpleResult<Self::BindingValue> {
        context.ensure_current()?;
        let descriptor = context
            .get_handlers_registry()
            .get_frame_buffers_mapper()
            .get_native_descriptor(self.id)
            .ok_or_else(|| simple_error!("Frame buffer {} not found", self.id))?;
        Ok(descriptor.get_frame_buffer_id().get())
    }
}
impl FrameBuffer {
    /// Создать буфер кадра в текущем контексте OpenGL
    pub fn try_new_in_context(
        context: &mut OpenGlContext,
        width: u32,
        height: u32,
        maybe_options: Option<FrameBufferConfig>,
    ) -> SimpleResult<Self> {
        let config: FrameBufferConfig = maybe_options.unwrap_or_default();
        if let Some(render_buffer_attachment) = config.render_buffer_attachment
            && attachments_overlap(config.frame_attachment, render_buffer_attachment)
        {
            return Err(simple_error!(
                "Frame buffer texture and renderbuffer attachments overlap"
            ));
        }

        if width == 0 || height == 0 {
            return Err(simple_error!(
                "Frame buffer width and height must be greater than zero"
            ));
        }

        let id = FrameBufferId::next();

        // Валидация размеров текстуры
        let gl_width = i32::try_from(width).map_err(|err| simple_error!(err.to_string()))?;
        let gl_height = i32::try_from(height).map_err(|err| simple_error!(err.to_string()))?;

        // Параметры формата текстуры и режимы чтения/записи для этого FBO.
        let texture_image_parameters = config.frame_attachment.get_opengl_image_parameters()?;
        let color_attachments = color_attachment_indices(config);
        let draw_buffer_mode =
            resolve_draw_buffer_mode(config.draw_buffer_mode, &color_attachments)?;
        let read_buffer_mode =
            resolve_read_buffer_mode(config.read_buffer_mode, &color_attachments)?;

        let frame_buffer_target = FrameBufferTarget::DrawFramebuffer;
        let texture_target = MipmappedTextureTarget::Texture2d;

        let context_id = context.get_id();
        Self::init(
            context,
            id,
            context_id,
            config,
            draw_buffer_mode,
            read_buffer_mode,
            gl_width,
            gl_height,
            frame_buffer_target,
            texture_target,
            texture_image_parameters,
        )?;

        Ok(Self {
            id,
            width,
            height,
            config,
            render_producer: context.render_command_producer(),
        })
    }

    /// Создать буфер кадра асинхронно через очередь команд OpenGL
    pub async fn try_new(
        render_producer: RenderQueueCommandProducer,
        width: u32,
        height: u32,
        maybe_options: Option<FrameBufferConfig>,
    ) -> SimpleResult<Self> {
        let config: FrameBufferConfig = maybe_options.unwrap_or_default();
        if let Some(render_buffer_attachment) = config.render_buffer_attachment
            && attachments_overlap(config.frame_attachment, render_buffer_attachment)
        {
            return Err(simple_error!(
                "Frame buffer texture and renderbuffer attachments overlap"
            ));
        }

        if width == 0 || height == 0 {
            return Err(simple_error!(
                "Frame buffer width and height must be greater than zero"
            ));
        }

        let id = FrameBufferId::next();
        let init_handle = Self::schedule_init(id, render_producer.clone(), width, height, config)?;
        init_handle.await??;

        Ok(Self {
            id,
            width,
            height,
            config,
            render_producer: render_producer.clone(),
        })
    }

    /// Изменить размер кадра для буфера отрисовки внутри контекста OpenGL
    pub fn resize(
        &mut self,
        context: &mut OpenGlContext,
        width: u32,
        height: u32,
    ) -> SimpleResult<()> {
        let context_id = self.render_producer.get_context_id();
        context.ensure_same(context_id)?;
        context.ensure_current()?;

        // Если размеры не поменялись, то ничего делать не надо
        if self.width == width && self.height == height {
            return Ok(());
        }
        // Нулевые размеры при смене размера кадра могут возникнуть при сворачивании окна, тоже ничего не делаем.
        if width == 0 || height == 0 {
            return Ok(());
        }

        // Валидация размеров текстуры
        let gl_width = i32::try_from(width).map_err(|err| simple_error!(err.to_string()))?;
        let gl_height = i32::try_from(height).map_err(|err| simple_error!(err.to_string()))?;

        // Параметры формата текстуры и режимы чтения/записи для этого FBO.
        let texture_image_parameters =
            self.config.frame_attachment.get_opengl_image_parameters()?;
        let color_attachments = color_attachment_indices(self.config);
        let draw_buffer_mode =
            resolve_draw_buffer_mode(self.config.draw_buffer_mode, &color_attachments)?;
        let read_buffer_mode =
            resolve_read_buffer_mode(self.config.read_buffer_mode, &color_attachments)?;

        let frame_buffer_target = FrameBufferTarget::DrawFramebuffer;
        let texture_target = MipmappedTextureTarget::Texture2d;

        Self::init(
            context,
            self.id,
            context_id,
            self.config,
            draw_buffer_mode,
            read_buffer_mode,
            gl_width,
            gl_height,
            frame_buffer_target,
            texture_target,
            texture_image_parameters,
        )?;

        self.width = width;
        self.height = height;

        Ok(())
    }

    /// Привязать главный (нулевой) буфер кадра для записи
    pub fn bind_default(context: &mut OpenGlContext<'_>) -> SimpleResult<()> {
        <Self as Bindable>::bind_value(context, 0, FrameBufferTarget::DrawFramebuffer)
    }

    /// Привязать буфер для записи без сохранения предыдущей привязки.
    ///
    /// В отличие от [`FrameBuffer::bind`], не возвращает RAII-guard: вызывающий код
    /// сам отвечает за восстановление привязки. Удобно, когда буферы переключаются
    /// многократно внутри одного прохода.
    pub fn bind_without_restore(&self, context: &mut OpenGlContext<'_>) -> SimpleResult<()> {
        context.ensure_same(self.render_producer.get_context_id())?;
        context.ensure_current()?;

        let descriptor = context
            .get_handlers_registry()
            .get_frame_buffers_mapper()
            .get_native_descriptor(self.id)
            .ok_or_else(|| simple_error!("Frame buffer {} not found", self.id))?;

        <Self as Bindable>::bind_value(
            context,
            descriptor.get_frame_buffer_id().get(),
            FrameBufferTarget::DrawFramebuffer,
        )
    }

    /// Сделать буфер текущим
    pub fn bind<'guard, 'native>(
        &self,
        context: &'guard mut OpenGlContext<'native>,
        target: FrameBufferTarget,
    ) -> SimpleResult<CommonBindingGuard<'guard, 'native, Self>> {
        context.ensure_same(self.render_producer.get_context_id())?;
        context.ensure_current()?;

        let descriptor = context
            .get_handlers_registry()
            .get_frame_buffers_mapper()
            .get_native_descriptor(self.id)
            .ok_or_else(|| simple_error!("Frame buffer {} not found", self.id))?;

        CommonBindingGuard::try_new(
            context,
            descriptor.get_frame_buffer_id().get(),
            Some(target),
        )
    }

    /// Выполнить операции, пока буфер кадра привязан
    pub fn with_bound<R, F>(
        &self,
        target: FrameBufferTarget,
        callback: F,
    ) -> RenderTaskHandle<SimpleResult<R>>
    where
        R: Send + Sync + 'static,
        F: FnOnce(&mut CommonBindingGuard<Self>) -> SimpleResult<R> + Send + 'static,
    {
        let id = self.id;
        let context_id = self.render_producer.get_context_id();
        self.render_producer
            .publish(move |context: &mut OpenGlContext| -> SimpleResult<R> {
                context.ensure_same(context_id)?;
                context.ensure_current()?;

                let descriptor = context
                    .get_handlers_registry()
                    .get_frame_buffers_mapper()
                    .get_native_descriptor(id)
                    .ok_or_else(|| simple_error!("Frame buffer {} not found", id))?;

                let mut binding_guard = CommonBindingGuard::<Self>::try_new(
                    context,
                    descriptor.get_frame_buffer_id().get(),
                    Some(target),
                )?;

                callback(&mut binding_guard)
            })
    }

    /// Сделать текстуру буфера текущей
    pub fn bind_texture<'guard, 'native>(
        &self,
        context: &'guard mut OpenGlContext<'native>,
        unit: TextureUnit,
    ) -> SimpleResult<TextureBindingGuard<'guard, 'native>> {
        context.ensure_same(self.render_producer.get_context_id())?;
        context.ensure_current()?;

        let descriptor = context
            .get_handlers_registry()
            .get_frame_buffers_mapper()
            .get_native_descriptor(self.id)
            .ok_or_else(|| simple_error!("Frame buffer {} not found", self.id))?;

        TextureBindingGuard::try_new(
            context,
            MipmappedTextureTarget::Texture2d.into(),
            descriptor.get_texture_id(),
            unit,
        )
    }

    pub fn get_id(&self) -> FrameBufferId {
        self.id
    }

    /// Получить ширину кадра для буфера
    pub fn get_width(&self) -> u32 {
        self.width
    }

    /// Получить высоту кадра для буфера
    pub fn get_height(&self) -> u32 {
        self.height
    }

    /// Запланировать инициализацию буфера кадров.
    fn schedule_init(
        id: FrameBufferId,
        render_producer: RenderQueueCommandProducer,
        width: u32,
        height: u32,
        config: FrameBufferConfig,
    ) -> SimpleResult<RenderTaskHandle<SimpleResult<()>>> {
        let context_id = render_producer.get_context_id();

        // Валидация размеров текстуры
        let gl_width = i32::try_from(width).map_err(|err| simple_error!(err.to_string()))?;
        let gl_height = i32::try_from(height).map_err(|err| simple_error!(err.to_string()))?;

        // Параметры формата текстуры и режимы чтения/записи для этого FBO.
        let texture_image_parameters = config.frame_attachment.get_opengl_image_parameters()?;
        let color_attachments = color_attachment_indices(config);
        let draw_buffer_mode =
            resolve_draw_buffer_mode(config.draw_buffer_mode, &color_attachments)?;
        let read_buffer_mode =
            resolve_read_buffer_mode(config.read_buffer_mode, &color_attachments)?;

        let frame_buffer_target = FrameBufferTarget::DrawFramebuffer;
        let texture_target = MipmappedTextureTarget::Texture2d;

        Ok(
            render_producer.publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
                Self::init(
                    context,
                    id,
                    context_id,
                    config,
                    draw_buffer_mode,
                    read_buffer_mode,
                    gl_width,
                    gl_height,
                    frame_buffer_target,
                    texture_target,
                    texture_image_parameters,
                )
            }),
        )
    }

    /// Инициализация буфера кадров
    fn init(
        context: &mut OpenGlContext,
        id: FrameBufferId,
        context_id: OpenGlContextId,
        config: FrameBufferConfig,
        draw_buffer_mode: DrawBufferMode,
        read_buffer_mode: ReadBufferMode,
        gl_width: i32,
        gl_height: i32,
        frame_buffer_target: FrameBufferTarget,
        texture_target: MipmappedTextureTarget,
        texture_image_parameters: FrameBufferTextureImageParameters,
    ) -> SimpleResult<()> {
        context.ensure_same(context_id)?;
        context.ensure_current()?;

        config.frame_attachment.validate(context)?;
        if let Some(render_buffer_attachment) = config.render_buffer_attachment {
            render_buffer_attachment.validate(context)?;
        }
        draw_buffer_mode.validate(context)?;
        read_buffer_mode.validate(context)?;

        let max_texture_size = {
            let limits = context.get_limits();
            limits
                .get_max_texture_size()
                .min(limits.get_max_render_buffer_size())
        };
        if gl_width > max_texture_size {
            return Err(simple_error!(
                "Frame buffer width is too large: {}px. Max allowed width is {}px",
                gl_width,
                max_texture_size
            ));
        }
        if gl_height > max_texture_size {
            return Err(simple_error!(
                "Frame buffer height is too large: {}px. Max allowed height is {}px",
                gl_height,
                max_texture_size
            ));
        }

        // Создаем очередь "отката" для корректного освобождения ресурсов при ошибках
        let mut cancelations = Rollbacker::new();

        // Этап 1. Создаем буфер кадра

        // Создаем буфер
        let mut frame_buffer_id = 0;
        unsafe {
            gl::GenFramebuffers(1, &mut frame_buffer_id);
        }
        let frame_buffer_id = NonZeroU32::new(frame_buffer_id)
            .ok_or_else(|| simple_error!("Failed to create frame buffer descriptor"))?;

        // Удаляем буфер отрисовки при ошибках
        cancelations.add_step(move || unsafe {
            gl::DeleteFramebuffers(1, &frame_buffer_id.get());
        });

        // Делаем буфер текущим
        let mut buffer_bind_guard = CommonBindingGuard::<Self>::try_new(
            context,
            frame_buffer_id.get(),
            Some(frame_buffer_target),
        )?;
        // ReadBuffer действует на отдельную привязку READ_FRAMEBUFFER.
        let mut read_buffer_bind_guard = CommonBindingGuard::<Self>::try_new(
            buffer_bind_guard.get_context_mut(),
            frame_buffer_id.get(),
            Some(FrameBufferTarget::ReadFramebuffer),
        )?;

        // Этап 2. Создаем и привязываем текстуру

        // Создаем дескриптор текстуры в OpenGL
        let mut texture_id = 0;
        unsafe {
            gl::GenTextures(1, &mut texture_id);
        }
        let texture_id = NonZeroU32::new(texture_id)
            .ok_or_else(|| simple_error!("Failed to create texture descriptor"))?;

        // Временная текстура ещё не зарегистрирована; guard сначала восстановит прежнюю привязку.
        cancelations.add_step(move || unsafe {
            gl::DeleteTextures(1, &texture_id.get());
        });

        // Делаем текстуру текущей (на время выполнения метода)
        let mut texture_binding_guard = TextureBindingGuard::try_new(
            read_buffer_bind_guard.get_context_mut(),
            texture_target.into(),
            texture_id,
            TextureUnit::ZERO_UNIT,
        )?;

        // Выделяем память на GPU под текстуру
        unsafe {
            gl::TexImage2D(
                texture_target as u32,
                0,
                texture_image_parameters.internal_format,
                gl_width,
                gl_height,
                0,
                texture_image_parameters.format,
                texture_image_parameters.data_type,
                std::ptr::null(),
            );
        }

        // Настраиваем фильтрацию для текстуры
        let params_wizard =
            BaseTextureParametersWizard::new(texture_binding_guard.get_context(), texture_target);
        params_wizard.apply(TextureMagFilter::Nearest)?;
        params_wizard.apply(BaseTextureMinFilter::Nearest)?;
        if let Some(wrap_mode) = config.texture_wrap_mode {
            params_wizard.apply(MipmappedTextureWrap::new(TextureWrapAxis::S, wrap_mode))?;
            params_wizard.apply(MipmappedTextureWrap::new(TextureWrapAxis::T, wrap_mode))?;
        }
        if let Some(border_color) = config.texture_border_color {
            params_wizard.apply(border_color)?;
        }

        // Прикрепляем текстуру к буферу кадра
        unsafe {
            gl::FramebufferTexture2D(
                frame_buffer_target as u32,
                config.frame_attachment.get_opengl_attachment(),
                texture_target as u32,
                texture_id.get(),
                0,
            );
        }

        // Этап 3. Создаем буфер отрисовки, если требуется
        let render_buffer_id: Option<NonZeroU32> =
            if let Some(render_buffer_attachment) = config.render_buffer_attachment {
                // Создаем дескриптор буфера
                let mut render_buffer_id = 0;
                unsafe {
                    gl::GenRenderbuffers(1, &mut render_buffer_id);
                }
                let render_buffer_id = NonZeroU32::new(render_buffer_id)
                    .ok_or_else(|| simple_error!("Failed to create render buffer descriptor"))?;

                // Удаляем буфер отрисовки при ошибках
                cancelations.add_step(move || unsafe {
                    gl::DeleteRenderbuffers(1, &render_buffer_id.get());
                });

                // Привязываем буфер отрисовки
                let _render_buffer_binding = CommonBindingGuard::<RenderBufferBindable>::try_new(
                    texture_binding_guard.get_context_mut(),
                    render_buffer_id.get(),
                    Some(()),
                )?;

                unsafe {
                    gl::RenderbufferStorage(
                        gl::RENDERBUFFER,
                        render_buffer_attachment.get_opengl_storage(),
                        gl_width,
                        gl_height,
                    );
                    gl::FramebufferRenderbuffer(
                        frame_buffer_target as u32,
                        render_buffer_attachment.get_opengl_attachment(),
                        gl::RENDERBUFFER,
                        render_buffer_id.get(),
                    );
                }

                Some(render_buffer_id)
            } else {
                None
            };

        // Этап 4: Настраиваем выбор цветового буфера для чтения и записи.
        // Оба режима являются состоянием соответствующего привязанного FBO.
        draw_buffer_mode.apply(texture_binding_guard.get_context())?;
        read_buffer_mode.apply(texture_binding_guard.get_context())?;

        // Удаляем старые ресурсы, если такие есть
        let maybe_old_descriptor = texture_binding_guard
            .get_context_mut()
            .get_handlers_registry_mut()
            .get_frame_buffers_mapper_mut()
            .remove_native_descriptor(id);
        if let Some(old_descriptor) = maybe_old_descriptor {
            let context = texture_binding_guard.get_context_mut();
            context.delete_texture(old_descriptor.get_texture_id())?;
            unsafe {
                if let Some(render_buffer_id) = old_descriptor.get_render_buffer_id() {
                    gl::DeleteRenderbuffers(1, &render_buffer_id.get());
                }
                gl::DeleteFramebuffers(1, &old_descriptor.get_frame_buffer_id().get());
            }
        }

        // Сохраняем дескриптор буфера в реестре
        texture_binding_guard
            .get_context_mut()
            .get_handlers_registry_mut()
            .get_frame_buffers_mapper_mut()
            .set_native_descriptor(
                id,
                FrameBufferDescriptor::new(frame_buffer_id, render_buffer_id, texture_id),
            );

        // Этап 5: Проверяем, что буфер кадра "собрался" корректно
        {
            let status = unsafe { gl::CheckFramebufferStatus(frame_buffer_target as u32) };
            if status != gl::FRAMEBUFFER_COMPLETE {
                let head = format!("Frame buffer error {:#x}", status);
                let tail = format!(
                    "Frame buffer attachment: {:?}. Render buffer attachment: {:?}. \
                        Draw buffer mode: {:?}. Read buffer mode: {:?}",
                    config.frame_attachment,
                    config.render_buffer_attachment,
                    draw_buffer_mode,
                    read_buffer_mode
                );
                let str_status = match status {
                    gl::FRAMEBUFFER_UNDEFINED => "undefined buffer",
                    gl::FRAMEBUFFER_INCOMPLETE_ATTACHMENT => "incomplete frame buffer attachment",
                    gl::FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT => "missing attachment",
                    gl::FRAMEBUFFER_INCOMPLETE_DRAW_BUFFER => "incomplete draw buffer",
                    gl::FRAMEBUFFER_INCOMPLETE_READ_BUFFER => "incomplete read buffer",
                    gl::FRAMEBUFFER_INCOMPLETE_MULTISAMPLE => "incomplete multisample",
                    gl::FRAMEBUFFER_INCOMPLETE_LAYER_TARGETS => "incomplete layer targets",
                    gl::FRAMEBUFFER_UNSUPPORTED => "unsupported",
                    _ => "unknown",
                };
                Err(simple_error!("{}: {}. {}", head, str_status, tail))
            } else {
                Ok(())
            }
        }?;

        // Все ресурсы успешно созданы и зарегистрированы, откат не нужен
        cancelations.clear();

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texture_color(index: u32) -> FrameBufferTextureAttachment {
        FrameBufferTextureAttachment::Color {
            index,
            format: FrameBufferColorTextureFormat::default(),
        }
    }

    fn renderbuffer_color(index: u32) -> RenderBufferAttachment {
        RenderBufferAttachment::Color {
            index,
            storage: super::super::render_buffer::RenderBufferColorStorageType::default(),
        }
    }

    #[test]
    fn attachments_overlap_for_same_color_index_only() {
        assert!(attachments_overlap(texture_color(0), renderbuffer_color(0)));
        assert!(!attachments_overlap(
            texture_color(0),
            renderbuffer_color(1)
        ));
    }

    #[test]
    fn depth_and_stencil_points_are_independent() {
        assert!(attachments_overlap(
            FrameBufferTextureAttachment::Depth(FrameBufferDepthTextureFormat::default()),
            RenderBufferAttachment::Depth(RenderBufferDepthStorageType::default()),
        ));
        assert!(attachments_overlap(
            FrameBufferTextureAttachment::Stencil(FrameBufferStencilTextureFormat::default()),
            RenderBufferAttachment::Stencil(
                super::super::render_buffer::RenderBufferStencilStorageType::default(),
            ),
        ));
        assert!(!attachments_overlap(
            FrameBufferTextureAttachment::Depth(FrameBufferDepthTextureFormat::default()),
            RenderBufferAttachment::Stencil(
                super::super::render_buffer::RenderBufferStencilStorageType::default(),
            ),
        ));
        assert!(!attachments_overlap(
            FrameBufferTextureAttachment::Stencil(FrameBufferStencilTextureFormat::default()),
            RenderBufferAttachment::Depth(RenderBufferDepthStorageType::default()),
        ));
    }

    #[test]
    fn depth_stencil_attachment_overlaps_both_component_points() {
        let combined_texture = FrameBufferTextureAttachment::DepthStencil(
            FrameBufferDepthStencilTextureFormat::default(),
        );
        assert!(attachments_overlap(
            combined_texture,
            RenderBufferAttachment::Depth(RenderBufferDepthStorageType::default()),
        ));
        assert!(attachments_overlap(
            combined_texture,
            RenderBufferAttachment::Stencil(
                super::super::render_buffer::RenderBufferStencilStorageType::default(),
            ),
        ));
        assert!(attachments_overlap(
            combined_texture,
            RenderBufferAttachment::DepthStencil(
                super::super::render_buffer::RenderBufferDepthStencilStorageType::default(),
            ),
        ));

        let combined_renderbuffer = RenderBufferAttachment::DepthStencil(
            super::super::render_buffer::RenderBufferDepthStencilStorageType::default(),
        );
        assert!(attachments_overlap(
            FrameBufferTextureAttachment::Depth(FrameBufferDepthTextureFormat::default()),
            combined_renderbuffer,
        ));
        assert!(attachments_overlap(
            FrameBufferTextureAttachment::Stencil(FrameBufferStencilTextureFormat::default()),
            combined_renderbuffer,
        ));
    }

    #[test]
    fn color_attachment_does_not_overlap_depth_or_stencil() {
        assert!(!attachments_overlap(
            texture_color(0),
            RenderBufferAttachment::Depth(RenderBufferDepthStorageType::default()),
        ));
        assert!(!attachments_overlap(
            texture_color(0),
            RenderBufferAttachment::Stencil(
                super::super::render_buffer::RenderBufferStencilStorageType::default(),
            ),
        ));
    }

    #[test]
    fn framebuffer_buffer_modes_are_inferred_from_color_attachments() {
        assert_eq!(
            resolve_draw_buffer_mode(None, &[2]).unwrap(),
            DrawBufferMode::ColorAttachment(2),
        );
        assert_eq!(
            resolve_read_buffer_mode(None, &[2]).unwrap(),
            ReadBufferMode::ColorAttachment(2),
        );
        assert_eq!(
            resolve_draw_buffer_mode(None, &[]).unwrap(),
            DrawBufferMode::None,
        );
        assert_eq!(
            resolve_read_buffer_mode(None, &[]).unwrap(),
            ReadBufferMode::None,
        );
        assert!(resolve_draw_buffer_mode(None, &[0, 1]).is_err());
        assert!(resolve_read_buffer_mode(None, &[0, 1]).is_err());
        assert_eq!(
            resolve_draw_buffer_mode(Some(DrawBufferMode::ColorAttachment(1)), &[0, 1]).unwrap(),
            DrawBufferMode::ColorAttachment(1),
        );
        assert_eq!(
            resolve_read_buffer_mode(Some(ReadBufferMode::ColorAttachment(1)), &[0, 1]).unwrap(),
            ReadBufferMode::ColorAttachment(1),
        );
    }

    #[test]
    fn framebuffer_buffer_modes_must_select_an_attached_color_target() {
        assert!(resolve_draw_buffer_mode(Some(DrawBufferMode::ColorAttachment(1)), &[0],).is_err());
        assert!(resolve_read_buffer_mode(Some(ReadBufferMode::ColorAttachment(1)), &[0],).is_err());
        assert!(resolve_draw_buffer_mode(Some(DrawBufferMode::Back), &[0]).is_err());
        assert!(resolve_read_buffer_mode(Some(ReadBufferMode::Back), &[0]).is_err());
    }
}
