//! Проходы отражений

use super::super::utils::{reflected_skybox_view_projection, reflection_matrix};
use super::base::{PassContext, PassStage, RenderPass};
use super::batch::{
    draw_mesh_items, draw_skybox, group_mirrors_by_plane, orient_clip_plane,
    upload_mesh_batch_uniforms,
};
use crate::graphics::Mesh;
use crate::opengl::buffer_object::OpenGlMesh;
use crate::opengl::context::OpenGlContext;
use crate::opengl::faces::FrontFaceDirection;
use crate::opengl::frame_buffer::{CubemapDepthBuffer, FrameBuffer, FrameBufferType};
use crate::opengl::queue::RenderQueueCommandProducer;
use crate::opengl::shader::{ProgramBindGuard, ShaderProgram};
use crate::opengl::texture::TextureUnit;
use crate::opengl::texture::{MipmappedTextureTarget, TextureBindingGuard};
use glam::Vec4;
use simple_error::{SimpleResult, simple_error};
use std::num::NonZeroU32;
use std::sync::Arc;

/// Проход планарных отражений.
///
/// Работает в стадии [`PassStage::Opaque`], потому что рисует поверхности зеркал
/// в главный буфер кадра. Для каждой уникальной плоскости отражения проход сначала
/// рендерит отражённую сцену в собственный буфер кадра, а затем рисует поверхности
/// зеркал этой плоскости с полученной текстурой.
pub struct PlanarReflectionPass {
    /// Буфер кадра для зеркальных отражений (принадлежит самому проходу)
    mirror_frame_buffer: FrameBuffer,
    /// Шейдерная программа для отрисовки непрозрачной геометрии
    main_shader: Arc<ShaderProgram>,
    /// Идентификатор зеркальной шейдерной программы
    mirror_shader: Arc<ShaderProgram>,
    /// Буфер кадра карты теней для удаленного источника
    shadow_frame_buffer: Arc<FrameBuffer>,
    /// Буфер кадра карты теней для прожекторов
    spot_shadow_frame_buffer: Arc<FrameBuffer>,
    /// Буфер кадра карты теней для точечных источников света
    point_shadow_buffer: Arc<CubemapDepthBuffer>,
    /// Шейдерная программа для отрисовки скайбокса
    skybox_shader: Arc<ShaderProgram>,
    /// Полигональная сетка скайбокса
    skybox_cube_mesh: OpenGlMesh,
}
impl PlanarReflectionPass {
    /// Создаёт проход планарного отражения с собственным буфером кадра
    pub async fn try_new(
        render_producer: RenderQueueCommandProducer,
        width: u32,
        height: u32,
        main_shader: Arc<ShaderProgram>,
        mirror_shader: Arc<ShaderProgram>,
        shadow_frame_buffer: Arc<FrameBuffer>,
        spot_shadow_frame_buffer: Arc<FrameBuffer>,
        point_shadow_buffer: Arc<CubemapDepthBuffer>,
        skybox_shader: Arc<ShaderProgram>,
    ) -> SimpleResult<Self> {
        let mirror_frame_buffer =
            FrameBuffer::try_new(render_producer.clone(), width, height, None).await?;
        let cube = Mesh::try_new_cube(None, None)?;
        let skybox_cube_mesh =
            OpenGlMesh::try_new_async(render_producer.clone(), &cube, None, None).await?;
        Ok(Self {
            mirror_frame_buffer,
            main_shader,
            mirror_shader,
            shadow_frame_buffer,
            spot_shadow_frame_buffer,
            point_shadow_buffer,
            skybox_shader,
            skybox_cube_mesh,
        })
    }
}
impl RenderPass for PlanarReflectionPass {
    fn name(&self) -> &'static str {
        "PlanarReflectionPass"
    }

    /// Проход пишет зеркало в главный буфер, поэтому относится к `Opaque`.
    /// Рендер отражённой сцены в собственный FBO выполняется внутри прохода;
    /// при необходимости его можно вынести в отдельный `PrePass`.
    fn stage(&self) -> PassStage {
        PassStage::Opaque
    }

    fn on_resize(
        &mut self,
        context: &mut OpenGlContext,
        width: u32,
        height: u32,
    ) -> SimpleResult<()> {
        self.mirror_frame_buffer.resize(context, width, height)
    }

    fn execute(&mut self, context: &mut PassContext) -> SimpleResult<()> {
        // Если в кадре нет зеркал — ничего не делаем
        if context.frame.mirror_items.is_empty() {
            return Ok(());
        }

        let unit = TextureUnit::from_index(0)
            .ok_or_else(|| simple_error!("Texture unit 0 is unavailable"))?;

        // Дескриптор FBO запрашиваем один раз на кадр, а не на каждое зеркало
        let mirror_fb_id = self.mirror_frame_buffer.get_id();
        let mirror_texture_id = context
            .opengl
            .get_handlers_registry()
            .get_frame_buffers_mapper()
            .get_native_descriptor(mirror_fb_id)
            .map(|descriptor| descriptor.get_texture_id())
            .ok_or_else(|| simple_error!("Frame buffer {} not found", mirror_fb_id))?;

        // Зеркала с общей плоскостью переиспользуют один рендер отражённой сцены
        let groups = group_mirrors_by_plane(
            context
                .frame
                .mirror_items
                .iter()
                .map(|mirror| mirror.world_plane),
        );

        // Общие uniform-ы основного шейдера загружаем один раз на проход:
        // их значения хранятся в объекте программы и сохраняются между привязками.
        // Плоскость отсечения будет перезаписана для каждой группы ниже.
        {
            let mut shader_guard =
                ProgramBindGuard::try_new(context.opengl, self.main_shader.get_id())?;
            upload_mesh_batch_uniforms(&mut shader_guard, context.frame, Some(Vec4::ZERO))?;
        }

        // Плоскость отсечения включаем на весь проход, а не на каждое зеркало
        let previous_clip_enabled = context.opengl.get_clip_distance_manager().is_enabled(0);
        context.opengl.get_clip_distance_manager_mut().enable(0)?;

        let draw_result = self.draw_reflections(context, &groups, unit, mirror_texture_id);

        // Гарантированно восстанавливаем состояние отсечения даже при ошибке
        context
            .opengl
            .get_clip_distance_manager_mut()
            .set_enabled(0, previous_clip_enabled)?;

        draw_result
    }
}
impl PlanarReflectionPass {
    /// Отрисовать отражения для каждой уникальной плоскости и поверхности зеркал с ними
    fn draw_reflections(
        &self,
        context: &mut PassContext,
        groups: &[(Vec4, Vec<usize>)],
        unit: TextureUnit,
        mirror_texture_id: NonZeroU32,
    ) -> SimpleResult<()> {
        for (plane, mirror_indices) in groups {
            let reflection = reflection_matrix(*plane);
            let reflection_view_projection = context.frame.view_projection * reflection;
            let clip_plane = orient_clip_plane(*plane, context.frame.camera_world_pos);

            // 1. Рендерим отражённую сцену в зеркальный FBO — один раз на плоскость
            //    (привязку главного буфера восстановит следующий шаг)
            self.mirror_frame_buffer
                .bind_without_restore(context.opengl)?;

            {
                let mut shader_guard =
                    ProgramBindGuard::try_new(context.opengl, self.main_shader.get_id())?;
                shader_guard.set_uniform("clip_plane", &clip_plane)?;

                let previous_direction = shader_guard
                    .get_context()
                    .get_faces_manager()
                    .get_direction();
                shader_guard
                    .get_context_mut()
                    .get_faces_manager_mut()
                    .set_direction(FrontFaceDirection::CounterClockwise);

                let reflection_result = (|| -> SimpleResult<()> {
                    let opengl = shader_guard.get_context_mut();
                    opengl.get_frame_buffer_cleaner().clean(
                        opengl,
                        Some(&[FrameBufferType::ColorBuffer, FrameBufferType::DepthBuffer]),
                    )?;

                    draw_mesh_items(
                        &mut shader_guard,
                        &self.shadow_frame_buffer,
                        &self.spot_shadow_frame_buffer,
                        &self.point_shadow_buffer,
                        context.cache,
                        &context.frame.regular_items,
                        reflection_view_projection,
                    )
                })();

                // Гарантированно восстанавливаем обход граней даже при ошибке
                shader_guard
                    .get_context_mut()
                    .get_faces_manager_mut()
                    .set_direction(previous_direction);

                reflection_result?;
            }

            // 2. Рисуем скайбокс отражённой сцены в зеркальном буфере
            {
                let reflection_vp_no_translation = reflected_skybox_view_projection(
                    context.frame.projection,
                    context.frame.view,
                    reflection,
                );

                // Отражение меняет порядок обхода граней, поэтому разворачиваем лицевые грани
                let prev_direction = context.opengl.get_faces_manager().get_direction();
                context
                    .opengl
                    .get_faces_manager_mut()
                    .set_direction(FrontFaceDirection::CounterClockwise);

                // Шейдер скайбокса не пишет gl_ClipDistance, поэтому отсечение по
                // плоскости зеркала на время отрисовки неба отключаем
                let prev_clip_enabled = context.opengl.get_clip_distance_manager().is_enabled(0);
                let skybox_result = (|| -> SimpleResult<()> {
                    context.opengl.get_clip_distance_manager_mut().disable(0)?;
                    draw_skybox(
                        context.opengl,
                        context.cache,
                        self.skybox_shader.get_id(),
                        &self.skybox_cube_mesh,
                        context.frame.skybox_cubemap_id,
                        context.frame.skybox_tint,
                        context.frame.skybox_intensity,
                        reflection_vp_no_translation,
                    )
                })();

                // Гарантированно восстанавливаем состояние, даже если отрисовка вернула ошибку
                context
                    .opengl
                    .get_faces_manager_mut()
                    .set_direction(prev_direction);
                context
                    .opengl
                    .get_clip_distance_manager_mut()
                    .set_enabled(0, prev_clip_enabled)?;
                skybox_result?;
            }

            // 3. Рисуем сами зеркала с текстурой отражения в основной буфер
            FrameBuffer::bind_default(context.opengl)?;

            for mirror_index in mirror_indices {
                let mirror = &context.frame.mirror_items[*mirror_index];
                let Some(gl_mesh) = context.cache.get_mesh(mirror.mesh_id) else {
                    continue;
                };

                let mut shader_guard =
                    ProgramBindGuard::try_new(context.opengl, self.mirror_shader.get_id())?;
                shader_guard.set_uniform("model", &mirror.model)?;
                shader_guard.set_uniform("view_projection", &context.frame.view_projection)?;
                shader_guard
                    .set_uniform("reflection_view_projection", &reflection_view_projection)?;
                shader_guard.set_uniform("multiplier", &mirror.mirror_multiplier)?;
                shader_guard.set_uniform("opacity", &mirror.opacity)?;

                let bound_texture = TextureBindingGuard::try_new(
                    shader_guard.get_context_mut(),
                    MipmappedTextureTarget::Texture2d.into(),
                    mirror_texture_id,
                    unit,
                )?;
                gl_mesh.draw(bound_texture.get_context(), None)?;
            }
        }

        Ok(())
    }
}
