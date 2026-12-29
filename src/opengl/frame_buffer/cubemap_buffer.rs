//! Кубический буфер кадра
//!
//! Кубический буфер глубины для карт теней точечных источников света (PointLight)

use super::super::binding::{Bindable, CommonBindingGuard};
use super::frame_buffer::FrameBufferTarget;
use super::read_draw::{DrawBufferMode, ReadBufferMode};
use crate::opengl::context::OpenGlContext;
use crate::opengl::handles::{FrameBufferDescriptor, FrameBufferId};
use crate::opengl::queue::RenderQueueCommandProducer;
use crate::opengl::texture::{
    BaseTextureMinFilter, MipmappedTextureParametersWizard, MipmappedTextureTarget,
    MipmappedTextureWrap, MipmappedTextureWrapMode, TextureBindingGuard, TextureMagFilter,
    TextureUnit, TextureWrapAxis,
};
use crate::utils::Rollbacker;
use simple_error::{SimpleResult, bail, simple_error};
use std::num::NonZeroU32;

/// Буфер кадра с кубической текстурой глубины (6 граней) для теней во все стороны
#[derive(Debug)]
pub struct CubemapDepthBuffer {
    /// Идентификатор
    id: FrameBufferId,
    /// Размер текстуры
    size: u32,
    /// Отправитель команд OpenGL
    render_producer: RenderQueueCommandProducer,
}
impl Bindable for CubemapDepthBuffer {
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
impl CubemapDepthBuffer {
    fn init(context: &mut OpenGlContext, size: u32) -> SimpleResult<FrameBufferId> {
        context.ensure_current()?;

        let frame_buffer_target = FrameBufferTarget::DrawFramebuffer;
        let texture_target = MipmappedTextureTarget::TextureCubeMap;

        if size == 0 {
            bail!("CubemapDepthBuffer size must be greater than 0");
        }
        let gl_size = i32::try_from(size).map_err(|err| simple_error!(err.to_string()))?;
        let max_size = context.get_limits().get_max_cube_map_texture_size();
        if gl_size > max_size {
            bail!(
                "Cubemap depth size {}px exceeds GPU limit {}px",
                size,
                max_size
            );
        }

        let id = FrameBufferId::next();

        let mut rollbacker = Rollbacker::new();

        // Этап 1. Создаём буфер кадра
        let mut frame_buffer_id = 0;
        unsafe {
            gl::GenFramebuffers(1, &mut frame_buffer_id);
        }
        let frame_buffer_id = NonZeroU32::new(frame_buffer_id)
            .ok_or_else(|| simple_error!("Failed to create framebuffer for depth cubemap"))?;
        rollbacker.add_step(move || unsafe {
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

        // Этап 2. Создаём кубическую текстуру глубины
        let mut texture_id = 0;
        unsafe {
            gl::GenTextures(1, &mut texture_id);
        }
        let texture_id = NonZeroU32::new(texture_id)
            .ok_or_else(|| simple_error!("Failed to create depth cubemap texture"))?;
        rollbacker.add_step(move || unsafe {
            gl::DeleteTextures(1, &texture_id.get());
        });

        // Делаем текстуру текущей (на время выполнения метода)
        let mut texture_binding_guard = TextureBindingGuard::try_new(
            read_buffer_bind_guard.get_context_mut(),
            texture_target.into(),
            texture_id,
            TextureUnit::ZERO_UNIT,
        )?;

        // Задаём грани текстуры: 24-битная глубина, как у карты теней направленного источника
        unsafe {
            for face in 0..6u32 {
                gl::TexImage2D(
                    gl::TEXTURE_CUBE_MAP_POSITIVE_X + face,
                    0,
                    gl::DEPTH_COMPONENT24 as i32,
                    gl_size,
                    gl_size,
                    0,
                    gl::DEPTH_COMPONENT,
                    gl::UNSIGNED_INT,
                    std::ptr::null(),
                );
            }
        }

        // Настраиваем текстуру: без фильтрации, с обрезкой по краям по всем трём осям
        {
            let wizard = MipmappedTextureParametersWizard::new(
                texture_binding_guard.get_context(),
                texture_target,
            );
            wizard.apply(BaseTextureMinFilter::Nearest)?;
            wizard.apply(TextureMagFilter::Nearest)?;
            for axis in [TextureWrapAxis::S, TextureWrapAxis::T, TextureWrapAxis::R] {
                wizard.apply(MipmappedTextureWrap::new(
                    axis,
                    MipmappedTextureWrapMode::ClampToEdge,
                ))?;
            }
        }

        // Этап 3. Прикрепляем все 6 граней сразу: слоистая привязка для отрисовки через Geometry Shader
        unsafe {
            gl::FramebufferTexture(
                frame_buffer_target as u32,
                gl::DEPTH_ATTACHMENT,
                texture_id.get(),
                0,
            );
        }

        // Буфер содержит только глубину, поэтому цветовых буферов отрисовки и чтения нет
        DrawBufferMode::None.apply(texture_binding_guard.get_context())?;
        ReadBufferMode::None.apply(texture_binding_guard.get_context())?;

        // Проверяем, что буфер кадра "собрался" корректно
        {
            let status = unsafe { gl::CheckFramebufferStatus(frame_buffer_target as u32) };
            if status != gl::FRAMEBUFFER_COMPLETE {
                let head = format!("Frame buffer error {:#x}", status);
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
                Err(simple_error!("{}: {}", head, str_status))
            } else {
                Ok(())
            }
        }?;

        // Сохраняем дескриптор буфера в реестре (идентификатор всегда новый, заменять нечего)
        texture_binding_guard
            .get_context_mut()
            .get_handlers_registry_mut()
            .get_frame_buffers_mapper_mut()
            .set_native_descriptor(
                id,
                FrameBufferDescriptor::new(frame_buffer_id, None, texture_id),
            );

        rollbacker.clear();

        Ok(id)
    }

    /// Асинхронно создать кубический буфер глубины
    pub async fn try_new(
        render_producer: RenderQueueCommandProducer,
        size: u32,
    ) -> SimpleResult<Self> {
        let task =
            render_producer.publish(move |context: &mut OpenGlContext| Self::init(context, size));
        let id = task.await??;

        Ok(Self {
            id,
            size,
            render_producer,
        })
    }

    /// Размер грани кубической текстуры в пикселях
    pub fn get_size(&self) -> u32 {
        self.size
    }

    /// Привязать буфер кадра для записи глубины (без авто-восстановления)
    pub fn bind_without_restore(&self, context: &mut OpenGlContext) -> SimpleResult<()> {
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

    /// Привязать кубическую текстуру глубины к текстурному слоту для чтения в шейдере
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
            MipmappedTextureTarget::TextureCubeMap.into(),
            descriptor.get_texture_id(),
            unit,
        )
    }
}

impl Drop for CubemapDepthBuffer {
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
