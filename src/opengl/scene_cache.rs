use super::buffer_object::OpenGlMesh;
use super::queue::{GpuInitStatus, RenderQueueCommandProducer};
use super::texture::RegularTexture;
use crate::graphics::{MeshId, Picture, Scene, TextureId};
use palette::Srgba;
use simple_error::SimpleResult;
use std::collections::BTreeMap;

/// Кэш объектов сцены для OpenGL
pub struct OpenGlSceneCache {
    /// Очередь команд OpenGL
    render_producer: RenderQueueCommandProducer,
    /// Геометрия
    meshes: BTreeMap<MeshId, OpenGlMesh>,
    /// Текстуры
    textures: BTreeMap<TextureId, RegularTexture>,
    /// Текстура по-умолчанию (белый пиксель)
    fallback_white_texture: RegularTexture,
}
impl OpenGlSceneCache {
    /// Создать кэш
    pub fn try_new(render_producer: RenderQueueCommandProducer) -> SimpleResult<OpenGlSceneCache> {
        let white_pixel: Picture = Picture::try_new(1, 1, Some(Srgba::new(255, 255, 255, 255)))?;
        let fallback_white_texture =
            RegularTexture::try_from_picture(render_producer.clone(), &white_pixel)?;
        Ok(Self {
            render_producer,
            meshes: BTreeMap::new(),
            textures: BTreeMap::new(),
            fallback_white_texture,
        })
    }

    /// Синхронизировать все меши и текстуры сцены с GPU
    pub fn sync(&mut self, scene: &Scene) -> SimpleResult<()> {
        for (mesh_id, mesh) in scene.iter_meshes() {
            if !self.meshes.contains_key(&mesh_id) {
                let gl_mesh =
                    OpenGlMesh::try_new_from_mesh(mesh, self.render_producer.clone(), None, None)?;
                self.meshes.insert(mesh_id, gl_mesh);
            }
        }
        self.meshes.retain(|id, _| scene.get_mesh(*id).is_some());

        for (tex_id, tex) in scene.iter_textures() {
            if !self.textures.contains_key(&tex_id) {
                let gl_tex =
                    RegularTexture::try_from_mip_mapped(self.render_producer.clone(), tex)?;
                self.textures.insert(tex_id, gl_tex);
            }
        }
        self.textures
            .retain(|id, _| scene.get_texture(*id).is_some());

        Ok(())
    }

    /// Получить агрегированный статус инициализации всех GPU-ресурсов кэша.
    /// Включает fallback-текстуру, используемую для материалов без текстуры.
    pub fn get_init_status(&self) -> GpuInitStatus {
        let statuses: Vec<_> = self
            .meshes
            .values()
            .map(OpenGlMesh::get_init_status)
            .chain(self.textures.values().map(RegularTexture::get_init_status))
            .chain(std::iter::once(
                self.fallback_white_texture.get_init_status(),
            ))
            .collect();

        GpuInitStatus::aggregate(&statuses)
    }

    /// Получить OpenGL-сетку по дескриптору сетки из сцены
    pub fn get_mesh(&self, id: MeshId) -> Option<&OpenGlMesh> {
        self.meshes.get(&id)
    }

    /// Получить OpenGL-текстуру по дескриптору текстуры из сцены, либо текстуру по-умолчанию
    pub fn get_texture_or_fallback(&self, id: Option<TextureId>) -> &RegularTexture {
        id.and_then(|tex_id| self.textures.get(&tex_id))
            .unwrap_or(&self.fallback_white_texture)
    }
}
