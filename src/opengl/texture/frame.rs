//! Текстуры буфера кадра

use super::super::context::OpenGlContext;
use super::super::handles::{TextureDescriptor, TextureId};
use super::super::queue::RenderQueueCommandProducer;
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
}
impl Drop for FrameBufferTexture {
    // Текстура будет уничтожена, когда связанный контекст станет текущим и обработает команду на уничтожение
    fn drop(&mut self) {
        let id = self.id;
        let _ = self.render_producer.publish(
            move |context: &mut OpenGlContext<'_>| -> SimpleResult<()> {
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
    /// Создать новую текстуру для буфера кадра. Данный метод должен вызываться в том же потоке,
    /// что и контекст OpenGL. В идеале, этот конструктор должен вызываться только при создании буфера кадра.
    pub(in crate::opengl) fn try_new_for(
        context: &mut OpenGlContext,
        width: usize,
        height: usize,
    ) -> SimpleResult<Self> {
        let id = TextureId::next();

        // Валидация размеров текстуры
        let gl_width = i32::try_from(width).map_err(|err| simple_error!(err.to_string()))?;
        let gl_height = i32::try_from(height).map_err(|err| simple_error!(err.to_string()))?;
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

        // Форматы текстуры
        let gl_gpu_format = i32::try_from(gl::RGB).map_err(|err| simple_error!(err.to_string()))?;
        let gl_app_format = gl::RGB;

        // Назначение текстуры
        let target = MipmappedTextureTarget::Texture2d;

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
            target.into(),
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
        let params_wizard = BaseTextureParametersWizard::new(binding_guard.get_context(), target);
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
            });

        // Добавляем дескриптор текстуры в реестр
        binding_guard
            .get_context_mut()
            .get_handlers_registry_mut()
            .get_textures_mapper_mut()
            .set_native_descriptor(id, TextureDescriptor::new(opengl_id, target.into()));

        Ok(Self {
            id,
            width,
            height,
            render_producer: binding_guard.get_context().render_command_producer(),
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

    /// Получить идентификатор текстуры
    pub fn get_id(&self) -> TextureId {
        self.id
    }
}
