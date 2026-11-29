//! Различные лимиты GPU для OpenGL

use simple_error::{SimpleResult, simple_error};

/// Ограничения GPU
#[derive(Debug)]
pub struct Limits {
    /// Максимально допустимое число атрибутов вершины
    max_vertex_attribs: u32,
    /// Максимально допустимый размер текстуры
    max_texture_size: i32,
    /// Максимально допустимое смещение уровня детализации текстуры
    max_texture_lod_bias: f32,
}
impl Limits {
    /// Считать ограничения GPU из активного контекста OpenGL
    pub fn try_from_current_context() -> SimpleResult<Self> {
        let mut max_vertex_attribs_raw = 0;
        let mut max_texture_size = 0;
        let mut max_texture_lod_bias = 0.0;
        unsafe {
            gl::GetIntegerv(gl::MAX_VERTEX_ATTRIBS, &mut max_vertex_attribs_raw);
            gl::GetIntegerv(gl::MAX_TEXTURE_SIZE, &mut max_texture_size);
            gl::GetFloatv(gl::MAX_TEXTURE_LOD_BIAS, &mut max_texture_lod_bias);
        }

        let max_vertex_attribs =
            u32::try_from(max_vertex_attribs_raw).map_err(|err| simple_error!(err.to_string()))?;

        Ok(Self {
            max_vertex_attribs,
            max_texture_size,
            max_texture_lod_bias,
        })
    }

    /// Получить максимально допустимое число атрибутов вершины
    pub fn get_max_vertex_attribs(&self) -> u32 {
        self.max_vertex_attribs
    }

    /// Получить максимально допустимый размер текстуры
    pub fn get_max_texture_size(&self) -> i32 {
        self.max_texture_size
    }

    /// Получить максимально допустимое смещение уровня детализации текстуры
    pub fn get_max_texture_lod_bias(&self) -> f32 {
        self.max_texture_lod_bias
    }
}
