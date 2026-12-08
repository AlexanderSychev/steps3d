//! RAII-структуры для буферов

use super::super::context::OpenGlContext;
use super::super::handles::OpenGlContextId;
use super::super::primitive_mode::PrimitiveMode;
use super::super::queue::RenderQueueCommandProducer;
use super::super::version::Extension;
use super::buffer_data_usage::BufferDataUsage;
use super::layout::{VertexAttribute, VertexAttributeInputType};
use bytemuck::{Pod, try_cast_slice};
use simple_error::{SimpleResult, simple_error};
use std::marker::PhantomData;
use std::num::NonZeroU32;
use std::os::raw::c_void;

/// Вспомогательная функция: безопасно превращает срез Pod-данных в (размер_в_байтах, указатель) для glBufferData
fn slice_to_gl_buffer_parts<T: Pod>(data: &[T]) -> SimpleResult<(isize, *const c_void)> {
    let byte_len = data
        .len()
        .checked_mul(size_of::<T>())
        .ok_or_else(|| simple_error!("Buffer data size overflow"))?;

    let gl_size = isize::try_from(byte_len)
        .map_err(|_| simple_error!("Buffer data is too large for \"GLsizeiptr\""))?;

    let bytes: &[u8] = try_cast_slice(data).map_err(|err| simple_error!(err.to_string()))?;
    let ptr = if bytes.is_empty() {
        std::ptr::null()
    } else {
        bytes.as_ptr().cast()
    };

    Ok((gl_size, ptr))
}

// === Владеющие RAII-обертки ===

/// Владеющая обертка над OpenGL Vertex Array Object (VAO)
#[derive(Debug)]
pub struct VertexArrayObject {
    /// Идентификатор VAO в OpenGL
    opengl_id: NonZeroU32,
    /// Привязка к контексту OpenGL
    render_producer: RenderQueueCommandProducer,
}
impl VertexArrayObject {
    pub fn try_new(context: &OpenGlContext) -> SimpleResult<Self> {
        context.ensure_current()?;

        let mut id = 0;
        unsafe {
            gl::GenVertexArrays(1, &mut id);
        }
        NonZeroU32::new(id)
            .map(|opengl_id| Self {
                opengl_id,
                render_producer: context.render_command_producer(),
            })
            .ok_or_else(|| simple_error!("Failed to create VAO"))
    }

    /// Привязать VAO для чтения / отрисовки.
    ///
    /// При выходе из guard VAO остаётся привязанным; предыдущая привязка не восстанавливается.
    pub fn bind(&self, context: &OpenGlContext) -> SimpleResult<VertexArrayObjectReadGuard<'_>> {
        context.ensure_same(self.render_producer.get_context_id())?;
        context.ensure_current()?;
        unsafe {
            gl::BindVertexArray(self.opengl_id.get());
        }
        Ok(VertexArrayObjectReadGuard {
            opengl_id: self.opengl_id,
            context_id: self.render_producer.get_context_id(),
            _marker: PhantomData,
        })
    }

    /// Привязать VAO для настройки атрибутов и привязки EBO.
    ///
    /// При выходе из guard VAO остаётся привязанным; предыдущая привязка не восстанавливается.
    pub fn bind_mut(
        &mut self,
        context: &OpenGlContext,
    ) -> SimpleResult<VertexArrayObjectWriteGuard<'_>> {
        context.ensure_same(self.render_producer.get_context_id())?;
        context.ensure_current()?;
        unsafe {
            gl::BindVertexArray(self.opengl_id.get());
        }
        Ok(VertexArrayObjectWriteGuard {
            opengl_id: self.opengl_id,
            context_id: self.render_producer.get_context_id(),
            _marker: PhantomData,
        })
    }
}
impl Drop for VertexArrayObject {
    fn drop(&mut self) {
        let opengl_id = self.opengl_id.get();
        let _ =
            self.render_producer
                .publish(move |_: &mut OpenGlContext<'_>| -> SimpleResult<()> {
                    unsafe { gl::DeleteVertexArrays(1, &opengl_id) }
                    Ok(())
                });
    }
}

/// Внутренний общий буфер OpenGL (VBO / EBO)
#[derive(Debug)]
struct BufferObject {
    opengl_id: NonZeroU32,
    /// Привязка к контексту OpenGL
    render_producer: RenderQueueCommandProducer,
}
impl BufferObject {
    fn try_new(error_msg: &str, context: &OpenGlContext) -> SimpleResult<Self> {
        context.ensure_current()?;

        let mut id = 0;
        unsafe {
            gl::GenBuffers(1, &mut id);
        }

        NonZeroU32::new(id)
            .map(|opengl_id| Self {
                opengl_id,
                render_producer: context.render_command_producer(),
            })
            .ok_or_else(|| simple_error!("{}", error_msg))
    }
}
impl Drop for BufferObject {
    fn drop(&mut self) {
        let opengl_id = self.opengl_id.get();
        let _ =
            self.render_producer
                .publish(move |_: &mut OpenGlContext<'_>| -> SimpleResult<()> {
                    unsafe {
                        gl::DeleteBuffers(1, &opengl_id);
                    }
                    Ok(())
                });
    }
}

/// Владеющая обертка над Vertex Buffer Object (VBO)
#[derive(Debug)]
pub struct VertexBufferObject(BufferObject);
impl VertexBufferObject {
    pub fn try_new(context: &OpenGlContext) -> SimpleResult<Self> {
        BufferObject::try_new("Failed to create VBO", context).map(Self)
    }

    /// Загрузить данные непосредственно в этот VBO.
    /// Удобно для уже зарегистрированного объекта: изменение OpenGL-состояния
    /// не требует мутабельного заимствования реестра дескрипторов.
    pub fn upload_data<T: Pod>(
        &self,
        context: &OpenGlContext,
        data: &[T],
        usage: BufferDataUsage,
    ) -> SimpleResult<()> {
        context.ensure_same(self.0.render_producer.get_context_id())?;
        context.ensure_current()?;
        let (size, ptr) = slice_to_gl_buffer_parts(data)?;
        unsafe {
            gl::BindBuffer(gl::ARRAY_BUFFER, self.0.opengl_id.get());
            gl::BufferData(gl::ARRAY_BUFFER, size, ptr, usage.into());
        }
        Ok(())
    }

    pub fn bind_mut(
        &mut self,
        context: &OpenGlContext,
    ) -> SimpleResult<VertexBufferObjectWriteGuard<'_>> {
        context.ensure_same(self.0.render_producer.get_context_id())?;
        context.ensure_current()?;

        unsafe {
            gl::BindBuffer(gl::ARRAY_BUFFER, (self.0).opengl_id.get());
        }

        Ok(VertexBufferObjectWriteGuard {
            opengl_id: (self.0).opengl_id,
            context_id: self.0.render_producer.get_context_id(),
            _marker: PhantomData,
        })
    }
}

/// Владеющая обертка над Element Buffer Object (EBO)
#[derive(Debug)]
pub struct ElementBufferObject(BufferObject);
impl ElementBufferObject {
    pub fn try_new(context: &OpenGlContext) -> SimpleResult<Self> {
        BufferObject::try_new("Failed to create EBO", context).map(Self)
    }

    pub(crate) fn id(&self) -> NonZeroU32 {
        (self.0).opengl_id
    }
}

// === Гарды привязки (Binding Guards) ===

/// Гард заимствования для VAO в режиме чтения (отрисовка).
/// Перед отрисовкой guard повторно привязывает именно свой VAO; после вызова он остаётся привязанным.
pub struct VertexArrayObjectReadGuard<'a> {
    opengl_id: NonZeroU32,
    context_id: OpenGlContextId,
    _marker: PhantomData<&'a ()>,
}
impl VertexArrayObjectReadGuard<'_> {
    /// Отрисовать примитивы по индексам из привязанного EBO
    pub fn draw_elements(
        &self,
        context: &OpenGlContext,
        mode: PrimitiveMode,
        indices_count: i32,
    ) -> SimpleResult<()> {
        context.ensure_same(self.context_id)?;
        context.ensure_current()?;
        if indices_count <= 0 {
            return Err(simple_error!("Indices count must be positive"));
        }

        unsafe {
            gl::BindVertexArray(self.opengl_id.get());
            gl::DrawElements(
                mode as u32,
                indices_count,
                gl::UNSIGNED_INT,
                std::ptr::null(),
            );
        }
        Ok(())
    }
}

/// Гард заимствования для VAO в режиме записи (настройка атрибутов и EBO).
/// Методы guard повторно привязывают именно этот VAO перед изменением его состояния.
pub struct VertexArrayObjectWriteGuard<'vao> {
    opengl_id: NonZeroU32,
    context_id: OpenGlContextId,
    _marker: PhantomData<&'vao mut ()>,
}
impl<'vao> VertexArrayObjectWriteGuard<'vao> {
    /// Привязать EBO внутри текущего активного VAO.
    /// Требует мутабельной ссылки на VAO-гард и на сам EBO.
    pub fn bind_ebo<'guard, 'ebo>(
        &'guard mut self,
        context: &OpenGlContext,
        ebo: &'ebo mut ElementBufferObject,
    ) -> SimpleResult<ElementBufferObjectWriteGuard<'guard, 'vao, 'ebo>> {
        context.ensure_same(self.context_id)?;
        context.ensure_same(ebo.0.render_producer.get_context_id())?;
        context.ensure_current()?;

        unsafe {
            gl::BindVertexArray(self.opengl_id.get());
            gl::BindBuffer(gl::ELEMENT_ARRAY_BUFFER, ebo.id().get());
        }
        Ok(ElementBufferObjectWriteGuard {
            _vao: self,
            _ebo: ebo,
        })
    }

    /// Настроить и включить вершинный атрибут.
    /// Перед настройкой повторно привязывает этот VAO и VBO из переданного guard.
    pub fn set_attribute(
        &mut self,
        context: &OpenGlContext,
        vbo: &VertexBufferObjectWriteGuard<'_>,
        attribute: &VertexAttribute,
        stride: i32,
    ) -> SimpleResult<()> {
        context.ensure_same(self.context_id)?;
        context.ensure_same(vbo.context_id)?;
        context.ensure_current()?;

        let location = attribute.get_location();
        let components = i32::from(attribute.get_components());
        let value_type = attribute.get_value_type() as u32;
        let offset = attribute.get_offset() as *const c_void;

        let version = context.get_version();
        let has_f64_type = attribute.get_input_type() == VertexAttributeInputType::Double;
        let major = version.get_major();
        let minor = version.get_minor();
        let supports_f64 = major > 4
            || (major == 4 && minor >= 1)
            || version.has_extension(&Extension::ArbVertexAttrib64Bit);
        if has_f64_type && !supports_f64 {
            return Err(simple_error!(
                "Double vertex attributes require OpenGL 4.1 or ARB_vertex_attrib_64bit"
            ));
        }

        unsafe {
            gl::BindVertexArray(self.opengl_id.get());
            gl::BindBuffer(gl::ARRAY_BUFFER, vbo.opengl_id.get());
            match attribute.get_input_type() {
                VertexAttributeInputType::Float => {
                    gl::VertexAttribPointer(
                        location,
                        components,
                        value_type,
                        attribute.get_normalized() as u8,
                        stride,
                        offset,
                    );
                }
                VertexAttributeInputType::Integer => {
                    gl::VertexAttribIPointer(location, components, value_type, stride, offset);
                }
                VertexAttributeInputType::Double => {
                    gl::VertexAttribLPointer(location, components, value_type, stride, offset);
                }
            }
            gl::EnableVertexAttribArray(location);
        }

        Ok(())
    }
}

/// Гард заимствования для VBO в режиме записи.
/// Перед загрузкой данных guard повторно привязывает именно свой VBO; после вызова он остаётся привязанным.
pub struct VertexBufferObjectWriteGuard<'a> {
    opengl_id: NonZeroU32,
    context_id: OpenGlContextId,
    _marker: PhantomData<&'a mut ()>,
}
impl VertexBufferObjectWriteGuard<'_> {
    /// Загрузить массив вершин в VBO
    pub fn upload_data<T: Pod>(
        &mut self,
        context: &OpenGlContext,
        data: &[T],
        usage: BufferDataUsage,
    ) -> SimpleResult<()> {
        context.ensure_same(self.context_id)?;
        context.ensure_current()?;
        let (size, ptr) = slice_to_gl_buffer_parts(data)?;
        unsafe {
            gl::BindBuffer(gl::ARRAY_BUFFER, self.opengl_id.get());
            gl::BufferData(gl::ARRAY_BUFFER, size, ptr, usage.into());
        }
        Ok(())
    }
}

/// Гард заимствования EBO, привязанного к конкретному VAO WriteGuard.
/// Перед загрузкой данных guard повторно привязывает оба объекта; EBO остаётся привязанным к VAO.
pub struct ElementBufferObjectWriteGuard<'guard, 'vao, 'ebo> {
    _vao: &'guard mut VertexArrayObjectWriteGuard<'vao>,
    _ebo: &'ebo mut ElementBufferObject,
}
impl ElementBufferObjectWriteGuard<'_, '_, '_> {
    /// Загрузить массив индексов в EBO
    pub fn upload_data(
        &mut self,
        context: &OpenGlContext,
        indices: &[u32],
        usage: BufferDataUsage,
    ) -> SimpleResult<()> {
        context.ensure_same(self._vao.context_id)?;
        context.ensure_same(self._ebo.0.render_producer.get_context_id())?;
        context.ensure_current()?;
        let (size, ptr) = slice_to_gl_buffer_parts(indices)?;
        unsafe {
            gl::BindVertexArray(self._vao.opengl_id.get());
            gl::BindBuffer(gl::ELEMENT_ARRAY_BUFFER, self._ebo.id().get());
            gl::BufferData(gl::ELEMENT_ARRAY_BUFFER, size, ptr, usage.into());
        }
        Ok(())
    }
}
