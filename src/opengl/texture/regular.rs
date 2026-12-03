//! "Обычные" текстуры

use super::super::context::OpenGlContext;
use super::super::queue::RenderQueueCommandProducer;
use super::guards::{PixelUnpackAlignmentGuard, TextureBindingGuard};
use super::parameter::{
    BaseTextureMinFilter, BaseTextureParametersWizard, MipmappedTextureMinFilter,
    MipmappedTextureParametersWizard, MipmappedTextureWrap, MipmappedTextureWrapMode,
    TextureMagFilter, TextureWrapAxis,
};
use super::target::{MipmappedTextureTarget, TextureUnit};
use crate::graphics::{MipMappedTexture, Picture};
use simple_error::{SimpleResult, simple_error};
use std::num::NonZeroU32;

/// "Обычная" текстура: реализуется простой алгоритм загрузки в OpenGL
#[derive(Debug)]
pub struct RegularTexture {
    /// Ширина текстуры в пикселях
    width: usize,
    /// Высота текстуры в пикселях
    height: usize,
    /// Назначение текстуры
    target: MipmappedTextureTarget,
    /// Идентификатор текстуры в OpenGL
    opengl_id: NonZeroU32,
    /// Отправитель команд OpenGL
    render_producer: RenderQueueCommandProducer,
}

impl Drop for RegularTexture {
    // Текстура будет уничтожена, когда связанный контекст станет текущим и обработает команду на уничтожение
    fn drop(&mut self) {
        let opengl_id = self.opengl_id.get();
        let _ =
            self.render_producer
                .publish(move |_: &mut OpenGlContext<'_>| -> SimpleResult<()> {
                    unsafe {
                        gl::DeleteTextures(1, &opengl_id);
                    }
                    Ok(())
                });
    }
}
impl RegularTexture {
    /// Попробовать создать и загрузить в GPU текстуру из полученного изображения с настройками по-умолчанию
    pub fn try_from_picture(
        context: &OpenGlContext,
        pic: &Picture,
    ) -> SimpleResult<RegularTexture> {
        Self::try_from_picture_with_configure(context, pic, |wizard| {
            wizard.apply(
                context,
                MipmappedTextureWrap::new(TextureWrapAxis::S, MipmappedTextureWrapMode::Repeat),
            )?;
            wizard.apply(
                context,
                MipmappedTextureWrap::new(TextureWrapAxis::T, MipmappedTextureWrapMode::Repeat),
            )?;
            wizard.apply(context, TextureMagFilter::Nearest)?;
            wizard.apply(context, BaseTextureMinFilter::Nearest)?;

            Ok(())
        })
    }

    /// Попробовать создать и загрузить в GPU текстуру из полученного изображения с последующей настройкой
    pub fn try_from_picture_with_configure<F>(
        context: &OpenGlContext,
        pic: &Picture,
        configure: F,
    ) -> SimpleResult<RegularTexture>
    where
        F: FnOnce(&BaseTextureParametersWizard<MipmappedTextureTarget>) -> SimpleResult<()>,
    {
        context.ensure_current()?;

        let max_texture_size = {
            let limits = context.get_limits();
            limits.get_max_texture_size()
        };

        // Преобразование и валидация размеров текстуры
        let width = pic.get_width();
        let height = pic.get_height();
        let gl_width = i32::try_from(width).map_err(|err| simple_error!(err.to_string()))?;
        if gl_width > max_texture_size {
            return Err(simple_error!(
                "Texture width is too large: {}px. Max allowed texture width is {}px",
                gl_width,
                max_texture_size
            ));
        }
        let gl_height = i32::try_from(height).map_err(|err| simple_error!(err.to_string()))?;
        if gl_height > max_texture_size {
            return Err(simple_error!(
                "Texture height is too large: {}px. Max allowed texture height is {}px",
                gl_height,
                max_texture_size
            ));
        }

        // Форматы текстуры
        let gl_gpu_format =
            i32::try_from(gl::SRGB8_ALPHA8).map_err(|err| simple_error!(err.to_string()))?;
        let gl_app_format = gl::RGBA;

        // Назначение текстуры
        let target = MipmappedTextureTarget::Texture2d;

        // Конвертируем пиксели в "сырой" набор байт
        let flipped_pixels = Self::flip_rows_vertically(pic.get_pixels(), width);
        let pixels: &[u8] = bytemuck::try_cast_slice(&flipped_pixels)
            .map_err(|err| simple_error!(err.to_string()))?;

        // Включаем выравнивание данных пикселя (на время выполнения метода)
        let _unpack_alignment_guard = PixelUnpackAlignmentGuard::try_new(context, 4)?;

        // Создаем дескриптор текстуры в OpenGL
        let mut opengl_id = 0;
        unsafe {
            gl::GenTextures(1, &mut opengl_id);
        }
        let opengl_id = NonZeroU32::new(opengl_id)
            .ok_or_else(|| simple_error!("Failed to create texture descriptor"))?;

        // Создаем объект текстуры
        let result = RegularTexture {
            width,
            height,
            opengl_id,
            target,
            render_producer: context.render_command_producer(),
        };

        // Делаем текстуру текущей (на время выполнения метода)
        let _binding_guard =
            TextureBindingGuard::try_new(context, target.into(), opengl_id, TextureUnit::UNITS[0])?;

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
            context, target, opengl_id,
        ))?;

        // Проверяем на ошибки OpenGL: если при загрузке произошли ошибки,
        // то дескриптор текстуры должен автоматически удалиться
        {
            let errors_manager = context.get_errors_manager();
            errors_manager.check_errors()
        }?;

        Ok(result)
    }

    /// Попробовать создать и загрузить в GPU текстуру из полученного изображения с готовыми MIP-уровнями с настройками по умолчанию
    pub fn try_from_mip_mapped(
        context: &OpenGlContext,
        mipmapped: &MipMappedTexture,
    ) -> SimpleResult<RegularTexture> {
        Self::try_from_mip_mapped_with_configure(context, mipmapped, |wizard| {
            wizard.apply(
                context,
                MipmappedTextureWrap::new(TextureWrapAxis::S, MipmappedTextureWrapMode::Repeat),
            )?;
            wizard.apply(
                context,
                MipmappedTextureWrap::new(TextureWrapAxis::T, MipmappedTextureWrapMode::Repeat),
            )?;
            wizard.apply(context, TextureMagFilter::Linear)?;
            wizard.apply(context, MipmappedTextureMinFilter::LinearMipmapLinear)?;

            Ok(())
        })
    }

    /// Попробовать создать и загрузить в GPU текстуру из полученного изображения с готовыми MIP-уровнями с последующей настройкой
    pub fn try_from_mip_mapped_with_configure<F>(
        context: &OpenGlContext,
        mipmapped: &MipMappedTexture,
        configure: F,
    ) -> SimpleResult<RegularTexture>
    where
        F: FnOnce(&MipmappedTextureParametersWizard<MipmappedTextureTarget>) -> SimpleResult<()>,
    {
        context.ensure_current()?;

        let max_texture_size = {
            let limits = context.get_limits();
            limits.get_max_texture_size()
        };

        // Преобразование и валидация размеров текстуры
        let width = mipmapped.get_width();
        let height = mipmapped.get_height();
        let gl_width = i32::try_from(width).map_err(|err| simple_error!(err.to_string()))?;
        if gl_width > max_texture_size {
            return Err(simple_error!(
                "Texture width is too large: {}px. Max allowed texture width is {}px",
                gl_width,
                max_texture_size
            ));
        }
        let gl_height = i32::try_from(height).map_err(|err| simple_error!(err.to_string()))?;
        if gl_height > max_texture_size {
            return Err(simple_error!(
                "Texture height is too large: {}px. Max allowed texture height is {}px",
                gl_height,
                max_texture_size
            ));
        }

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

        let mut raw_levels: Vec<&[u8]> = Vec::with_capacity(flipped_levels.len());
        for level_pixels in &flipped_levels {
            let level: &[u8] = bytemuck::try_cast_slice(level_pixels)
                .map_err(|err| simple_error!(err.to_string()))?;
            raw_levels.push(level);
        }

        // Включаем выравнивание данных пикселя (на время выполнения метода)
        let _unpack_alignment_guard = PixelUnpackAlignmentGuard::try_new(context, 4)?;

        // Создаем дескриптор текстуры в OpenGL
        let mut opengl_id = 0;
        unsafe {
            gl::GenTextures(1, &mut opengl_id);
        }
        let opengl_id = NonZeroU32::new(opengl_id)
            .ok_or_else(|| simple_error!("Failed to create texture descriptor"))?;

        // Создаем объект текстуры
        let result = RegularTexture {
            width,
            height,
            opengl_id,
            target,
            render_producer: context.render_command_producer(),
        };

        // Делаем текстуру текущей (на время выполнения метода)
        let _binding_guard =
            TextureBindingGuard::try_new(context, target.into(), opengl_id, TextureUnit::UNITS[0])?;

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
            &context, target, opengl_id,
        ))?;

        // Проверяем на ошибки OpenGL: если при загрузке произошли ошибки,
        // то дескриптор текстуры должен автоматически удалиться
        {
            let errors_manager = context.get_errors_manager();
            errors_manager.check_errors()
        }?;

        Ok(result)
    }

    /// Сделать текстуру текущей в контексте, в котором она была создана.
    pub fn bind<'guard, 'native>(
        &self,
        context: &'guard OpenGlContext<'native>,
        unit: TextureUnit,
    ) -> SimpleResult<TextureBindingGuard<'guard, 'native>> {
        context.ensure_same(self.render_producer.get_context_id())?;
        context.ensure_current()?;

        TextureBindingGuard::try_new(context, self.target.into(), self.opengl_id, unit)
    }

    /// Выполнить операции, пока текстура привязана
    pub fn with_bound<R, F>(
        &self,
        context: &OpenGlContext,
        unit: TextureUnit,
        callback: F,
    ) -> SimpleResult<R>
    where
        F: FnOnce(&Self, &OpenGlContext) -> SimpleResult<R>,
    {
        // let mut guard = self.bind(context)?;
        context.ensure_same(self.render_producer.get_context_id())?;
        context.ensure_current()?;

        let _binding_guard =
            TextureBindingGuard::try_new(context, self.target.into(), self.opengl_id, unit)?;
        callback(self, context)
    }

    /// Получить ширину текстуры
    pub fn get_width(&self) -> usize {
        self.width
    }

    /// Получить высоту текстуры
    pub fn get_height(&self) -> usize {
        self.height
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
}
