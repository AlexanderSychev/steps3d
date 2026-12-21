//! Uniform-переменные для шейдеров

use simple_error::{SimpleResult, simple_error};
use std::collections::HashMap;
use std::num::NonZeroU32;

/// Метаданные uniform-переменной
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UniformMetadata {
    /// Позиция переменной
    location: i32,
    /// OpenGL-тип переменной
    opengl_type: u32,
    /// Размер массива
    array_size: i32,
}
impl UniformMetadata {
    /// Собрать метаданные uniform-переменных для шейдерной программы.
    /// Функция должна вызываться только при создании программы.
    pub(super) fn get_for_program(
        program_id: NonZeroU32,
    ) -> SimpleResult<HashMap<String, UniformMetadata>> {
        let mut active_uniforms = 0;
        let mut max_name_len = 0;
        unsafe {
            gl::GetProgramiv(program_id.get(), gl::ACTIVE_UNIFORMS, &mut active_uniforms);
            gl::GetProgramiv(
                program_id.get(),
                gl::ACTIVE_UNIFORM_MAX_LENGTH,
                &mut max_name_len,
            );
        }

        if active_uniforms <= 0 || max_name_len <= 0 {
            return Ok(HashMap::new());
        }

        let count = usize::try_from(active_uniforms)
            .map_err(|_| simple_error!("Invalid active uniforms count: {active_uniforms}"))?;
        let buf_len = usize::try_from(max_name_len)
            .map_err(|_| simple_error!("Invalid uniform max name length: {max_name_len}"))?;

        let mut locations = HashMap::with_capacity(count);
        let mut name_buf = vec![0u8; buf_len];

        for index in 0..count as u32 {
            let mut written_len = 0;
            let mut array_size = 0;
            let mut opengl_type = 0;

            unsafe {
                gl::GetActiveUniform(
                    program_id.get(),
                    index,
                    max_name_len,
                    &mut written_len,
                    &mut array_size,
                    &mut opengl_type,
                    name_buf.as_mut_ptr().cast::<gl::types::GLchar>(),
                );
            }

            let written_len = usize::try_from(written_len)
                .unwrap_or(0)
                .min(name_buf.len());
            let name_slice = &name_buf[..written_len];

            // Для массивов в GLSL драйвер может вернуть имя вида "lights[0]".
            // Если нужно обращаться и по "lights", и по "lights[0]", сохраняем оба ключа.
            let name = String::from_utf8_lossy(name_slice).into_owned();
            let location = unsafe {
                gl::GetUniformLocation(
                    program_id.get(),
                    name_buf.as_ptr().cast::<gl::types::GLchar>(),
                )
            };

            if location >= 0 {
                if let Some(base_name) = name.strip_suffix("[0]") {
                    locations.insert(
                        base_name.to_owned(),
                        UniformMetadata {
                            location,
                            opengl_type,
                            array_size,
                        },
                    );
                }
                locations.insert(
                    name,
                    UniformMetadata {
                        location,
                        opengl_type,
                        array_size,
                    },
                );
            }
        }

        Ok(locations)
    }

    /// Получить позицию переменной
    pub fn get_location(&self) -> i32 {
        self.location
    }

    /// Получить OpenGL-тип переменной
    pub fn get_opengl_type(&self) -> u32 {
        self.opengl_type
    }

    /// Получить размер массива
    pub fn get_array_size(&self) -> i32 {
        self.array_size
    }
}

/// Значение, совместимое с типом GLSL uniform-переменной.
///
/// Реализация задаёт загрузку как одиночного значения, так и среза элементов.
pub trait UniformData: Sized {
    /// Проверить на совместимость с типом данных OpenGL.
    fn is_compatible_with(opengl_type: u32) -> bool;

    /// Загрузить срез значений. Число элементов выводится из длины среза.
    fn set_uniform_values(values: &[Self], location: i32) -> SimpleResult<()>;

    /// Загрузить одно значение.
    fn set_uniform_value(&self, location: i32) -> SimpleResult<()> {
        Self::set_uniform_values(std::slice::from_ref(self), location)
    }
}

/// Преобразовать длину среза в GLsizei, не допуская переполнения.
fn gl_uniform_count<T>(values: &[T]) -> SimpleResult<i32> {
    i32::try_from(values.len())
        .map_err(|err| simple_error!("Uniform data set size cannot be converted to GLsizei: {err}"))
}

/// Упаковать значения в плотный массив компонентов для OpenGL.
/// Не полагаемся на layout Rust/glam-типов в памяти.
fn flatten_components<T, const N: usize>(
    values: &[T],
    mut to_components: impl FnMut(&T) -> [f32; N],
) -> Vec<f32> {
    let mut result = Vec::with_capacity(values.len().saturating_mul(N));
    for value in values {
        result.extend_from_slice(&to_components(value));
    }
    result
}

// -----------------------
// - Передача примитивов -
// -----------------------

// Проверка типов sampler, которые передаются через glUniform1i.
fn is_sampler_type(opengl_type: u32) -> bool {
    matches!(
        opengl_type,
        gl::SAMPLER_1D
            | gl::SAMPLER_2D
            | gl::SAMPLER_3D
            | gl::SAMPLER_CUBE
            | gl::SAMPLER_1D_SHADOW
            | gl::SAMPLER_2D_SHADOW
            | gl::SAMPLER_CUBE_SHADOW
            | gl::SAMPLER_1D_ARRAY
            | gl::SAMPLER_2D_ARRAY
            | gl::SAMPLER_1D_ARRAY_SHADOW
            | gl::SAMPLER_2D_ARRAY_SHADOW
            | gl::SAMPLER_2D_MULTISAMPLE
            | gl::SAMPLER_2D_MULTISAMPLE_ARRAY
            | gl::SAMPLER_BUFFER
            | gl::SAMPLER_2D_RECT
            | gl::SAMPLER_2D_RECT_SHADOW
            | gl::INT_SAMPLER_1D
            | gl::INT_SAMPLER_2D
            | gl::INT_SAMPLER_3D
            | gl::INT_SAMPLER_CUBE
            | gl::INT_SAMPLER_1D_ARRAY
            | gl::INT_SAMPLER_2D_ARRAY
            | gl::INT_SAMPLER_2D_MULTISAMPLE
            | gl::INT_SAMPLER_2D_MULTISAMPLE_ARRAY
            | gl::INT_SAMPLER_BUFFER
            | gl::INT_SAMPLER_2D_RECT
            | gl::UNSIGNED_INT_SAMPLER_1D
            | gl::UNSIGNED_INT_SAMPLER_2D
            | gl::UNSIGNED_INT_SAMPLER_3D
            | gl::UNSIGNED_INT_SAMPLER_CUBE
            | gl::UNSIGNED_INT_SAMPLER_1D_ARRAY
            | gl::UNSIGNED_INT_SAMPLER_2D_ARRAY
            | gl::UNSIGNED_INT_SAMPLER_2D_MULTISAMPLE
            | gl::UNSIGNED_INT_SAMPLER_2D_MULTISAMPLE_ARRAY
            | gl::UNSIGNED_INT_SAMPLER_BUFFER
            | gl::UNSIGNED_INT_SAMPLER_2D_RECT
    )
}

// Передача 32-битного целого числа со знаком
impl UniformData for i32 {
    fn is_compatible_with(opengl_type: u32) -> bool {
        opengl_type == gl::INT || is_sampler_type(opengl_type)
    }

    fn set_uniform_values(values: &[Self], location: i32) -> SimpleResult<()> {
        if values.is_empty() {
            return Ok(());
        }
        let count = gl_uniform_count(values)?;
        unsafe {
            gl::Uniform1iv(location, count, values.as_ptr());
        }
        Ok(())
    }
}

// Передача 32-битного целого числа без знака
impl UniformData for u32 {
    fn is_compatible_with(opengl_type: u32) -> bool {
        opengl_type == gl::UNSIGNED_INT
    }

    fn set_uniform_values(values: &[Self], location: i32) -> SimpleResult<()> {
        if values.is_empty() {
            return Ok(());
        }
        let count = gl_uniform_count(values)?;
        unsafe {
            gl::Uniform1uiv(location, count, values.as_ptr());
        }
        Ok(())
    }
}

// Передача 32-битного числа с плавающей точкой
impl UniformData for f32 {
    fn is_compatible_with(opengl_type: u32) -> bool {
        opengl_type == gl::FLOAT
    }

    fn set_uniform_values(values: &[Self], location: i32) -> SimpleResult<()> {
        if values.is_empty() {
            return Ok(());
        }
        let count = gl_uniform_count(values)?;
        unsafe {
            gl::Uniform1fv(location, count, values.as_ptr());
        }
        Ok(())
    }
}

// ---------------------
// - Передача векторов -
// ---------------------

use glam::{Vec2, Vec3, Vec4};

// Передача двухмерного вектора
impl UniformData for Vec2 {
    fn is_compatible_with(opengl_type: u32) -> bool {
        opengl_type == gl::FLOAT_VEC2
    }

    fn set_uniform_values(values: &[Self], location: i32) -> SimpleResult<()> {
        if values.is_empty() {
            return Ok(());
        }
        let count = gl_uniform_count(values)?;
        let packed = flatten_components(values, |value| value.to_array());
        unsafe {
            gl::Uniform2fv(location, count, packed.as_ptr());
        }
        Ok(())
    }
}

// Передача трехмерного вектора
impl UniformData for Vec3 {
    fn is_compatible_with(opengl_type: u32) -> bool {
        opengl_type == gl::FLOAT_VEC3
    }

    fn set_uniform_values(values: &[Self], location: i32) -> SimpleResult<()> {
        if values.is_empty() {
            return Ok(());
        }
        let count = gl_uniform_count(values)?;
        let packed = flatten_components(values, |value| value.to_array());
        unsafe {
            gl::Uniform3fv(location, count, packed.as_ptr());
        }
        Ok(())
    }
}

// Передача четырехмерного вектора
impl UniformData for Vec4 {
    fn is_compatible_with(opengl_type: u32) -> bool {
        opengl_type == gl::FLOAT_VEC4
    }

    fn set_uniform_values(values: &[Self], location: i32) -> SimpleResult<()> {
        if values.is_empty() {
            return Ok(());
        }
        let count = gl_uniform_count(values)?;
        let packed = flatten_components(values, |value| value.to_array());
        unsafe {
            gl::Uniform4fv(location, count, packed.as_ptr());
        }
        Ok(())
    }
}

// -------------------
// - Передача цветов -
// -------------------

use palette::{LinSrgb, LinSrgba, Srgb, Srgba};

impl UniformData for LinSrgb<f32> {
    fn is_compatible_with(opengl_type: u32) -> bool {
        opengl_type == gl::FLOAT_VEC3
    }

    fn set_uniform_values(values: &[Self], location: i32) -> SimpleResult<()> {
        if values.is_empty() {
            return Ok(());
        }
        let count = gl_uniform_count(values)?;
        let packed = flatten_components(values, |value| (*value).into());
        unsafe {
            gl::Uniform3fv(location, count, packed.as_ptr());
        }
        Ok(())
    }
}

impl UniformData for Srgb<f32> {
    fn is_compatible_with(opengl_type: u32) -> bool {
        opengl_type == gl::FLOAT_VEC3
    }

    fn set_uniform_values(values: &[Self], location: i32) -> SimpleResult<()> {
        if values.is_empty() {
            return Ok(());
        }
        let count = gl_uniform_count(values)?;
        let packed = flatten_components(values, |value| (*value).into());
        unsafe {
            gl::Uniform3fv(location, count, packed.as_ptr());
        }
        Ok(())
    }
}

impl UniformData for LinSrgba<f32> {
    fn is_compatible_with(opengl_type: u32) -> bool {
        opengl_type == gl::FLOAT_VEC4
    }

    fn set_uniform_values(values: &[Self], location: i32) -> SimpleResult<()> {
        if values.is_empty() {
            return Ok(());
        }
        let count = gl_uniform_count(values)?;
        let packed = flatten_components(values, |value| (*value).into());
        unsafe {
            gl::Uniform4fv(location, count, packed.as_ptr());
        }
        Ok(())
    }
}

impl UniformData for Srgba<f32> {
    fn is_compatible_with(opengl_type: u32) -> bool {
        opengl_type == gl::FLOAT_VEC4
    }

    fn set_uniform_values(values: &[Self], location: i32) -> SimpleResult<()> {
        if values.is_empty() {
            return Ok(());
        }
        let count = gl_uniform_count(values)?;
        let packed = flatten_components(values, |value| (*value).into());
        unsafe {
            gl::Uniform4fv(location, count, packed.as_ptr());
        }
        Ok(())
    }
}

impl UniformData for Srgba<u8> {
    fn is_compatible_with(opengl_type: u32) -> bool {
        opengl_type == gl::FLOAT_VEC4
    }

    fn set_uniform_values(values: &[Self], location: i32) -> SimpleResult<()> {
        if values.is_empty() {
            return Ok(());
        }
        let count = gl_uniform_count(values)?;
        let floats: Vec<LinSrgba<f32>> = values.iter().map(|value| value.into_linear()).collect();
        let packed = flatten_components(&floats, |value| {
            [value.red, value.green, value.blue, value.alpha]
        });
        unsafe {
            gl::Uniform4fv(location, count, packed.as_ptr());
        }
        Ok(())
    }
}

// -------------------
// - Передача матриц -
// -------------------

use glam::{Mat3, Mat4};

impl UniformData for Mat3 {
    fn is_compatible_with(opengl_type: u32) -> bool {
        opengl_type == gl::FLOAT_MAT3
    }

    fn set_uniform_values(values: &[Self], location: i32) -> SimpleResult<()> {
        if values.is_empty() {
            return Ok(());
        }
        let count = gl_uniform_count(values)?;
        let packed = flatten_components(values, |value| value.to_cols_array());
        unsafe {
            // false = GL_FALSE (glam хранит матрицы в column-major, как и OpenGL)
            gl::UniformMatrix3fv(location, count, gl::FALSE, packed.as_ptr());
        }
        Ok(())
    }
}

impl UniformData for Mat4 {
    fn is_compatible_with(opengl_type: u32) -> bool {
        opengl_type == gl::FLOAT_MAT4
    }

    fn set_uniform_values(values: &[Self], location: i32) -> SimpleResult<()> {
        if values.is_empty() {
            return Ok(());
        }
        let count = gl_uniform_count(values)?;
        let packed = flatten_components(values, |value| value.to_cols_array());
        unsafe {
            gl::UniformMatrix4fv(location, count, gl::FALSE, packed.as_ptr());
        }
        Ok(())
    }
}

impl UniformData for bool {
    fn is_compatible_with(opengl_type: u32) -> bool {
        opengl_type == gl::BOOL
    }

    fn set_uniform_values(values: &[Self], location: i32) -> SimpleResult<()> {
        if values.is_empty() {
            return Ok(());
        }
        let count = gl_uniform_count(values)?;
        let packed: Vec<i32> = values.iter().map(|value| i32::from(*value)).collect();
        unsafe {
            gl::Uniform1iv(location, count, packed.as_ptr());
        }
        Ok(())
    }
}

use super::super::TextureUnit;

impl UniformData for TextureUnit {
    fn is_compatible_with(opengl_type: u32) -> bool {
        matches!(
            opengl_type,
            gl::SAMPLER_1D | gl::SAMPLER_2D | gl::SAMPLER_3D | gl::SAMPLER_CUBE
        )
    }

    fn set_uniform_values(values: &[Self], location: i32) -> SimpleResult<()> {
        if values.is_empty() {
            return Ok(());
        }

        let mut transformed_values: Vec<i32> = Vec::with_capacity(values.len());
        for value in values {
            let transformed_value =
                i32::try_from(value.index()).map_err(|err| simple_error!(err.to_string()))?;
            transformed_values.push(transformed_value);
        }

        let count = gl_uniform_count(values)?;
        unsafe {
            gl::Uniform1iv(location, count, transformed_values.as_ptr());
        }
        Ok(())
    }
}

// TODO: Добавить другие реализации "UniformData" по необходимости

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalar_uniform_types_match_their_glsl_types() {
        assert!(<i32 as UniformData>::is_compatible_with(gl::INT));
        assert!(<u32 as UniformData>::is_compatible_with(gl::UNSIGNED_INT));
        assert!(<f32 as UniformData>::is_compatible_with(gl::FLOAT));
        assert!(<bool as UniformData>::is_compatible_with(gl::BOOL));

        assert!(!<i32 as UniformData>::is_compatible_with(gl::UNSIGNED_INT));
        assert!(!<u32 as UniformData>::is_compatible_with(gl::INT));
        assert!(!<f32 as UniformData>::is_compatible_with(gl::INT));
        assert!(!<bool as UniformData>::is_compatible_with(gl::FLOAT));
    }

    #[test]
    fn signed_integer_uniform_accepts_sampler_types() {
        let sampler_types = [
            gl::SAMPLER_1D,
            gl::SAMPLER_2D,
            gl::SAMPLER_3D,
            gl::SAMPLER_CUBE,
            gl::SAMPLER_1D_SHADOW,
            gl::SAMPLER_2D_SHADOW,
            gl::SAMPLER_CUBE_SHADOW,
            gl::SAMPLER_1D_ARRAY,
            gl::SAMPLER_2D_ARRAY,
            gl::SAMPLER_1D_ARRAY_SHADOW,
            gl::SAMPLER_2D_ARRAY_SHADOW,
            gl::SAMPLER_2D_MULTISAMPLE,
            gl::SAMPLER_2D_MULTISAMPLE_ARRAY,
            gl::SAMPLER_BUFFER,
            gl::SAMPLER_2D_RECT,
            gl::SAMPLER_2D_RECT_SHADOW,
            gl::INT_SAMPLER_1D,
            gl::INT_SAMPLER_2D,
            gl::INT_SAMPLER_3D,
            gl::INT_SAMPLER_CUBE,
            gl::INT_SAMPLER_1D_ARRAY,
            gl::INT_SAMPLER_2D_ARRAY,
            gl::INT_SAMPLER_2D_MULTISAMPLE,
            gl::INT_SAMPLER_2D_MULTISAMPLE_ARRAY,
            gl::INT_SAMPLER_BUFFER,
            gl::INT_SAMPLER_2D_RECT,
            gl::UNSIGNED_INT_SAMPLER_1D,
            gl::UNSIGNED_INT_SAMPLER_2D,
            gl::UNSIGNED_INT_SAMPLER_3D,
            gl::UNSIGNED_INT_SAMPLER_CUBE,
            gl::UNSIGNED_INT_SAMPLER_1D_ARRAY,
            gl::UNSIGNED_INT_SAMPLER_2D_ARRAY,
            gl::UNSIGNED_INT_SAMPLER_2D_MULTISAMPLE,
            gl::UNSIGNED_INT_SAMPLER_2D_MULTISAMPLE_ARRAY,
            gl::UNSIGNED_INT_SAMPLER_BUFFER,
            gl::UNSIGNED_INT_SAMPLER_2D_RECT,
        ];

        for sampler_type in sampler_types {
            assert!(
                <i32 as UniformData>::is_compatible_with(sampler_type),
                "sampler type 0x{sampler_type:04x} should accept glUniform1i"
            );
        }

        assert!(!<u32 as UniformData>::is_compatible_with(gl::SAMPLER_2D));
        assert!(!<f32 as UniformData>::is_compatible_with(gl::SAMPLER_2D));
    }

    #[test]
    fn vector_and_color_types_match_component_counts() {
        assert!(<Vec2 as UniformData>::is_compatible_with(gl::FLOAT_VEC2));
        assert!(<Vec3 as UniformData>::is_compatible_with(gl::FLOAT_VEC3));
        assert!(<Vec4 as UniformData>::is_compatible_with(gl::FLOAT_VEC4));
        assert!(<LinSrgb<f32> as UniformData>::is_compatible_with(
            gl::FLOAT_VEC3
        ));
        assert!(<Srgb<f32> as UniformData>::is_compatible_with(
            gl::FLOAT_VEC3
        ));
        assert!(<LinSrgba<f32> as UniformData>::is_compatible_with(
            gl::FLOAT_VEC4
        ));
        assert!(<Srgba<f32> as UniformData>::is_compatible_with(
            gl::FLOAT_VEC4
        ));

        assert!(!<Vec2 as UniformData>::is_compatible_with(gl::FLOAT_VEC3));
        assert!(!<Vec3 as UniformData>::is_compatible_with(gl::FLOAT_VEC4));
        assert!(!<Vec4 as UniformData>::is_compatible_with(gl::FLOAT_VEC3));
        assert!(!<LinSrgba<f32> as UniformData>::is_compatible_with(
            gl::FLOAT_VEC3
        ));
        assert!(!<Srgba<f32> as UniformData>::is_compatible_with(
            gl::FLOAT_VEC3
        ));
    }

    fn accepts_uniform_slice<T: UniformData>(_: &[T]) {}

    #[test]
    fn vecs_and_fixed_arrays_coerce_to_uniform_slices() {
        let values = vec![1.0f32, 2.0, 3.0];
        let fixed = [4.0f32, 5.0, 6.0];

        accepts_uniform_slice(&values);
        accepts_uniform_slice(&fixed);
    }

    #[test]
    fn vector_slices_are_packed_as_tightly_packed_components() {
        let values = [Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0)];

        let packed = flatten_components(&values, |value| value.to_array());

        assert_eq!(packed, vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    }

    #[test]
    fn matrix_types_match_dimensions() {
        assert!(<Mat3 as UniformData>::is_compatible_with(gl::FLOAT_MAT3));
        assert!(<Mat4 as UniformData>::is_compatible_with(gl::FLOAT_MAT4));

        assert!(!<Mat3 as UniformData>::is_compatible_with(gl::FLOAT_MAT4));
        assert!(!<Mat4 as UniformData>::is_compatible_with(gl::FLOAT_MAT3));
    }
}
