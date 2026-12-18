//! "Обычные" текстуры

use super::super::context::OpenGlContext;
use super::super::handles::{TextureDescriptor, TextureId};
use super::super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::parameter::{
    BaseTextureMinFilter, BaseTextureParametersWizard, MipmappedTextureMinFilter,
    MipmappedTextureParametersWizard, MipmappedTextureWrap, MipmappedTextureWrapMode,
    TextureMagFilter, TextureWrapAxis,
};
use super::pixel_storage::{PixelAlignment, PixelAlignmentGuard, PixelStorageParamsGroup};
use super::target::{MipmappedTextureTarget, TextureUnit};
use super::texture_manager::TextureBindingGuard;
use crate::graphics::{MipMappedTexture, Picture};
use crate::utils::Rollbacker;
use simple_error::{SimpleResult, simple_error};
use std::num::NonZeroU32;

/// "Обычная" текстура: реализуется простой алгоритм загрузки в OpenGL
#[derive(Debug)]
pub struct RegularTexture {
    /// Идентификатор текстуры
    id: TextureId,
    /// Ширина текстуры в пикселях
    width: usize,
    /// Высота текстуры в пикселях
    height: usize,
    /// Отправитель команд OpenGL
    render_producer: RenderQueueCommandProducer,
    /// Дескриптор инициализации сетки
    init_handle: RenderTaskHandle<SimpleResult<()>>,
}
impl Drop for RegularTexture {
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
                    context.delete_texture(descriptor.get_opengl_id())?;
                } else {
                    log::error!("Cannot find OpenGL descriptor for texture #{:?}", id);
                }

                Ok(())
            },
        );
    }
}
impl RegularTexture {
    /// Попробовать создать и загрузить в GPU текстуру из полученного изображения с настройками по-умолчанию
    pub fn try_from_picture(
        render_producer: RenderQueueCommandProducer,
        pic: &Picture,
    ) -> SimpleResult<RegularTexture> {
        Self::try_from_picture_with_configure(render_producer, pic, |wizard| {
            wizard.apply(MipmappedTextureWrap::new(
                TextureWrapAxis::S,
                MipmappedTextureWrapMode::Repeat,
            ))?;
            wizard.apply(MipmappedTextureWrap::new(
                TextureWrapAxis::T,
                MipmappedTextureWrapMode::Repeat,
            ))?;
            wizard.apply(TextureMagFilter::Nearest)?;
            wizard.apply(BaseTextureMinFilter::Nearest)?;

            Ok(())
        })
    }

    /// Попробовать создать и загрузить в GPU текстуру из полученного изображения с последующей настройкой
    pub fn try_from_picture_with_configure<F>(
        render_producer: RenderQueueCommandProducer,
        pic: &Picture,
        configure: F,
    ) -> SimpleResult<RegularTexture>
    where
        F: FnOnce(&BaseTextureParametersWizard<MipmappedTextureTarget>) -> SimpleResult<()>
            + Send
            + 'static,
    {
        let id = TextureId::next();

        // Преобразование и валидация размеров текстуры
        let width = pic.get_width();
        let height = pic.get_height();
        let gl_width = i32::try_from(width).map_err(|err| simple_error!(err.to_string()))?;
        let gl_height = i32::try_from(height).map_err(|err| simple_error!(err.to_string()))?;

        // Форматы текстуры
        let gl_gpu_format =
            i32::try_from(gl::SRGB8_ALPHA8).map_err(|err| simple_error!(err.to_string()))?;
        let gl_app_format = gl::RGBA;

        // Назначение текстуры
        let target = MipmappedTextureTarget::Texture2d;

        // Переворачиваем изображение по вертикали (OpenGL ожидает начало координат в левом нижнем углу))
        let flipped_pixels = Self::flip_rows_vertically(pic.get_pixels(), width);

        let init_handle =
            render_producer.publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
                let max_texture_size = {
                    let limits = context.get_limits();
                    limits.get_max_texture_size()
                };
                // Валидация размеров текстуры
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

                // Включаем выравнивание данных пикселя (на время выполнения команды)

                let mut unpack_alignment_guard = PixelAlignmentGuard::try_new(
                    context,
                    PixelStorageParamsGroup::Unpack,
                    PixelAlignment::Four,
                )?;

                // Создаем дескриптор текстуры в OpenGL
                let mut opengl_id = 0;
                unsafe {
                    gl::GenTextures(1, &mut opengl_id);
                }
                let opengl_id = NonZeroU32::new(opengl_id)
                    .ok_or_else(|| simple_error!("Failed to create texture descriptor"))?;

                let mut rollbacker = Rollbacker::new();
                // Временная текстура ещё не зарегистрирована; guard сначала восстановит прежнюю привязку.
                rollbacker.add_step(move || unsafe { gl::DeleteTextures(1, &opengl_id.get()) });

                // Делаем текстуру текущей (на время выполнения метода)
                let mut binding_guard = TextureBindingGuard::try_new(
                    unpack_alignment_guard.get_context_mut(),
                    target.into(),
                    opengl_id,
                    TextureUnit::ZERO_UNIT,
                )?;

                // Конвертируем пиксели в "сырой" набор байт
                let pixels: &[u8] = bytemuck::try_cast_slice(&flipped_pixels)
                    .map_err(|err| simple_error!(err.to_string()))?;

                // Загружаем пиксели в текстуру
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
                        pixels.as_ptr().cast(),
                    );
                }

                // Применяем настройки к текстуре
                configure(&BaseTextureParametersWizard::new(
                    binding_guard.get_context(),
                    target,
                ))?;

                // Проверяем на ошибки OpenGL: если при загрузке произошли ошибки,
                // то дескриптор текстуры должен автоматически удалиться
                {
                    let errors_manager = binding_guard.get_context().get_errors_manager();
                    errors_manager.check_errors()
                }?;

                binding_guard
                    .get_context_mut()
                    .get_handlers_registry_mut()
                    .get_textures_mapper_mut()
                    .set_native_descriptor(id, TextureDescriptor::new(opengl_id, target.into()));

                rollbacker.clear();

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

    /// Попробовать создать и загрузить в GPU текстуру из полученного изображения с готовыми MIP-уровнями с настройками по умолчанию
    pub fn try_from_mip_mapped(
        render_producer: RenderQueueCommandProducer,
        mipmapped: &MipMappedTexture,
    ) -> SimpleResult<RegularTexture> {
        Self::try_from_mip_mapped_with_configure(render_producer, mipmapped, |wizard| {
            wizard.apply(MipmappedTextureWrap::new(
                TextureWrapAxis::S,
                MipmappedTextureWrapMode::Repeat,
            ))?;
            wizard.apply(MipmappedTextureWrap::new(
                TextureWrapAxis::T,
                MipmappedTextureWrapMode::Repeat,
            ))?;
            wizard.apply(TextureMagFilter::Linear)?;
            wizard.apply(MipmappedTextureMinFilter::LinearMipmapLinear)?;

            Ok(())
        })
    }

    /// Попробовать создать и загрузить в GPU текстуру из полученного изображения с готовыми MIP-уровнями с последующей настройкой
    pub fn try_from_mip_mapped_with_configure<F>(
        render_producer: RenderQueueCommandProducer,
        mipmapped: &MipMappedTexture,
        configure: F,
    ) -> SimpleResult<RegularTexture>
    where
        F: FnOnce(&MipmappedTextureParametersWizard<MipmappedTextureTarget>) -> SimpleResult<()>
            + Send
            + 'static,
    {
        let id = TextureId::next();

        // Преобразование и валидация размеров текстуры
        let width = mipmapped.get_width();
        let height = mipmapped.get_height();
        let gl_width = i32::try_from(width).map_err(|err| simple_error!(err.to_string()))?;
        let gl_height = i32::try_from(height).map_err(|err| simple_error!(err.to_string()))?;

        // Форматы текстуры
        let gl_gpu_format =
            i32::try_from(gl::SRGB8_ALPHA8).map_err(|err| simple_error!(err.to_string()))?;
        let gl_app_format = gl::RGBA;

        // Назначение текстуры
        let target = MipmappedTextureTarget::Texture2d;

        let mut flipped_levels: Vec<Vec<palette::Srgba<u8>>> =
            Vec::with_capacity(mipmapped.get_mip_levels_count());
        let mut level_width = width;
        for i in 0..mipmapped.get_mip_levels_count() {
            let pixels = mipmapped.get_pixels(i)?;
            flipped_levels.push(Self::flip_rows_vertically(pixels, level_width));
            level_width = (level_width / 2).max(1);
        }

        let init_handle =
            render_producer.publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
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

                let mut raw_levels: Vec<&[u8]> = Vec::with_capacity(flipped_levels.len());
                for level_pixels in &flipped_levels {
                    let level: &[u8] = bytemuck::try_cast_slice(level_pixels)
                        .map_err(|err| simple_error!(err.to_string()))?;
                    raw_levels.push(level);
                }

                // Включаем выравнивание данных пикселя (на время выполнения метода)
                let mut unpack_alignment_guard = PixelAlignmentGuard::try_new(
                    context,
                    PixelStorageParamsGroup::Unpack,
                    PixelAlignment::Four,
                )?;

                // Создаем дескриптор текстуры в OpenGL
                let mut opengl_id = 0;
                unsafe {
                    gl::GenTextures(1, &mut opengl_id);
                }
                let opengl_id = NonZeroU32::new(opengl_id)
                    .ok_or_else(|| simple_error!("Failed to create texture descriptor"))?;

                let mut rollbacker = Rollbacker::new();
                // Временная текстура ещё не зарегистрирована; guard сначала восстановит прежнюю привязку.
                rollbacker.add_step(move || unsafe { gl::DeleteTextures(1, &opengl_id.get()) });

                // Делаем текстуру текущей (на время выполнения метода)
                let mut binding_guard = TextureBindingGuard::try_new(
                    unpack_alignment_guard.get_context_mut(),
                    target.into(),
                    opengl_id,
                    TextureUnit::ZERO_UNIT,
                )?;

                // Загружаем пиксели в текстуру
                let (mut level_width, mut level_height) = (gl_width, gl_height);
                for (level, pixels) in raw_levels.iter().enumerate() {
                    unsafe {
                        gl::TexImage2D(
                            target as u32,
                            level as i32,
                            gl_gpu_format,
                            level_width,
                            level_height,
                            0,
                            gl_app_format,
                            gl::UNSIGNED_BYTE,
                            pixels.as_ptr().cast(),
                        );
                    }

                    level_width = (level_width / 2).max(1);
                    level_height = (level_height / 2).max(1);
                }

                // Применяем настройки к текстуре
                configure(&MipmappedTextureParametersWizard::new(
                    binding_guard.get_context(),
                    target,
                ))?;

                // Проверяем на ошибки OpenGL: если при загрузке произошли ошибки,
                // то дескриптор текстуры должен автоматически удалиться
                {
                    let errors_manager = binding_guard.get_context().get_errors_manager();
                    errors_manager.check_errors()
                }?;

                binding_guard
                    .get_context_mut()
                    .get_handlers_registry_mut()
                    .get_textures_mapper_mut()
                    .set_native_descriptor(id, TextureDescriptor::new(opengl_id, target.into()));

                rollbacker.clear();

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

    /// Обновить содержимое текстуры в GPU
    pub fn refresh(
        &self,
        mipmapped: &MipMappedTexture,
    ) -> SimpleResult<RenderTaskHandle<SimpleResult<()>>> {
        // Преобразование и валидация размеров текстуры
        let width = mipmapped.get_width();
        let height = mipmapped.get_height();
        if width != self.width || height != self.height {
            return Err(simple_error!(
                "Texture sizes are not equal: expexted {}x{}, got {}x{}",
                self.width,
                self.height,
                width,
                height
            ));
        }
        let gl_width = i32::try_from(width).map_err(|err| simple_error!(err.to_string()))?;
        let gl_height = i32::try_from(height).map_err(|err| simple_error!(err.to_string()))?;

        // Форматы текстуры
        let gl_app_format = gl::RGBA;

        // Назначение текстуры
        let target = MipmappedTextureTarget::Texture2d;

        let mut flipped_levels: Vec<Vec<palette::Srgba<u8>>> =
            Vec::with_capacity(mipmapped.get_mip_levels_count());
        let mut level_width = width;
        for i in 0..mipmapped.get_mip_levels_count() {
            let pixels = mipmapped.get_pixels(i)?;
            flipped_levels.push(Self::flip_rows_vertically(pixels, level_width));
            level_width = (level_width / 2).max(1);
        }

        Ok(self.with_bound(
            TextureUnit::ZERO_UNIT,
            move |context: &mut OpenGlContext| -> SimpleResult<()> {
                let mut raw_levels: Vec<&[u8]> = Vec::with_capacity(flipped_levels.len());
                for level_pixels in &flipped_levels {
                    let level: &[u8] = bytemuck::try_cast_slice(level_pixels)
                        .map_err(|err| simple_error!(err.to_string()))?;
                    raw_levels.push(level);
                }

                // Включаем выравнивание данных пикселя (на время выполнения метода)
                let unpack_alignment_guard = PixelAlignmentGuard::try_new(
                    context,
                    PixelStorageParamsGroup::Unpack,
                    PixelAlignment::Four,
                )?;

                // Загружаем пиксели в текстуру
                let (mut level_width, mut level_height) = (gl_width, gl_height);
                for (level, pixels) in raw_levels.iter().enumerate() {
                    unsafe {
                        gl::TexSubImage2D(
                            target as u32,
                            level as i32,
                            0,
                            0,
                            level_width,
                            level_height,
                            gl_app_format,
                            gl::UNSIGNED_BYTE,
                            pixels.as_ptr().cast(),
                        );
                    }

                    level_width = (level_width / 2).max(1);
                    level_height = (level_height / 2).max(1);
                }

                {
                    let errors_manager = unpack_alignment_guard.get_context().get_errors_manager();
                    errors_manager.check_errors()
                }
            },
        ))
    }

    /// Сделать текстуру текущей
    pub fn bind<'guard, 'native>(
        &self,
        context: &'guard mut OpenGlContext<'native>,
        unit: TextureUnit,
    ) -> SimpleResult<TextureBindingGuard<'guard, 'native>> {
        context.ensure_same(self.render_producer.get_context_id())?;
        context.ensure_current()?;

        Self::try_ensure_initialized(self.id, self.init_handle.clone())?;

        let descriptor = context
            .get_handlers_registry()
            .get_textures_mapper()
            .get_native_descriptor(self.id)
            .ok_or_else(|| simple_error!("Texture #{:?} not initialized yet", self.id))?;

        TextureBindingGuard::try_new(
            context,
            descriptor.get_target(),
            descriptor.get_opengl_id(),
            unit,
        )
    }

    /// Выполнить операции, пока текстура привязана
    pub fn with_bound<R, F>(
        &self,
        unit: TextureUnit,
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
                    unit,
                )?;
                callback(binding_guard.get_context_mut())
            })
    }

    /// Получить дескриптор инициализации текстуры
    pub(in crate::opengl) fn get_init_handle(&self) -> RenderTaskHandle<SimpleResult<()>> {
        self.init_handle.clone()
    }

    /// Получить статус инициализации текстуры
    pub fn get_init_status(&self) -> GpuInitStatus {
        GpuInitStatus::from(&self.init_handle)
    }

    /// "Перевернуть" пиксели по вертикали (в OpenGL пиксели должны идти слева направо и снизу вверх)
    fn flip_rows_vertically(
        pixels: &[palette::Srgba<u8>],
        width: usize,
    ) -> Vec<palette::Srgba<u8>> {
        pixels
            .chunks_exact(width)
            .rev()
            .flatten()
            .copied()
            .collect()
    }

    /// Проверить, что текстура инициализирована
    fn try_ensure_initialized(
        mesh_id: TextureId,
        init_handle: RenderTaskHandle<SimpleResult<()>>,
    ) -> SimpleResult<()> {
        let result = init_handle
            .try_get()
            .ok_or_else(|| simple_error!("Texture #{:?} is not initialized yet", mesh_id))?;

        result
            .as_ref()
            .map_err(|err| {
                simple_error!("Texture #{:?} initialization task failed: {err}", mesh_id)
            })?
            .as_ref()
            .map_err(|err| simple_error!("Texture #{:?} initialization failed: {err}", mesh_id))?;
        Ok(())
    }
}
