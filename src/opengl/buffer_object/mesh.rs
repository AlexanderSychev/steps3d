use super::super::context::OpenGlContext;
use super::super::primitive_mode::PrimitiveMode;
use super::super::queue::RenderQueueCommandProducer;
use super::buffer_data_usage::BufferDataUsage;
use super::guards::{ElementBufferObject, VertexArrayObject, VertexBufferObject};
use super::layout::create_vertex_layout;
use crate::graphics::{Mesh, Vertex};
use glam::{Vec2, Vec3};
use simple_error::{SimpleResult, simple_error};

/// Геометрический объект в OpenGL
#[derive(Debug)]
pub struct OpenGlMesh {
    /// Отправитель команд OpenGL
    render_producer: RenderQueueCommandProducer,
    /// Объект состояния вершинных буферов (VAO)
    vertex_array_object: VertexArrayObject,
    /// Буфер вершин (VBO)
    vertex_buffer_object: VertexBufferObject,
    /// Правила использования VBO
    vertex_buffer_usage: BufferDataUsage,
    /// Буфер индексов вершин (EBO)
    element_buffer_object: ElementBufferObject,
    /// Правила использования EBO
    element_buffer_usage: BufferDataUsage,
    /// Размер EBO (количество индексов)
    element_buffer_size: i32,
}
impl OpenGlMesh {
    /// Создать геометрический объект в OpenGL по геометрическому примитиву из движка.
    ///
    /// После создания VAO и VBO останутся привязанными в текущем контексте OpenGL.
    /// При уничтожении меш ставит VAO и буферы в очередь отложенного удаления, не вызывая OpenGL.
    /// Очередь нужно очистить при текущем owner-контексте до уничтожения native-контекста;
    /// `Drop` контекста выполняет такую очистку только как best-effort запасной путь.
    pub fn try_new_from_mesh(
        mesh: &Mesh,
        context: &OpenGlContext,
        maybe_vertex_buffer_usage: Option<BufferDataUsage>,
        maybe_element_buffer_usage: Option<BufferDataUsage>,
    ) -> SimpleResult<Self> {
        context.ensure_current()?;

        // -- Предварительная подготовка перед обращением к OpenGL --

        // Правила использования VBO и EBO
        let vertex_buffer_usage = maybe_vertex_buffer_usage.unwrap_or_default();
        let element_buffer_usage = maybe_element_buffer_usage.unwrap_or(vertex_buffer_usage);

        // Подготовка описания вершин
        let vertex_layout = create_vertex_layout!(Vertex, context, [
            0 => position: Vec3,
            1 => texture_coords: Vec2,
            2 => normal: Vec3,
            3 => tangent: Vec3,
            4 => binormal: Vec3,
        ])?;
        let vertex_stride = i32::try_from(vertex_layout.get_stride())
            .map_err(|_| simple_error!("Stride is too large for \"GLsizei\""))?;

        // Подготовка к загрузке индексов вершин
        let vertices_count = u32::try_from(mesh.vertices.len())
            .map_err(|_| simple_error!("Too many vertices for u32 index"))?;
        let element_buffer_size = i32::try_from(mesh.indices.len())
            .map_err(|_| simple_error!("Number of indices is too large for \"GLsizei\""))?;
        if mesh.indices.iter().any(|&index| index >= vertices_count) {
            return Err(simple_error!(
                "Indices cannot be equal or bigger than vertices list length"
            ));
        }

        // Создание объектов OpenGL
        let mut vertex_array_object = VertexArrayObject::try_new(context)?;
        let mut vertex_buffer_object = VertexBufferObject::try_new(context)?;
        let mut element_buffer_object = ElementBufferObject::try_new(context)?;

        // Загрузка данных и настройка атрибутов
        {
            let mut vao_guard = vertex_array_object.bind_mut(context)?;
            let mut vbo_guard = vertex_buffer_object.bind_mut(context)?;

            vbo_guard.upload_data(context, &mesh.vertices, vertex_buffer_usage)?;

            for attribute in vertex_layout.get_attributes() {
                vao_guard.set_attribute(context, &vbo_guard, attribute, vertex_stride)?;
            }

            let mut ebo_guard = vao_guard.bind_ebo(context, &mut element_buffer_object)?;
            ebo_guard.upload_data(context, &mesh.indices, element_buffer_usage)?;
        };

        // Проверяем на ошибки OpenGL
        #[cfg(debug_assertions)]
        {
            let errors_manager = context.get_errors_manager();
            errors_manager.check_errors()
        }?;

        Ok(Self {
            render_producer: context.take_render_command_producer(),
            vertex_array_object,
            vertex_buffer_object,
            vertex_buffer_usage,
            element_buffer_object,
            element_buffer_usage,
            element_buffer_size,
        })
    }

    /// Отрисовать геометрический объект.
    ///
    /// После отрисовки VAO этого меша останется привязанным в текущем контексте OpenGL.
    /// `context` должен быть тем же контекстом, в котором был создан меш.
    pub fn draw(
        &self,
        context: &OpenGlContext,
        maybe_mode: Option<PrimitiveMode>,
    ) -> SimpleResult<()> {
        context.ensure_same(self.render_producer.get_context_id())?;
        context.ensure_current()?;

        if self.element_buffer_size == 0 {
            return Ok(());
        }

        let mode = maybe_mode.unwrap_or_default();
        let vao_guard = self.vertex_array_object.bind(context)?;
        vao_guard.draw_elements(context, mode, self.element_buffer_size)?;

        #[cfg(debug_assertions)]
        {
            let errors_manager = context.get_errors_manager();
            errors_manager.check_errors()
        }?;

        Ok(())
    }
}
