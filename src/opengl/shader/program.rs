//! Шейдерная программа

use super::super::context::OpenGlContext;
use super::super::handles::{ShaderId, ShaderProgramDescriptor, ShaderProgramId};
use super::super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::shader_object::Shader;
use super::uniform::{UniformData, UniformMetadata};
use crate::utils::Rollbacker;
use simple_error::{SimpleResult, simple_error};
use std::num::NonZeroU32;

/// Управляющая структура для шейдерных программ контекста OpenGL.
#[derive(Debug)]
pub struct ProgramManager {
    /// Стек активных программ
    stack: Vec<NonZeroU32>,
}
impl ProgramManager {
    /// Создать менеджер шейдерных программ для текущего контекста OpenGL.
    /// Метод опрашивает GPU на наличие активной шейдерной программы.
    /// Если активная программа есть, она становится текущей в стеке.
    pub(in crate::opengl) fn try_from_current_context() -> SimpleResult<Self> {
        // Запрашиваем активную шейдерную программу
        let mut current_program_raw = 0;
        unsafe {
            gl::GetIntegerv(gl::CURRENT_PROGRAM, &mut current_program_raw);
        }
        let prev_program_raw =
            u32::try_from(current_program_raw).map_err(|err| simple_error!(err.to_string()))?;

        // Если есть активная шейдерная программа, то помещаем ее в стек, как текущую
        let stack = match NonZeroU32::new(prev_program_raw) {
            Some(current_id) => vec![current_id],
            None => vec![],
        };

        Ok(Self { stack })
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
pub struct ProgramBindGuard<'guard, 'native> {
    /// Идентификатор привязанной программы
    program_id: ShaderProgramId,
    /// Ссылка на контекст OpenGL
    context: &'guard mut OpenGlContext<'native>,
    /// Дескриптор шейдерной программы
    descriptor: ShaderProgramDescriptor,
}
impl<'guard, 'native> ProgramBindGuard<'guard, 'native> {
    pub fn try_new(
        context: &'guard mut OpenGlContext<'native>,
        program_id: ShaderProgramId,
    ) -> SimpleResult<Self> {
        context.ensure_current()?;

        let descriptor = context
            .get_handlers_registry()
            .get_shader_programs_mapper()
            .get_native_descriptor_cloned(program_id)
            .ok_or_else(|| simple_error!("Shader program #{:?} not initialized yet", program_id))?;

        context
            .get_program_manager_mut()
            .push_program(descriptor.get_opengl_id())?;

        Ok(Self {
            descriptor,
            context,
            program_id,
        })
    }

    /// Получить общий доступ к контексту, пока программа остаётся привязанной.
    pub fn get_context(&self) -> &OpenGlContext<'native> {
        self.context
    }

    /// Получить изменяемый доступ к контексту (например, для вызова draw_elements)
    pub fn get_context_mut(&mut self) -> &mut OpenGlContext<'native> {
        self.context
    }

    /// Получить идентификатор привязанной программы
    pub fn get_id(&self) -> ShaderProgramId {
        self.program_id
    }

    /// Установить значение **одиночной** uniform-переменной для текущей привязанной программы
    pub fn set_uniform<T: UniformData>(&mut self, name: &str, value: &T) -> SimpleResult<bool> {
        self.context.ensure_current()?;

        let manager = self.context.get_program_manager();
        if !manager.is_bound(self.descriptor.get_opengl_id()) {
            return Err(simple_error!(
                "Shader program #{} is not active",
                self.descriptor.get_opengl_id()
            ));
        }

        // OpenGL может вырезать uniform-переменную (если она не используется, например), поэтому это не считается ошибкой.
        if let Some(&info) = self.descriptor.get_uniform_metadata().get(name) {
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
        if !manager.is_bound(self.descriptor.get_opengl_id()) {
            return Err(simple_error!(
                "Shader program #{} is not active",
                self.descriptor.get_opengl_id()
            ));
        }

        // OpenGL может вырезать uniform-переменную (если она не используется, например), поэтому это не считается ошибкой.
        if let Some(&info) = self.descriptor.get_uniform_metadata().get(name) {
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
}
impl Drop for ProgramBindGuard<'_, '_> {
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
    /// Дескриптор шейдерной программы
    id: ShaderProgramId,
    /// Связь с контекстом OpenGL
    render_producer: RenderQueueCommandProducer,
    /// Дескриптор инициализации шейдера
    init_handle: RenderTaskHandle<SimpleResult<()>>,
}
impl ShaderProgram {
    pub fn try_new_in_context(
        context: &mut OpenGlContext<'_>,
        shaders: &[Shader],
    ) -> SimpleResult<Self> {
        if shaders.is_empty() {
            return Err(simple_error!("Program must contain at least one shader"));
        }
        if shaders
            .iter()
            .any(|shader| shader.get_context_id() != render_producer.get_context_id())
        {
            return Err(simple_error!("All shaders must belong to the same context"));
        }
    }

    /// Создать шейдерную программу
    pub fn try_new(
        render_producer: RenderQueueCommandProducer,
        shaders: &[Shader],
    ) -> SimpleResult<Self> {
        if shaders.is_empty() {
            return Err(simple_error!("Program must contain at least one shader"));
        }
        if shaders
            .iter()
            .any(|shader| shader.get_context_id() != render_producer.get_context_id())
        {
            return Err(simple_error!("All shaders must belong to the same context"));
        }

        let id = ShaderProgramId::next();
        let shaders_ids: Vec<(ShaderId, RenderTaskHandle<SimpleResult<()>>)> = shaders
            .iter()
            .map(|shader| (shader.get_id(), shader.get_init_handle()))
            .collect();

        let init_handle =
            render_producer.publish(move |context: &mut OpenGlContext<'_>| -> SimpleResult<()> {
                // Создаем дескриптор шейдерной программы
                let opengl_id = unsafe { gl::CreateProgram() };
                let opengl_id = NonZeroU32::new(opengl_id)
                    .ok_or_else(|| simple_error!("Failed to create shader program"))?;

                // "Shortcut" для удаления программы при ошибках
                let mut rollbacker = Rollbacker::new();
                rollbacker.add_step(move || unsafe {
                    gl::DeleteProgram(opengl_id.get());
                });

                let attach_shader = |shader_id: &ShaderId| -> SimpleResult<()> {
                    let maybe_shader_opengl_id = context
                        .get_handlers_registry()
                        .get_shaders_mapper()
                        .get_native_descriptor(*shader_id);
                    match maybe_shader_opengl_id {
                        Some(shader_opengl_id) => unsafe {
                            gl::AttachShader(opengl_id.get(), shader_opengl_id.get());
                            Ok(())
                        },
                        None => Err(simple_error!(
                            "Shader program #{:?} not initalized",
                            shader_id
                        )),
                    }
                };

                // Добавляем шейдеры в программу
                for (shader_id, init_handle) in &shaders_ids {
                    Shader::try_ensure_initialized(shader_id, init_handle)?;
                    attach_shader(shader_id)?;
                }

                // Линкуем программу
                let mut link_status = 0;
                unsafe {
                    gl::LinkProgram(opengl_id.get());
                    gl::GetProgramiv(opengl_id.get(), gl::LINK_STATUS, &mut link_status);
                }

                // Если линковка не прошла успешно, то получаем ошибку
                if link_status == 0 {
                    let mut log_length = 0;
                    unsafe {
                        gl::GetProgramiv(opengl_id.get(), gl::INFO_LOG_LENGTH, &mut log_length);
                    }
                    let log_capacity = usize::try_from(log_length).map_err(|err| {
                        simple_error!(
                            "Invalid shader program info log length: {}",
                            err.to_string()
                        )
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
                            opengl_id.get(),
                            log_length,
                            &mut written_length,
                            log.as_mut_ptr().cast::<gl::types::GLchar>(),
                        );
                    }
                    let written_length = usize::try_from(written_length)
                        .map_err(|err| {
                            simple_error!(
                                "Invalid written shader program info log length: {}",
                                err.to_string()
                            )
                        })?
                        .min(log.len());
                    let log = String::from_utf8_lossy(&log[..written_length]).into_owned();

                    return Err(simple_error!(log));
                }

                // Открепляем шейдеры от программы
                for (shader_id, _) in &shaders_ids {
                    if let Some(shader_id) = context
                        .get_handlers_registry()
                        .get_shaders_mapper()
                        .get_native_descriptor(*shader_id)
                    {
                        unsafe {
                            gl::DetachShader(opengl_id.get(), shader_id.get());
                        }
                    }
                }

                // Собираем кэш локаций всех активных uniform-переменных
                let uniform_metadata = UniformMetadata::get_for_program(opengl_id)?;

                // Записываем дескриптор в реестр контекста
                context
                    .get_handlers_registry_mut()
                    .get_shader_programs_mapper_mut()
                    .set_native_descriptor(
                        id,
                        ShaderProgramDescriptor::new(opengl_id, uniform_metadata),
                    );

                // Шейдерная программа успешно создалась, ничего откатывать не нужно
                rollbacker.clear();

                Ok(())
            });

        Ok(Self {
            id,
            render_producer,
            init_handle,
        })
    }

    /// Выполнить несколько операций с шейдерной программой за одну "привязку".
    pub fn with_bound<R: Send + Sync + 'static, F>(
        &self,
        callback: F,
    ) -> RenderTaskHandle<SimpleResult<R>>
    where
        F: FnOnce(&mut ProgramBindGuard) -> SimpleResult<R> + Send + 'static,
    {
        let program_id = self.id;
        let init_handle = self.init_handle.clone();
        self.render_producer
            .publish(move |context: &mut OpenGlContext| -> SimpleResult<R> {
                Self::try_ensure_initialized(program_id, init_handle)?;

                let descriptor = context
                    .get_handlers_registry()
                    .get_shader_programs_mapper()
                    .get_native_descriptor_cloned(program_id)
                    .ok_or_else(|| {
                        simple_error!("Shader program #{:?} not initialized yet", program_id)
                    })?;

                context
                    .get_program_manager_mut()
                    .push_program(descriptor.get_opengl_id())?;

                let mut guard = ProgramBindGuard {
                    descriptor,
                    context,
                    program_id,
                };

                callback(&mut guard)
            })
    }

    /// Получить идентификатор программы
    pub fn get_id(&self) -> ShaderProgramId {
        self.id
    }

    /// Получить дескриптор задачи инициализации шейдерной программы
    pub(in crate::opengl) fn get_init_handle(&self) -> RenderTaskHandle<SimpleResult<()>> {
        self.init_handle.clone()
    }

    /// Получить статус инициализации шейдерной программы
    pub fn get_init_status(&self) -> GpuInitStatus {
        GpuInitStatus::from(&self.init_handle)
    }

    /// Проверить, что шейдерная программа инициализирована
    fn try_ensure_initialized(
        program_id: ShaderProgramId,
        init_handle: RenderTaskHandle<SimpleResult<()>>,
    ) -> SimpleResult<()> {
        let result = init_handle.try_get().ok_or_else(|| {
            simple_error!("Shader program #{:?} is not initialized yet", program_id)
        })?;

        result
            .as_ref()
            .map_err(|err| {
                simple_error!(
                    "Shader program #{:?} initialization task failed: {err}",
                    program_id
                )
            })?
            .as_ref()
            .map_err(|err| {
                simple_error!(
                    "Shader program #{:?} initialization failed: {err}",
                    program_id
                )
            })?;
        Ok(())
    }
}
impl Drop for ShaderProgram {
    fn drop(&mut self) {
        let program_id = self.id;
        let _ =
            self.render_producer
                .publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
                    let descriptor = context
                        .get_handlers_registry_mut()
                        .get_shader_programs_mapper_mut()
                        .remove_native_descriptor(program_id);
                    if let Some(descriptor) = descriptor {
                        unsafe {
                            gl::DeleteProgram(descriptor.get_opengl_id().get());
                        }
                    } else {
                        log::error!(
                            "Cannot find OpenGL descriptor for shader program #{:?}",
                            program_id
                        );
                    }

                    Ok(())
                });
    }
}
