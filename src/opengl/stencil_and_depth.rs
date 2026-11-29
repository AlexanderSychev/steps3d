//! Буфер трафарета и тест глубины

use super::typings::impl_gl_enum_traits;
use strum::FromRepr;

/// Операции сравнения для трафарета и теста глубины
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr, Default)]
#[repr(u32)]
pub enum CompareOperation {
    /// Тест никогда не выполнен
    Never = gl::NEVER,
    /// Тест всегда выполнен (значение по-умолчанию)
    #[default]
    Always = gl::ALWAYS,
    /// Тест выполнен, если эталонное значение равно значению в буфере
    Equal = gl::EQUAL,
    /// Тест выполнен, если эталонное значение не равно значению в буфере
    NotEqual = gl::NOTEQUAL,
    /// Тест выполнен, если эталонное значение меньше значения в буфере
    Less = gl::LESS,
    /// Тест выполнен, если эталонное значение меньше или равно значению в буфере
    LessEqual = gl::LEQUAL,
    /// Тест выполнен, если эталонное значение больше значения в буфере
    Greater = gl::GREATER,
    /// Тест выполнен, если эталонное значение больше или равно значению в буфере
    GreaterEqual = gl::GEQUAL,
}

#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr, Default)]
#[repr(u32)]
pub enum StencilOperation {
    /// Оставляет значение в буфере трафарета без изменений (значение по-умолчанию)
    #[default]
    Keep = gl::KEEP,
    /// Обнуляет значение в буфере трафарета
    Zero = gl::ZERO,
    /// Заменяет значение в буфере трафарета эталонным значением
    Replace = gl::REPLACE,
    /// Инкрементирует значение в буфере трафарета с насыщением
    Incr = gl::INCR,
    /// Инкрементирует значение в буфере трафарета с заворачиванием
    IncrWrap = gl::INCR_WRAP,
    /// Декрементирует значение в буфере трафарета с насыщением
    Decr = gl::DECR,
    /// Декрементирует значение в буфере трафарета с заворачиванием
    DecrWrap = gl::DECR_WRAP,
    /// Инвертирует биты значения в буфере трафарета
    Invert = gl::INVERT,
}

impl_gl_enum_traits!(CompareOperation, StencilOperation);

/// Состояние настройки буфера трафарета
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq)]
pub struct StencilState {
    /// Функция сравнения для теста трафарета
    pub compare: CompareOperation,
    /// Эталонное значение для теста трафарета
    pub reference: i32,
    /// Маска чтения (применяется к эталону и значению в буфере при сравнении)
    pub read_mask: u8,
    /// Маска записи (определяет, какие биты можно изменять в буфере)
    pub write_mask: u8,
    /// Операция при провале теста трафарета
    pub on_stencil_fail: StencilOperation,
    /// Операция при провале теста глубины
    pub on_depth_fail: StencilOperation,
    /// Операция при успешном прохождении обоих тестов
    pub on_pass: StencilOperation,
}
impl Default for StencilState {
    /// Дефолтные значения строго по спецификации OpenGL
    fn default() -> Self {
        Self::new()
    }
}
impl StencilState {
    /// Начать настройку с дефолтных значений OpenGL
    pub const fn new() -> Self {
        Self {
            compare: CompareOperation::Always,
            reference: 0,
            read_mask: 0xFF,  // В OpenGL по умолчанию все биты активны (1)
            write_mask: 0xFF, // В OpenGL по умолчанию запись разрешена во все биты
            on_stencil_fail: StencilOperation::Keep,
            on_depth_fail: StencilOperation::Keep,
            on_pass: StencilOperation::Keep,
        }
    }

    /// Настроить функцию сравнения (аналог glStencilFunc)
    pub const fn with_func(
        mut self,
        compare: CompareOperation,
        reference: i32,
        read_mask: u8,
    ) -> Self {
        self.compare = compare;
        self.reference = reference;
        self.read_mask = read_mask;
        self
    }

    /// Настроить действия при прохождении/провале тестов (аналог glStencilOp)
    pub const fn with_ops(
        mut self,
        on_stencil_fail: StencilOperation,
        on_depth_fail: StencilOperation,
        on_pass: StencilOperation,
    ) -> Self {
        self.on_stencil_fail = on_stencil_fail;
        self.on_depth_fail = on_depth_fail;
        self.on_pass = on_pass;
        self
    }

    /// Установить маску записи (аналог glStencilMask)
    pub const fn with_write_mask(mut self, write_mask: u8) -> Self {
        self.write_mask = write_mask;
        self
    }
}

/// Менеджер текущих настроек буфера трафарета
#[derive(Debug)]
pub struct StencilStateManager {
    /// Текущие настройки буфера трафарета
    state: StencilState,
}
impl StencilStateManager {
    pub(in crate::opengl) fn from_current_context() -> Self {
        Self {
            state: StencilState::new(),
        }
    }

    /// Получить текущие настройки буфера трафарета
    pub fn get_state(&self) -> StencilState {
        self.state
    }

    /// Изменить текущие настройки буфера трафарета
    pub fn set_state(&mut self, state: StencilState) {
        if self.state != state {
            unsafe {
                gl::StencilFunc(
                    self.state.compare as u32,
                    self.state.reference,
                    self.state.read_mask as u32,
                );
                gl::StencilOp(
                    self.state.on_stencil_fail as u32,
                    self.state.on_depth_fail as u32,
                    self.state.on_pass as u32,
                );
                gl::StencilMask(self.state.write_mask as u32);
            }
            self.state = state;
        }
    }
}

/// Состояние настройки теста глубины (Depth Test)
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq)]
pub struct DepthState {
    /// Функция сравнения глубин (аналог glDepthFunc)
    pub compare: CompareOperation,
    /// Разрешена ли запись в буфер глубины (аналог glDepthMask)
    pub write_enabled: bool,
}
impl Default for DepthState {
    /// Дефолтные значения строго по спецификации OpenGL
    fn default() -> Self {
        Self::new()
    }
}
impl DepthState {
    /// Начать настройку с дефолтных значений OpenGL
    pub const fn new() -> Self {
        Self {
            // В OpenGL по умолчанию используется GL_LESS, а не GL_ALWAYS
            compare: CompareOperation::Less,
            // Запись в буфер глубины по умолчанию включена (GL_TRUE)
            write_enabled: true,
        }
    }

    /// Задать функцию сравнения глубин (аналог glDepthFunc)
    pub const fn with_compare(mut self, compare: CompareOperation) -> Self {
        self.compare = compare;
        self
    }

    /// Разрешить или запретить запись в буфер глубины (аналог glDepthMask)
    pub const fn with_write(mut self, enabled: bool) -> Self {
        self.write_enabled = enabled;
        self
    }
}

/// Менеджер текущих настроек теста глубины
#[derive(Debug)]
pub struct DepthStateManager {
    state: DepthState,
}
impl DepthStateManager {
    pub(in crate::opengl) fn from_current_context() -> Self {
        Self {
            state: DepthState::new(),
        }
    }

    /// Получить текущие настройки теста глубины
    pub fn get_state(&self) -> DepthState {
        self.state
    }

    /// Изменить текущие настройки теста глубины
    pub fn set_state(&mut self, state: DepthState) {
        if self.state != state {
            let mask = if self.state.write_enabled {
                gl::TRUE
            } else {
                gl::FALSE
            };
            unsafe {
                gl::DepthFunc(self.state.compare as u32);
                gl::DepthMask(mask);
            }
            self.state = state;
        }
    }
}
