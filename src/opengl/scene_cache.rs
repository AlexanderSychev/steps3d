use super::buffer_object::{
    BufferDataUsage, BufferDataUsageStrategy, BufferDataUsageType, OpenGlMesh,
};
use super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::texture::RegularTexture;
use crate::graphics::{MeshId, MeshUsageHint, Picture, Revision, Scene, TextureId};
use palette::Srgba;
use simple_error::{SimpleResult, simple_error};
use std::collections::BTreeMap;

impl From<MeshUsageHint> for BufferDataUsageStrategy {
    fn from(value: MeshUsageHint) -> Self {
        match value {
            MeshUsageHint::Dynamic => BufferDataUsageStrategy::Dynamic,
            MeshUsageHint::Static => BufferDataUsageStrategy::Static,
        }
    }
}

/// Запись кэша текстуры
struct TextureCacheEntry {
    /// Текстура
    texture: RegularTexture,
    /// Загруженная версия текстуры
    uploaded_revision: Option<Revision>,
    /// Текущая версия текстуры, загружаемая в GPU (включая начальную загрузку)
    pending_upload: Option<(Revision, RenderTaskHandle<SimpleResult<()>>)>,
    /// Версия текстуры с провалившейся загрузкой
    failed_revision: Option<(Revision, String)>,
}

/// Кэш объектов сцены для OpenGL
pub struct OpenGlSceneCache {
    /// Очередь команд OpenGL
    render_producer: RenderQueueCommandProducer,
    /// Геометрия
    meshes: BTreeMap<MeshId, OpenGlMesh>,
    /// Текстуры
    textures: BTreeMap<TextureId, TextureCacheEntry>,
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
                let usage =
                    BufferDataUsage::new(mesh.get_usage_hint().into(), BufferDataUsageType::Draw);
                let gl_mesh = OpenGlMesh::try_new_from_mesh(
                    mesh,
                    self.render_producer.clone(),
                    Some(usage),
                    None,
                )?;
                self.meshes.insert(mesh_id, gl_mesh);
            }
        }
        self.meshes.retain(|id, _| scene.get_mesh(*id).is_some());

        for (tex_id, tex) in scene.iter_textures() {
            let current_revision = tex.get_revision();
            if !self.textures.contains_key(&tex_id) {
                let gl_tex =
                    RegularTexture::try_from_mip_mapped(self.render_producer.clone(), tex)?;
                let init_handle = gl_tex.get_init_handle();
                self.textures.insert(
                    tex_id,
                    TextureCacheEntry {
                        texture: gl_tex,
                        uploaded_revision: None,
                        pending_upload: Some((current_revision, init_handle)),
                        failed_revision: None,
                    },
                );
            }

            let entry = self
                .textures
                .get_mut(&tex_id)
                .ok_or_else(|| simple_error!("Texture cache entry disappeared"))?;

            // Сначала фиксируем результат предыдущей команды, не ожидая её блокирующе.
            let completed_upload = entry
                .pending_upload
                .as_ref()
                .and_then(|(revision, handle)| {
                    handle.try_get().map(|task_result| {
                        let result = match task_result {
                            Ok(Ok(())) => Ok(()),
                            Ok(Err(error)) | Err(error) => Err(error.to_string()),
                        };
                        (*revision, result)
                    })
                });

            if let Some((revision, result)) = completed_upload {
                entry.pending_upload = None;
                match result {
                    Ok(()) => {
                        entry.uploaded_revision = Some(revision);
                        entry.failed_revision = None;
                    }
                    Err(message) => {
                        entry.failed_revision = Some((revision, message));
                    }
                }
            }

            // Не ставим дубликаты, пока предыдущая загрузка ещё выполняется.
            // Если CPU-текстура за это время изменилась, загрузим её последнюю версию
            // после завершения текущей команды.
            if entry.pending_upload.is_some() {
                continue;
            }

            // Не пытаемся обновлять объект, чья начальная GPU-инициализация провалилась.
            match entry.texture.get_init_status() {
                GpuInitStatus::Pending => continue,
                GpuInitStatus::Ready => {}
                GpuInitStatus::Failed(errors) => {
                    return Err(simple_error!(
                        "Texture {:?} GPU initialization failed: {}",
                        tex_id,
                        errors.join("; ")
                    ));
                }
            }

            if let Some((failed_revision, message)) = &entry.failed_revision {
                if *failed_revision == current_revision {
                    return Err(simple_error!(
                        "Texture {:?} revision {:?} upload failed: {}",
                        tex_id,
                        failed_revision,
                        message
                    ));
                }

                // Новая CPU-ревизия даёт возможность повторить синхронизацию
                // с актуальным полным снимком текстуры.
                entry.failed_revision = None;
            }

            if entry.uploaded_revision != Some(current_revision) {
                let handle = entry.texture.refresh(tex)?;
                entry.pending_upload = Some((current_revision, handle));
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
            .chain(
                self.textures
                    .values()
                    .map(|entry| entry.texture.get_init_status()),
            )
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
        id.and_then(|tex_id| self.textures.get(&tex_id).map(|entry| &entry.texture))
            .unwrap_or(&self.fallback_white_texture)
    }
}
