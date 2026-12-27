//! Контекст OpenGL

// Импортируем внешние библиотеки
use getset::{CopyGetters, Getters, MutGetters};
use log::debug;
use simple_error::{SimpleResult, simple_error};
use std::num::NonZeroU32;

// Импортируем объекты
use super::blend::BlendColorsManager;
use super::capability::CapabilityManager;
use super::clipping::ClipDistanceManager;
use super::errors::ErrorsManager;
use super::faces::FacesManager;
use super::frame_buffer::{
    ColorFrameBuffer, DepthFrameBuffer, FrameBufferCleaner, StencilFrameBuffer,
};
use super::handles::HandlersRegistry;
use super::handles::OpenGlContextId;
use super::limits::Limits;
use super::log::{DebugLogger, attach_log};
use super::provoking_vertex::ProvokingVertexManager;
use super::queue::{RenderQueue, RenderQueueCommandProducer};
use super::shader::ProgramManager;
use super::stencil_and_depth::{DepthStateManager, StencilStateManager};
use super::texture::{PixelStorageManager, TextureManager};
use super::version::OpenGlVersion;
use super::viewport::ViewportManager;
use super::polygon_offset::PolygonOffsetManager;

/// Провайдер контекста "OpenGL"
pub trait OpenGlContextProvider {
    /// Является ли этот контекст текущим
    fn is_current(&self) -> bool;
    /// Загрузчик OpenGL
    fn get_proc_address(&self, name: &'static str) -> *const std::ffi::c_void;
}

/// Контекст OpenGL. Может существовать только один контекст на поток.
#[derive(Getters, CopyGetters, MutGetters)]
pub struct OpenGlContext<'native> {
    /// Уникальный идентификатор контекста
    #[getset(get_copy = "pub with_prefix")]
    id: OpenGlContextId,
    /// Очередь команд для OpenGL
    #[getset(skip)]
    render_queue: RenderQueue,
    /// Реестр дескрипторов
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    handlers_registry: HandlersRegistry,
    /// Провайдер нативного контекста OpenGL
    #[getset(skip)]
    native: &'native dyn OpenGlContextProvider,
    /// Версия OpenGL и ее расширения
    #[getset(get = "pub with_prefix")]
    version: OpenGlVersion,
    /// Менеджер шейдерных программ
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    program_manager: ProgramManager,
    /// Менеджер флагов состояний OpenGL
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    capability_manager: CapabilityManager,
    /// Менеджер области видимости OpenGL
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    viewport_manager: ViewportManager,
    /// Менеджер настроек граней OpenGL
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    faces_manager: FacesManager,
    /// Менеджер состояния провоцирующей вершины
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    provoking_vertex_manager: ProvokingVertexManager,
    /// Отладочный callback, принадлежащий этому native-контексту
    #[getset(skip)]
    debug_logger: Option<DebugLogger>,
    /// Менеджер ошибок OpenGL
    #[getset(get = "pub with_prefix")]
    errors_manager: ErrorsManager,
    /// Менеджер текущих настроек буфера трафарета
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    stencil_state_manager: StencilStateManager,
    /// Менеджер текущих настроек теста глубины
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    depth_state_manager: DepthStateManager,
    /// "Очиститель" буферов кадра
    #[getset(get = "pub with_prefix")]
    frame_buffer_cleaner: FrameBufferCleaner,
    /// Буфер цвета
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    color_frame_buffer: ColorFrameBuffer,
    /// Буфер глубины
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    depth_frame_buffer: DepthFrameBuffer,
    /// Буфер трафарета
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    stencil_frame_buffer: StencilFrameBuffer,
    /// Менеджер смешивания цветов
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    blend_colors_manager: BlendColorsManager,
    /// Ограничения GPU
    #[getset(get = "pub with_prefix")]
    limits: Limits,
    /// Менеджер плоскостей отсечения
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    clip_distance_manager: ClipDistanceManager,
    /// Менеджер текстур
    #[getset(get = "pub with_prefix")]
    texture_manager: TextureManager,
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    pixel_storage_manager: PixelStorageManager,
    #[getset(get = "pub with_prefix", get_mut = "pub with_prefix")]
    polygon_offset_manager: PolygonOffsetManager,
}
impl<'native> OpenGlContext<'native> {
    /// Создать новый контекст OpenGL
    pub fn try_new(
        native: &'native dyn OpenGlContextProvider,
    ) -> SimpleResult<OpenGlContext<'native>> {
        if !native.is_current() {
            return Err(simple_error!("Native OpenGL context is not current"));
        }

        // Загружаем функции OpenGL
        debug!("Load OpenGL...");
        gl::load_with(|name| native.get_proc_address(name));
        debug!("OpenGL loaded.");

        let id = OpenGlContextId::next();

        debug!("Initalize render queue...");
        let render_queue = RenderQueue::new(id);
        debug!("Render queue is ready.");

        debug!("Initalize handlers registry...");
        let handlers_registry = HandlersRegistry::new(id);
        debug!("Handlers registry is ready.");

        debug!("Get OpenGL version data...");
        let version = OpenGlVersion::try_from_current_context()?;
        debug!("OpenGL version data received.");

        debug!("Init errors manager...");
        let errors_manager = ErrorsManager::from_current_context();
        debug!("Errors manager initialized.");

        debug!("Init capabilities manager...");
        let mut capability_manager = CapabilityManager::new();
        debug!("Capabilities manager initialized.");

        debug!("Init viewport manager...");
        let viewport_manager = ViewportManager::try_from_current_context()?;
        debug!(
            "Viewport manager initialized ({}x{} at {}, {}).",
            viewport_manager.get_width(),
            viewport_manager.get_height(),
            viewport_manager.get_shift_x(),
            viewport_manager.get_shift_y()
        );

        debug!("Init faces manager...");
        let faces_manager = FacesManager::try_from_current_context(&mut capability_manager)?;
        debug!("Faces manager initialized.");

        debug!("Init provoking vertex manager...");
        let provoking_vertex_manager = ProvokingVertexManager::try_from_current_context()?;
        debug!("Provoking vertex initialized.");

        debug!("Init stencil state manager...");
        let stencil_state_manager = StencilStateManager::from_current_context();
        debug!("Stencil state initialized.");

        debug!("Init depth state manager...");
        let depth_state_manager = DepthStateManager::from_current_context();
        debug!("Depth state initialized.");

        debug!("Get GPU limits...");
        let limits = Limits::try_from_current_context()?;
        debug!("GPU limits received.");
        debug!("GPU Limits: {}", &limits);

        debug!("Init shader program manager...");
        let program_manager = ProgramManager::try_from_current_context()?;
        debug!("Shader program manager initialized.");

        debug!("Init frame buffer cleaner...");
        let frame_buffer_cleaner = FrameBufferCleaner::from_current_context(id);
        debug!("Frame buffer cleaner initialized.");

        debug!("Init color frame buffer...");
        let color_frame_buffer = ColorFrameBuffer::from_current_context();
        debug!("Color frame buffer initalized.");

        debug!("Init depth frame buffer...");
        let depth_frame_buffer = DepthFrameBuffer::from_current_context();
        debug!("Depth frame buffer initalized.");

        debug!("Init stencil frame buffer...");
        let stencil_frame_buffer = StencilFrameBuffer::from_current_context();
        debug!("Stencil frame buffer initalized.");

        debug!("Init blend colors manager...");
        let blend_colors_manager = BlendColorsManager::from_current_context();
        debug!("Blend colors manager initialized.");

        debug!("Init clip distance manager...");
        let clip_distance_manager = ClipDistanceManager::from_current_context(&limits);
        debug!("Clip distance manager initialized.");

        debug!("Init texture manager...");
        let texture_manager = TextureManager::try_from_current_context(&limits)?;
        debug!("Texture manager initialized.");

        debug!("Init pixel storage manager...");
        let pixel_storage_manager = PixelStorageManager::try_from_current_context()?;
        debug!("Pixel storage manager initialized.");

        debug!("Init polygon offset manager...");
        let polygon_offset_manager = PolygonOffsetManager::from_context();
        debug!("Polygon offset manager initialized.");

        Ok(OpenGlContext {
            id,
            render_queue,
            handlers_registry,
            native,
            version,
            program_manager,
            capability_manager,
            viewport_manager,
            faces_manager,
            provoking_vertex_manager,
            limits,
            errors_manager,
            stencil_state_manager,
            depth_state_manager,
            frame_buffer_cleaner,
            color_frame_buffer,
            depth_frame_buffer,
            stencil_frame_buffer,
            blend_colors_manager,
            clip_distance_manager,
            texture_manager,
            pixel_storage_manager,
            polygon_offset_manager,
            debug_logger: None,
        })
    }

    /// Создать и вернуть отправителя команд для этог контекста
    pub fn render_command_producer(&self) -> RenderQueueCommandProducer {
        self.render_queue.take_producer()
    }

    /// Выполнить все накопленные команды рендерера (вызывать, когда контекст активен)
    pub fn consume_commands(&mut self) -> SimpleResult<()> {
        self.render_queue.ensure_context(self.id)?;
        self.ensure_current()?;

        // Извлекаем команды по одной, чтобы не удерживать заимствование очереди
        // во время передачи изменяемого контекста команде.
        while let Some(command) = self.render_queue.try_recv_command() {
            command.execute_erased(self);
        }

        Ok(())
    }

    /// Является ли данный контекст OpenGL текущим
    pub fn is_current(&self) -> bool {
        self.native.is_current()
    }

    /// Проверить, что контекст OpenGL является текущим, иначе вернуть ошибку
    pub fn ensure_current(&self) -> SimpleResult<()> {
        if self.native.is_current() {
            Ok(())
        } else {
            Err(simple_error!("OpenGL context is not current"))
        }
    }

    /// Внутренний изменяемый доступ нужен только guard-ам для управления GL-привязками.
    pub(in crate::opengl) fn get_texture_manager_mut(&mut self) -> &mut TextureManager {
        &mut self.texture_manager
    }

    /// Удалить зарегистрированную текстуру и сбросить все соответствующие записи texture manager.
    pub(in crate::opengl) fn delete_texture(&mut self, texture_id: NonZeroU32) -> SimpleResult<()> {
        self.ensure_current()?;
        self.texture_manager.on_texture_deleted(texture_id);
        unsafe {
            gl::DeleteTextures(1, &texture_id.get());
        }
        Ok(())
    }

    /// Проверить, что полученный идентификатор контекста равен идентификатору этого контекста, иначе вернуть ошибку
    pub fn ensure_same(&self, id: OpenGlContextId) -> SimpleResult<()> {
        if self.id != id {
            Err(simple_error!(
                "Context id mismatch: expected {}, got {}",
                self.id.get_value(),
                id.get_value(),
            ))
        } else {
            Ok(())
        }
    }

    /// Установить GL debug callback, принадлежащий этому контексту.
    ///
    /// Возвращает `Ok(false)`, если текущая версия OpenGL и расширения не
    /// поддерживают debug output. За один раз можно установить только один
    /// callback; он автоматически снимается при уничтожении контекста.
    pub fn attach_debug_logger<F>(&mut self, callback: F) -> SimpleResult<bool>
    where
        F: Fn(
                super::log::DebugLogSource,
                super::log::DebugLogMessageType,
                u32,
                super::log::DebugLogSeverity,
                &str,
            ) + Send
            + Sync
            + 'static,
    {
        self.ensure_current()?;
        if self.debug_logger.is_some() {
            return Err(simple_error!("An OpenGL debug logger is already attached"));
        }

        if !super::log::supports_debug_output(&self.version) {
            return Ok(false);
        }

        let logger = attach_log(callback, &mut self.capability_manager)?;
        self.debug_logger = Some(logger);
        Ok(true)
    }

    /// Снять debug callback и восстановить состояния, бывшие до его установки.
    pub fn detach_debug_logger(&mut self) -> SimpleResult<()> {
        self.ensure_current()?;
        if let Some(mut logger) = self.debug_logger.take() {
            logger.detach(&mut self.capability_manager);
        }
        Ok(())
    }
}

impl Drop for OpenGlContext<'_> {
    fn drop(&mut self) {
        if self.native.is_current() {
            let flush = self.consume_commands();
            if let Err(err) = flush {
                log::error!(
                    "Failed to consume last OpenGL commands on context drop: {}",
                    err
                );
            }
        } else {
            log::error!("OpenGL context is not current on drop; skipping garbage collection");
        }

        let Some(mut logger) = self.debug_logger.take() else {
            return;
        };

        if self.native.is_current() {
            logger.detach(&mut self.capability_manager);
        } else {
            // Нельзя вызвать GL API в другом контексте. Сохраняем callback-данные
            // живыми, чтобы не оставить OpenGL висячий user-data pointer.
            log::error!(
                "Dropping OpenGlContext while its native context is not current; leaking the OpenGL debug callback"
            );
            logger.leak();
        }
    }
}
