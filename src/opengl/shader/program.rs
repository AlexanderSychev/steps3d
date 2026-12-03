//! Шейдерная программа

use super::super::context::OpenGlContext;
use super::super::queue::RenderQueueCommandProducer;
use super::shader_object::Shader;
use super::uniform::{UniformData, UniformMetadata};
use simple_error::{SimpleResult, simple_error};
use std::collections::HashMap;
use std::num::NonZeroU32;

/// Управляющая структура для шейдерных программ контекста OpenGL.
#[derive(Debug)]
pub struct ProgramManager {
    /// Стек активных программ
    stack: Vec<NonZeroU32>,
}
impl ProgramManager {
    pub(in crate::opengl) fn new() -> Self {
        Self { stack: vec![] }
    }

    pub fn get_bound(&self) -> Option<NonZeroU32> {
        self.stack.last().copied()
    }

    pub fn is_bound(&self, program_id: NonZeroU32) -> bool {
        self.get_bound() == Some(program_id)
    }

    fn push_program(&mut self, program_id: NonZeroU32) -> SimpleResult<()> {
        if self.is_bound(program_id) {
            return Err(simple_error!(
                "Shader program #{} already bound",
                program_id
            ));
        }
        self.stack.push(program_id);
        unsafe {
            gl::UseProgram(program_id.get());
        }
        Ok(())
    }

    fn pop_program(&mut self) {
        self.stack.pop();
        let previous = self.get_bound().map_or(0, NonZeroU32::get);
        unsafe {
            gl::UseProgram(previous);
        }
    }
}

/// RAII-гард, гарантирующий строгий LIFO-порядок привязки программ.
///
/// Нативный OpenGL-контекст, связанный с этим guard, должен оставаться текущим
/// всё время жизни guard. Переключение текущего контекста, пока guard жив, не
/// поддерживается. Если контекст перестанет быть текущим, uniform-операции
/// вернут ошибку, а `Drop` не сможет восстановить стек привязок.
pub struct ProgramBindGuard<'guard, 'native, 'program> {
    /// Связь с контекстом OpenGL
    render_producer: RenderQueueCommandProducer,
    /// Ссылка на контекст OpenGL
    context: &'guard mut OpenGlContext<'native>,
    /// Ссылка на шейдерную программу
    program: &'program ShaderProgram,
}

impl<'guard, 'native, 'program> ProgramBindGuard<'guard, 'native, 'program> {
    /// Получить общий доступ к контексту, пока программа остаётся привязанной.
    pub fn get_context(&self) -> &OpenGlContext<'native> {
        self.context
    }

    /// Установить значение **одиночной** uniform-переменной для текущей привязанной программы
    pub fn set_uniform<T: UniformData>(&mut self, name: &str, value: &T) -> SimpleResult<bool> {
        self.context.ensure_current()?;

        let manager = self.context.get_program_manager();
        if !manager.is_bound(self.program.opengl_id) {
            return Err(simple_error!(
                "Shader program #{} is not active",
                self.program.opengl_id
            ));
        }

        // OpenGL может вырезать uniform-переменную (если она не используется, например), поэтому это не считается ошибкой.
        if let Some(&info) = self.program.uniform_metadata.get(name) {
            if !T::is_compatible_with(info.get_opengl_type()) {
                return Err(simple_error!(
                    "Invalid type of uniform variable \"{}\"",
                    name
                ));
            }
            value.set_uniform_value(info.get_location())?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Установить значения среза для текущей списочной uniform-переменной.
    pub fn set_uniform_data_set<T: UniformData>(
        &mut self,
        name: &str,
        value: &[T],
    ) -> SimpleResult<bool> {
        self.context.ensure_current()?;

        let manager = self.context.get_program_manager();
        if !manager.is_bound(self.program.opengl_id) {
            return Err(simple_error!(
                "Shader program #{} is not active",
                self.program.opengl_id
            ));
        }

        // OpenGL может вырезать uniform-переменную (если она не используется, например), поэтому это не считается ошибкой.
        if let Some(&info) = self.program.uniform_metadata.get(name) {
            let size = value.len();

            // Передачу пустого списка прерываем как "успешную"
            if size == 0 {
                return Ok(true);
            }

            let array_size = usize::try_from(info.get_array_size()).map_err(|err| {
                simple_error!(
                    "Invalid active uniform array size {}: {err}",
                    info.get_array_size()
                )
            })?;

            // Можно передавать меньше ("голову" списка), но не больше.
            if size > array_size {
                return Err(simple_error!(
                    "Invalid data set size: {size} elements. Uniform variable \"{name}\" has only {array_size} active elements."
                ));
            }

            if !T::is_compatible_with(info.get_opengl_type()) {
                return Err(simple_error!("Invalid type of uniform variable \"{name}\""));
            }
            T::set_uniform_values(value, info.get_location())?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Вложенная привязка другой шейдерной программы поверх текущей
    pub fn bind<'next_guard, 'next_prog>(
        &'next_guard mut self,
        program: &'next_prog ShaderProgram,
    ) -> SimpleResult<ProgramBindGuard<'next_guard, 'native, 'next_prog>> {
        self.context
            .ensure_same(program.render_producer.get_context_id())?;
        self.context.ensure_current()?;
        self.context
            .get_program_manager_mut()
            .push_program(program.opengl_id)?;

        Ok(ProgramBindGuard {
            context: &mut *self.context,
            render_producer: self.render_producer.clone(),
            program,
        })
    }
}
impl Drop for ProgramBindGuard<'_, '_, '_> {
    fn drop(&mut self) {
        if self.context.is_current() {
            let manager = self.context.get_program_manager_mut();
            manager.pop_program();
        } else {
            log::error!("Cannot unbind program out of OpenGL context");
        }
    }
}

/// Шейдерная программа
#[derive(Debug)]
pub struct ShaderProgram {
    /// Связь с контекстом OpenGL
    render_producer: RenderQueueCommandProducer,
    /// Идентификатор программы в OpenGL
    opengl_id: NonZeroU32,
    /// Кэшированные метаданные uniform-переменных
    uniform_metadata: HashMap<String, UniformMetadata>,
}
impl ShaderProgram {
    /// Создать шейдерную программу
    pub fn try_new(context: &OpenGlContext, shaders: &[Shader]) -> SimpleResult<Self> {
        context.ensure_current()?;

        if shaders.is_empty() {
            return Err(simple_error!("Program must contain at least one shader"));
        }
        if shaders
            .iter()
            .any(|shader| shader.get_context_id() != context.get_id())
        {
            return Err(simple_error!("All shaders must belong to the same context"));
        }

        // Создаем дескриптор шейдерной программы
        let opengl_id = unsafe { gl::CreateProgram() };
        let opengl_id = NonZeroU32::new(opengl_id)
            .ok_or_else(|| simple_error!("Failed to create shader program"))?;

        // Создаем объект шейдерной программы (автоматически удалит ее при ошибке)
        let mut result = Self {
            opengl_id,
            render_producer: context.take_render_command_producer(),
            uniform_metadata: HashMap::new(),
        };

        // Добавляем шейдеры в программу
        for shader in shaders {
            unsafe {
                gl::AttachShader(result.opengl_id.get(), shader.get_opengl_id().get());
            }
        }

        // Линкуем программу
        let mut link_status = 0;
        unsafe {
            gl::LinkProgram(result.opengl_id.get());
            gl::GetProgramiv(result.opengl_id.get(), gl::LINK_STATUS, &mut link_status);
        }

        // Если линковка не прошла успешно, то получаем ошибку
        if link_status == 0 {
            let mut log_length = 0;
            unsafe {
                gl::GetProgramiv(result.opengl_id.get(), gl::INFO_LOG_LENGTH, &mut log_length);
            }
            let log_capacity = usize::try_from(log_length).map_err(|_| {
                simple_error!("Invalid shader program info log length: {log_length}")
            })?;
            if log_capacity == 0 {
                return Err(simple_error!(
                    "Failed to link shader program for unknown reason"
                ));
            }

            let mut log = vec![0u8; log_capacity];
            let mut written_length = 0;
            unsafe {
                gl::GetProgramInfoLog(
                    result.opengl_id.get(),
                    log_length,
                    &mut written_length,
                    log.as_mut_ptr().cast::<gl::types::GLchar>(),
                );
            }
            let written_length = usize::try_from(written_length)
                .map_err(|_| simple_error!("Invalid written shader program info log length"))?
                .min(log.len());
            let log = String::from_utf8_lossy(&log[..written_length]).into_owned();

            return Err(simple_error!(log));
        }

        // Открепляем шейдеры от программы
        for shader in shaders {
            unsafe {
                gl::DetachShader(result.opengl_id.get(), shader.get_opengl_id().get());
            }
        }

        // Собираем кэш локаций всех активных uniform-переменных
        result.uniform_metadata = UniformMetadata::get_for_program(result.opengl_id)?;

        Ok(result)
    }

    /// Первичная привязка программы через менеджер.
    ///
    /// Нельзя переключать текущий нативный OpenGL-контекст, пока возвращённый
    /// guard не уничтожен.
    pub fn bind<'guard, 'native, 'program>(
        &'program self,
        context: &'guard mut OpenGlContext<'native>,
    ) -> SimpleResult<ProgramBindGuard<'guard, 'native, 'program>> {
        context.ensure_same(self.render_producer.get_context_id())?;
        context.ensure_current()?;
        context
            .get_program_manager_mut()
            .push_program(self.opengl_id)?;

        Ok(ProgramBindGuard {
            context,
            render_producer: self.render_producer.clone(),
            program: self,
        })
    }

    /// Установить значение **одиночной** uniform-переменной.
    /// Создаёт временный гард на время вызова.
    pub fn set_uniform<T: UniformData>(
        &self,
        context: &mut OpenGlContext,
        name: &str,
        value: &T,
    ) -> SimpleResult<bool> {
        let mut guard = self.bind(context)?;
        guard.set_uniform(name, value)
    }

    /// Установить значения среза для списочной uniform-переменной.
    /// Создаёт временный гард на время вызова.
    pub fn set_uniform_data_set<T: UniformData>(
        &self,
        context: &mut OpenGlContext,
        name: &str,
        value: &[T],
    ) -> SimpleResult<bool> {
        let mut guard = self.bind(context)?;
        guard.set_uniform_data_set(name, value)
    }

    /// Выполнить несколько операций с шейдерной программой за одну "привязку".
    ///
    /// На всё время callback нативный OpenGL-контекст должен оставаться текущим.
    pub fn with_bound<R, F>(&self, context: &mut OpenGlContext, callback: F) -> SimpleResult<R>
    where
        F: FnOnce(&Self, &mut OpenGlContext) -> SimpleResult<R>,
    {
        // let mut guard = self.bind(context)?;
        context.ensure_same(self.render_producer.get_context_id())?;
        context.ensure_current()?;
        context
            .get_program_manager_mut()
            .push_program(self.opengl_id)?;
        callback(self, context)
    }
}
impl Drop for ShaderProgram {
    fn drop(&mut self) {
        let opengl_id = self.opengl_id.get();
        self.render_producer.publish(Box::new(
            move |_: &mut OpenGlContext<'_>| -> SimpleResult<()> {
                unsafe {
                    gl::DeleteProgram(opengl_id);
                }
                Ok(())
            },
        ));
    }
}
