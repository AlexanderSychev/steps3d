//! Буфер кадра

use super::super::context::OpenGlContext;
use super::super::handles::{FrameBufferDescriptor, FrameBufferId};
use super::super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::super::texture::{
    BaseTextureMinFilter, BaseTextureParametersWizard, MipmappedTextureTarget,
    PixelUnpackAlignmentGuard, TextureBindingGuard, TextureMagFilter, TextureUnit,
};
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
                        gl::DeleteTextures(1, &descriptor.get_texture_id().get());
                        gl::DeleteRenderbuffers(1, &descriptor.get_render_buffer_id().get());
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
impl FrameBuffer {
    pub fn try_new(
        width: usize,
        height: usize,
        render_producer: RenderQueueCommandProducer,
    ) -> SimpleResult<Self> {
        let id = FrameBufferId::next();
        let context_id = render_producer.get_context_id();

        // Валидация размеров текстуры
        let gl_width = i32::try_from(width).map_err(|err| simple_error!(err.to_string()))?;
        let gl_height = i32::try_from(height).map_err(|err| simple_error!(err.to_string()))?;

        // Форматы текстуры
        let gl_gpu_format =
            i32::try_from(gl::RGBA8).map_err(|err| simple_error!(err.to_string()))?;
        let gl_app_format = gl::RGBA8;
        let target = MipmappedTextureTarget::Texture2d;

        let init_handle =
            render_producer.publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
                context.ensure_same(context_id)?;
                context.ensure_current()?;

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

                // Этап 1. Создаем буфер кадра

                // Создаем буфер
                let mut frame_buffer_id = 0;
                unsafe {
                    gl::GenFramebuffers(1, &mut frame_buffer_id);
                }
                let frame_buffer_id = NonZeroU32::new(frame_buffer_id)
                    .ok_or_else(|| simple_error!("Failed to create frame buffer descriptor"))?;

                // Очистка уже созданного при ошибках
                let on_error = || unsafe {
                    gl::DeleteFramebuffers(1, &frame_buffer_id.get());
                };

                // Делаем буфер текущим
                let mut buffer_bind_guard = FrameBufferBindGuard::try_new(context, frame_buffer_id)
                    .map_err(|err| {
                        on_error();
                        err
                    })?;

                // Этап 2. Создаем и привязываем текстуру

                // Создаем дескриптор текстуры в OpenGL
                let mut texture_id = 0;
                unsafe {
                    gl::GenTextures(1, &mut texture_id);
                }
                let texture_id = NonZeroU32::new(texture_id).ok_or_else(|| {
                    on_error();
                    simple_error!("Failed to create texture descriptor")
                })?;

                // "Затеняем" старый коллбэк очистки при ошибках: теперь будет удаляться еще и созданная текстура
                let on_error = || unsafe {
                    gl::DeleteTextures(1, &texture_id.get());
                    gl::DeleteFramebuffers(1, &frame_buffer_id.get());
                };

                // Делаем текстуру текущей (на время выполнения метода)
                let mut texture_binding_guard = TextureBindingGuard::try_new(
                    buffer_bind_guard.get_context_mut(),
                    target.into(),
                    texture_id,
                    TextureUnit::UNITS[0],
                )
                .map_err(|err| {
                    on_error();
                    err
                })?;

                // Выделяем память на GPU под текстуру
                unsafe {
                    gl::TexImage2D(
                        target as u32,
                        0,
                        gl_gpu_format,
                        gl_width,
                        gl_height,
                        0,
                        gl_app_format,
                        gl::UNSIGNED_BYTE,
                        std::ptr::null(),
                    );
                }

                // Настраиваем фильтрацию для текстуры
                let params_wizard =
                    BaseTextureParametersWizard::new(texture_binding_guard.get_context(), target);
                params_wizard
                    .apply(TextureMagFilter::Nearest)
                    .map_err(|err| {
                        on_error();
                        err
                    })?;
                params_wizard
                    .apply(BaseTextureMinFilter::Nearest)
                    .map_err(|err| {
                        on_error();
                        err
                    })?;

                // Прикрепляем текстуру к буферу кадра
                unsafe {
                    gl::FramebufferTexture2D(
                        gl::FRAMEBUFFER,
                        gl::COLOR_ATTACHMENT0,
                        target as u32,
                        texture_id.get(),
                        0,
                    );
                }

                // Этап 3. Создаем буфер отрисовки

                // Создаем дескриптор буфера
                let mut render_buffer_id = 0;
                unsafe {
                    gl::GenRenderbuffers(1, &mut render_buffer_id);
                }
                let render_buffer_id = NonZeroU32::new(render_buffer_id)
                    .ok_or_else(|| simple_error!("Failed to create render buffer descriptor"))
                    .map_err(|err| {
                        on_error();
                        err
                    })?;

                // "Затеняем" старый коллбэк очистки при ошибках: теперь будет удаляться еще и созданный буфер отрисовки
                let on_error = || unsafe {
                    gl::DeleteRenderbuffers(1, &render_buffer_id.get());
                    gl::DeleteTextures(1, &texture_id.get());
                    gl::DeleteFramebuffers(1, &frame_buffer_id.get());
                };
                unsafe {
                    gl::BindRenderbuffer(gl::RENDERBUFFER, render_buffer_id.get());
                    gl::RenderbufferStorage(
                        gl::RENDERBUFFER,
                        gl::DEPTH24_STENCIL8,
                        gl_width,
                        gl_height,
                    );
                    gl::FramebufferRenderbuffer(
                        gl::FRAMEBUFFER,
                        gl::DEPTH_STENCIL_ATTACHMENT,
                        gl::RENDERBUFFER,
                        render_buffer_id.get(),
                    );
                }

                // Этап 4: Проверяем, что буфер кадра "собрался" корректно
                let succeed = unsafe {
                    gl::CheckFramebufferStatus(gl::FRAMEBUFFER) == gl::FRAMEBUFFER_COMPLETE
                };
                if !succeed {
                    on_error();
                    return Err(simple_error!("Failed to build frame buffer"));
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

                Ok(())
            });

        Ok(Self {
            id,
            width,
            height,
            init_handle,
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
