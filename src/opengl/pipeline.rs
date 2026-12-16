//! Конвейер отрисовки: набор шейдеров, привязка буферов и состояние OpenGL

use super::binding::CommonBindingGuard;
use super::capability::Capability;
use super::context::OpenGlContext;
use super::faces::{CullFaceMode, FrontFaceDirection};
use super::frame_buffer::{FrameBuffer, FrameBufferTarget, FrameBufferType};
use super::handles::ShaderProgramId;
use super::log::DebugLogSeverity;
use super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::scene_cache::OpenGlSceneCache;
use super::shader::{GpuLight, ProgramBindGuard, ShaderProgram};
use super::texture::{MipmappedTextureTarget, TextureBindingGuard, TextureUnit};
use crate::graphics::{Material, MaterialId, MeshId, NodeId, Scene, SceneNodeContent, TextureId};
use glam::{Mat3, Mat4, Vec3, Vec4};
use palette::{LinSrgba, Srgba};
use simple_error::{SimpleResult, simple_error};
use std::sync::{Arc, Mutex, RwLock};

const LOCAL_PLANE: Vec4 = Vec4::new(0.0, 0.0, 1.0, 0.0);

fn reflection_matrix(plane: Vec4) -> Mat4 {
    let Vec3 { x, y, z } = plane.truncate();
    let d = plane.w;

    Mat4::from_cols(
        Vec4::new(1.0 - 2.0 * x * x, -2.0 * x * y, -2.0 * x * z, 0.0),
        Vec4::new(-2.0 * x * y, 1.0 - 2.0 * y * y, -2.0 * y * z, 0.0),
        Vec4::new(-2.0 * x * z, -2.0 * y * z, 1.0 - 2.0 * z * z, 0.0),
        Vec4::new(-2.0 * d * x, -2.0 * d * y, -2.0 * d * z, 1.0),
    )
}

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
    pub fn extract(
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

/// Настройки рендеринга
#[derive(Debug, Clone, Copy)]
struct RenderSettings {
    /// Цвет фонового (рассеянного) освещения
    ambient_color: Vec3,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            ambient_color: Vec3::new(0.05, 0.05, 0.08),
        }
    }
}

/// Главный конвеер рендеринга
pub struct RenderPipeline {
    /// Состояние инициализации
    init_handle: RenderTaskHandle<SimpleResult<()>>,
    /// Отправитель команд в OpenGL
    render_producer: RenderQueueCommandProducer,
    /// Кэш сцены
    scene_cache: Arc<Mutex<OpenGlSceneCache>>,
    /// Потокобезопасные настройки рендера
    settings: RwLock<RenderSettings>,
    /// Материал по умолчанию (для узлов без назначенного материала)
    default_material: Material,
    /// Динамический список проходов рендеринга (оборачиваем в Arc<Mutex<...>>, чтобы передавать в RenderQueue)
    passes: Arc<Mutex<Vec<Box<dyn RenderPass>>>>,
}
impl RenderPipeline {
    /// Создать конвейер отрисовки
    pub fn try_new(
        render_producer: RenderQueueCommandProducer,
        width: u32,
        height: u32,
        background_color: LinSrgba<f32>,
    ) -> SimpleResult<Self> {
        // 1. Ставим в очередь начальную конфигурацию состояний OpenGL
        let init_handle =
            render_producer.publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
                // Настраиваем логи
                let debug_logger_attached = context.attach_debug_logger(
                    |source, message_type, id, severity, message| {
                        use log::{debug, info, trace, warn};
                        let text = format!(
                            "[OPENGL][#{}][SOURCE: {:?}][TYPE: {:?}]: {}",
                            id, source, message_type, message
                        );
                        match severity {
                            DebugLogSeverity::DebugSeverityHigh => warn!("{}", text),
                            DebugLogSeverity::DebugSeverityMedium => info!("{}", text),
                            DebugLogSeverity::DebugSeverityLow => debug!("{}", text),
                            DebugLogSeverity::DebugSeverityNotification => trace!("{}", text),
                        }
                    },
                )?;
                if !debug_logger_attached {
                    log::warn!("OpenGL debug output is not supported by this context");
                }

                {
                    let faces_manager = context.get_faces_manager_mut();
                    faces_manager.set_direction(FrontFaceDirection::Clockwise);
                    faces_manager.set_mode(CullFaceMode::Back);
                }

                {
                    let capability_manager = context.get_capability_manager_mut();
                    capability_manager.enable(Capability::DepthTest);
                    capability_manager.enable(Capability::CullFace);
                    capability_manager.enable(Capability::Multisample);
                }

                context
                    .get_color_frame_buffer_mut()
                    .set_clear_value(background_color);

                context
                    .get_frame_buffer_cleaner()
                    .clean(context, Some(&[FrameBufferType::ColorBuffer]))?;

                context.get_viewport_manager_mut().resize(width, height)?;
                context.get_errors_manager().check_errors()?;
                Ok(())
            });

        // 3. Создаём кэш ресурсов сцены
        let scene_cache = Arc::new(Mutex::new(OpenGlSceneCache::try_new(
            render_producer.clone(),
        )?));

        Ok(Self {
            init_handle,
            render_producer,
            scene_cache,
            settings: RwLock::new(RenderSettings::default()),
            default_material: Material::default(),
            passes: Arc::new(Mutex::new(Vec::new())),
        })
    }

    /// Добавить произвольный проход в конец конвейера
    pub fn add_pass(&self, pass: Box<dyn RenderPass>) -> SimpleResult<()> {
        let mut passes = self
            .passes
            .lock()
            .map_err(|_| simple_error!("Render passes lock poisoned"))?;
        passes.push(pass);
        Ok(())
    }

    /// Асинхронно дождаться готовности обязательных ресурсов конвейера.
    pub async fn wait_core_initialized(&self) -> SimpleResult<()> {
        self.init_handle.clone().await??;

        let pass_handles: Vec<RenderTaskHandle<SimpleResult<()>>> = {
            let passes = self
                .passes
                .lock()
                .map_err(|_| simple_error!("Render passes lock poisoned"))?;
            passes
                .iter()
                .filter_map(|pass| pass.init_handle())
                .collect()
        };

        for handle in pass_handles {
            handle.await??;
        }

        Ok(())
    }

    /// Синхронизировать сцену и вернуть хендл загрузки конкретной текстуры (если она в процессе)
    pub fn sync_texture(
        &self,
        scene: &Scene,
        texture_id: TextureId,
    ) -> SimpleResult<Option<RenderTaskHandle<SimpleResult<()>>>> {
        let mut cache = self
            .scene_cache
            .lock()
            .map_err(|_| simple_error!("Scene cache mutex poisoned"))?;
        cache.sync(scene)?;
        Ok(cache.get_texture_upload_handle(texture_id))
    }

    /// Синхронизировать сцену и вернуть хендлы загрузки указанных мешей и текстур
    pub fn sync_resources(
        &self,
        scene: &Scene,
        mesh_ids: &[MeshId],
        texture_ids: &[TextureId],
    ) -> SimpleResult<Vec<RenderTaskHandle<SimpleResult<()>>>> {
        let mut cache = self
            .scene_cache
            .lock()
            .map_err(|_| simple_error!("Scene cache mutex poisoned"))?;
        cache.sync(scene)?;
        Ok(cache.collect_upload_handles(mesh_ids, texture_ids))
    }

    /// Синхронизировать новые и удалённые меши/текстуры сцены с GPU
    pub fn sync_scene(&self, scene: &Scene) -> SimpleResult<()> {
        let mut cache = self
            .scene_cache
            .lock()
            .map_err(|_| simple_error!("Scene cache mutex poisoned"))?;
        cache.sync(scene)
    }

    /// Изменить размер общего буфера зеркальных отражений и области вывода.
    ///
    /// Обе операции выполняются одной командой очереди, чтобы кадры, поставленные
    /// после resize, использовали согласованные размеры FBO и viewport.
    pub fn resize(&self, width: u32, height: u32) -> RenderTaskHandle<SimpleResult<()>> {
        let passes = Arc::clone(&self.passes);

        self.render_producer
            .publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
                // Свёрнутое окно может сообщить нулевой размер; сохраняем прежние ресурсы
                // и viewport до получения следующих ненулевых размеров.
                if width == 0 || height == 0 {
                    return Ok(());
                }

                let mut passes = passes
                    .lock()
                    .map_err(|_| simple_error!("Render passes lock poisoned"))?;
                for pass in passes.iter_mut() {
                    pass.on_resize(context, width, height)?;
                }
                context.get_viewport_manager_mut().resize(width, height)
            })
    }

    /// Изменить цвет фонового (рассеянного) освещения из любого потока
    pub fn set_ambient_color(&self, color: Vec3) -> SimpleResult<()> {
        let mut settings = self
            .settings
            .write()
            .map_err(|_| simple_error!("Render settings lock poisoned"))?;
        settings.ambient_color = color;
        Ok(())
    }

    /// Получить текущий цвет фонового (рассеянного) освещения
    pub fn get_ambient_color(&self) -> SimpleResult<Vec3> {
        let settings = self
            .settings
            .read()
            .map_err(|_| simple_error!("Render settings lock poisoned"))?;
        Ok(settings.ambient_color)
    }

    /// Изменить цвет очистки экрана (фона) из любого потока
    pub fn set_background_color(&self, color: LinSrgba<f32>) -> RenderTaskHandle<SimpleResult<()>> {
        self.render_producer
            .publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
                context.get_color_frame_buffer_mut().set_clear_value(color);
                Ok(())
            })
    }

    /// Поставить в очередь полную отрисовку кадра сцены
    pub fn render(
        &self,
        scene: &Scene,
        camera_node_id: NodeId,
    ) -> SimpleResult<RenderTaskHandle<SimpleResult<()>>> {
        // Проверяем, что начальная настройка OpenGL завершилась без ошибок
        self.try_ensure_initialized()?;

        // Синхронизируем изменения сцены до постановки команды отрисовки в очередь.
        self.sync_scene(scene)?;

        let ambient_color = self.get_ambient_color()?;
        let frame =
            FramePacket::extract(scene, camera_node_id, ambient_color, &self.default_material)?;

        let scene_cache = Arc::clone(&self.scene_cache);
        let passes = Arc::clone(&self.passes);

        Ok(self
            .render_producer
            .publish(move |opengl: &mut OpenGlContext| -> SimpleResult<()> {
                let cache = scene_cache
                    .lock()
                    .map_err(|_| simple_error!("Scene cache mutex poisoned"))?;
                let passes = passes
                    .lock()
                    .map_err(|_| simple_error!("Render passes lock poisoned"))?;

                // Очищаем главный буфер кадра перед запуском цепочки проходов
                opengl.get_frame_buffer_cleaner().clean(
                    opengl,
                    Some(&[FrameBufferType::ColorBuffer, FrameBufferType::DepthBuffer]),
                )?;

                let mut pass_ctx = PassContext {
                    opengl,
                    cache: &cache,
                    frame: &frame,
                };

                for pass in passes.iter() {
                    pass.execute(&mut pass_ctx)?;
                }

                Ok(())
            }))
    }

    fn get_core_init_status(&self) -> SimpleResult<GpuInitStatus> {
        let passes = self
            .passes
            .lock()
            .map_err(|_| simple_error!("Render passes lock poisoned"))?;
        let passes_statuses: Vec<GpuInitStatus> =
            passes.iter().map(|pass| pass.init_status()).collect();
        Ok(GpuInitStatus::aggregate(&[
            GpuInitStatus::from(&self.init_handle),
            GpuInitStatus::aggregate(&passes_statuses),
        ]))
    }

    /// Получить агрегированный статус инициализации конвейера и ресурсов сцены.
    pub fn get_init_status(&self) -> SimpleResult<GpuInitStatus> {
        let scene_status = match self.scene_cache.lock() {
            Ok(cache) => cache.get_init_status(),
            Err(_) => GpuInitStatus::Failed(vec!["Scene cache mutex poisoned".to_string()]),
        };

        let core_init_status = self.get_core_init_status()?;

        Ok(GpuInitStatus::aggregate(&[core_init_status, scene_status]))
    }

    /// Проверить готовность обязательных ресурсов самого конвейера.
    /// Ресурсы сцены проверяются отдельно через `get_init_status`.
    pub fn try_ensure_initialized(&self) -> SimpleResult<()> {
        let core_init_status = self.get_core_init_status()?;

        match core_init_status {
            GpuInitStatus::Ready => Ok(()),
            GpuInitStatus::Pending => Err(simple_error!("RenderPipeline is not initialized yet")),
            GpuInitStatus::Failed(messages) => Err(simple_error!(
                "RenderPipeline initialization failed: {}",
                messages.join("; ")
            )),
        }
    }
}
