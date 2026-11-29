//! Шейдерная программа

use super::super::context::OpenGlContext;
use super::shader_object::Shader;
use super::uniform::UniformData;
use simple_error::{SimpleResult, simple_error};
use std::collections::HashMap;
use std::num::NonZeroU32;

/// Управляющая структура для шейдерных программ контекста OpenGL.
#[derive(Debug)]
pub struct ProgramManager {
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

/// RAII-гард, гарантирующий строгий LIFO-порядок привязки программ
pub struct ProgramBindGuard<'manager, 'program> {
    manager: &'manager mut ProgramManager,
    program: &'program ShaderProgram,
}

impl<'manager, 'program> ProgramBindGuard<'manager, 'program> {
    /// Установить значение uniform-переменной для текущей привязанной программы
    pub fn set_uniform<T: UniformData>(&mut self, name: &str, value: &T) {
        if let Some(&location) = self.program.uniform_locations.get(name) {
            value.set_uniform_value(location);
        }
    }

    /// Вложенная привязка другой шейдерной программы поверх текущей
    pub fn bind<'next_prog>(
        &mut self,
        program: &'next_prog ShaderProgram,
    ) -> SimpleResult<ProgramBindGuard<'_, 'next_prog>> {
        self.manager.push_program(program.opengl_id)?;
        Ok(ProgramBindGuard {
            manager: self.manager,
            program,
        })
    }
}

impl Drop for ProgramBindGuard<'_, '_> {
    fn drop(&mut self) {
        self.manager.pop_program();
    }
}

/// Шейдерная программа
#[derive(Debug, Eq, PartialEq)]
pub struct ShaderProgram {
    /// Идентификатор программы в OpenGL
    opengl_id: NonZeroU32,
    /// Кэш позиций активных uniform-переменных (имя -> location)
    uniform_locations: HashMap<String, i32>,
}
impl ShaderProgram {
    /// Собрать словарь всех активных uniform-переменных после линковки программы
    fn collect_uniform_locations(program_id: NonZeroU32) -> SimpleResult<HashMap<String, i32>> {
        let mut active_uniforms = 0;
        let mut max_name_len = 0;
        unsafe {
            gl::GetProgramiv(program_id.get(), gl::ACTIVE_UNIFORMS, &mut active_uniforms);
            gl::GetProgramiv(
                program_id.get(),
                gl::ACTIVE_UNIFORM_MAX_LENGTH,
                &mut max_name_len,
            );
        }

        if active_uniforms <= 0 || max_name_len <= 0 {
            return Ok(HashMap::new());
        }

        let count = usize::try_from(active_uniforms)
            .map_err(|_| simple_error!("Invalid active uniforms count: {active_uniforms}"))?;
        let buf_len = usize::try_from(max_name_len)
            .map_err(|_| simple_error!("Invalid uniform max name length: {max_name_len}"))?;

        let mut locations = HashMap::with_capacity(count);
        let mut name_buf = vec![0u8; buf_len];

        for index in 0..count as u32 {
            let mut written_len = 0;
            let mut size = 0;
            let mut uniform_type = 0;

            unsafe {
                gl::GetActiveUniform(
                    program_id.get(),
                    index,
                    max_name_len,
                    &mut written_len,
                    &mut size,
                    &mut uniform_type,
                    name_buf.as_mut_ptr().cast::<gl::types::GLchar>(),
                );
            }

            let written_len = usize::try_from(written_len)
                .unwrap_or(0)
                .min(name_buf.len());
            let name_slice = &name_buf[..written_len];

            // Для массивов в GLSL драйвер может вернуть имя вида "lights[0]".
            // Если нужно обращаться и по "lights", и по "lights[0]", сохраняем оба ключа.
            let name = String::from_utf8_lossy(name_slice).into_owned();
            let location = unsafe {
                gl::GetUniformLocation(
                    program_id.get(),
                    name_buf.as_ptr().cast::<gl::types::GLchar>(),
                )
            };

            if location >= 0 {
                if let Some(base_name) = name.strip_suffix("[0]") {
                    locations.insert(base_name.to_owned(), location);
                }
                locations.insert(name, location);
            }
        }

        Ok(locations)
    }

    /// Создать шейдерную программу
    pub fn try_new(shaders: &[Shader]) -> SimpleResult<Self> {
        if shaders.is_empty() {
            return Err(simple_error!("Program must contain at least one shader"));
        }

        // Создаем дескриптор шейдерной программы
        let opengl_id = unsafe { gl::CreateProgram() };
        let opengl_id = NonZeroU32::new(opengl_id)
            .ok_or_else(|| simple_error!("Failed to create shader program"))?;

        // Создаем объект шейдерной программы (автоматически удалит ее при ошибке)
        let mut result = Self {
            opengl_id,
            uniform_locations: HashMap::new(),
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
        result.uniform_locations = Self::collect_uniform_locations(result.opengl_id)?;

        Ok(result)
    }

    /// Первичная привязка программы через менеджер
    pub fn bind<'manager, 'program>(
        &'program self,
        context: &'manager mut OpenGlContext,
    ) -> SimpleResult<ProgramBindGuard<'manager, 'program>> {
        let manager = context.get_program_manager_mut();
        manager.push_program(self.opengl_id)?;
        Ok(ProgramBindGuard {
            manager,
            program: self,
        })
    }

    /// Установить значение uniform-переменной (создаёт временный гард на время вызова)
    pub fn set_uniform<T: UniformData>(
        &self,
        context: &mut OpenGlContext,
        name: &str,
        value: &T,
    ) -> SimpleResult<()> {
        let mut guard = self.bind(context)?;
        guard.set_uniform(name, value);
        Ok(())
    }
}
impl Drop for ShaderProgram {
    fn drop(&mut self) {
        unsafe {
            gl::DeleteProgram(self.opengl_id.get());
        }
    }
}
