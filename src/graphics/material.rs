use super::handles::{CubemapId, TextureId};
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
    /// Сила отражения
    pub reflection_strength: f32,
    /// Цвет отражения
    pub reflection_tint: Srgba<u8>,
    /// Прозрачность поверхности
    pub opacity: f32,
    /// Цвет блика (для диэлектриков — белый, для металлов — оттенок металла)
    pub specular_color: Srgba<u8>,
    /// Сила блика (>= 0.0)
    pub specular_strength: f32,
    /// Блеск / резкость блика (обычно от 2.0 до 256.0)
    pub shininess: f32,
}
impl Default for Material {
    fn default() -> Self {
        Self {
            mirror: false,
            mirror_multiplier: 1.0,
            base_color: Srgba::new(255, 255, 255, 255),
            diffuse_texture: None,
            cubemap: None,
            reflection_strength: 0.0,
            reflection_tint: Srgba::new(255, 255, 255, 255),
            opacity: 1.0,
            specular_color: Srgba::new(255, 255, 255, 255),
            specular_strength: 0.5,
            shininess: 32.0,
        }
    }
}
