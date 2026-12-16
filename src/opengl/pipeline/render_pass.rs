//! Проход отрисовки: состояние и команды для одного этапа рендеринга

use glam::{Mat3, Mat4, Vec3, Vec4};
use crate::graphics::{Material, MaterialId, MeshId, NodeId, Scene, SceneNodeContent, TextureId};
use crate::opengl::pipeline::utils::{reflection_matrix, LOCAL_PLANE};
use palette::Srgba;
use super::super::scene_cache::OpenGlSceneCache;
use super::super::context::OpenGlContext;
use super::super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::super::handles::ShaderProgramId;
use simple_error::{SimpleResult, simple_error};
use std::sync::Arc;
use super::super::texture::{MipmappedTextureTarget, TextureBindingGuard, TextureUnit};
use super::super::shader::{GpuLight, ProgramBindGuard, ShaderProgram};
use super::super::frame_buffer::{FrameBuffer, FrameBufferTarget, FrameBufferType};
use super::super::binding::CommonBindingGuard;
use super::super::faces::FrontFaceDirection;

/// Снимок данных одной сетки для отрисовки в кадре
#[derive(Debug, Clone)]
pub struct RenderItemSnapshot {
    /// Дескриптор сетки
    pub mesh_id: MeshId,
    /// Дескриптор текстуры (если есть)
    pub texture_id: Option<TextureId>,
    /// Модельная матрица
    pub model: Mat4,
    /// Нормальная матрица (для преобразования нормалей)
    pub normal_matrix: Mat3,
    /// Цвет материала (базовый цвет)
    pub base_color: Srgba<u8>,
    /// Флаг зеркального отражения
    pub mirror: bool,
    /// Плоскость отражения
    pub world_plane: Vec4,
    /// Множитель цветовых координат для отражения
    pub mirror_multiplier: f32,
    /// Прозрачность поверхности
    pub opacity: f32,
}

/// Все данные одного кадра, собранные со сцена на CPU
#[derive(Debug, Clone)]
pub struct FramePacket {
    /// Матрица вида
    pub view: Mat4,
    /// Матрица проекции
    pub projection: Mat4,
    /// Матрица "вид-проекция"
    pub view_projection: Mat4,
    /// Мировая позиция камеры
    pub camera_world_pos: Vec3,
    /// Цвет фонового освещения
    pub ambient_color: Vec3,
    /// Источники освещения
    pub lights: Vec<GpuLight>,
    /// Объекты сцены, не являющиеся зеркалами
    pub regular_items: Vec<RenderItemSnapshot>,
    /// Объекты-зеркала
    pub mirror_items: Vec<RenderItemSnapshot>,
}
impl FramePacket {
    /// Извлекает данные кадра из сцены для последующей отрисовки
    pub (in super) fn extract(
        scene: &Scene,
        camera_node_id: NodeId,
        ambient_color: Vec3,
        default_material: &Material,
    ) -> SimpleResult<Self> {
        let view = scene.get_camera_view_matrix(camera_node_id)?;
        let projection = scene.get_camera_projection_matrix(camera_node_id)?;
        let view_projection = projection * view;
        let camera_world_pos = view.inverse().transform_point3(Vec3::ZERO);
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

        Ok(Self {
            view,
            projection,
            view_projection,
            camera_world_pos,
            ambient_color,
            lights,
            regular_items,
            mirror_items,
        })
    }
}

/// Контекст выполнения одного прохода рендеринга
pub struct PassContext<'a, 'native> {
    /// Контекст OpenGL
    pub opengl: &'a mut OpenGlContext<'native>,
    /// Кэш сцены
    pub cache: &'a OpenGlSceneCache,
    /// Данные кадра
    pub frame: &'a FramePacket,
}

/// Базовый интерфейс любого прохода рендеринга
pub trait RenderPass: Send + Sync {
    /// Имя прохода (удобно для логов и отладки)
    fn name(&self) -> &'static str;

    /// Выполнить проход в активном контексте OpenGL
    fn execute(&self, context: &mut PassContext) -> SimpleResult<()>;

    /// Пересчитать внутренние ресурсы (например, FBO) при изменении размера окна
    fn on_resize(
        &mut self,
        _context: &mut OpenGlContext,
        _width: u32,
        _height: u32,
    ) -> SimpleResult<()> {
        Ok(())
    }

    /// Инициализация ресурсов прохода (по умолчанию — готово)
    fn init_status(&self) -> GpuInitStatus {
        GpuInitStatus::Ready
    }

    /// Инициализация ресурсов прохода (по умолчанию — нет задачи инициализации)
    fn init_handle(&self) -> Option<RenderTaskHandle<SimpleResult<()>>> {
        None
    }
}

/// Отрисовка набора мешей с общим шейдером
fn draw_mesh_batch(
    ctx: &mut PassContext,
    shader_id: ShaderProgramId,
    items: &[RenderItemSnapshot],
    view_projection: Mat4,
    clip_plane: Option<Vec4>,
) -> SimpleResult<()> {
    let unit =
        TextureUnit::from_index(0).ok_or_else(|| simple_error!("Texture unit 0 is unavailable"))?;

    let mut shader_guard = ProgramBindGuard::try_new(ctx.opengl, shader_id)?;
    shader_guard.set_uniform("ambient_color", &ctx.frame.ambient_color)?;
    GpuLight::upload_all(&ctx.frame.lights, &mut shader_guard)?;
    shader_guard.set_uniform("diffuse_texture", &unit)?;

    let use_clip = clip_plane.is_some();
    if let Some(plane) = clip_plane {
        shader_guard.set_uniform("clip_plane", &plane)?;
    }
    shader_guard.set_uniform("use_clip_plane", &use_clip)?;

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

    let draw_result = (|| -> SimpleResult<()> {
        for item in items {
            let Some(gl_mesh) = ctx.cache.get_mesh(item.mesh_id) else {
                continue;
            };

            let mvp = view_projection * item.model;
            shader_guard.set_uniform("model", &item.model)?;
            shader_guard.set_uniform("model_view_projection", &mvp)?;
            shader_guard.set_uniform("normal_matrix", &item.normal_matrix)?;
            shader_guard.set_uniform("object_color", &item.base_color)?;

            let texture = ctx.cache.get_texture_or_fallback(item.texture_id);
            let bound_texture = texture.bind(shader_guard.get_context_mut(), unit)?;
            gl_mesh.draw(bound_texture.get_context(), None)?;
        }
        Ok(())
    })();

    if use_clip {
        shader_guard
            .get_context_mut()
            .get_clip_distance_manager_mut()
            .set_enabled(0, prev_clip)?;
    }

    draw_result
}

/// Обычный проход отрисовки непрозрачной геометрии
pub struct OpaqueGeometryPass {
    /// Шейдерная программа для отрисовки непрозрачной геометрии
    main_shader: Arc<ShaderProgram>,
}
impl OpaqueGeometryPass {
    /// Создаёт проход с заданной шейдерной программой
    pub fn new(main_shader: Arc<ShaderProgram>) -> Self {
        Self { main_shader }
    }
}
impl RenderPass for OpaqueGeometryPass {
    fn name(&self) -> &'static str {
        "OpaqueGeometryPass"
    }

    fn execute(&self, context: &mut PassContext) -> SimpleResult<()> {
        draw_mesh_batch(
            context,
            self.main_shader.get_id(),
            &context.frame.regular_items,
            context.frame.view_projection,
            None,
        )
    }
}

pub struct PlanarReflectionPass {
    /// Буфер кадра для зеркальных отражений (принадлежит самому проходу)
    mirror_frame_buffer: FrameBuffer,
    /// Шейдерная программа для отрисовки непрозрачной геометрии
    main_shader: Arc<ShaderProgram>,
    /// Идентификатор зеркальной шейдерной программы
    mirror_shader: Arc<ShaderProgram>,
}
impl PlanarReflectionPass {
    /// Создаёт проход планарного отражения с собственным буфером кадра
    pub fn try_new(
        render_producer: RenderQueueCommandProducer,
        width: u32,
        height: u32,
        main_shader: Arc<ShaderProgram>,
        mirror_shader: Arc<ShaderProgram>,
    ) -> SimpleResult<Self> {
        let mirror_frame_buffer = FrameBuffer::try_new(render_producer, width, height, None)?;
        Ok(Self {
            mirror_frame_buffer,
            main_shader,
            mirror_shader,
        })
    }
}
impl RenderPass for PlanarReflectionPass {
    fn name(&self) -> &'static str {
        "PlanarReflectionPass"
    }

    fn init_status(&self) -> GpuInitStatus {
        self.mirror_frame_buffer.get_init_status()
    }

    fn init_handle(&self) -> Option<RenderTaskHandle<SimpleResult<()>>> {
        Some(self.mirror_frame_buffer.get_init_handle())
    }

    fn on_resize(
        &mut self,
        context: &mut OpenGlContext,
        width: u32,
        height: u32,
    ) -> SimpleResult<()> {
        self.mirror_frame_buffer.resize(context, width, height)
    }

    fn execute(&self, context: &mut PassContext) -> SimpleResult<()> {
        // Если в кадре нет зеркал — ничего не делаем
        if context.frame.mirror_items.is_empty() {
            return Ok(());
        }

        let unit = TextureUnit::from_index(0)
            .ok_or_else(|| simple_error!("Texture unit 0 is unavailable"))?;

        let mirror_fb_id = self.mirror_frame_buffer.get_id();
        let mirror_fb_opengl_id = context
            .opengl
            .get_handlers_registry()
            .get_frame_buffers_mapper()
            .get_native_descriptor(mirror_fb_id)
            .map(|descriptor| descriptor.get_frame_buffer_id())
            .ok_or_else(|| simple_error!("Frame buffer {} not found", mirror_fb_id))?;

        for mirror in &context.frame.mirror_items {
            let Some(gl_mesh) = context.cache.get_mesh(mirror.mesh_id) else {
                continue;
            };

            let reflection = reflection_matrix(mirror.world_plane);
            let reflection_view_projection = context.frame.view_projection * reflection;

            // Плоскость отсечения (направляем в сторону камеры, используя уже вычисленную camera_world_pos)
            let mut clip_plane = mirror.world_plane;
            if clip_plane.truncate().dot(context.frame.camera_world_pos) + clip_plane.w < 0.0 {
                clip_plane = -clip_plane;
            }

            // 1. Рендерим отражённую сцену в зеркальный FBO
            {
                let mut fb_binding: CommonBindingGuard<FrameBuffer> = CommonBindingGuard::try_new(
                    context.opengl,
                    mirror_fb_opengl_id.get(),
                    Some(FrameBufferTarget::DrawFramebuffer),
                )?;

                let previous_direction =
                    fb_binding.get_context().get_faces_manager().get_direction();

                fb_binding
                    .get_context_mut()
                    .get_faces_manager_mut()
                    .set_direction(FrontFaceDirection::CounterClockwise);

                let draw_reflection_result = (|| -> SimpleResult<()> {
                    let bound_opengl = fb_binding.get_context_mut();

                    bound_opengl.get_frame_buffer_cleaner().clean(
                        bound_opengl,
                        Some(&[FrameBufferType::ColorBuffer, FrameBufferType::DepthBuffer]),
                    )?;

                    // Создаём временный PassContext с активной привязкой FBO (избегаем конфликта заимствований)
                    let mut reflection_pass_ctx = PassContext {
                        opengl: bound_opengl,
                        cache: context.cache,
                        frame: context.frame,
                    };

                    draw_mesh_batch(
                        &mut reflection_pass_ctx,
                        self.main_shader.get_id(),
                        &context.frame.regular_items,
                        reflection_view_projection,
                        Some(clip_plane),
                    )
                })();

                // Гарантированно восстанавливаем обход граней даже при ошибке
                fb_binding
                    .get_context_mut()
                    .get_faces_manager_mut()
                    .set_direction(previous_direction);

                draw_reflection_result?;
            } // Здесь fb_binding отвязывается автоматически

            // 2. Рисуем само зеркало с текстурой отражения в основной буфер
            let texture_id = context
                .opengl
                .get_handlers_registry()
                .get_frame_buffers_mapper()
                .get_native_descriptor(mirror_fb_id)
                .map(|descriptor| descriptor.get_texture_id())
                .ok_or_else(|| simple_error!("Frame buffer {} not found", mirror_fb_id))?;

            let mut shader_guard =
                ProgramBindGuard::try_new(context.opengl, self.mirror_shader.get_id())?;
            shader_guard.set_uniform("model", &mirror.model)?;
            shader_guard.set_uniform("view_projection", &context.frame.view_projection)?;
            shader_guard.set_uniform("reflection_view_projection", &reflection_view_projection)?;
            shader_guard.set_uniform("multiplier", &mirror.mirror_multiplier)?;
            shader_guard.set_uniform("opacity", &mirror.opacity)?;

            let bound_texture = TextureBindingGuard::try_new(
                shader_guard.get_context_mut(),
                MipmappedTextureTarget::Texture2d.into(),
                texture_id,
                unit,
            )?;
            gl_mesh.draw(bound_texture.get_context(), None)?;
        }

        Ok(())
    }
}
