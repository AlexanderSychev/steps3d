use super::super::context::OpenGlContext;
use super::super::typings::{GlScalar, ValueType};
use bytemuck::Pod;
use glam::{Vec2, Vec3};
use simple_error::{SimpleResult, simple_error};
use std::collections::BTreeSet;
use std::marker::PhantomData;
use std::mem::size_of;

/// Интерфейс для вывода описания атрибута в OpenGL
pub trait AttributeFormat {
    /// Тип значения в OpenGL
    const VALUE_TYPE: ValueType;
    /// Количество компонентов
    const COMPONENTS: usize;
}

impl<S: GlScalar> AttributeFormat for S {
    const VALUE_TYPE: ValueType = S::VALUE_TYPE;
    const COMPONENTS: usize = 1;
}

impl<S: GlScalar, const N: usize> AttributeFormat for [S; N] {
    const VALUE_TYPE: ValueType = S::VALUE_TYPE;
    const COMPONENTS: usize = N;
}

impl AttributeFormat for Vec3 {
    const VALUE_TYPE: ValueType = ValueType::Float;
    const COMPONENTS: usize = 3;
}

impl AttributeFormat for Vec2 {
    const VALUE_TYPE: ValueType = ValueType::Float;
    const COMPONENTS: usize = 2;
}

/// Тип входа вершинного шейдера, в который подаётся атрибут.
/// Это именно интерпретация на входе шейдера, а не тип данных в буфере.
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, Default)]
pub enum VertexAttributeInputType {
    /// Вход `float` / `vec*`; целочисленные данные при необходимости преобразуются в float.
    #[default]
    Float,
    /// Вход `int` / `uint` / `ivec*` / `uvec*`; используется целочисленный путь атрибутов.
    Integer,
    /// Вход `double` / `dvec*`.
    Double,
}

fn validate_attribute_input(
    value_type: ValueType,
    normalized: bool,
    input_type: VertexAttributeInputType,
) -> SimpleResult<()> {
    let is_integer_storage = matches!(
        value_type,
        ValueType::Byte
            | ValueType::UnsignedByte
            | ValueType::Short
            | ValueType::UnsignedShort
            | ValueType::Int
            | ValueType::UnsignedInt
    );

    match input_type {
        VertexAttributeInputType::Float => {
            if normalized && !is_integer_storage {
                return Err(simple_error!(
                    "Normalization is only valid for integer vertex attribute data"
                ));
            }
        }
        VertexAttributeInputType::Integer => {
            if !is_integer_storage {
                return Err(simple_error!(
                    "Integer shader inputs require an integer vertex attribute type"
                ));
            }
            if normalized {
                return Err(simple_error!(
                    "Integer shader inputs cannot use normalized vertex attributes"
                ));
            }
        }
        VertexAttributeInputType::Double => {
            if value_type != ValueType::Double {
                return Err(simple_error!(
                    "Double shader inputs require double vertex attribute data"
                ));
            }
            if normalized {
                return Err(simple_error!(
                    "Double shader inputs cannot use normalized vertex attributes"
                ));
            }
        }
    }

    Ok(())
}

/// Атрибут вершины
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VertexAttribute {
    /// Позиция атрибута в шейдере
    location: u32,
    /// Количество компонентов
    components: u8,
    /// Тип значения в буфере
    value_type: ValueType,
    /// Интерпретация значения на входе вершинного шейдера
    input_type: VertexAttributeInputType,
    /// Нормализованы ли значения
    normalized: bool,
    /// Смещение в байтах (сколько байт надо "пропустить", чтобы "попасть" в начало атрибута)
    offset: usize,
}

impl VertexAttribute {
    /// Создать описание атрибута из типа
    pub fn from_type<T: AttributeFormat>(
        location: u32,
        offset: usize,
        normalized: bool,
        context: &OpenGlContext,
    ) -> SimpleResult<VertexAttribute> {
        Self::from_type_with_input_type::<T>(
            location,
            offset,
            normalized,
            VertexAttributeInputType::Float,
            context,
        )
    }

    /// Создать описание атрибута с явной интерпретацией входа вершинного шейдера.
    pub fn from_type_with_input_type<T: AttributeFormat>(
        location: u32,
        offset: usize,
        normalized: bool,
        input_type: VertexAttributeInputType,
        context: &OpenGlContext,
    ) -> SimpleResult<VertexAttribute> {
        let components = T::COMPONENTS;
        if !(1..=4).contains(&components) {
            return Err(simple_error!("Components count must be value from 1 to 4"));
        }

        let max_vertex_attribs = {
            let limits = context.get_limits();
            limits.get_max_vertex_attribs()
        };

        if location >= max_vertex_attribs {
            return Err(simple_error!(
                "Location is too large: {:?}. Max allowed value is {:?}",
                location,
                max_vertex_attribs
            ));
        }

        let value_type = T::VALUE_TYPE;
        validate_attribute_input(value_type, normalized, input_type)?;

        Ok(VertexAttribute {
            location,
            offset,
            normalized,
            components: components as u8,
            value_type,
            input_type,
        })
    }

    /// Получить позицию атрибута в шейдере
    pub fn get_location(&self) -> u32 {
        self.location
    }

    /// Получить количество компонентов
    pub fn get_components(&self) -> u8 {
        self.components
    }

    /// Получить тип значения в буфере
    pub fn get_value_type(&self) -> ValueType {
        self.value_type
    }

    /// Получить тип входа вершинного шейдера
    pub fn get_input_type(&self) -> VertexAttributeInputType {
        self.input_type
    }

    /// Получить размер данных атрибута в байтах.
    fn get_size_in_bytes(&self) -> Option<usize> {
        let component_size = match self.value_type {
            ValueType::Byte | ValueType::UnsignedByte => 1,
            ValueType::Short | ValueType::UnsignedShort | ValueType::HalfFloat => 2,
            ValueType::Int | ValueType::UnsignedInt | ValueType::Fixed | ValueType::Float => 4,
            ValueType::Double => 8,
        };

        usize::from(self.components).checked_mul(component_size)
    }

    /// Получить флаг нормализованности данных
    pub fn get_normalized(&self) -> bool {
        self.normalized
    }

    /// Получить смещение в байтах
    pub fn get_offset(&self) -> usize {
        self.offset
    }
}

/// Описание атрибутов вершин для VAO
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VertexLayout<T: Pod> {
    /// Размер одного элемента в байтах
    stride: usize,
    /// Атрибуты вершин
    attributes: Vec<VertexAttribute>,
    /// "Метка" для компилятора
    _marker: PhantomData<T>,
}

impl<T: Pod> VertexLayout<T> {
    /// Создать новое описание атрибута вершин
    pub fn new(attributes: &[VertexAttribute]) -> SimpleResult<VertexLayout<T>> {
        let stride = size_of::<T>();
        i32::try_from(stride).map_err(|_| simple_error!("Stride is too large for \"GLsizei\""))?;

        // Валидация атрибутов: каждый атрибут должен целиком помещаться в вершину.
        let mut locations = BTreeSet::<u32>::new();
        for attribute in attributes {
            if !locations.insert(attribute.location) {
                return Err(simple_error!(
                    "Duplicated location value: {}. Attribute locations must be unique.",
                    attribute.location
                ));
            }

            let attribute_size = attribute
                .get_size_in_bytes()
                .ok_or_else(|| simple_error!("Attribute size overflow"))?;
            let attribute_end = attribute
                .offset
                .checked_add(attribute_size)
                .ok_or_else(|| simple_error!("Attribute byte range overflow"))?;

            if attribute_end > stride {
                return Err(simple_error!(
                    "Attribute at location {} ends at byte {}, beyond vertex stride {}",
                    attribute.location,
                    attribute_end,
                    stride
                ));
            }
        }

        Ok(VertexLayout {
            stride,
            attributes: Vec::from(attributes),
            _marker: PhantomData,
        })
    }

    // Получить размер одного элемента в байтах
    pub fn get_stride(&self) -> usize {
        self.stride
    }

    // Получить список атрибутов
    pub fn get_attributes(&self) -> &[VertexAttribute] {
        &self.attributes
    }
}

/// Генерирует описание для вершин из графического модуля
macro_rules! create_vertex_layout {
    ($vertex_type:ty, $context:expr, [
        $( $location:expr => $field:ident : $field_type:ty $( { normalized: $norm:expr } )? ),* $(,)?
    ]) => {{
        let attributes = [
            $(
                $crate::opengl::buffer_object::layout::VertexAttribute::from_type::<$field_type>(
                    $location,
                    core::mem::offset_of!($vertex_type, $field),
                    $crate::opengl::buffer_object::layout::create_vertex_layout!(@norm $( $norm )?),
                    $context,
                )?
            ),*
        ];
        $crate::opengl::buffer_object::layout::VertexLayout::<$vertex_type>::new(&attributes)
    }};

    // Вспомогательная ветка: по умолчанию normalized = false
    (@norm) => { false };
    (@norm $norm:expr) => { $norm };
}
pub(crate) use create_vertex_layout;

#[cfg(test)]
mod tests {
    use super::{ValueType, VertexAttribute, VertexAttributeInputType, VertexLayout};

    #[repr(C)]
    #[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
    struct Vertex {
        position: [f32; 3],
        uv: [f32; 2],
    }

    fn attribute(
        location: u32,
        components: u8,
        value_type: ValueType,
        offset: usize,
    ) -> VertexAttribute {
        VertexAttribute {
            location,
            components,
            value_type,
            input_type: VertexAttributeInputType::Float,
            normalized: false,
            offset,
        }
    }

    #[test]
    fn layout_accepts_attribute_at_nonzero_offset_that_fits_stride() {
        let attributes = [
            attribute(0, 3, ValueType::Float, 0),
            attribute(1, 2, ValueType::Float, 12),
        ];

        assert!(VertexLayout::<Vertex>::new(&attributes).is_ok());
    }

    #[test]
    fn layout_rejects_attribute_extending_past_stride() {
        let attributes = [attribute(1, 2, ValueType::Float, 16)];

        assert!(VertexLayout::<Vertex>::new(&attributes).is_err());
    }

    #[test]
    fn layout_rejects_overflowing_attribute_range() {
        let attributes = [attribute(1, 1, ValueType::Float, usize::MAX)];

        assert!(VertexLayout::<Vertex>::new(&attributes).is_err());
    }

    #[test]
    fn normalized_integer_data_can_feed_float_shader_input() {
        assert!(
            super::validate_attribute_input(
                ValueType::UnsignedByte,
                true,
                VertexAttributeInputType::Float,
            )
            .is_ok()
        );
    }

    #[test]
    fn integer_shader_input_rejects_float_storage() {
        assert!(
            super::validate_attribute_input(
                ValueType::Float,
                false,
                VertexAttributeInputType::Integer,
            )
            .is_err()
        );
    }

    #[test]
    fn integer_shader_input_rejects_normalization() {
        assert!(
            super::validate_attribute_input(
                ValueType::UnsignedShort,
                true,
                VertexAttributeInputType::Integer,
            )
            .is_err()
        );
    }

    #[test]
    fn double_shader_input_requires_double_storage() {
        assert!(
            super::validate_attribute_input(
                ValueType::Double,
                false,
                VertexAttributeInputType::Double,
            )
            .is_ok()
        );
        assert!(
            super::validate_attribute_input(
                ValueType::Float,
                false,
                VertexAttributeInputType::Double,
            )
            .is_err()
        );
    }
}
