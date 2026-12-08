//! Базовые трехмерные "примитивы".

use super::revision::Revision;
use bytemuck::{Pod, Zeroable};
use glam::{Vec2, Vec3};
use simple_error::{SimpleResult, simple_error};
use std::f32::consts::{PI, TAU};

/// "Подсказка" для рендерера, как будет использоваться сетка
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MeshUsageHint {
    /// Сетка создается один раз и больше не меняется
    #[default]
    Static,
    /// Геометрическая сетка может меняться часто
    Dynamic,
}

/// Вершина
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct Vertex {
    /// Позиция вершины в системе координат сетки
    pub position: Vec3,
    /// Текстурные координаты вершины
    pub texture_coords: Vec2,
    /// Нормаль
    pub normal: Vec3,
    /// Касательный вектор
    pub tangent: Vec3,
    /// Бинормаль
    pub binormal: Vec3,
}

/// RAII-структура для редактирования полигональной сетки.
/// Предоставляет интерфейс для точечных изменений в сетке.
/// Автоматически поднимает версию сетки и пересчитывает ее TBN-базис при уничтожении.
pub struct MeshUpdateGuard<'mesh> {
    /// Флаг наличия изменений в сетке
    has_updates: bool,
    /// Ссылка на сетку, которая обновляет ревизию и TBN при изменении
    mesh: &'mesh mut Mesh,
}
impl<'mesh> MeshUpdateGuard<'mesh> {
    /// Создать RAII-обновление сетки
    fn new(mesh: &'mesh mut Mesh) -> Self {
        Self {
            mesh,
            has_updates: false,
        }
    }

    /// Получить общее количество вершин в сетке.
    /// Значение можно использовать для итерации по вершинам.
    pub fn get_vertices_count(&self) -> usize {
        self.mesh.get_vertices_count()
    }

    /// Получить список __треугольных__ полигонов сетки: список "троек" индексов вершин, каждая из которых образует полигон.
    /// Значение можно использовать для итерации по полигонам. __Движок поддерживает только треугольные полигоны!__
    pub fn get_triangles(&self) -> Vec<(usize, usize, usize)> {
        self.mesh.get_triangles()
    }

    /// Изменить позицию вершины в системе координат полигональной сетке.
    /// Возвращает булево значение, равное `true`, если позиция действительно изменилась.
    pub fn set_position(&mut self, index: usize, position: Vec3) -> SimpleResult<bool> {
        if !position.is_finite() {
            return Err(simple_error!("Position must contain only finite values"));
        }

        let mut updated = false;
        if let Some(vertex) = self.mesh.vertices.get_mut(index) {
            if vertex.position != position {
                vertex.position = position;
                self.has_updates = true;
                updated = true;
            }
        }
        Ok(updated)
    }

    /// "Подвинуть" вершину на заданный вектор.
    /// Возвращает булево значение, равное `true`, если позиция действительно изменилась.
    pub fn move_position(&mut self, index: usize, position_delta: Vec3) -> SimpleResult<bool> {
        if !position_delta.is_finite() {
            return Err(simple_error!(
                "Position delta must contain only finite values"
            ));
        }

        let mut updated = false;
        if let Some(vertex) = self.mesh.vertices.get_mut(index) {
            if position_delta != Vec3::ZERO {
                vertex.position += position_delta;
                self.has_updates = true;
                updated = true;
            }
        }
        Ok(updated)
    }

    /// Изменить текстурные координаты вершины.
    /// Возвращает булево значение, равное `true`, если текстурные координаты действительно изменились.
    pub fn set_texture_coords(&mut self, index: usize, texture_coords: Vec2) -> SimpleResult<bool> {
        if !texture_coords.is_finite() {
            return Err(simple_error!(
                "Texture coordinates must contain only finite values"
            ));
        }

        let mut updated = false;
        if let Some(vertex) = self.mesh.vertices.get_mut(index) {
            if vertex.texture_coords != texture_coords {
                vertex.texture_coords = texture_coords;
                self.has_updates = true;
                updated = true;
            }
        }
        Ok(updated)
    }

    /// "Подвинуть" текстурные координаты вершины на заданный вектор.
    /// Возвращает булево значение, равное `true`, если текстурные координаты действительно изменились.
    pub fn move_texture_coords(
        &mut self,
        index: usize,
        texture_coords_delta: Vec2,
    ) -> SimpleResult<bool> {
        if !texture_coords_delta.is_finite() {
            return Err(simple_error!(
                "Texture coordinates delta must contain only finite values"
            ));
        }

        let mut updated = false;
        if let Some(vertex) = self.mesh.vertices.get_mut(index) {
            if texture_coords_delta != Vec2::ZERO {
                vertex.texture_coords += texture_coords_delta;
                self.has_updates = true;
                updated = true;
            }
        }
        Ok(updated)
    }
}
impl<'mesh> Drop for MeshUpdateGuard<'mesh> {
    fn drop(&mut self) {
        if self.has_updates {
            self.mesh.revision.bump();
            self.mesh.recalculate_tbn();
        }
    }
}

/// Полигональная сетка: базовый трехмерный объект
#[derive(Debug, Clone, PartialEq)]
pub struct Mesh {
    /// "Подсказка" для рендерера, как будет использоваться сетка
    usage_hint: MeshUsageHint,
    /// Версия (ревизия) сетки
    revision: Revision,
    /// Вершины
    vertices: Vec<Vertex>,
    /// Индексы вершин
    indices: Vec<u32>,
}

fn checked_mesh_capacities(
    name: &'static str,
    vertex_count: u64,
    index_count: u64,
) -> SimpleResult<(usize, usize)> {
    if vertex_count > u64::from(u32::MAX) + 1 {
        return Err(simple_error!(
            "{} has more vertices than u32 indices can address",
            name
        ));
    }

    let vertex_count = usize::try_from(vertex_count)
        .map_err(|_| simple_error!("{} vertex count exceeds platform capacity", name))?;
    let index_count = usize::try_from(index_count)
        .map_err(|_| simple_error!("{} index count exceeds platform capacity", name))?;
    Ok((vertex_count, index_count))
}

fn reserve_mesh_buffers(
    name: &'static str,
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    vertex_count: usize,
    index_count: usize,
) -> SimpleResult<()> {
    vertices.try_reserve_exact(vertex_count).map_err(|error| {
        simple_error!(
            "Cannot reserve {} vertices for {}: {}",
            vertex_count,
            name,
            error
        )
    })?;
    indices.try_reserve_exact(index_count).map_err(|error| {
        simple_error!(
            "Cannot reserve {} indices for {}: {}",
            index_count,
            name,
            error
        )
    })?;
    Ok(())
}

impl Mesh {
    /// Создать полигональную сетку из "сырого" набора вершин и индексов
    pub fn try_from_raw(
        vertices: Vec<Vertex>,
        indices: Vec<u32>,
        recalculate_tbn: bool,
        maybe_usage_hint: Option<MeshUsageHint>,
    ) -> SimpleResult<Self> {
        if vertices.is_empty() || indices.is_empty() || indices.len() % 3 != 0 {
            return Err(simple_error!("Invalid mesh geometry or triangle indices"));
        }
        if i32::try_from(indices.len()).is_err() {
            return Err(simple_error!("Too many indices for OpenGL GLsizei"));
        }
        if vertices.iter().any(|vertex| {
            !vertex.position.is_finite()
                || !vertex.texture_coords.is_finite()
                || !vertex.normal.is_finite()
                || !vertex.tangent.is_finite()
                || !vertex.binormal.is_finite()
        }) {
            return Err(simple_error!(
                "Mesh vertex attributes must contain only finite values"
            ));
        }

        let vertices_count = u32::try_from(vertices.len())
            .map_err(|_| simple_error!("Too many vertices for u32 index"))?;
        if indices.iter().any(|&idx| idx >= vertices_count) {
            return Err(simple_error!("Mesh index out of bounds"));
        }

        let mut mesh = Self {
            usage_hint: maybe_usage_hint.unwrap_or_default(),
            revision: Revision::new(),
            vertices,
            indices,
        };

        if recalculate_tbn {
            mesh.recalculate_tbn();
        }
        if mesh.vertices.iter().any(|vertex| {
            !vertex.position.is_finite()
                || !vertex.texture_coords.is_finite()
                || !vertex.normal.is_finite()
                || !vertex.tangent.is_finite()
                || !vertex.binormal.is_finite()
        }) {
            return Err(simple_error!(
                "Mesh contains non-finite vertex attributes after TBN calculation"
            ));
        }

        Ok(mesh)
    }

    /// Создать прямоугольник из двух треугольников
    pub fn try_new_quad(
        maybe_size: Option<Vec2>,
        maybe_usage_hint: Option<MeshUsageHint>,
    ) -> SimpleResult<Self> {
        let usage_hint = maybe_usage_hint.unwrap_or_default();
        let size = maybe_size.unwrap_or(Vec2::ONE);
        if !size.is_finite() || size.x <= 0.0 || size.y <= 0.0 {
            return Err(simple_error!("Quad size must be finite and positive"));
        }

        // Вычисляем и валидируем полуразмеры прямоугольника
        let hx = size.x * 0.5;
        if !hx.is_finite() {
            return Err(simple_error!("Quad width must be finite"));
        }
        let hy = size.y * 0.5;
        if !hy.is_finite() || hy == 0.0 {
            return Err(simple_error!(
                "Quad half-height must be finite and positive"
            ));
        }
        if hx == 0.0 {
            return Err(simple_error!("Quad half-width must be positive"));
        }

        // Общие нормаль, касательный вектор и бинормаль
        let normal = Vec3::Z;
        let tangent = Vec3::X;
        let binormal = normal.cross(tangent);

        // Точки прямоугольника
        let p0 = Vec3::new(-hx, -hy, 0.0);
        let p1 = Vec3::new(-hx, hy, 0.0);
        let p2 = Vec3::new(hx, hy, 0.0);
        let p3 = Vec3::new(hx, -hy, 0.0);

        let vertices = vec![
            Vertex {
                position: p0,
                texture_coords: Vec2::new(0.0, 0.0),
                normal,
                tangent,
                binormal,
            },
            Vertex {
                position: p1,
                texture_coords: Vec2::new(0.0, 1.0),
                normal,
                tangent,
                binormal,
            },
            Vertex {
                position: p2,
                texture_coords: Vec2::new(1.0, 1.0),
                normal,
                tangent,
                binormal,
            },
            Vertex {
                position: p3,
                texture_coords: Vec2::new(1.0, 0.0),
                normal,
                tangent,
                binormal,
            },
        ];

        // Оба треугольника обходятся против часовой стрелки со стороны +Z
        let indices = vec![0, 3, 2, 2, 1, 0];

        Ok(Self {
            usage_hint,
            vertices,
            indices,
            revision: Revision::new(),
        })
    }

    /// Создать куб заданного размера
    pub fn try_new_cube(
        maybe_size: Option<Vec3>,
        maybe_usage_hint: Option<MeshUsageHint>,
    ) -> SimpleResult<Self> {
        let usage_hint = maybe_usage_hint.unwrap_or_default();
        let size = maybe_size.unwrap_or(Vec3::ONE);
        if !size.is_finite() || size.x <= 0.0 || size.y <= 0.0 || size.z <= 0.0 {
            return Err(simple_error!("Cube size must be finite and positive"));
        }

        let hx = size.x * 0.5;
        let hy = size.y * 0.5;
        let hz = size.z * 0.5;
        if !hx.is_finite()
            || !hy.is_finite()
            || !hz.is_finite()
            || hx == 0.0
            || hy == 0.0
            || hz == 0.0
        {
            return Err(simple_error!("Cube half-sizes must be finite and positive"));
        }

        // Вспомогательная функция для сборки одной грани из 4 углов (по часовой стрелке снаружи)
        let make_face =
            |p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, n: Vec3, t: Vec3, b: Vec3| -> [Vertex; 4] {
                [
                    Vertex {
                        position: p0,
                        texture_coords: Vec2::new(0.0, 0.0),
                        normal: n,
                        tangent: t,
                        binormal: b,
                    },
                    Vertex {
                        position: p1,
                        texture_coords: Vec2::new(0.0, 1.0),
                        normal: n,
                        tangent: t,
                        binormal: b,
                    },
                    Vertex {
                        position: p2,
                        texture_coords: Vec2::new(1.0, 1.0),
                        normal: n,
                        tangent: t,
                        binormal: b,
                    },
                    Vertex {
                        position: p3,
                        texture_coords: Vec2::new(1.0, 0.0),
                        normal: n,
                        tangent: t,
                        binormal: b,
                    },
                ]
            };

        let mut vertices = Vec::with_capacity(24);

        // 1. Ближняя грань (-Z, смотрит на камеру по умолчанию)
        vertices.extend_from_slice(&make_face(
            Vec3::new(-hx, -hy, -hz),
            Vec3::new(-hx, hy, -hz),
            Vec3::new(hx, hy, -hz),
            Vec3::new(hx, -hy, -hz),
            Vec3::NEG_Z,
            Vec3::X,
            Vec3::Y,
        ));

        // 2. Дальняя грань (+Z)
        vertices.extend_from_slice(&make_face(
            Vec3::new(hx, -hy, hz),
            Vec3::new(hx, hy, hz),
            Vec3::new(-hx, hy, hz),
            Vec3::new(-hx, -hy, hz),
            Vec3::Z,
            Vec3::NEG_X,
            Vec3::Y,
        ));

        // 3. Левая грань (-X)
        vertices.extend_from_slice(&make_face(
            Vec3::new(-hx, -hy, hz),
            Vec3::new(-hx, hy, hz),
            Vec3::new(-hx, hy, -hz),
            Vec3::new(-hx, -hy, -hz),
            Vec3::NEG_X,
            Vec3::NEG_Z,
            Vec3::Y,
        ));

        // 4. Правая грань (+X)
        vertices.extend_from_slice(&make_face(
            Vec3::new(hx, -hy, -hz),
            Vec3::new(hx, hy, -hz),
            Vec3::new(hx, hy, hz),
            Vec3::new(hx, -hy, hz),
            Vec3::X,
            Vec3::Z,
            Vec3::Y,
        ));

        // 5. Верхняя грань (+Y)
        vertices.extend_from_slice(&make_face(
            Vec3::new(-hx, hy, -hz),
            Vec3::new(-hx, hy, hz),
            Vec3::new(hx, hy, hz),
            Vec3::new(hx, hy, -hz),
            Vec3::Y,
            Vec3::X,
            Vec3::Z,
        ));

        // 6. Нижняя грань (-Y)
        vertices.extend_from_slice(&make_face(
            Vec3::new(-hx, -hy, hz),
            Vec3::new(-hx, -hy, -hz),
            Vec3::new(hx, -hy, -hz),
            Vec3::new(hx, -hy, hz),
            Vec3::NEG_Y,
            Vec3::X,
            Vec3::NEG_Z,
        ));

        // Индексы: по 2 треугольника (6 индексов) на каждую из 6 граней
        let mut indices = Vec::with_capacity(36);
        for face in 0..6u32 {
            let base = face * 4;
            indices.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 3, base]);
        }

        Ok(Self {
            vertices,
            indices,
            usage_hint,
            revision: Revision::new(),
        })
    }

    /// Создать UV-сферу с центром в (0, 0, 0)
    /// * `radius` — радиус сферы (> 0)
    /// * `rings` — количество сегментов по вертикали (широта, >= 3)
    /// * `sectors` — количество сегментов по горизонтали (долгота, >= 3)
    pub fn try_new_sphere(
        radius: f32,
        rings: u32,
        sectors: u32,
        maybe_usage_hint: Option<MeshUsageHint>,
    ) -> SimpleResult<Self> {
        let usage_hint = maybe_usage_hint.unwrap_or_default();
        if !radius.is_finite() || radius <= 0.0 {
            return Err(simple_error!("Sphere radius must be finite and positive"));
        }
        if rings < 3 || sectors < 3 {
            return Err(simple_error!("Sphere rings and sectors must be at least 3"));
        }

        let vertex_count = (u64::from(rings) + 1)
            .checked_mul(u64::from(sectors) + 1)
            .ok_or_else(|| simple_error!("Sphere vertex count overflow"))?;
        let index_count = u64::from(rings)
            .checked_mul(u64::from(sectors))
            .and_then(|count| count.checked_mul(6))
            .ok_or_else(|| simple_error!("Sphere index count overflow"))?;
        let (num_vertices, num_indices) =
            checked_mesh_capacities("Sphere", vertex_count, index_count)?;
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        reserve_mesh_buffers(
            "Sphere",
            &mut vertices,
            &mut indices,
            num_vertices,
            num_indices,
        )?;

        let inv_rings = 1.0 / rings as f32;
        let inv_sectors = 1.0 / sectors as f32;

        for i in 0..=rings {
            let v = i as f32 * inv_rings;
            // phi от 0 (верхний полюс +Y) до PI (нижний полюс -Y)
            let phi = v * PI;
            let (sin_phi, cos_phi) = phi.sin_cos();

            for j in 0..=sectors {
                let u = j as f32 * inv_sectors;
                let theta = u * TAU;
                let (sin_theta, cos_theta) = theta.sin_cos();

                // Нормаль в левосторонней системе (+Y вверх, +Z вглубь)
                let normal = Vec3::new(sin_phi * cos_theta, cos_phi, sin_phi * sin_theta);
                let position = normal * radius;

                // Касательный вектор вдоль увеличения долготы (u)
                let tangent = Vec3::new(-sin_theta, 0.0, cos_theta);
                // Бинормаль (левосторонняя: cross(normal, tangent) направлен вниз к +v)
                let binormal = normal.cross(tangent);

                vertices.push(Vertex {
                    position,
                    texture_coords: Vec2::new(u, v),
                    normal,
                    tangent,
                    binormal,
                });
            }
        }

        let stride = sectors + 1;
        for i in 0..rings {
            for j in 0..sectors {
                let a = i * stride + j;
                let b = (i + 1) * stride + j;
                let c = (i + 1) * stride + (j + 1);
                let d = i * stride + (j + 1);

                // Обход по часовой стрелке снаружи (левая система координат)
                indices.extend_from_slice(&[a, d, c, c, b, a]);
            }
        }

        Ok(Self {
            vertices,
            indices,
            usage_hint,
            revision: Revision::new(),
        })
    }

    /// Создать тор в плоскости XZ вокруг оси +Y с центром в (0, 0, 0)
    /// * `major_radius` — расстояние от центра тора до центра трубки (> 0)
    /// * `minor_radius` — радиус самой трубки (> 0)
    /// * `rings` — количество сегментов основного кольца (>= 3)
    /// * `sides` — количество сегментов сечения трубки (>= 3)
    pub fn try_new_torus(
        major_radius: f32,
        minor_radius: f32,
        rings: u32,
        sides: u32,
        maybe_usage_hint: Option<MeshUsageHint>,
    ) -> SimpleResult<Self> {
        let usage_hint = maybe_usage_hint.unwrap_or_default();
        if !major_radius.is_finite() || major_radius <= 0.0 {
            return Err(simple_error!(
                "Torus major radius must be finite and positive"
            ));
        }
        if !minor_radius.is_finite() || minor_radius <= 0.0 {
            return Err(simple_error!(
                "Torus minor radius must be finite and positive"
            ));
        }
        if rings < 3 || sides < 3 {
            return Err(simple_error!("Torus rings and sides must be at least 3"));
        }
        if !(major_radius + minor_radius).is_finite() {
            return Err(simple_error!("Torus outer radius must be finite"));
        }

        let vertex_count = (u64::from(rings) + 1)
            .checked_mul(u64::from(sides) + 1)
            .ok_or_else(|| simple_error!("Torus vertex count overflow"))?;
        let index_count = u64::from(rings)
            .checked_mul(u64::from(sides))
            .and_then(|count| count.checked_mul(6))
            .ok_or_else(|| simple_error!("Torus index count overflow"))?;
        let (num_vertices, num_indices) =
            checked_mesh_capacities("Torus", vertex_count, index_count)?;
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        reserve_mesh_buffers(
            "Torus",
            &mut vertices,
            &mut indices,
            num_vertices,
            num_indices,
        )?;

        let inv_rings = 1.0 / rings as f32;
        let inv_sides = 1.0 / sides as f32;

        for i in 0..=rings {
            let u = i as f32 * inv_rings;
            let theta = u * TAU;
            let (sin_theta, cos_theta) = theta.sin_cos();

            // Касательный вектор вдоль основного кольца
            let tangent = Vec3::new(-sin_theta, 0.0, cos_theta);

            for j in 0..=sides {
                let v = j as f32 * inv_sides;
                let phi = v * TAU;
                let (sin_phi, cos_phi) = phi.sin_cos();

                let dist = major_radius + minor_radius * cos_phi;

                let position =
                    Vec3::new(cos_theta * dist, minor_radius * sin_phi, sin_theta * dist);
                let normal = Vec3::new(cos_theta * cos_phi, sin_phi, sin_theta * cos_phi);
                let binormal = normal.cross(tangent);

                vertices.push(Vertex {
                    position,
                    texture_coords: Vec2::new(u, v),
                    normal,
                    tangent,
                    binormal,
                });
            }
        }

        let stride = sides + 1;
        for i in 0..rings {
            for j in 0..sides {
                let a = i * stride + j;
                let b = (i + 1) * stride + j;
                let c = (i + 1) * stride + (j + 1);
                let d = i * stride + (j + 1);

                // Обход по часовой стрелке снаружи; нормали треугольников направлены наружу
                indices.extend_from_slice(&[a, c, b, c, a, d]);
            }
        }

        Ok(Self {
            vertices,
            indices,
            usage_hint,
            revision: Revision::new(),
        })
    }

    /// Создать конус вдоль оси +Y с центром в (0, 0, 0) (основание на -height/2, вершина на +height/2)
    /// * `radius` — радиус основания (> 0)
    /// * `height` — высота конуса (> 0)
    /// * `sectors` — количество сегментов окружности (>= 3)
    pub fn try_new_cone(
        radius: f32,
        height: f32,
        sectors: u32,
        maybe_usage_hint: Option<MeshUsageHint>,
    ) -> SimpleResult<Self> {
        let usage_hint = maybe_usage_hint.unwrap_or_default();
        if !radius.is_finite() || radius <= 0.0 {
            return Err(simple_error!("Cone radius must be finite and positive"));
        }
        if !height.is_finite() || height <= 0.0 {
            return Err(simple_error!("Cone height must be finite and positive"));
        }
        if sectors < 3 {
            return Err(simple_error!("Cone sectors must be at least 3"));
        }

        let half_h = height * 0.5;
        if half_h == 0.0 {
            return Err(simple_error!("Cone half-height must be positive"));
        }
        let inv_sectors = 1.0 / sectors as f32;

        // Масштабирование перед длиной гипотенузы не даёт переполниться квадратам радиуса и высоты.
        let slope_scale = radius.max(height);
        let scaled_radius = radius / slope_scale;
        let scaled_height = height / slope_scale;
        let slope_len = scaled_radius.hypot(scaled_height);
        let ny = scaled_radius / slope_len;
        let nr = scaled_height / slope_len;

        let sector_count = u64::from(sectors);
        let vertex_count = sector_count * 3 + 4;
        let index_count = sector_count * 6;
        let (num_vertices, num_indices) =
            checked_mesh_capacities("Cone", vertex_count, index_count)?;
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        reserve_mesh_buffers(
            "Cone",
            &mut vertices,
            &mut indices,
            num_vertices,
            num_indices,
        )?;

        // 1. Боковая поверхность: пары вершин (основание -> вершина) для каждого сектора
        for j in 0..=sectors {
            let u = j as f32 * inv_sectors;
            let theta = u * TAU;
            let (sin_theta, cos_theta) = theta.sin_cos();

            let normal = Vec3::new(nr * cos_theta, ny, nr * sin_theta);
            let tangent = Vec3::new(-sin_theta, 0.0, cos_theta);
            let binormal = normal.cross(tangent);

            // Вершина на окружности основания (индекс j * 2)
            vertices.push(Vertex {
                position: Vec3::new(radius * cos_theta, -half_h, radius * sin_theta),
                texture_coords: Vec2::new(u, 0.0),
                normal,
                tangent,
                binormal,
            });

            // Вершина на пике конуса (индекс j * 2 + 1)
            vertices.push(Vertex {
                position: Vec3::new(0.0, half_h, 0.0),
                texture_coords: Vec2::new(u, 1.0),
                normal,
                tangent,
                binormal,
            });
        }

        for j in 0..sectors {
            let b0 = j * 2;
            let t0 = j * 2 + 1;
            let b1 = (j + 1) * 2;

            // Обход по часовой стрелке снаружи; нормаль треугольника направлена наружу
            indices.extend_from_slice(&[b0, t0, b1]);
        }

        // 2. Нижняя крышка (основание на y = -half_h)
        let center_idx = vertices.len() as u32;
        vertices.push(Vertex {
            position: Vec3::new(0.0, -half_h, 0.0),
            texture_coords: Vec2::new(0.5, 0.5),
            normal: Vec3::NEG_Y,
            tangent: Vec3::X,
            binormal: Vec3::NEG_Z,
        });

        let ring_start = vertices.len() as u32;
        for j in 0..=sectors {
            let u = j as f32 * inv_sectors;
            let theta = u * TAU;
            let (sin_theta, cos_theta) = theta.sin_cos();

            vertices.push(Vertex {
                position: Vec3::new(radius * cos_theta, -half_h, radius * sin_theta),
                texture_coords: Vec2::new(0.5 + 0.5 * cos_theta, 0.5 + 0.5 * sin_theta),
                normal: Vec3::NEG_Y,
                tangent: Vec3::X,
                binormal: Vec3::NEG_Z,
            });
        }

        for j in 0..sectors {
            let v0 = ring_start + j;
            let v1 = ring_start + j + 1;
            // Обход по часовой стрелке при взгляде снизу (со стороны -Y)
            indices.extend_from_slice(&[center_idx, v0, v1]);
        }

        Ok(Self {
            vertices,
            indices,
            usage_hint,
            revision: Revision::new(),
        })
    }

    /// Создать цилиндр вдоль оси +Y с центром в (0, 0, 0)
    /// * `radius` — радиус цилиндра (> 0)
    /// * `height` — высота цилиндра (> 0)
    /// * `sectors` — количество сегментов окружности (>= 3)
    pub fn try_new_cylinder(
        radius: f32,
        height: f32,
        sectors: u32,
        maybe_usage_hint: Option<MeshUsageHint>,
    ) -> SimpleResult<Self> {
        let usage_hint = maybe_usage_hint.unwrap_or_default();
        if !radius.is_finite() || radius <= 0.0 {
            return Err(simple_error!("Cylinder radius must be finite and positive"));
        }
        if !height.is_finite() || height <= 0.0 {
            return Err(simple_error!("Cylinder height must be finite and positive"));
        }
        if sectors < 3 {
            return Err(simple_error!("Cylinder sectors must be at least 3"));
        }

        let half_h = height * 0.5;
        if half_h == 0.0 {
            return Err(simple_error!("Cylinder half-height must be positive"));
        }
        let inv_sectors = 1.0 / sectors as f32;

        // Боковая стенка: 2 * (sectors + 1), две крышки: 2 * (1 + sectors + 1)
        let sector_count = u64::from(sectors);
        let vertex_count = (sector_count + 1) * 4 + 2;
        // Боковая стенка: sectors * 6, две крышки: 2 * sectors * 3
        let index_count = sector_count * 12;
        let (num_vertices, num_indices) =
            checked_mesh_capacities("Cylinder", vertex_count, index_count)?;

        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        reserve_mesh_buffers(
            "Cylinder",
            &mut vertices,
            &mut indices,
            num_vertices,
            num_indices,
        )?;

        // 1. Боковая поверхность
        for j in 0..=sectors {
            let u = j as f32 * inv_sectors;
            let theta = u * TAU;
            let (sin_theta, cos_theta) = theta.sin_cos();

            let normal = Vec3::new(cos_theta, 0.0, sin_theta);
            let tangent = Vec3::new(-sin_theta, 0.0, cos_theta);
            let binormal = Vec3::Y;

            let x = radius * cos_theta;
            let z = radius * sin_theta;

            // Нижняя вершина стенки (индекс j * 2)
            vertices.push(Vertex {
                position: Vec3::new(x, -half_h, z),
                texture_coords: Vec2::new(u, 0.0),
                normal,
                tangent,
                binormal,
            });

            // Верхняя вершина стенки (индекс j * 2 + 1)
            vertices.push(Vertex {
                position: Vec3::new(x, half_h, z),
                texture_coords: Vec2::new(u, 1.0),
                normal,
                tangent,
                binormal,
            });
        }

        for j in 0..sectors {
            let b0 = j * 2;
            let t0 = j * 2 + 1;
            let b1 = (j + 1) * 2;
            let t1 = (j + 1) * 2 + 1;

            // Обход по часовой стрелке снаружи; нормали треугольников направлены наружу
            indices.extend_from_slice(&[b0, t1, b1, t1, b0, t0]);
        }

        // 2. Верхняя крышка (y = +half_h)
        let top_center_idx = vertices.len() as u32;
        vertices.push(Vertex {
            position: Vec3::new(0.0, half_h, 0.0),
            texture_coords: Vec2::new(0.5, 0.5),
            normal: Vec3::Y,
            tangent: Vec3::X,
            binormal: Vec3::Z,
        });

        let top_ring_start = vertices.len() as u32;
        for j in 0..=sectors {
            let u = j as f32 * inv_sectors;
            let theta = u * TAU;
            let (sin_theta, cos_theta) = theta.sin_cos();

            vertices.push(Vertex {
                position: Vec3::new(radius * cos_theta, half_h, radius * sin_theta),
                texture_coords: Vec2::new(0.5 + 0.5 * cos_theta, 0.5 + 0.5 * sin_theta),
                normal: Vec3::Y,
                tangent: Vec3::X,
                binormal: Vec3::Z,
            });
        }

        for j in 0..sectors {
            let v0 = top_ring_start + j;
            let v1 = top_ring_start + j + 1;
            // Обход по часовой стрелке при взгляде сверху (со стороны +Y)
            indices.extend_from_slice(&[top_center_idx, v1, v0]);
        }

        // 3. Нижняя крышка (y = -half_h)
        let bottom_center_idx = vertices.len() as u32;
        vertices.push(Vertex {
            position: Vec3::new(0.0, -half_h, 0.0),
            texture_coords: Vec2::new(0.5, 0.5),
            normal: Vec3::NEG_Y,
            tangent: Vec3::X,
            binormal: Vec3::NEG_Z,
        });

        let bottom_ring_start = vertices.len() as u32;
        for j in 0..=sectors {
            let u = j as f32 * inv_sectors;
            let theta = u * TAU;
            let (sin_theta, cos_theta) = theta.sin_cos();

            vertices.push(Vertex {
                position: Vec3::new(radius * cos_theta, -half_h, radius * sin_theta),
                texture_coords: Vec2::new(0.5 + 0.5 * cos_theta, 0.5 + 0.5 * sin_theta),
                normal: Vec3::NEG_Y,
                tangent: Vec3::X,
                binormal: Vec3::NEG_Z,
            });
        }

        for j in 0..sectors {
            let v0 = bottom_ring_start + j;
            let v1 = bottom_ring_start + j + 1;
            // Обход по часовой стрелке при взгляде снизу (со стороны -Y)
            indices.extend_from_slice(&[bottom_center_idx, v0, v1]);
        }

        Ok(Self {
            vertices,
            indices,
            usage_hint,
            revision: Revision::new(),
        })
    }

    /// Получить количество вершин
    pub fn get_vertices_count(&self) -> usize {
        self.vertices.len()
    }

    /// Получить список __треугольных__ полигонов сетки: список "троек" индексов вершин, каждая из которых образует полигон.
    /// Значение можно использовать для итерации по полигонам. __Движок поддерживает только треугольные полигоны!__
    pub fn get_triangles(&self) -> Vec<(usize, usize, usize)> {
        self.indices
            .chunks_exact(3)
            .map(|triangle| {
                (
                    triangle[0] as usize,
                    triangle[1] as usize,
                    triangle[2] as usize,
                )
            })
            .collect()
    }

    /// Получить список вершин для чтения (в виде среза)
    pub fn get_vertices(&self) -> &[Vertex] {
        &self.vertices
    }

    /// Получить полную копию вершин
    pub fn get_vertices_clone(&self) -> Vec<Vertex> {
        self.vertices.clone()
    }

    /// Получить количество индексов вершин
    pub fn get_indices_count(&self) -> usize {
        self.indices.len()
    }

    /// Получить список индексов вершин для чтения (в виде среза)
    pub fn get_indices(&self) -> &[u32] {
        &self.indices
    }

    /// Получить полную копию индексов вершин
    pub fn get_indices_clone(&self) -> Vec<u32> {
        self.indices.clone()
    }

    /// Получить текущую версию сетки
    pub fn get_revision(&self) -> Revision {
        self.revision
    }

    /// Получить редактор сетки
    pub fn edit_mesh(&mut self) -> MeshUpdateGuard<'_> {
        MeshUpdateGuard::new(self)
    }

    /// Получить подсказку по использованию сетки
    pub fn get_usage_hint(&self) -> MeshUsageHint {
        self.usage_hint
    }

    /// Пересчитать нормали, тангенты и бинормали для всех вершин сетки
    fn recalculate_tbn(&mut self) {
        // Обнуляем текущие векторы перед накоплением
        for v in &mut self.vertices {
            v.normal = Vec3::ZERO;
            v.tangent = Vec3::ZERO;
            v.binormal = Vec3::ZERO;
        }

        // 1. Проходим по всем треугольникам и накапливаем ненормализованные N, T, B
        // (без нормализации вес автоматически пропорционален площади треугольника)
        for tri in self.indices.chunks_exact(3) {
            let i0 = tri[0] as usize;
            let i1 = tri[1] as usize;
            let i2 = tri[2] as usize;

            let p0 = self.vertices[i0].position;
            let p1 = self.vertices[i1].position;
            let p2 = self.vertices[i2].position;

            let uv0 = self.vertices[i0].texture_coords;
            let uv1 = self.vertices[i1].texture_coords;
            let uv2 = self.vertices[i2].texture_coords;

            let dp1 = p1 - p0;
            let dp2 = p2 - p0;

            let duv1 = uv1 - uv0;
            let duv2 = uv2 - uv0;

            // Нормаль (порядок dp1.cross(dp2) соответствует вашему тесту обхода)
            let face_normal = dp1.cross(dp2);

            let det = duv1.x * duv2.y - duv2.x * duv1.y;
            let (face_tangent, face_binormal) = if det.abs() > 1e-8 {
                let r = 1.0 / det;
                let t = (dp1 * duv2.y - dp2 * duv1.y) * r;
                let b = (dp2 * duv1.x - dp1 * duv2.x) * r;
                (t, b)
            } else {
                (Vec3::ZERO, Vec3::ZERO)
            };

            for &idx in &[i0, i1, i2] {
                self.vertices[idx].normal += face_normal;
                self.vertices[idx].tangent += face_tangent;
                self.vertices[idx].binormal += face_binormal;
            }
        }

        // 2. Ортонормируем базис для каждой вершины
        for v in &mut self.vertices {
            v.normal = v.normal.normalize_or_zero();

            // Ортогонализация Грама — Шмидта
            let t = v.tangent - v.normal * v.normal.dot(v.tangent);
            v.tangent = t.normalize_or_zero();

            // Если UV были вырождены, строим любой перпендикулярный вектор
            if v.tangent.length_squared() < 1e-6 {
                let up = if v.normal.y.abs() < 0.999 {
                    Vec3::Y
                } else {
                    Vec3::X
                };
                v.tangent = up.cross(v.normal).normalize_or_zero();
            }

            // Восстанавливаем бинормаль в вашей левосторонней системе (normal.cross(tangent))
            let mut b = v.normal.cross(v.tangent);
            // Учитываем возможное зеркалирование UV-развертки
            if b.dot(v.binormal) < 0.0 {
                b = -b;
            }
            v.binormal = b;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Mesh, Vertex};
    use glam::{Vec2, Vec3};

    fn raw_triangle() -> Vec<Vertex> {
        vec![
            Vertex {
                position: Vec3::ZERO,
                texture_coords: Vec2::ZERO,
                normal: Vec3::Z,
                tangent: Vec3::X,
                binormal: Vec3::Y,
            },
            Vertex {
                position: Vec3::X,
                texture_coords: Vec2::X,
                normal: Vec3::Z,
                tangent: Vec3::X,
                binormal: Vec3::Y,
            },
            Vertex {
                position: Vec3::Y,
                texture_coords: Vec2::Y,
                normal: Vec3::Z,
                tangent: Vec3::X,
                binormal: Vec3::Y,
            },
        ]
    }

    fn assert_triangle_winding_matches_normals(mesh: &Mesh) {
        for triangle in mesh.indices.chunks_exact(3) {
            let v0 = mesh.vertices[triangle[0] as usize];
            let v1 = mesh.vertices[triangle[1] as usize];
            let v2 = mesh.vertices[triangle[2] as usize];
            let face_normal = (v1.position - v0.position).cross(v2.position - v0.position);
            let vertex_normal = v0.normal + v1.normal + v2.normal;

            assert!(
                face_normal.dot(vertex_normal) > 0.0,
                "triangle indices {triangle:?} disagree with vertex normals"
            );
        }
    }

    #[test]
    fn raw_mesh_rejects_non_finite_vertex_attributes() {
        let mut vertices = raw_triangle();
        vertices[0].position.x = f32::NAN;
        assert!(Mesh::try_from_raw(vertices, vec![0, 1, 2], false, None).is_err());

        let mut vertices = raw_triangle();
        vertices[0].texture_coords.x = f32::INFINITY;
        assert!(Mesh::try_from_raw(vertices, vec![0, 1, 2], false, None).is_err());

        let mut vertices = raw_triangle();
        vertices[0].normal.y = f32::NEG_INFINITY;
        assert!(Mesh::try_from_raw(vertices, vec![0, 1, 2], false, None).is_err());

        let mut vertices = raw_triangle();
        vertices[0].tangent.z = f32::NAN;
        assert!(Mesh::try_from_raw(vertices, vec![0, 1, 2], false, None).is_err());

        let mut vertices = raw_triangle();
        vertices[0].binormal.x = f32::INFINITY;
        assert!(Mesh::try_from_raw(vertices, vec![0, 1, 2], false, None).is_err());
    }

    #[test]
    fn raw_mesh_recalculation_keeps_large_finite_geometry_finite() {
        let mut vertices = raw_triangle();
        vertices[0].position = Vec3::splat(f32::MAX);
        vertices[1].position = Vec3::splat(-f32::MAX);
        vertices[2].position = Vec3::new(f32::MAX, -f32::MAX, f32::MAX);

        let mesh = Mesh::try_from_raw(vertices, vec![0, 1, 2], true, None).unwrap();
        assert!(mesh.vertices.iter().all(|vertex| {
            vertex.position.is_finite()
                && vertex.texture_coords.is_finite()
                && vertex.normal.is_finite()
                && vertex.tangent.is_finite()
                && vertex.binormal.is_finite()
        }));
    }

    #[test]
    fn quad_has_correct_geometry_winding_and_tangent_frame() {
        let mesh = Mesh::try_new_quad(None, None).unwrap();
        assert_eq!(mesh.vertices.len(), 4);
        assert_eq!(mesh.indices, [0, 3, 2, 2, 1, 0]);
        assert_triangle_winding_matches_normals(&mesh);
        for vertex in mesh.vertices {
            assert_eq!(vertex.tangent.cross(vertex.binormal), vertex.normal);
        }
    }

    #[test]
    fn mesh_update_guard_exposes_vertex_count_and_triangle_indices() {
        let mut mesh = Mesh::try_new_quad(None, None).unwrap();
        let guard = mesh.edit_mesh();

        assert_eq!(guard.get_vertices_count(), 4);
        assert_eq!(guard.get_triangles(), [(0, 3, 2), (2, 1, 0)]);
    }

    #[test]
    fn mesh_update_guard_does_not_bump_revision_for_noop_edits() {
        let mut mesh = Mesh::try_new_quad(None, None).unwrap();
        let initial_revision = mesh.get_revision();
        let position = mesh.vertices[0].position;
        let texture_coords = mesh.vertices[0].texture_coords;

        {
            let mut guard = mesh.edit_mesh();
            assert!(!guard.set_position(0, position).unwrap());
            assert!(!guard.move_position(0, glam::Vec3::ZERO).unwrap());
            assert!(!guard.set_texture_coords(0, texture_coords).unwrap());
            assert!(!guard.move_texture_coords(0, glam::Vec2::ZERO).unwrap());
            assert!(
                !guard
                    .set_position(guard.get_vertices_count(), glam::Vec3::ONE)
                    .unwrap()
            );
            assert!(
                !guard
                    .set_texture_coords(guard.get_vertices_count(), glam::Vec2::ONE)
                    .unwrap()
            );
        }

        assert_eq!(mesh.get_revision(), initial_revision);
    }

    #[test]
    fn mesh_update_guard_applies_edits_and_bumps_revision_once() {
        let mut mesh = Mesh::try_new_quad(None, None).unwrap();
        let initial_revision = mesh.get_revision();

        {
            let mut guard = mesh.edit_mesh();
            assert!(
                guard
                    .set_position(0, glam::Vec3::new(-0.5, -0.5, 0.25))
                    .unwrap()
            );
            assert!(
                guard
                    .move_position(0, glam::Vec3::new(0.0, 0.0, 0.25))
                    .unwrap()
            );
            assert!(
                guard
                    .set_texture_coords(0, glam::Vec2::new(0.25, 0.125))
                    .unwrap()
            );
            assert!(
                guard
                    .move_texture_coords(0, glam::Vec2::new(0.25, 0.125))
                    .unwrap()
            );
        }

        assert_eq!(
            u64::from(mesh.get_revision()),
            u64::from(initial_revision) + 1
        );
        assert_eq!(mesh.vertices[0].position, glam::Vec3::new(-0.5, -0.5, 0.5));
        assert_eq!(mesh.vertices[0].texture_coords, glam::Vec2::new(0.5, 0.25));
    }

    #[test]
    fn mesh_update_guard_recalculates_tbn_after_geometry_edit() {
        let mut mesh = Mesh::try_new_quad(None, None).unwrap();
        let original_normal = mesh.vertices[0].normal;

        {
            let mut guard = mesh.edit_mesh();
            assert!(
                guard
                    .set_position(0, glam::Vec3::new(-0.5, -0.5, 0.5))
                    .unwrap()
            );
        }

        assert_ne!(mesh.vertices[0].normal, original_normal);
        for vertex in &mesh.vertices {
            assert!(vertex.normal.is_finite());
            assert!(vertex.tangent.is_finite());
            assert!(vertex.binormal.is_finite());
            assert!((vertex.normal.length() - 1.0).abs() < 1e-5);
            assert!((vertex.tangent.length() - 1.0).abs() < 1e-5);
            assert!((vertex.binormal.length() - 1.0).abs() < 1e-5);
            assert!(vertex.normal.dot(vertex.tangent).abs() < 1e-5);
            assert!((vertex.tangent.cross(vertex.binormal) - vertex.normal).length() < 1e-5);
        }
    }

    #[test]
    fn quad_rejects_degenerate_sizes() {
        assert!(Mesh::try_new_quad(Some(glam::Vec2::new(0.0, 1.0)), None).is_err());
        assert!(Mesh::try_new_quad(Some(glam::Vec2::splat(f32::from_bits(1))), None).is_err());
    }

    #[test]
    fn grid_meshes_reject_counts_that_cannot_be_indexed() {
        assert!(Mesh::try_new_sphere(1.0, u32::MAX, 3, None).is_err());
        assert!(Mesh::try_new_torus(1.0, 0.5, u32::MAX, 3, None).is_err());
        assert!(Mesh::try_new_cone(1.0, 1.0, u32::MAX, None).is_err());
        assert!(Mesh::try_new_cylinder(1.0, 1.0, u32::MAX, None).is_err());
    }

    #[test]
    fn cone_normals_remain_finite_for_large_dimensions() {
        let mesh = Mesh::try_new_cone(f32::MAX, f32::MAX, 3, None).unwrap();
        assert!(
            mesh.vertices
                .iter()
                .all(|vertex| { vertex.position.is_finite() && vertex.normal.is_finite() })
        );
    }

    #[test]
    fn torus_rejects_overflowing_outer_radius() {
        assert!(Mesh::try_new_torus(f32::MAX, f32::MAX, 3, 3, None).is_err());
    }

    #[test]
    fn torus_winding_matches_normals() {
        let mesh = Mesh::try_new_torus(2.0, 0.5, 8, 6, None).unwrap();
        assert_triangle_winding_matches_normals(&mesh);
    }

    #[test]
    fn cone_winding_matches_normals() {
        let mesh = Mesh::try_new_cone(1.0, 2.0, 8, None).unwrap();
        assert_triangle_winding_matches_normals(&mesh);
    }

    #[test]
    fn cylinder_winding_matches_normals() {
        let mesh = Mesh::try_new_cylinder(1.0, 2.0, 8, None).unwrap();
        assert_triangle_winding_matches_normals(&mesh);
    }
}
