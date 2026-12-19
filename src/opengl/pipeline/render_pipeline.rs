//! Главный конвейер отрисовки: управление проходами и состоянием OpenGL

use super::super::capability::Capability;
use super::super::context::OpenGlContext;
use super::super::faces::{CullFaceMode, FrontFaceDirection};
use super::super::frame_buffer::{FrameBuffer, FrameBufferType};
use super::super::log::DebugLogSeverity;
use super::super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::super::scene_cache::OpenGlSceneCache;
use super::render_pass::{FramePacket, PassContext, RenderPass};
use crate::graphics::{CubemapId, Material, MeshId, NodeId, Scene, TextureId};
use glam::Vec3;
use palette::LinSrgba;
use simple_error::{SimpleResult, simple_error};
use std::sync::{Arc, Mutex, RwLock};

/// Упорядочить проходы по стадии и приоритету, сохраняя порядок добавления внутри одной позиции
fn sort_passes(passes: &mut [Box<dyn RenderPass>]) {
    passes.sort_by_key(|pass| (pass.stage(), pass.priority()));
}

/// Подготовить главный буфер кадра: привязать его и восстановить область вывода
fn bind_main_target(context: &mut OpenGlContext, width: u32, height: u32) -> SimpleResult<()> {
    FrameBuffer::bind_default(context)?;
    context.get_viewport_manager_mut().resize(width, height)
}

/// Очистить главный буфер кадра
fn clear_main_target(context: &mut OpenGlContext) -> SimpleResult<()> {
    context.get_frame_buffer_cleaner().clean(
        context,
        Some(&[FrameBufferType::ColorBuffer, FrameBufferType::DepthBuffer]),
    )
}

/// Добавить имя прохода к сообщениям об ошибках инициализации
fn prefix_init_status(status: GpuInitStatus, source: &str) -> GpuInitStatus {
    match status {
        GpuInitStatus::Failed(messages) => GpuInitStatus::Failed(
            messages
                .into_iter()
                .map(|message| format!("{}: {}", source, message))
                .collect(),
        ),
        other => other,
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

/// Базовая инициализация
fn base_init(
    context: &mut OpenGlContext,
    width: u32,
    height: u32,
    background_color: LinSrgba<f32>,
) -> SimpleResult<()> {
    // Настраиваем логи
    let debug_logger_attached =
        context.attach_debug_logger(|source, message_type, id, severity, message| {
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
        })?;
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
}

/// Главный конвеер рендеринга.
///
/// Владеет списком проходов и обеспечивает их выполнение в render-потоке:
///
/// - все изменения списка проходов (`add_pass`), resize и отрисовка кадра идут
///   через render-очередь и потому строго упорядочены;
/// - проходы выполняются в порядке `(стадия, приоритет, порядок добавления)`;
/// - перед первой стадией, пишущей в главный буфер, конвейер привязывает его,
///   восстанавливает viewport и очищает color+depth;
/// - инициализация GPU-ресурсов проходов ожидается в `wait_core_initialized`.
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
    /// Динамический список проходов рендеринга.
    ///
    /// Изменяется и выполняется только командами render-очереди, поэтому операции
    /// `add_pass`, `resize` и `render` строго упорядочены в очереди.
    /// Список отсортирован по `(stage, priority)` с сохранением порядка добавления.
    passes: Arc<Mutex<Vec<Box<dyn RenderPass>>>>,
    /// Размер главного буфера кадра (для восстановления viewport на границах стадий)
    main_viewport_size: Arc<Mutex<(u32, u32)>>,
}
impl RenderPipeline {
    /// Создать конвейер отрисовки с асинхронной инициализацией
    pub async fn try_new_async(
        render_producer: RenderQueueCommandProducer,
        width: u32,
        height: u32,
        background_color: LinSrgba<f32>,
    ) -> SimpleResult<Self> {
        let base_init =
            render_producer.publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
                base_init(context, width, height, background_color)
            });
        base_init.await??;

        // 2. Создаём кэш ресурсов сцены
        let scene_cache = Arc::new(Mutex::new(
            OpenGlSceneCache::try_new_async(render_producer.clone()).await?,
        ));

        let stub_init_handle = render_producer
            .publish(move |_: &mut OpenGlContext<'_>| -> SimpleResult<()> { Ok(()) });

        Ok(Self {
            init_handle: stub_init_handle,
            render_producer,
            scene_cache,
            settings: RwLock::new(RenderSettings::default()),
            default_material: Material::default(),
            passes: Arc::new(Mutex::new(Vec::new())),
            main_viewport_size: Arc::new(Mutex::new((width, height))),
        })
    }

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
                base_init(context, width, height, background_color)
            });

        // 2. Создаём кэш ресурсов сцены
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
            main_viewport_size: Arc::new(Mutex::new((width, height))),
        })
    }

    /// Добавить произвольный проход в конец конвейера.
    ///
    /// Проход встаёт на своё место согласно `RenderPass::stage` и `RenderPass::priority`.
    /// Порядок добавления и выполнения задаётся очередью render-потока.
    pub fn add_pass(&self, pass: Box<dyn RenderPass>) -> RenderTaskHandle<SimpleResult<()>> {
        let passes = Arc::clone(&self.passes);

        self.render_producer
            .publish(move |_context: &mut OpenGlContext| -> SimpleResult<()> {
                let mut passes = passes
                    .lock()
                    .map_err(|_| simple_error!("Render passes lock poisoned"))?;
                passes.push(pass);
                sort_passes(&mut passes);
                Ok(())
            })
    }

    /// Асинхронно дождаться готовности обязательных ресурсов конвейера.
    ///
    /// Учитывает ресурсы конвейера и проходов, уже добавленных к моменту вызова.
    /// Хэндл, возвращённый `add_pass`, нужно дождаться до вызова этого метода,
    /// чтобы новый проход попал в проверяемый список.
    pub async fn wait_core_initialized(&self) -> SimpleResult<()> {
        self.init_handle.clone().await??;

        let pass_handles: Vec<(&'static str, RenderTaskHandle<SimpleResult<()>>)> = {
            let passes = self
                .passes
                .lock()
                .map_err(|_| simple_error!("Render passes lock poisoned"))?;
            passes
                .iter()
                .flat_map(|pass| {
                    let name = pass.name();
                    pass.get_init_handles()
                        .into_iter()
                        .map(move |handle| (name, handle))
                })
                .collect()
        };

        for (name, handle) in pass_handles {
            handle
                .await
                .map_err(|err| simple_error!("Render pass {}: {}", name, err))?
                .map_err(|err| simple_error!("Render pass {}: {}", name, err))?;
        }

        Ok(())
    }

    pub fn sync_cubemap(&self, scene: &Scene, texture_id: TextureId) -> SimpleResult<()> {
        let mut cache = self
            .scene_cache
            .lock()
            .map_err(|_| simple_error!("Scene cache mutex poisoned"))?;
        cache.sync(scene)?;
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
        let main_viewport_size = Arc::clone(&self.main_viewport_size);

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
                context.get_viewport_manager_mut().resize(width, height)?;

                let mut size = main_viewport_size
                    .lock()
                    .map_err(|_| simple_error!("Main viewport size lock poisoned"))?;
                *size = (width, height);
                Ok(())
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

    /// Поставить в очередь полную отрисовку кадра сцены.
    ///
    /// Сцена синхронизируется с GPU сразу, а снимок кадра и сами проходы выполняются
    /// в render-потоке согласно их стадиям.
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
        let main_viewport_size = Arc::clone(&self.main_viewport_size);

        Ok(self
            .render_producer
            .publish(move |opengl: &mut OpenGlContext| -> SimpleResult<()> {
                let cache = scene_cache
                    .lock()
                    .map_err(|_| simple_error!("Scene cache mutex poisoned"))?;
                let mut passes = passes
                    .lock()
                    .map_err(|_| simple_error!("Render passes lock poisoned"))?;
                let (main_width, main_height) = *main_viewport_size
                    .lock()
                    .map_err(|_| simple_error!("Main viewport size lock poisoned"))?;

                // Главный буфер готовится при входе в первую стадию, пишущую в него.
                // Проходы `PrePass` работают со своими целями и не видят содержимого главного буфера.
                let mut main_target_prepared = false;
                let mut current_stage = None;

                for pass in passes.iter_mut() {
                    let stage = pass.stage();

                    if stage.writes_to_main_buffer() {
                        let stage_changed = current_stage != Some(stage);
                        if !main_target_prepared {
                            bind_main_target(opengl, main_width, main_height)?;
                            clear_main_target(opengl)?;
                            main_target_prepared = true;
                        } else if stage_changed {
                            bind_main_target(opengl, main_width, main_height)?;
                        }
                    }
                    current_stage = Some(stage);

                    let mut pass_ctx = PassContext {
                        opengl,
                        cache: &cache,
                        frame: &frame,
                    };
                    pass.execute(&mut pass_ctx)?;
                }

                // Если в конвейере нет ни одного прохода в главный буфер, всё равно очищаем его,
                // иначе окно покажет содержимое предыдущего кадра.
                if !main_target_prepared {
                    bind_main_target(opengl, main_width, main_height)?;
                    clear_main_target(opengl)?;
                }

                Ok(())
            }))
    }

    fn get_core_init_status(&self) -> SimpleResult<GpuInitStatus> {
        let passes = self
            .passes
            .lock()
            .map_err(|_| simple_error!("Render passes lock poisoned"))?;

        let mut statuses = vec![GpuInitStatus::from(&self.init_handle)];
        for pass in passes.iter() {
            let name = pass.name();
            statuses.extend(
                pass.get_init_statuses()
                    .into_iter()
                    .map(|status| prefix_init_status(status, name)),
            );
        }

        Ok(GpuInitStatus::aggregate(&statuses))
    }

    /// Получить агрегированный статус инициализации конвейера и ресурсов сцены.
    ///
    /// Сообщения об ошибках проходов помечены именем прохода.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opengl::pipeline::render_pass::PassStage;

    struct StubPass {
        name: &'static str,
        stage: PassStage,
        priority: i32,
    }
    impl RenderPass for StubPass {
        fn name(&self) -> &'static str {
            self.name
        }

        fn stage(&self) -> PassStage {
            self.stage
        }

        fn priority(&self) -> i32 {
            self.priority
        }

        fn execute(&mut self, _context: &mut PassContext) -> SimpleResult<()> {
            Ok(())
        }
    }

    fn stub(name: &'static str, stage: PassStage, priority: i32) -> Box<dyn RenderPass> {
        Box::new(StubPass {
            name,
            stage,
            priority,
        })
    }

    fn names(passes: &[Box<dyn RenderPass>]) -> Vec<&'static str> {
        passes.iter().map(|pass| pass.name()).collect()
    }

    #[test]
    fn passes_are_sorted_by_stage_then_priority() {
        let mut passes = vec![
            stub("overlay", PassStage::Overlay, 0),
            stub("opaque-late", PassStage::Opaque, 10),
            stub("prepass", PassStage::PrePass, 0),
            stub("opaque-early", PassStage::Opaque, -5),
            stub("transparent", PassStage::Transparent, 0),
        ];

        sort_passes(&mut passes);

        assert_eq!(
            names(&passes),
            vec![
                "prepass",
                "opaque-early",
                "opaque-late",
                "transparent",
                "overlay"
            ]
        );
    }

    #[test]
    fn equal_stage_and_priority_keeps_insertion_order() {
        let mut passes = vec![
            stub("first", PassStage::Opaque, 0),
            stub("second", PassStage::Opaque, 0),
            stub("third", PassStage::Opaque, 0),
        ];

        sort_passes(&mut passes);

        assert_eq!(names(&passes), vec!["first", "second", "third"]);
    }

    #[test]
    fn only_prepass_does_not_write_to_main_buffer() {
        assert!(!PassStage::PrePass.writes_to_main_buffer());
        for stage in [
            PassStage::Opaque,
            PassStage::Transparent,
            PassStage::PostProcess,
            PassStage::Overlay,
        ] {
            assert!(stage.writes_to_main_buffer());
        }
    }
}
