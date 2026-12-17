//! Кубическая текстура (cubemap)

use crate::graphics::CubemapTextureFace;
use super::super::typings::impl_gl_enum_traits;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn face_to_direction_mapping() {
        assert_eq!(CubemapFaceDirection::from(CubemapTextureFace::Front), CubemapFaceDirection::PositiveZ);
        assert_eq!(CubemapFaceDirection::from(CubemapTextureFace::Back), CubemapFaceDirection::NegativeZ);
        assert_eq!(CubemapFaceDirection::from(CubemapTextureFace::Up), CubemapFaceDirection::PositiveY);
        assert_eq!(CubemapFaceDirection::from(CubemapTextureFace::Down), CubemapFaceDirection::NegativeY);
        assert_eq!(CubemapFaceDirection::from(CubemapTextureFace::Left), CubemapFaceDirection::NegativeX);
        assert_eq!(CubemapFaceDirection::from(CubemapTextureFace::Right), CubemapFaceDirection::PositiveX);
    }
}
