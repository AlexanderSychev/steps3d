use super::typings::impl_gl_enum_traits;
use strum::FromRepr;

/// Режим отрисовки геометрических примитивов в OpenGL
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, FromRepr, Default)]
#[repr(u32)]
pub enum PrimitiveMode {
    /// Отдельные треугольники по тройкам вершин: (0, 1, 2), (3, 4, 5)... (по умолчанию)
    #[default]
    Triangles = gl::TRIANGLES,
    /// Лента связанных треугольников: каждая новая вершина образует треугольник с двумя предыдущими
    TriangleStrip = gl::TRIANGLE_STRIP,
    /// Веер треугольников с общей первой вершиной: (0, 1, 2), (0, 2, 3), (0, 3, 4)...
    TriangleFan = gl::TRIANGLE_FAN,
    /// Отдельные отрезки по парам вершин: (0, 1), (2, 3)...
    Lines = gl::LINES,
    /// Непрерывная ломаная линия через все вершины по порядку: (0, 1), (1, 2), (2, 3)...
    LineStrip = gl::LINE_STRIP,
    /// Замкнутая ломаная линия (последняя вершина автоматически соединяется с первой)
    LineLoop = gl::LINE_LOOP,
    /// Отдельные точки (по одной на каждую вершину)
    Points = gl::POINTS,
    LineStripAdjacency = gl::LINE_STRIP_ADJACENCY,
    LinesAdjacency = gl::LINES_ADJACENCY,
    TriangleStripAdjacency = gl::TRIANGLE_STRIP_ADJACENCY,
    TrianglesAdjacency = gl::TRIANGLES_ADJACENCY,
}
impl_gl_enum_traits!(PrimitiveMode);

// TODO: gl::PATCHES нужно обрабатывать особым образом, отложим пока
