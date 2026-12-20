use super::super::context::OpenGlContext;
use super::super::handles::{OpenGlMeshDescriptor, OpenGlMeshId};
use super::super::primitive_mode::PrimitiveMode;
use super::super::queue::RenderQueueCommandProducer;
use super::buffer_data_usage::BufferDataUsage;
use super::guards::{ElementBufferObject, VertexArrayObject, VertexBufferObject};
use super::layout::create_vertex_layout;
use crate::graphics::{Mesh, Vertex};
use glam::{Vec2, Vec3};
use simple_error::{SimpleError, SimpleResult, bail, simple_error};

/// Полигональная сетка в OpenGL
#[derive(Debug)]
pub struct OpenGlMesh {
    /// Идентификатор сетка
    id: OpenGlMeshId,
    /// Очередь команд OpenGL
    render_producer: RenderQueueCommandProducer,
    /// Размер VBO (количество вершин)
    vertices_count: usize,
    /// Размер EBO (количество индексов)
    element_buffer_size: i32,
    /// "Подсказки" для OpenGL по использованию VBO
    vertex_buffer_usage: BufferDataUsage,
}
impl OpenGlMesh {
    /// Инициализация полигональной сетки в OpenGL
    fn init(
        context: &mut OpenGlContext,
        mesh: &Mesh,
        maybe_vertex_buffer_usage: Option<BufferDataUsage>,
        maybe_element_buffer_usage: Option<BufferDataUsage>,
    ) -> SimpleResult<(OpenGlMeshId, usize, i32, BufferDataUsage)> {
        let id = OpenGlMeshId::next();

        let vertex_buffer_usage = maybe_vertex_buffer_usage.unwrap_or_default();
        let element_buffer_usage = maybe_element_buffer_usage.unwrap_or(vertex_buffer_usage);

        // Валидация размеров и индексов на CPU сразу в вызывающем потоке
        let vertices_count = u32::try_from(mesh.get_vertices_count()).map_err(SimpleError::from)?;
        let element_buffer_size =
            i32::try_from(mesh.get_indices_count()).map_err(SimpleError::from)?;
        if mesh
            .get_indices()
            .iter()
            .any(|&index| index >= vertices_count)
        {
            bail!("Indices cannot be equal or bigger than vertices list length");
        }

        let vertex_layout = create_vertex_layout!(Vertex, context, [
            0 => position: Vec3,
            1 => texture_coords: Vec2,
            2 => normal: Vec3,
            3 => tangent: Vec3,
            4 => binormal: Vec3,
        ])?;
        let vertex_stride = i32::try_from(vertex_layout.get_stride()).map_err(SimpleError::from)?;

        let mut vao = VertexArrayObject::try_new(context)?;
        let mut vbo = VertexBufferObject::try_new(context)?;
        let mut ebo = ElementBufferObject::try_new(context)?;

        {
            let mut vao_guard = vao.bind_mut(context)?;
            let mut vbo_guard = vbo.bind_mut(context)?;

            vbo_guard.upload_data(context, mesh.get_vertices(), vertex_buffer_usage)?;

            for attribute in vertex_layout.get_attributes() {
                vao_guard.set_attribute(context, &vbo_guard, attribute, vertex_stride)?;
            }

            let mut ebo_guard = vao_guard.bind_ebo(context, &mut ebo)?;
            ebo_guard.upload_data(context, &mesh.get_indices(), element_buffer_usage)?;
        }

        #[cfg(debug_assertions)]
        context.get_errors_manager().check_errors()?;

        // Сохраняем готовые буферы в реестр контекста
        context
            .get_handlers_registry_mut()
            .get_meshes_mapper_mut()
            .set_native_descriptor(
                id,
                OpenGlMeshDescriptor::new(vao, vbo, ebo, element_buffer_size),
            );

        Ok((
            id,
            mesh.get_vertices_count(),
            element_buffer_size,
            vertex_buffer_usage,
        ))
    }

    /// Создать полигональную сетку в OpenGL в текущем контексте
    pub fn try_new_in_context(
        context: &mut OpenGlContext,
        mesh: &Mesh,
        maybe_vertex_buffer_usage: Option<BufferDataUsage>,
        maybe_element_buffer_usage: Option<BufferDataUsage>,
    ) -> SimpleResult<Self> {
        let (id, vertices_count, element_buffer_size, vertex_buffer_usage) = Self::init(
            context,
            mesh,
            maybe_vertex_buffer_usage,
            maybe_element_buffer_usage,
        )?;
        Ok(Self {
            id,
            render_producer: context.render_command_producer(),
            vertices_count,
            element_buffer_size,
            vertex_buffer_usage,
        })
    }

    /// Создать полигональную сетку в OpenGL асинхронно
    pub async fn try_new_async(
        render_producer: RenderQueueCommandProducer,
        mesh: &Mesh,
        maybe_vertex_buffer_usage: Option<BufferDataUsage>,
        maybe_element_buffer_usage: Option<BufferDataUsage>,
    ) -> SimpleResult<Self> {
        let mesh = mesh.clone();
        let init_handle = render_producer.publish(move |context: &mut OpenGlContext| {
            Self::init(
                context,
                &mesh,
                maybe_vertex_buffer_usage,
                maybe_element_buffer_usage,
            )
        });
        let (id, vertices_count, element_buffer_size, vertex_buffer_usage) = init_handle.await??;
        Ok(Self {
            id,
            render_producer: render_producer.clone(),
            vertices_count,
            element_buffer_size,
            vertex_buffer_usage,
        })
    }

    /// Асинхронно обновить VBO снимком вершин из CPU-меша
    /// Число вершин должно совпадать с исходным: индексы и размер EBO при этом не меняются.
    pub async fn refresh(&self, mesh: &Mesh) -> SimpleResult<()> {
        if mesh.get_vertices_count() != self.vertices_count {
            bail!("The number of vertices does not match");
        }

        let id = self.id;
        let usage = self.vertex_buffer_usage;
        let vertices = mesh.get_vertices_clone();

        let handle =
            self.render_producer
                .publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
                    let descriptor = context
                        .get_handlers_registry()
                        .get_meshes_mapper()
                        .get_native_descriptor(id)
                        .ok_or_else(|| {
                            simple_error!("Mesh #{:?} does not exist or is not initialized yet", id)
                        })?;

                    descriptor.get_vbo().upload_data(context, &vertices, usage)
                });

        handle.await?
    }

    /// Синхронная отрисовка внутри замыкания рендера (например, внутри shader_program.with_bound)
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

        let descriptor = context
            .get_handlers_registry()
            .get_meshes_mapper()
            .get_native_descriptor(self.id)
            .ok_or_else(|| simple_error!("Mesh #{:?} not initialized yet", self.id))?;

        let mode = maybe_mode.unwrap_or_default();
        let vao_guard = descriptor.get_vao().bind(context)?;
        vao_guard.draw_elements(context, mode, descriptor.element_buffer_size)?;

        #[cfg(debug_assertions)]
        context.get_errors_manager().check_errors()?;

        Ok(())
    }
}
impl Drop for OpenGlMesh {
    fn drop(&mut self) {
        let id = self.id;
        let _ =
            self.render_producer
                .publish(move |context: &mut OpenGlContext| -> SimpleResult<()> {
                    // Просто удаляем NativeMesh из реестра — его поля (vao, vbo, ebo)
                    // автоматически вызовут gl::Delete* прямо здесь, на главном потоке!
                    if context
                        .get_handlers_registry_mut()
                        .get_meshes_mapper_mut()
                        .remove_native_descriptor(id)
                        .is_none()
                    {
                        log::error!("Cannot find OpenGL descriptor for mesh {}", id);
                    }
                    Ok(())
                });
    }
}
