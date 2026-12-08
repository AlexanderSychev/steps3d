use super::handles::TextureId;
use palette::Srgba;

/// Материал текстуры
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Material {
    // TODO: Добавить другие поля из старого рейтрейсера
    /// Флаг зеркального отражения
    pub mirror: bool,
    /// Базовый цвет поверхности
    pub base_color: Srgba<u8>,
    /// Дескриптор текстуры
    pub diffuse_texture: Option<TextureId>,
}
impl Default for Material {
    fn default() -> Self {
        Self {
            mirror: false,
            base_color: Srgba::new(255, 255, 255, 255),
            diffuse_texture: None,
        }
    }
}
