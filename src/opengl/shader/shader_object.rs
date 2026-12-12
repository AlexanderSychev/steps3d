//! Базовые типы для шейдеров

use super::super::context::OpenGlContext;
use super::super::handles::OpenGlContextId;
use super::super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::super::typings::impl_gl_enum_traits;
use crate::opengl::ShaderId;
use crate::utils::Rollbacker;
use simple_error::{SimpleResult, simple_error};
use std::fs::read_to_string;
use std::num::NonZeroU32;
use std::path::Path;
use strum::FromRepr;

/// Тип шейдера
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr)]
#[repr(u32)]
pub enum ShaderType {
    /// Вычислительный шейдер
    ComputeShader = gl::COMPUTE_SHADER,
    /// Вершинный шейдер
    VertexShader = gl::VERTEX_SHADER,
    /// Шейдер управления тесселяцией
    TessControlShader = gl::TESS_CONTROL_SHADER,
    /// Шейдер оценки тесселяции
    TessEvaluationShader = gl::TESS_EVALUATION_SHADER,
    /// Геометрический шейдер
    GeometryShader = gl::GEOMETRY_SHADER,
    /// Фрагментный шейдер
    FragmentShader = gl::FRAGMENT_SHADER,
}
impl_gl_enum_traits!(ShaderType);

/// Шейдер
#[derive(Debug)]
pub struct Shader {
    /// Дескриптор шейдера
    id: ShaderId,
    /// Связь с контекстом OpenGL
    render_producer: RenderQueueCommandProducer,
    /// Дескриптор инициализации шейдера
    init_handle: RenderTaskHandle<SimpleResult<()>>,
}
impl Shader {
    /// Создать шейдер из текстового файла
    pub fn try_new_from_file<P: AsRef<Path>>(
        render_producer: RenderQueueCommandProducer,
        shader_type: ShaderType,
        filepath: P,
    ) -> SimpleResult<Self> {
        let source = read_to_string(filepath).map_err(|err| simple_error!(err.to_string()))?;
        Self::try_new_from_source(render_producer, shader_type, &source)
    }

    /// Создать шейдер из исходного кода
    pub fn try_new_from_source(
        render_producer: RenderQueueCommandProducer,
        shader_type: ShaderType,
        source: &str,
    ) -> SimpleResult<Self> {
        let id = ShaderId::next();

        let source_len = i32::try_from(source.len())
            .map_err(|err| simple_error!("Source code length overflow: {err}"))?;
        let source = String::from(source);
        let init_handle =
            render_producer.publish(move |context: &mut OpenGlContext<'_>| -> SimpleResult<()> {
                let opengl_id = unsafe { gl::CreateShader(shader_type as u32) };
                let opengl_id = NonZeroU32::new(opengl_id)
                    .ok_or_else(|| simple_error!("Failed to create shader"))?;

                let mut rollbacker = Rollbacker::new();

                // "Shortcut" для удаления шейдера при ошибках
                rollbacker.add_step(move || unsafe { gl::DeleteShader(opengl_id.get()) });

                // Загружаем исходный код
                let source_ptr = source.as_ptr().cast::<gl::types::GLchar>();
                unsafe {
                    gl::ShaderSource(opengl_id.get(), 1, &source_ptr, &source_len);
                }

                // Компилируем шейдер
                let mut compile_status = 0;
                unsafe {
                    gl::CompileShader(opengl_id.get());
                    gl::GetShaderiv(opengl_id.get(), gl::COMPILE_STATUS, &mut compile_status);
                }

                // Если компиляция не прошла успешно, то получаем ошибку
                if compile_status == 0 {
                    let mut log_length = 0;
                    unsafe {
                        gl::GetShaderiv(opengl_id.get(), gl::INFO_LOG_LENGTH, &mut log_length);
                    }
                    let log_capacity = usize::try_from(log_length).map_err(|err| {
                        simple_error!(
                            "Invalid shader info log length: {}. {}",
                            log_length,
                            err.to_string()
                        )
                    })?;
                    if log_capacity == 0 {
                        return Err(simple_error!("Failed to compile shader for unknown reason"));
                    }

                    let mut log = vec![0u8; log_capacity];
                    let mut written_length = 0;
                    unsafe {
                        gl::GetShaderInfoLog(
                            opengl_id.get(),
                            log_length,
                            &mut written_length,
                            log.as_mut_ptr().cast::<gl::types::GLchar>(),
                        );
                    }

                    let written_length = usize::try_from(written_length)
                        .map_err(|err| {
                            simple_error!(
                                "Invalid written shader info log length: {}",
                                err.to_string()
                            )
                        })?
                        .min(log.len());
                    let log = String::from_utf8_lossy(&log[..written_length]).into_owned();

                    return Err(simple_error!(log));
                }

                // Связываем дескрипторы шейдеров
                context
                    .get_handlers_registry_mut()
                    .get_shaders_mapper_mut()
                    .set_native_descriptor(id, opengl_id);

                rollbacker.clear();

                Ok(())
            });

        Ok(Self {
            id,
            render_producer,
            init_handle,
        })
    }

    /// Получить идентификатор контекста OpenGL
    pub fn get_context_id(&self) -> OpenGlContextId {
        self.render_producer.get_context_id()
    }

    /// Получить идентификатор шейдера
    pub fn get_id(&self) -> ShaderId {
        self.id
    }

    /// Получить состояние инициализации шейдера
    pub(super) fn get_init_handle(&self) -> RenderTaskHandle<SimpleResult<()>> {
        self.init_handle.clone()
    }

    /// Получить статус инициализации шейдера
    pub fn get_init_status(&self) -> GpuInitStatus {
        GpuInitStatus::from(&self.init_handle)
    }

    /// Проверить, что шейдер инициализирован
    pub(super) fn try_ensure_initialized(
        shader_id: &ShaderId,
        init_handle: &RenderTaskHandle<SimpleResult<()>>,
    ) -> SimpleResult<()> {
        let result = init_handle
            .try_get()
            .ok_or_else(|| simple_error!("Shader #{:?} is not initialized yet", shader_id))?;

        result
            .as_ref()
            .map_err(|err| {
                simple_error!("Shader #{:?} initialization task failed: {err}", shader_id)
            })?
            .as_ref()
            .map_err(|err| simple_error!("Shader #{:?} initialization failed: {err}", shader_id))?;
        Ok(())
    }
}
impl Drop for Shader {
    fn drop(&mut self) {
        let id = self.id;
        self.render_producer
            .publish(move |context: &mut OpenGlContext<'_>| -> SimpleResult<()> {
                let maybe_opengl_id = context
                    .get_handlers_registry_mut()
                    .get_shaders_mapper_mut()
                    .remove_native_descriptor(id);
                if let Some(opengl_id) = maybe_opengl_id {
                    unsafe {
                        gl::DeleteShader(opengl_id.get());
                    }
                }
                Ok(())
            });
    }
}
