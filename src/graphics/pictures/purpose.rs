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
    /// Текстура с картой отражений
    Specular,
}
