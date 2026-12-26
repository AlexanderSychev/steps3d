//! Проход отрисовки: данные кадра, стадии и базовый интерфейс прохода
//!
//! Проход — единица отрисовки, которая владеет своими GPU-ресурсами (шейдерные
//! программы, буферы кадра) и выполняет работу в одной из стадий [`PassStage`].
//! Конвейер ([`super::RenderPipeline`]) отвечает за порядок проходов и за
//! подготовку главного буфера кадра на границах стадий.

use super::super::buffer_object::OpenGlMesh;
use super::super::capability::Capability;
use super::super::context::OpenGlContext;
use super::super::faces::CullFaceMode;
use super::super::faces::FrontFaceDirection;
use super::super::frame_buffer::{FrameBuffer, FrameBufferType};
use super::super::handles::ShaderProgramId;
use super::super::queue::RenderQueueCommandProducer;
use super::super::scene_cache::OpenGlSceneCacheReadGuard;
use super::super::shader::{GpuLight, ProgramBindGuard, ShaderProgram};
use super::super::stencil_and_depth::{CompareOperation, DepthState};
use super::super::texture::{MipmappedTextureTarget, TextureBindingGuard, TextureUnit};
use crate::graphics::{
    CubemapId, Material, MaterialId, Mesh, MeshId, NodeId, Scene, SceneNodeContent, TextureId,
};
use crate::opengl::pipeline::utils::{
    LOCAL_PLANE, reflected_skybox_view_projection, reflection_matrix,
};
use glam::{Mat3, Mat4, Vec3, Vec4};
use palette::Srgba;
use simple_error::{SimpleResult, simple_error};
use std::num::NonZeroU32;
use std::sync::Arc;

/// Этапы рендеринга.
///
/// Стадии выполняются в порядке объявления. Проходы одной стадии сортируются
/// по [`RenderPass::priority`], затем — по порядку добавления.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PassStage {
    /// Подготовительные проходы в собственные FBO/текстуры:
    /// карты теней, отражения, depth/normal prepass.
    PrePass,
    /// Непрозрачная геометрия в главный буфер кадра.
    Opaque,
    /// Прозрачная геометрия в главный буфер (blend, сортировка).
    Transparent,
    /// Постобработка главного буфера (fullscreen-эффекты).
    PostProcess,
    /// Оверлей: UI, отладочная отрисовка, gizmos.
    Overlay,
}

impl PassStage {
    /// Пишет ли стадия в главный буфер кадра, а не только в собственные цели
    pub fn writes_to_main_buffer(self) -> bool {
        !matches!(self, Self::PrePass)
    }
}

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
    pub view: Mat4,
    /// Матрица проекции (view -> clip)
    pub projection: Mat4,
    /// Матрица "вид-проекция" (world -> clip), обычно `projection * view`
    pub view_projection: Mat4,
    /// Мировая позиция камеры
    pub camera_world_pos: Vec3,
    /// Цвет фонового (рассеянного) освещения
    pub ambient_color: Vec3,
    /// Источники освещения кадра
    pub lights: Vec<GpuLight>,
    /// Матрица перевода мировых координат в пространство источника света
    pub light_space_matrix: Mat4,
    /// Индекс `DirectionalLight` в массиве `lights`, для которого строится карта теней
    pub shadow_light_index: Option<i32>,
    /// Объекты сцены, не являющиеся зеркалами (основная геометрия)
    pub regular_items: Vec<RenderItemSnapshot>,
    /// Объекты-зеркала
    pub mirror_items: Vec<RenderItemSnapshot>,
    /// Кубическая текстура неба (если есть)
    pub skybox_cubemap_id: Option<CubemapId>,
}
impl FramePacket {
    /// Собрать снимок кадра: матрицы камеры, освещение и объекты сцены.
    ///
    /// Узлы без материала получают `default_material`. Для зеркал плоскость отражения
    /// вычисляется из модельной матрицы (локальная плоскость [`LOCAL_PLANE`], приведённая
    /// в мировые координаты и нормализованная); если преобразование вырождено, объект
    /// считается обычным.
    pub(super) fn extract(
        scene: &Scene,
        camera_node_id: NodeId,
        ambient_color: Vec3,
        default_material: &Material,
        skybox_cubemap_id: Option<CubemapId>,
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
                if light.light_type != 0 {
                    return None;
                }
                let dir = light.direction.normalize_or_zero();
                if dir.length_squared() <= f32::EPSILON {
                    return None;
                }

                let focus = camera_world_pos + camera_forward * 6.0;
                let light_pos = focus - dir * 25.0;
                // Выбираем безопасный вектор up, если свет направлен почти вертикально.
                let up = if dir.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y };
                let light_view = glam::camera::lh::view::look_at_mat4(light_pos, focus, up);
                // Матрица glam::camera::lh::proj::orthographic выдаёт глубину в [0, 1],
                // тогда как OpenGL-клиппинг ожидает [-1, 1]. Используем OpenGL-вариант,
                // чтобы depth map и перевод координат в calc_shadow согласовывались.
                let light_proj = glam::camera::lh::proj::opengl::orthographic(
                    -15.0, 15.0, -15.0, 15.0, 0.1, 60.0,
                );

                Some((i32::try_from(idx).ok()?, light_proj * light_view))
            })
            .map_or((None, Mat4::IDENTITY), |(idx, matrix)| (Some(idx), matrix));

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
        })
    }
}

/// Контекст выполнения одного прохода рендеринга.
///
/// Конвейер создаёт новый контекст на каждый проход, поэтому проход может менять
/// привязки и состояние OpenGL через [`PassContext::opengl`], не заботясь о том,
/// что увидит следующий проход внутри той же стадии.
///
/// Контекст живёт только на время [`RenderPass::execute`]: сохранять в нём ссылки
/// или публиковать через него команды render-очереди нельзя.
pub struct PassContext<'a, 'native> {
    /// Контекст OpenGL (активен во время выполнения прохода)
    pub opengl: &'a mut OpenGlContext<'native>,
    /// Кэш GPU-ресурсов сцены, уже синхронизированный с текущим кадром
    pub cache: &'a OpenGlSceneCacheReadGuard<'a>,
    /// Данные текущего кадра
    pub frame: &'a FramePacket,
}

/// Базовый интерфейс прохода рендеринга.
///
/// Проход владеет своими GPU-ресурсами.
///
/// Все методы трейта вызываются в render-потоке (в потоке с активным
/// контекстом OpenGL) командами очереди и не должны ждать её результатов: ожидание
/// внутри render-потока остановит саму очередь.
pub trait RenderPass: Send + Sync {
    /// Имя прохода (удобно для логов и отладки)
    fn name(&self) -> &'static str;

    /// Стадия конвейера, в которой выполняется проход.
    ///
    /// Стадии выполняются в порядке объявления [`PassStage`], а стадии после
    /// `PrePass` дополнительно получают подготовленный главный буфер кадра.
    fn stage(&self) -> PassStage;

    /// Порядок внутри стадии: меньшее значение выполняется раньше.
    ///
    /// Проходы с одинаковым приоритетом выполняются в порядке добавления.
    fn priority(&self) -> i32 {
        0
    }

    /// Выполнить проход в активном контексте OpenGL.
    ///
    /// Проход обязан согласовать свои требования к состоянию OpenGL и целевому буферу
    /// с [`RenderPass::stage`]: конвейер готовит главный буфер только при входе в стадию,
    /// а собственную цель (FBO) проход привязывает сам.
    fn execute(&mut self, context: &mut PassContext) -> SimpleResult<()>;

    /// Пересчитать внутренние ресурсы (например, FBO) при изменении размера окна.
    ///
    /// Вызывается в render-потоке до отрисовки следующих кадров.
    fn on_resize(
        &mut self,
        _context: &mut OpenGlContext,
        _width: u32,
        _height: u32,
    ) -> SimpleResult<()> {
        Ok(())
    }
}

/// Загрузить общие для пакета uniform-ы, не зависящие от конкретного меша.
///
/// Значения uniform-переменных хранятся в объекте шейдерной программы и сохраняются
/// между привязками, поэтому их достаточно загрузить один раз на проход.
fn upload_mesh_batch_uniforms(
    shader_guard: &mut ProgramBindGuard,
    frame: &FramePacket,
    clip_plane: Option<Vec4>,
) -> SimpleResult<()> {
    let diffuse_texture_unit =
        TextureUnit::from_index(0).ok_or_else(|| simple_error!("Texture unit 0 is unavailable"))?;
    let normal_unit =
        TextureUnit::from_index(1).ok_or_else(|| simple_error!("Texture unit 1 is unavailable"))?;
    let specular_unit =
        TextureUnit::from_index(2).ok_or_else(|| simple_error!("Texture unit 2 is unavailable"))?;
    let ambient_unit =
        TextureUnit::from_index(3).ok_or_else(|| simple_error!("Texture unit 3 is unavailable"))?;
    let displacement_unit =
        TextureUnit::from_index(4).ok_or_else(|| simple_error!("Texture unit 4 is unavailable"))?;
    let metallic_roughness_unit =
        TextureUnit::from_index(5).ok_or_else(|| simple_error!("Texture unit 5 is unavailable"))?;
    let emissive_unit =
        TextureUnit::from_index(6).ok_or_else(|| simple_error!("Texture unit 6 is unavailable"))?;
    let specular_color_unit =
        TextureUnit::from_index(7).ok_or_else(|| simple_error!("Texture unit 7 is unavailable"))?;
    let shadow_unit =
        TextureUnit::from_index(9).ok_or_else(|| simple_error!("Texture unit 9 is unavailable"))?;

    shader_guard.set_uniform("ambient_color", &frame.ambient_color)?;
    GpuLight::upload_all(&frame.lights, shader_guard)?;
    shader_guard.set_uniform("diffuse_texture", &diffuse_texture_unit)?;
    shader_guard.set_uniform("normal_map", &normal_unit)?;
    shader_guard.set_uniform("specular_map", &specular_unit)?;
    shader_guard.set_uniform("ambient_map", &ambient_unit)?;
    shader_guard.set_uniform("displacement_map", &displacement_unit)?;
    shader_guard.set_uniform("metallic_roughness_map", &metallic_roughness_unit)?;
    shader_guard.set_uniform("emissive_map", &emissive_unit)?;
    shader_guard.set_uniform("specular_color_map", &specular_color_unit)?;
    shader_guard.set_uniform("use_clip_plane", &clip_plane.is_some())?;
    shader_guard.set_uniform("camera_position", &frame.camera_world_pos)?;
    shader_guard.set_uniform("light_space_matrix", &frame.light_space_matrix)?;
    shader_guard.set_uniform("shadow_map", &shadow_unit)?;
    shader_guard.set_uniform("has_shadow_map", &frame.shadow_light_index.is_some())?;
    shader_guard.set_uniform(
        "shadow_light_index",
        &frame.shadow_light_index.unwrap_or(-1),
    )?;

    if let Some(plane) = clip_plane {
        shader_guard.set_uniform("clip_plane", &plane)?;
    }

    Ok(())
}

/// Отрисовать меши пакета с уже привязанным и настроенным шейдером
fn draw_mesh_items(
    shader_guard: &mut ProgramBindGuard,
    shadow_frame_buffer: &FrameBuffer,
    cache: &OpenGlSceneCacheReadGuard,
    items: &[RenderItemSnapshot],
    view_projection: Mat4,
) -> SimpleResult<()> {
    let diffuse_unit =
        TextureUnit::from_index(0).ok_or_else(|| simple_error!("Texture unit 0 is unavailable"))?;
    let normal_unit =
        TextureUnit::from_index(1).ok_or_else(|| simple_error!("Texture unit 1 is unavailable"))?;
    let specular_unit =
        TextureUnit::from_index(2).ok_or_else(|| simple_error!("Texture unit 2 is unavailable"))?;
    let ambient_unit =
        TextureUnit::from_index(3).ok_or_else(|| simple_error!("Texture unit 3 is unavailable"))?;
    let displacement_unit =
        TextureUnit::from_index(4).ok_or_else(|| simple_error!("Texture unit 4 is unavailable"))?;
    let metallic_roughness_unit =
        TextureUnit::from_index(5).ok_or_else(|| simple_error!("Texture unit 5 is unavailable"))?;
    let emissive_unit =
        TextureUnit::from_index(6).ok_or_else(|| simple_error!("Texture unit 6 is unavailable"))?;
    let specular_color_unit =
        TextureUnit::from_index(7).ok_or_else(|| simple_error!("Texture unit 7 is unavailable"))?;
    let cubemap_unit =
        TextureUnit::from_index(8).ok_or_else(|| simple_error!("Texture unit 8 is unavailable"))?;
    let shadow_unit =
        TextureUnit::from_index(9).ok_or_else(|| simple_error!("Texture unit 9 is unavailable"))?;

    for item in items {
        let Some(gl_mesh) = cache.get_mesh(item.mesh_id) else {
            continue;
        };

        let mvp = view_projection * item.model;
        shader_guard.set_uniform("model", &item.model)?;
        shader_guard.set_uniform("model_view_projection", &mvp)?;
        shader_guard.set_uniform("normal_matrix", &item.normal_matrix)?;
        shader_guard.set_uniform("object_color", &item.base_color)?;
        shader_guard.set_uniform("normal_scale", &item.normal_scale)?;
        shader_guard.set_uniform("ambient_strength", &item.ambient_strength)?;
        shader_guard.set_uniform("metallic_factor", &item.metallic_factor)?;
        shader_guard.set_uniform("roughness_factor", &item.roughness_factor)?;
        shader_guard.set_uniform("specular_map_alpha", &item.specular_map_alpha)?;
        shader_guard.set_uniform("emissive_color", &item.emissive_color)?;
        shader_guard.set_uniform("specular_color_factor", &item.specular_color_factor)?;
        shader_guard.set_uniform("has_specular_color_map", &item.has_specular_color_map)?;
        shader_guard.set_uniform("has_displacement_map", &item.displacement_map_id.is_some())?;
        shader_guard.set_uniform("displacement_scale", &item.displacement_scale)?;

        let cubemap = cache.get_cubemap(item.cubemap_id);
        if cubemap.is_some() {
            shader_guard.set_uniform("cubemap", &cubemap_unit)?;
        }
        shader_guard.set_uniform("use_cubemap", &cubemap.is_some())?;
        shader_guard.set_uniform("reflection_strength", &item.reflection_strength)?;
        shader_guard.set_uniform("reflection_tint", &item.reflection_tint)?;
        shader_guard.set_uniform("specular_color", &item.specular_color)?;
        shader_guard.set_uniform("specular_strength", &item.specular_strength)?;
        shader_guard.set_uniform("shininess", &item.shininess)?;

        let diffuse_tex = cache.get_texture_or_fallback(item.texture_id);
        let normal_tex = cache.get_normal_or_fallback(item.normal_map_id);
        let specular_tex = cache.get_texture_or_fallback(item.specular_map_id);
        let ambient_tex = cache.get_texture_or_fallback(item.ambient_map_id);
        let displacement_tex = cache.get_texture_or_fallback(item.displacement_map_id);
        let metallic_roughness_tex = cache.get_texture_or_fallback(item.metallic_roughness_map_id);
        let emissive_tex = cache.get_texture_or_fallback(item.emissive_map_id);
        let specular_color_tex = cache.get_texture_or_fallback(item.specular_color_map_id);

        let mut bound_diffuse = diffuse_tex.bind(shader_guard.get_context_mut(), diffuse_unit)?;
        let mut bound_normal = normal_tex.bind(bound_diffuse.get_context_mut(), normal_unit)?;
        let mut bound_specular =
            specular_tex.bind(bound_normal.get_context_mut(), specular_unit)?;
        let mut bound_ambient = ambient_tex.bind(bound_specular.get_context_mut(), ambient_unit)?;
        let mut bound_displacement =
            displacement_tex.bind(bound_ambient.get_context_mut(), displacement_unit)?;
        let mut bound_metallic_roughness = metallic_roughness_tex.bind(
            bound_displacement.get_context_mut(),
            metallic_roughness_unit,
        )?;
        let mut bound_emissive =
            emissive_tex.bind(bound_metallic_roughness.get_context_mut(), emissive_unit)?;
        let mut bound_specular_color =
            specular_color_tex.bind(bound_emissive.get_context_mut(), specular_color_unit)?;
        let mut bound_shadow = shadow_frame_buffer
            .bind_texture(bound_specular_color.get_context_mut(), shadow_unit)?;

        if let Some(cubemap) = cubemap {
            let bound_cubemap = cubemap.bind(bound_shadow.get_context_mut(), cubemap_unit)?;
            gl_mesh.draw(bound_cubemap.get_context(), None)?;
        } else {
            gl_mesh.draw(bound_shadow.get_context(), None)?;
        }
    }

    Ok(())
}

/// Погрешность сравнения плоскостей отражения
const MIRROR_PLANE_EPSILON: f32 = 1e-4;

/// Проверить, что две плоскости практически совпадают
fn planes_are_close(a: Vec4, b: Vec4) -> bool {
    (a - b).abs().max_element() <= MIRROR_PLANE_EPSILON
}

/// Сгруппировать зеркала по плоскости отражения.
///
/// Возвращает плоскости и индексы зеркал кадра, которые их используют.
fn group_mirrors_by_plane<I>(planes: I) -> Vec<(Vec4, Vec<usize>)>
where
    I: IntoIterator<Item = Vec4>,
{
    let mut groups: Vec<(Vec4, Vec<usize>)> = Vec::new();

    for (index, plane) in planes.into_iter().enumerate() {
        match groups
            .iter_mut()
            .find(|(group_plane, _)| planes_are_close(*group_plane, plane))
        {
            Some((_, indices)) => indices.push(index),
            None => groups.push((plane, vec![index])),
        }
    }

    groups
}

/// Направить плоскость отсечения в сторону камеры
fn orient_clip_plane(plane: Vec4, camera_world_pos: Vec3) -> Vec4 {
    if plane.truncate().dot(camera_world_pos) + plane.w < 0.0 {
        -plane
    } else {
        plane
    }
}

/// Отрисовка набора мешей с общим шейдером
fn draw_mesh_batch(
    ctx: &mut PassContext,
    shader_id: ShaderProgramId,
    shadow_frame_buffer: &FrameBuffer,
    items: &[RenderItemSnapshot],
    view_projection: Mat4,
    clip_plane: Option<Vec4>,
) -> SimpleResult<()> {
    let mut shader_guard = ProgramBindGuard::try_new(ctx.opengl, shader_id)?;
    upload_mesh_batch_uniforms(&mut shader_guard, ctx.frame, clip_plane)?;

    let use_clip = clip_plane.is_some();

    // Включаем плоскость отсечения один раз на весь проход
    let prev_clip = shader_guard
        .get_context()
        .get_clip_distance_manager()
        .is_enabled(0);
    if use_clip {
        shader_guard
            .get_context_mut()
            .get_clip_distance_manager_mut()
            .enable(0)?;
    }

    let draw_result = draw_mesh_items(
        &mut shader_guard,
        shadow_frame_buffer,
        ctx.cache,
        items,
        view_projection,
    );

    if use_clip {
        shader_guard
            .get_context_mut()
            .get_clip_distance_manager_mut()
            .set_enabled(0, prev_clip)?;
    }

    draw_result
}

fn draw_skybox(
    opengl: &mut OpenGlContext,
    cache: &OpenGlSceneCacheReadGuard,
    skybox_shader_id: ShaderProgramId,
    cube_mesh: &OpenGlMesh,
    skybox_cubemap_id: Option<CubemapId>,
    view_projection_no_translation: Mat4,
) -> SimpleResult<()> {
    let Some(cubemap) = cache.get_cubemap(skybox_cubemap_id) else {
        return Ok(());
    };

    let unit =
        TextureUnit::from_index(0).ok_or_else(|| simple_error!("Texture unit 0 is unavailable"))?;

    let mut shader_guard = ProgramBindGuard::try_new(opengl, skybox_shader_id)?;
    shader_guard.set_uniform(
        "view_projection_no_translation",
        &view_projection_no_translation,
    )?;
    shader_guard.set_uniform("skybox", &unit)?;
    shader_guard.set_uniform("tint", &Vec3::ONE)?;
    shader_guard.set_uniform("intensity", &1.0_f32)?;

    let prev_depth_state = shader_guard
        .get_context()
        .get_depth_state_manager()
        .get_state();
    let prev_cull_mode = shader_guard.get_context().get_faces_manager().get_mode();

    {
        let opengl = shader_guard.get_context_mut();
        opengl.get_depth_state_manager_mut().set_state(
            DepthState::new()
                .with_compare(CompareOperation::LessEqual)
                .with_write(false),
        );
        opengl.get_faces_manager_mut().set_mode(CullFaceMode::Front);
    }

    let draw_result = {
        let bound_cubemap = cubemap.bind(shader_guard.get_context_mut(), unit)?;
        cube_mesh.draw(bound_cubemap.get_context(), None)
    };

    {
        let opengl = shader_guard.get_context_mut();
        opengl
            .get_depth_state_manager_mut()
            .set_state(prev_depth_state);
        opengl.get_faces_manager_mut().set_mode(prev_cull_mode);
    }

    draw_result
}

/// Проход отрисовки карты теней для направленного источника света
pub struct DirectionalShadowPass {
    /// Буфер кадра карты теней
    shadow_frame_buffer: Arc<FrameBuffer>,
    /// Шейдерная программа для отрисовки карты теней
    shadow_shader: Arc<ShaderProgram>,
}
impl DirectionalShadowPass {
    pub fn new(shadow_frame_buffer: Arc<FrameBuffer>, shadow_shader: Arc<ShaderProgram>) -> Self {
        Self {
            shadow_frame_buffer,
            shadow_shader,
        }
    }
}
impl RenderPass for DirectionalShadowPass {
    fn name(&self) -> &'static str {
        "DirectionalShadowPass"
    }

    fn stage(&self) -> PassStage {
        PassStage::PrePass
    }

    fn execute(&mut self, context: &mut PassContext) -> SimpleResult<()> {
        // Привязываем FBO карты теней и выставляем его фиксированный viewport
        self.shadow_frame_buffer
            .bind_without_restore(context.opengl)?;
        context.opengl.get_viewport_manager_mut().resize(
            self.shadow_frame_buffer.get_width(),
            self.shadow_frame_buffer.get_height(),
        )?;

        context
            .opengl
            .get_frame_buffer_cleaner()
            .clean(context.opengl, Some(&[FrameBufferType::DepthBuffer]))?;

        // Если в сцене нет DirectionalLight — карта глубин уже очищена (1.0 = без теней)
        if context.frame.shadow_light_index.is_none() {
            return Ok(());
        }

        let displacement_unit = TextureUnit::from_index(0)
            .ok_or_else(|| simple_error!("Texture unit 0 is unavailable"))?;

        let mut shader_guard =
            ProgramBindGuard::try_new(context.opengl, self.shadow_shader.get_id())?;
        shader_guard.set_uniform("light_space_matrix", &context.frame.light_space_matrix)?;
        shader_guard.set_uniform("displacement_map", &displacement_unit)?;

        // Смещаем глубину полигонов, чтобы уменьшить shadow acne, не отсекая
        // лицевые грани: тонкие и односторонние поверхности тоже должны отбрасывать тени.
        let previous_polygon_offset_enabled = shader_guard
            .get_context()
            .get_capability_manager()
            .is_capability_enabled(Capability::PolygonOffsetFill);
        let mut previous_polygon_offset = [0.0_f32; 2];
        unsafe {
            gl::GetFloatv(gl::POLYGON_OFFSET_FACTOR, &mut previous_polygon_offset[0]);
            gl::GetFloatv(gl::POLYGON_OFFSET_UNITS, &mut previous_polygon_offset[1]);
            gl::PolygonOffset(1.1, 4.0);
        }
        shader_guard
            .get_context_mut()
            .get_capability_manager_mut()
            .enable(Capability::PolygonOffsetFill);

        let draw_result = (|| -> SimpleResult<()> {
            for item in context
                .frame
                .regular_items
                .iter()
                .chain(context.frame.mirror_items.iter())
            {
                let Some(gl_mesh) = context.cache.get_mesh(item.mesh_id) else {
                    continue;
                };

                shader_guard.set_uniform("model", &item.model)?;
                shader_guard
                    .set_uniform("has_displacement_map", &item.displacement_map_id.is_some())?;
                shader_guard.set_uniform("displacement_scale", &item.displacement_scale)?;

                let disp_tex = context
                    .cache
                    .get_texture_or_fallback(item.displacement_map_id);
                let bound_disp =
                    disp_tex.bind(shader_guard.get_context_mut(), displacement_unit)?;
                gl_mesh.draw(bound_disp.get_context(), None)?;
            }
            Ok(())
        })();

        // Восстанавливаем глобальное состояние OpenGL, даже если отрисовка вернула ошибку.
        unsafe {
            gl::PolygonOffset(previous_polygon_offset[0], previous_polygon_offset[1]);
        }
        shader_guard
            .get_context_mut()
            .get_capability_manager_mut()
            .set_capability(
                Capability::PolygonOffsetFill,
                previous_polygon_offset_enabled,
            );

        draw_result
    }
}

/// Обычный проход отрисовки непрозрачной геометрии в главный буфер кадра
pub struct OpaqueGeometryPass {
    /// Шейдерная программа для отрисовки непрозрачной геометрии
    main_shader: Arc<ShaderProgram>,
    /// Буфер кадра карты теней, используемый для отсечения отражённой геометрии
    shadow_frame_buffer: Arc<FrameBuffer>,
}
impl OpaqueGeometryPass {
    /// Создаёт проход с заданной шейдерной программой
    pub fn new(main_shader: Arc<ShaderProgram>, shadow_frame_buffer: Arc<FrameBuffer>) -> Self {
        Self {
            main_shader,
            shadow_frame_buffer,
        }
    }
}
impl RenderPass for OpaqueGeometryPass {
    fn name(&self) -> &'static str {
        "OpaqueGeometryPass"
    }

    fn stage(&self) -> PassStage {
        PassStage::Opaque
    }

    fn execute(&mut self, context: &mut PassContext) -> SimpleResult<()> {
        draw_mesh_batch(
            context,
            self.main_shader.get_id(),
            &self.shadow_frame_buffer,
            &context.frame.regular_items,
            context.frame.view_projection,
            None,
        )
    }
}

/// Проход планарных отражений.
///
/// Работает в стадии [`PassStage::Opaque`], потому что рисует поверхности зеркал
/// в главный буфер кадра. Для каждой уникальной плоскости отражения проход сначала
/// рендерит отражённую сцену в собственный буфер кадра, а затем рисует поверхности
/// зеркал этой плоскости с полученной текстурой.
pub struct PlanarReflectionPass {
    /// Буфер кадра для зеркальных отражений (принадлежит самому проходу)
    mirror_frame_buffer: FrameBuffer,
    /// Шейдерная программа для отрисовки непрозрачной геометрии
    main_shader: Arc<ShaderProgram>,
    /// Идентификатор зеркальной шейдерной программы
    mirror_shader: Arc<ShaderProgram>,
    /// Буфер кадра карты теней, используемый для отсечения отражённой геометрии
    shadow_frame_buffer: Arc<FrameBuffer>,
    /// Шейдерная программа для отрисовки скайбокса
    skybox_shader: Arc<ShaderProgram>,
    /// Полигональная сетка скайбокса
    skybox_cube_mesh: OpenGlMesh,
}
impl PlanarReflectionPass {
    /// Создаёт проход планарного отражения с собственным буфером кадра
    pub async fn try_new(
        render_producer: RenderQueueCommandProducer,
        width: u32,
        height: u32,
        main_shader: Arc<ShaderProgram>,
        mirror_shader: Arc<ShaderProgram>,
        shadow_frame_buffer: Arc<FrameBuffer>,
        skybox_shader: Arc<ShaderProgram>,
    ) -> SimpleResult<Self> {
        let mirror_frame_buffer =
            FrameBuffer::try_new(render_producer.clone(), width, height, None).await?;
        let cube = Mesh::try_new_cube(None, None)?;
        let skybox_cube_mesh =
            OpenGlMesh::try_new_async(render_producer.clone(), &cube, None, None).await?;
        Ok(Self {
            mirror_frame_buffer,
            main_shader,
            mirror_shader,
            shadow_frame_buffer,
            skybox_shader,
            skybox_cube_mesh,
        })
    }
}
impl RenderPass for PlanarReflectionPass {
    fn name(&self) -> &'static str {
        "PlanarReflectionPass"
    }

    /// Проход пишет зеркало в главный буфер, поэтому относится к `Opaque`.
    /// Рендер отражённой сцены в собственный FBO выполняется внутри прохода;
    /// при необходимости его можно вынести в отдельный `PrePass`.
    fn stage(&self) -> PassStage {
        PassStage::Opaque
    }

    fn on_resize(
        &mut self,
        context: &mut OpenGlContext,
        width: u32,
        height: u32,
    ) -> SimpleResult<()> {
        self.mirror_frame_buffer.resize(context, width, height)
    }

    fn execute(&mut self, context: &mut PassContext) -> SimpleResult<()> {
        // Если в кадре нет зеркал — ничего не делаем
        if context.frame.mirror_items.is_empty() {
            return Ok(());
        }

        let unit = TextureUnit::from_index(0)
            .ok_or_else(|| simple_error!("Texture unit 0 is unavailable"))?;

        // Дескриптор FBO запрашиваем один раз на кадр, а не на каждое зеркало
        let mirror_fb_id = self.mirror_frame_buffer.get_id();
        let mirror_texture_id = context
            .opengl
            .get_handlers_registry()
            .get_frame_buffers_mapper()
            .get_native_descriptor(mirror_fb_id)
            .map(|descriptor| descriptor.get_texture_id())
            .ok_or_else(|| simple_error!("Frame buffer {} not found", mirror_fb_id))?;

        // Зеркала с общей плоскостью переиспользуют один рендер отражённой сцены
        let groups = group_mirrors_by_plane(
            context
                .frame
                .mirror_items
                .iter()
                .map(|mirror| mirror.world_plane),
        );

        // Общие uniform-ы основного шейдера загружаем один раз на проход:
        // их значения хранятся в объекте программы и сохраняются между привязками.
        // Плоскость отсечения будет перезаписана для каждой группы ниже.
        {
            let mut shader_guard =
                ProgramBindGuard::try_new(context.opengl, self.main_shader.get_id())?;
            upload_mesh_batch_uniforms(&mut shader_guard, context.frame, Some(Vec4::ZERO))?;
        }

        // Плоскость отсечения включаем на весь проход, а не на каждое зеркало
        let previous_clip_enabled = context.opengl.get_clip_distance_manager().is_enabled(0);
        context.opengl.get_clip_distance_manager_mut().enable(0)?;

        let draw_result = self.draw_reflections(context, &groups, unit, mirror_texture_id);

        // Гарантированно восстанавливаем состояние отсечения даже при ошибке
        context
            .opengl
            .get_clip_distance_manager_mut()
            .set_enabled(0, previous_clip_enabled)?;

        draw_result
    }
}
impl PlanarReflectionPass {
    /// Отрисовать отражения для каждой уникальной плоскости и поверхности зеркал с ними
    fn draw_reflections(
        &self,
        context: &mut PassContext,
        groups: &[(Vec4, Vec<usize>)],
        unit: TextureUnit,
        mirror_texture_id: NonZeroU32,
    ) -> SimpleResult<()> {
        for (plane, mirror_indices) in groups {
            let reflection = reflection_matrix(*plane);
            let reflection_view_projection = context.frame.view_projection * reflection;
            let clip_plane = orient_clip_plane(*plane, context.frame.camera_world_pos);

            // 1. Рендерим отражённую сцену в зеркальный FBO — один раз на плоскость
            //    (привязку главного буфера восстановит следующий шаг)
            self.mirror_frame_buffer
                .bind_without_restore(context.opengl)?;

            {
                let mut shader_guard =
                    ProgramBindGuard::try_new(context.opengl, self.main_shader.get_id())?;
                shader_guard.set_uniform("clip_plane", &clip_plane)?;

                let previous_direction = shader_guard
                    .get_context()
                    .get_faces_manager()
                    .get_direction();
                shader_guard
                    .get_context_mut()
                    .get_faces_manager_mut()
                    .set_direction(FrontFaceDirection::CounterClockwise);

                let reflection_result = (|| -> SimpleResult<()> {
                    let opengl = shader_guard.get_context_mut();
                    opengl.get_frame_buffer_cleaner().clean(
                        opengl,
                        Some(&[FrameBufferType::ColorBuffer, FrameBufferType::DepthBuffer]),
                    )?;

                    draw_mesh_items(
                        &mut shader_guard,
                        &self.shadow_frame_buffer,
                        context.cache,
                        &context.frame.regular_items,
                        reflection_view_projection,
                    )
                })();

                // Гарантированно восстанавливаем обход граней даже при ошибке
                shader_guard
                    .get_context_mut()
                    .get_faces_manager_mut()
                    .set_direction(previous_direction);

                reflection_result?;
            }

            // 2. Рисуем скайбокс отражённой сцены в зеркальном буфере
            {
                let reflection_vp_no_translation = reflected_skybox_view_projection(
                    context.frame.projection,
                    context.frame.view,
                    reflection,
                );

                // Отражение меняет порядок обхода граней, поэтому разворачиваем лицевые грани
                let prev_direction = context.opengl.get_faces_manager().get_direction();
                context
                    .opengl
                    .get_faces_manager_mut()
                    .set_direction(FrontFaceDirection::CounterClockwise);

                // Шейдер скайбокса не пишет gl_ClipDistance, поэтому отсечение по
                // плоскости зеркала на время отрисовки неба отключаем
                let prev_clip_enabled = context.opengl.get_clip_distance_manager().is_enabled(0);
                let skybox_result = (|| -> SimpleResult<()> {
                    context.opengl.get_clip_distance_manager_mut().disable(0)?;
                    draw_skybox(
                        context.opengl,
                        context.cache,
                        self.skybox_shader.get_id(),
                        &self.skybox_cube_mesh,
                        context.frame.skybox_cubemap_id,
                        reflection_vp_no_translation,
                    )
                })();

                // Гарантированно восстанавливаем состояние, даже если отрисовка вернула ошибку
                context
                    .opengl
                    .get_faces_manager_mut()
                    .set_direction(prev_direction);
                context
                    .opengl
                    .get_clip_distance_manager_mut()
                    .set_enabled(0, prev_clip_enabled)?;
                skybox_result?;
            }

            // 3. Рисуем сами зеркала с текстурой отражения в основной буфер
            FrameBuffer::bind_default(context.opengl)?;

            for mirror_index in mirror_indices {
                let mirror = &context.frame.mirror_items[*mirror_index];
                let Some(gl_mesh) = context.cache.get_mesh(mirror.mesh_id) else {
                    continue;
                };

                let mut shader_guard =
                    ProgramBindGuard::try_new(context.opengl, self.mirror_shader.get_id())?;
                shader_guard.set_uniform("model", &mirror.model)?;
                shader_guard.set_uniform("view_projection", &context.frame.view_projection)?;
                shader_guard
                    .set_uniform("reflection_view_projection", &reflection_view_projection)?;
                shader_guard.set_uniform("multiplier", &mirror.mirror_multiplier)?;
                shader_guard.set_uniform("opacity", &mirror.opacity)?;

                let bound_texture = TextureBindingGuard::try_new(
                    shader_guard.get_context_mut(),
                    MipmappedTextureTarget::Texture2d.into(),
                    mirror_texture_id,
                    unit,
                )?;
                gl_mesh.draw(bound_texture.get_context(), None)?;
            }
        }

        Ok(())
    }
}

/// Проход неба: рисует куб с cubemap-текстурой на дальнем плане.
pub struct SkyboxPass {
    cube_mesh: OpenGlMesh,
    skybox_shader: Arc<ShaderProgram>,
}

impl SkyboxPass {
    pub async fn try_new(
        render_producer: RenderQueueCommandProducer,
        skybox_shader: Arc<ShaderProgram>,
    ) -> SimpleResult<Self> {
        let cube = Mesh::try_new_cube(None, None)?;
        let cube_mesh = OpenGlMesh::try_new_async(render_producer, &cube, None, None).await?;
        Ok(Self {
            cube_mesh,
            skybox_shader,
        })
    }
}

impl RenderPass for SkyboxPass {
    fn name(&self) -> &'static str {
        "SkyboxPass"
    }

    fn stage(&self) -> PassStage {
        PassStage::Opaque
    }

    fn priority(&self) -> i32 {
        // Выполняется в конце стадии Opaque, после всей непрозрачной геометрии и зеркал
        1000
    }

    fn execute(&mut self, context: &mut PassContext) -> SimpleResult<()> {
        // Убираем перенос камеры, оставляя только вращение и проекцию
        let view_no_translation = Mat4::from_mat3(Mat3::from_mat4(context.frame.view));
        let vp_no_translation = context.frame.projection * view_no_translation;

        draw_skybox(
            context.opengl,
            context.cache,
            self.skybox_shader.get_id(),
            &self.cube_mesh,
            context.frame.skybox_cubemap_id,
            vp_no_translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrors_with_close_planes_share_a_group() {
        let groups = group_mirrors_by_plane(vec![
            Vec4::new(0.0, 0.0, 1.0, 0.0),
            Vec4::new(0.0, 0.0, 1.0, 1e-5),
            Vec4::new(0.0, 0.0, 1.0, 1.0),
        ]);

        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].1, vec![0, 1]);
        assert_eq!(groups[1].1, vec![2]);
    }

    #[test]
    fn distinct_planes_are_not_grouped() {
        let groups = group_mirrors_by_plane(vec![Vec4::X, Vec4::Y, Vec4::Z]);

        assert_eq!(groups.len(), 3);
        assert_eq!(
            groups
                .iter()
                .map(|(_, indices)| indices.len())
                .sum::<usize>(),
            3
        );
    }

    #[test]
    fn clip_plane_is_oriented_towards_the_camera() {
        let plane = Vec4::new(0.0, 0.0, 1.0, 0.0);

        assert_eq!(orient_clip_plane(plane, Vec3::new(0.0, 0.0, 5.0)), plane);
        assert_eq!(orient_clip_plane(plane, Vec3::new(0.0, 0.0, -5.0)), -plane);
    }

    #[test]
    fn reflected_skybox_samples_mirrored_direction() {
        use glam::Quat;

        // Зеркало — горизонтальная плоскость y = 0
        let reflection = reflection_matrix(Vec4::new(0.0, 1.0, 0.0, 0.0));
        // Камера смещена и повёрнута: перенос не должен влиять на выбор направления
        let view = Mat4::from_scale_rotation_translation(
            Vec3::ONE,
            Quat::from_rotation_y(0.5),
            Vec3::new(1.0, 2.0, 3.0),
        );

        let reflected_vp = reflected_skybox_view_projection(Mat4::IDENTITY, view, reflection);

        // Направление взгляда в системе координат камеры, наклонённое к зеркалу
        let view_ray = Vec3::new(0.2, -0.3, 1.0);
        // Обычный скайбокс выбрал бы направление, получаемое обратным поворотом камеры
        let normal_direction = Mat3::from_mat4(view).inverse() * view_ray;
        // Отражённый скайбокс того же пикселя должен выбрать зеркальное направление
        let expected = Vec3::new(normal_direction.x, -normal_direction.y, normal_direction.z);
        let sampled = Mat3::from_mat4(reflected_vp).inverse() * view_ray;

        assert!((sampled - expected).abs().max_element() < 1e-4);
    }
}
