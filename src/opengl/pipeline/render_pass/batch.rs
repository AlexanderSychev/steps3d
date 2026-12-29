//! Общие утилиты для пакетной отрисовки

use super::PassContext;
use super::frame::{FramePacket, RenderItemSnapshot};
use crate::graphics::CubemapId;
use crate::opengl::buffer_object::OpenGlMesh;
use crate::opengl::context::OpenGlContext;
use crate::opengl::faces::CullFaceMode;
use crate::opengl::frame_buffer::{CubemapDepthBuffer, FrameBuffer};
use crate::opengl::handles::ShaderProgramId;
use crate::opengl::scene_cache::OpenGlSceneCacheReadGuard;
use crate::opengl::shader::{GpuLight, ProgramBindGuard};
use crate::opengl::stencil_and_depth::{CompareOperation, DepthState};
use crate::opengl::texture::TextureUnit;
use glam::Vec3;
use glam::{Mat4, Vec4};
use simple_error::{SimpleResult, simple_error};

/// Загрузить общие для пакета uniform-ы, не зависящие от конкретного меша.
///
/// Значения uniform-переменных хранятся в объекте шейдерной программы и сохраняются
/// между привязками, поэтому их достаточно загрузить один раз на проход.
pub fn upload_mesh_batch_uniforms(
    shader_guard: &mut ProgramBindGuard,
    frame: &FramePacket,
    clip_plane: Option<Vec4>,
) -> SimpleResult<()> {
    let diffuse_texture_unit =
        TextureUnit::from_index(0).ok_or_else(|| simple_error!("Texture unit 0 is unavailable"))?;
    let normal_unit =
        TextureUnit::from_index(1).ok_or_else(|| simple_error!("Texture unit 1 is unavailable"))?;
    let specular_unit =
        TextureUnit::from_index(2).ok_or_else(|| simple_error!("Texture unit 2 is unavailable"))?;
    let ambient_unit =
        TextureUnit::from_index(3).ok_or_else(|| simple_error!("Texture unit 3 is unavailable"))?;
    let displacement_unit =
        TextureUnit::from_index(4).ok_or_else(|| simple_error!("Texture unit 4 is unavailable"))?;
    let metallic_roughness_unit =
        TextureUnit::from_index(5).ok_or_else(|| simple_error!("Texture unit 5 is unavailable"))?;
    let emissive_unit =
        TextureUnit::from_index(6).ok_or_else(|| simple_error!("Texture unit 6 is unavailable"))?;
    let specular_color_unit =
        TextureUnit::from_index(7).ok_or_else(|| simple_error!("Texture unit 7 is unavailable"))?;
    let shadow_unit =
        TextureUnit::from_index(9).ok_or_else(|| simple_error!("Texture unit 9 is unavailable"))?;
    let point_shadow_unit = TextureUnit::from_index(10)
        .ok_or_else(|| simple_error!("Texture unit 10 is unavailable"))?;
    let spot_shadow_unit = TextureUnit::from_index(11)
        .ok_or_else(|| simple_error!("Texture unit 11 is unavailable"))?;

    shader_guard.set_uniform("ambient_color", &frame.ambient_color)?;
    GpuLight::upload_all(&frame.lights, shader_guard)?;
    shader_guard.set_uniform("diffuse_texture", &diffuse_texture_unit)?;
    shader_guard.set_uniform("normal_map", &normal_unit)?;
    shader_guard.set_uniform("specular_map", &specular_unit)?;
    shader_guard.set_uniform("ambient_map", &ambient_unit)?;
    shader_guard.set_uniform("displacement_map", &displacement_unit)?;
    shader_guard.set_uniform("metallic_roughness_map", &metallic_roughness_unit)?;
    shader_guard.set_uniform("emissive_map", &emissive_unit)?;
    shader_guard.set_uniform("specular_color_map", &specular_color_unit)?;
    shader_guard.set_uniform("use_clip_plane", &clip_plane.is_some())?;
    shader_guard.set_uniform("camera_position", &frame.camera_world_pos)?;
    shader_guard.set_uniform("light_space_matrix", &frame.light_space_matrix)?;
    shader_guard.set_uniform("shadow_map", &shadow_unit)?;
    shader_guard.set_uniform("has_shadow_map", &frame.shadow_light_index.is_some())?;
    shader_guard.set_uniform(
        "shadow_light_index",
        &frame.shadow_light_index.unwrap_or(-1),
    )?;
    shader_guard.set_uniform("spot_light_space_matrix", &frame.spot_light_space_matrix)?;
    shader_guard.set_uniform("spot_shadow_map", &spot_shadow_unit)?;
    shader_guard.set_uniform(
        "has_spot_shadow_map",
        &frame.spot_shadow_light_index.is_some(),
    )?;
    shader_guard.set_uniform(
        "spot_shadow_light_index",
        &frame.spot_shadow_light_index.unwrap_or(-1),
    )?;
    shader_guard.set_uniform("point_shadow_map", &point_shadow_unit)?;
    shader_guard.set_uniform(
        "has_point_shadow_map",
        &frame.point_shadow_light_index.is_some(),
    )?;
    shader_guard.set_uniform(
        "point_shadow_light_index",
        &frame.point_shadow_light_index.unwrap_or(-1),
    )?;
    shader_guard.set_uniform("point_shadow_far_plane", &frame.point_shadow_far_plane)?;

    if let Some(plane) = clip_plane {
        shader_guard.set_uniform("clip_plane", &plane)?;
    }

    Ok(())
}

/// Отрисовать меши пакета с уже привязанным и настроенным шейдером
pub fn draw_mesh_items(
    shader_guard: &mut ProgramBindGuard,
    shadow_frame_buffer: &FrameBuffer,
    spot_shadow_frame_buffer: &FrameBuffer,
    point_shadow_buffer: &CubemapDepthBuffer,
    cache: &OpenGlSceneCacheReadGuard,
    items: &[RenderItemSnapshot],
    view_projection: Mat4,
) -> SimpleResult<()> {
    let diffuse_unit =
        TextureUnit::from_index(0).ok_or_else(|| simple_error!("Texture unit 0 is unavailable"))?;
    let normal_unit =
        TextureUnit::from_index(1).ok_or_else(|| simple_error!("Texture unit 1 is unavailable"))?;
    let specular_unit =
        TextureUnit::from_index(2).ok_or_else(|| simple_error!("Texture unit 2 is unavailable"))?;
    let ambient_unit =
        TextureUnit::from_index(3).ok_or_else(|| simple_error!("Texture unit 3 is unavailable"))?;
    let displacement_unit =
        TextureUnit::from_index(4).ok_or_else(|| simple_error!("Texture unit 4 is unavailable"))?;
    let metallic_roughness_unit =
        TextureUnit::from_index(5).ok_or_else(|| simple_error!("Texture unit 5 is unavailable"))?;
    let emissive_unit =
        TextureUnit::from_index(6).ok_or_else(|| simple_error!("Texture unit 6 is unavailable"))?;
    let specular_color_unit =
        TextureUnit::from_index(7).ok_or_else(|| simple_error!("Texture unit 7 is unavailable"))?;
    let cubemap_unit =
        TextureUnit::from_index(8).ok_or_else(|| simple_error!("Texture unit 8 is unavailable"))?;
    let shadow_unit =
        TextureUnit::from_index(9).ok_or_else(|| simple_error!("Texture unit 9 is unavailable"))?;
    let point_shadow_unit = TextureUnit::from_index(10)
        .ok_or_else(|| simple_error!("Texture unit 10 is unavailable"))?;
    let spot_shadow_unit = TextureUnit::from_index(11)
        .ok_or_else(|| simple_error!("Texture unit 11 is unavailable"))?;

    for item in items {
        let Some(gl_mesh) = cache.get_mesh(item.mesh_id) else {
            continue;
        };

        let mvp = view_projection * item.model;
        shader_guard.set_uniform("model", &item.model)?;
        shader_guard.set_uniform("model_view_projection", &mvp)?;
        shader_guard.set_uniform("normal_matrix", &item.normal_matrix)?;
        shader_guard.set_uniform("object_color", &item.base_color)?;
        shader_guard.set_uniform("normal_scale", &item.normal_scale)?;
        shader_guard.set_uniform("ambient_strength", &item.ambient_strength)?;
        shader_guard.set_uniform("metallic_factor", &item.metallic_factor)?;
        shader_guard.set_uniform("roughness_factor", &item.roughness_factor)?;
        shader_guard.set_uniform("specular_map_alpha", &item.specular_map_alpha)?;
        shader_guard.set_uniform("emissive_color", &item.emissive_color)?;
        shader_guard.set_uniform("specular_color_factor", &item.specular_color_factor)?;
        shader_guard.set_uniform("has_specular_color_map", &item.has_specular_color_map)?;
        shader_guard.set_uniform("has_displacement_map", &item.displacement_map_id.is_some())?;
        shader_guard.set_uniform("displacement_scale", &item.displacement_scale)?;

        let cubemap = cache.get_cubemap(item.cubemap_id);
        if cubemap.is_some() {
            shader_guard.set_uniform("cubemap", &cubemap_unit)?;
        }
        shader_guard.set_uniform("use_cubemap", &cubemap.is_some())?;
        shader_guard.set_uniform("reflection_strength", &item.reflection_strength)?;
        shader_guard.set_uniform("reflection_tint", &item.reflection_tint)?;
        shader_guard.set_uniform("specular_color", &item.specular_color)?;
        shader_guard.set_uniform("specular_strength", &item.specular_strength)?;
        shader_guard.set_uniform("shininess", &item.shininess)?;

        let diffuse_tex = cache.get_texture_or_fallback(item.texture_id);
        let normal_tex = cache.get_normal_or_fallback(item.normal_map_id);
        let specular_tex = cache.get_texture_or_fallback(item.specular_map_id);
        let ambient_tex = cache.get_texture_or_fallback(item.ambient_map_id);
        let displacement_tex = cache.get_texture_or_fallback(item.displacement_map_id);
        let metallic_roughness_tex = cache.get_texture_or_fallback(item.metallic_roughness_map_id);
        let emissive_tex = cache.get_texture_or_fallback(item.emissive_map_id);
        let specular_color_tex = cache.get_texture_or_fallback(item.specular_color_map_id);

        let mut bound_diffuse = diffuse_tex.bind(shader_guard.get_context_mut(), diffuse_unit)?;
        let mut bound_normal = normal_tex.bind(bound_diffuse.get_context_mut(), normal_unit)?;
        let mut bound_specular =
            specular_tex.bind(bound_normal.get_context_mut(), specular_unit)?;
        let mut bound_ambient = ambient_tex.bind(bound_specular.get_context_mut(), ambient_unit)?;
        let mut bound_displacement =
            displacement_tex.bind(bound_ambient.get_context_mut(), displacement_unit)?;
        let mut bound_metallic_roughness = metallic_roughness_tex.bind(
            bound_displacement.get_context_mut(),
            metallic_roughness_unit,
        )?;
        let mut bound_emissive =
            emissive_tex.bind(bound_metallic_roughness.get_context_mut(), emissive_unit)?;
        let mut bound_specular_color =
            specular_color_tex.bind(bound_emissive.get_context_mut(), specular_color_unit)?;
        let mut bound_shadow = shadow_frame_buffer
            .bind_texture(bound_specular_color.get_context_mut(), shadow_unit)?;
        let mut bound_spot_shadow = spot_shadow_frame_buffer
            .bind_texture(bound_shadow.get_context_mut(), spot_shadow_unit)?;
        let mut bound_point_shadow = point_shadow_buffer
            .bind_texture(bound_spot_shadow.get_context_mut(), point_shadow_unit)?;

        if let Some(cubemap) = cubemap {
            let bound_cubemap = cubemap.bind(bound_point_shadow.get_context_mut(), cubemap_unit)?;
            gl_mesh.draw(bound_cubemap.get_context(), None)?;
        } else {
            gl_mesh.draw(bound_point_shadow.get_context(), None)?;
        }
    }

    Ok(())
}

/// Погрешность сравнения плоскостей отражения
const MIRROR_PLANE_EPSILON: f32 = 1e-4;

/// Проверить, что две плоскости практически совпадают
fn planes_are_close(a: Vec4, b: Vec4) -> bool {
    (a - b).abs().max_element() <= MIRROR_PLANE_EPSILON
}

/// Сгруппировать зеркала по плоскости отражения.
///
/// Возвращает плоскости и индексы зеркал кадра, которые их используют.
pub fn group_mirrors_by_plane<I>(planes: I) -> Vec<(Vec4, Vec<usize>)>
where
    I: IntoIterator<Item = Vec4>,
{
    let mut groups: Vec<(Vec4, Vec<usize>)> = Vec::new();

    for (index, plane) in planes.into_iter().enumerate() {
        match groups
            .iter_mut()
            .find(|(group_plane, _)| planes_are_close(*group_plane, plane))
        {
            Some((_, indices)) => indices.push(index),
            None => groups.push((plane, vec![index])),
        }
    }

    groups
}

/// Направить плоскость отсечения в сторону камеры
pub fn orient_clip_plane(plane: Vec4, camera_world_pos: Vec3) -> Vec4 {
    if plane.truncate().dot(camera_world_pos) + plane.w < 0.0 {
        -plane
    } else {
        plane
    }
}

/// Отрисовка набора мешей с общим шейдером
pub fn draw_mesh_batch(
    ctx: &mut PassContext,
    shader_id: ShaderProgramId,
    shadow_frame_buffer: &FrameBuffer,
    spot_shadow_frame_buffer: &FrameBuffer,
    point_shadow_buffer: &CubemapDepthBuffer,
    items: &[RenderItemSnapshot],
    view_projection: Mat4,
    clip_plane: Option<Vec4>,
) -> SimpleResult<()> {
    let mut shader_guard = ProgramBindGuard::try_new(ctx.opengl, shader_id)?;
    upload_mesh_batch_uniforms(&mut shader_guard, ctx.frame, clip_plane)?;

    let use_clip = clip_plane.is_some();

    // Включаем плоскость отсечения один раз на весь проход
    let prev_clip = shader_guard
        .get_context()
        .get_clip_distance_manager()
        .is_enabled(0);
    if use_clip {
        shader_guard
            .get_context_mut()
            .get_clip_distance_manager_mut()
            .enable(0)?;
    }

    let draw_result = draw_mesh_items(
        &mut shader_guard,
        shadow_frame_buffer,
        spot_shadow_frame_buffer,
        point_shadow_buffer,
        ctx.cache,
        items,
        view_projection,
    );

    if use_clip {
        shader_guard
            .get_context_mut()
            .get_clip_distance_manager_mut()
            .set_enabled(0, prev_clip)?;
    }

    draw_result
}

pub fn draw_skybox(
    opengl: &mut OpenGlContext,
    cache: &OpenGlSceneCacheReadGuard,
    skybox_shader_id: ShaderProgramId,
    cube_mesh: &OpenGlMesh,
    skybox_cubemap_id: Option<CubemapId>,
    skybox_tint: Option<Vec3>,
    skybox_intensity: Option<f32>,
    view_projection_no_translation: Mat4,
) -> SimpleResult<()> {
    let Some(cubemap) = cache.get_cubemap(skybox_cubemap_id) else {
        return Ok(());
    };

    let unit =
        TextureUnit::from_index(0).ok_or_else(|| simple_error!("Texture unit 0 is unavailable"))?;

    let mut shader_guard = ProgramBindGuard::try_new(opengl, skybox_shader_id)?;
    shader_guard.set_uniform(
        "view_projection_no_translation",
        &view_projection_no_translation,
    )?;
    shader_guard.set_uniform("skybox", &unit)?;
    shader_guard.set_uniform("tint", &skybox_tint.unwrap_or(Vec3::ONE))?;
    shader_guard.set_uniform("intensity", &skybox_intensity.unwrap_or(1.0_f32))?;

    let prev_depth_state = shader_guard
        .get_context()
        .get_depth_state_manager()
        .get_state();
    let prev_cull_mode = shader_guard.get_context().get_faces_manager().get_mode();

    {
        let opengl = shader_guard.get_context_mut();
        opengl.get_depth_state_manager_mut().set_state(
            DepthState::new()
                .with_compare(CompareOperation::LessEqual)
                .with_write(false),
        );
        opengl.get_faces_manager_mut().set_mode(CullFaceMode::Front);
    }

    let draw_result = {
        let bound_cubemap = cubemap.bind(shader_guard.get_context_mut(), unit)?;
        cube_mesh.draw(bound_cubemap.get_context(), None)
    };

    {
        let opengl = shader_guard.get_context_mut();
        opengl
            .get_depth_state_manager_mut()
            .set_state(prev_depth_state);
        opengl.get_faces_manager_mut().set_mode(prev_cull_mode);
    }

    draw_result
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Vec3, Vec4};

    #[test]
    fn mirrors_with_close_planes_share_a_group() {
        let groups = group_mirrors_by_plane(vec![
            Vec4::new(0.0, 0.0, 1.0, 0.0),
            Vec4::new(0.0, 0.0, 1.0, 1e-5),
            Vec4::new(0.0, 0.0, 1.0, 1.0),
        ]);

        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].1, vec![0, 1]);
        assert_eq!(groups[1].1, vec![2]);
    }

    #[test]
    fn distinct_planes_are_not_grouped() {
        let groups = group_mirrors_by_plane(vec![Vec4::X, Vec4::Y, Vec4::Z]);

        assert_eq!(groups.len(), 3);
        assert_eq!(
            groups
                .iter()
                .map(|(_, indices)| indices.len())
                .sum::<usize>(),
            3
        );
    }

    #[test]
    fn clip_plane_is_oriented_towards_the_camera() {
        let plane = Vec4::new(0.0, 0.0, 1.0, 0.0);

        assert_eq!(orient_clip_plane(plane, Vec3::new(0.0, 0.0, 5.0)), plane);
        assert_eq!(orient_clip_plane(plane, Vec3::new(0.0, 0.0, -5.0)), -plane);
    }
}
