//! Интеграция опорной точки (pivot) в Luau-скрипты

use super::lua_engine::{LuaStaticMethods, SharedLuaApplicationState};
use super::lua_errors::simple_error_to_lua_error;
use super::lua_mipmap_filter::LuaMipmapFilter;
use super::lua_scene::{LuaSceneObject, register_transform_methods};
use crate::graphics::{NodeId, PreparedGltfModel};
use crate::opengl::RenderPipeline;
use mlua::{Error as LuaError, Lua, Result as LuaResult, Table, UserData, UserDataMethods};
use std::path::PathBuf;
use std::sync::Arc;

/// Обертка над опорной точкой для Luau-скриптов
#[derive(Debug, Clone)]
pub struct LuaPivot {
    /// Идентификатор источника света
    node_id: NodeId,
    /// Ссылка на состояние Luau-приложения
    state: SharedLuaApplicationState,
}
impl LuaPivot {
    /// Создать обертку
    pub fn new(node_id: NodeId, state: SharedLuaApplicationState) -> Self {
        Self { node_id, state }
    }
}
impl LuaSceneObject for LuaPivot {
    fn get_node_id(&self) -> NodeId {
        self.node_id
    }

    fn get_state(&self) -> &SharedLuaApplicationState {
        &self.state
    }
}
impl LuaStaticMethods for LuaPivot {
    fn create_static_methods(
        lua: &Lua,
        state: SharedLuaApplicationState,
        renderer: Arc<RenderPipeline>,
    ) -> LuaResult<Table> {
        let subtable = lua.create_table()?;

        {
            let state = state.clone();
            subtable.set(
                "new",
                lua.create_function(move |_, ()| {
                    let scene = {
                        let app_state = state.read().map_err(|_| {
                            LuaError::RuntimeError("State lock poisoned".to_string())
                        })?;
                        Arc::clone(app_state.get_scene())
                    };
                    let mut scene_guard = scene
                        .write()
                        .map_err(|_| LuaError::RuntimeError("Scene lock poisoned".to_string()))?;

                    let node_id = scene_guard.create_pivot();

                    Ok(Self::new(node_id, Arc::clone(&state)))
                })?,
            )?;
        }

        {
            let state = state.clone();
            let renderer = renderer.clone();
            subtable.set(
                "new_from_gltf",
                lua.create_async_function(
                    move |lua, (path, maybe_filter): (String, Option<LuaMipmapFilter>)| {
                        let state = Arc::clone(&state);
                        let renderer = Arc::clone(&renderer);
                        async move {
                            // 1. Асинхронно читаем корневой .glb / .gltf файл с диска
                            let file_bytes = tokio::fs::read(&path).await.map_err(|e| {
                                LuaError::external(format!("Failed to read '{path}': {e}"))
                            })?;

                            let base_path = PathBuf::from(&path).parent().map(|p| p.to_path_buf());

                            // 2. Парсинг геометрии и генерация MIP-уровней в фоновом пуле CPU
                            let prepared = tokio::task::spawn_blocking(move || {
                                PreparedGltfModel::load_from_slice(
                                    &file_bytes,
                                    base_path,
                                    maybe_filter.map(|value| value.into()),
                                )
                            })
                            .await
                            .map_err(LuaError::external)?
                            .map_err(simple_error_to_lua_error)?;

                            // 3. Короткая блокировка: инстанцируем узлы/меши/текстуры в сцену
                            let (root_ids, scene) = {
                                let app_state = state.write().map_err(|_| {
                                    LuaError::RuntimeError("State lock poisoned".into())
                                })?;
                                let scene = Arc::clone(app_state.get_scene());

                                let mut scene_guard = scene.write().map_err(|_| {
                                    LuaError::RuntimeError("Scene lock poisoned".into())
                                })?;
                                let instantiated = prepared
                                    .instantiate_into(&mut scene_guard)
                                    .map_err(simple_error_to_lua_error)?;

                                drop(scene_guard);
                                (instantiated.root_ids, scene)
                            }; // <-- все блокировки сброшены до .await!

                            // 4. Асинхронно загружаем все меши и текстуры модели в GPU
                            renderer
                                .sync_scene(&scene)
                                .await
                                .map_err(simple_error_to_lua_error)?;

                            // 5. Возвращаем в Luau уже полностью готовую модель на GPU
                            let roots = lua.create_table()?;
                            for (index, root_id) in root_ids.into_iter().enumerate() {
                                roots.raw_set(
                                    index + 1,
                                    LuaPivot::new(root_id, Arc::clone(&state)),
                                )?;
                            }
                            let model = lua.create_table()?;
                            model.set("roots", roots)?;
                            Ok(model)
                        }
                    },
                )?,
            )?;
        }

        Ok(subtable)
    }
}
impl UserData for LuaPivot {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        register_transform_methods(methods);
    }
}
