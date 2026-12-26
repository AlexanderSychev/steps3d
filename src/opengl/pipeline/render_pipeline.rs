//! Главный конвейер отрисовки: управление проходами и состоянием OpenGL

use super::super::capability::Capability;
use super::super::context::OpenGlContext;
use super::super::faces::{CullFaceMode, FrontFaceDirection};
use super::super::frame_buffer::{FrameBuffer, FrameBufferType};
use super::super::log::DebugLogSeverity;
use super::super::queue::{RenderQueueCommandProducer, RenderTaskHandle};
use super::super::scene_cache::OpenGlSceneCache;
use super::render_pass::{FramePacket, PassContext, RenderPass};
use crate::graphics::{CubemapId, Material, NodeId, Scene, SharedScene};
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

/// Настройки рендеринга
#[derive(Debug, Clone, Copy)]
struct RenderSettings {
    /// Цвет фонового (рассеянного) освещения
    ambient_color: Vec3,
    /// Идентификатор кубемапы для скайбокса (None — скайбокс не рисуется)
    skybox_cubemap_id: Option<CubemapId>,
    /// Цвет тонирования скайбокса
    skybox_tint: Option<Vec3>,
    /// Интенсивность скайбокса
    skybox_intensity: Option<f32>,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            ambient_color: Vec3::new(0.05, 0.05, 0.08),
            skybox_cubemap_id: None,
            skybox_tint: None,
            skybox_intensity: None,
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
        capability_manager.enable(Capability::TextureCubeMapSeamless);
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
    /// Отправитель команд в OpenGL
    render_producer: RenderQueueCommandProducer,
    /// Кэш сцены
    scene_cache: Arc<OpenGlSceneCache>,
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
    pub async fn try_new(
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
        let scene_cache = Arc::new(OpenGlSceneCache::try_new(render_producer.clone()).await?);

        Ok(Self {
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
    pub async fn add_pass(&self, pass: Box<dyn RenderPass>) -> SimpleResult<()> {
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
            .await?
    }

    /// Синхронизировать новые и удалённые меши/текстуры сцены с GPU
    pub async fn sync_scene(&self, scene: &SharedScene) -> SimpleResult<()> {
        self.scene_cache.sync(scene).await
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

    /// Задать кубическую текстуру неба
    pub fn set_skybox_cubemap(
        &self,
        cubemap_id: Option<CubemapId>,
        tint: Option<Vec3>,
        intensity: Option<f32>,
    ) -> SimpleResult<()> {
        let mut settings = self
            .settings
            .write()
            .map_err(|_| simple_error!("Render settings lock poisoned"))?;
        settings.skybox_cubemap_id = cubemap_id;
        settings.skybox_tint = tint;
        settings.skybox_intensity = intensity;
        Ok(())
    }

    /// Получить текущую кубическую текстуру неба
    pub fn get_skybox_cubemap(
        &self,
    ) -> SimpleResult<(Option<CubemapId>, Option<Vec3>, Option<f32>)> {
        let settings = self
            .settings
            .read()
            .map_err(|_| simple_error!("Render settings lock poisoned"))?;
        Ok((
            settings.skybox_cubemap_id,
            settings.skybox_tint,
            settings.skybox_intensity,
        ))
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
    /// Снимок кадра и сами проходы выполняются в render-потоке согласно их стадиям.
    pub fn render(
        &self,
        scene: &Scene,
        camera_node_id: NodeId,
    ) -> SimpleResult<RenderTaskHandle<SimpleResult<()>>> {
        let ambient_color = self.get_ambient_color()?;
        let (skybox_cubemap, skybox_tint, skybox_intensity) = self.get_skybox_cubemap()?;
        let frame = FramePacket::extract(
            scene,
            camera_node_id,
            ambient_color,
            &self.default_material,
            skybox_cubemap,
            skybox_tint,
            skybox_intensity,
        )?;

        let scene_cache = Arc::clone(&self.scene_cache);
        let passes = Arc::clone(&self.passes);
        let main_viewport_size = Arc::clone(&self.main_viewport_size);

        Ok(self
            .render_producer
            .publish(move |opengl: &mut OpenGlContext| -> SimpleResult<()> {
                let Ok(cache) = scene_cache.try_read() else {
                    // Кэш на долю миллисекунды занят вставкой загруженного ресурса из Luau —
                    // не блокируем главный поток OpenGL и просто пропускаем кадр.
                    return Ok(());
                };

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
