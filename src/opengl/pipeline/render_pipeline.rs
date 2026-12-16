//! Главный конвейер отрисовки: управление проходами и состоянием OpenGL

use super::super::capability::Capability;
use super::super::context::OpenGlContext;
use super::super::faces::{CullFaceMode, FrontFaceDirection};
use super::super::frame_buffer::FrameBufferType;
use super::super::log::DebugLogSeverity;
use super::super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::super::scene_cache::OpenGlSceneCache;
use crate::graphics::{Material, MeshId, NodeId, Scene, TextureId};
use super::render_pass::{FramePacket, RenderPass, PassContext};
use glam::Vec3;
use palette::LinSrgba;
use simple_error::{SimpleResult, simple_error};
use std::sync::{Arc, Mutex, RwLock};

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
