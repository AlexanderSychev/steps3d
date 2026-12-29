//! Проходы отрисовки теней

use super::base::{PassContext, PassStage, RenderPass};
use super::frame::FramePacket;
use crate::opengl::capability::Capability;
use crate::opengl::context::OpenGlContext;
use crate::opengl::faces::FrontFaceDirection;
use crate::opengl::frame_buffer::{CubemapDepthBuffer, FrameBuffer, FrameBufferType};
use crate::opengl::handles::ShaderProgramId;
use crate::opengl::scene_cache::OpenGlSceneCacheReadGuard;
use crate::opengl::shader::{ProgramBindGuard, ShaderProgram};
use crate::opengl::texture::TextureUnit;
use glam::Mat4;
use simple_error::{SimpleResult, simple_error};
use std::sync::Arc;

/// Очистить буфер глубины привязанной карты теней (значение 1.0 — «тени нет»)
fn clear_shadow_depth(opengl: &OpenGlContext) -> SimpleResult<()> {
    opengl
        .get_frame_buffer_cleaner()
        .clean(opengl, Some(&[FrameBufferType::DepthBuffer]))
}

/// Отрисовать непрозрачную геометрию сцены в карту теней.
///
/// Вызывающий код уже привязал буфер кадра и шейдерную программу с матрицами источника
/// света; функция включает полигональное смещение, загружает uniform-ы, зависящие от объекта,
/// и восстанавливает состояние OpenGL даже при ошибке.
fn draw_shadow_scene(
    shader_guard: &mut ProgramBindGuard,
    frame: &FramePacket,
    cache: &OpenGlSceneCacheReadGuard,
) -> SimpleResult<()> {
    let displacement_unit =
        TextureUnit::from_index(0).ok_or_else(|| simple_error!("Texture unit 0 is unavailable"))?;
    shader_guard.set_uniform("displacement_map", &displacement_unit)?;

    // Полигональное смещение спасает от acne на гранях, обращённых к источнику света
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
        .set_values(1.1, 1.0);
    shader_guard
        .get_context_mut()
        .get_capability_manager_mut()
        .enable(Capability::PolygonOffsetFill);

    let draw_result = (|| -> SimpleResult<()> {
        for item in frame.regular_items.iter().chain(frame.mirror_items.iter()) {
            let Some(gl_mesh) = cache.get_mesh(item.mesh_id) else {
                continue;
            };

            shader_guard.set_uniform("model", &item.model)?;
            shader_guard
                .set_uniform("has_displacement_map", &item.displacement_map_id.is_some())?;
            shader_guard.set_uniform("displacement_scale", &item.displacement_scale)?;

            let disp_tex = cache.get_texture_or_fallback(item.displacement_map_id);
            let bound_disp = disp_tex.bind(shader_guard.get_context_mut(), displacement_unit)?;
            gl_mesh.draw(bound_disp.get_context(), None)?;
        }
        Ok(())
    })();

    shader_guard
        .get_context_mut()
        .get_polygon_offset_manager_mut()
        .set_values(
            previous_polygon_offset_factor,
            previous_polygon_offset_units,
        );
    shader_guard
        .get_context_mut()
        .get_capability_manager_mut()
        .set_capability(
            Capability::PolygonOffsetFill,
            previous_polygon_offset_enabled,
        );

    draw_result
}

/// Отрисовать карту глубины для источника света в его буфер кадра.
///
/// Общая логика проходов теней: привязать FBO, очистить глубину и, если в кадре есть
/// подходящий источник света, отрисовать всю непрозрачную геометрию с заданной матрицей.
/// Если источника нет, карта остаётся очищенной в 1.0 — теней нет.
fn render_depth_shadow_map(
    context: &mut PassContext,
    shadow_frame_buffer: &FrameBuffer,
    shadow_shader_id: ShaderProgramId,
    light_space_matrix: Mat4,
    has_shadow_light: bool,
) -> SimpleResult<()> {
    shadow_frame_buffer.bind_without_restore(context.opengl)?;
    context.opengl.get_viewport_manager_mut().resize(
        shadow_frame_buffer.get_width(),
        shadow_frame_buffer.get_height(),
    )?;
    clear_shadow_depth(context.opengl)?;

    if !has_shadow_light {
        return Ok(());
    }

    let mut shader_guard = ProgramBindGuard::try_new(context.opengl, shadow_shader_id)?;
    shader_guard.set_uniform("light_space_matrix", &light_space_matrix)?;
    draw_shadow_scene(&mut shader_guard, context.frame, context.cache)
}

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
        render_depth_shadow_map(
            context,
            &self.shadow_frame_buffer,
            self.shadow_shader.get_id(),
            context.frame.light_space_matrix,
            context.frame.shadow_light_index.is_some(),
        )
    }
}

/// Проход отрисовки карты теней для прожектора
pub struct SpotShadowPass {
    /// Буфер кадра карты теней прожектора
    spot_shadow_frame_buffer: Arc<FrameBuffer>,
    /// Шейдерная программа для отрисовки карты теней
    shadow_shader: Arc<ShaderProgram>,
}

impl SpotShadowPass {
    /// Создаёт проход тени прожектора с заданными FBO и шейдером
    pub fn new(
        spot_shadow_frame_buffer: Arc<FrameBuffer>,
        shadow_shader: Arc<ShaderProgram>,
    ) -> Self {
        Self {
            spot_shadow_frame_buffer,
            shadow_shader,
        }
    }
}

impl RenderPass for SpotShadowPass {
    fn name(&self) -> &'static str {
        "SpotShadowPass"
    }

    fn stage(&self) -> PassStage {
        PassStage::PrePass
    }

    fn execute(&mut self, context: &mut PassContext) -> SimpleResult<()> {
        render_depth_shadow_map(
            context,
            &self.spot_shadow_frame_buffer,
            self.shadow_shader.get_id(),
            context.frame.spot_light_space_matrix,
            context.frame.spot_shadow_light_index.is_some(),
        )
    }
}

/// Проход отрисовки кубической карты теней для точечного источника света
pub struct PointShadowPass {
    /// Кубический буфер глубины для шести граней карты теней
    point_shadow_buffer: Arc<CubemapDepthBuffer>,
    /// Шейдерная программа для отрисовки карты теней
    point_shadow_shader: Arc<ShaderProgram>,
}

impl PointShadowPass {
    /// Создаёт проход тени точечного источника с заданными буфером и шейдером
    pub fn new(
        point_shadow_buffer: Arc<CubemapDepthBuffer>,
        point_shadow_shader: Arc<ShaderProgram>,
    ) -> Self {
        Self {
            point_shadow_buffer,
            point_shadow_shader,
        }
    }
}

impl RenderPass for PointShadowPass {
    fn name(&self) -> &'static str {
        "PointShadowPass"
    }

    fn stage(&self) -> PassStage {
        PassStage::PrePass
    }

    fn execute(&mut self, context: &mut PassContext) -> SimpleResult<()> {
        let size = self.point_shadow_buffer.get_size();
        self.point_shadow_buffer
            .bind_without_restore(context.opengl)?;
        context
            .opengl
            .get_viewport_manager_mut()
            .resize(size, size)?;
        clear_shadow_depth(context.opengl)?;

        if context.frame.point_shadow_light_index.is_none() {
            return Ok(());
        }

        // Матрицы граней кубической карты правосторонние (см. `point_shadow_matrices`),
        // то есть зеркальны относительно левосторонних камер движка. Меняем порядок обхода
        // граней, как при отрисовке отражений, чтобы лицевые грани остались лицевыми.
        let previous_direction = context.opengl.get_faces_manager().get_direction();
        context
            .opengl
            .get_faces_manager_mut()
            .set_direction(FrontFaceDirection::CounterClockwise);

        let draw_result = (|| -> SimpleResult<()> {
            let mut shader_guard =
                ProgramBindGuard::try_new(context.opengl, self.point_shadow_shader.get_id())?;
            shader_guard
                .set_uniform_data_set("shadow_matrices", &context.frame.point_shadow_matrices)?;
            shader_guard.set_uniform("light_pos", &context.frame.point_shadow_pos)?;
            shader_guard.set_uniform("far_plane", &context.frame.point_shadow_far_plane)?;
            draw_shadow_scene(&mut shader_guard, context.frame, context.cache)
        })();

        // Гарантированно восстанавливаем обход граней даже при ошибке
        context
            .opengl
            .get_faces_manager_mut()
            .set_direction(previous_direction);

        draw_result
    }
}
