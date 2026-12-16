//! Вспомогательные функции конвейера отрисовки

use glam::{Vec3, Vec4, Mat4};

/// Плоскость отражения по умолчанию (плоскость XY)
pub (in super) const LOCAL_PLANE: Vec4 = Vec4::new(0.0, 0.0, 1.0, 0.0);

/// Матрица отражения относительно плоскости, заданной уравнением `plane · (x, y, z, 1) = 0`
pub (in super) fn reflection_matrix(plane: Vec4) -> Mat4 {
    let Vec3 { x, y, z } = plane.truncate();
    let d = plane.w;

    Mat4::from_cols(
        Vec4::new(1.0 - 2.0 * x * x, -2.0 * x * y, -2.0 * x * z, 0.0),
        Vec4::new(-2.0 * x * y, 1.0 - 2.0 * y * y, -2.0 * y * z, 0.0),
        Vec4::new(-2.0 * x * z, -2.0 * y * z, 1.0 - 2.0 * z * z, 0.0),
        Vec4::new(-2.0 * d * x, -2.0 * d * y, -2.0 * d * z, 1.0),
    )
}
