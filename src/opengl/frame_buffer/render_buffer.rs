//! Буфер отрисовки

use super::super::context::OpenGlContext;
use super::super::handles::RenderBufferId;
use super::super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::super::typings::impl_gl_enum_traits;
use simple_error::{SimpleResult, simple_error};
use std::num::NonZeroU32;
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

/// RAII-структура, удерживающая привязку буфера отрисовки, пока она существует
pub struct RenderBufferBindingGuard<'guard, 'native> {
    /// Связанный контекст OpenGL
    context: &'guard mut OpenGlContext<'native>,
    /// Предыдущий идентификатор привязанного буфера (может быть 0 - это буфер окна)
    previous_id: u32,
    /// Следующий идентификатор привязанного буфера
    next_id: u32,
}
impl<'guard, 'native> RenderBufferBindingGuard<'guard, 'native> {
    /// Создать привязку буфера отрисовки
    pub(super) fn try_new(
        context: &'guard mut OpenGlContext<'native>,
        next_id: NonZeroU32,
    ) -> SimpleResult<Self> {
        context.ensure_current()?;
        let next_id_raw = next_id.get();

        // Получаем текущий привязанный буфер
        let mut previous_id = 0;
        unsafe {
            gl::GetIntegerv(gl::RENDERBUFFER_BINDING, &mut previous_id);
        }

        // Привязываем новый буфер, если он отличается от текущего
        let previous_id_raw = previous_id as u32;
        if previous_id_raw != next_id_raw {
            unsafe {
                gl::BindRenderbuffer(gl::RENDERBUFFER, next_id_raw);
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
impl Drop for RenderBufferBindingGuard<'_, '_> {
    fn drop(&mut self) {
        // Возвращаем старый привязанный буфер, если отличается от текущего
        if self.next_id != self.previous_id {
            unsafe {
                gl::BindRenderbuffer(gl::RENDERBUFFER, self.previous_id);
            }
        }
    }
}

/// Буфер отрисовки
pub struct RenderBuffer {
    /// Идентификатор буфера
    id: RenderBufferId,
    /// Дескриптор задания инициализации буфера
    init_handle: RenderTaskHandle<SimpleResult<()>>,
    /// Отправитель команд рендерера
    render_producer: RenderQueueCommandProducer,
}
impl RenderBuffer {
    pub fn try_new(
        render_producer: RenderQueueCommandProducer,
        width: usize,
        height: usize,
        storage_type: RenderBufferStorageType,
    ) -> SimpleResult<Self> {
        let id = RenderBufferId::next();
        let context_id = render_producer.get_context_id();

        let gl_width = i32::try_from(width).map_err(|err| simple_error!(err.to_string()))?;
        let gl_height = i32::try_from(height).map_err(|err| simple_error!(err.to_string()))?;

        let init_handle =
            render_producer.publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
                context.ensure_same(context_id)?;
                context.ensure_current()?;

                // Создаем дескриптор буфера
                let mut opengl_id = 0;
                unsafe {
                    gl::GenRenderbuffers(1, &mut opengl_id);
                }
                let opengl_id = NonZeroU32::new(opengl_id)
                    .ok_or_else(|| simple_error!("Failed to create render buffer descriptor"))?;

                // "Shortcut" для удаления буфера при ошибках
                let drop_buffer = || unsafe {
                    gl::DeleteRenderbuffers(1, &opengl_id.get());
                };

                let mut binding =
                    RenderBufferBindingGuard::try_new(context, opengl_id).map_err(|err| {
                        drop_buffer();
                        err
                    })?;
                unsafe {
                    gl::RenderbufferStorage(
                        gl::RENDERBUFFER,
                        storage_type as u32,
                        gl_width,
                        gl_height,
                    );
                }

                binding
                    .get_context_mut()
                    .get_handlers_registry_mut()
                    .get_render_buffers_mapper_mut()
                    .set_native_descriptor(id, opengl_id);

                Ok(())
            });

        Ok(Self {
            id,
            init_handle,
            render_producer,
        })
    }

    /// Сделать буфер текущим
    pub fn bind<'guard, 'native>(
        &self,
        context: &'guard mut OpenGlContext<'native>,
    ) -> SimpleResult<RenderBufferBindingGuard<'guard, 'native>> {
        context.ensure_same(self.render_producer.get_context_id())?;
        context.ensure_current()?;

        let opengl_id = context
            .get_handlers_registry()
            .get_render_buffers_mapper()
            .get_native_descriptor(self.id)
            .ok_or_else(|| simple_error!("Render buffer {} not initialized yet", self.id))?;

        RenderBufferBindingGuard::try_new(context, *opengl_id)
    }

    /// Выполнить произвольную операцию с привязанным буфером отрисовки в потоке контекста OpenGL
    pub fn with_bound<R, F>(
        &self,
        callback: F,
    ) -> RenderTaskHandle<SimpleResult<R>>
    where
        R: Send + Sync + 'static,
        F: FnOnce(&mut OpenGlContext) -> SimpleResult<R> + Send + 'static,
    {
        let id = self.id;
        let init_handle = self.init_handle.clone();

        self.render_producer.publish(move |context: &mut OpenGlContext| -> SimpleResult<R> {
            Self::try_ensure_initialized(id, init_handle)?;

            let descriptor = context
                .get_handlers_registry()
                .get_render_buffers_mapper()
                .get_native_descriptor_cloned(id)
                .ok_or_else(|| {
                    simple_error!("Texture #{:?} not initialized yet", id)
                })?;

            let mut binding_guard = RenderBufferBindingGuard::try_new(
                context,
                descriptor,
            )?;
            callback(binding_guard.get_context_mut())
        })
    }

    /// Проверить, что буфер инициализирован
    fn try_ensure_initialized(
        id: RenderBufferId,
        init_handle: RenderTaskHandle<SimpleResult<()>>,
    ) -> SimpleResult<()> {
        let result = init_handle
            .try_get()
            .ok_or_else(|| simple_error!("Render buffer #{:?} is not initialized yet", id))?;

        result
            .as_ref()
            .map_err(|err| {
                simple_error!("Render buffer #{:?} initialization task failed: {err}", id)
            })?
            .as_ref()
            .map_err(|err| simple_error!("Render buffer #{:?} initialization failed: {err}", id))?;
        Ok(())
    }
}
