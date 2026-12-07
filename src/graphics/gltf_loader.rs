//! Загрузка сцен и моделей из формата glTF 2.0 (.gltf / .glb)

use super::handles::{MaterialId, MeshId, NodeId, TextureId};
use super::material::Material;
use super::mesh::{Mesh, MeshUsageHint, Vertex};
use super::pictures::{MipMappedTexture, Picture};
use super::scene::Scene;
use glam::{EulerRot, Mat4, Quat, Vec2, Vec3};
use gltf::image::Format;
use palette::Srgba;
use simple_error::{SimpleResult, simple_error};
use std::collections::HashMap;
use std::path::Path;

struct PreparedPrimitive {
    mesh: Mesh,
    material_index: Option<usize>,
}

struct PreparedMaterial {
    base_color: Srgba<u8>,
    texture_index: Option<usize>,
}

struct PreparedNode {
    translation: Vec3,
    rotation_euler: Vec3,
    scale: Vec3,
    mesh_index: Option<usize>,
    children: Vec<usize>,
}

/// Подготовленные на CPU данные glTF-модели (независимы от Scene и OpenGL)
pub struct PreparedGltfModel {
    textures: Vec<MipMappedTexture>,
    materials: Vec<PreparedMaterial>,
    meshes: Vec<Vec<PreparedPrimitive>>,
    nodes: Vec<PreparedNode>,
    root_node_indices: Vec<usize>,
}

impl PreparedGltfModel {
    /// Загрузить и подготовить модель с диска (безопасно вызывать в spawn_blocking)
    pub fn load_from_file<P: AsRef<Path>>(path: P) -> SimpleResult<Self> {
        let (document, buffers, images) =
            gltf::import(path).map_err(|err| simple_error!("Failed to import glTF: {err}"))?;

        // 1. Конвертируем изображения в MipMappedTexture
        let mut textures = Vec::with_capacity(images.len());
        for img in images {
            let width = usize::try_from(img.width).map_err(|_| simple_error!("Invalid width"))?;
            let height =
                usize::try_from(img.height).map_err(|_| simple_error!("Invalid height"))?;
            let pixels = convert_gltf_image_to_srgba(&img)?;
            let picture = Picture::try_from_raw(width, height, pixels)?;
            textures.push(MipMappedTexture::try_from_picture(picture, None)?);
        }

        // 2. Извлекаем материалы
        let mut materials = Vec::new();
        for mat in document.materials() {
            let pbr = mat.pbr_metallic_roughness();
            let factor = pbr.base_color_factor();
            let base_color = Srgba::new(
                (factor[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                (factor[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                (factor[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                (factor[3].clamp(0.0, 1.0) * 255.0).round() as u8,
            );
            let texture_index = pbr
                .base_color_texture()
                .map(|info| info.texture().source().index());

            materials.push(PreparedMaterial {
                base_color,
                texture_index,
            });
        }

        // 3. Извлекаем меши и переводим их из правосторонней системы glTF в левостороннюю (+Z вглубь)
        let mut meshes = Vec::new();
        for gltf_mesh in document.meshes() {
            let mut primitives = Vec::new();
            for primitive in gltf_mesh.primitives() {
                if primitive.mode() != gltf::mesh::Mode::Triangles {
                    continue; // Поддерживаем только треугольники
                }

                let reader = primitive.reader(|buffer| Some(&buffers[buffer.index()]));
                let Some(positions_iter) = reader.read_positions() else {
                    continue;
                };
                let positions: Vec<[f32; 3]> = positions_iter.collect();
                let vertex_count = positions.len();

                let tex_coords: Vec<[f32; 2]> = reader
                    .read_tex_coords(0)
                    .map(|tc| tc.into_f32().collect())
                    .unwrap_or_else(|| vec![[0.0, 0.0]; vertex_count]);

                let has_normals = reader.read_normals().is_some();
                let normals: Vec<[f32; 3]> = reader
                    .read_normals()
                    .map(|n| n.collect())
                    .unwrap_or_else(|| vec![[0.0, 1.0, 0.0]; vertex_count]);

                let has_tangents = reader.read_tangents().is_some();
                let tangents: Vec<[f32; 4]> = reader
                    .read_tangents()
                    .map(|t| t.collect())
                    .unwrap_or_else(|| vec![[1.0, 0.0, 0.0, 1.0]; vertex_count]);

                let mut vertices = Vec::with_capacity(vertex_count);
                for i in 0..vertex_count {
                    let p = positions[i];
                    let uv = tex_coords.get(i).copied().unwrap_or([0.0, 0.0]);
                    let n = normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]);
                    let t = tangents.get(i).copied().unwrap_or([1.0, 0.0, 0.0, 1.0]);

                    // Инвертируем Z для перехода из RH (glTF) в LH (Cranberry)
                    let position = Vec3::new(p[0], p[1], -p[2]);
                    let normal = Vec3::new(n[0], n[1], -n[2]).normalize_or_zero();
                    let tangent = Vec3::new(t[0], t[1], -t[2]).normalize_or_zero();
                    let binormal = normal.cross(tangent) * t[3];

                    vertices.push(Vertex {
                        position,
                        texture_coords: Vec2::new(uv[0], uv[1]),
                        normal,
                        tangent,
                        binormal,
                    });
                }

                // Индексы: при отражении оси Z меняем порядок обхода (i0, i2, i1)
                let raw_indices: Vec<u32> = match reader.read_indices() {
                    Some(iter) => iter.into_u32().collect(),
                    None => (0..u32::try_from(vertex_count).unwrap_or(0)).collect(),
                };

                let mut indices = Vec::with_capacity(raw_indices.len());
                for tri in raw_indices.chunks_exact(3) {
                    indices.extend_from_slice(&[tri[0], tri[2], tri[1]]);
                }

                let mesh = Mesh::try_from_raw(
                    vertices,
                    indices,
                    !has_normals || !has_tangents,
                    Some(MeshUsageHint::Static),
                )?;

                primitives.push(PreparedPrimitive {
                    mesh,
                    material_index: primitive.material().index(),
                });
            }
            meshes.push(primitives);
        }

        // 4. Извлекаем дерево узлов
        let mut nodes = Vec::new();
        for node in document.nodes() {
            let (t, r, s) = node.transform().decomposed();
            // Отражение оси Z для позиции и кватерниона поворота
            let translation = Vec3::new(t[0], t[1], -t[2]);
            let rh_quat = Quat::from_xyzw(r[0], r[1], r[2], r[3]);
            let lh_quat = Quat::from_xyzw(-rh_quat.x, -rh_quat.y, rh_quat.z, rh_quat.w).normalize();
            let (rx, ry, rz) = lh_quat.to_euler(EulerRot::YXZ);

            nodes.push(PreparedNode {
                translation,
                rotation_euler: Vec3::new(rx, ry, rz),
                scale: Vec3::new(s[0], s[1], s[2]),
                mesh_index: node.mesh().map(|m| m.index()),
                children: node.children().map(|c| c.index()).collect(),
            });
        }

        let root_node_indices = document
            .default_scene()
            .or_else(|| document.scenes().next())
            .map(|s| s.nodes().map(|n| n.index()).collect())
            .unwrap_or_default();

        Ok(Self {
            textures,
            materials,
            meshes,
            nodes,
            root_node_indices,
        })
    }

    /// Встроить подготовленную модель в Scene и вернуть корневой Pivot
    pub fn instantiate_into(self, scene: &mut Scene) -> SimpleResult<NodeId> {
        let texture_ids: Vec<TextureId> = self
            .textures
            .into_iter()
            .map(|tex| scene.register_texture(tex))
            .collect();

        let material_ids: Vec<MaterialId> = self
            .materials
            .into_iter()
            .map(|mat| {
                let diffuse_texture = mat
                    .texture_index
                    .and_then(|idx| texture_ids.get(idx).copied());
                scene.register_material(Material {
                    base_color: mat.base_color,
                    diffuse_texture,
                })
            })
            .collect();

        let mut registered_meshes: Vec<Vec<(MeshId, Option<MaterialId>)>> =
            Vec::with_capacity(self.meshes.len());
        for prim_list in self.meshes {
            let mut reg_prims = Vec::with_capacity(prim_list.len());
            for prim in prim_list {
                let mesh_id = scene.register_mesh(prim.mesh);
                let mat_id = prim
                    .material_index
                    .and_then(|idx| material_ids.get(idx).copied());
                reg_prims.push((mesh_id, mat_id));
            }
            registered_meshes.push(reg_prims);
        }

        let model_root = scene.create_pivot();
        let mut created_nodes: HashMap<usize, NodeId> = HashMap::new();

        for (idx, pnode) in self.nodes.iter().enumerate() {
            let node_id = scene.create_pivot();
            if let Some(scene_node) = scene.get_node_mut(node_id) {
                scene_node.local_transform.set_position(pnode.translation)?;
                scene_node.local_transform.rotate(pnode.rotation_euler)?;
                scene_node.local_transform.set_scale(pnode.scale)?;
            }

            // Прикрепляем все примитивы меша к этому узлу
            if let Some(mesh_idx) = pnode.mesh_index
                && let Some(prims) = registered_meshes.get(mesh_idx)
            {
                for &(mesh_id, mat_id) in prims {
                    let prim_node = scene.create_mesh_node(mesh_id, mat_id)?;
                    scene.set_parent(prim_node, Some(node_id))?;
                }
            }

            created_nodes.insert(idx, node_id);
        }

        // Связываем иерархию родитель -> потомок
        for (idx, pnode) in self.nodes.iter().enumerate() {
            let Some(&parent_node_id) = created_nodes.get(&idx) else {
                continue;
            };
            for &child_idx in &pnode.children {
                if let Some(&child_node_id) = created_nodes.get(&child_idx) {
                    scene.set_parent(child_node_id, Some(parent_node_id))?;
                }
            }
        }
        for root_idx in self.root_node_indices {
            if let Some(&root_node_id) = created_nodes.get(&root_idx) {
                scene.set_parent(root_node_id, Some(model_root))?;
            }
        }
        Ok(model_root)
    }
}

fn convert_gltf_image_to_srgba(img: &gltf::image::Data) -> SimpleResult<Vec<Srgba<u8>>> {
    match img.format {
        Format::R8G8B8A8 => Ok(img
            .pixels
            .chunks_exact(4)
            .map(|c| Srgba::new(c[0], c[1], c[2], c[3]))
            .collect()),
        Format::R8G8B8 => Ok(img
            .pixels
            .chunks_exact(3)
            .map(|c| Srgba::new(c[0], c[1], c[2], 255))
            .collect()),
        Format::R8G8 => Ok(img
            .pixels
            .chunks_exact(2)
            .map(|c| Srgba::new(c[0], c[0], c[0], c[1]))
            .collect()),
        Format::R8 => Ok(img
            .pixels
            .iter()
            .map(|&v| Srgba::new(v, v, v, 255))
            .collect()),
        other => Err(simple_error!("Unsupported glTF image format: {:?}", other)),
    }
}
