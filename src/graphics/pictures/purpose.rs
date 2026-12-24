//! Предназначение текстуры

use strum::VariantArray;

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq, Default, VariantArray)]
pub enum TexturePurpose {
    /// Обычная текстура с цветами
    #[default]
    Color,
    /// Текстура с картой фонового затенения
    Ambient,
    /// Текстура с картой смещения
    Displacement,
    /// Текстура с картой нормалей
    Normal,
    /// Текстура с картой бликов
    Specular,
    /// Линейная карта metallic-roughness (metalness в B, roughness в G)
    MetallicRoughness,
    /// Цветная карта блика KHR_materials_specular (sRGB)
    SpecularColor,
}
impl TexturePurpose {
    /// Должна ли карта хранить цветовые данные в sRGB (иначе — линейные данные)
    pub fn is_srgb(self) -> bool {
        matches!(self, Self::Color | Self::SpecularColor)
    }
}
