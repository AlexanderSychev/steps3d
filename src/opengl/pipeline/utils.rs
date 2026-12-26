//! Вспомогательные функции конвейера отрисовки

use glam::{Mat3, Mat4, Vec3, Vec4};

/// Плоскость отражения по умолчанию (плоскость XY)
pub(super) const LOCAL_PLANE: Vec4 = Vec4::new(0.0, 0.0, 1.0, 0.0);

/// Матрица отражения относительно плоскости, заданной уравнением `plane · (x, y, z, 1) = 0`
pub(super) fn reflection_matrix(plane: Vec4) -> Mat4 {
    let Vec3 { x, y, z } = plane.truncate();
    let d = plane.w;

    Mat4::from_cols(
        Vec4::new(1.0 - 2.0 * x * x, -2.0 * x * y, -2.0 * x * z, 0.0),
        Vec4::new(-2.0 * x * y, 1.0 - 2.0 * y * y, -2.0 * y * z, 0.0),
        Vec4::new(-2.0 * x * z, -2.0 * y * z, 1.0 - 2.0 * z * z, 0.0),
        Vec4::new(-2.0 * d * x, -2.0 * d * y, -2.0 * d * z, 1.0),
    )
}

/// Матрица проекции-вида для скайбокса отражённой сцены.
///
/// Небо бесконечно далеко, поэтому перенос камеры отбрасывается: важен только поворот
/// отражённой камеры — линейная часть произведения `view * reflection`.
pub(super) fn reflected_skybox_view_projection(
    projection: Mat4,
    view: Mat4,
    reflection: Mat4,
) -> Mat4 {
    projection * Mat4::from_mat3(Mat3::from_mat4(view * reflection))
}

#[cfg(test)]
mod tests {
    pub use super::*;

    #[test]
    fn reflected_skybox_samples_mirrored_direction() {
        use glam::Quat;

        // Зеркало — горизонтальная плоскость y = 0
        let reflection = reflection_matrix(Vec4::new(0.0, 1.0, 0.0, 0.0));
        // Камера смещена и повёрнута: перенос не должен влиять на выбор направления
        let view = Mat4::from_scale_rotation_translation(
            Vec3::ONE,
            Quat::from_rotation_y(0.5),
            Vec3::new(1.0, 2.0, 3.0),
        );

        let reflected_vp = reflected_skybox_view_projection(Mat4::IDENTITY, view, reflection);

        // Направление взгляда в системе координат камеры, наклонённое к зеркалу
        let view_ray = Vec3::new(0.2, -0.3, 1.0);
        // Обычный скайбокс выбрал бы направление, получаемое обратным поворотом камеры
        let normal_direction = Mat3::from_mat4(view).inverse() * view_ray;
        // Отражённый скайбокс того же пикселя должен выбрать зеркальное направление
        let expected = Vec3::new(normal_direction.x, -normal_direction.y, normal_direction.z);
        let sampled = Mat3::from_mat4(reflected_vp).inverse() * view_ray;

        assert!((sampled - expected).abs().max_element() < 1e-4);
    }
}
