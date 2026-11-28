//! RAII-структуры для буферов

use super::super::primitive_mode::PrimitiveMode;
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
pub struct VertexArrayObject(NonZeroU32);
impl VertexArrayObject {
    pub fn try_new() -> SimpleResult<Self> {
        let mut id = 0;
        unsafe {
            gl::GenVertexArrays(1, &mut id);
        }
        NonZeroU32::new(id)
            .map(Self)
            .ok_or_else(|| simple_error!("Failed to create VAO"))
    }

    /// Привязать VAO для чтения / отрисовки.
    ///
    /// При выходе из guard VAO остаётся привязанным; предыдущая привязка не восстанавливается.
    pub fn bind(&self) -> VertexArrayObjectReadGuard<'_> {
        unsafe {
            gl::BindVertexArray(self.0.get());
        }
        VertexArrayObjectReadGuard {
            opengl_id: self.0,
            _marker: PhantomData,
        }
    }

    /// Привязать VAO для настройки атрибутов и привязки EBO.
    ///
    /// При выходе из guard VAO остаётся привязанным; предыдущая привязка не восстанавливается.
    pub fn bind_mut(&mut self) -> VertexArrayObjectWriteGuard<'_> {
        unsafe {
            gl::BindVertexArray(self.0.get());
        }
        VertexArrayObjectWriteGuard {
            opengl_id: self.0,
            _marker: PhantomData,
        }
    }
}
impl Drop for VertexArrayObject {
    fn drop(&mut self) {
        unsafe {
            gl::DeleteVertexArrays(1, &self.0.get());
        }
    }
}

/// Внутренний общий буфер OpenGL (VBO / EBO)
#[derive(Debug)]
struct BufferObject(NonZeroU32);
impl BufferObject {
    fn try_new(error_msg: &str) -> SimpleResult<Self> {
        let mut id = 0;
        unsafe {
            gl::GenBuffers(1, &mut id);
        }
        NonZeroU32::new(id)
            .map(Self)
            .ok_or_else(|| simple_error!("{}", error_msg))
    }
}
impl Drop for BufferObject {
    fn drop(&mut self) {
        unsafe {
            gl::DeleteBuffers(1, &self.0.get());
        }
    }
}

/// Владеющая обертка над Vertex Buffer Object (VBO)
#[derive(Debug)]
pub struct VertexBufferObject(BufferObject);
impl VertexBufferObject {
    pub fn try_new() -> SimpleResult<Self> {
        BufferObject::try_new("Failed to create VBO").map(Self)
    }

    pub fn bind_mut(&mut self) -> VertexBufferObjectWriteGuard<'_> {
        unsafe {
            gl::BindBuffer(gl::ARRAY_BUFFER, (self.0).0.get());
        }
        VertexBufferObjectWriteGuard {
            opengl_id: (self.0).0,
            _marker: PhantomData,
        }
    }
}

/// Владеющая обертка над Element Buffer Object (EBO)
#[derive(Debug)]
pub struct ElementBufferObject(BufferObject);
impl ElementBufferObject {
    pub fn try_new() -> SimpleResult<Self> {
        BufferObject::try_new("Failed to create EBO").map(Self)
    }

    pub(crate) fn id(&self) -> NonZeroU32 {
        (self.0).0
    }
}

// === Гарды привязки (Binding Guards) ===

/// Гард заимствования для VAO в режиме чтения (отрисовка).
/// Перед отрисовкой guard повторно привязывает именно свой VAO; после вызова он остаётся привязанным.
pub struct VertexArrayObjectReadGuard<'a> {
    opengl_id: NonZeroU32,
    _marker: PhantomData<&'a ()>,
}
impl VertexArrayObjectReadGuard<'_> {
    /// Отрисовать примитивы по индексам из привязанного EBO
    pub fn draw_elements(&self, mode: PrimitiveMode, indices_count: i32) -> SimpleResult<()> {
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
pub struct VertexArrayObjectWriteGuard<'a> {
    opengl_id: NonZeroU32,
    _marker: PhantomData<&'a mut ()>,
}
impl<'vao> VertexArrayObjectWriteGuard<'vao> {
    /// Привязать EBO внутри текущего активного VAO.
    /// Требует мутабельной ссылки на VAO-гард и на сам EBO.
    pub fn bind_ebo<'guard, 'ebo>(
        &'guard mut self,
        ebo: &'ebo mut ElementBufferObject,
    ) -> ElementBufferObjectWriteGuard<'guard, 'vao, 'ebo> {
        unsafe {
            gl::BindVertexArray(self.opengl_id.get());
            gl::BindBuffer(gl::ELEMENT_ARRAY_BUFFER, ebo.id().get());
        }
        ElementBufferObjectWriteGuard {
            _vao: self,
            _ebo: ebo,
        }
    }

    /// Настроить и включить вершинный атрибут.
    /// Перед настройкой повторно привязывает этот VAO и VBO из переданного guard.
    pub fn set_attribute(
        &mut self,
        vbo: &VertexBufferObjectWriteGuard<'_>,
        attribute: &VertexAttribute,
        stride: i32,
    ) -> SimpleResult<()> {
        let location = attribute.get_location();
        let components = i32::from(attribute.get_components());
        let value_type = attribute.get_value_type() as u32;
        let offset = attribute.get_offset() as *const c_void;

        if attribute.get_input_type() == VertexAttributeInputType::Double
            && !gl::VertexAttribLPointer::is_loaded()
        {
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
    _marker: PhantomData<&'a mut ()>,
}
impl VertexBufferObjectWriteGuard<'_> {
    /// Загрузить массив вершин в VBO
    pub fn upload_data<T: Pod>(&mut self, data: &[T], usage: BufferDataUsage) -> SimpleResult<()> {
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
    pub fn upload_data(&mut self, indices: &[u32], usage: BufferDataUsage) -> SimpleResult<()> {
        let (size, ptr) = slice_to_gl_buffer_parts(indices)?;
        unsafe {
            gl::BindVertexArray(self._vao.opengl_id.get());
            gl::BindBuffer(gl::ELEMENT_ARRAY_BUFFER, self._ebo.id().get());
            gl::BufferData(gl::ELEMENT_ARRAY_BUFFER, size, ptr, usage.into());
        }
        Ok(())
    }
}
