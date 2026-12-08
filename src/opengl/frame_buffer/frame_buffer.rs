//! Буфер кадра

use super::super::context::OpenGlContext;
use super::super::handles::FrameBufferId;
use super::super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::super::texture::FrameBufferTexture;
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
    /// Дескриптор задания инициализации буфера
    init_handle: RenderTaskHandle<SimpleResult<()>>,
}
impl FrameBuffer {
    pub fn try_new(
        width: usize,
        height: usize,
        render_producer: RenderQueueCommandProducer,
    ) -> SimpleResult<Self> {
        // Преобразование размеров текстуры
        let gl_width = i32::try_from(width).map_err(|err| simple_error!(err.to_string()))?;
        let gl_height = i32::try_from(height).map_err(|err| simple_error!(err.to_string()))?;

        let id = FrameBufferId::next();
        let context_id = render_producer.get_context_id();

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

                // "Shortcut" для удаления буфера при ошибках
                let drop_buffer = || unsafe {
                    gl::DeleteFramebuffers(1, &opengl_id.get());
                };

                let mut frame_buffer_binding = FrameBufferBindGuard::try_new(context, opengl_id)?;

                let texture = FrameBufferTexture::try_new_for(
                    frame_buffer_binding.get_context_mut(),
                    width,
                    height,
                )?;

                let texture_binding = texture.bind(frame_buffer_binding.get_context_mut())?;

                texture_binding
                    .get_context_mut()
                    .get_handlers_registry()
                    .get_frame_buffers_mapper_mut()
                    .set_native_descriptor(id, );

                Ok(())
            });

        Ok(Self {
            id,
            width,
            height,
            init_handle,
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

