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

/// Минимальный полный угол конуса прожектора для карты теней (радианы)
const MIN_SPOT_OUTER_ANGLE: f32 = 0.05;

/// Максимальный полный угол конуса прожектора (радианы):
/// угол, близкий к π, даёт вырожденную перспективную проекцию
const MAX_SPOT_OUTER_ANGLE: f32 = std::f32::consts::PI - 0.05;

/// Ближняя плоскость отсечения карты теней прожектора
pub(super) const SPOT_SHADOW_NEAR_PLANE: f32 = 0.1;

/// Вектор "вверх" для матрицы вида источника света
///
/// Если луч света направлен почти вертикально, ось Y вырождается — берём ось Z.
pub(super) fn light_up_direction(direction: Vec3) -> Vec3 {
    if direction.y.abs() > 0.99 {
        Vec3::Z
    } else {
        Vec3::Y
    }
}

/// Матрица перевода мировых координат в пространство прожектора (вид-проекция)
///
/// Поле зрения проекции равно полному внешнему углу конуса прожектора, поэтому квадратная
/// карта теней покрывает весь освещённый конус. Глубина — в соглашении OpenGL
/// (NDC z в `[-1, 1]`), как и у направленного источника.
///
/// В `outer_cos` лежит косинус *половины* внешнего угла (`GpuLight`), поэтому угол
/// восстанавливается как `2 * acos(outer_cos)`.
///
/// Возвращает `None`, если направление вырождено, а также если дальняя плоскость
/// (`range`) не превосходит ближнюю.
pub(super) fn spot_light_space_matrix(
    position: Vec3,
    direction: Vec3,
    range: f32,
    outer_cos: f32,
) -> Option<Mat4> {
    let direction = direction.normalize_or_zero();
    if direction.length_squared() <= f32::EPSILON
        || !range.is_finite()
        || range <= SPOT_SHADOW_NEAR_PLANE
    {
        return None;
    }

    let outer_angle =
        (2.0 * outer_cos.clamp(-1.0, 1.0).acos()).clamp(MIN_SPOT_OUTER_ANGLE, MAX_SPOT_OUTER_ANGLE);

    let view = glam::camera::lh::view::look_at_mat4(
        position,
        position + direction,
        light_up_direction(direction),
    );
    let projection = glam::camera::lh::proj::opengl::perspective(
        outer_angle,
        1.0,
        SPOT_SHADOW_NEAR_PLANE,
        range,
    );

    Some(projection * view)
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

    /// Прожектор из сцены по умолчанию: светит вниз из точки (-1, 1, 5)
    fn sample_spot(full_outer_angle: f32) -> (Vec3, Vec3, f32, Mat4) {
        let position = Vec3::new(-1.0, 1.0, 5.0);
        let direction = Vec3::NEG_Y;
        let range = 8.0;
        let outer_cos = (full_outer_angle * 0.5).cos();
        let matrix = spot_light_space_matrix(position, direction, range, outer_cos)
            .expect("spot matrix must be defined for a valid spotlight");
        (position, direction, range, matrix)
    }

    /// Перевод мировой точки в NDC и глубина в окне [0, 1]
    fn project(matrix: Mat4, point: Vec3) -> (Vec3, f32) {
        let clip = matrix * point.extend(1.0);
        assert!(clip.w > 0.0, "point must be in front of the light");
        let ndc = clip.truncate() / clip.w;
        (ndc, ndc.z * 0.5 + 0.5)
    }

    #[test]
    fn spot_shadow_matrix_centers_on_cone_axis() {
        let (position, direction, _, matrix) = sample_spot(std::f32::consts::FRAC_PI_3);

        let (ndc, _) = project(matrix, position + direction * 2.0);

        assert!(ndc.x.abs() < 1e-4 && ndc.y.abs() < 1e-4, "ndc = {ndc}");
        assert!(ndc.z > -1.0 && ndc.z < 1.0, "ndc = {ndc}");
    }

    #[test]
    fn spot_shadow_matrix_covers_outer_cone() {
        let full_outer_angle = std::f32::consts::FRAC_PI_3;
        let (position, direction, _, matrix) = sample_spot(full_outer_angle);

        // Точка на границе внешнего конуса: боковое смещение d * tan(половины угла)
        let distance = 2.0;
        let offset = distance * (full_outer_angle * 0.5).tan();
        let point = position + direction * distance + Vec3::X * offset;

        let (ndc, _) = project(matrix, point);
        let max_axis = ndc.x.abs().max(ndc.y.abs());
        assert!((max_axis - 1.0).abs() < 1e-4, "max axis = {max_axis}");
    }

    #[test]
    fn spot_shadow_matrix_depth_grows_with_distance() {
        let (position, direction, range, matrix) = sample_spot(std::f32::consts::FRAC_PI_3);

        let (_, z_near) = project(matrix, position + direction * 1.0);
        let (_, z_far) = project(matrix, position + direction * (range - 1.0));
        let clip = matrix * (position + direction * (range + 1.0)).extend(1.0);
        let z_beyond = clip.z / clip.w * 0.5 + 0.5;

        assert!(z_near > 0.0 && z_near < z_far, "{z_near} < {z_far}");
        assert!(z_far < 1.0, "z_far = {z_far}");
        assert!(z_beyond > 1.0, "z_beyond = {z_beyond}");
    }

    #[test]
    fn spot_shadow_matrix_is_defined_for_edge_directions() {
        let outer_cos = (std::f32::consts::FRAC_PI_4 * 0.5).cos();
        let directions = [
            Vec3::NEG_Y,
            Vec3::Y,
            Vec3::X,
            Vec3::new(1.0, 0.99, 0.0).normalize(),
        ];

        for direction in directions {
            let position = Vec3::ONE;
            let matrix = spot_light_space_matrix(position, direction, 10.0, outer_cos)
                .expect("direction must not degenerate the light matrix");
            assert!(matrix.is_finite());

            let (ndc, _) = project(matrix, position + direction * 3.0);
            assert!(ndc.x.abs() < 1e-4 && ndc.y.abs() < 1e-4, "ndc = {ndc}");
        }
    }

    #[test]
    fn spot_shadow_matrix_rejects_degenerate_inputs() {
        assert!(spot_light_space_matrix(Vec3::ZERO, Vec3::ZERO, 8.0, 0.8).is_none());
        assert!(
            spot_light_space_matrix(Vec3::ZERO, Vec3::NEG_Y, SPOT_SHADOW_NEAR_PLANE, 0.8).is_none()
        );
        assert!(spot_light_space_matrix(Vec3::ZERO, Vec3::NEG_Y, f32::NAN, 0.8).is_none());
    }
}
