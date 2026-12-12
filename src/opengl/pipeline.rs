//! Конвейер отрисовки: набор шейдеров, привязка буферов и состояние OpenGL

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
use super::viewport::ViewportRect;
use crate::graphics::{
    MIRROR_Z, Material, MaterialId, MeshId, NodeId, Scene, SceneNodeContent, TextureId,
};
use glam::{Mat3, Mat4, Vec3};
use palette::{LinSrgba, Srgba};
use simple_error::{SimpleResult, simple_error};
use std::sync::{Arc, Mutex, RwLock};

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
    /// Множитель цветовых координат для отражения
    mirror_multiplier: f32,
    /// Прозрачность поверхности
    opacity: f32,
}

struct ScenePass {
    /// Матрица "вид-проекция"
    view_projection: Mat4,
    /// Размеры области просмотра
    viewport: ViewportRect,
    /// Флаг отражения
    include_mirrors: bool,
    /// Флаг очистки
    clear: bool,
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
    mirror_frame_buffer: FrameBuffer,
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
            let vertex = Shader::try_new_from_file(
                render_producer.clone(),
                ShaderType::VertexShader,
                "./resources/shaders/lambert/vertex.glsl",
            )?;
            let fragment = Shader::try_new_from_file(
                render_producer.clone(),
                ShaderType::FragmentShader,
                "./resources/shaders/lambert/fragment.glsl",
            )?;
            ShaderProgram::try_new(render_producer.clone(), &[vertex, fragment])?
        };

        // Зеркальный шейдер
        let mirror_shader_program = {
            let vertex = Shader::try_new_from_file(
                render_producer.clone(),
                ShaderType::VertexShader,
                "./resources/shaders/mirror/vertex.glsl",
            )?;
            let fragment = Shader::try_new_from_file(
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
            mirror_frame_buffer,
        })
    }

    /// Синхронизировать новые и удалённые меши/текстуры сцены с GPU
    pub fn sync_scene(&self, scene: &Scene) -> SimpleResult<()> {
        let mut cache = self
            .scene_cache
            .lock()
            .map_err(|_| simple_error!("Scene cache mutex poisoned"))?;
        cache.sync(scene)
    }

    /// Обновить размер области вывода (Viewport)
    pub fn resize(
        &self,
        width: u32,
        height: u32,
    ) -> SimpleResult<RenderTaskHandle<SimpleResult<()>>> {
        Ok(self
            .render_producer
            .publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
                context.get_viewport_manager_mut().resize(width, height)
            }))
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

        // Формируем независимый от ссылок на сцену снимок объектов кадра
        let render_items: Vec<RenderItemSnapshot> = raw_queue
            .into_iter()
            .map(|(mat_id, mesh_id, model)| {
                let material = mat_id
                    .and_then(|id| scene.get_material(id))
                    .unwrap_or(&self.default_material);
                let normal_matrix = Mat3::from_mat4(model).inverse().transpose();

                RenderItemSnapshot {
                    mesh_id,
                    texture_id: material.diffuse_texture,
                    model,
                    normal_matrix,
                    base_color: material.base_color,
                    mirror: material.mirror,
                    mirror_multiplier: material.mirror_multiplier,
                    opacity: material.opacity,
                }
            })
            .collect();

        let ambient_color = self.get_ambient_color()?;

        // Рисуем отражение
        let main_shader_program_id = self.main_shader_program.get_id();
        let gpu_lights_reflect = gpu_lights.clone();
        let scene_cache_reflect = Arc::clone(&self.scene_cache);
        let render_items_reflect = render_items.clone();
        let _reflection_handle = self.mirror_frame_buffer.with_bound(
            FrameBufferTarget::DrawFramebuffer,
            move |frame_buffer_guard| -> SimpleResult<()> {
                frame_buffer_guard
                    .get_context()
                    .get_frame_buffer_cleaner()
                    .clean(
                        frame_buffer_guard.get_context(),
                        Some(&[FrameBufferType::ColorBuffer, FrameBufferType::DepthBuffer]),
                    )?;

                let mut shader_guard = ProgramBindGuard::try_new(
                    frame_buffer_guard.get_context_mut(),
                    main_shader_program_id,
                )?;
                shader_guard.set_uniform("ambient_color", &ambient_color)?;
                GpuLight::upload_all(&gpu_lights_reflect, &mut shader_guard)?;
                shader_guard.set_uniform("diffuse_texture", &unit)?;

                let cache = scene_cache_reflect
                    .lock()
                    .map_err(|_| simple_error!("Scene cache mutex poisoned"))?;

                for item in render_items_reflect {
                    if item.mirror {
                        // Игнорируем объекты с отражением
                        continue;
                    }

                    let Some(gl_mesh) = cache.get_mesh(item.mesh_id) else {
                        continue;
                    };

                    let mirror_view = view * MIRROR_Z;
                    let view_projection = projection * mirror_view;
                    let mvp = view_projection * item.model;
                    shader_guard.set_uniform("model", &item.model)?;
                    shader_guard.set_uniform("model_view_projection", &mvp)?;
                    shader_guard.set_uniform("normal_matrix", &item.normal_matrix)?;
                    shader_guard.set_uniform("object_color", &item.base_color)?;

                    let texture = cache.get_texture_or_fallback(item.texture_id);
                    let bound_texture = texture.bind(shader_guard.get_context_mut(), unit)?;
                    gl_mesh.draw(bound_texture.get_context(), None)?;
                }

                Ok(())
            },
        );

        // Рисуем основную сцену
        let scene_cache_main = Arc::clone(&self.scene_cache);
        let gpu_lights_main = gpu_lights.clone();
        let render_items_main = render_items.clone();
        let _main_handle =
            self.main_shader_program
                .with_bound(move |shader_guard| -> SimpleResult<()> {
                    // 1. Очищаем буферы цвета и глубины перед отрисовкой
                    shader_guard
                        .get_context()
                        .get_frame_buffer_cleaner()
                        .clean(
                            shader_guard.get_context(),
                            Some(&[FrameBufferType::ColorBuffer, FrameBufferType::DepthBuffer]),
                        )?;

                    // 2. Загружаем общие для всего кадра uniform-переменные (свет, текстурный слот)
                    shader_guard.set_uniform("ambient_color", &ambient_color)?;
                    GpuLight::upload_all(&gpu_lights_main, shader_guard)?;
                    shader_guard.set_uniform("diffuse_texture", &unit)?;

                    // 3. Отрисовываем все объекты сцены
                    let cache = scene_cache_main
                        .lock()
                        .map_err(|_| simple_error!("Scene cache mutex poisoned"))?;

                    for item in render_items_main {
                        if item.mirror {
                            // Игнорируем объекты с отражением
                            continue;
                        }

                        let Some(gl_mesh) = cache.get_mesh(item.mesh_id) else {
                            continue;
                        };

                        let view_projection = projection * view;
                        let mvp = view_projection * item.model;
                        shader_guard.set_uniform("model", &item.model)?;
                        shader_guard.set_uniform("model_view_projection", &mvp)?;
                        shader_guard.set_uniform("normal_matrix", &item.normal_matrix)?;
                        shader_guard.set_uniform("object_color", &item.base_color)?;

                        let texture = cache.get_texture_or_fallback(item.texture_id);
                        let bound_texture = texture.bind(shader_guard.get_context_mut(), unit)?;
                        gl_mesh.draw(bound_texture.get_context(), None)?;
                    }

                    Ok(())
                });

        let scene_cache_mirror = Arc::clone(&self.scene_cache);
        let render_items_mirror = render_items.clone();
        let mirror_frame_buffer_id = self.mirror_frame_buffer.get_id();
        let mirror_handle =
            self.mirror_shader_program
                .with_bound(move |shader_guard| -> SimpleResult<()> {
                    // Получаем идентификатор текстуры для будущей привязки
                    let texture_id = shader_guard
                        .get_context()
                        .get_handlers_registry()
                        .get_frame_buffers_mapper()
                        .get_native_descriptor(mirror_frame_buffer_id)
                        .map(|descriptor| descriptor.get_texture_id())
                        .ok_or_else(|| {
                            simple_error!("Frame buffer {} not found", mirror_frame_buffer_id)
                        })?;

                    // 3. Отрисовываем все объекты сцены
                    let cache = scene_cache_mirror
                        .lock()
                        .map_err(|_| simple_error!("Scene cache mutex poisoned"))?;

                    for item in render_items_mirror {
                        if !item.mirror {
                            // Игнорируем объекты без отражением
                            continue;
                        }

                        let Some(gl_mesh) = cache.get_mesh(item.mesh_id) else {
                            continue;
                        };

                        let mirror_view = view * MIRROR_Z;
                        let view_projection = projection * view;
                        let reflection_view_projection = projection * mirror_view;

                        shader_guard.set_uniform("model", &item.model)?;
                        shader_guard.set_uniform("view_projection", &view_projection)?;
                        shader_guard.set_uniform(
                            "reflection_view_projection",
                            &reflection_view_projection,
                        )?;
                        shader_guard.set_uniform("multiplier", &item.mirror_multiplier)?;
                        shader_guard.set_uniform("opacity", &item.opacity)?;

                        let bound_texture = TextureBindingGuard::try_new(
                            shader_guard.get_context_mut(),
                            MipmappedTextureTarget::Texture2d.into(),
                            texture_id,
                            unit,
                        )?;
                        gl_mesh.draw(bound_texture.get_context(), None)?;
                    }

                    Ok(())
                });

        Ok(mirror_handle)
    }

    fn get_core_init_status(&self) -> GpuInitStatus {
        GpuInitStatus::aggregate(&[
            GpuInitStatus::from(&self.init_handle),
            self.main_shader_program.get_init_status(),
            self.mirror_shader_program.get_init_status(),
            self.mirror_frame_buffer.get_init_status(),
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
