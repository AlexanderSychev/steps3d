//! Различные лимиты GPU для OpenGL

use getset::CopyGetters;
use simple_error::{SimpleResult, simple_error};
use std::fmt::Display;

/// Ограничения GPU
#[derive(Debug, CopyGetters)]
pub struct Limits {
    /// Максимально допустимое число атрибутов вершины
    #[getset(get_copy = "pub with_prefix")]
    max_vertex_attribs: u32,
    /// Максимально допустимый размер текстуры
    #[getset(get_copy = "pub with_prefix")]
    max_texture_size: i32,
    /// Максимально допустимое смещение уровня детализации текстуры
    #[getset(get_copy = "pub with_prefix")]
    max_texture_lod_bias: f32,
    /// Максимально допустимое число элементов в текстурном массиве
    #[getset(get_copy = "pub with_prefix")]
    max_array_texture_layers: u32,
    /// Cколько текстурных слотов (`sampler2D`) можно использовать в одном фрагментном шейдере за один draw call
    #[getset(get_copy = "pub with_prefix")]
    max_texture_image_units: u32,
    /// Общее количество слотов `gl::TEXTURE0 + i`, в которые можно одновременно
    /// привязать текстуры через `gl::ActiveTexture`` на уровне контекста OpenGL
    #[getset(get_copy = "pub with_prefix")]
    max_combined_texture_image_units: u32,
    /// Максимально допустимый размер буфера отрисовки
    #[getset(get_copy = "pub with_prefix")]
    max_render_buffer_size: i32,
    #[getset(get_copy = "pub with_prefix")]
    max_color_attachments: u32,
    /// Максимально допустимое число плоскостей отсечения
    #[getset(get_copy = "pub with_prefix")]
    max_clip_distances: u32,
    /// Максимально допустимый размер стороны кубической текстуры
    #[getset(get_copy = "pub with_prefix")]
    max_cube_map_texture_size: i32,
}
impl Limits {
    /// Считать ограничения GPU из активного контекста OpenGL
    pub fn try_from_current_context() -> SimpleResult<Self> {
        let mut max_vertex_attribs_raw = 0;
        let mut max_texture_size = 0;
        let mut max_texture_lod_bias = 0.0;
        let mut max_array_texture_layers_raw = 0;
        let mut max_texture_image_units_raw = 0;
        let mut max_combined_texture_image_units_raw = 0;
        let mut max_render_buffer_size = 0;
        let mut max_color_attachments_raw = 0;
        let mut max_clip_distances_raw = 0;
        let mut max_cube_map_texture_size_raw = 0;
        unsafe {
            gl::GetIntegerv(gl::MAX_VERTEX_ATTRIBS, &mut max_vertex_attribs_raw);
            gl::GetIntegerv(gl::MAX_TEXTURE_SIZE, &mut max_texture_size);
            gl::GetFloatv(gl::MAX_TEXTURE_LOD_BIAS, &mut max_texture_lod_bias);
            gl::GetIntegerv(
                gl::MAX_ARRAY_TEXTURE_LAYERS,
                &mut max_array_texture_layers_raw,
            );
            gl::GetIntegerv(
                gl::MAX_TEXTURE_IMAGE_UNITS,
                &mut max_texture_image_units_raw,
            );
            gl::GetIntegerv(
                gl::MAX_COMBINED_TEXTURE_IMAGE_UNITS,
                &mut max_combined_texture_image_units_raw,
            );
            gl::GetIntegerv(gl::MAX_RENDERBUFFER_SIZE, &mut max_render_buffer_size);
            gl::GetIntegerv(gl::MAX_COLOR_ATTACHMENTS, &mut max_color_attachments_raw);
            gl::GetIntegerv(gl::MAX_CLIP_DISTANCES, &mut max_clip_distances_raw);
            gl::GetIntegerv(
                gl::MAX_CUBE_MAP_TEXTURE_SIZE,
                &mut max_cube_map_texture_size_raw,
            );
        }

        let max_vertex_attribs =
            u32::try_from(max_vertex_attribs_raw).map_err(|err| simple_error!(err.to_string()))?;
        let max_array_texture_layers = u32::try_from(max_array_texture_layers_raw)
            .map_err(|err| simple_error!(err.to_string()))?;
        let max_texture_image_units = u32::try_from(max_texture_image_units_raw)
            .map_err(|err| simple_error!(err.to_string()))?;
        let max_combined_texture_image_units = u32::try_from(max_combined_texture_image_units_raw)
            .map_err(|err| simple_error!(err.to_string()))?;
        let max_color_attachments = u32::try_from(max_color_attachments_raw)
            .map_err(|err| simple_error!(err.to_string()))?;
        let max_clip_distances =
            u32::try_from(max_clip_distances_raw).map_err(|err| simple_error!(err.to_string()))?;
        let max_cube_map_texture_size = i32::try_from(max_cube_map_texture_size_raw)
            .map_err(|err| simple_error!(err.to_string()))?;

        Ok(Self {
            max_vertex_attribs,
            max_texture_size,
            max_texture_lod_bias,
            max_array_texture_layers,
            max_texture_image_units,
            max_combined_texture_image_units,
            max_render_buffer_size,
            max_color_attachments,
            max_clip_distances,
            max_cube_map_texture_size,
        })
    }
}
impl Display for Limits {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(
            f,
            "GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS = {}",
            self.max_combined_texture_image_units
        )
    }
}
