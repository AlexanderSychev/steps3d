use super::buffer_object::{
    BufferDataUsage, BufferDataUsageStrategy, BufferDataUsageType, OpenGlMesh,
};
use super::queue::{GpuInitStatus, RenderQueueCommandProducer, RenderTaskHandle};
use super::texture::{CubemapTexture, RegularTexture};
use super::context::OpenGlContext;
use crate::graphics::{CubemapId, MeshId, MeshUsageHint, Picture, Revision, Scene, TextureId};
use palette::Srgba;
use simple_error::{SimpleResult, simple_error};
use std::collections::BTreeMap;
use std::fmt::Debug;

impl From<MeshUsageHint> for BufferDataUsageStrategy {
    fn from(value: MeshUsageHint) -> Self {
        match value {
            MeshUsageHint::Dynamic => BufferDataUsageStrategy::Dynamic,
            MeshUsageHint::Static => BufferDataUsageStrategy::Static,
        }
    }
}

/// Запись кэша со статусами загрузки
struct CacheEntry<T> {
    /// Объект OpenGL
    opengl_object: T,
    /// Загруженная версия объекта
    uploaded_revision: Option<Revision>,
    /// Текущая версия объекта, загружаемая в GPU (включая начальную загрузку)
    pending_upload: Option<(Revision, RenderTaskHandle<SimpleResult<()>>)>,
    /// Версия объекта с провалившейся загрузкой
    failed_revision: Option<(Revision, String)>,
}
impl<T> CacheEntry<T> {
    fn new(
        opengl_object: T,
        revision: Revision,
        init_handle: RenderTaskHandle<SimpleResult<()>>,
    ) -> Self {
        Self {
            opengl_object,
            uploaded_revision: None,
            pending_upload: Some((revision, init_handle)),
            failed_revision: None,
        }
    }

    /// Обработать завершение ожидающей загрузки и сообщить, можно ли ставить новую.
    /// Проверка handle только опрашивает результат и не блокирует поток.
    fn needs_upload(
        &mut self,
        current_revision: Revision,
        init_status: GpuInitStatus,
        resource_kind: &str,
        resource_id: impl Debug,
    ) -> SimpleResult<bool> {
        let completed_upload = self.pending_upload.as_ref().and_then(|(revision, handle)| {
            handle.try_get().map(|task_result| {
                let result = match task_result {
                    Ok(Ok(())) => Ok(()),
                    Ok(Err(error)) | Err(error) => Err(error.to_string()),
                };
                (*revision, result)
            })
        });

        if let Some((revision, result)) = completed_upload {
            self.pending_upload = None;
            match result {
                Ok(()) => {
                    self.uploaded_revision = Some(revision);
                    self.failed_revision = None;
                }
                Err(message) => {
                    self.failed_revision = Some((revision, message));
                }
            }
        }

        // Изменения CPU-ресурса во время pending будут объединены в следующую загрузку.
        if self.pending_upload.is_some() {
            return Ok(false);
        }

        match init_status {
            GpuInitStatus::Pending => return Ok(false),
            GpuInitStatus::Ready => {}
            GpuInitStatus::Failed(errors) => {
                return Err(simple_error!(
                    "{} {:?} GPU initialization failed: {}",
                    resource_kind,
                    resource_id,
                    errors.join("; ")
                ));
            }
        }

        if let Some((failed_revision, message)) = &self.failed_revision {
            if *failed_revision == current_revision {
                return Err(simple_error!(
                    "{} {:?} revision {:?} upload failed: {}",
                    resource_kind,
                    resource_id,
                    failed_revision,
                    message
                ));
            }

            // Новая CPU-ревизия позволяет повторить загрузку с актуальным снимком.
            self.failed_revision = None;
        }

        Ok(self.uploaded_revision != Some(current_revision))
    }
}

/// Кэш объектов сцены для OpenGL
pub struct OpenGlSceneCache {
    /// Очередь команд OpenGL
    render_producer: RenderQueueCommandProducer,
    /// Геометрия
    meshes: BTreeMap<MeshId, CacheEntry<OpenGlMesh>>,
    /// Текстуры
    textures: BTreeMap<TextureId, CacheEntry<RegularTexture>>,
    /// Кубические текстуры
    cubemaps: BTreeMap<CubemapId, CubemapTexture>,
    /// Текстура по-умолчанию (белый пиксель)
    fallback_white_texture: RegularTexture,
}
impl OpenGlSceneCache {
    fn stub_init_handle(render_producer: RenderQueueCommandProducer) -> RenderTaskHandle<SimpleResult<()>> {
        render_producer.publish(|_: &mut OpenGlContext| Ok(()))
    }

    /// Создать кэш асинхронно
    pub async fn try_new_async(
        render_producer: RenderQueueCommandProducer,
    ) -> SimpleResult<OpenGlSceneCache> {
        let white_pixel: Picture = Picture::try_new(1, 1, Some(Srgba::new(255, 255, 255, 255)))?;
        let fallback_white_texture =
            RegularTexture::try_from_picture_async(render_producer.clone(), &white_pixel, None)
                .await?;
        Ok(Self {
            render_producer,
            meshes: BTreeMap::new(),
            textures: BTreeMap::new(),
            cubemaps: BTreeMap::new(),
            fallback_white_texture,
        })
    }

    /// Создать кэш
    pub fn try_new(render_producer: RenderQueueCommandProducer) -> SimpleResult<OpenGlSceneCache> {
        let white_pixel: Picture = Picture::try_new(1, 1, Some(Srgba::new(255, 255, 255, 255)))?;
        let fallback_white_texture =
            RegularTexture::try_from_picture(render_producer.clone(), &white_pixel)?;
        Ok(Self {
            render_producer,
            meshes: BTreeMap::new(),
            textures: BTreeMap::new(),
            cubemaps: BTreeMap::new(),
            fallback_white_texture,
        })
    }

    /// Синхронизировать все меши и текстуры сцены с GPU асинхронно
    pub async fn sync_async(&mut self, scene: &Scene) -> SimpleResult<()> {
        for (mesh_id, mesh) in scene.iter_meshes() {
            let current_revision = mesh.get_revision();
            if !self.meshes.contains_key(&mesh_id) {
                let usage =
                    BufferDataUsage::new(mesh.get_usage_hint().into(), BufferDataUsageType::Draw);
                let gl_mesh = OpenGlMesh::try_new_from_mesh(
                    mesh,
                    self.render_producer.clone(),
                    Some(usage),
                    None,
                )?;
                gl_mesh.get_init_handle().await??;
                self.meshes.insert(
                    mesh_id,
                    CacheEntry::new(gl_mesh, current_revision, Self::stub_init_handle(self.render_producer.clone())),
                );
            }
        }
        self.meshes.retain(|id, _| scene.get_mesh(*id).is_some());

        for (tex_id, tex) in scene.iter_textures() {
            let current_revision = tex.get_revision();
            if !self.textures.contains_key(&tex_id) {
                let gl_tex =
                    RegularTexture::try_from_mip_mapped_async(self.render_producer.clone(), tex, None).await?;
                self.textures.insert(
                    tex_id,
                    CacheEntry::new(gl_tex, current_revision, Self::stub_init_handle(self.render_producer.clone())),
                );
            }
        }
        self.textures
            .retain(|id, _| scene.get_texture(*id).is_some());

        Ok(())
    }

    /// Синхронизировать все меши и текстуры сцены с GPU
    pub fn sync(&mut self, scene: &Scene) -> SimpleResult<()> {
        for (mesh_id, mesh) in scene.iter_meshes() {
            let current_revision = mesh.get_revision();
            if !self.meshes.contains_key(&mesh_id) {
                let usage =
                    BufferDataUsage::new(mesh.get_usage_hint().into(), BufferDataUsageType::Draw);
                let gl_mesh = OpenGlMesh::try_new_from_mesh(
                    mesh,
                    self.render_producer.clone(),
                    Some(usage),
                    None,
                )?;
                let init_handle = gl_mesh.get_init_handle();
                self.meshes.insert(
                    mesh_id,
                    CacheEntry::new(gl_mesh, current_revision, init_handle),
                );
            }

            let entry = self
                .meshes
                .get_mut(&mesh_id)
                .ok_or_else(|| simple_error!("Mesh cache entry disappeared"))?;

            if entry.needs_upload(
                current_revision,
                entry.opengl_object.get_init_status(),
                "Mesh",
                mesh_id,
            )? {
                let handle = entry.opengl_object.refresh(mesh)?;
                entry.pending_upload = Some((current_revision, handle));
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
                    CacheEntry::new(gl_tex, current_revision, init_handle),
                );
            }

            let entry = self
                .textures
                .get_mut(&tex_id)
                .ok_or_else(|| simple_error!("Texture cache entry disappeared"))?;

            if entry.needs_upload(
                current_revision,
                entry.opengl_object.get_init_status(),
                "Texture",
                tex_id,
            )? {
                let handle = entry.opengl_object.refresh(tex)?;
                entry.pending_upload = Some((current_revision, handle));
            }
        }
        self.textures
            .retain(|id, _| scene.get_texture(*id).is_some());

        Ok(())
    }

    /// Получить дескриптор инициализации текущей pending-загрузки текстуры (если она ещё грузится в GPU)
    pub fn get_texture_upload_handle(
        &self,
        id: TextureId,
    ) -> Option<RenderTaskHandle<SimpleResult<()>>> {
        self.textures.get(&id).and_then(|entry| {
            entry
                .pending_upload
                .as_ref()
                .map(|(_, handle)| handle.clone())
        })
    }

    pub fn collect_upload_handles(
        &self,
        mesh_ids: &[MeshId],
        texture_ids: &[TextureId],
    ) -> Vec<RenderTaskHandle<SimpleResult<()>>> {
        let mut handles = Vec::with_capacity(mesh_ids.len() + texture_ids.len());

        for id in mesh_ids {
            if let Some((_, handle)) = self.meshes.get(id).and_then(|e| e.pending_upload.as_ref()) {
                handles.push(handle.clone());
            }
        }
        for id in texture_ids {
            if let Some((_, handle)) = self
                .textures
                .get(id)
                .and_then(|e| e.pending_upload.as_ref())
            {
                handles.push(handle.clone());
            }
        }

        handles
    }

    /// Получить агрегированный статус инициализации всех GPU-ресурсов кэша.
    /// Включает fallback-текстуру, используемую для материалов без текстуры.
    pub fn get_init_status(&self) -> GpuInitStatus {
        let statuses: Vec<_> = self
            .meshes
            .values()
            .map(|entry| entry.opengl_object.get_init_status())
            .chain(
                self.textures
                    .values()
                    .map(|entry| entry.opengl_object.get_init_status()),
            )
            .chain(std::iter::once(
                self.fallback_white_texture.get_init_status(),
            ))
            .collect();

        GpuInitStatus::aggregate(&statuses)
    }

    /// Получить OpenGL-сетку по дескриптору сетки из сцены
    pub fn get_mesh(&self, id: MeshId) -> Option<&OpenGlMesh> {
        self.meshes.get(&id).map(|entry| &entry.opengl_object)
    }

    /// Получить OpenGL-текстуру по дескриптору текстуры из сцены, либо текстуру по-умолчанию
    pub fn get_texture_or_fallback(&self, id: Option<TextureId>) -> &RegularTexture {
        id.and_then(|tex_id| self.textures.get(&tex_id).map(|entry| &entry.opengl_object))
            .unwrap_or(&self.fallback_white_texture)
    }
}
