//! Загрузка сцен и моделей из формата glTF 2.0 (.gltf / .glb)

use super::handles::{MaterialId, MeshId, NodeId, TextureId};
use super::material::Material;
use super::mesh::{Mesh, MeshUsageHint, Vertex};
use super::pictures::{MipMappedTexture, Picture, TexturePurpose};
use super::scene::Scene;
use crate::utils::ExecutionTimer;
use glam::{EulerRot, Quat, Vec2, Vec3};
use gltf::image::Format;
use image::imageops::FilterType;
use palette::Srgba;
use simple_error::{SimpleResult, simple_error};
use std::collections::HashMap;
use std::fs::read;
use std::path::Path;

fn gltf_uv_to_engine(uv: [f32; 2]) -> Vec2 {
    // Textures are uploaded with their pixel rows flipped for OpenGL, while glTF's
    // (0, 0) UV origin is the upper-left corner of the image.
    Vec2::new(uv[0], 1.0 - uv[1])
}

fn gltf_rotation_to_transform_euler(rotation: [f32; 4]) -> Vec3 {
    let rh_quat = Quat::from_xyzw(rotation[0], rotation[1], rotation[2], rotation[3]);
    let lh_quat = Quat::from_xyzw(-rh_quat.x, -rh_quat.y, rh_quat.z, rh_quat.w).normalize();
    let (yaw, pitch, roll) = lh_quat.to_euler(EulerRot::YXZ);
    // EulerRot::YXZ returns angles in Y, X, Z order. Transform::rotate accepts
    // an X, Y, Z vector and negates those angles when constructing its quaternion.
    Vec3::new(-pitch, -yaw, -roll)
}

fn collect_reachable_nodes(children: &[Vec<usize>], roots: &[usize]) -> SimpleResult<Vec<bool>> {
    let mut included_nodes = vec![false; children.len()];
    let mut pending_nodes = roots.to_vec();
    while let Some(node_index) = pending_nodes.pop() {
        let Some(included) = included_nodes.get_mut(node_index) else {
            return Err(simple_error!("glTF scene references an invalid node"));
        };
        if *included {
            continue;
        }
        *included = true;
        pending_nodes.extend(children[node_index].iter().copied());
    }
    Ok(included_nodes)
}

struct PreparedPrimitive {
    mesh: Mesh,
    material_index: Option<usize>,
}

struct PreparedMaterial {
    base_color: Srgba<u8>,
    texture_index: Option<usize>,
    ambient_map_index: Option<usize>,
    ambient_strength: f32,
    metallic_roughness_map_index: Option<usize>,
    metallic_factor: f32,
    roughness_factor: f32,
    normal_map_index: Option<usize>,
    normal_scale: f32,
    specular_map_index: Option<usize>,
    specular_map_alpha: bool,
    specular_color_map_index: Option<usize>,
    specular_color_factor: Vec3,
    specular_strength: f32,
    specular_color: Srgba<u8>,
    has_specular_color_map: bool,
    emissive_map_index: Option<usize>,
    emissive_color: Vec3,
}

struct PreparedNode {
    source_index: usize,
    translation: Vec3,
    rotation_euler: Vec3,
    scale: Vec3,
    mesh_index: Option<usize>,
    children: Vec<usize>,
}

/// Результат добавления glTF-модели в сцену
pub struct InstantiatedGltfModel {
    pub root_ids: Vec<NodeId>,
    pub mesh_ids: Vec<MeshId>,
    pub texture_ids: Vec<TextureId>,
}

fn prepare_selected_nodes(
    document: &gltf::Document,
) -> SimpleResult<(Vec<PreparedNode>, Vec<usize>)> {
    let gltf_nodes: Vec<_> = document.nodes().collect();
    let children: Vec<Vec<usize>> = gltf_nodes
        .iter()
        .map(|node| node.children().map(|child| child.index()).collect())
        .collect();
    let selected_scene = document
        .default_scene()
        .or_else(|| document.scenes().next());
    let root_node_indices: Vec<usize> = if let Some(scene) = selected_scene {
        scene.nodes().map(|node| node.index()).collect()
    } else {
        let mut has_parent = vec![false; gltf_nodes.len()];
        for child_indices in &children {
            for &child_index in child_indices {
                if let Some(has_parent) = has_parent.get_mut(child_index) {
                    *has_parent = true;
                }
            }
        }
        has_parent
            .iter()
            .enumerate()
            .filter_map(|(index, has_parent)| (!has_parent).then_some(index))
            .collect()
    };

    let included_nodes = collect_reachable_nodes(&children, &root_node_indices)?;
    let nodes = gltf_nodes
        .iter()
        .filter(|node| included_nodes[node.index()])
        .map(|node| {
            let (translation, rotation, scale) = node.transform().decomposed();
            PreparedNode {
                source_index: node.index(),
                translation: Vec3::new(translation[0], translation[1], -translation[2]),
                rotation_euler: gltf_rotation_to_transform_euler(rotation),
                scale: Vec3::new(scale[0], scale[1], scale[2]),
                mesh_index: node.mesh().map(|mesh| mesh.index()),
                children: children[node.index()].clone(),
            }
        })
        .collect();

    Ok((nodes, root_node_indices))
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
    /// Загрузить и подготовить модель с диска
    pub fn load_from_file<P: AsRef<Path>>(
        path: P,
        maybe_filter: Option<FilterType>,
    ) -> SimpleResult<Self> {
        let base_path = path.as_ref().parent().unwrap_or_else(|| Path::new("./"));
        let bytes = read(&path).map_err(|err| simple_error!(err.to_string()))?;
        Self::load_from_slice(&bytes, Some(base_path), maybe_filter)
    }

    /// Загрузить и подготовить модель из памяти
    pub fn load_from_slice<P: AsRef<Path>>(
        slice: &[u8],
        base_path: Option<P>,
        maybe_filter: Option<FilterType>,
    ) -> SimpleResult<Self> {
        let full_timer = ExecutionTimer::new("load_from_file");

        let timer = ExecutionTimer::new("import document and buffers");

        let base_path: &Path = base_path
            .as_ref()
            .map(AsRef::as_ref)
            .unwrap_or_else(|| Path::new("./"));
        let gltf::Gltf { document, blob } = gltf::Gltf::from_slice(slice)
            .map_err(|err| simple_error!("Failed to parse glTF: {err}"))?;
        let buffers = gltf::import_buffers(&document, Some(base_path), blob)
            .map_err(|err| simple_error!("Failed to import glTF buffers: {err}"))?;
        timer.finish();

        // Используем только одну выбранную сцену и ресурсы, на которые она ссылается.
        let timer = ExecutionTimer::new("select meshes");
        let (nodes, root_node_indices) = prepare_selected_nodes(&document)?;
        let mesh_count = document.meshes().count();
        let mut selected_meshes = vec![false; mesh_count];
        for mesh_index in nodes.iter().filter_map(|node| node.mesh_index) {
            if let Some(selected) = selected_meshes.get_mut(mesh_index) {
                *selected = true;
            }
        }
        timer.finish();

        let timer = ExecutionTimer::new("select materials");
        let mut selected_materials = vec![false; document.materials().count()];
        for mesh in document
            .meshes()
            .filter(|mesh| selected_meshes[mesh.index()])
        {
            for primitive in mesh.primitives() {
                if let Some(material_index) = primitive.material().index()
                    && let Some(selected) = selected_materials.get_mut(material_index)
                {
                    *selected = true;
                }
            }
        }
        timer.finish();

        let timer = ExecutionTimer::new("select images");
        let mut selected_images = vec![false; document.images().count()];
        let mut image_purposes = vec![Vec::<TexturePurpose>::new(); document.images().count()];
        for material in document.materials().filter(|material| {
            material
                .index()
                .is_some_and(|index| selected_materials[index])
        }) {
            let pbr = material.pbr_metallic_roughness();
            let specular = material.specular();
            let specular_texture = specular
                .as_ref()
                .and_then(|specular| specular.specular_texture());
            let specular_color_texture = specular
                .as_ref()
                .and_then(|specular| specular.specular_color_texture());
            let image_refs = [
                pbr.base_color_texture().map(|info| {
                    (
                        info.texture().source().index(),
                        TexturePurpose::Color,
                        info.tex_coord(),
                    )
                }),
                pbr.metallic_roughness_texture().map(|info| {
                    (
                        info.texture().source().index(),
                        TexturePurpose::MetallicRoughness,
                        info.tex_coord(),
                    )
                }),
                material.normal_texture().map(|info| {
                    (
                        info.texture().source().index(),
                        TexturePurpose::Normal,
                        info.tex_coord(),
                    )
                }),
                material.occlusion_texture().map(|info| {
                    (
                        info.texture().source().index(),
                        TexturePurpose::Ambient,
                        info.tex_coord(),
                    )
                }),
                material.emissive_texture().map(|info| {
                    (
                        info.texture().source().index(),
                        TexturePurpose::Color,
                        info.tex_coord(),
                    )
                }),
                specular_texture.as_ref().map(|info| {
                    (
                        info.texture().source().index(),
                        TexturePurpose::Specular,
                        info.tex_coord(),
                    )
                }),
                specular_color_texture.as_ref().map(|info| {
                    (
                        info.texture().source().index(),
                        TexturePurpose::SpecularColor,
                        info.tex_coord(),
                    )
                }),
            ];
            for (image_index, purpose, tex_coord) in image_refs.into_iter().flatten() {
                if tex_coord != 0 {
                    return Err(simple_error!(
                        "glTF material texture coordinates set {tex_coord} is unsupported; only TEXCOORD_0 is currently available"
                    ));
                }
                if let (Some(selected), Some(purposes)) = (
                    selected_images.get_mut(image_index),
                    image_purposes.get_mut(image_index),
                ) {
                    *selected = true;
                    if !purposes.contains(&purpose) {
                        purposes.push(purpose);
                    }
                }
            }
        }
        timer.finish();

        let timer = ExecutionTimer::new("decode selected images");
        let images =
            import_selected_images(&document, Some(base_path), &buffers, &selected_images)?;
        timer.finish();

        // 1. Конвертируем только используемые изображения в MipMappedTexture.
        let timer = ExecutionTimer::new("create textures");
        let mut textures = Vec::new();
        let mut texture_indices = HashMap::new();
        for (image_index, maybe_img) in images.iter().enumerate() {
            let Some(img) = maybe_img else {
                continue;
            };
            let purposes = &image_purposes[image_index];
            if purposes.is_empty() {
                continue;
            }
            let width = usize::try_from(img.width).map_err(|_| simple_error!("Invalid width"))?;
            let height =
                usize::try_from(img.height).map_err(|_| simple_error!("Invalid height"))?;

            let timer = ExecutionTimer::new("convert pixels");
            let pixels = convert_gltf_image_to_srgba(img)?;
            timer.finish();

            let timer = ExecutionTimer::new("create picture");
            let picture = Picture::try_from_raw(width, height, pixels)?;
            timer.finish();
            for purpose in purposes.iter().copied() {
                let timer = ExecutionTimer::new("create texture");
                texture_indices.insert((image_index, purpose), textures.len());
                let texture_picture = picture.clone();
                textures.push(MipMappedTexture::try_from_picture(
                    texture_picture,
                    maybe_filter,
                    Some(purpose),
                )?);
                timer.finish();
            }
        }
        timer.finish();

        // 2. Извлекаем базовые факторы, текстурные карты и параметры освещения glTF.
        let timer = ExecutionTimer::new("extract material factors and texture maps");
        let mut materials = Vec::new();
        let mut material_indices = vec![None; selected_materials.len()];
        for mat in document.materials().filter(|material| {
            material
                .index()
                .is_some_and(|index| selected_materials[index])
        }) {
            let pbr = mat.pbr_metallic_roughness();
            let factor = pbr.base_color_factor();
            let base_color = Srgba::new(
                (factor[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                (factor[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                (factor[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                (factor[3].clamp(0.0, 1.0) * 255.0).round() as u8,
            );
            let resolve = |image_index: Option<usize>, purpose: TexturePurpose| {
                image_index.and_then(|index| texture_indices.get(&(index, purpose)).copied())
            };
            let texture_index = resolve(
                pbr.base_color_texture()
                    .map(|info| info.texture().source().index()),
                TexturePurpose::Color,
            );
            let emissive_texture = mat.emissive_texture();
            let ambient_texture = mat.occlusion_texture();
            let normal_texture = mat.normal_texture();
            let metallic_roughness = pbr.metallic_roughness_texture();
            let emissive_factor = mat.emissive_factor();
            let emissive_strength = mat.emissive_strength().unwrap_or(1.0);
            let specular = mat.specular();
            let specular_strength = specular
                .as_ref()
                .map_or(0.5, |value| 0.5 * value.specular_factor());
            let specular_color_factor = specular
                .as_ref()
                .map_or([1.0; 3], |value| value.specular_color_factor());
            let specular_color = Srgba::new(255, 255, 255, 255);
            let specular_texture = specular.as_ref().and_then(|value| value.specular_texture());
            let specular_color_texture = specular
                .as_ref()
                .and_then(|value| value.specular_color_texture());
            let specular_map_alpha = specular_texture.is_some();
            let specular_map_index = specular_texture.and_then(|info| {
                resolve(
                    Some(info.texture().source().index()),
                    TexturePurpose::Specular,
                )
            });

            if let Some(material_index) = mat.index() {
                material_indices[material_index] = Some(materials.len());
            }
            materials.push(PreparedMaterial {
                base_color,
                texture_index,
                ambient_map_index: ambient_texture.as_ref().and_then(|info| {
                    resolve(
                        Some(info.texture().source().index()),
                        TexturePurpose::Ambient,
                    )
                }),
                ambient_strength: ambient_texture
                    .map_or(1.0, |info| info.strength().clamp(0.0, 1.0)),
                metallic_roughness_map_index: metallic_roughness.as_ref().and_then(|info| {
                    resolve(
                        Some(info.texture().source().index()),
                        TexturePurpose::MetallicRoughness,
                    )
                }),
                metallic_factor: pbr.metallic_factor().clamp(0.0, 1.0),
                roughness_factor: pbr.roughness_factor().clamp(0.0, 1.0),
                normal_map_index: normal_texture.as_ref().and_then(|info| {
                    resolve(
                        Some(info.texture().source().index()),
                        TexturePurpose::Normal,
                    )
                }),
                normal_scale: normal_texture.map_or(1.0, |info| info.scale().max(0.0)),
                specular_map_index,
                specular_map_alpha,
                specular_color_map_index: specular_color_texture.as_ref().and_then(|info| {
                    resolve(
                        Some(info.texture().source().index()),
                        TexturePurpose::SpecularColor,
                    )
                }),
                has_specular_color_map: specular_color_texture.is_some(),
                specular_color_factor: Vec3::from_array(specular_color_factor),
                specular_strength,
                specular_color,
                emissive_map_index: emissive_texture.as_ref().and_then(|info| {
                    resolve(Some(info.texture().source().index()), TexturePurpose::Color)
                }),
                emissive_color: Vec3::from_array(emissive_factor) * emissive_strength,
            });
        }
        timer.finish();

        // 3. Извлекаем используемые меши и переводим их из правосторонней системы glTF в левостороннюю (+Z вглубь).
        let timer = ExecutionTimer::new("extract and transform meshes");
        let mut meshes = Vec::with_capacity(mesh_count);
        for gltf_mesh in document.meshes() {
            if !selected_meshes[gltf_mesh.index()] {
                meshes.push(Vec::new());
                continue;
            }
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
                        texture_coords: gltf_uv_to_engine(uv),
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

                let material_index = primitive
                    .material()
                    .index()
                    .and_then(|index| material_indices.get(index).copied().flatten());
                primitives.push(PreparedPrimitive {
                    mesh,
                    material_index,
                });
            }
            meshes.push(primitives);
        }
        timer.finish();

        full_timer.finish();
        Ok(Self {
            textures,
            materials,
            meshes,
            nodes,
            root_node_indices,
        })
    }

    /// Добавить выбранную сцену модели в Scene и вернуть ее независимые корневые узлы.
    pub fn instantiate_into(self, scene: &mut Scene) -> SimpleResult<InstantiatedGltfModel> {
        let texture_ids: Vec<TextureId> = self
            .textures
            .into_iter()
            .map(|tex| scene.register_texture(tex))
            .collect();

        let material_ids: Vec<MaterialId> = self
            .materials
            .into_iter()
            .map(|mat| {
                let resolve_texture =
                    |index: Option<usize>| index.and_then(|index| texture_ids.get(index).copied());
                let diffuse_texture = resolve_texture(mat.texture_index);
                scene.register_material(Material {
                    base_color: mat.base_color,
                    diffuse_texture,
                    ambient_map: resolve_texture(mat.ambient_map_index),
                    ambient_strength: mat.ambient_strength,
                    metallic_roughness_map: resolve_texture(mat.metallic_roughness_map_index),
                    metallic_factor: mat.metallic_factor,
                    roughness_factor: mat.roughness_factor,
                    normal_map: resolve_texture(mat.normal_map_index),
                    normal_scale: mat.normal_scale,
                    specular_map: resolve_texture(mat.specular_map_index),
                    specular_map_alpha: mat.specular_map_alpha,
                    specular_color_map: resolve_texture(mat.specular_color_map_index),
                    has_specular_color_map: mat.has_specular_color_map,
                    specular_color_factor: mat.specular_color_factor,
                    specular_strength: mat.specular_strength,
                    specular_color: mat.specular_color,
                    emissive_map: resolve_texture(mat.emissive_map_index),
                    emissive_color: mat.emissive_color,
                    ..Default::default()
                })
            })
            .collect();

        let mut registered_meshes: Vec<Vec<(MeshId, Option<MaterialId>)>> =
            Vec::with_capacity(self.meshes.len());
        let mut all_mesh_ids = Vec::new();
        for prim_list in self.meshes {
            let mut reg_prims = Vec::with_capacity(prim_list.len());
            for prim in prim_list {
                let mesh_id = scene.register_mesh(prim.mesh);
                all_mesh_ids.push(mesh_id);
                let mat_id = prim
                    .material_index
                    .and_then(|idx| material_ids.get(idx).copied());
                reg_prims.push((mesh_id, mat_id));
            }
            registered_meshes.push(reg_prims);
        }

        let mut created_nodes: HashMap<usize, NodeId> = HashMap::new();

        for pnode in &self.nodes {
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

            created_nodes.insert(pnode.source_index, node_id);
        }

        // Связываем иерархию родитель -> потомок внутри выбранной сцены.
        for pnode in &self.nodes {
            let Some(&parent_node_id) = created_nodes.get(&pnode.source_index) else {
                continue;
            };
            for &child_idx in &pnode.children {
                if let Some(&child_node_id) = created_nodes.get(&child_idx) {
                    scene.set_parent(child_node_id, Some(parent_node_id))?;
                }
            }
        }

        let root_ids = self
            .root_node_indices
            .iter()
            .filter_map(|root_index| created_nodes.get(root_index).copied())
            .collect();

        Ok(InstantiatedGltfModel {
            root_ids,
            mesh_ids: all_mesh_ids,
            texture_ids,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PreparedGltfModel, PreparedNode, collect_reachable_nodes, gltf_rotation_to_transform_euler,
        gltf_uv_to_engine, import_selected_images,
    };
    use crate::graphics::Scene;
    use glam::{EulerRot, Quat, Vec2, Vec3};
    use image::{DynamicImage, RgbaImage};
    use std::io::Cursor;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TemporaryDirectory(PathBuf);

    impl TemporaryDirectory {
        fn new() -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock should be after UNIX epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "steps3d-gltf-images-{}-{unique}",
                std::process::id()
            ));
            std::fs::create_dir(&path).expect("temporary directory should be created");
            Self(path)
        }
    }

    impl Drop for TemporaryDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tiny_png() -> Vec<u8> {
        let image =
            DynamicImage::ImageRgba8(RgbaImage::from_pixel(2, 2, image::Rgba([17, 29, 43, 255])));
        let mut output = Cursor::new(Vec::new());
        image
            .write_to(&mut output, image::ImageFormat::Png)
            .expect("test PNG should encode");
        output.into_inner()
    }

    fn make_glb_with_image_view(png: &[u8]) -> Vec<u8> {
        let mut binary_chunk = png.to_vec();
        while binary_chunk.len() % 4 != 0 {
            binary_chunk.push(0);
        }

        let json = format!(
            "{{\"asset\":{{\"version\":\"2.0\"}},\"buffers\":[{{\"byteLength\":{}}}],\"bufferViews\":[{{\"buffer\":0,\"byteOffset\":0,\"byteLength\":{}}}],\"images\":[{{\"bufferView\":0,\"mimeType\":\"image/png\"}},{{\"uri\":\"unused-missing.png\"}}]}}",
            png.len(),
            png.len()
        );
        let mut json_chunk = json.into_bytes();
        while json_chunk.len() % 4 != 0 {
            json_chunk.push(b' ');
        }

        let total_length = 12 + 8 + json_chunk.len() + 8 + binary_chunk.len();
        let mut glb = Vec::with_capacity(total_length);
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2_u32.to_le_bytes());
        glb.extend_from_slice(&(total_length as u32).to_le_bytes());
        glb.extend_from_slice(&(json_chunk.len() as u32).to_le_bytes());
        glb.extend_from_slice(b"JSON");
        glb.extend_from_slice(&json_chunk);
        glb.extend_from_slice(&(binary_chunk.len() as u32).to_le_bytes());
        glb.extend_from_slice(b"BIN\0");
        glb.extend_from_slice(&binary_chunk);
        glb
    }

    fn prepared_node(source_index: usize, children: Vec<usize>) -> PreparedNode {
        PreparedNode {
            source_index,
            translation: Vec3::ZERO,
            rotation_euler: Vec3::ZERO,
            scale: Vec3::ONE,
            mesh_index: None,
            children,
        }
    }

    #[test]
    fn selectively_imports_only_referenced_glb_buffer_view_images() {
        let png = tiny_png();
        let glb = make_glb_with_image_view(&png);
        let gltf = gltf::Gltf::from_slice(&glb).unwrap();
        let buffers = gltf::import_buffers(&gltf.document, None, gltf.blob.clone()).unwrap();

        let images =
            import_selected_images(&gltf.document, None, &buffers, &[true, false]).unwrap();

        let image = images[0].as_ref().expect("selected image should be loaded");
        assert_eq!((image.width, image.height), (2, 2));
        assert!(
            images[1].is_none(),
            "unused URI should not be read or decoded"
        );
        assert_eq!(image.pixels, [17, 29, 43, 255].repeat(4));
    }

    #[test]
    fn selectively_imports_only_referenced_external_images() {
        let temporary_directory = TemporaryDirectory::new();
        let png = tiny_png();
        std::fs::write(temporary_directory.0.join("used.png"), &png)
            .expect("test image should be written");
        let gltf = gltf::Gltf::from_slice(
            br#"{"asset":{"version":"2.0"},"images":[{"uri":"used.png"},{"uri":"unused-missing.png"}]}"#,
        )
        .unwrap();
        let buffers = gltf::import_buffers(
            &gltf.document,
            Some(&temporary_directory.0),
            gltf.blob.clone(),
        )
        .unwrap();

        let images = import_selected_images(
            &gltf.document,
            Some(&temporary_directory.0),
            &buffers,
            &[true, false],
        )
        .unwrap();

        assert_eq!(images[0].as_ref().unwrap().width, 2);
        assert!(
            images[1].is_none(),
            "unused URI should not be read or decoded"
        );
    }

    #[test]
    fn gltf_uv_vertical_origin_matches_flipped_opengl_texture_storage() {
        assert_eq!(gltf_uv_to_engine([0.0, 0.0]), Vec2::new(0.0, 1.0));
        assert_eq!(gltf_uv_to_engine([1.0, 1.0]), Vec2::new(1.0, 0.0));
        assert_eq!(gltf_uv_to_engine([0.25, 0.75]), Vec2::new(0.25, 0.25));
    }

    #[test]
    fn converted_gltf_rotation_matches_engine_transform_convention() {
        for source_rotation in [
            Quat::from_rotation_x(0.7),
            Quat::from_rotation_y(-0.4),
            Quat::from_rotation_z(0.9),
            Quat::from_euler(EulerRot::XYZ, 0.3, -0.6, 0.8),
        ] {
            let engine_rotation = Quat::from_xyzw(
                -source_rotation.x,
                -source_rotation.y,
                source_rotation.z,
                source_rotation.w,
            )
            .normalize();
            let euler = gltf_rotation_to_transform_euler(source_rotation.to_array());
            let actual_rotation = Quat::from_euler(EulerRot::YXZ, -euler.y, -euler.x, -euler.z);

            for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                let expected = engine_rotation * axis;
                let actual = actual_rotation * axis;
                assert!((actual - expected).length() < 1e-5);
            }
        }
    }

    #[test]
    fn reachability_includes_only_selected_scene_roots_and_descendants() {
        let children = vec![vec![1], vec![], vec![3], vec![]];
        let included = collect_reachable_nodes(&children, &[0]).unwrap();

        assert_eq!(included, [true, true, false, false]);
    }

    #[test]
    fn imports_maps_and_factors_from_bundled_lantern_model() {
        let model = PreparedGltfModel::load_from_file(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/models/Lantern.glb"),
            None,
        )
        .expect("bundled model should load");
        let mut scene = Scene::default();
        model
            .instantiate_into(&mut scene)
            .expect("model should instantiate");

        let material = scene
            .iter()
            .find_map(|(_, node)| match node.get_content() {
                crate::graphics::SceneNodeContent::Mesh(_, Some(material_id)) => {
                    scene.get_material(material_id)
                }
                _ => None,
            })
            .expect("bundled model should use a material");

        assert!(material.diffuse_texture.is_some());
        assert!(material.normal_map.is_some());
        assert!(material.metallic_roughness_map.is_some());
        assert!(material.emissive_map.is_some());
        assert!((0.0..=1.0).contains(&material.metallic_factor));
        assert!((0.0..=1.0).contains(&material.roughness_factor));
    }

    #[test]
    fn instantiate_keeps_a_single_model_root_at_scene_root() {
        let model = PreparedGltfModel {
            textures: Vec::new(),
            materials: Vec::new(),
            meshes: Vec::new(),
            nodes: vec![prepared_node(3, vec![4]), prepared_node(4, vec![])],
            root_node_indices: vec![3],
        };
        let mut scene = Scene::default();

        let model = model.instantiate_into(&mut scene).unwrap();

        assert_eq!(model.root_ids.len(), 1);
        assert_eq!(
            scene.get_node(model.root_ids[0]).unwrap().get_parent(),
            None
        );
        let child = scene
            .iter()
            .find_map(|(id, node)| (node.get_parent() == Some(model.root_ids[0])).then_some(id))
            .expect("child node should retain its hierarchy");
        assert_eq!(
            scene.get_node(child).unwrap().get_parent(),
            Some(model.root_ids[0])
        );
    }

    #[test]
    fn instantiate_keeps_multiple_model_roots_independent() {
        let model = PreparedGltfModel {
            textures: Vec::new(),
            materials: Vec::new(),
            meshes: Vec::new(),
            nodes: vec![prepared_node(2, vec![]), prepared_node(5, vec![])],
            root_node_indices: vec![2, 5],
        };
        let mut scene = Scene::default();

        let model = model.instantiate_into(&mut scene).unwrap();

        assert_eq!(model.root_ids.len(), 2);
        assert!(
            model
                .root_ids
                .iter()
                .all(|root| scene.get_node(*root).unwrap().get_parent().is_none())
        );
    }
}

fn import_selected_images(
    document: &gltf::Document,
    base_path: Option<&Path>,
    buffers: &[gltf::buffer::Data],
    selected_images: &[bool],
) -> SimpleResult<Vec<Option<gltf::image::Data>>> {
    let image_count = document.images().count();
    if selected_images.len() != image_count {
        return Err(simple_error!(
            "Selected image mask has length {}, expected {}",
            selected_images.len(),
            image_count
        ));
    }

    let mut images: Vec<Option<gltf::image::Data>> =
        std::iter::repeat_with(|| None).take(image_count).collect();
    for image in document.images() {
        let image_index = image.index();
        if !selected_images[image_index] {
            continue;
        }

        let data = gltf::image::Data::from_source(image.source(), base_path, buffers)
            .map_err(|err| simple_error!("Failed to import glTF image {image_index}: {err}"))?;
        images[image_index] = Some(data);
    }

    Ok(images)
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
