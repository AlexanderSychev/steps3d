//! Назначнение текстур

use super::super::typings::impl_gl_enum_traits;
use simple_error::{SimpleError, SimpleResult};
use strum::{EnumIter, FromRepr};

/// Номер "слота" текстуры в шейдере
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, PartialOrd, Ord)]
#[repr(transparent)]
pub struct TextureUnit(u32);
impl TextureUnit {
    /// Максимальное количество текстурных слотов.
    /// Драйвер обычно дает **гораздо больше 32 слотов**: даже дискретные и встроенные могут поддерживать до 384 слотов.
    /// Поэтому, максимальное значение считается по формуле `u32::MAX - gl::TEXTURE0 + 1`.
    /// Реальный лимит выясняется после опроса GPU.
    pub const MAX_UNITS: u32 = u32::MAX - gl::TEXTURE0 + 1;

    /// Нулевой текстурный слот (можно использовать как значение по-умолчанию)
    pub const ZERO_UNIT: Self = Self(gl::TEXTURE0);

    /// Создаёт юнит по индексу (0..Self::MAX_UNITS)
    pub const fn from_index(index: u32) -> Option<Self> {
        if index < Self::MAX_UNITS {
            Some(Self(gl::TEXTURE0 + index))
        } else {
            None
        }
    }

    /// Создаёт юнит из сырой константы OpenGL
    pub const fn from_gl(raw: u32) -> Option<Self> {
        if raw >= gl::TEXTURE0 && (raw - gl::TEXTURE0) < Self::MAX_UNITS {
            Some(Self(raw))
        } else {
            None
        }
    }

    /// Возвращает сырую константу OpenGL
    pub const fn as_gl(self) -> u32 {
        self.0
    }

    /// Возвращает индекс текстурного слота (0..Self::MAX_UNITS)
    pub const fn index(self) -> u32 {
        self.0 - gl::TEXTURE0
    }
}
impl Default for TextureUnit {
    fn default() -> Self {
        Self::ZERO_UNIT
    }
}

/// Назначение текстуры
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr, EnumIter)]
#[repr(u32)]
pub enum TextureTarget {
    Texture1d = gl::TEXTURE_1D,
    Texture2d = gl::TEXTURE_2D,
    Texture3d = gl::TEXTURE_3D,
    Texture1dArray = gl::TEXTURE_1D_ARRAY,
    Texture2dArray = gl::TEXTURE_2D_ARRAY,
    TextureRectangle = gl::TEXTURE_RECTANGLE,
    TextureCubeMap = gl::TEXTURE_CUBE_MAP,
    TextureCubeMapArray = gl::TEXTURE_CUBE_MAP_ARRAY,
    TextureBuffer = gl::TEXTURE_BUFFER,
    Texture2dMultisample = gl::TEXTURE_2D_MULTISAMPLE,
    Texture2dMultisampleArray = gl::TEXTURE_2D_MULTISAMPLE_ARRAY,
}
impl TextureTarget {
    /// Получить "альтернативную" версию соответствующей константы OpenGL
    /// (для проверки текущей привязанной текстуры)
    pub fn to_binding(&self) -> u32 {
        match self {
            TextureTarget::Texture1d => gl::TEXTURE_BINDING_1D,
            TextureTarget::Texture2d => gl::TEXTURE_BINDING_2D,
            TextureTarget::Texture3d => gl::TEXTURE_BINDING_3D,
            TextureTarget::Texture1dArray => gl::TEXTURE_BINDING_1D_ARRAY,
            TextureTarget::Texture2dArray => gl::TEXTURE_BINDING_2D_ARRAY,
            TextureTarget::TextureRectangle => gl::TEXTURE_BINDING_RECTANGLE,
            TextureTarget::TextureCubeMap => gl::TEXTURE_BINDING_CUBE_MAP,
            TextureTarget::TextureCubeMapArray => gl::TEXTURE_BINDING_CUBE_MAP_ARRAY,
            TextureTarget::TextureBuffer => gl::TEXTURE_BINDING_BUFFER,
            TextureTarget::Texture2dMultisample => gl::TEXTURE_BINDING_2D_MULTISAMPLE,
            TextureTarget::Texture2dMultisampleArray => gl::TEXTURE_BINDING_2D_MULTISAMPLE_ARRAY,
        }
    }
}

/// Типаж-маркер для текстур, поддерживающих базовые параметры
pub trait SupportsTextureParameters: Into<TextureTarget> + Copy {}

/// Типаж-маркер для текстур, поддерживающих MIP-уровни и уровни детализации
pub trait SupportsMipmaps: SupportsTextureParameters {}

/// Обычные текстуры с мипмапами и полной поддержкой параметров
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr)]
#[repr(u32)]
pub enum MipmappedTextureTarget {
    Texture1d = gl::TEXTURE_1D,
    Texture2d = gl::TEXTURE_2D,
    Texture3d = gl::TEXTURE_3D,
    Texture1dArray = gl::TEXTURE_1D_ARRAY,
    Texture2dArray = gl::TEXTURE_2D_ARRAY,
    TextureCubeMap = gl::TEXTURE_CUBE_MAP,
    TextureCubeMapArray = gl::TEXTURE_CUBE_MAP_ARRAY,
}
impl TryFrom<TextureTarget> for MipmappedTextureTarget {
    type Error = SimpleError;
    fn try_from(value: TextureTarget) -> SimpleResult<Self> {
        MipmappedTextureTarget::try_from(value as u32)
    }
}
impl From<MipmappedTextureTarget> for TextureTarget {
    fn from(value: MipmappedTextureTarget) -> Self {
        TextureTarget::from_repr(value as u32).unwrap()
    }
}
impl SupportsTextureParameters for MipmappedTextureTarget {}
impl SupportsMipmaps for MipmappedTextureTarget {}

/// Прямоугольные текстуры (поддерживают фильтрацию и swizzle, но без мипмапов и Repeat)
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr)]
#[repr(u32)]
pub enum RectangleTextureTarget {
    TextureRectangle = gl::TEXTURE_RECTANGLE,
}
impl TryFrom<TextureTarget> for RectangleTextureTarget {
    type Error = SimpleError;
    fn try_from(value: TextureTarget) -> SimpleResult<Self> {
        RectangleTextureTarget::try_from(value as u32)
    }
}
impl From<RectangleTextureTarget> for TextureTarget {
    fn from(value: RectangleTextureTarget) -> Self {
        TextureTarget::from_repr(value as u32).unwrap()
    }
}
impl SupportsTextureParameters for RectangleTextureTarget {}

/// Текстуры без поддержки параметров (Buffer, Multisample)
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr)]
#[repr(u32)]
pub enum UnsampledTextureTarget {
    TextureBuffer = gl::TEXTURE_BUFFER,
    Texture2dMultisample = gl::TEXTURE_2D_MULTISAMPLE,
    Texture2dMultisampleArray = gl::TEXTURE_2D_MULTISAMPLE_ARRAY,
}
impl TryFrom<TextureTarget> for UnsampledTextureTarget {
    type Error = SimpleError;
    fn try_from(value: TextureTarget) -> SimpleResult<Self> {
        UnsampledTextureTarget::try_from(value as u32)
    }
}
impl From<UnsampledTextureTarget> for TextureTarget {
    fn from(value: UnsampledTextureTarget) -> Self {
        TextureTarget::from_repr(value as u32).unwrap()
    }
}

impl_gl_enum_traits!(
    TextureTarget,
    MipmappedTextureTarget,
    RectangleTextureTarget,
    UnsampledTextureTarget,
);

#[cfg(test)]
mod tests {
    use super::TextureUnit;

    #[test]
    fn indices_31_and_32_round_trip() {
        for index in [31, 32] {
            let unit = TextureUnit::from_index(index).expect("unit index should be representable");

            assert_eq!(unit.index(), index);
            assert_eq!(unit.as_gl(), gl::TEXTURE0 + index);
            assert_eq!(TextureUnit::from_gl(unit.as_gl()), Some(unit));
        }
    }

    #[test]
    fn final_representable_index_maps_to_u32_max() {
        let last_index = TextureUnit::MAX_UNITS - 1;
        let unit = TextureUnit::from_index(last_index).expect("last unit should be representable");

        assert_eq!(unit.index(), last_index);
        assert_eq!(unit.as_gl(), u32::MAX);
        assert_eq!(TextureUnit::from_gl(u32::MAX), Some(unit));
        assert!(TextureUnit::from_index(TextureUnit::MAX_UNITS).is_none());
    }

    #[test]
    fn raw_values_below_texture0_are_rejected() {
        assert!(TextureUnit::from_gl(gl::TEXTURE0 - 1).is_none());
        assert_eq!(
            TextureUnit::from_gl(gl::TEXTURE0),
            Some(TextureUnit::ZERO_UNIT)
        );
    }
}
