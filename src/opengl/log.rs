//! Подсистема логгирования для OpenGL

use super::capability::{Capability, CapabilityManager};
use super::typings::impl_gl_enum_traits;
use super::version::{Extension, OpenGlVersion};
use simple_error::SimpleResult;
use std::{
    marker::PhantomData,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    sync::Arc,
};
use strum::FromRepr;

/// Тип сообщения логгера OpenGL
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr)]
#[repr(u32)]
pub enum DebugLogMessageType {
    DebugTypeError = gl::DEBUG_TYPE_ERROR,
    DebugTypeDeprecatedBehavior = gl::DEBUG_TYPE_DEPRECATED_BEHAVIOR,
    DebugTypeUndefinedBehavior = gl::DEBUG_TYPE_UNDEFINED_BEHAVIOR,
    DebugTypePortability = gl::DEBUG_TYPE_PORTABILITY,
    DebugTypePerformance = gl::DEBUG_TYPE_PERFORMANCE,
    DebugTypeMarker = gl::DEBUG_TYPE_MARKER,
    DebugTypePushGroup = gl::DEBUG_TYPE_PUSH_GROUP,
    DebugTypePopGroup = gl::DEBUG_TYPE_POP_GROUP,
    DebugTypeOther = gl::DEBUG_TYPE_OTHER,
}

/// Источник сообщения логгера OpenGL
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr)]
#[repr(u32)]
pub enum DebugLogSource {
    DebugSourceApi = gl::DEBUG_SOURCE_API,
    DebugSourceWindowSystem = gl::DEBUG_SOURCE_WINDOW_SYSTEM,
    DebugSourceShaderCompiler = gl::DEBUG_SOURCE_SHADER_COMPILER,
    DebugSourceThirdParty = gl::DEBUG_SOURCE_THIRD_PARTY,
    DebugSourceApplication = gl::DEBUG_SOURCE_APPLICATION,
    DebugSourceOther = gl::DEBUG_SOURCE_OTHER,
}

/// Уровень сообщения логгера OpenGL
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr)]
#[repr(u32)]
pub enum DebugLogSeverity {
    DebugSeverityHigh = gl::DEBUG_SEVERITY_HIGH,
    DebugSeverityMedium = gl::DEBUG_SEVERITY_MEDIUM,
    DebugSeverityLow = gl::DEBUG_SEVERITY_LOW,
    DebugSeverityNotification = gl::DEBUG_SEVERITY_NOTIFICATION,
}

impl_gl_enum_traits!(DebugLogMessageType, DebugLogSource, DebugLogSeverity);

/// Коллбэк для сообщений логгера OpenGL.
type LogCallback = dyn Fn(DebugLogSource, DebugLogMessageType, u32, DebugLogSeverity, &str)
    + Send
    + Sync
    + 'static;

/// Владение зарегистрированным OpenGL callback'ом.
///
/// Экземпляр следует держать, пока нужен логгер, и уничтожать при текущем
/// контексте OpenGL, в котором он был создан. Пока guard жив, не устанавливайте
/// другой `DebugMessageCallback` в этом контексте.
pub(super) struct DebugLogger {
    _callback_data: Box<Arc<LogCallback>>,
    previous_debug_output: bool,
    previous_synchronous_output: bool,
    attached: bool,
    // OpenGL-контекст привязан к потоку; guard не должен перемещаться между потоками.
    _thread_affinity: PhantomData<Rc<()>>,
}

/// Нативный callback OpenGL. Паника не должна пересекать границу FFI.
extern "system" fn opengl_debug_log(
    source: u32,
    message_type: u32,
    id: u32,
    severity: u32,
    length: i32,
    message: *const i8,
    user_param: *mut std::ffi::c_void,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if user_param.is_null() || length < 0 {
            return;
        }

        // SAFETY: the pointer refers to the boxed Arc kept alive by DebugLogger;
        // synchronous output and the guard's thread affinity protect it until detach.
        let Some(raw_message) = (unsafe { user_param.cast::<Arc<LogCallback>>().as_ref() }) else {
            return;
        };
        // Clone immediately so unregistering the logger cannot invalidate the
        // callback currently being invoked.
        let callback = Arc::clone(raw_message);

        let length = length as usize;
        let bytes = if length == 0 {
            &[]
        } else {
            if message.is_null() {
                return;
            }
            // SAFETY: OpenGL supplies `length` readable bytes for a non-null message.
            unsafe { std::slice::from_raw_parts(message.cast::<u8>(), length) }
        };

        let (Ok(source), Ok(message_type), Ok(severity)) = (
            DebugLogSource::try_from(source),
            DebugLogMessageType::try_from(message_type),
            DebugLogSeverity::try_from(severity),
        ) else {
            return;
        };
        let message = String::from_utf8_lossy(bytes);
        callback(source, message_type, id, severity, &message);
    }));
}

impl DebugLogger {
    /// Снять callback и восстановить прежние флаги в менеджере-владельце.
    pub(super) fn detach(&mut self, capability_manager: &mut CapabilityManager) {
        if !self.attached {
            return;
        }

        unsafe {
            // Синхронный режим гарантирует, что callback не исполняется на
            // другом потоке после снятия регистрации.
            gl::DebugMessageCallback(None, std::ptr::null_mut());
        }

        capability_manager.set_capability(Capability::DebugOutput, self.previous_debug_output);
        capability_manager.set_capability(
            Capability::DebugOutputSynchronous,
            self.previous_synchronous_output,
        );
        self.attached = false;
    }

    /// Дать владение callback-данными при невозможности безопасно снять
    /// регистрацию (например, если native-контекст уже не текущий).
    pub(super) fn leak(self) {
        std::mem::forget(self);
    }
}

/// Зарегистрировать callback отладочных сообщений для владельца OpenGL-контекста.
///
/// OpenGL не предоставляет API для чтения ранее установленного callback, поэтому
/// регистрация заменяет его и требует исключительного владения callback-слотом.
/// Для безопасного владения данными callback принудительно включается синхронный
/// режим. Состояния флагов сохраняются и затем восстанавливаются через переданный
/// менеджер того же контекста.
pub(super) fn attach_log<F>(
    callback: F,
    capability_manager: &mut CapabilityManager,
) -> SimpleResult<DebugLogger>
where
    F: Fn(DebugLogSource, DebugLogMessageType, u32, DebugLogSeverity, &str) + Send + Sync + 'static,
{
    let previous_debug_output = capability_manager.is_capability_enabled(Capability::DebugOutput);
    let previous_synchronous_output =
        capability_manager.is_capability_enabled(Capability::DebugOutputSynchronous);

    // A synchronous callback runs on the thread issuing the GL command, which
    // makes the user-data lifetime manageable by this guard.
    capability_manager.enable(Capability::DebugOutputSynchronous);

    let callback_data: Box<Arc<LogCallback>> = Box::new(Arc::new(callback));
    let user_param = callback_data.as_ref() as *const Arc<LogCallback> as *mut std::ffi::c_void;

    unsafe {
        gl::DebugMessageCallback(Some(opengl_debug_log), user_param);
    }
    capability_manager.enable(Capability::DebugOutput);

    Ok(DebugLogger {
        _callback_data: callback_data,
        previous_debug_output,
        previous_synchronous_output,
        attached: true,
        _thread_affinity: PhantomData,
    })
}

/// Проверить, поддерживаются ли отладочные сообщения OpenGL.
///
/// Требует загруженных функций OpenGL и текущего контекста версии 3.3 или выше.
pub fn supports_debug_output(version: &OpenGlVersion) -> bool {
    let api_supported = (version.get_major(), version.get_minor()) >= (4, 3)
        || version.has_extension(&Extension::KhrDebug);
    api_supported && gl::DebugMessageCallback::is_loaded()
}
