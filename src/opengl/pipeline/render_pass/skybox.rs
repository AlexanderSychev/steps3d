use super::base::{PassContext, PassStage, RenderPass};
use super::batch::draw_skybox;
use crate::graphics::Mesh;
use crate::opengl::buffer_object::OpenGlMesh;
use crate::opengl::queue::RenderQueueCommandProducer;
use crate::opengl::shader::ShaderProgram;
use glam::{Mat3, Mat4};
use simple_error::SimpleResult;
use std::sync::Arc;

/// Проход неба: рисует куб с cubemap-текстурой на дальнем плане.
pub struct SkyboxPass {
    cube_mesh: OpenGlMesh,
    skybox_shader: Arc<ShaderProgram>,
}

impl SkyboxPass {
    pub async fn try_new(
        render_producer: RenderQueueCommandProducer,
        skybox_shader: Arc<ShaderProgram>,
    ) -> SimpleResult<Self> {
        let cube = Mesh::try_new_cube(None, None)?;
        let cube_mesh = OpenGlMesh::try_new_async(render_producer, &cube, None, None).await?;
        Ok(Self {
            cube_mesh,
            skybox_shader,
        })
    }
}

impl RenderPass for SkyboxPass {
    fn name(&self) -> &'static str {
        "SkyboxPass"
    }

    fn stage(&self) -> PassStage {
        PassStage::Opaque
    }

    fn priority(&self) -> i32 {
        // Выполняется в конце стадии Opaque, после всей непрозрачной геометрии и зеркал
        1000
    }

    fn execute(&mut self, context: &mut PassContext) -> SimpleResult<()> {
        // Убираем перенос камеры, оставляя только вращение и проекцию
        let view_no_translation = Mat4::from_mat3(Mat3::from_mat4(context.frame.view));
        let vp_no_translation = context.frame.projection * view_no_translation;

        draw_skybox(
            context.opengl,
            context.cache,
            self.skybox_shader.get_id(),
            &self.cube_mesh,
            context.frame.skybox_cubemap_id,
            context.frame.skybox_tint,
            context.frame.skybox_intensity,
            vp_no_translation,
        )
    }
}
