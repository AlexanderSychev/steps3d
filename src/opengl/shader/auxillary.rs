//! Вспомогательные структуры данных для шейдеров

use crate::graphics::LightSource;
use crate::graphics::{Scene, SceneNodeContent};
use crate::opengl::ProgramBindGuard;
use glam::Vec3;
use palette::LinSrgb;
use simple_error::SimpleResult;

/// Максимальное число источников света в шейдере
/// (надо узнать, откуда оно вообще берется)
pub const MAX_LIGHTS: usize = 16;

/// Направленный источник цвета (`LightSource::Directional`)
const LIGHT_DIRECTIONAL: i32 = 0;

/// Точечный источник света (`LightSource::Point`)
const LIGHT_POINT: i32 = 1;

/// Прожектор (`LightSource::Spot`)
const LIGHT_SPOT: i32 = 2;

/// Представление структуры `Light` в шейдере
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct GpuLight {
    /// Тип источника
    pub light_type: i32, // 0 = Directional, 1 = Point, 2 = Spot
    /// Мировая позиция (для точечного и прожектора)
    pub position: Vec3,
    /// Направление ЛУЧА света в мире (для направленного и прожектора)
    pub direction: Vec3,
    /// Цвет источника (Линейный RGB * intensity)
    pub color: Vec3,
    /// Радиус затухания (для точечного и прожектора)
    pub range: f32,
    /// Косинус половины внутреннего угла (для прожектора)
    pub inner_cos: f32,
    /// Косинус половины внешнего угла (для прожектора)
    pub outer_cos: f32,
}

impl GpuLight {
    /// Является ли источник направленным
    pub fn is_directional(&self) -> bool {
        self.light_type == LIGHT_DIRECTIONAL
    }

    /// Является ли источник прожектором
    pub fn is_spot(&self) -> bool {
        self.light_type == LIGHT_SPOT
    }

    /// Является ли источник точечным
    pub fn is_point(&self) -> bool {
        self.light_type == LIGHT_POINT
    }

    /// Собрать до MAX_LIGHTS источников из сцены (вызывать после scene.update_world_matrices())
    pub fn collect_from_scene(scene: &Scene) -> Vec<Self> {
        let mut gpu_lights = Vec::new();

        for (node_id, node) in scene.iter() {
            if gpu_lights.len() >= MAX_LIGHTS {
                break;
            }
            if !matches!(node.get_content(), SceneNodeContent::Light(_)) {
                continue;
            }
            let Some(light) = scene.get_light(node_id) else {
                continue;
            };

            let world = node.get_world_matrix();
            let position = world.w_axis.truncate();
            // В вашей левосторонней системе локальная ось +Z узла — это направление взгляда/луча
            let direction = world.z_axis.truncate().normalize_or_zero();

            let linear_rgb: LinSrgb<f32> = light.get_color().into_linear();
            let color = Vec3::new(linear_rgb.red, linear_rgb.green, linear_rgb.blue)
                * light.get_intensity();

            let gpu_light = match light {
                LightSource::Directional(_) => Self {
                    light_type: LIGHT_DIRECTIONAL,
                    position: Vec3::ZERO,
                    direction,
                    color,
                    range: 0.0,
                    inner_cos: 0.0,
                    outer_cos: 0.0,
                },
                LightSource::Point(point) => Self {
                    light_type: LIGHT_POINT,
                    position,
                    direction: Vec3::ZERO,
                    color,
                    range: point.get_range(),
                    inner_cos: 0.0,
                    outer_cos: 0.0,
                },
                LightSource::Spot(spot) => Self {
                    light_type: LIGHT_SPOT,
                    position,
                    direction,
                    color,
                    range: spot.get_range(),
                    // Углы в SpotLight полные, поэтому для косинуса делим пополам
                    inner_cos: (spot.get_inner_angle() * 0.5).cos(),
                    outer_cos: (spot.get_outer_angle() * 0.5).cos(),
                },
            };

            gpu_lights.push(gpu_light);
        }

        gpu_lights
    }

    /// Загрузить список источников в активную шейдерную программу
    pub fn upload_all(lights: &[Self], guard: &mut ProgramBindGuard) -> SimpleResult<()> {
        let count = i32::try_from(lights.len()).unwrap_or(0);
        guard.set_uniform("lights_count", &count)?;

        for (i, light) in lights.iter().enumerate() {
            guard.set_uniform(&format!("lights[{i}].type"), &light.light_type)?;
            guard.set_uniform(&format!("lights[{i}].position"), &light.position)?;
            guard.set_uniform(&format!("lights[{i}].direction"), &light.direction)?;
            guard.set_uniform(&format!("lights[{i}].color"), &light.color)?;
            guard.set_uniform(&format!("lights[{i}].range"), &light.range)?;
            guard.set_uniform(&format!("lights[{i}].inner_cos"), &light.inner_cos)?;
            guard.set_uniform(&format!("lights[{i}].outer_cos"), &light.outer_cos)?;
        }

        Ok(())
    }
}
