use glam::{Mat4, Vec4};

/// Матрица отражения по оси X
pub const MIRROR_X: Mat4 = Mat4::from_diagonal(Vec4::new(-1.0, 1.0, 1.0, 1.0));

/// Матрица отражения по оси Y
pub const MIRROR_Y: Mat4 = Mat4::from_diagonal(Vec4::new(1.0, -1.0, 1.0, 1.0));

/// Матрица отражения по оси Z
pub const MIRROR_Z: Mat4 = Mat4::from_diagonal(Vec4::new(1.0, 1.0, -1.0, 1.0));
