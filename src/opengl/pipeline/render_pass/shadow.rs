//! Проходы отрисовки теней

use super::base::{PassContext, PassStage, RenderPass};
use crate::opengl::capability::Capability;
use crate::opengl::frame_buffer::{FrameBuffer, FrameBufferType};
use crate::opengl::shader::{ProgramBindGuard, ShaderProgram};
use crate::opengl::texture::TextureUnit;
use simple_error::{SimpleResult, simple_error};
use std::sync::Arc;

/// Проход отрисовки карты теней для направленного источника света
pub struct DirectionalShadowPass {
    /// Буфер кадра карты теней
    shadow_frame_buffer: Arc<FrameBuffer>,
    /// Шейдерная программа для отрисовки карты теней
    shadow_shader: Arc<ShaderProgram>,
}
impl DirectionalShadowPass {
    pub fn new(shadow_frame_buffer: Arc<FrameBuffer>, shadow_shader: Arc<ShaderProgram>) -> Self {
        Self {
            shadow_frame_buffer,
            shadow_shader,
        }
    }
}
impl RenderPass for DirectionalShadowPass {
    fn name(&self) -> &'static str {
        "DirectionalShadowPass"
    }

    fn stage(&self) -> PassStage {
        PassStage::PrePass
    }

    fn execute(&mut self, context: &mut PassContext) -> SimpleResult<()> {
        // Привязываем FBO карты теней и выставляем его фиксированный viewport
        self.shadow_frame_buffer
            .bind_without_restore(context.opengl)?;
        context.opengl.get_viewport_manager_mut().resize(
            self.shadow_frame_buffer.get_width(),
            self.shadow_frame_buffer.get_height(),
        )?;

        context
            .opengl
            .get_frame_buffer_cleaner()
            .clean(context.opengl, Some(&[FrameBufferType::DepthBuffer]))?;

        // Если в сцене нет DirectionalLight — карта глубин уже очищена (1.0 = без теней)
        if context.frame.shadow_light_index.is_none() {
            return Ok(());
        }

        let displacement_unit = TextureUnit::from_index(0)
            .ok_or_else(|| simple_error!("Texture unit 0 is unavailable"))?;

        let mut shader_guard =
            ProgramBindGuard::try_new(context.opengl, self.shadow_shader.get_id())?;
        shader_guard.set_uniform("light_space_matrix", &context.frame.light_space_matrix)?;
        shader_guard.set_uniform("displacement_map", &displacement_unit)?;

        // Смещаем глубину полигонов, чтобы уменьшить shadow acne, не отсекая
        // лицевые грани: тонкие и односторонние поверхности тоже должны отбрасывать тени.
        let previous_polygon_offset_enabled = shader_guard
            .get_context()
            .get_capability_manager()
            .is_capability_enabled(Capability::PolygonOffsetFill);
        let previous_polygon_offset_factor = shader_guard
            .get_context()
            .get_polygon_offset_manager()
            .get_factor();
        let previous_polygon_offset_units = shader_guard
            .get_context()
            .get_polygon_offset_manager()
            .get_units();
        shader_guard
            .get_context_mut()
            .get_polygon_offset_manager_mut()
            .set_values(1.1, 4.0);
        shader_guard
            .get_context_mut()
            .get_capability_manager_mut()
            .enable(Capability::PolygonOffsetFill);

        let draw_result = (|| -> SimpleResult<()> {
            for item in context
                .frame
                .regular_items
                .iter()
                .chain(context.frame.mirror_items.iter())
            {
                let Some(gl_mesh) = context.cache.get_mesh(item.mesh_id) else {
                    continue;
                };

                shader_guard.set_uniform("model", &item.model)?;
                shader_guard
                    .set_uniform("has_displacement_map", &item.displacement_map_id.is_some())?;
                shader_guard.set_uniform("displacement_scale", &item.displacement_scale)?;

                let disp_tex = context
                    .cache
                    .get_texture_or_fallback(item.displacement_map_id);
                let bound_disp =
                    disp_tex.bind(shader_guard.get_context_mut(), displacement_unit)?;
                gl_mesh.draw(bound_disp.get_context(), None)?;
            }
            Ok(())
        })();

        // Восстанавливаем глобальное состояние OpenGL, даже если отрисовка вернула ошибку.
        shader_guard
            .get_context_mut()
            .get_polygon_offset_manager_mut()
            .set_values(previous_polygon_offset_factor, previous_polygon_offset_units);
        shader_guard
            .get_context_mut()
            .get_capability_manager_mut()
            .set_capability(
                Capability::PolygonOffsetFill,
                previous_polygon_offset_enabled,
            );

        draw_result
    }
}
