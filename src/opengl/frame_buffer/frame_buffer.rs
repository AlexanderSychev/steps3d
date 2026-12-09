//! Буфер кадра

use super::super::binding::{Bindable, CommonBindingGuard};
use super::super::context::OpenGlContext;
use super::super::handles::{FrameBufferDescriptor, FrameBufferId};
use super::super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::super::texture::{
    BaseTextureMinFilter, BaseTextureParametersWizard, MipmappedTextureTarget, TextureBindingGuard,
    TextureMagFilter, TextureUnit,
};
use super::render_buffer::{RenderBufferBindable, RenderBufferStorageType};
use crate::utils::Rollbacker;
use simple_error::{SimpleResult, simple_error};
use std::num::NonZeroU32;

/// Буфер кадра
pub struct FrameBuffer {
    /// Идентификатор буфера кадра
    id: FrameBufferId,
    /// Ширина кадра в пикселях
    width: usize,
    /// Высота кадра в пикселях
    height: usize,
    /// Тип используемого буфера отрисовки
    render_buffer_storage: RenderBufferStorageType,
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
impl Bindable for FrameBuffer {
    type BindingValue = u32;

    fn get_previous_binding(context: &mut OpenGlContext<'_>) -> SimpleResult<Self::BindingValue> {
        context.ensure_current()?;

        let mut previous_id = 0;
        unsafe {
            gl::GetIntegerv(gl::FRAMEBUFFER_BINDING, &mut previous_id);
        }
        Ok(previous_id as u32)
    }

    fn bind_value(
        context: &mut OpenGlContext<'_>,
        binding: Self::BindingValue,
    ) -> SimpleResult<()> {
        context.ensure_current()?;

        unsafe {
            gl::BindFramebuffer(gl::FRAMEBUFFER, binding);
        }
        Ok(())
    }

    fn get_binding_value(&self, context: &OpenGlContext) -> SimpleResult<Self::BindingValue> {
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
    pub fn try_new(
        render_producer: RenderQueueCommandProducer,
        width: usize,
        height: usize,
        render_buffer_storage: RenderBufferStorageType,
    ) -> SimpleResult<Self> {
        let id = FrameBufferId::next();
        let init_handle = Self::schedule_init(
            id,
            render_producer.clone(),
            width,
            height,
            render_buffer_storage,
        )?;

        Ok(Self {
            id,
            width,
            height,
            init_handle,
            render_buffer_storage,
            render_producer: render_producer.clone(),
        })
    }

    /// Изменить размер кадра для буфера отрисовки
    pub fn resize(
        &mut self,
        width: usize,
        height: usize,
    ) -> SimpleResult<()> {
        // Если размеры не поменялись, то ничего делать не надо
        if self.width == width && self.height == height {
            return Ok(())
        }

        let init_handle = Self::schedule_init(
            self.id,
            self.render_producer.clone(),
            width,
            height,
            self.render_buffer_storage,
        )?;

        self.init_handle = init_handle;
        self.width = width;
        self.height = height;

        Ok(())
    }

    /// Получить дескриптор инициализации буфера кадра
    pub(super) fn get_init_handle(&self) -> RenderTaskHandle<SimpleResult<()>> {
        self.init_handle.clone()
    }

    /// Получить статус инициализации буфера кадра
    pub fn get_init_status(&self) -> GpuInitStatus {
        GpuInitStatus::from(&self.init_handle)
    }

    /// Проверить, что буфер инициализирован
    pub(super) fn try_ensure_initialized(
        id: &FrameBufferId,
        init_handle: &RenderTaskHandle<SimpleResult<()>>,
    ) -> SimpleResult<()> {
        let result = init_handle
            .try_get()
            .ok_or_else(|| simple_error!("Frame buffer #{:?} is not initialized yet", id))?;

        result
            .as_ref()
            .map_err(|err| {
                simple_error!("Frame buffer #{:?} initialization task failed: {err}", id)
            })?
            .as_ref()
            .map_err(|err| simple_error!("Frame buffer #{:?} initialization failed: {err}", id))?;
        Ok(())
    }

    /// Запланировать инициализацию буфера кадров.
    fn schedule_init(
        id: FrameBufferId,
        render_producer: RenderQueueCommandProducer,
        width: usize,
        height: usize,
        render_buffer_storage: RenderBufferStorageType,
    ) -> SimpleResult<RenderTaskHandle<SimpleResult<()>>> {
        let context_id = render_producer.get_context_id();

        // Валидация размеров текстуры
        let gl_width = i32::try_from(width).map_err(|err| simple_error!(err.to_string()))?;
        let gl_height = i32::try_from(height).map_err(|err| simple_error!(err.to_string()))?;

        // Форматы текстуры
        let gl_gpu_format =
            i32::try_from(gl::RGBA8).map_err(|err| simple_error!(err.to_string()))?;
        let gl_app_format = gl::RGBA;
        let target = MipmappedTextureTarget::Texture2d;

        Ok(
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
                let mut buffer_bind_guard =
                    CommonBindingGuard::<Self>::try_new(context, frame_buffer_id.get())?;

                // Этап 2. Создаем и привязываем текстуру

                // Создаем дескриптор текстуры в OpenGL
                let mut texture_id = 0;
                unsafe {
                    gl::GenTextures(1, &mut texture_id);
                }
                let texture_id = NonZeroU32::new(texture_id)
                    .ok_or_else(|| simple_error!("Failed to create texture descriptor"))?;

                // Удаляем текстуру при ошибках
                cancelations.add_step(move || unsafe {
                    gl::DeleteTextures(1, &texture_id.get());
                });

                // Делаем текстуру текущей (на время выполнения метода)
                let mut texture_binding_guard = TextureBindingGuard::try_new(
                    buffer_bind_guard.get_context_mut(),
                    target.into(),
                    texture_id,
                    TextureUnit::UNITS[0],
                )?;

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
                params_wizard.apply(TextureMagFilter::Nearest)?;
                params_wizard.apply(BaseTextureMinFilter::Nearest)?;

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
                    .ok_or_else(|| simple_error!("Failed to create render buffer descriptor"))?;

                // Удаляем буфер отрисовки при ошибках
                cancelations.add_step(move || unsafe {
                    gl::DeleteRenderbuffers(1, &render_buffer_id.get());
                });

                // Привязываем буфер отрисовки
                let mut render_buffer_binding =
                    CommonBindingGuard::<RenderBufferBindable>::try_new(
                        texture_binding_guard.get_context_mut(),
                        render_buffer_id.get(),
                    )?;

                unsafe {
                    gl::RenderbufferStorage(
                        gl::RENDERBUFFER,
                        render_buffer_storage as u32,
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
                    return Err(simple_error!("Failed to build frame buffer"));
                }

                let registry = render_buffer_binding
                    .get_context_mut()
                    .get_handlers_registry_mut();

                // Удаляем старые ресурсы, если такие есть
                let maybe_old_descriptor = registry
                    .get_frame_buffers_mapper_mut()
                    .remove_native_descriptor(id);
                if let Some(old_descriptor) = maybe_old_descriptor {
                    unsafe {
                        gl::DeleteRenderbuffers(1, &old_descriptor.get_render_buffer_id().get());
                        gl::DeleteTextures(1, &old_descriptor.get_texture_id().get());
                        gl::DeleteFramebuffers(1, &old_descriptor.get_frame_buffer_id().get());
                    }
                }

                // Сохраняем дескриптор буфера в реестре
                registry
                    .get_frame_buffers_mapper_mut()
                    .set_native_descriptor(
                        id,
                        FrameBufferDescriptor::new(frame_buffer_id, render_buffer_id, texture_id),
                    );

                // Все ресурсы успешно созданы и зарегистрированы, откат не нужен
                cancelations.clear();

                Ok(())
            }),
        )
    }
}
