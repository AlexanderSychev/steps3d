//! Контекст OpenGL

// Импортируем внешние библиотеки
use log::debug;
use simple_error::{SimpleResult, simple_error};
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};

// Импортируем менеджеры
use super::blend::BlendColorsManager;
use super::capability::CapabilityManager;
use super::errors::ErrorsManager;
use super::faces::FacesManager;
use super::frame_buffer::{
    ColorFrameBuffer, DepthFrameBuffer, FrameBufferCleaner, StencilFrameBuffer,
};
use super::limits::Limits;
use super::log::{DebugLogger, attach_log};
use super::provoking_vertex::ProvokingVertexManager;
use super::shader::ProgramManager;
use super::stencil_and_depth::{DepthStateManager, StencilStateManager};
use super::version::OpenGlVersion;
use super::viewport::ViewportManager;

/// Счетчик уникальных идентификатов контекстов OpenGL
static OPENGL_NEXT_CONTEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Уникальный идентификатор контекста OpenGL
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OpenGlContextId(u64);
impl OpenGlContextId {
    /// Создать новый уникальный идентификатор контекста OpenGL
    pub fn next() -> Self {
        Self(OPENGL_NEXT_CONTEXT_ID.fetch_add(1, Ordering::Relaxed))
    }
}

/// Типы объектов для отложенного удаления
pub enum OpenGlGarbage {
    /// Шейдер
    Shader(NonZeroU32),
    /// Шейдерная программа
    Program(NonZeroU32),
    /// Объект состояния вершинных буферов (VAO)
    VertexArrayObject(NonZeroU32),
    /// Буфер (VBO/EBO)
    BufferObject(NonZeroU32),
    /// Текстура
    Texture(NonZeroU32),
}

/// Общий хендл для связи ресурса с контекстом
#[derive(Clone, Debug)]
pub struct OpenGlContextHandle {
    /// Идентификатор контекста
    context_id: OpenGlContextId,
    /// Канал для отложенного удаления объектов OpenGL: отправитель
    garbage_producer: Sender<OpenGlGarbage>,
}
impl OpenGlContextHandle {
    /// Получить идентификатор контекста
    pub fn get_context_id(&self) -> OpenGlContextId {
        self.context_id
    }

    /// Запланировать удаление
    pub fn schedule_delete(&self, item: OpenGlGarbage) {
        // Игнорируем ошибку, если контекст уже уничтожен вместе с Receiver
        let _ = self.garbage_producer.send(item);
    }
}

/// Провайдер контекста "OpenGL"
pub trait OpenGlContextProvider {
    /// Является ли этот контекст текущим
    fn is_current(&self) -> bool;
    /// Загрузчик OpenGL
    fn get_proc_address(&self, name: &'static str) -> *const std::ffi::c_void;
}

/// Контекст OpenGL. Может существовать только один контекст на поток.
pub struct OpenGlContext<'native> {
    /// Уникальный идентификатор контекста
    id: OpenGlContextId,
    /// Канал для отложенного удаления объектов OpenGL: отправитель
    garbage_producer: Sender<OpenGlGarbage>,
    /// Канал для отложенного удаления объектов OpenGL: получатель
    garbage_consumer: Receiver<OpenGlGarbage>,
    /// Провайдер нативного контекста OpenGL
    native: &'native dyn OpenGlContextProvider,
    /// Версия OpenGL и ее расширения
    version: OpenGlVersion,
    /// Менеджер шейдерных программ
    program_manager: ProgramManager,
    /// Менеджер флагов состояний OpenGL
    capability_manager: CapabilityManager,
    /// Менеджер области видимости OpenGL
    viewport_manager: ViewportManager,
    /// Менеджер настроек граней OpenGL
    faces_manager: FacesManager,
    /// Менеджер состояния провоцирующей вершины
    provoking_vertex_manager: ProvokingVertexManager,
    /// Отладочный callback, принадлежащий этому native-контексту
    debug_logger: Option<DebugLogger>,
    /// Менеджер ошибок OpenGL
    errors_manager: ErrorsManager,
    /// Менеджер текущих настроек буфера трафарета
    stencil_state_manager: StencilStateManager,
    /// Менеджер текущих настроек теста глубины
    depth_state_manager: DepthStateManager,
    /// "Очиститель" буферов кадра
    frame_buffer_cleaner: FrameBufferCleaner,
    /// Буфер цвета
    color_frame_buffer: ColorFrameBuffer,
    /// Буфер глубины
    depth_frame_buffer: DepthFrameBuffer,
    /// Буфер трафарета
    stencil_frame_buffer: StencilFrameBuffer,
    /// Менеджер смешивания цветов
    blend_colors_manager: BlendColorsManager,
    /// Ограничения GPU
    limits: Limits,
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
        let (garbage_producer, garbage_consumer) = std::sync::mpsc::channel();

        debug!("Get OpenGL version data...");
        let version = OpenGlVersion::try_from_current_context()?;
        debug!("OpenGL version data received.");

        debug!("Init errors manager...");
        let errors_manager = ErrorsManager::from_current_context();
        debug!("Errors manager initialized.");

        debug!("Init capabilities manager...");
        let mut capability_manager = CapabilityManager::new(true);
        debug!("Capabilities manager initialized.");

        debug!("Init viewport manager...");
        let viewport_manager = ViewportManager::from_current_context();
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

        debug!("Init shader program manager...");
        let program_manager = ProgramManager::new();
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

        Ok(OpenGlContext {
            id,
            garbage_producer,
            garbage_consumer,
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
            debug_logger: None,
        })
    }

    /// Получить идентификатор контекста
    pub fn get_id(&self) -> OpenGlContextId {
        self.id
    }

    /// Получить хендл контекста для связи с ресурсами
    pub fn get_handle(&self) -> OpenGlContextHandle {
        OpenGlContextHandle {
            context_id: self.id,
            garbage_producer: self.garbage_producer.clone(),
        }
    }

    /// Очистить очередь отложенного удаления (вызывать, когда контекст активен)
    pub fn flush_deletions(&mut self) -> SimpleResult<()> {
        self.ensure_current()?;
        while let Ok(item) = self.garbage_consumer.try_recv() {
            unsafe {
                match item {
                    OpenGlGarbage::Shader(id) => gl::DeleteShader(id.get()),
                    OpenGlGarbage::Program(id) => gl::DeleteProgram(id.get()),
                    OpenGlGarbage::VertexArrayObject(id) => gl::DeleteVertexArrays(1, &id.get()),
                    OpenGlGarbage::BufferObject(id) => gl::DeleteBuffers(1, &id.get()),
                    OpenGlGarbage::Texture(id) => gl::DeleteTextures(1, &id.get()),
                }
            }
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

    /// Проверить, что полученный идентификатор контекста равен идентификатору этого контекста, иначе вернуть ошибку
    pub fn ensure_same(&self, id: OpenGlContextId) -> SimpleResult<()> {
        if self.id != id {
            Err(simple_error!(
                "Context id mismatch: expected {}, got {}",
                self.id.0,
                id.0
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

    /// Получить менеджер флагов состояний для чтения
    pub fn get_capability_manager(&self) -> &CapabilityManager {
        &self.capability_manager
    }

    /// Получить менеджер флагов состояний для записи
    pub fn get_capability_manager_mut(&mut self) -> &mut CapabilityManager {
        &mut self.capability_manager
    }

    /// Получить менеджер шейдерных программ для чтения
    pub fn get_program_manager(&self) -> &ProgramManager {
        &self.program_manager
    }

    /// Получить менеджер шейдерных программ для записи
    pub fn get_program_manager_mut(&mut self) -> &mut ProgramManager {
        &mut self.program_manager
    }

    /// Получить менеджер области видимости для чтения
    pub fn get_viewport_manager(&self) -> &ViewportManager {
        &self.viewport_manager
    }

    /// Получить менеджер области видимости для записи
    pub fn get_viewport_manager_mut(&mut self) -> &mut ViewportManager {
        &mut self.viewport_manager
    }

    /// Получить менеджер настроек граней для чтения
    pub fn get_faces_manager(&self) -> &FacesManager {
        &self.faces_manager
    }

    /// Получить менеджер настроек граней для записи
    pub fn get_faces_manager_mut(&mut self) -> &mut FacesManager {
        &mut self.faces_manager
    }

    /// Получить менеджер состояния провоцирующей вершины для чтения
    pub fn get_provoking_vertex_manager(&self) -> &ProvokingVertexManager {
        &self.provoking_vertex_manager
    }

    /// Получить менеджер состояния провоцирующей вершины для записи
    pub fn get_provoking_vertex_manager_mut(&mut self) -> &mut ProvokingVertexManager {
        &mut self.provoking_vertex_manager
    }

    /// Получить ограничения GPU для чтения (запись не имеет смысла)
    pub fn get_limits(&self) -> &Limits {
        &self.limits
    }

    /// Получить менеджер ошибок OpenGL
    pub fn get_errors_manager(&self) -> &ErrorsManager {
        &self.errors_manager
    }

    /// Получить менеджер текущих настроек буфера трафарета для чтения
    pub fn get_stencil_state_manager(&self) -> &StencilStateManager {
        &self.stencil_state_manager
    }

    /// Получить менеджер текущих настроек буфера трафарета для записи
    pub fn get_stencil_state_manager_mut(&mut self) -> &mut StencilStateManager {
        &mut self.stencil_state_manager
    }

    /// Получить менеджер текущих настроек теста глубины для чтения
    pub fn get_depth_state_manager(&self) -> &DepthStateManager {
        &self.depth_state_manager
    }

    /// Получить менеджер текущих настроек теста глубины для записи
    pub fn get_depth_state_manager_mut(&mut self) -> &mut DepthStateManager {
        &mut self.depth_state_manager
    }

    /// Получить данные о версии OpenGL
    pub fn get_version(&self) -> &OpenGlVersion {
        &self.version
    }

    /// Получить "очиститель" экранных буферов
    pub fn get_frame_buffer_cleaner(&self) -> &FrameBufferCleaner {
        &self.frame_buffer_cleaner
    }

    /// Получить буфер цвета для чтения
    pub fn get_color_frame_buffer(&self) -> &ColorFrameBuffer {
        &self.color_frame_buffer
    }

    /// Получить буфер цвета для записи
    pub fn get_color_frame_buffer_mut(&mut self) -> &mut ColorFrameBuffer {
        &mut self.color_frame_buffer
    }

    /// Получить буфер глубины для чтения
    pub fn get_depth_frame_buffer(&self) -> &DepthFrameBuffer {
        &self.depth_frame_buffer
    }

    /// Получить буфер глубины для записи
    pub fn get_depth_frame_buffer_mut(&mut self) -> &mut DepthFrameBuffer {
        &mut self.depth_frame_buffer
    }

    /// Получить буфер трафарета для чтения
    pub fn get_stencil_frame_buffer(&self) -> &StencilFrameBuffer {
        &self.stencil_frame_buffer
    }

    /// Получить буфер трафарета для записи
    pub fn get_stencil_frame_buffer_mut(&mut self) -> &mut StencilFrameBuffer {
        &mut self.stencil_frame_buffer
    }

    /// Получить менеджер смешивания цветов для чтения
    pub fn get_blend_colors_manager(&self) -> &BlendColorsManager {
        &self.blend_colors_manager
    }

    /// Получить менеджер смешивания цветов для записи
    pub fn get_blend_colors_manager_mut(&mut self) -> &mut BlendColorsManager {
        &mut self.blend_colors_manager
    }
}

impl Drop for OpenGlContext<'_> {
    fn drop(&mut self) {
        if self.native.is_current() {
            let flush = self.flush_deletions();
            if let Err(err) = flush {
                log::error!("Failed to flush OpenGL deletions on context drop: {}", err);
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
