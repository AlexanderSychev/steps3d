use super::base::{PassContext, PassStage, RenderPass};
use super::batch::draw_mesh_batch;
use crate::opengl::frame_buffer::{CubemapDepthBuffer, FrameBuffer};
use crate::opengl::shader::ShaderProgram;
use simple_error::SimpleResult;
use std::sync::Arc;

/// Обычный проход отрисовки непрозрачной геометрии в главный буфер кадра
pub struct OpaqueGeometryPass {
    /// Шейдерная программа для отрисовки непрозрачной геометрии
    main_shader: Arc<ShaderProgram>,
    /// Буфер кадра карты теней для удаленных источников света
    shadow_frame_buffer: Arc<FrameBuffer>,
    /// Буфер кадра карты теней для прожекторов
    spot_shadow_frame_buffer: Arc<FrameBuffer>,
    /// Буфер кадра карты теней для точечных источников света
    point_shadow_buffer: Arc<CubemapDepthBuffer>,
}
impl OpaqueGeometryPass {
    /// Создаёт проход с заданной шейдерной программой
    pub fn new(
        main_shader: Arc<ShaderProgram>,
        shadow_frame_buffer: Arc<FrameBuffer>,
        spot_shadow_frame_buffer: Arc<FrameBuffer>,
        point_shadow_buffer: Arc<CubemapDepthBuffer>,
    ) -> Self {
        Self {
            main_shader,
            shadow_frame_buffer,
            spot_shadow_frame_buffer,
            point_shadow_buffer,
        }
    }
}
impl RenderPass for OpaqueGeometryPass {
    fn name(&self) -> &'static str {
        "OpaqueGeometryPass"
    }

    fn stage(&self) -> PassStage {
        PassStage::Opaque
    }

    fn execute(&mut self, context: &mut PassContext) -> SimpleResult<()> {
        draw_mesh_batch(
            context,
            self.main_shader.get_id(),
            &self.shadow_frame_buffer,
            &self.spot_shadow_frame_buffer,
            &self.point_shadow_buffer,
            &context.frame.regular_items,
            context.frame.view_projection,
            None,
        )
    }
}
