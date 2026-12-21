use super::handles::{CubemapId, TextureId};
use glam::Vec3;
use palette::Srgba;

/// Материал поверхности: базовый цвет, карты, освещение и отражение окружения.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material {
    /// Флаг планарного зеркального отражения.
    pub mirror: bool,
    /// Множитель яркости планарного отражения; Lua ограничивает его диапазоном `0.0..=1.0`.
    pub mirror_multiplier: f32,
    /// Базовый цвет поверхности.
    pub base_color: Srgba<u8>,
    /// Текстура albedo/diffuse.
    pub diffuse_texture: Option<TextureId>,
    /// Карта фонового затенения (AO).
    pub ambient_map: Option<TextureId>,
    /// Сила AO в диапазоне `0.0..=1.0`.
    pub ambient_strength: f32,
    /// Карта metallic-roughness glTF (metalness — B, roughness — G).
    pub metallic_roughness_map: Option<TextureId>,
    /// Фактор металличности glTF в диапазоне `0.0..=1.0`.
    pub metallic_factor: f32,
    /// Фактор шероховатости glTF в диапазоне `0.0..=1.0`.
    pub roughness_factor: f32,
    /// Карта смещения вершин вдоль нормали (высота 0.5 соответствует нулевому смещению).
    pub displacement_map: Option<TextureId>,
    /// Максимальная амплитуда смещения в локальных единицах модели.
    pub displacement_scale: f32,
    /// Карта нормалей в касательном пространстве.
    pub normal_map: Option<TextureId>,
    /// Множитель рельефа карты нормалей.
    pub normal_scale: f32,
    /// Карта маски блика (красный канал, либо alpha для KHR_materials_specular).
    pub specular_map: Option<TextureId>,
    /// Использовать alpha вместо красного канала карты блика.
    pub specular_map_alpha: bool,
    /// Кубическая карта окружения.
    pub cubemap: Option<CubemapId>,
    /// Сила отражения окружения в диапазоне `0.0..=1.0`.
    pub reflection_strength: f32,
    /// Цветовой множитель для отражения окружения.
    pub reflection_tint: Srgba<u8>,
    /// Прозрачность планарного зеркала; обычный шейдер поверхности пока её не использует.
    pub opacity: f32,
    /// Цвет блика Блинна—Фонга.
    pub specular_color: Srgba<u8>,
    /// Множитель RGB-компонент цвета блика KHR_materials_specular.
    pub specular_color_factor: Vec3,
    /// Карта цвета блика (sRGB; RGB-каналы KHR_materials_specular).
    pub specular_color_map: Option<TextureId>,
    /// Отметка о наличии карты цвета блика (нужна при отсутствии карты-текстуры).
    pub has_specular_color_map: bool,
    /// Множитель яркости блика; неотрицательное значение.
    pub specular_strength: f32,
    /// Интенсивность собственного свечения материала в линейном пространстве.
    pub emissive_color: Vec3,
    /// Карта собственного свечения (sRGB).
    pub emissive_map: Option<TextureId>,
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
            ambient_strength: 1.0,
            metallic_roughness_map: None,
            metallic_factor: 0.0,
            roughness_factor: 1.0,
            displacement_map: None,
            displacement_scale: 0.05,
            normal_map: None,
            normal_scale: 1.0,
            specular_map: None,
            specular_map_alpha: false,
            cubemap: None,
            reflection_strength: 0.0,
            reflection_tint: Srgba::new(255, 255, 255, 255),
            opacity: 1.0,
            specular_color: Srgba::new(255, 255, 255, 255),
            specular_color_factor: Vec3::ONE,
            specular_color_map: None,
            has_specular_color_map: false,
            specular_strength: 0.5,
            emissive_color: Vec3::ZERO,
            emissive_map: None,
            shininess: 32.0,
        }
    }
}
