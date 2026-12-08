//! Интеграция опорной точки (pivot) в Luau-скрипты

use super::lua_engine::{LuaStaticMethods, SharedLuaApplicationState};
use super::lua_errors::simple_error_to_lua_error;
use super::lua_scene::{LuaSceneObject, register_transform_methods};
use super::lua_texture::LuaMipmapFilter;
use crate::graphics::{NodeId, PreparedGltfModel};
use crate::opengl::RenderPipeline;
use mlua::{Error as LuaError, Lua, Result as LuaResult, Table, UserData, UserDataMethods};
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
                    let mut app_state = state
                        .write()
                        .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

                    let node_id = app_state.get_scene_mut().create_pivot();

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
                            // 1. Парсинг файла и генерация MIP-уровней в фоновом пуле Tokio
                            let prepared = tokio::task::spawn_blocking(move || {
                                PreparedGltfModel::load_from_file(
                                    &path,
                                    maybe_filter.map(|value| value.into()),
                                )
                            })
                            .await
                            .map_err(LuaError::external)?
                            .map_err(simple_error_to_lua_error)?;

                            // 2. Регистрация в Scene и отправка текстур/мешей в OpenGL
                            let root_ids = {
                                let mut app_state = state.write().map_err(|_| {
                                    LuaError::RuntimeError("State lock poisoned".into())
                                })?;
                                let roots = prepared
                                    .instantiate_into(app_state.get_scene_mut())
                                    .map_err(simple_error_to_lua_error)?;
                                renderer
                                    .sync_scene(app_state.get_scene())
                                    .map_err(simple_error_to_lua_error)?;
                                roots
                            };

                            // Keep the Lua return shape stable for one or many model roots:
                            // { roots = { LuaPivot, ... } }.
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
