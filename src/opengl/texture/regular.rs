//! "Обычные" текстуры

use super::super::context::OpenGlContext;
use super::super::handles::{TextureDescriptor, TextureId};
use super::super::queue::RenderQueueCommandProducer;
use super::parameter::{
    BaseTextureMinFilter, BaseTextureParametersWizard, MipmappedTextureMinFilter,
    MipmappedTextureParametersWizard, MipmappedTextureWrap, MipmappedTextureWrapMode,
    TextureMagFilter, TextureWrapAxis,
};
use super::pixel_storage::{PixelAlignment, PixelAlignmentGuard, PixelStorageParamsGroup};
use super::target::{MipmappedTextureTarget, TextureUnit};
use super::texture_manager::TextureBindingGuard;
use crate::graphics::{MipMappedTexture, Picture, TexturePurpose};
use crate::utils::Rollbacker;
use simple_error::{SimpleError, SimpleResult, bail, simple_error};
use std::num::NonZeroU32;

/// Цветовое пространство хранения текстуры в видеопамяти
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextureColorSpace {
    /// Цветное изображение (Albedo / Diffuse) — хранится как GL_SRGB8_ALPHA8
    #[default]
    Srgb,
    /// Линейные данные (Normal Map, Specular, AO, Height) — хранится как GL_RGBA8
    Linear,
}
impl TryFrom<TexturePurpose> for TextureColorSpace {
    type Error = SimpleError;

    fn try_from(value: TexturePurpose) -> Result<Self, Self::Error> {
        match value {
            TexturePurpose::Color | TexturePurpose::SpecularColor => Ok(TextureColorSpace::Srgb),
            TexturePurpose::Ambient
            | TexturePurpose::Displacement
            | TexturePurpose::Normal
            | TexturePurpose::Specular
            | TexturePurpose::MetallicRoughness => Ok(TextureColorSpace::Linear),
        }
    }
}

/// Применить настройки по умолчанию для текстуры, созданной из изображения:
///   - Повторение по осям S/T;
///   - Фильтрация Nearest;
fn default_picture_configure(
    wizard: &BaseTextureParametersWizard<MipmappedTextureTarget>,
) -> SimpleResult<()> {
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
}

/// Применить настройки по умолчанию для текстуры с подготовленными MIP-уровнями:
///   - Повторение по осям S/T;
///   - Линейная фильтрация с трилинейной MIP-фильтрацией.
fn default_mipmapped_configure(
    wizard: &MipmappedTextureParametersWizard<MipmappedTextureTarget>,
) -> SimpleResult<()> {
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
}

// -- Общий код инициализации текстуры --

/// Провалидировать размеры текстуры и вернуть их в формате `i32`
fn validate_width(
    context: &mut OpenGlContext,
    width: usize,
    height: usize,
) -> SimpleResult<(i32, i32)> {
    let gl_width = i32::try_from(width).map_err(SimpleError::from)?;
    let gl_height = i32::try_from(height).map_err(SimpleError::from)?;
    let max_texture_size = {
        let limits = context.get_limits();
        limits.get_max_texture_size()
    };
    if gl_width > max_texture_size {
        bail!(
            "Texture width is too large: {}px. Max allowed texture width is {}px",
            gl_width,
            max_texture_size
        );
    }
    if gl_height > max_texture_size {
        bail!(
            "Texture height is too large: {}px. Max allowed texture height is {}px",
            gl_height,
            max_texture_size
        );
    }

    Ok((gl_width, gl_height))
}

/// Создать дескриптор текстуры в OpenGL
fn generate_texture() -> SimpleResult<NonZeroU32> {
    let mut opengl_id = 0;
    unsafe {
        gl::GenTextures(1, &mut opengl_id);
    }
    NonZeroU32::new(opengl_id).ok_or_else(|| simple_error!("Failed to create texture descriptor"))
}

/// Получить форматы и назначение текстуры
fn get_formats_and_target(
    color_space: TextureColorSpace,
) -> SimpleResult<(i32, u32, MipmappedTextureTarget)> {
    let internal_format = match color_space {
        TextureColorSpace::Srgb => gl::SRGB8_ALPHA8,
        TextureColorSpace::Linear => gl::RGBA8,
    };
    let gl_gpu_format = i32::try_from(internal_format).map_err(SimpleError::from)?;
    let gl_app_format = gl::RGBA;
    let target = MipmappedTextureTarget::Texture2d;

    Ok((gl_gpu_format, gl_app_format, target))
}

/// Конвертировать пиксели изображения в сырой байтовый буфер
fn get_raw_pixels(pixels: &[palette::Srgba<u8>]) -> SimpleResult<&[u8]> {
    bytemuck::try_cast_slice(&pixels).map_err(|err| simple_error!(err.to_string()))
}

/// "Перевернуть" пиксели по вертикали (в OpenGL пиксели должны идти слева направо и снизу вверх)
fn flip_rows_vertically(pixels: &[palette::Srgba<u8>], width: usize) -> Vec<palette::Srgba<u8>> {
    pixels
        .chunks_exact(width)
        .rev()
        .flatten()
        .copied()
        .collect()
}

/// "Обычная" текстура: реализуется простой алгоритм загрузки в OpenGL
#[derive(Debug)]
pub struct RegularTexture {
    /// Идентификатор текстуры
    id: TextureId,
    /// Ширина текстуры в пикселях
    width: usize,
    /// Высота текстуры в пикселях
    height: usize,
    /// Цветовое пространство текстуры
    color_space: TextureColorSpace,
    /// Отправитель команд OpenGL
    render_producer: RenderQueueCommandProducer,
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
    /// Загрузить текстуру в GPU из изображения. Параметры
    ///   - `context`: ссылка на текущий контекст OpenGL;
    ///   - `pic`: изображение текстуры (MIP-уровни будут созданы на стороне OpenGL);
    ///   - `color_space`: цветовое пространство текстуры;
    ///   - `maybe_unit`: опциональный слот текстуры для привязки;
    ///   - `configure`: коллбэк для задания настроек текстуры;
    ///
    /// Возвращает идентификатор загруженной текстуры.
    fn init_from_picture<F>(
        context: &mut OpenGlContext,
        pic: &Picture,
        color_space: TextureColorSpace,
        maybe_unit: Option<TextureUnit>,
        configure: F,
    ) -> SimpleResult<TextureId>
    where
        F: FnOnce(&BaseTextureParametersWizard<MipmappedTextureTarget>) -> SimpleResult<()>
            + Send
            + 'static,
    {
        context.ensure_current()?;

        // Накопитель "отменяющих" действий при ошибках
        let mut rollbacker = Rollbacker::new();

        let id = TextureId::next();

        // Преобразование и валидация размеров текстуры
        let (gl_width, gl_height) = validate_width(context, pic.get_width(), pic.get_height())?;

        // Форматы и назначение текстуры
        let (gl_gpu_format, gl_app_format, target) = get_formats_and_target(color_space)?;

        // Переворачиваем изображение по вертикали (OpenGL ожидает начало координат в левом нижнем углу))
        let flipped_pixels = flip_rows_vertically(pic.get_pixels(), pic.get_width());

        // Включаем выравнивание данных пикселя (на время выполнения команды)
        let mut unpack_alignment_guard = PixelAlignmentGuard::try_new(
            context,
            PixelStorageParamsGroup::Unpack,
            PixelAlignment::Four,
        )?;

        // Создаем дескриптор текстуры в OpenGL
        let opengl_id = generate_texture()?;

        rollbacker.add_step(move || unsafe { gl::DeleteTextures(1, &opengl_id.get()) });

        // Делаем текстуру текущей (на время выполнения метода)
        let mut binding_guard = TextureBindingGuard::try_new(
            unpack_alignment_guard.get_context_mut(),
            target.into(),
            opengl_id,
            maybe_unit.unwrap_or(TextureUnit::ZERO_UNIT),
        )?;

        // Конвертируем пиксели в "сырой" набор байт
        let pixels = get_raw_pixels(&flipped_pixels)?;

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

        Ok(id)
    }

    /// Создать текстуру из изображения и загрузить ее в GPU в текущем контексте OpenGL. Параметры:
    ///   - `context`: ссылка на текущий контекст OpenGL;
    ///   - `pic`: изображение текстуры (MIP-уровни будут созданы на стороне OpenGL);
    ///   - `maybe_color_space`: опциональное цветовое пространство (`TextureColorSpace::Srgb` по умолчанию);
    ///   - `maybe_unit`: опциональный слот текстуры для привязки;
    ///   - `configure`: коллбэк для задания настроек текстуры;
    ///
    /// Возвращает загруженную текстуру.
    pub fn try_from_picture_with_configure_in_context<F>(
        context: &mut OpenGlContext,
        pic: &Picture,
        maybe_color_space: Option<TextureColorSpace>,
        maybe_unit: Option<TextureUnit>,
        configure: F,
    ) -> SimpleResult<Self>
    where
        F: FnOnce(&BaseTextureParametersWizard<MipmappedTextureTarget>) -> SimpleResult<()>
            + Send
            + 'static,
    {
        let color_space = maybe_color_space.unwrap_or_default();
        let width = pic.get_width();
        let height = pic.get_height();
        let id = Self::init_from_picture(context, pic, color_space, maybe_unit, configure)?;
        Ok(Self {
            id,
            width,
            height,
            color_space,
            render_producer: context.render_command_producer(),
        })
    }

    /// Создать текстуру из изображения и загрузить ее в GPU в текущем контексте OpenGL с настройками по-умолчанию.
    /// Параметры:
    ///   - `context`: ссылка на текущий контекст OpenGL;
    ///   - `pic`: изображение текстуры (MIP-уровни будут созданы на стороне OpenGL);
    ///   - `maybe_color_space`: опциональное цветовое пространство (`TextureColorSpace::Srgb` по умолчанию);
    ///   - `maybe_unit`: опциональный слот текстуры для привязки;
    ///   - `configure`: коллбэк для задания настроек текстуры;
    ///
    /// Возвращает загруженную текстуру.
    pub fn try_from_picture_in_context(
        context: &mut OpenGlContext,
        pic: &Picture,
        maybe_color_space: Option<TextureColorSpace>,
        maybe_unit: Option<TextureUnit>,
    ) -> SimpleResult<Self> {
        Self::try_from_picture_with_configure_in_context(
            context,
            pic,
            maybe_color_space,
            maybe_unit,
            default_picture_configure,
        )
    }

    /// Создать текстуру из изображения и загрузить ее в GPU асинхронно. Параметры:
    ///   - `render_producer`: отправитель команд в OpenGL;
    ///   - `pic`: изображение текстуры (MIP-уровни будут созданы на стороне OpenGL);
    ///   - `maybe_color_space`: опциональное цветовое пространство (`TextureColorSpace::Srgb` по умолчанию);
    ///   - `maybe_unit`: опциональный слот текстуры для привязки;
    ///   - `configure`: коллбэк для задания настроек текстуры;
    ///
    /// Возвращает загруженную текстуру.
    pub async fn try_from_picture_with_configure_async<F>(
        render_producer: RenderQueueCommandProducer,
        pic: &Picture,
        maybe_color_space: Option<TextureColorSpace>,
        maybe_unit: Option<TextureUnit>,
        configure: F,
    ) -> SimpleResult<Self>
    where
        F: FnOnce(&BaseTextureParametersWizard<MipmappedTextureTarget>) -> SimpleResult<()>
            + Send
            + 'static,
    {
        let width = pic.get_width();
        let height = pic.get_height();
        let color_space: TextureColorSpace = maybe_color_space.unwrap_or_default();
        let pic = pic.clone();
        let init_handle = render_producer.publish(move |context: &mut OpenGlContext| {
            Self::init_from_picture(context, &pic, color_space, maybe_unit, configure)
        });
        let id = init_handle.await??;

        Ok(Self {
            id,
            width,
            height,
            color_space,
            render_producer: render_producer.clone(),
        })
    }

    /// Создать текстуру из изображения и загрузить ее в GPU асинхронно с настройками по умолчанию.
    /// Параметры:
    ///   - `render_producer`: отправитель команд в OpenGL;
    ///   - `pic`: изображение текстуры (MIP-уровни будут созданы на стороне OpenGL);
    ///   - `maybe_unit`: опциональный слот текстуры для привязки;
    ///   - `configure`: коллбэк для задания настроек текстуры;
    ///
    /// Возвращает загруженную текстуру.
    pub async fn try_from_picture_async(
        render_producer: RenderQueueCommandProducer,
        pic: &Picture,
        maybe_color_space: Option<TextureColorSpace>,
        maybe_unit: Option<TextureUnit>,
    ) -> SimpleResult<Self> {
        Self::try_from_picture_with_configure_async(
            render_producer,
            pic,
            maybe_color_space,
            maybe_unit,
            default_picture_configure,
        )
        .await
    }

    /// Загрузить текстуру в GPU из изображения. Параметры
    ///   - `context`: ссылка на текущий контекст OpenGL;
    ///   - `mipmapped`: текстура с готовыми MIP-уровнями;
    ///   - `color_space`: цветовое пространство текстуры;
    ///   - `maybe_unit`: опциональный слот текстуры для привязки;
    ///   - `configure`: коллбэк для задания настроек текстуры;
    ///
    /// Возвращает идентификатор загруженной текстуры.
    fn init_from_mip_mapped<F>(
        context: &mut OpenGlContext,
        mipmapped: &MipMappedTexture,
        color_space: TextureColorSpace,
        maybe_unit: Option<TextureUnit>,
        configure: F,
    ) -> SimpleResult<TextureId>
    where
        F: FnOnce(&MipmappedTextureParametersWizard<MipmappedTextureTarget>) -> SimpleResult<()>
            + Send
            + 'static,
    {
        // "Откатчик" действий при ошибках
        let mut rollbacker = Rollbacker::new();

        let id = TextureId::next();

        // Преобразование и валидация размеров текстуры
        let (gl_width, gl_height) =
            validate_width(context, mipmapped.get_width(), mipmapped.get_height())?;

        // Форматы и назначение текстуры
        let (gl_gpu_format, gl_app_format, target) = get_formats_and_target(color_space)?;

        // Переворачиваем изображение по вертикали (OpenGL ожидает начало координат в левом нижнем углу))
        let mut flipped_levels: Vec<Vec<palette::Srgba<u8>>> =
            Vec::with_capacity(mipmapped.get_mip_levels_count());
        let mut level_width = mipmapped.get_width();
        for i in 0..mipmapped.get_mip_levels_count() {
            let pixels = mipmapped.get_pixels(i)?;
            flipped_levels.push(flip_rows_vertically(pixels, level_width));
            level_width = (level_width / 2).max(1);
        }

        // Преобразовываем пиксели каждого MIP-уровня текстуры в сырой набор байт
        let mut raw_levels: Vec<&[u8]> = Vec::with_capacity(flipped_levels.len());
        for level_pixels in &flipped_levels {
            raw_levels.push(get_raw_pixels(&level_pixels)?);
        }

        // Включаем выравнивание данных пикселя (на время выполнения метода)
        let mut unpack_alignment_guard = PixelAlignmentGuard::try_new(
            context,
            PixelStorageParamsGroup::Unpack,
            PixelAlignment::Four,
        )?;

        // Создаем дескриптор текстуры в OpenGL
        let opengl_id = generate_texture()?;

        // Временная текстура ещё не зарегистрирована; guard сначала восстановит прежнюю привязку.
        rollbacker.add_step(move || unsafe { gl::DeleteTextures(1, &opengl_id.get()) });

        // Делаем текстуру текущей (на время выполнения метода)
        let mut binding_guard = TextureBindingGuard::try_new(
            unpack_alignment_guard.get_context_mut(),
            target.into(),
            opengl_id,
            maybe_unit.unwrap_or(TextureUnit::ZERO_UNIT),
        )?;

        // Загружаем пиксели всех MIP-уровней в текстуру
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

        Ok(id)
    }

    /// Создать текстуру с готовыми MIP-уровнями и загрузить в GPU для текущего контекста OpenGL. Параметры
    ///   - `context`: ссылка на текущий контекст OpenGL;
    ///   - `mipmapped`: текстура с готовыми MIP-уровнями;
    ///   - `maybe_unit`: опциональный слот текстуры для привязки;
    ///   - `configure`: коллбэк для задания настроек текстуры;
    ///
    /// Возвращает загруженную текстуру.
    pub fn try_from_mip_mapped_with_configure_in_context<F>(
        context: &mut OpenGlContext,
        mipmapped: &MipMappedTexture,
        maybe_unit: Option<TextureUnit>,
        configure: F,
    ) -> SimpleResult<Self>
    where
        F: FnOnce(&MipmappedTextureParametersWizard<MipmappedTextureTarget>) -> SimpleResult<()>
            + Send
            + 'static,
    {
        let color_space = TextureColorSpace::try_from(mipmapped.get_purpose())?;
        let width = mipmapped.get_width();
        let height = mipmapped.get_height();
        let id =
            Self::init_from_mip_mapped(context, mipmapped, color_space, maybe_unit, configure)?;
        Ok(Self {
            id,
            width,
            height,
            color_space,
            render_producer: context.render_command_producer(),
        })
    }

    /// Создать текстуру с готовыми MIP-уровнями и загрузить в GPU с настройками по-умолчанию для текущего контекста OpenGL.
    /// Параметры
    ///   - `context`: ссылка на текущий контекст OpenGL;
    ///   - `mipmapped`: текстура с готовыми MIP-уровнями;
    ///   - `maybe_unit`: опциональный слот текстуры для привязки;
    ///   - `configure`: коллбэк для задания настроек текстуры;
    ///
    /// Возвращает загруженную текстуру.
    pub fn try_from_mip_mapped_in_context(
        context: &mut OpenGlContext,
        mipmapped: &MipMappedTexture,
        maybe_unit: Option<TextureUnit>,
    ) -> SimpleResult<Self> {
        Self::try_from_mip_mapped_with_configure_in_context(
            context,
            mipmapped,
            maybe_unit,
            default_mipmapped_configure,
        )
    }

    /// Создать текстуру с готовыми MIP-уровнями и загрузить в GPU асинхронно. Параметры:
    ///   - `render_producer`: отправитель команд OpenGL;
    ///   - `mipmapped`: текстура с готовыми MIP-уровнями;
    ///   - `maybe_unit`: опциональный слот текстуры для привязки;
    ///   - `configure`: коллбэк для задания настроек текстуры;
    ///
    /// Возвращает загруженную текстуру.
    pub async fn try_from_mip_mapped_with_configure_async<F>(
        render_producer: RenderQueueCommandProducer,
        mipmapped: &MipMappedTexture,
        maybe_unit: Option<TextureUnit>,
        configure: F,
    ) -> SimpleResult<Self>
    where
        F: FnOnce(&MipmappedTextureParametersWizard<MipmappedTextureTarget>) -> SimpleResult<()>
            + Send
            + 'static,
    {
        let width = mipmapped.get_width();
        let height = mipmapped.get_height();
        let color_space = TextureColorSpace::try_from(mipmapped.get_purpose())?;

        let mipmapped = mipmapped.clone();
        let init_handle = render_producer.publish(move |context: &mut OpenGlContext| {
            Self::init_from_mip_mapped(context, &mipmapped, color_space, maybe_unit, configure)
        });
        let id = init_handle.await??;

        Ok(Self {
            id,
            width,
            height,
            color_space,
            render_producer,
        })
    }

    /// Создать текстуру с готовыми MIP-уровнями и загрузить в GPU асинхронно с настройками по умолчанию.
    /// Параметры:
    ///   - `render_producer`: отправитель команд OpenGL;
    ///   - `mipmapped`: текстура с готовыми MIP-уровнями;
    ///   - `maybe_unit`: опциональный слот текстуры для привязки;
    ///   - `configure`: коллбэк для задания настроек текстуры;
    ///
    /// Возвращает загруженную текстуру.
    pub async fn try_from_mip_mapped_async(
        render_producer: RenderQueueCommandProducer,
        mipmapped: &MipMappedTexture,
        maybe_unit: Option<TextureUnit>,
    ) -> SimpleResult<Self> {
        Self::try_from_mip_mapped_with_configure_async(
            render_producer,
            mipmapped,
            maybe_unit,
            default_mipmapped_configure,
        )
        .await
    }

    /// Обновить содержимое текстуры в GPU
    pub async fn refresh(&self, mipmapped: &MipMappedTexture) -> SimpleResult<()> {
        // Преобразование и валидация размеров текстуры
        let width = mipmapped.get_width();
        let height = mipmapped.get_height();
        if width != self.width || height != self.height {
            bail!(
                "Texture sizes are not equal: expexted {}x{}, got {}x{}",
                self.width,
                self.height,
                width,
                height
            );
        }
        let gl_width = i32::try_from(width).map_err(|err| simple_error!(err.to_string()))?;
        let gl_height = i32::try_from(height).map_err(|err| simple_error!(err.to_string()))?;

        // Форматы текстуры
        let (_, gl_app_format, target) = get_formats_and_target(self.color_space)?;

        let mut flipped_levels: Vec<Vec<palette::Srgba<u8>>> =
            Vec::with_capacity(mipmapped.get_mip_levels_count());
        let mut level_width = width;
        for i in 0..mipmapped.get_mip_levels_count() {
            let pixels = mipmapped.get_pixels(i)?;
            flipped_levels.push(flip_rows_vertically(pixels, level_width));
            level_width = (level_width / 2).max(1);
        }

        self.with_bound(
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
        )
        .await
    }

    /// Сделать текстуру текущей
    pub fn bind<'guard, 'native>(
        &self,
        context: &'guard mut OpenGlContext<'native>,
        unit: TextureUnit,
    ) -> SimpleResult<TextureBindingGuard<'guard, 'native>> {
        context.ensure_same(self.render_producer.get_context_id())?;
        context.ensure_current()?;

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
    pub async fn with_bound<R, F>(&self, unit: TextureUnit, callback: F) -> SimpleResult<R>
    where
        R: Send + Sync + 'static + Clone,
        F: FnOnce(&mut OpenGlContext) -> SimpleResult<R> + Send + 'static,
    {
        let texture_id = self.id;
        let handle =
            self.render_producer
                .publish(move |context: &mut OpenGlContext| -> SimpleResult<R> {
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
                });
        handle.await?
    }
}
