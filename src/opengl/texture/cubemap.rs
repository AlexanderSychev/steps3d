//! Кубическая текстура (cubemap)

use super::super::context::OpenGlContext;
use super::super::handles::{TextureDescriptor, TextureId};
use super::super::queue::RenderQueueCommandProducer;
use super::super::typings::impl_gl_enum_traits;
use super::parameter::{
    MipmappedTextureMinFilter, MipmappedTextureParametersWizard, MipmappedTextureWrap,
    MipmappedTextureWrapMode, TextureMagFilter, TextureWrapAxis,
};
use super::pixel_storage::{PixelAlignment, PixelAlignmentGuard, PixelStorageParamsGroup};
use super::target::{MipmappedTextureTarget, TextureUnit};
use super::texture_manager::TextureBindingGuard;
use crate::graphics::{
    CubemapFaceAxis, CubemapLayout, CubemapTexture as CpuCubemapTexture, CubemapTextureFace,
};
use crate::utils::Rollbacker;
use simple_error::{SimpleError, SimpleResult, bail, simple_error};
use std::num::NonZeroU32;
use strum::{EnumCount, FromRepr, VariantArray};

/// Направление грани кубической текстуры в OpenGL
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr)]
#[repr(u32)]
pub enum CubemapFaceDirection {
    PositiveX = gl::TEXTURE_CUBE_MAP_POSITIVE_X,
    PositiveY = gl::TEXTURE_CUBE_MAP_POSITIVE_Y,
    PositiveZ = gl::TEXTURE_CUBE_MAP_POSITIVE_Z,
    NegativeX = gl::TEXTURE_CUBE_MAP_NEGATIVE_X,
    NegativeY = gl::TEXTURE_CUBE_MAP_NEGATIVE_Y,
    NegativeZ = gl::TEXTURE_CUBE_MAP_NEGATIVE_Z,
}
impl_gl_enum_traits!(CubemapFaceDirection);
impl From<CubemapFaceAxis> for CubemapFaceDirection {
    fn from(axis: CubemapFaceAxis) -> Self {
        match axis {
            CubemapFaceAxis::PositiveX => CubemapFaceDirection::PositiveX,
            CubemapFaceAxis::NegativeX => CubemapFaceDirection::NegativeX,
            CubemapFaceAxis::PositiveY => CubemapFaceDirection::PositiveY,
            CubemapFaceAxis::NegativeY => CubemapFaceDirection::NegativeY,
            CubemapFaceAxis::PositiveZ => CubemapFaceDirection::PositiveZ,
            CubemapFaceAxis::NegativeZ => CubemapFaceDirection::NegativeZ,
        }
    }
}
impl From<CubemapTextureFace> for CubemapFaceDirection {
    fn from(face: CubemapTextureFace) -> Self {
        Self::from(CubemapLayout::default().get_direction(face))
    }
}
impl From<CubemapFaceDirection> for CubemapTextureFace {
    fn from(value: CubemapFaceDirection) -> Self {
        let layout = CubemapLayout::default();
        CubemapTextureFace::VARIANTS
            .iter()
            .copied()
            .find(|face| layout.get_direction(*face) == CubemapFaceAxis::from(value))
            .unwrap_or(CubemapTextureFace::Front)
    }
}
impl From<CubemapFaceDirection> for CubemapFaceAxis {
    fn from(value: CubemapFaceDirection) -> Self {
        match value {
            CubemapFaceDirection::PositiveX => CubemapFaceAxis::PositiveX,
            CubemapFaceDirection::NegativeX => CubemapFaceAxis::NegativeX,
            CubemapFaceDirection::PositiveY => CubemapFaceAxis::PositiveY,
            CubemapFaceDirection::NegativeY => CubemapFaceAxis::NegativeY,
            CubemapFaceDirection::PositiveZ => CubemapFaceAxis::PositiveZ,
            CubemapFaceDirection::NegativeZ => CubemapFaceAxis::NegativeZ,
        }
    }
}

#[derive(Debug)]
pub struct CubemapTexture {
    /// Идентификатор текстуры
    id: TextureId,
    /// Размер грани в пикселях
    size: usize,
    /// Отправитель команд OpenGL
    render_producer: RenderQueueCommandProducer,
}
impl Drop for CubemapTexture {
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
impl CubemapTexture {
    /// Начальная загрузка текстуры в OpenGL
    fn init(context: &mut OpenGlContext, texture: &CpuCubemapTexture) -> SimpleResult<TextureId> {
        let mut rollbacker = Rollbacker::new();

        let id = TextureId::next();

        let size = texture.get_size();
        let gl_size = i32::try_from(size).map_err(|err| simple_error!(err.to_string()))?;
        let max_cube_map_texture_size = context.get_limits().get_max_cube_map_texture_size();
        if gl_size > max_cube_map_texture_size {
            bail!(
                "Cubemap texture face size is too large: {}px. Max allowed texture face size is {}px",
                size,
                max_cube_map_texture_size
            );
        }

        let target = MipmappedTextureTarget::TextureCubeMap;

        // Форматы текстуры
        let gl_gpu_format = i32::try_from(gl::SRGB8_ALPHA8).map_err(SimpleError::from)?;
        let gl_app_format = gl::RGBA;

        let mut raw_faces: Vec<Vec<&[u8]>> =
            vec![Vec::with_capacity(texture.get_mip_levels_count()); CubemapTextureFace::COUNT];
        for face in CubemapTextureFace::VARIANTS {
            let levels = texture.get_mip_levels_count();
            for level_index in 0..levels {
                let level_pixels = texture.get_pixels(*face, level_index)?;
                let level: &[u8] = bytemuck::try_cast_slice(level_pixels)
                    .map_err(|err| simple_error!(err.to_string()))?;
                raw_faces[face.index()].push(level);
            }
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

        // Автоматическое уничтожение дескриптора текстуры при ошибках
        rollbacker.add_step(move || unsafe { gl::DeleteTextures(1, &opengl_id.get()) });

        // Делаем текстуру текущей (на время выполнения метода)
        let mut binding_guard = TextureBindingGuard::try_new(
            unpack_alignment_guard.get_context_mut(),
            target.into(),
            opengl_id,
            TextureUnit::ZERO_UNIT,
        )?;

        // Загружаем пиксели в текстуру
        let layout = texture.get_layout();
        for face in CubemapTextureFace::VARIANTS {
            let mut level_size = gl_size;
            let direction = CubemapFaceDirection::from(layout.get_direction(*face));
            for (level, pixels) in raw_faces[face.index()].iter().enumerate() {
                unsafe {
                    gl::TexImage2D(
                        direction as u32,
                        level as i32,
                        gl_gpu_format,
                        level_size,
                        level_size,
                        0,
                        gl_app_format,
                        gl::UNSIGNED_BYTE,
                        pixels.as_ptr().cast(),
                    );
                }
                level_size = (level_size / 2).max(1);
            }
        }

        // Настраиваем параметры текстуры
        let wizard = MipmappedTextureParametersWizard::new(binding_guard.get_context(), target);
        wizard.apply(MipmappedTextureMinFilter::LinearMipmapLinear)?;
        wizard.apply(TextureMagFilter::Linear)?;
        wizard.apply(MipmappedTextureWrap::new(
            TextureWrapAxis::S,
            MipmappedTextureWrapMode::ClampToEdge,
        ))?;
        wizard.apply(MipmappedTextureWrap::new(
            TextureWrapAxis::T,
            MipmappedTextureWrapMode::ClampToEdge,
        ))?;
        wizard.apply(MipmappedTextureWrap::new(
            TextureWrapAxis::R,
            MipmappedTextureWrapMode::ClampToEdge,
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

    /// Асинхронно создает кубическую текстуру в контексте OpenGL
    pub async fn try_new_async(
        render_producer: RenderQueueCommandProducer,
        texture: &CpuCubemapTexture,
    ) -> SimpleResult<Self> {
        let size = texture.get_size();

        let texture = texture.clone(); // "Жирновато", но потокобезопасно, благо делается один раз
        let init_handle = render_producer
            .publish(move |context: &mut OpenGlContext| CubemapTexture::init(context, &texture));

        let id = init_handle.await??;

        Ok(Self {
            id,
            size,
            render_producer: render_producer.clone(),
        })
    }

    /// Создает кубическую текстуру в контексте OpenGL
    pub fn try_new_in_context(
        context: &mut OpenGlContext,
        texture: &CpuCubemapTexture,
    ) -> SimpleResult<Self> {
        let id = CubemapTexture::init(context, texture)?;
        Ok(Self {
            id,
            size: texture.get_size(),
            render_producer: context.render_command_producer(),
        })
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

    pub async fn refresh(&self, texture: &CpuCubemapTexture) -> SimpleResult<()> {
        // TODO: Добавить обновление текстуры
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn face_to_direction_mapping_matches_standard_layout() {
        assert_eq!(
            CubemapFaceDirection::from(CubemapTextureFace::Front),
            CubemapFaceDirection::PositiveZ
        );
        assert_eq!(
            CubemapFaceDirection::from(CubemapTextureFace::Back),
            CubemapFaceDirection::NegativeZ
        );
        assert_eq!(
            CubemapFaceDirection::from(CubemapTextureFace::Up),
            CubemapFaceDirection::PositiveY
        );
        assert_eq!(
            CubemapFaceDirection::from(CubemapTextureFace::Down),
            CubemapFaceDirection::NegativeY
        );
        assert_eq!(
            CubemapFaceDirection::from(CubemapTextureFace::Left),
            CubemapFaceDirection::NegativeX
        );
        assert_eq!(
            CubemapFaceDirection::from(CubemapTextureFace::Right),
            CubemapFaceDirection::PositiveX
        );
    }

    #[test]
    fn axis_to_direction_mapping_covers_all_cube_faces() {
        assert_eq!(
            CubemapFaceDirection::from(CubemapFaceAxis::PositiveX),
            CubemapFaceDirection::PositiveX
        );
        assert_eq!(
            CubemapFaceDirection::from(CubemapFaceAxis::NegativeX),
            CubemapFaceDirection::NegativeX
        );
        assert_eq!(
            CubemapFaceDirection::from(CubemapFaceAxis::PositiveY),
            CubemapFaceDirection::PositiveY
        );
        assert_eq!(
            CubemapFaceDirection::from(CubemapFaceAxis::NegativeY),
            CubemapFaceDirection::NegativeY
        );
        assert_eq!(
            CubemapFaceDirection::from(CubemapFaceAxis::PositiveZ),
            CubemapFaceDirection::PositiveZ
        );
        assert_eq!(
            CubemapFaceDirection::from(CubemapFaceAxis::NegativeZ),
            CubemapFaceDirection::NegativeZ
        );
    }
}
