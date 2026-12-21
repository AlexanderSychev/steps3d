use super::handles::{CubemapId, TextureId};
use palette::Srgba;

/// Материал поверхности: базовый цвет, текстуры, отражение окружения и блики.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material {
    /// Флаг зеркального отражения
    pub mirror: bool,
    /// Множитель яркости планарного отражения; Lua ограничивает его диапазоном `0.0..=1.0`.
    pub mirror_multiplier: f32,
    /// Базовый цвет поверхности
    pub base_color: Srgba<u8>,
    /// Дескриптор текстуры
    pub diffuse_texture: Option<TextureId>,
    /// Карта фонового затенения
    pub ambient_map: Option<TextureId>,
    /// Карта смещения вершин вдоль нормали (высота 0.5 соответствует нулевому смещению).
    pub displacement_map: Option<TextureId>,
    /// Максимальная амплитуда смещения в локальных единицах модели.
    pub displacement_scale: f32,
    /// Карта нормалей
    pub normal_map: Option<TextureId>,
    /// Карта маски блика (красный канал).
    pub specular_map: Option<TextureId>,
    /// Дескриптор кубической карты
    pub cubemap: Option<CubemapId>,
    /// Сила отражения окружения в диапазоне `0.0..=1.0`.
    pub reflection_strength: f32,
    /// Цветовой множитель для отражения окружения.
    pub reflection_tint: Srgba<u8>,
    /// Прозрачность планарного зеркала; общий шейдер поверхности пока не использует это поле.
    pub opacity: f32,
    /// Цвет блика Блинна—Фонга (обычно белый для диэлектриков).
    pub specular_color: Srgba<u8>,
    /// Множитель яркости блика; неотрицательное значение.
    pub specular_strength: f32,
    /// Показатель степени блика: большее значение даёт более узкий и резкий блик.
    pub shininess: f32,
}
impl Default for Material {
    fn default() -> Self {
        Self {
            mirror: false,
            mirror_multiplier: 1.0,
            base_color: Srgba::new(255, 255, 255, 255),
            diffuse_texture: None,
            ambient_map: None,
            displacement_map: None,
            displacement_scale: 0.05,
            normal_map: None,
            specular_map: None,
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
