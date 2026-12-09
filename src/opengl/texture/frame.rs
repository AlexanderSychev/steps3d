//! Текстуры буфера кадра

use super::super::context::OpenGlContext;
use super::super::handles::{TextureDescriptor, TextureId};
use super::super::queue::{RenderQueueCommandProducer, RenderTaskHandle};
use super::guards::{PixelUnpackAlignmentGuard, TextureBindingGuard};
use super::parameter::{BaseTextureMinFilter, BaseTextureParametersWizard, TextureMagFilter};
use super::target::{MipmappedTextureTarget, TextureUnit};
use simple_error::{SimpleResult, simple_error};
use std::num::NonZeroU32;

/// Текстура для буфера кадра: в нее отрисовывается кадр или его часть.
/// Данная текстура может существовать только вместе с буфером кадра, и "умирает" вместе с ним.
#[derive(Debug)]
pub struct FrameBufferTexture {
    /// Идентификатор текстуры
    id: TextureId,
    /// Ширина текстуры в пикселях
    width: usize,
    /// Высота текстуры в пикселях
    height: usize,
    /// Отправитель команд OpenGL
    render_producer: RenderQueueCommandProducer,
    /// Дескриптор задания инициализации буфера
    init_handle: RenderTaskHandle<SimpleResult<()>>,
}
impl Drop for FrameBufferTexture {
    // Текстура будет уничтожена, когда связанный контекст станет текущим и обработает команду на уничтожение
    fn drop(&mut self) {
        let id = self.id;
        let context_id = self.render_producer.get_context_id();
        let _ = self.render_producer.publish(
            move |context: &mut OpenGlContext<'_>| -> SimpleResult<()> {
                context.ensure_same(context_id)?;
                context.ensure_current()?;

                let maybe_descriptor = context
                    .get_handlers_registry_mut()
                    .get_textures_mapper_mut()
                    .remove_native_descriptor(id);
                if let Some(descriptor) = maybe_descriptor {
                    unsafe {
                        gl::DeleteTextures(1, &descriptor.get_opengl_id().get());
                    }
                } else {
                    log::error!("Cannot find OpenGL descriptor for texture {}", id);
                }

                Ok(())
            },
        );
    }
}
impl FrameBufferTexture {
    /// Получить назначение текстуры
    pub const fn get_target() -> MipmappedTextureTarget {
        MipmappedTextureTarget::Texture2d
    }

    /// Создать новую текстуру для буфера кадра. Данный метод должен вызываться в том же потоке,
    /// что и контекст OpenGL. В идеале, этот конструктор должен вызываться только при создании буфера кадра.
    pub(in crate::opengl) fn try_new(
        width: usize,
        height: usize,
        render_producer: RenderQueueCommandProducer,
    ) -> SimpleResult<Self> {
        let id = TextureId::next();
        let context_id = render_producer.get_context_id();

        // Валидация размеров текстуры
        let gl_width = i32::try_from(width).map_err(|err| simple_error!(err.to_string()))?;
        let gl_height = i32::try_from(height).map_err(|err| simple_error!(err.to_string()))?;

        // Форматы текстуры
        let gl_gpu_format = i32::try_from(gl::RGB).map_err(|err| simple_error!(err.to_string()))?;
        let gl_app_format = gl::RGB;

        let init_handle =
            render_producer.publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
                context.ensure_same(context_id)?;
                context.ensure_current()?;

                let max_texture_size = {
                    let limits = context.get_limits();
                    limits.get_max_texture_size()
                };
                if gl_width > max_texture_size {
                    return Err(simple_error!(
                        "Texture width is too large: {}px. Max allowed texture width is {}px",
                        gl_width,
                        max_texture_size
                    ));
                }
                if gl_height > max_texture_size {
                    return Err(simple_error!(
                        "Texture height is too large: {}px. Max allowed texture height is {}px",
                        gl_height,
                        max_texture_size
                    ));
                }

                // Включаем выравнивание в 3 байта (простой RGB)
                let mut unpack_alignment_guard = PixelUnpackAlignmentGuard::try_new(context, 3)?;

                // Создаем дескриптор текстуры в OpenGL
                let mut opengl_id = 0;
                unsafe {
                    gl::GenTextures(1, &mut opengl_id);
                }
                let opengl_id = NonZeroU32::new(opengl_id)
                    .ok_or_else(|| simple_error!("Failed to create texture descriptor"))?;

                // "Shortcut" для удаления текстуры при ошибках
                let drop_texture = || unsafe { gl::DeleteTextures(1, &opengl_id.get()) };

                // Делаем текстуру текущей (на время выполнения метода)
                let mut binding_guard = TextureBindingGuard::try_new(
                    unpack_alignment_guard.get_context_mut(),
                    Self::get_target().into(),
                    opengl_id,
                    TextureUnit::UNITS[0],
                )
                .map_err(|err| {
                    drop_texture();
                    err
                })?;

                // Выделяем место в памяти GPU под текстуру
                unsafe {
                    gl::TexImage2D(
                        Self::get_target() as u32,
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
                let params_wizard = BaseTextureParametersWizard::new(
                    binding_guard.get_context(),
                    Self::get_target(),
                );
                params_wizard
                    .apply(TextureMagFilter::Nearest)
                    .map_err(|err| {
                        drop_texture();
                        err
                    })?;
                params_wizard
                    .apply(BaseTextureMinFilter::Nearest)
                    .map_err(|err| {
                        drop_texture();
                        err
                    })?;

                // Добавляем дескриптор текстуры в реестр
                binding_guard
                    .get_context_mut()
                    .get_handlers_registry_mut()
                    .get_textures_mapper_mut()
                    .set_native_descriptor(
                        id,
                        TextureDescriptor::new(opengl_id, Self::get_target().into()),
                    );

                Ok(())
            });

        Ok(Self {
            id,
            width,
            height,
            render_producer,
            init_handle,
        })
    }

    /// Сделать текстуру текущей
    pub fn bind<'guard, 'native>(
        &self,
        context: &'guard mut OpenGlContext<'native>,
    ) -> SimpleResult<TextureBindingGuard<'guard, 'native>> {
        context.ensure_same(self.render_producer.get_context_id())?;
        context.ensure_current()?;

        let descriptor = context
            .get_handlers_registry()
            .get_textures_mapper()
            .get_native_descriptor(self.id)
            .ok_or_else(|| simple_error!("Texture {} not initialized yet", self.id))?;

        TextureBindingGuard::try_new(
            context,
            descriptor.get_target(),
            descriptor.get_opengl_id(),
            TextureUnit::UNITS[0],
        )
    }

    /// Выполнить произвольную операцию с привязанной текстурой в потоке контекста OpenGL
    pub fn with_bound<R, F>(
        &self,
        callback: F,
    ) -> RenderTaskHandle<SimpleResult<R>>
    where
        R: Send + Sync + 'static,
        F: FnOnce(&mut OpenGlContext) -> SimpleResult<R> + Send + 'static,
    {
        let texture_id = self.id;
        let init_handle = self.init_handle.clone();
        self.render_producer
            .publish(move |context: &mut OpenGlContext| -> SimpleResult<R> {
                Self::try_ensure_initialized(texture_id, init_handle)?;

                let descriptor = context
                    .get_handlers_registry()
                    .get_textures_mapper()
                    .get_native_descriptor(texture_id)
                    .ok_or_else(|| {
                        simple_error!("Texture #{:?} not initialized yet", texture_id)
                    })?;

                let mut binding_guard = TextureBindingGuard::try_new(
                    context,
                    descriptor.get_target(),
                    descriptor.get_opengl_id(),
                    TextureUnit::UNITS[0],
                )?;
                callback(binding_guard.get_context_mut())
            })
    }

    /// Получить идентификатор текстуры
    pub fn get_id(&self) -> TextureId {
        self.id
    }

    pub(super) fn get_init_handle(&self) -> RenderTaskHandle<SimpleResult<()>> {
        self.init_handle.clone()
    }

    /// Проверить, что текстура инициализирована
    fn try_ensure_initialized(
        id: TextureId,
        init_handle: RenderTaskHandle<SimpleResult<()>>,
    ) -> SimpleResult<()> {
        let result = init_handle
            .try_get()
            .ok_or_else(|| simple_error!("Texture #{:?} is not initialized yet", id))?;

        result
            .as_ref()
            .map_err(|err| {
                simple_error!("Texture #{:?} initialization task failed: {err}", id)
            })?
            .as_ref()
            .map_err(|err| simple_error!("Texture #{:?} initialization failed: {err}", id))?;
        Ok(())
    }
}
