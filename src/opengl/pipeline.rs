//! Конвейер отрисовки: набор шейдеров, привязка буферов и состояние OpenGL

use super::binding::CommonBindingGuard;
use super::capability::Capability;
use super::context::OpenGlContext;
use super::faces::{CullFaceMode, FrontFaceDirection};
use super::frame_buffer::{FrameBuffer, FrameBufferTarget, FrameBufferType};
use super::log::DebugLogSeverity;
use super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::scene_cache::OpenGlSceneCache;
use super::shader::GpuLight;
use super::shader::{ProgramBindGuard, Shader, ShaderProgram, ShaderType};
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
struct RenderItemSnapshot {
    /// Дескриптор сетки
    mesh_id: MeshId,
    /// Дескриптор текстуры (если есть)
    texture_id: Option<TextureId>,
    /// Модельная матрица
    model: Mat4,
    /// Нормальная матрица (для преобразования нормалей)
    normal_matrix: Mat3,
    /// Цвет материала (базовый цвет)
    base_color: Srgba<u8>,
    /// Флаг зеркального отражения
    mirror: bool,
    /// Плоскость отражения
    world_plane: Vec4,
    /// Множитель цветовых координат для отражения
    mirror_multiplier: f32,
    /// Прозрачность поверхности
    opacity: f32,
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
    /// Главная шейдерная программа
    main_shader_program: ShaderProgram,
    /// Шейдер зеркала
    mirror_shader_program: ShaderProgram,
    /// Кэш сцены
    scene_cache: Arc<Mutex<OpenGlSceneCache>>,
    /// Потокобезопасные настройки рендера
    settings: RwLock<RenderSettings>,
    /// Материал по умолчанию (для узлов без назначенного материала)
    default_material: Material,
    /// Буфер кадра для зеркальных отражений
    mirror_frame_buffer: Arc<Mutex<FrameBuffer>>,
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

        // Главный шейдер
        let main_shader_program = {
            let vertex = Shader::try_new_from_file_in_context(
                context,
                ShaderType::VertexShader,
                "./resources/shaders/lambert/vertex.glsl",
            )?;
            let fragment = Shader::try_new_from_file_in_context(
                render_producer.clone(),
                ShaderType::FragmentShader,
                "./resources/shaders/lambert/fragment.glsl",
            )?;
            ShaderProgram::try_new(render_producer.clone(), &[vertex, fragment])?
        };

        // Зеркальный шейдер
        let mirror_shader_program = {
            let vertex = Shader::try_new_from_file_in_context(
                render_producer.clone(),
                ShaderType::VertexShader,
                "./resources/shaders/mirror/vertex.glsl",
            )?;
            let fragment = Shader::try_new_from_file_in_context(
                render_producer.clone(),
                ShaderType::FragmentShader,
                "./resources/shaders/mirror/fragment.glsl",
            )?;
            ShaderProgram::try_new(render_producer.clone(), &[vertex, fragment])?
        };

        let mirror_frame_buffer =
            FrameBuffer::try_new(render_producer.clone(), width, height, None)?;

        // 3. Создаём кэш ресурсов сцены
        let scene_cache = Arc::new(Mutex::new(OpenGlSceneCache::try_new(
            render_producer.clone(),
        )?));

        Ok(Self {
            init_handle,
            render_producer,
            main_shader_program,
            mirror_shader_program,
            scene_cache,
            settings: RwLock::new(RenderSettings::default()),
            default_material: Material::default(),
            mirror_frame_buffer: Arc::new(Mutex::new(mirror_frame_buffer)),
        })
    }

    /// Асинхронно дождаться готовности обязательных ресурсов конвейера.
    pub async fn wait_core_initialized(&self) -> SimpleResult<()> {
        self.init_handle.clone().await??;
        self.main_shader_program.get_init_handle().await??;
        self.mirror_shader_program.get_init_handle().await??;

        let mirror_frame_buffer_init_handle = self
            .mirror_frame_buffer
            .lock()
            .map_err(|_| simple_error!("Mirror framebuffer mutex poisoned"))?
            .get_init_handle();
        mirror_frame_buffer_init_handle.await??;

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
        let mirror_frame_buffer = Arc::clone(&self.mirror_frame_buffer);
        self.render_producer
            .publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
                // Свёрнутое окно может сообщить нулевой размер; сохраняем прежние ресурсы
                // и viewport до получения следующих ненулевых размеров.
                if width == 0 || height == 0 {
                    return Ok(());
                }

                mirror_frame_buffer
                    .lock()
                    .map_err(|_| simple_error!("Mirror framebuffer mutex poisoned"))?
                    .resize(context, width, height)?;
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

        // Вычисляем матрицы камеры
        let view = scene.get_camera_view_matrix(camera_node_id)?;
        let projection = scene.get_camera_projection_matrix(camera_node_id)?;
        // let view_projection = projection * view;

        // Собираем источники света
        let gpu_lights = GpuLight::collect_from_scene(scene);
        let unit = TextureUnit::from_index(0)
            .ok_or_else(|| simple_error!("Texture unit 0 is unavailable"))?;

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
        let mut regular_render_items: Vec<RenderItemSnapshot> = Vec::with_capacity(raw_queue.len());
        let mut mirror_render_items: Vec<RenderItemSnapshot> = Vec::with_capacity(raw_queue.len());
        for (mat_id, mesh_id, model) in raw_queue {
            let material = mat_id
                .and_then(|id| scene.get_material(id))
                .unwrap_or(&self.default_material);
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
                mirror_render_items.push(snapshot);
            } else {
                regular_render_items.push(snapshot);
            }
        }

        let ambient_color = self.get_ambient_color()?;

        let main_shader_program_id = self.main_shader_program.get_id();
        let mirror_shader_program_id = self.mirror_shader_program.get_id();
        let mirror_frame_buffer_id = self
            .mirror_frame_buffer
            .lock()
            .map_err(|_| simple_error!("Mirror framebuffer mutex poisoned"))?
            .get_id();
        let scene_cache_frame = Arc::clone(&self.scene_cache);

        // Коллбэк отрисовки всех незеркальных объектов
        let draw_non_mirrors = move |context: &mut OpenGlContext,
                                     gpu_lights: &[GpuLight],
                                     items: &[RenderItemSnapshot],
                                     cache: &OpenGlSceneCache,
                                     view_projection: Mat4,
                                     maybe_clip_plane: Option<Vec4>|
              -> SimpleResult<()> {
            // Привязываем шейдер
            let mut shader_guard = ProgramBindGuard::try_new(context, main_shader_program_id)?;

            // Отправляем в шейдер фоновой цвет, источники света и текстурный слот
            shader_guard.set_uniform("ambient_color", &ambient_color)?;
            GpuLight::upload_all(&gpu_lights, &mut shader_guard)?;
            shader_guard.set_uniform("diffuse_texture", &unit)?;

            let mut use_clip_plane = false;
            if let Some(clip_plane) = maybe_clip_plane {
                use_clip_plane = true;
                shader_guard.set_uniform("clip_plane", &clip_plane)?;
            }
            shader_guard.set_uniform("use_clip_plane", &use_clip_plane)?;

            // Рисуем объекты
            for item in items {
                let Some(gl_mesh) = cache.get_mesh(item.mesh_id) else {
                    continue;
                };

                // let view_projection = projection * view;
                let mvp = view_projection * item.model;
                shader_guard.set_uniform("model", &item.model)?;
                shader_guard.set_uniform("model_view_projection", &mvp)?;
                shader_guard.set_uniform("normal_matrix", &item.normal_matrix)?;
                shader_guard.set_uniform("object_color", &item.base_color)?;

                let texture = cache.get_texture_or_fallback(item.texture_id);
                let mut bound_texture = texture.bind(shader_guard.get_context_mut(), unit)?;

                let previous_clip_state = bound_texture
                    .get_context()
                    .get_capability_manager()
                    .is_capability_enabled(Capability::ClipDistance0);
                if use_clip_plane {
                    bound_texture
                        .get_context_mut()
                        .get_capability_manager_mut()
                        .enable(Capability::ClipDistance0);
                }

                let result = gl_mesh.draw(bound_texture.get_context(), None);

                if use_clip_plane {
                    bound_texture
                        .get_context_mut()
                        .get_capability_manager_mut()
                        .set_capability(Capability::ClipDistance0, previous_clip_state);
                }

                result?;
            }

            Ok(())
        };

        let draw_mirror = move |context: &mut OpenGlContext,
                                mirror: &RenderItemSnapshot,
                                gpu_lights: &[GpuLight],
                                items: &[RenderItemSnapshot],
                                cache: &OpenGlSceneCache|
              -> SimpleResult<()> {
            let reflection = reflection_matrix(mirror.world_plane);
            let reflection_view_projection = projection * view * reflection;
            // Плоскость отсечения
            let camera_world = view.inverse().transform_point3(Vec3::ZERO);
            let mut clip_plane = mirror.world_plane;
            if clip_plane.truncate().dot(camera_world) + clip_plane.w < 0.0 {
                clip_plane = -clip_plane;
            }

            let mirror_frame_buffer_opengl_id = context
                .get_handlers_registry()
                .get_frame_buffers_mapper()
                .get_native_descriptor_cloned(mirror_frame_buffer_id)
                .map(|descriptor| descriptor.get_frame_buffer_id())
                .ok_or_else(|| {
                    simple_error!("Frame buffer {} not found", mirror_frame_buffer_id)
                })?;

            // Привязываем зеркальный буфер кадра для отрисовки
            let mut frame_buffer_binding: CommonBindingGuard<FrameBuffer> =
                CommonBindingGuard::try_new(
                    context,
                    mirror_frame_buffer_opengl_id.get(),
                    Some(FrameBufferTarget::DrawFramebuffer),
                )?;

            // Запоминаем предыдущее направление обхода граней
            let previous_direction = frame_buffer_binding
                .get_context()
                .get_faces_manager()
                .get_direction();

            // Устанавливаем направление обхода граней для отражения
            frame_buffer_binding
                .get_context_mut()
                .get_faces_manager_mut()
                .set_direction(FrontFaceDirection::CounterClockwise);

            let result = (|| {
                // Очищаем зеркальный буфер кадра
                frame_buffer_binding
                    .get_context()
                    .get_frame_buffer_cleaner()
                    .clean(
                        frame_buffer_binding.get_context(),
                        Some(&[FrameBufferType::ColorBuffer, FrameBufferType::DepthBuffer]),
                    )?;

                // Рисуем отраженные незеркальные объекты
                draw_non_mirrors(
                    frame_buffer_binding.get_context_mut(),
                    &gpu_lights,
                    &items,
                    &cache,
                    projection * view * reflection,
                    Some(clip_plane),
                )
            })();

            // Восстанавливаем направление обхода граней после отрисовки отражения
            frame_buffer_binding
                .get_context_mut()
                .get_faces_manager_mut()
                .set_direction(previous_direction);

            // Перехватываем ошибки отрисовки
            result?;

            // Отвязывем буфер кадра
            drop(frame_buffer_binding);

            // Получаем идентификатор текстуры
            let texture_id = context
                .get_handlers_registry()
                .get_frame_buffers_mapper()
                .get_native_descriptor(mirror_frame_buffer_id)
                .map(|descriptor| descriptor.get_texture_id())
                .ok_or_else(|| {
                    simple_error!("Frame buffer {} not found", mirror_frame_buffer_id)
                })?;

            let mut shader_guard = ProgramBindGuard::try_new(context, mirror_shader_program_id)?;

            let Some(gl_mesh) = cache.get_mesh(mirror.mesh_id) else {
                return Ok(());
            };

            let view_projection = projection * view;

            shader_guard.set_uniform("model", &mirror.model)?;
            shader_guard.set_uniform("view_projection", &view_projection)?;
            shader_guard.set_uniform("reflection_view_projection", &reflection_view_projection)?;
            shader_guard.set_uniform("multiplier", &mirror.mirror_multiplier)?;
            shader_guard.set_uniform("opacity", &mirror.opacity)?;

            let bound_texture = TextureBindingGuard::try_new(
                shader_guard.get_context_mut(),
                MipmappedTextureTarget::Texture2d.into(),
                texture_id,
                unit,
            )?;
            gl_mesh.draw(bound_texture.get_context(), None)
        };

        let frame_handle =
            self.render_producer
                .publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
                    // Берем кэш сцены с блокировкой
                    let cache: std::sync::MutexGuard<'_, OpenGlSceneCache> = scene_cache_frame
                        .lock()
                        .map_err(|_| simple_error!("Scene cache mutex poisoned"))?;

                    // Очищаем основной буфер кадра
                    context.get_frame_buffer_cleaner().clean(
                        &context,
                        Some(&[FrameBufferType::ColorBuffer, FrameBufferType::DepthBuffer]),
                    )?;
                    draw_non_mirrors(
                        context,
                        &gpu_lights,
                        &regular_render_items,
                        &cache,
                        projection * view,
                        None,
                    )?;

                    // Для каждого объекта-зеркала:
                    //   1. Рисуем все не-зеркала в буфер кадра;
                    //   2. Рисуем зеркало;
                    for item in &mirror_render_items {
                        draw_mirror(context, &item, &gpu_lights, &regular_render_items, &cache)?;
                    }

                    Ok(())
                });
        Ok(frame_handle)
    }

    fn get_core_init_status(&self) -> GpuInitStatus {
        GpuInitStatus::aggregate(&[
            GpuInitStatus::from(&self.init_handle),
            self.main_shader_program.get_init_status(),
            self.mirror_shader_program.get_init_status(),
            self.mirror_frame_buffer
                .lock()
                .map(|frame_buffer| frame_buffer.get_init_status())
                .unwrap_or_else(|_| {
                    GpuInitStatus::Failed(vec!["Mirror framebuffer mutex poisoned".to_string()])
                }),
        ])
    }

    /// Получить агрегированный статус инициализации конвейера и ресурсов сцены.
    pub fn get_init_status(&self) -> GpuInitStatus {
        let scene_status = match self.scene_cache.lock() {
            Ok(cache) => cache.get_init_status(),
            Err(_) => GpuInitStatus::Failed(vec!["Scene cache mutex poisoned".to_string()]),
        };

        GpuInitStatus::aggregate(&[self.get_core_init_status(), scene_status])
    }

    /// Проверить готовность обязательных ресурсов самого конвейера.
    /// Ресурсы сцены проверяются отдельно через `get_init_status`.
    pub fn try_ensure_initialized(&self) -> SimpleResult<()> {
        match self.get_core_init_status() {
            GpuInitStatus::Ready => Ok(()),
            GpuInitStatus::Pending => Err(simple_error!("RenderPipeline is not initialized yet")),
            GpuInitStatus::Failed(messages) => Err(simple_error!(
                "RenderPipeline initialization failed: {}",
                messages.join("; ")
            )),
        }
    }
}
