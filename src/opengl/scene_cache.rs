use super::buffer_object::{
    BufferDataUsage, BufferDataUsageStrategy, BufferDataUsageType, OpenGlMesh,
};
use super::queue::RenderQueueCommandProducer;
use super::texture::{CubemapTexture, RegularTexture, TextureColorSpace};
use crate::graphics::{
    CubemapId, MeshId, MeshUsageHint, Picture, Revision, SharedScene, TextureId,
};
use futures::future::try_join_all;
use palette::Srgba;
use simple_error::{SimpleError, SimpleResult, simple_error};
use std::{collections::BTreeMap, sync::Arc};
use tokio::{
    sync::{RwLock, RwLockReadGuard, TryLockError},
    try_join,
};

/// Преобразовать ошибку попытки захвата блокировки в ошибку `SimpleError`
fn try_lock_error_to_simple_error(err: TryLockError) -> SimpleError {
    simple_error!(err.to_string())
}

impl From<MeshUsageHint> for BufferDataUsageStrategy {
    fn from(value: MeshUsageHint) -> Self {
        match value {
            MeshUsageHint::Dynamic => BufferDataUsageStrategy::Dynamic,
            MeshUsageHint::Static => BufferDataUsageStrategy::Static,
        }
    }
}

/// Запись кэша
struct CacheEntry<T> {
    /// Объект OpenGL
    opengl_object: T,
    /// Загруженная версия объекта
    uploaded_revision: Revision,
}
impl<T> CacheEntry<T> {
    fn new(opengl_object: T, uploaded_revision: Revision) -> Self {
        Self {
            opengl_object,
            uploaded_revision,
        }
    }
}

/// Синхронный доступ на чтение ко всем таблицам кэша на время отрисовки одного кадра
pub struct OpenGlSceneCacheReadGuard<'a> {
    /// Полигональные сетки
    meshes: RwLockReadGuard<'a, BTreeMap<MeshId, CacheEntry<OpenGlMesh>>>,
    /// Обычные текстуры
    textures: RwLockReadGuard<'a, BTreeMap<TextureId, CacheEntry<RegularTexture>>>,
    /// Кубические текстуры
    cubemaps: RwLockReadGuard<'a, BTreeMap<CubemapId, CacheEntry<CubemapTexture>>>,
    /// Текстура по-умолчанию
    fallback_white_texture: &'a RegularTexture,
    /// Нормаль по-умолчанию
    fallback_normal: &'a RegularTexture,
}

impl<'a> OpenGlSceneCacheReadGuard<'a> {
    /// Получить OpenGL-сетку по дескриптору сетки из сцены
    pub fn get_mesh(&self, id: MeshId) -> Option<&OpenGlMesh> {
        self.meshes.get(&id).map(|entry| &entry.opengl_object)
    }

    /// Получить OpenGL-текстуру по дескриптору текстуры из сцены, либо текстуру по-умолчанию
    pub fn get_texture_or_fallback(&self, id: Option<TextureId>) -> &RegularTexture {
        id.and_then(|tex_id| self.textures.get(&tex_id).map(|entry| &entry.opengl_object))
            .unwrap_or(self.fallback_white_texture)
    }

    /// Получить карту нормалей по дескриптору из сцены, либо плоскую нормаль (0, 0, 1) по умолчанию
    pub fn get_normal_or_fallback(&self, id: Option<TextureId>) -> &RegularTexture {
        id.and_then(|tex_id| self.textures.get(&tex_id).map(|entry| &entry.opengl_object))
            .unwrap_or(self.fallback_normal)
    }

    /// Получить OpenGL-кубическую текстуру по дескриптору кубической текстуры из сцены
    pub fn get_cubemap(&self, id: Option<CubemapId>) -> Option<&CubemapTexture> {
        id.and_then(|cubemap_id| {
            self.cubemaps
                .get(&cubemap_id)
                .map(|entry| &entry.opengl_object)
        })
    }
}

/// Кэш объектов сцены для OpenGL
pub struct OpenGlSceneCache {
    /// Очередь команд OpenGL
    render_producer: RenderQueueCommandProducer,
    /// Полигональные сетки
    meshes: RwLock<BTreeMap<MeshId, CacheEntry<OpenGlMesh>>>,
    /// Обычные текстуры
    textures: RwLock<BTreeMap<TextureId, CacheEntry<RegularTexture>>>,
    /// Кубические текстуры
    cubemaps: RwLock<BTreeMap<CubemapId, CacheEntry<CubemapTexture>>>,
    /// Текстура по-умолчанию (белый пиксель)
    fallback_white_texture: RegularTexture,
    /// Нормаль по-умолчанию
    fallback_normal: RegularTexture,
}
impl OpenGlSceneCache {
    /// Создать кэш
    pub async fn try_new(
        render_producer: RenderQueueCommandProducer,
    ) -> SimpleResult<OpenGlSceneCache> {
        let fallback_white_texture = RegularTexture::try_from_picture_async(
            render_producer.clone(),
            &Picture::try_new(1, 1, Some(Srgba::new(255, 255, 255, 255)))?,
            None,
            None,
        )
        .await?;

        let fallback_normal = RegularTexture::try_from_picture_async(
            render_producer.clone(),
            &Picture::try_new(1, 1, Some(Srgba::new(128, 128, 255, 255)))?,
            Some(TextureColorSpace::Linear),
            None,
        )
        .await?;

        Ok(Self {
            render_producer,
            meshes: RwLock::new(BTreeMap::new()),
            textures: RwLock::new(BTreeMap::new()),
            cubemaps: RwLock::new(BTreeMap::new()),
            fallback_white_texture,
            fallback_normal,
        })
    }

    /// Синхронизировать все меши и текстуры сцены с GPU
    pub async fn sync(&self, scene: &SharedScene) -> SimpleResult<()> {
        // Этап 1: Собираем только новые или изменившиеся объекты сцены
        let (
            meshes_to_create,
            meshes_to_update,
            textures_to_create,
            textures_to_update,
            cubemaps_to_create,
            cubemaps_to_update,
        ) = {
            let scene_guard = scene
                .read()
                .map_err(|_| simple_error!("Scene lock poisoned"))?;

            // Собираем полигональные сетки для загрузки
            let (mut meshes_to_create, mut meshes_to_update) = (Vec::new(), Vec::new());
            {
                let mut meshes = self.meshes.write().await;
                for (id, cpu_object) in scene_guard.iter_meshes() {
                    let current_rev = cpu_object.get_revision();
                    match meshes.get(&id) {
                        Some(entry) if entry.uploaded_revision == current_rev => {}
                        Some(_) => {
                            if let Some(entry) = meshes.remove(&id) {
                                meshes_to_update.push((id, Arc::clone(cpu_object), entry));
                            }
                        }
                        None => meshes_to_create.push((id, Arc::clone(cpu_object))),
                    }
                }
                // Сразу удаляем меши, которых больше нет в сцене
                meshes.retain(|id, _| scene_guard.get_mesh(*id).is_some());
            }

            // Собираем обычные текстуры для загрузки
            let (mut textures_to_create, mut textures_to_update) = (Vec::new(), Vec::new());
            {
                let mut textures = self.textures.write().await;
                for (id, cpu_object) in scene_guard.iter_textures() {
                    let current_rev = cpu_object.get_revision();
                    match textures.get(&id) {
                        Some(entry) if entry.uploaded_revision == current_rev => {}
                        Some(_) => {
                            if let Some(entry) = textures.remove(&id) {
                                textures_to_update.push((id, Arc::clone(cpu_object), entry));
                            }
                        }
                        None => textures_to_create.push((id, Arc::clone(cpu_object))),
                    }
                }
                textures.retain(|id, _| scene_guard.get_texture(*id).is_some());
            }

            // Собираем кубические текстуры для загрузки
            let (mut cubemaps_to_create, mut cubemaps_to_update) = (Vec::new(), Vec::new());
            {
                let mut cubemaps = self.cubemaps.write().await;
                for (id, cpu_object) in scene_guard.iter_cubemaps() {
                    let current_rev = cpu_object.get_revision();
                    match cubemaps.get(&id) {
                        Some(entry) if entry.uploaded_revision == current_rev => {}
                        Some(_) => {
                            if let Some(entry) = cubemaps.remove(&id) {
                                cubemaps_to_update.push((id, Arc::clone(cpu_object), entry));
                            }
                        }
                        None => cubemaps_to_create.push((id, Arc::clone(cpu_object))),
                    }
                }
                cubemaps.retain(|id, _| scene_guard.get_cubemap(*id).is_some());
            }

            (
                meshes_to_create,
                meshes_to_update,
                textures_to_create,
                textures_to_update,
                cubemaps_to_create,
                cubemaps_to_update,
            )
        };

        // Сразу "уходим", если синхронизировать нечего
        if meshes_to_create.is_empty()
            && meshes_to_update.is_empty()
            && textures_to_create.is_empty()
            && textures_to_update.is_empty()
            && cubemaps_to_create.is_empty()
            && cubemaps_to_update.is_empty()
        {
            return Ok(());
        }

        // Этап 2: Параллельно загружаем/обновляем объекты на GPU

        // Загружаем/обновляем полигональные сетки
        let mesh_creation_tasks = meshes_to_create.into_iter().map(|(id, cpu_object)| {
            let render_producer = self.render_producer.clone();
            let usage = BufferDataUsage::new(
                cpu_object.get_usage_hint().into(),
                BufferDataUsageType::Draw,
            );
            async move {
                let opengl_object =
                    OpenGlMesh::try_new_async(render_producer, &cpu_object, Some(usage), None)
                        .await?;
                Ok::<_, SimpleError>((
                    id,
                    CacheEntry::new(opengl_object, cpu_object.get_revision()),
                ))
            }
        });
        let mesh_updating_tasks =
            meshes_to_update
                .into_iter()
                .map(|(id, cpu_mesh, mut entry)| async move {
                    entry.opengl_object.refresh(&cpu_mesh).await?;
                    entry.uploaded_revision = cpu_mesh.get_revision();
                    Ok::<_, SimpleError>((id, entry))
                });

        // Загружаем/обновляем обычные текстуры
        let texture_creation_tasks = textures_to_create.into_iter().map(|(id, cpu_object)| {
            let render_producer = self.render_producer.clone();
            async move {
                let opengl_object =
                    RegularTexture::try_from_mip_mapped_async(render_producer, &cpu_object, None)
                        .await?;
                Ok::<_, SimpleError>((
                    id,
                    CacheEntry::new(opengl_object, cpu_object.get_revision()),
                ))
            }
        });
        let texture_updating_tasks =
            textures_to_update
                .into_iter()
                .map(|(id, cpu_object, mut entry)| async move {
                    entry.opengl_object.refresh(&cpu_object).await?;
                    entry.uploaded_revision = cpu_object.get_revision();
                    Ok::<_, SimpleError>((id, entry))
                });

        // Загружаем/обновляем кубические текстуры
        let cubemap_creation_tasks = cubemaps_to_create.into_iter().map(|(id, cpu_object)| {
            let render_producer = self.render_producer.clone();
            async move {
                let opengl_object =
                    CubemapTexture::try_new_async(render_producer, &cpu_object).await?;
                Ok::<_, SimpleError>((
                    id,
                    CacheEntry::new(opengl_object, cpu_object.get_revision()),
                ))
            }
        });
        let cubemap_updating_tasks =
            cubemaps_to_update
                .into_iter()
                .map(|(id, cpu_object, mut entry)| async move {
                    entry.opengl_object.refresh(&cpu_object).await?;
                    entry.uploaded_revision = cpu_object.get_revision();
                    Ok::<_, SimpleError>((id, entry))
                });

        // Запускаем все задачи параллельно и собираем результаты
        let (
            created_meshes,
            updated_meshes,
            created_textures,
            updated_textures,
            created_cubemaps,
            updated_cubemaps,
        ) = try_join!(
            try_join_all(mesh_creation_tasks),
            try_join_all(mesh_updating_tasks),
            try_join_all(texture_creation_tasks),
            try_join_all(texture_updating_tasks),
            try_join_all(cubemap_creation_tasks),
            try_join_all(cubemap_updating_tasks),
        )?;

        // Этап 3: Возвращаем готовые записи в кэш
        {
            let mut meshes = self.meshes.write().await;
            meshes.extend(created_meshes);
            meshes.extend(updated_meshes);
        }
        {
            let mut textures = self.textures.write().await;
            textures.extend(created_textures);
            textures.extend(updated_textures);
        }
        {
            let mut cubemaps = self.cubemaps.write().await;
            cubemaps.extend(created_cubemaps);
            cubemaps.extend(updated_cubemaps);
        }

        Ok(())
    }

    /// Неблокирующая попытка получить доступ на чтение для главного потока рендера
    pub fn try_read(&self) -> SimpleResult<OpenGlSceneCacheReadGuard<'_>> {
        Ok(OpenGlSceneCacheReadGuard {
            meshes: self
                .meshes
                .try_read()
                .map_err(try_lock_error_to_simple_error)?,
            textures: self
                .textures
                .try_read()
                .map_err(try_lock_error_to_simple_error)?,
            cubemaps: self
                .cubemaps
                .try_read()
                .map_err(try_lock_error_to_simple_error)?,
            fallback_white_texture: &self.fallback_white_texture,
            fallback_normal: &self.fallback_normal,
        })
    }
}
