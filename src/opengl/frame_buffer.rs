//! Работа с буферами кадра OpenGL

use super::context::OpenGlContext;
use super::handles::{FrameBufferId, OpenGlContextId};
use super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::texture::FrameBufferTexture;
use super::typings::impl_gl_enum_traits;
use glam::BVec4;
use palette::LinSrgba;
use simple_error::{SimpleResult, simple_error};
use std::num::NonZeroU32;
use strum::{FromRepr, VariantArray};

/// Типы буферов кадра
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr, VariantArray)]
#[repr(u32)]
pub enum FrameBufferType {
    ColorBuffer = gl::COLOR_BUFFER_BIT,
    DepthBuffer = gl::DEPTH_BUFFER_BIT,
    StencilBuffer = gl::STENCIL_BUFFER_BIT,
}
impl_gl_enum_traits!(FrameBufferType);

/// "Чистильщик" буферов кадра
pub struct FrameBufferCleaner {
    /// Идентификатор контекста OpenGL
    context_id: OpenGlContextId,
}
impl FrameBufferCleaner {
    /// Создать для текущего контекста
    pub(in crate::opengl) fn from_current_context(context_id: OpenGlContextId) -> Self {
        Self { context_id }
    }

    /// Очистить экранные буферы
    pub fn clean(
        &self,
        context: &OpenGlContext,
        maybe_types: Option<&[FrameBufferType]>,
    ) -> SimpleResult<()> {
        context.ensure_same(self.context_id)?;
        context.ensure_current()?;

        // По-умолчанию, очищаем все буферы
        let types = maybe_types.unwrap_or(FrameBufferType::VARIANTS);

        // Вычисляем маску
        let mut mask = 0;
        for buffer in types {
            mask |= *buffer as u32;
        }

        // Очищаем
        unsafe {
            gl::Clear(mask);
        }

        Ok(())
    }
}

/// Сгенерировать управляющий объект буфера
macro_rules! frame_buffer_object {
    (
        $type_name:ident,
        $mask_type:ty,
        $clear_type:ty,
        $default_mask:expr,
        $default_clear:expr,
        |$mask_arg:ident| $apply_mask:expr,
        |$clear_arg:ident| $apply_clear:expr
    ) => {
        pub struct $type_name {
            /// Маска
            mask_value: $mask_type,
            /// Очищающее значение
            clear_value: $clear_type,
        }
        impl $type_name {
            /// Создать для текущего контекста
            pub(in crate::opengl) fn from_current_context() -> Self {
                Self {
                    mask_value: $default_mask,
                    clear_value: $default_clear,
                }
            }

            /// Получить значение маски
            pub fn get_mask_value(&self) -> $mask_type {
                self.mask_value
            }

            /// Задать значение маски
            pub fn set_mask_value(&mut self, $mask_arg: $mask_type) {
                if self.mask_value != $mask_arg {
                    unsafe {
                        $apply_mask;
                    }
                    self.mask_value = $mask_arg;
                }
            }

            /// Получить очищающее значение
            pub fn get_clear_value(&self) -> $clear_type {
                self.clear_value
            }

            /// Задать очищающее значение
            pub fn set_clear_value(&mut self, $clear_arg: $clear_type) {
                if self.clear_value != $clear_arg {
                    unsafe {
                        $apply_clear;
                    }
                    self.clear_value = $clear_arg;
                }
            }
        }
    };
}

frame_buffer_object!(
    ColorFrameBuffer,
    BVec4,
    LinSrgba,
    BVec4::new(true, true, true, true), // В OpenGL маска цвета изначально включена для всех каналов (GL_TRUE)
    LinSrgba::new(0.0, 0.0, 0.0, 0.0), // Цвет очистки по умолчанию — полностью черный и прозрачный (0.0, 0.0, 0.0, 0.0)
    |mask_value| gl::ColorMask(
        mask_value.x as u8,
        mask_value.y as u8,
        mask_value.z as u8,
        mask_value.w as u8,
    ),
    |clear_value| gl::ClearColor(
        clear_value.red,
        clear_value.green,
        clear_value.blue,
        clear_value.alpha,
    )
);

frame_buffer_object!(
    DepthFrameBuffer,
    bool,
    f64,
    true, // Запись в буфер глубины изначально включена
    1.0,  // Изначально буфер очищается в самую дальнюю плоскость (1.0)
    |mask_value| gl::DepthMask(mask_value as u8),
    |clear_value| gl::ClearDepth(clear_value)
);

frame_buffer_object!(
    StencilFrameBuffer,
    u32,
    i32,
    u32::MAX, // Маска трафарета по умолчанию — все единицы (0xFFFFFFFF)
    0,        // Буфер трафарета изначально очищается в 0
    |mask_value| gl::StencilMask(mask_value),
    |clear_value| gl::ClearStencil(clear_value)
);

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
