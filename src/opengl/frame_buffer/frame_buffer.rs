//! Буфер кадра

use super::super::context::OpenGlContext;
use super::super::handles::{FrameBufferDescriptor, FrameBufferId};
use super::super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::super::texture::{FrameBufferTexture, TextureUnit};
use super::render_buffer::{RenderBuffer, RenderBufferStorageType};
use simple_error::{SimpleResult, simple_error};
use std::num::NonZeroU32;

/// RAII-структура, удерживающая привязку буфера кадра, пока она существует
pub struct FrameBufferBindGuard<'guard, 'native> {
    /// Связанный контекст OpenGL
    context: &'guard mut OpenGlContext<'native>,
    /// Предыдущий идентификатор привязанного буфера (может быть 0 - это буфер окна)
    previous_id: u32,
    /// Следующий идентификатор привязанного буфера
    next_id: u32,
}
impl<'guard, 'native> FrameBufferBindGuard<'guard, 'native> {
    /// Создать привязку буфера кадра
    pub(super) fn try_new(
        context: &'guard mut OpenGlContext<'native>,
        next_id: NonZeroU32,
    ) -> SimpleResult<Self> {
        context.ensure_current()?;

        let next_id_raw = next_id.get();
        // Получаем текущий привязанный буфер
        let mut previous_id = 0;
        unsafe {
            gl::GetIntegerv(gl::FRAMEBUFFER_BINDING, &mut previous_id);
        }
        let previous_id_raw = previous_id as u32;
        if previous_id_raw != next_id_raw {
            unsafe {
                gl::BindFramebuffer(gl::FRAMEBUFFER, next_id_raw);
            }
        }

        Ok(Self {
            context,
            previous_id: previous_id_raw,
            next_id: next_id_raw,
        })
    }

    /// Получить связанный контекст OpenGL для чтения
    pub fn get_context(&self) -> &OpenGlContext<'native> {
        self.context
    }

    /// Получить связанный контекст OpenGL для записи
    pub fn get_context_mut(&mut self) -> &mut OpenGlContext<'native> {
        self.context
    }
}
impl Drop for FrameBufferBindGuard<'_, '_> {
    fn drop(&mut self) {
        if self.next_id != self.previous_id {
            unsafe {
                gl::BindFramebuffer(gl::FRAMEBUFFER, self.previous_id);
            }
        }
    }
}

/// Буфер кадра
pub struct FrameBuffer {
    /// Идентификатор буфера кадра
    id: FrameBufferId,
    /// Ширина кадра в пикселях
    width: usize,
    /// Высота кадра в пикселях
    height: usize,
    /// Отправитель команд OpenGL
    render_producer: RenderQueueCommandProducer,
    /// Дескриптор задания инициализации буфера
    init_handle: RenderTaskHandle<SimpleResult<()>>,
    /// Дескриптор привязки текстуры к буферу
    wire_texture_handle: RenderTaskHandle<SimpleResult<()>>,
    /// Дескриптор привязки буфера отрисовки к буферу
    wire_render_buffer_handle: RenderTaskHandle<SimpleResult<()>>,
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
                    unsafe {
                        gl::DeleteFramebuffers(1, &descriptor.get_opengl_id().get());
                    }
                } else {
                    log::error!("Cannot find OpenGL descriptor for frame buffer {}", id);
                }

                Ok(())
            },
        );
    }
}
impl FrameBuffer {
    pub fn try_new(
        width: usize,
        height: usize,
        render_producer: RenderQueueCommandProducer,
    ) -> SimpleResult<Self> {
        let id = FrameBufferId::next();
        let context_id = render_producer.get_context_id();

        // 1. Инициировать буфер
        let init_handle =
            render_producer.publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
                context.ensure_same(context_id)?;
                context.ensure_current()?;

                // Создаем буфер
                let mut opengl_id = 0;
                unsafe {
                    gl::GenFramebuffers(1, &mut opengl_id);
                }
                let opengl_id = NonZeroU32::new(opengl_id)
                    .ok_or_else(|| simple_error!("Failed to create frame buffer descriptor"))?;

                context
                    .get_handlers_registry_mut()
                    .get_frame_buffers_mapper_mut()
                    .set_native_descriptor(id, FrameBufferDescriptor::new(opengl_id, None));

                Ok(())
            });

        // Уничтожение буфера при ошибках
        let drop_frame_buffer = || {
            render_producer.publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
                context.ensure_same(context_id)?;
                context.ensure_current()?;

                let maybe_descriptor = context
                    .get_handlers_registry_mut()
                    .get_frame_buffers_mapper_mut()
                    .remove_native_descriptor(id);
                if let Some(descriptor) = maybe_descriptor {
                    unsafe {
                        gl::DeleteRenderbuffers(1, &descriptor.get_opengl_id().get());
                    }
                }
                Ok(())
            })
        };

        // 2. Создаем текстуру
        let texture =
            FrameBufferTexture::try_new(width, height, render_producer.clone()).map_err(|err| {
                let _ = drop_frame_buffer();
                err
            })?;
        let texture_id = texture.get_id();

        // 3. Прикрепляем текстуру к буферу
        let wire_texture_handle = texture.with_bound(
            move |context: &mut OpenGlContext| -> SimpleResult<()> {
                context.ensure_same(context_id)?;
                context.ensure_current()?;

                let buffer_descriptor = context
                    .get_handlers_registry()
                    .get_frame_buffers_mapper()
                    .get_native_descriptor(id)
                    .ok_or_else(|| simple_error!("Frame buffer {} not initalized", id))?;

                let buffer_bind_guard =
                    FrameBufferBindGuard::try_new(context, buffer_descriptor.get_opengl_id())?;

                let texture_descriptor = buffer_bind_guard
                    .get_context()
                    .get_handlers_registry()
                    .get_textures_mapper()
                    .get_native_descriptor(texture_id)
                    .ok_or_else(|| simple_error!("Texture {} not initialized yet", texture_id))?;
                let texture_opengl_id = texture_descriptor.get_opengl_id().get();

                unsafe {
                    gl::FramebufferTexture2D(
                        gl::FRAMEBUFFER,
                        gl::COLOR_ATTACHMENT0,
                        gl::TEXTURE_2D,
                        texture_opengl_id,
                        0,
                    );
                }

                Ok(())
            },
        );

        let render_buffer = RenderBuffer::try_new(render_producer.clone(), width, height, RenderBufferStorageType::Depth24BitStencil8Bit)
            .map_err(|err| {
                let _ = drop_frame_buffer();
                err
            })?;
        let wire_render_buffer_handle = render_buffer.with_bound(move |context: &mut OpenGlContext| -> SimpleResult<()> {
            context.ensure_same(context_id)?;
            context.ensure_current()?;

            let buffer_descriptor = context
                .get_handlers_registry()
                .get_frame_buffers_mapper()
                .get_native_descriptor(id)
                .ok_or_else(|| simple_error!("Frame buffer {} not initalized", id))?;

            unsafe {
                gl::FramebufferRenderbuffer(gl::FRAMEBUFFER, gl::DEPTH_STENCIL_ATTACHMENT, gl::RENDERBUFFER, buffer_descriptor.get_opengl_id().get());
            }

            Ok(())
        });

        Ok(Self {
            id,
            width,
            height,
            init_handle,
            wire_texture_handle,
            wire_render_buffer_handle,
            render_producer: render_producer.clone(),
        })
    }

    /// Получить дескриптор инициализации буфера кадра
    pub(super) fn get_init_handle(&self) -> RenderTaskHandle<SimpleResult<()>> {
        self.init_handle.clone()
    }

    /// Получить статус инициализации буфера кадра
    pub fn get_init_status(&self) -> GpuInitStatus {
        GpuInitStatus::from(&self.init_handle)
    }
}
