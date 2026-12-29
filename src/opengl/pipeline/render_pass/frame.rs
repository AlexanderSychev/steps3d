//! Данные кадра: состояние, которое проход получает на время отрисовки

use super::super::utils::{LOCAL_PLANE, light_up_direction, spot_light_space_matrix};
use crate::graphics::{
    CubemapId, Material, MaterialId, MeshId, NodeId, Scene, SceneNodeContent, TextureId,
};
use crate::opengl::GpuLight;
use glam::{Mat3, Mat4, Vec3, Vec4};
use palette::Srgba;
use simple_error::SimpleResult;

/// Снимок одного объекта сцены для отрисовки в кадре.
///
/// В отличие от узлов сцены, снимок не содержит ссылок на [`Scene`] и живет до конца
/// команды отрисовки в очереди render-потока, пока CPU-поток продолжает менять сцену.
#[derive(Debug, Clone)]
pub struct RenderItemSnapshot {
    /// Дескриптор сетки
    pub mesh_id: MeshId,
    /// Дескриптор текстуры (если есть)
    pub texture_id: Option<TextureId>,
    /// Карта нормалей (если есть)
    pub normal_map_id: Option<TextureId>,
    /// Масштаб карты нормалей.
    pub normal_scale: f32,
    /// Карта metallic-roughness из glTF (metalness — B, roughness — G).
    pub metallic_roughness_map_id: Option<TextureId>,
    pub metallic_factor: f32,
    pub roughness_factor: f32,
    /// Карта собственного свечения.
    pub emissive_map_id: Option<TextureId>,
    /// Карта цвета блика (sRGB).
    pub specular_color_map_id: Option<TextureId>,
    pub has_specular_color_map: bool,
    pub emissive_color: Vec3,
    pub specular_map_alpha: bool,
    pub specular_color_factor: Vec3,
    pub ambient_strength: f32,
    /// Карта смещения (если есть)
    pub displacement_map_id: Option<TextureId>,
    /// Амплитуда смещения в локальных единицах
    pub displacement_scale: f32,
    /// Карта маски блика (если есть)
    pub specular_map_id: Option<TextureId>,
    /// Карта фонового затенения (если есть)
    pub ambient_map_id: Option<TextureId>,
    /// Дескриптор кубической текстуры (если есть)
    pub cubemap_id: Option<CubemapId>,
    /// Сила отражения окружения
    pub reflection_strength: f32,
    /// Цвет отражения окружения
    pub reflection_tint: Srgba<u8>,
    /// Цвет блика (для диэлектриков — белый, для металлов — оттенок металла)
    pub specular_color: Srgba<u8>,
    /// Сила блика (>= 0.0)
    pub specular_strength: f32,
    /// Блеск / резкость блика (обычно от 2.0 до 256.0)
    pub shininess: f32,
    /// Модельная матрица
    pub model: Mat4,
    /// Нормальная матрица (для преобразования нормалей)
    pub normal_matrix: Mat3,
    /// Цвет материала (базовый цвет)
    pub base_color: Srgba<u8>,
    /// Флаг зеркального отражения
    pub mirror: bool,
    /// Плоскость отражения в мировых координатах (нормализованная, только для зеркал)
    pub world_plane: Vec4,
    /// Множитель цветовых координат для отражения
    pub mirror_multiplier: f32,
    /// Прозрачность поверхности
    pub opacity: f32,
}

/// Данные одного кадра, собранные со сцены на CPU перед постановкой команды отрисовки.
///
/// `FramePacket` создаётся один раз на кадр в [`FramePacket::extract`] и передаётся всем
/// проходам через [`PassContext::frame`]: проходы видят один и тот же снимок и не могут
/// его менять.
///
/// В снимок попадают только узлы типа [`SceneNodeContent::Mesh`], уже отсортированные
/// по паре `(материал, меш)`, чтобы при отрисовке минимизировать смену шейдеров
/// и текстур. Объекты разделены на две группы:
///
/// - [`FramePacket::regular_items`] — обычные объекты сцены;
/// - [`FramePacket::mirror_items`] — объекты с материалом-зеркалом.
///
/// Разделение нужно проходу отражений: отражённая сцена рендерится только из обычных
/// объектов, а сами зеркала рисуются после неё отдельным шейдером.
#[derive(Debug, Clone)]
pub struct FramePacket {
    /// Матрица вида (world -> view)
    pub(in crate::opengl::pipeline) view: Mat4,
    /// Матрица проекции (view -> clip)
    pub(in crate::opengl::pipeline) projection: Mat4,
    /// Матрица "вид-проекция" (world -> clip), обычно `projection * view`
    pub(in crate::opengl::pipeline) view_projection: Mat4,
    /// Мировая позиция камеры
    pub(in crate::opengl::pipeline) camera_world_pos: Vec3,
    /// Цвет фонового (рассеянного) освещения
    pub(in crate::opengl::pipeline) ambient_color: Vec3,
    /// Источники освещения кадра
    pub(in crate::opengl::pipeline) lights: Vec<GpuLight>,
    /// Матрица перевода мировых координат в пространство источника света
    pub(in crate::opengl::pipeline) light_space_matrix: Mat4,
    /// Индекс `DirectionalLight` в массиве `lights`, для которого строится карта теней
    pub(in crate::opengl::pipeline) shadow_light_index: Option<i32>,
    /// Матрица перевода мировых координат в пространство прожектора
    pub(in crate::opengl::pipeline) spot_light_space_matrix: Mat4,
    /// Индекс `SpotLight` в массиве `lights`, для которого строится карта теней
    pub(in crate::opengl::pipeline) spot_shadow_light_index: Option<i32>,
    /// Объекты сцены, не являющиеся зеркалами (основная геометрия)
    pub(in crate::opengl::pipeline) regular_items: Vec<RenderItemSnapshot>,
    /// Объекты-зеркала
    pub(in crate::opengl::pipeline) mirror_items: Vec<RenderItemSnapshot>,
    /// Кубическая текстура неба (если есть)
    pub(in crate::opengl::pipeline) skybox_cubemap_id: Option<CubemapId>,
    /// Цвет тонирования скайбокса
    pub(in crate::opengl::pipeline) skybox_tint: Option<Vec3>,
    /// Интенсивность скайбокса
    pub(in crate::opengl::pipeline) skybox_intensity: Option<f32>,
    /// Индекс точечного источника света
    pub(in crate::opengl::pipeline) point_shadow_light_index: Option<i32>,
    /// Позиция точеченого истоника света
    pub(in crate::opengl::pipeline) point_shadow_pos: Vec3,
    /// Дальняя плоскость теней точечного источника света
    pub(in crate::opengl::pipeline) point_shadow_far_plane: f32,
    /// Матрицы вида для шести граней карты теней точечного источника света
    pub(in crate::opengl::pipeline) point_shadow_matrices: [Mat4; 6],
}
impl FramePacket {
    /// Собрать снимок кадра: матрицы камеры, освещение и объекты сцены.
    ///
    /// Узлы без материала получают `default_material`. Для зеркал плоскость отражения
    /// вычисляется из модельной матрицы (локальная плоскость [`LOCAL_PLANE`], приведённая
    /// в мировые координаты и нормализованная); если преобразование вырождено, объект
    /// считается обычным.
    pub(in crate::opengl::pipeline) fn extract(
        scene: &Scene,
        camera_node_id: NodeId,
        ambient_color: Vec3,
        default_material: &Material,
        skybox_cubemap_id: Option<CubemapId>,
        skybox_tint: Option<Vec3>,
        skybox_intensity: Option<f32>,
    ) -> SimpleResult<Self> {
        let view = scene.get_camera_view_matrix(camera_node_id)?;
        let projection = scene.get_camera_projection_matrix(camera_node_id)?;
        let view_projection = projection * view;
        let camera_inv = view.inverse();
        let camera_world_pos = view.inverse().transform_point3(Vec3::ZERO);
        let camera_forward = camera_inv.z_axis.truncate().normalize_or_zero();
        let lights = GpuLight::collect_from_scene(scene);

        // Собираем и сортируем видимые меши по материалу и геометрии
        let mut raw_queue: Vec<(Option<MaterialId>, MeshId, Mat4)> = scene
            .iter()
            .filter_map(|(_, node)| match node.get_content() {
                SceneNodeContent::Mesh(mesh_id, mat_id) => {
                    Some((mat_id, mesh_id, node.get_world_matrix()))
                }
                _ => None,
            })
            .collect();
        raw_queue.sort_by_key(|(mat_id, mesh_id, _)| (*mat_id, *mesh_id));

        // Формируем независимые от ссылок на сцену снимки объектов кадра: отдельно для обычных объектов и для зеркал
        let mut regular_items: Vec<RenderItemSnapshot> = Vec::with_capacity(raw_queue.len());
        let mut mirror_items: Vec<RenderItemSnapshot> = Vec::with_capacity(raw_queue.len());
        for (mat_id, mesh_id, model) in raw_queue {
            let material = mat_id
                .and_then(|id| scene.get_material(id))
                .unwrap_or(default_material);
            let normal_matrix = Mat3::from_mat4(model).inverse().transpose();

            let (mirror, world_plane) = if material.mirror {
                let mut world_plane = model.inverse().transpose() * LOCAL_PLANE;
                let normal_length = world_plane.truncate().length();
                if normal_length.is_finite() && normal_length > f32::EPSILON {
                    world_plane /= normal_length;
                    (true, world_plane)
                } else {
                    (false, Vec4::ZERO)
                }
            } else {
                (false, Vec4::ZERO)
            };
            let snapshot = RenderItemSnapshot {
                mesh_id,
                texture_id: material.diffuse_texture,
                normal_map_id: material.normal_map,
                normal_scale: material.normal_scale,
                metallic_roughness_map_id: material.metallic_roughness_map,
                metallic_factor: material.metallic_factor,
                roughness_factor: material.roughness_factor,
                emissive_map_id: material.emissive_map,
                specular_color_map_id: material.specular_color_map,
                has_specular_color_map: material.has_specular_color_map,
                emissive_color: material.emissive_color,
                specular_map_alpha: material.specular_map_alpha,
                specular_color_factor: material.specular_color_factor,
                ambient_strength: material.ambient_strength,
                displacement_map_id: material.displacement_map,
                displacement_scale: material.displacement_scale,
                specular_map_id: material.specular_map,
                ambient_map_id: material.ambient_map,
                cubemap_id: material.cubemap,
                reflection_strength: material.reflection_strength,
                reflection_tint: material.reflection_tint,
                specular_color: material.specular_color,
                specular_strength: material.specular_strength,
                shininess: material.shininess,
                model,
                normal_matrix,
                base_color: material.base_color,
                mirror,
                world_plane,
                mirror_multiplier: material.mirror_multiplier,
                opacity: material.opacity,
            };
            if snapshot.mirror {
                mirror_items.push(snapshot);
            } else {
                regular_items.push(snapshot);
            }
        }

        let (shadow_light_index, light_space_matrix) = lights
            .iter()
            .enumerate()
            .find_map(|(idx, light)| {
                if !light.is_directional() {
                    return None;
                }
                let dir = light.direction.normalize_or_zero();
                if dir.length_squared() <= f32::EPSILON {
                    return None;
                }

                let focus = camera_world_pos + camera_forward * 6.0;
                let light_pos = focus - dir * 25.0;
                let light_view =
                    glam::camera::lh::view::look_at_mat4(light_pos, focus, light_up_direction(dir));
                // Матрица glam::camera::lh::proj::orthographic выдаёт глубину в [0, 1],
                // тогда как OpenGL-клиппинг ожидает [-1, 1]. Используем OpenGL-вариант,
                // чтобы depth map и перевод координат в calc_shadow согласовывались.
                let light_proj = glam::camera::lh::proj::opengl::orthographic(
                    -15.0, 15.0, -15.0, 15.0, 0.1, 60.0,
                );

                Some((i32::try_from(idx).ok()?, light_proj * light_view))
            })
            .map_or((None, Mat4::IDENTITY), |(idx, matrix)| (Some(idx), matrix));

        // Тень строится только для первого прожектора кадра
        let (spot_shadow_light_index, spot_matrix) = lights
            .iter()
            .enumerate()
            .find_map(|(idx, light)| {
                if !light.is_spot() {
                    return None;
                }
                let matrix = spot_light_space_matrix(
                    light.position,
                    light.direction,
                    light.range,
                    light.outer_cos,
                )?;
                Some((i32::try_from(idx).ok()?, matrix))
            })
            .map_or((None, Mat4::IDENTITY), |(idx, matrix)| (Some(idx), matrix));

        let (
            point_shadow_light_index,
            point_shadow_pos,
            point_shadow_far_plane,
            point_shadow_matrices,
        ) = lights
            .iter()
            .enumerate()
            .find_map(|(idx, light)| {
                if light.light_type != 1 || light.range <= 0.1 {
                    return None;
                }
                let proj = glam::camera::lh::proj::opengl::perspective(
                    std::f32::consts::FRAC_PI_2,
                    1.0,
                    0.1,
                    light.range,
                );
                let p = light.position;
                let matrices = [
                    proj * glam::camera::lh::view::look_at_mat4(p, p + Vec3::X, -Vec3::Y), // +X
                    proj * glam::camera::lh::view::look_at_mat4(p, p - Vec3::X, -Vec3::Y), // -X
                    proj * glam::camera::lh::view::look_at_mat4(p, p + Vec3::Y, Vec3::Z),  // +Y
                    proj * glam::camera::lh::view::look_at_mat4(p, p - Vec3::Y, -Vec3::Z), // -Y
                    proj * glam::camera::lh::view::look_at_mat4(p, p + Vec3::Z, -Vec3::Y), // +Z
                    proj * glam::camera::lh::view::look_at_mat4(p, p - Vec3::Z, -Vec3::Y), // -Z
                ];
                Some((i32::try_from(idx).ok(), p, light.range, matrices))
            })
            .unwrap_or((None, Vec3::ZERO, 1.0, [Mat4::IDENTITY; 6]));

        Ok(Self {
            view,
            projection,
            view_projection,
            camera_world_pos,
            ambient_color,
            lights,
            regular_items,
            mirror_items,
            shadow_light_index,
            light_space_matrix,
            skybox_cubemap_id,
            skybox_tint,
            skybox_intensity,
            spot_shadow_light_index,
            spot_light_space_matrix: spot_matrix,
            point_shadow_light_index,
            point_shadow_pos,
            point_shadow_far_plane,
            point_shadow_matrices,
        })
    }
}
