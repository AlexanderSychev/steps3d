//! Контекст OpenGL

// Импортируем внешние библиотеки
use log::debug;
use simple_error::{SimpleResult, simple_error};

// Импортируем менеджеры
use super::capability::CapabilityManager;
use super::faces::FacesManager;
use super::limits::Limits;
use super::log::{DebugLogger, attach_log};
use super::provoking_vertex::ProvokingVertexManager;
use super::shader::ProgramManager;
use super::version::{Extension, OpenGlVersion};
use super::viewport::ViewportManager;

/// Провайдер контекста "OpenGL"
pub trait OpenGlContextProvider {
    /// Является ли этот контекст текущим
    fn is_current(&self) -> bool;
    /// Загрузчик OpenGL
    fn get_proc_address(&self, name: &'static str) -> *const std::ffi::c_void;
}

/// Контекст OpenGL. Может существовать только один контекст на поток.
pub struct OpenGlContext<'native> {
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

        debug!("Get OpenGL version data...");
        let version = OpenGlVersion::try_from_current_context()?;
        debug!("OpenGL version data received.");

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

        debug!("Get GPU limits...");
        let limits = Limits::try_from_current_context()?;
        debug!("GPU limits received.");

        Ok(OpenGlContext {
            native,
            version,
            program_manager: ProgramManager::new(),
            capability_manager,
            viewport_manager,
            faces_manager,
            provoking_vertex_manager,
            limits,
            debug_logger: None,
        })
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

        let major = self.version.get_major();
        let major = self.version.get_minor();
        let a = self.version.has_extension(&Extension::KhrDebug);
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
    pub fn limits(&self) -> &Limits {
        &self.limits
    }
}

impl Drop for OpenGlContext<'_> {
    fn drop(&mut self) {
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
