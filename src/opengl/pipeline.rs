//! Конвейер отрисовки: набор шейдеров, привязка буферов и состояние OpenGL

use super::capability::Capability;
use super::context::OpenGlContext;
use super::faces::{CullFaceMode, FrontFaceDirection};
use super::frame_buffer::FrameBufferType;
use super::log::DebugLogSeverity;
use super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::scene_cache::OpenGlSceneCache;
use super::shader::GpuLight;
use super::shader::{Shader, ShaderProgram, ShaderType, ProgramBindGuard};
use super::texture::TextureUnit;
use super::viewport::ViewportRect;
use crate::graphics::{Material, MaterialId, MeshId, NodeId, Scene, SceneNodeContent, TextureId};
use glam::{Mat3, Mat4, Vec3};
use palette::{LinSrgba, Srgba};
use simple_error::{SimpleResult, simple_error};
use std::sync::{Arc, Mutex, RwLock};

/// Снимок данных одной сетки для отрисовки в кадре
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
    /// Признак зеркального отображения по оси X
    mirror: bool,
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
    pub fn resize(&self, width: u32, height: u32) -> RenderTaskHandle<SimpleResult<()>> {
        self.render_producer
            .publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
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
        let view_projection = projection * view;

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
                }
            })
            .collect();

        let ambient_color = self.get_ambient_color()?;
        let cache_for_frame = Arc::clone(&self.scene_cache);

        // Ставим весь проход кадра в очередь как единую команду
        let handle = self
            .main_shader_program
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
                GpuLight::upload_all(&gpu_lights, shader_guard)?;
                shader_guard.set_uniform("diffuse_texture", &unit)?;

                // 3. Отрисовываем все объекты сцены
                let cache = cache_for_frame
                    .lock()
                    .map_err(|_| simple_error!("Scene cache mutex poisoned"))?;

                for item in render_items {
                    let Some(gl_mesh) = cache.get_mesh(item.mesh_id) else {
                        continue;
                    };

                    let mvp = view_projection * item.model;
                    shader_guard.set_uniform("model", &item.model)?;
                    shader_guard
                        .set_uniform("model_view_projection", &mvp)?;
                    shader_guard.set_uniform("normal_matrix", &item.normal_matrix)?;
                    shader_guard.set_uniform("object_color", &item.base_color)?;

                    let texture = cache.get_texture_or_fallback(item.texture_id);
                    let bound_texture = texture.bind(shader_guard.get_context_mut(), unit)?;
                    gl_mesh.draw(bound_texture.get_context(), None)?;
                }

                Ok(())
            });

        Ok(handle)
    }

    fn get_core_init_status(&self) -> GpuInitStatus {
        GpuInitStatus::aggregate(&[
            GpuInitStatus::from(&self.init_handle),
            self.main_shader_program.get_init_status(),
        ])
    }

    fn draw_scene_pass(
        shader_guard: &mut ProgramBindGuard,
        items: &[RenderItemSnapshot],
        pass: &ScenePass,
    ) -> SimpleResult<()> {
        Ok(())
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
