use super::handles::{TextureId, CubemapId};
use palette::Srgba;

/// Материал текстуры
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material {
    /// Флаг зеркального отражения
    pub mirror: bool,
    /// Множитель цветовых координат для отражения
    pub mirror_multiplier: f32,
    /// Базовый цвет поверхности
    pub base_color: Srgba<u8>,
    /// Дескриптор текстуры
    pub diffuse_texture: Option<TextureId>,
    /// Дескриптор кубической карты
    pub cubemap: Option<CubemapId>,
    /// Прозрачность поверхности
    pub opacity: f32,
}
impl Default for Material {
    fn default() -> Self {
        Self {
            mirror: false,
            mirror_multiplier: 1.0,
            base_color: Srgba::new(255, 255, 255, 255),
            diffuse_texture: None,
            cubemap: None,
            opacity: 1.0,
        }
    }
}
