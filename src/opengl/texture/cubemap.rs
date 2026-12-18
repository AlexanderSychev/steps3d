//! Кубическая текстура (cubemap)

use super::super::context::OpenGlContext;
use super::super::handles::{TextureDescriptor, TextureId};
use super::super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::super::typings::impl_gl_enum_traits;
use super::pixel_storage::{PixelAlignment, PixelAlignmentGuard, PixelStorageParamsGroup};
use super::target::{MipmappedTextureTarget, TextureUnit};
use crate::graphics::CubemapTexture as CpuCubemapTexture;
use crate::graphics::CubemapTextureFace;
use simple_error::{SimpleResult, simple_error};
use strum::FromRepr;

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
impl From<CubemapTextureFace> for CubemapFaceDirection {
    fn from(face: CubemapTextureFace) -> Self {
        match face {
            CubemapTextureFace::Front => CubemapFaceDirection::PositiveZ,
            CubemapTextureFace::Back => CubemapFaceDirection::NegativeZ,
            CubemapTextureFace::Up => CubemapFaceDirection::PositiveY,
            CubemapTextureFace::Down => CubemapFaceDirection::NegativeY,
            CubemapTextureFace::Left => CubemapFaceDirection::NegativeX,
            CubemapTextureFace::Right => CubemapFaceDirection::PositiveX,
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
        let id = TextureId::next();

        let size = texture.get_size();
        let gl_size = i32::try_from(size).map_err(|err| simple_error!(err.to_string()))?;
        let max_cube_map_texture_size = context.get_limits().get_max_cube_map_texture_size();
        if gl_size > max_cube_map_texture_size {
            return Err(simple_error!(
                "Cubemap texture face size is too large: {}px. Max allowed texture face size is {}px",
                size,
                max_cube_map_texture_size
            ));
        }

        let target = MipmappedTextureTarget::TextureCubeMap;

        // Форматы текстуры
        let gl_gpu_format =
            i32::try_from(gl::SRGB8_ALPHA8).map_err(|err| simple_error!(err.to_string()))?;
        let gl_app_format = gl::RGBA;

        Ok(id)
    }

    pub fn try_new_in_context(
        context: &mut OpenGlContext,
        texture: &CpuCubemapTexture,
    ) -> SimpleResult<Self> {
        todo!()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn face_to_direction_mapping() {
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
}
