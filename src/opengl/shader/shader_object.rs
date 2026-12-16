//! Базовые типы для шейдеров

use super::super::context::OpenGlContext;
use super::super::handles::OpenGlContextId;
use super::super::queue::{RenderCommand, RenderQueueCommandProducer};
use super::super::typings::impl_gl_enum_traits;
use crate::opengl::ShaderId;
use crate::utils::Rollbacker;
use simple_error::{SimpleResult, simple_error};
use std::fs::read_to_string as read_to_string_sync;
use std::num::NonZeroU32;
use std::path::Path;
use strum::FromRepr;
use tokio::fs::read_to_string as read_to_string_async;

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

/// Задача инициализации шейдера
#[derive(Debug, Clone)]
struct ShaderInitCommand {
    /// Исходный код шейдера
    source: String,
    /// Тип шейдера
    shader_type: ShaderType,
}
impl RenderCommand for ShaderInitCommand {
    type Output = SimpleResult<ShaderId>;

    fn execute(self: Box<Self>, context: &mut OpenGlContext) -> Self::Output {
        let id = ShaderId::next();

        let source_len = i32::try_from(self.source.len())
            .map_err(|err| simple_error!("Source code length overflow: {err}"))?;

        let opengl_id = unsafe { gl::CreateShader(self.shader_type as u32) };
        let opengl_id =
            NonZeroU32::new(opengl_id).ok_or_else(|| simple_error!("Failed to create shader"))?;

        let mut rollbacker = Rollbacker::new();

        // "Shortcut" для удаления шейдера при ошибках
        rollbacker.add_step(move || unsafe { gl::DeleteShader(opengl_id.get()) });

        // Загружаем исходный код
        let source_ptr = self.source.as_ptr().cast::<gl::types::GLchar>();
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

        Ok(id)
    }
}

#[derive(Debug, Clone)]
struct DropShaderCommand {
    id: ShaderId,
}
impl RenderCommand for DropShaderCommand {
    type Output = SimpleResult<()>;

    fn execute(self: Box<Self>, context: &mut OpenGlContext) -> Self::Output {
        let maybe_opengl_id = context
            .get_handlers_registry_mut()
            .get_shaders_mapper_mut()
            .remove_native_descriptor(self.id);
        if let Some(opengl_id) = maybe_opengl_id {
            unsafe {
                gl::DeleteShader(opengl_id.get());
            }
            log::debug!("Shader {} successfully deleted", self.id);
        } else {
            log::warn!("Shader {} not exists or not initalized yet", self.id)
        }
        Ok(())
    }
}

/// Шейдер
#[derive(Debug)]
pub struct Shader {
    /// Дескриптор шейдера
    id: ShaderId,
    /// Связь с контекстом OpenGL
    render_producer: RenderQueueCommandProducer,
}
impl Shader {
    /// Создать шейдер из текстового файла асинхронно
    pub async fn try_new_from_file_async<P: AsRef<Path>>(
        render_producer: RenderQueueCommandProducer,
        shader_type: ShaderType,
        filepath: P,
    ) -> SimpleResult<Self> {
        let source = read_to_string_async(filepath)
            .await
            .map_err(|err| simple_error!(err.to_string()))?;
        Self::try_new_from_source_async(render_producer, shader_type, &source).await
    }

    /// Создать шейдер из текстового файла в текущем контексте OpenGL
    pub fn try_new_from_file_in_context<P: AsRef<Path>>(
        context: &mut OpenGlContext<'_>,
        shader_type: ShaderType,
        filepath: P,
    ) -> SimpleResult<Self> {
        let source = read_to_string_sync(filepath).map_err(|err| simple_error!(err.to_string()))?;
        Self::try_new_from_source_in_context(context, shader_type, &source)
    }

    /// Создать новый шейдер из исходного кода асинхронно
    pub async fn try_new_from_source_async(
        render_producer: RenderQueueCommandProducer,
        shader_type: ShaderType,
        source: &str,
    ) -> SimpleResult<Self> {
        let source = String::from(source);
        let init_handle = render_producer.publish(ShaderInitCommand {
            shader_type,
            source,
        });
        let id = init_handle.await??;
        Ok(Self {
            id,
            render_producer,
        })
    }

    /// Создать новый шейдер из исходного кода в текущем контексте OpenGL
    pub fn try_new_from_source_in_context(
        context: &mut OpenGlContext<'_>,
        shader_type: ShaderType,
        source: &str,
    ) -> SimpleResult<Self> {
        let init = Box::new(ShaderInitCommand {
            shader_type,
            source: String::from(source),
        });
        let id = init.execute(context)?;

        Ok(Self {
            id,
            render_producer: context.render_command_producer(),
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
}
impl Drop for Shader {
    fn drop(&mut self) {
        self.render_producer
            .publish(DropShaderCommand { id: self.id });
    }
}
