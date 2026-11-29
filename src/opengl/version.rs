//! Версия OpenGL и ее расширения

use simple_error::{SimpleResult, simple_error};
use std::ffi::CStr;
use std::str::FromStr;
use strum::EnumString;

/// Расширения OpenGL
#[derive(Debug, EnumString, Clone, PartialEq, Eq)]
pub enum Extension {
    /// Расширение "KHR_debug" (отладочные логи)
    #[strum(serialize = "GL_KHR_debug")]
    KhrDebug,
    /// Расширение "ARB_vertex_attrib_64bit" (64-битные атрибуты вершин)
    #[strum(serialize = "GL_ARB_vertex_attrib_64bit")]
    ArbVertexAttrib64Bit,
    /// Неизвестное расширение: содержит оригинальное строковое название.
    /// В OpenGL больше 500 расширений, инварианты будем добавлять только по необходимости.
    #[strum(default)]
    Unknown(String),
}

/// Данные о версии OpenGL
pub struct OpenGlVersion {
    /// Мажорная версия
    major: u32,
    /// Минорная версия
    minor: u32,
    /// Доступные расширения
    extensions: Vec<Extension>,
}
impl OpenGlVersion {
    /// Получить данные о версии из текущего контекста OpenGL
    pub(in crate::opengl) fn try_from_current_context() -> SimpleResult<Self> {
        // Получаем версию OpenGL
        let (mut major_raw, mut minor_raw) = (0, 0);
        unsafe {
            gl::GetIntegerv(gl::MAJOR_VERSION, &mut major_raw);
            gl::GetIntegerv(gl::MINOR_VERSION, &mut minor_raw);
        }
        let major = u32::try_from(major_raw).map_err(|err| simple_error!(err.to_string()))?;
        let minor = u32::try_from(minor_raw).map_err(|err| simple_error!(err.to_string()))?;

        // Получаем список доступных расширений
        let mut num_extensions = 0;
        unsafe {
            gl::GetIntegerv(gl::NUM_EXTENSIONS, &mut num_extensions);
        }
        let extensions_capacity =
            usize::try_from(num_extensions).map_err(|err| simple_error!(err.to_string()))?;
        let extensions = if extensions_capacity > 0 {
            let mut extensions = Vec::with_capacity(extensions_capacity);

            for i in 0..num_extensions {
                // GetStringi возвращает сырой указатель *const GLubyte (C-строку)
                let name_ptr = unsafe { gl::GetStringi(gl::EXTENSIONS, i as u32) };
                if name_ptr.is_null() {
                    continue;
                }

                // Безопасно преобразуем указатель в Rust-строку &str
                unsafe {
                    if let Ok(c_str) =
                        CStr::from_ptr(name_ptr as *const std::os::raw::c_char).to_str()
                    {
                        // 3. Преобразуем строку в наше перечисление Extension
                        let Ok(ext) = Extension::from_str(c_str);
                        extensions.push(ext);
                    }
                }
            }

            extensions
        } else {
            vec![]
        };

        Ok(Self {
            major,
            minor,
            extensions,
        })
    }

    /// Получить мажорную версию OpenGL
    pub fn get_major(&self) -> u32 {
        self.major
    }

    /// Получить мажорную версию OpenGL
    pub fn get_minor(&self) -> u32 {
        self.minor
    }

    /// Проверить наличие расширения
    pub fn has_extension(&self, extension: &Extension) -> bool {
        self.extensions.contains(extension)
    }
}
